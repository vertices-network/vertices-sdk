use super::*;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use vertices_core::batch::{MAX_LEAF_BYTES, Proof};

const READING: u8 = 1;
const SEALED: u8 = 2;
const ACK: u8 = 3;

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
        if index >= evidence.header().count {
            return Err(Error::InvalidState);
        }
        Ok(Proof::from_leaves(index, evidence, |i| {
            Leaf::decode(&self.leaves[usize::from(i)])
        })?)
    }
}

pub struct Journal<C> {
    file: File,
    checkpoint: C,
    head: Head,
    initial: Head,
    state: State,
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
            state: State::new(device, Some(first), deadline),
        };
        while let Some(record) = read_record(&mut journal.file)? {
            journal.replay(&record)?;
            journal.head = journal.head.extend(&record)?;
        }
        if journal.head != journal.checkpoint.load()? {
            return Err(Error::CheckpointMismatch);
        }
        if let Some(batch) = &mut journal.state.batch {
            batch.flush()?;
        }
        Ok(journal)
    }

    fn persist(&mut self, record: &[u8]) -> Result<(), Error> {
        // State has already moved forward. On any failure force a fresh replay
        // before any further use, including publication or acknowledgement.
        self.state.failed = true;
        let next = self.head.extend(record)?;
        let len = u16::try_from(record.len()).map_err(|_| Error::Corrupt)?;
        self.file.write_all(&len.to_be_bytes())?;
        self.file.write_all(record)?;
        self.file.sync_all()?;
        self.checkpoint.advance(self.head, next)?;
        self.head = next;
        self.state.failed = false;
        Ok(())
    }

    /// The caller can discard its leaf only after this succeeds.
    pub fn append(&mut self, leaf: &Leaf, keys: Keys, now: u64) -> Result<bool, Error> {
        self.state.ready()?;
        let mut bytes = [0; MAX_LEAF_BYTES];
        let n = leaf.encode(&mut bytes)?;
        let record = [
            &[READING][..],
            &keys.epoch.to_be_bytes(),
            &keys.key_set_id,
            &bytes[..n],
        ]
        .concat();
        let closed = self.state.stage(leaf, keys, now)?;
        self.persist(&record)?;
        Ok(closed)
    }

    /// On a timer tick or rotation, return a header if signing is due.
    pub fn poll(&mut self, now: u64, active: Keys) -> Result<Option<Header>, Error> {
        self.state.poll(now, active)
    }

    pub fn flush(&mut self) -> Result<Header, Error> {
        self.state.flush()
    }

    /// Accept only the signer's output for the frozen header. Signature
    /// verification belongs to the caller's trusted signing layer.
    pub fn seal(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.state.ready()?;
        self.state.set_evidence(bytes)?;
        self.persist(&[&[SEALED][..], bytes].concat())
    }

    pub fn pending_publication(&self) -> Result<Option<&[u8]>, Error> {
        self.state.pending_publication()
    }

    /// Supply the SHA-384 digest of the bytes confirmed by the publisher.
    pub fn acknowledge(&mut self, digest: Hash) -> Result<(), Error> {
        self.state.ready()?;
        self.state.clear(&digest)?;
        self.persist(&[&[ACK][..], &digest].concat())
    }

    /// Recover canonical leaves and sealed evidence after acknowledgement.
    /// Rescan the log and validate the checkpoint before returning any bytes.
    pub fn archived_batch(&mut self, first_sequence: u64) -> Result<Option<Archive>, Error> {
        self.state.ready()?;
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
                    device_id: self.state.device,
                    epoch: u32::from_be_bytes(rest[..4].try_into().map_err(|_| Error::Corrupt)?),
                    key_set_id: rest[4..52].try_into().map_err(|_| Error::Corrupt)?,
                };
                self.state.stage(&Leaf::decode(&rest[52..])?, keys, 0)?;
            }
            [SEALED, bytes @ ..] => {
                self.flush()?;
                self.state.set_evidence(bytes)?;
            }
            [ACK, digest @ ..] => self.state.clear(digest)?,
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
