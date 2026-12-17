//! One open or pending hybrid batch. The journal owns ordering, recovery and
//! acknowledgement. The backend owns only slots and the sealed evidence bytes.
//! The cursor is the commit point, independent of the data medium.

use super::{Error, Head, State};
use vertices_core::{
    PayloadCodec,
    batch::{Header, Keys, Leaf, MAX_EVIDENCE_BYTES},
    merkle::{Hash, MAX_LEAVES},
};

/// Bytes reserved per reading including the key identity and timestamp.
pub const SLOT_BYTES: usize = 256;
/// Maximum combined payload and metadata URI size for this storage profile.
pub const DATA_BYTES: usize = SLOT_BYTES - 68;

/// Storage for one batch. Capacity is fixed for the lifetime of the journal.
/// Slots are opaque and written in ascending order, starting at zero after ACK.
/// Never overwrite an earlier committed slot, even on a failed write. A slot
/// or evidence write must be complete before returning success. Durable
/// backends must also sync it before returning. Reads fill the entire output
/// or return an error. Evidence is written separately after freezing the batch.
/// No method should erase committed data if an operation is interrupted.
///
/// To survive resets, pair recoverable storage with an independent, atomic,
/// rollback-resistant [`CursorStore`]. A volatile backend only has to retain
/// data for the current session. No backend authenticates acknowledgements.
pub trait BatchStorage {
    /// Number of reading slots, from 1 through 256.
    fn capacity(&self) -> usize;
    /// False for session-only buffers. If the checkpoint references a pending
    /// batch, opening fails before reading potentially lost data.
    fn can_reopen(&self) -> bool {
        true
    }
    fn read_slot(&mut self, index: u16, out: &mut [u8; SLOT_BYTES]) -> Result<(), Error>;
    fn write_slot(&mut self, index: u16, slot: &[u8; SLOT_BYTES]) -> Result<(), Error>;
    /// Read exactly the committed length supplied by the cursor.
    fn read_evidence(&mut self, out: &mut [u8]) -> Result<(), Error>;
    fn write_evidence(&mut self, bytes: &[u8]) -> Result<(), Error>;
}

/// Size of the portable cursor encoding.
pub const CURSOR_BYTES: usize = 84;

/// A provisioned checkpoint covers a single partition. The revision is never
/// reset, even when the previous batch is retired.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cursor {
    pub device: [u8; 16],
    /// None means that sequence u64::MAX was acknowledged.
    pub first: Option<u64>,
    pub count: u16,
    pub evidence_len: u16,
    pub head: Head,
}

impl Cursor {
    /// Fixed, big-endian encoding for an external trusted checkpoint.
    /// The encoding alone cannot authenticate a checkpoint or prevent rollback.
    pub fn encode(&self) -> [u8; CURSOR_BYTES] {
        let mut bytes = [0; CURSOR_BYTES];
        bytes[..16].copy_from_slice(&self.device);
        bytes[16..24].copy_from_slice(&self.first.unwrap_or(0).to_be_bytes());
        bytes[24..26].copy_from_slice(&self.count.to_be_bytes());
        bytes[26..28].copy_from_slice(&self.evidence_len.to_be_bytes());
        bytes[28..36].copy_from_slice(&self.head.revision.to_be_bytes());
        bytes[36..].copy_from_slice(&self.head.digest);
        bytes
    }

    /// Decode trusted bytes. Opening the journal checks the referenced data.
    pub fn decode(bytes: &[u8; CURSOR_BYTES]) -> Self {
        let n = u64::from_be_bytes(bytes[16..24].try_into().unwrap());
        Self {
            device: bytes[..16].try_into().unwrap(),
            first: (n != 0).then_some(n),
            count: u16::from_be_bytes(bytes[24..26].try_into().unwrap()),
            evidence_len: u16::from_be_bytes(bytes[26..28].try_into().unwrap()),
            head: Head {
                revision: u64::from_be_bytes(bytes[28..36].try_into().unwrap()),
                digest: bytes[36..].try_into().unwrap(),
            },
        }
    }

    /// Only for explicit provisioning. A missing cursor on boot is an error.
    pub fn initial(device: [u8; 16], first: u64) -> Result<Self, Error> {
        if first == 0 {
            return Err(Error::InvalidState);
        }
        Ok(Self {
            device,
            first: Some(first),
            count: 0,
            evidence_len: 0,
            head: Head::initial(device, first),
        })
    }
}

