//! Deterministic CBOR for batches. Decoding validates structure and inclusion.
//! Authenticity additionally requires trusted keys and signature verification.
use crate::{
    Error, PayloadCodec, Reader, Writer,
    merkle::{self, Accumulator, Hash, MAX_DEPTH, MAX_LEAVES},
    sha384,
};
use sha2::{Digest, Sha384};

const LEAF_DOMAIN: &[u8] = b"vertices.network/leaf";
const HEADER_DOMAIN: &[u8] = b"vertices.network/batch";
const KEY_DOMAIN: &[u8] = b"vertices.network/keys";
const VERSION: u64 = 1;

pub const MAX_LEAF_BYTES: usize = 164;
pub const MAX_HEADER_BYTES: usize = 160;
pub const PQ_PUBLIC_KEY_BYTES: usize = 1952;
pub const PQ_SIGNATURE_BYTES: usize = 3309;
pub const MAX_EVIDENCE_BYTES: usize = 1 + 2 + MAX_HEADER_BYTES + 66 + 3 + PQ_SIGNATURE_BYTES;
pub const MAX_PROOF_BYTES: usize =
    1 + 2 + MAX_LEAF_BYTES + 2 + 1 + MAX_DEPTH * 50 + MAX_EVIDENCE_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Suite {
    /// Verify one reading with an independently enrolled Ed25519 public key.
    RegisteredEd25519 = 0,
    Hybrid = 1,
}

