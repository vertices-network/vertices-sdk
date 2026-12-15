//! One pending batch on an **exclusive** NOR partition. The first erase region
//! is reserved for evidence. Data slots are never rewritten during recovery.
//! The commit point is a separate, atomic, rollback-resistant cursor.

use super::{Error, Head, State};
use embedded_storage::nor_flash::NorFlash;
use vertices_core::{
    PayloadCodec,
    batch::{Header, Keys, Leaf, MAX_EVIDENCE_BYTES},
    merkle::{Hash, MAX_LEAVES},
};

/// Bytes reserved per reading including the key identity and timestamp.
pub const SLOT_BYTES: usize = 256;
/// Maximum combined payload and metadata URI size for this storage profile.
pub const DATA_BYTES: usize = SLOT_BYTES - 68;
const SEAL_BYTES: usize = MAX_EVIDENCE_BYTES.next_multiple_of(16);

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

/// Keep this outside the data partition. A power cut during advance must leave
/// exactly the old or the new cursor durable. Reject stale or missing cursors.
/// Only one writer may own the flash and checkpoint together at any time.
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

/// Allocation-free backpressure: collect one batch, seal, retry, acknowledge.
/// Reopen after any I/O failure, even if the device reports that a write failed.
pub struct FlashJournal<F, C> {
    flash: F,
    store: C,
    cursor: Cursor,
    state: State,
    data: usize,
    limit: u16,
}

impl<F: NorFlash, C: CursorStore> FlashJournal<F, C> {
    /// Replay only committed slots, authenticate the prefix and freeze any
    /// interrupted collection. Never trust a partially written tail.
    pub fn open(flash: F, store: C, device: [u8; 16], deadline: u64) -> Result<Self, Error> {
        if deadline == 0 {
            return Err(Error::InvalidState);
        }
        if F::READ_SIZE == 0
            || F::WRITE_SIZE == 0
            || F::ERASE_SIZE == 0
            || !16usize.is_multiple_of(F::READ_SIZE)
            || !16usize.is_multiple_of(F::WRITE_SIZE)
            || !F::ERASE_SIZE.is_multiple_of(SLOT_BYTES)
            || flash.capacity() > u32::MAX as usize
            || !flash.capacity().is_multiple_of(F::ERASE_SIZE)
        {
            return Err(Error::Geometry);
        }
        let data = SEAL_BYTES
            .checked_next_multiple_of(F::ERASE_SIZE)
            .ok_or(Error::Geometry)?;
        let limit =
            (flash.capacity().saturating_sub(data) / SLOT_BYTES).min(MAX_LEAVES.into()) as u16;
        if limit == 0 {
            return Err(Error::Geometry);
        }
        let cursor = store.load()?;
        let n = usize::from(cursor.evidence_len);
        if cursor.device != device
            || cursor.first == Some(0)
            || cursor.count > limit
            || (cursor.first.is_none() && cursor.count != 0)
            || n > MAX_EVIDENCE_BYTES
            || (n != 0 && cursor.count == 0)
        {
            return Err(Error::CheckpointMismatch);
        }
        let mut j = Self {
            flash,
            store,
            cursor,
            state: State::new(device, cursor.first, deadline),
            data,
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
            let mut buf = [0; SEAL_BYTES];
            j.flash.read(0, &mut buf).map_err(|_| Error::Storage)?;
            head = head.extend(&buf[..n])?;
            j.state.set_evidence(&buf[..n])?;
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
        let offset = self.data + usize::from(index) * SLOT_BYTES;
        self.flash
            .read(offset as u32, &mut slot)
            .map_err(|_| Error::Storage)?;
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
        let offset = self.data + usize::from(self.cursor.count) * SLOT_BYTES;
        let closed = self.state.stage(leaf, keys, now)?;
        self.state.failed = true;
        // A fresh erase unit contains no committed slots for this batch.
        if offset.is_multiple_of(F::ERASE_SIZE) {
            self.flash
                .erase(offset as u32, (offset + F::ERASE_SIZE) as u32)
                .map_err(|_| Error::Storage)?;
        }
        self.flash
            .write(offset as u32, &slot)
            .map_err(|_| Error::Storage)?;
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
        let mut buf = [0xff; SEAL_BYTES];
        buf[..bytes.len()].copy_from_slice(bytes);
        self.flash
            .erase(0, self.data as u32)
            .map_err(|_| Error::Storage)?;
        self.flash.write(0, &buf).map_err(|_| Error::Storage)?;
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

    /// Release exclusive ownership. Reopen using the original checkpoint.
    pub fn into_parts(self) -> (F, C) {
        (self.flash, self.store)
    }
}