/// For persistent recovery, keep this outside the data partition. A power cut during advance must leave
/// exactly the old or the new cursor durable. Reject stale or missing cursors.
/// Only one writer may own the data and checkpoint together at any time.
pub trait CursorStore {
    fn load(&self) -> Result<Cursor, Error>;
    fn advance(&mut self, previous: Cursor, next: Cursor) -> Result<(), Error>;
}

/// A recovered disclosure. Verify inclusion and signatures before trusting it.
pub struct Reading {
    pub leaf: Leaf,
    pub keys: Keys,
    slot: [u8; SLOT_BYTES],
    split: usize,
    end: usize,
}

impl Reading {
    pub fn payload(&self) -> &[u8] {
        &self.slot[68..self.split]
    }
    pub fn uri(&self) -> &[u8] {
        &self.slot[self.split..self.end]
    }

    // The device and sequence are implicit in the trusted cursor and slot index.
    fn decode(slot: [u8; SLOT_BYTES], device: [u8; 16], sequence: u64) -> Result<Self, Error> {
        let u16_at = |i| u16::from_be_bytes([slot[i], slot[i + 1]]);
        let split = 68 + usize::from(u16_at(64));
        let end = split + usize::from(u16_at(66));
        if end > SLOT_BYTES || split == 68 {
            return Err(Error::Corrupt);
        }
        let keys = Keys {
            device_id: device,
            epoch: u32::from_be_bytes(slot[..4].try_into().unwrap()),
            key_set_id: slot[4..52].try_into().unwrap(),
        };
        let leaf = Leaf::new(
            device,
            sequence,
            u64::from_be_bytes(slot[52..60].try_into().unwrap()),
            &slot[68..split],
            PayloadCodec {
                id: u16_at(60),
                version: u16_at(62),
            },
            &slot[split..end],
        )?;
        Ok(Self {
            leaf,
            keys,
            slot,
            split,
            end,
        })
    }
}

/// Fixed-size, allocation-free batch journal. Reopen after any ambiguous write
/// failure. Never publish evidence before [`Self::seal`] returns success.
pub struct BatchJournal<B, C> {
    storage: B,
    store: C,
    cursor: Cursor,
    state: State,
    limit: u16,
}

impl<B: BatchStorage, C: CursorStore> BatchJournal<B, C> {
    /// Authenticate and freeze the committed prefix. Recovered sealed batches
    /// must be retried before collecting more readings. Never initialize a
    /// missing cursor implicitly or skip records that cannot be recovered.
    pub fn with_storage(
        storage: B,
        store: C,
        device: [u8; 16],
        deadline: u64,
    ) -> Result<Self, Error> {
        if deadline == 0 {
            return Err(Error::InvalidState);
        }
        let capacity = storage.capacity();
        if !(1..=usize::from(MAX_LEAVES)).contains(&capacity) {
            return Err(Error::Geometry);
        }
        let limit = capacity as u16;
        let cursor = store.load()?;
        let n = usize::from(cursor.evidence_len);
        if cursor.device != device
            || cursor.first == Some(0)
            || cursor.count > limit
            || (cursor.count != 0 && !storage.can_reopen())
            || (cursor.first.is_none() && cursor.count != 0)
            || n > MAX_EVIDENCE_BYTES
            || (n != 0 && cursor.count == 0)
        {
            return Err(Error::CheckpointMismatch);
        }
        let mut j = Self {
            storage,
            store,
            cursor,
            state: State::new(device, cursor.first, deadline),
            limit,
        };
        let mut head = Head::initial(device, cursor.first.unwrap_or(0));
        for index in 0..cursor.count {
            let r = j.reading(index)?;
            head = head.extend(&r.slot)?;
            j.state.stage(&r.leaf, r.keys, 0)?;
        }
        if cursor.count > 0 {
            j.state.flush()?;
        }
        if n > 0 {
            let bytes = &mut j.state.sealed[..n];
            j.storage.read_evidence(bytes)?;
            head = head.extend(bytes)?;
            State::validate_evidence(&mut j.state.batch, bytes)?;
            j.state.sealed_len = n;
        }
        if head.digest != cursor.head.digest || head.revision > cursor.head.revision {
            return Err(Error::CheckpointMismatch);
        }
        Ok(j)
    }

    /// The next unused sequence. While a batch is frozen, finish it first.
    pub fn next_sequence(&self) -> Result<Option<u64>, Error> {
        self.state.ready()?;
        Ok(self.state.next)
    }

    pub fn count(&self) -> Result<u16, Error> {
        self.state.ready()?;
        Ok(self.cursor.count)
    }