/// Hash canonical CBOR without copying the large ML-DSA-65 key onto the stack.
pub fn key_set_id(ed: &[u8; 32], pq: &[u8; PQ_PUBLIC_KEY_BYTES]) -> Hash {
    // Array of four items, domain, suite, then the two definite byte strings.
    Sha384::new()
        .chain_update([0x84, 0x40 + KEY_DOMAIN.len() as u8])
        .chain_update(KEY_DOMAIN)
        .chain_update([Suite::Hybrid as u8, 0x58, 32])
        .chain_update(ed)
        .chain_update([0x59])
        .chain_update((PQ_PUBLIC_KEY_BYTES as u16).to_be_bytes())
        .chain_update(pq)
        .finalize()
        .into()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Leaf {
    pub device_id: [u8; 16],
    pub sequence: u64,
    pub timestamp: u64,
    pub payload_codec: PayloadCodec,
    pub payload_hash: Hash,
    pub metadata_uri_hash: Hash,
}

impl Leaf {
    pub fn new(
        device_id: [u8; 16],
        sequence: u64,
        timestamp: u64,
        payload: &[u8],
        payload_codec: PayloadCodec,
        metadata_uri: &[u8],
    ) -> Result<Self, Error> {
        if payload.is_empty() {
            return Err(Error::EmptyPayload);
        }
        let leaf = Self {
            device_id,
            sequence,
            timestamp,
            payload_codec,
            payload_hash: sha384(payload),
            metadata_uri_hash: sha384(metadata_uri),
        };
        leaf.validate()?;
        Ok(leaf)
    }

    fn validate(&self) -> Result<(), Error> {
        if self.sequence == 0 {
            return Err(Error::SequenceZero);
        }
        if self.timestamp == 0 {
            return Err(Error::TimestampZero);
        }
        Ok(())
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, Error> {
        self.validate()?;
        let mut w = Writer::new(out);
        w.array(8)?;
        w.bytes(LEAF_DOMAIN)?;
        w.bytes(&self.device_id)?;
        w.uint(self.sequence)?;
        w.uint(self.timestamp)?;
        w.uint(self.payload_codec.id.into())?;
        w.uint(self.payload_codec.version.into())?;
        w.bytes(&self.payload_hash)?;
        w.bytes(&self.metadata_uri_hash)?;
        Ok(w.len())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        r.array(8)?;
        r.domain(LEAF_DOMAIN)?;
        let leaf = Self {
            device_id: *r.fixed()?,
            sequence: r.uint()?,
            timestamp: r.uint()?,
            payload_codec: PayloadCodec {
                id: r.small()?,
                version: r.small()?,
            },
            payload_hash: *r.fixed()?,
            metadata_uri_hash: *r.fixed()?,
        };
        r.finish()?;
        leaf.validate()?;
        Ok(leaf)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Keys {
    pub device_id: [u8; 16],
    pub epoch: u32,
    pub key_set_id: Hash,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Header {
    pub suite: Suite,
    pub keys: Keys,
    pub first_sequence: u64,
    pub count: u16,
    pub root: Hash,
}

impl Header {
    pub(crate) fn single(leaf: &Leaf) -> Result<Self, Error> {
        let mut bytes = [0; MAX_LEAF_BYTES];
        let len = leaf.encode(&mut bytes)?;
        let mut tree = Accumulator::new();
        tree.push(&bytes[..len])?;
        Ok(Self {
            suite: Suite::RegisteredEd25519,
            keys: Keys {
                device_id: leaf.device_id,
                epoch: 0,
                key_set_id: [0; 48],
            },
            first_sequence: leaf.sequence,
            count: 1,
            root: tree.root()?,
        })
    }

    fn validate(&self) -> Result<(), Error> {
        if self.first_sequence == 0 {
            return Err(Error::SequenceZero);
        }
        if !(1..=MAX_LEAVES).contains(&self.count) {
            return Err(Error::InvalidEnvelope);
        }
        self.first_sequence
            .checked_add(u64::from(self.count - 1))
            .ok_or(Error::SequenceOverflow)?;
        if self.suite == Suite::RegisteredEd25519
            && (self.count != 1 || self.keys.epoch != 0 || self.keys.key_set_id != [0; 48])
        {
            return Err(Error::InvalidEnvelope);
        }
        Ok(())
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, Error> {
        self.validate()?;
        let mut w = Writer::new(out);
        w.array(9)?;
        w.bytes(HEADER_DOMAIN)?;
        w.uint(VERSION)?;
        w.uint(self.suite as u64)?;
        w.bytes(&self.keys.device_id)?;
        w.uint(self.keys.epoch.into())?;
        w.bytes(&self.keys.key_set_id)?;
        w.uint(self.first_sequence)?;
        w.uint(self.count.into())?;
        w.bytes(&self.root)?;
        Ok(w.len())
    }

    pub fn decode(bytes: &[u8], expected: Suite) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        r.array(9)?;
        r.domain(HEADER_DOMAIN)?;
        if r.uint()? != VERSION {
            return Err(Error::UnsupportedEnvelopeVersion);
        }
        if r.uint()? != expected as u64 {
            return Err(Error::UnsupportedSuite);
        }
        let header = Self {
            suite: expected,
            keys: Keys {
                device_id: *r.fixed()?,
                epoch: r.uint()?.try_into().map_err(|_| Error::InvalidEnvelope)?,
                key_set_id: *r.fixed()?,
            },
            first_sequence: r.uint()?,
            count: r.small()?,
            root: *r.fixed()?,
        };
        r.finish()?;
        header.validate()?;
        Ok(header)
    }
}

/// Borrowed wire evidence. A valid encoding makes no assertion about signatures.
#[derive(Clone, Copy, Debug)]
pub struct Evidence<'a> {
    header: Header,
    header_bytes: &'a [u8],
    pub ed_signature: &'a [u8; 64],
    pq_signature: &'a [u8],
}

impl<'a> Evidence<'a> {
    pub fn new(
        header_bytes: &'a [u8],
        ed_signature: &'a [u8; 64],
        pq_signature: &'a [u8],
        expected: Suite,
    ) -> Result<Self, Error> {
        let header = Header::decode(header_bytes, expected)?;
        let required = match expected {
            Suite::Hybrid => PQ_SIGNATURE_BYTES,
            Suite::RegisteredEd25519 => 0,
        };
        if pq_signature.len() != required {
            return Err(Error::InvalidEnvelope);
        }
        Ok(Self {
            header,
            header_bytes,
            ed_signature,
            pq_signature,
        })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }
    pub fn signing_bytes(&self) -> &'a [u8] {
        self.header_bytes
    }
    pub fn pq_signature(&self) -> &'a [u8] {
        self.pq_signature
    }

    fn write(&self, w: &mut Writer<'_>) -> Result<(), Error> {
        w.array(3)?;
        w.bytes(self.header_bytes)?;
        w.bytes(self.ed_signature)?;
        w.bytes(self.pq_signature)
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, Error> {
        let mut w = Writer::new(out);
        self.write(&mut w)?;
        Ok(w.len())
    }

    fn read(r: &mut Reader<'a>, expected: Suite) -> Result<Self, Error> {
        r.array(3)?;
        Self::new(r.slice()?, r.fixed()?, r.slice()?, expected)
    }

    pub fn decode(bytes: &'a [u8], expected: Suite) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        let evidence = Self::read(&mut r, expected)?;
        r.finish()?;
        Ok(evidence)
    }
}

#[derive(Debug)]
pub struct Proof<'a> {
    leaf: Leaf,
    index: u16,
    siblings: [Hash; MAX_DEPTH],
    depth: usize,
    evidence: Evidence<'a>,
}

impl<'a> Proof<'a> {
    /// Build a disclosure using random access to the original batch. The sibling
    /// subtrees partition all other leaves. Each leaf is fetched exactly once.
    pub fn from_leaves(
        index: u16,
        evidence: Evidence<'a>,
        mut read: impl FnMut(u16) -> Result<Leaf, Error>,
    ) -> Result<Self, Error> {
        let count = evidence.header().count;
        if index >= count {
            return Err(merkle::Error::IndexOutOfBounds.into());
        }
        let mut path = [[0; 48]; MAX_DEPTH];
        let mut depth = 0;
        let (mut start, mut end) = (0, count);
        let mut buf = [0; MAX_LEAF_BYTES];
        while end - start > 1 {
            let split = start + (end - start).next_power_of_two() / 2;
            let sibling = if index < split {
                let range = split..end;
                end = split;
                range
            } else {
                let range = start..split;
                start = split;
                range
            };
            let mut accumulator = Accumulator::new();
            for i in sibling {
                let len = read(i)?.encode(&mut buf)?;
                accumulator.push(&buf[..len])?;
            }
            path[depth] = accumulator.root()?;
            depth += 1;
        }
        path[..depth].reverse();
        Self::new(read(index)?, index, &path[..depth], evidence)
    }

    pub fn new(
        leaf: Leaf,
        index: u16,
        path: &[Hash],
        evidence: Evidence<'a>,
    ) -> Result<Self, Error> {
        let mut siblings = [[0; 48]; MAX_DEPTH];
        siblings
            .get_mut(..path.len())
            .ok_or(Error::InvalidEnvelope)?
            .copy_from_slice(path);
        let proof = Self {
            leaf,
            index,
            siblings,
            depth: path.len(),
            evidence,
        };
        let mut buf = [0; MAX_LEAF_BYTES];
        let len = leaf.encode(&mut buf)?;
        proof.check(&buf[..len])?;
        Ok(proof)
    }

    pub fn leaf(&self) -> &Leaf {
        &self.leaf
    }
    pub fn index(&self) -> u16 {
        self.index
    }
    pub fn siblings(&self) -> &[Hash] {
        &self.siblings[..self.depth]
    }
    pub fn evidence(&self) -> &Evidence<'a> {
        &self.evidence
    }

    fn check(&self, bytes: &[u8]) -> Result<(), Error> {
        let h = self.evidence.header();
        if self.leaf.device_id != h.keys.device_id {
            return Err(Error::DeviceMismatch);
        }
        if h.first_sequence
            .checked_add(self.index.into())
            .ok_or(Error::SequenceOverflow)?
            != self.leaf.sequence
        {
            return Err(Error::SequenceMismatch);
        }
        merkle::verify_inclusion(&h.root, bytes, self.index, h.count, self.siblings())?;
        Ok(())
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, Error> {
        let mut leaf = [0; MAX_LEAF_BYTES];
        let len = self.leaf.encode(&mut leaf)?;
        let mut w = Writer::new(out);
        w.array(4)?;
        w.bytes(&leaf[..len])?;
        w.uint(self.index.into())?;
        w.array(self.depth as u64)?;
        for hash in self.siblings() {
            w.bytes(hash)?;
        }
        self.evidence.write(&mut w)?;
        Ok(w.len())
    }

    pub fn decode(input: &'a [u8], expected: Suite) -> Result<Self, Error> {
        let mut r = Reader::new(input);
        r.array(4)?;
        let bytes = r.slice()?;
        let leaf = Leaf::decode(bytes)?;
        let index = r.small()?;
        let depth = usize::try_from(r.major(4)?).map_err(|_| Error::InvalidEnvelope)?;
        let mut siblings = [[0; 48]; MAX_DEPTH];
        for hash in siblings.get_mut(..depth).ok_or(Error::InvalidEnvelope)? {
            *hash = *r.fixed()?;
        }
        let evidence = Evidence::read(&mut r, expected)?;
        r.finish()?;
        let proof = Self {
            leaf,
            index,
            siblings,
            depth,
            evidence,
        };
        proof.check(bytes)?;
        Ok(proof)
    }
}

pub const DEFAULT_DEADLINE_SECS: u64 = 60;

/// One device, one key set, one contiguous range. Time comes from a monotonic
/// clock, independently of the timestamps inside the leaves.
pub struct Batch {
    keys: Keys,
    first_sequence: u64,
    tree: Accumulator,
    deadline_secs: u64,
    started: Option<u64>,
    last_time: u64,
    closed: bool,
}

impl Batch {
    pub fn new(keys: Keys, first_sequence: u64, deadline_secs: u64) -> Result<Self, Error> {
        if first_sequence == 0 {
            return Err(Error::SequenceZero);
        }
        if deadline_secs == 0 {
            return Err(Error::DeadlineReached);
        }
        Ok(Self {
            keys,
            first_sequence,
            tree: Accumulator::new(),
            deadline_secs,
            started: None,
            last_time: 0,
            closed: false,
        })
    }

    pub fn len(&self) -> u16 {
        self.tree.len()
    }
    pub fn is_empty(&self) -> bool {
        self.tree.is_empty()
    }
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Call on timer ticks and before key rotation, including when idle.
    pub fn poll(&mut self, now: u64, active: Keys) -> Result<bool, Error> {
        if now < self.last_time {
            return Err(Error::ClockRollback);
        }
        self.last_time = now;
        if active != self.keys || self.started.is_some_and(|t| now - t >= self.deadline_secs) {
            self.closed = true;
        }
        Ok(self.closed)
    }

    /// Returns true if this leaf completes the batch.
    pub fn push(&mut self, leaf: &Leaf, active: Keys, now: u64) -> Result<bool, Error> {
        if leaf.device_id != self.keys.device_id || active.device_id != self.keys.device_id {
            return Err(Error::DeviceMismatch);
        }
        if self.closed {
            return Err(Error::BatchClosed);
        }
        if self.poll(now, active)? {
            return Err(if active != self.keys {
                Error::KeyMismatch
            } else {
                Error::DeadlineReached
            });
        }
        let expected = self
            .first_sequence
            .checked_add(self.len().into())
            .ok_or(Error::SequenceOverflow)?;
        if leaf.sequence != expected {
            return Err(Error::SequenceMismatch);
        }
        let mut bytes = [0; MAX_LEAF_BYTES];
        let len = leaf.encode(&mut bytes)?;
        self.tree.push(&bytes[..len])?;
        self.started.get_or_insert(now);
        self.closed = self.len() == MAX_LEAVES || expected == u64::MAX;
        Ok(self.closed)
    }

    /// Freeze the header for signing. Repeated flushes return identical bytes.
    pub fn flush(&mut self) -> Result<Header, Error> {
        let root = self.tree.root()?;
        self.closed = true;
        Ok(Header {
            keys: self.keys,
            first_sequence: self.first_sequence,
            count: self.len(),
            root,
            suite: Suite::Hybrid,
        })
    }
}
