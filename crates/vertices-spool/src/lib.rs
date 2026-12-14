#![forbid(unsafe_code)]

//! Append-only host spool for one device. A separate, rollback-resistant
//! checkpoint is mandatory. The file alone cannot prove freshness.
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use vertices_core::{
    Error as ProtocolError,
    batch::{
        Batch, Evidence, Header, Keys, Leaf, MAX_EVIDENCE_BYTES, MAX_LEAF_BYTES, Proof, Suite,
    },
    merkle::{Accumulator, Hash, MAX_DEPTH},
    sha384,
};

const READING: u8 = 1;
const SEALED: u8 = 2;
const ACK: u8 = 3;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Protocol(ProtocolError),
    InvalidState,
    Corrupt,
    CheckpointMismatch,
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<ProtocolError> for Error {
    fn from(e: ProtocolError) -> Self {
        Self::Protocol(e)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Head {
    pub revision: u64,
    pub digest: Hash,
}
impl Head {
    /// Provision this value once. Never reset a missing checkpoint on boot.
    pub fn initial(device: [u8; 16], first: u64) -> Self {
        Self {
            revision: 0,
            digest: sha384(
                &[
                    b"vertices.network/spool".as_slice(),
                    &device,
                    &first.to_be_bytes(),
                ]
                .concat(),
            ),
        }
    }

    fn extend(self, record: &[u8]) -> Result<Self, Error> {
        Ok(Self {
            revision: self.revision.checked_add(1).ok_or(Error::Corrupt)?,
            digest: sha384(&[self.digest.as_slice(), record].concat()),
        })
    }
}

/// Implementations must atomically compare-and-advance in durable trusted
/// storage and reject stale revisions. Use a separate checkpoint per device.
pub trait Checkpoint {
    fn load(&self) -> io::Result<Head>;
    fn advance(&mut self, previous: Head, next: Head) -> io::Result<()>;
}

pub struct Archive {
    pub leaves: Vec<Vec<u8>>,
    pub evidence: Vec<u8>,
}

impl Archive {
    /// Disclose a single archived reading. The sibling subtrees partition the
    /// remaining leaves, so building a path hashes each of them once.
    pub fn proof(&self, index: u16) -> Result<Proof<'_>, Error> {
        let evidence = Evidence::decode(&self.evidence, Suite::Hybrid)?;
        if self.leaves.len() != usize::from(evidence.header().count) {
            return Err(Error::Corrupt);
        }
        let leaf = Leaf::decode(
            self.leaves
                .get(usize::from(index))
                .ok_or(Error::InvalidState)?,
        )?;
        let mut path = Vec::with_capacity(MAX_DEPTH);
        let mut subtree = self.leaves.as_slice();
        let mut offset = usize::from(index);
        while subtree.len() > 1 {
            let split = subtree.len().next_power_of_two() / 2;
            let (left, right) = subtree.split_at(split);
            let sibling = if offset < split {
                subtree = left;
                right
            } else {
                subtree = right;
                offset -= split;
                left
            };
            let mut accumulator = Accumulator::new();
            for bytes in sibling {
                accumulator.push(bytes).map_err(ProtocolError::from)?;
            }
            path.push(accumulator.root().map_err(ProtocolError::from)?);
        }
        path.reverse();
        Ok(Proof::new(leaf, index, &path, evidence)?)
    }
}

pub struct Journal<C> {
    file: File,
    checkpoint: C,
    head: Head,
    initial: Head,
    device: [u8; 16],
    next: Option<u64>,
    deadline: u64,
    batch: Option<Batch>,
    sealed: Option<Vec<u8>>,
    failed: bool,
}

impl<C: Checkpoint> Journal<C> {
    /// Replay and check the entire log. Close any interrupted batch because its
    /// previous monotonic clock cannot safely be compared with the new one.
    pub fn open(
        path: &Path,
        device: [u8; 16],
        first: u64,
        deadline: u64,
        checkpoint: C,
    ) -> Result<Self, Error> {
        if first == 0 || deadline == 0 {
            return Err(Error::InvalidState);
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .read(true)
            .open(path)?;
        file.try_lock().map_err(io::Error::from)?;
        #[cfg(unix)]
        File::open(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?
        .sync_all()?;
        let mut journal = Self {
            file,
            checkpoint,
            head: Head::initial(device, first),
            initial: Head::initial(device, first),
            device,
            next: Some(first),
            deadline,
            batch: None,
            sealed: None,
            failed: false,
        };
        while let Some(record) = read_record(&mut journal.file)? {
            journal.replay(&record)?;
            journal.head = journal.head.extend(&record)?;
        }
        if journal.head != journal.checkpoint.load()? {
            return Err(Error::CheckpointMismatch);
        }
        if let Some(batch) = &mut journal.batch {
            batch.flush()?;
        }
        Ok(journal)
    }

    fn ready(&self) -> Result<(), Error> {
        if self.failed {
            return Err(Error::InvalidState);
        }
        Ok(())
    }

    fn persist(&mut self, record: &[u8]) -> Result<(), Error> {
        // State has already moved forward. On any failure force a fresh replay
        // before any further use, including publication or acknowledgement.
        self.failed = true;
        let next = self.head.extend(record)?;
        let len = u16::try_from(record.len()).map_err(|_| Error::Corrupt)?;
        self.file.write_all(&len.to_be_bytes())?;
        self.file.write_all(record)?;
        self.file.sync_all()?;
        self.checkpoint.advance(self.head, next)?;
        self.head = next;
        self.failed = false;
        Ok(())
    }

    fn stage(&mut self, leaf: &Leaf, keys: Keys, now: u64) -> Result<bool, Error> {
        if self.sealed.is_some() || keys.device_id != self.device || leaf.device_id != self.device {
            return Err(Error::InvalidState);
        }
        if Some(leaf.sequence) != self.next {
            return Err(Error::Protocol(ProtocolError::SequenceMismatch));
        }
        let closed = match self.batch.as_mut() {
            Some(batch) => batch.push(leaf, keys, now)?,
            None => {
                let mut batch = Batch::new(keys, leaf.sequence, self.deadline)?;
                let closed = batch.push(leaf, keys, now)?;
                self.batch = Some(batch);
                closed
            }
        };
        self.next = leaf.sequence.checked_add(1);
        Ok(closed)
    }

    /// The caller can discard its leaf only after this succeeds.
    pub fn append(&mut self, leaf: &Leaf, keys: Keys, now: u64) -> Result<bool, Error> {
        self.ready()?;
        let mut bytes = [0; MAX_LEAF_BYTES];
        let n = leaf.encode(&mut bytes)?;
        let record = [
            &[READING][..],
            &keys.epoch.to_be_bytes(),
            &keys.key_set_id,
            &bytes[..n],
        ]
        .concat();
        let closed = self.stage(leaf, keys, now)?;
        self.persist(&record)?;
        Ok(closed)
    }

    /// On a timer tick or rotation, return a header if signing is due.
    pub fn poll(&mut self, now: u64, active: Keys) -> Result<Option<Header>, Error> {
        self.ready()?;
        if self.sealed.is_some() {
            return Ok(None);
        }
        if let Some(batch) = &mut self.batch
            && batch.poll(now, active)?
        {
            return Ok(Some(batch.flush()?));
        }
        Ok(None)
    }

    pub fn flush(&mut self) -> Result<Header, Error> {
        self.ready()?;
        if self.sealed.is_some() {
            return Err(Error::InvalidState);
        }
        Ok(self.batch.as_mut().ok_or(Error::InvalidState)?.flush()?)
    }

    fn set_evidence(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let evidence = Evidence::decode(bytes, Suite::Hybrid)?;
        let batch = self.batch.as_mut().ok_or(Error::InvalidState)?;
        if self.sealed.is_some() || !batch.is_closed() || *evidence.header() != batch.flush()? {
            return Err(Error::InvalidState);
        }
        self.sealed = Some(bytes.to_vec());
        Ok(())
    }

    /// Accept only the signer's output for the frozen header. Signature
    /// verification belongs to the caller's trusted signing layer.
    pub fn seal(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.ready()?;
        self.set_evidence(bytes)?;
        self.persist(&[&[SEALED][..], bytes].concat())
    }

    pub fn pending_publication(&self) -> Result<Option<&[u8]>, Error> {
        self.ready()?;
        Ok(self.sealed.as_deref())
    }

    fn clear(&mut self, digest: &[u8]) -> Result<(), Error> {
        let bytes = self.sealed.as_ref().ok_or(Error::InvalidState)?;
        if sha384(bytes) != digest {
            return Err(Error::InvalidState);
        }
        self.sealed = None;
        self.batch = None;
        Ok(())
    }

    /// Supply the SHA-384 digest of the bytes confirmed by the publisher.
    pub fn acknowledge(&mut self, digest: Hash) -> Result<(), Error> {
        self.ready()?;
        self.clear(&digest)?;
        self.persist(&[&[ACK][..], &digest].concat())
    }

    /// Recover canonical leaves and sealed evidence after acknowledgement.
    /// Rescan the log and validate the checkpoint before returning any bytes.
    pub fn archived_batch(&mut self, first_sequence: u64) -> Result<Option<Archive>, Error> {
        self.ready()?;
        self.file.rewind()?;
        let mut head = self.initial;
        let mut leaves = Vec::new();
        let mut result = None;
        while let Some(record) = read_record(&mut self.file)? {
            head = head.extend(&record)?;
            match record.as_slice() {
                [READING, rest @ ..] if rest.len() >= 52 => {
                    if leaves.len() == usize::from(vertices_core::merkle::MAX_LEAVES) {
                        return Err(Error::Corrupt);
                    }
                    leaves.push(rest[52..].to_vec());
                }
                [SEALED, evidence @ ..] => {
                    if Evidence::decode(evidence, Suite::Hybrid)?
                        .header()
                        .first_sequence
                        == first_sequence
                    {
                        result = Some(Archive {
                            leaves: std::mem::take(&mut leaves),
                            evidence: evidence.to_vec(),
                        });
                    }
                    leaves.clear();
                }
                [ACK, ..] => (),
                _ => return Err(Error::Corrupt),
            }
        }
        if head != self.head || head != self.checkpoint.load()? {
            return Err(Error::CheckpointMismatch);
        }
        Ok(result)
    }

    fn replay(&mut self, record: &[u8]) -> Result<(), Error> {
        match record {
            [READING, rest @ ..] if rest.len() >= 52 => {
                let keys = Keys {
                    device_id: self.device,
                    epoch: u32::from_be_bytes(rest[..4].try_into().map_err(|_| Error::Corrupt)?),
                    key_set_id: rest[4..52].try_into().map_err(|_| Error::Corrupt)?,
                };
                self.stage(&Leaf::decode(&rest[52..])?, keys, 0)?;
            }
            [SEALED, bytes @ ..] => {
                self.flush()?;
                self.set_evidence(bytes)?;
            }
            [ACK, digest @ ..] => self.clear(digest)?,
            _ => return Err(Error::Corrupt),
        }
        Ok(())
    }
}

fn read_record(file: &mut File) -> Result<Option<Vec<u8>>, Error> {
    let mut prefix = [0; 2];
    if file.read(&mut prefix[..1])? == 0 {
        return Ok(None);
    }
    file.read_exact(&mut prefix[1..])?;
    let len = usize::from(u16::from_be_bytes(prefix));
    if !(1..=MAX_EVIDENCE_BYTES + 1).contains(&len) {
        return Err(Error::Corrupt);
    }
    let mut bytes = vec![0; len];
    file.read_exact(&mut bytes)?;
    Ok(Some(bytes))
}