    /// Retrieve a committed slot for building a proof. Data is retained until ACK.
    pub fn reading(&mut self, index: u16) -> Result<Reading, Error> {
        self.state.ready()?;
        if index >= self.cursor.count {
            return Err(Error::InvalidState);
        }
        let seq = self
            .cursor
            .first
            .and_then(|n| n.checked_add(index.into()))
            .ok_or(Error::Corrupt)?;
        let mut slot = [0; SLOT_BYTES];
        self.storage.read_slot(index, &mut slot)?;
        Reading::decode(slot, self.cursor.device, seq)
    }

    fn commit(&mut self, next: Cursor) -> Result<(), Error> {
        self.store.advance(self.cursor, next)?;
        self.cursor = next;
        self.state.failed = false;
        Ok(())
    }

    /// Commit the exact payload and URI. True means flush before the next reading.
    pub fn append(
        &mut self,
        leaf: &Leaf,
        keys: Keys,
        now: u64,
        payload: &[u8],
        uri: &[u8],
    ) -> Result<bool, Error> {
        self.state.ready()?;
        if payload.len().saturating_add(uri.len()) > DATA_BYTES {
            return Err(Error::ReadingTooLarge);
        }
        if self.cursor.count == self.limit
            || *leaf
                != Leaf::new(
                    leaf.device_id,
                    leaf.sequence,
                    leaf.timestamp,
                    payload,
                    leaf.payload_codec,
                    uri,
                )?
        {
            return Err(Error::InvalidState);
        }
        let mut slot = [0xff; SLOT_BYTES];
        slot[..4].copy_from_slice(&keys.epoch.to_be_bytes());
        slot[4..52].copy_from_slice(&keys.key_set_id);
        slot[52..60].copy_from_slice(&leaf.timestamp.to_be_bytes());
        slot[60..62].copy_from_slice(&leaf.payload_codec.id.to_be_bytes());
        slot[62..64].copy_from_slice(&leaf.payload_codec.version.to_be_bytes());
        slot[64..66].copy_from_slice(&(payload.len() as u16).to_be_bytes());
        slot[66..68].copy_from_slice(&(uri.len() as u16).to_be_bytes());
        let split = 68 + payload.len();
        slot[68..split].copy_from_slice(payload);
        slot[split..split + uri.len()].copy_from_slice(uri);

        let next = Cursor {
            count: self.cursor.count + 1,
            head: self.cursor.head.extend(&slot)?,
            ..self.cursor
        };
        let closed = self.state.stage(leaf, keys, now)?;
        self.state.failed = true;
        self.storage.write_slot(self.cursor.count, &slot)?;
        self.commit(next)?;
        if next.count == self.limit {
            self.state.flush()?;
        }
        Ok(closed || next.count == self.limit)
    }

    /// Check the monotonic deadline or a key change.
    pub fn poll(&mut self, now: u64, active: Keys) -> Result<Option<Header>, Error> {
        self.state.poll(now, active)
    }
    /// Return the immutable header to sign, including after a reboot.
    pub fn flush(&mut self) -> Result<Header, Error> {
        self.state.flush()
    }

    /// Commit evidence bound to the frozen header. The caller verifies signatures.
    pub fn seal(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.state.ready()?;
        if bytes.len() > MAX_EVIDENCE_BYTES {
            return Err(Error::Corrupt);
        }
        let next = Cursor {
            evidence_len: bytes.len() as u16,
            head: self.cursor.head.extend(bytes)?,
            ..self.cursor
        };
        self.state.set_evidence(bytes)?;
        self.state.failed = true;
        self.storage.write_evidence(bytes)?;
        self.commit(next)
    }

    /// The only bytes eligible for publication, unchanged across retries.
    pub fn pending_publication(&self) -> Result<Option<&[u8]>, Error> {
        self.state.pending_publication()
    }

    /// Retire the batch after the receiver confirms the SHA-384 evidence digest.
    /// The receiver must archive any required disclosures before confirming.
    pub fn acknowledge(&mut self, digest: Hash) -> Result<(), Error> {
        self.state.ready()?;
        let first = self.state.next;
        let mut head = Head::initial(self.cursor.device, first.unwrap_or(0));
        head.revision = self
            .cursor
            .head
            .revision
            .checked_add(1)
            .ok_or(Error::Corrupt)?;
        self.state.clear(&digest)?;
        self.state.failed = true;
        self.commit(Cursor {
            first,
            count: 0,
            evidence_len: 0,
            head,
            ..self.cursor
        })
    }

    /// Release both backends. Volatile session state is lost on drop.
    pub fn into_storage(self) -> (B, C) {
        (self.storage, self.store)
    }
}
