#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

//! Optional batch retention, independent of the signing provider and transport.
//! Disable default features for allocation-free RAM, NOR and custom journals.
//! Use [`RamJournal`] for a disposable session or [`flash::FlashJournal`] for
//! crash recovery with an independent trusted checkpoint.

use sha2::{Digest, Sha384};
use vertices_core::{
    Error as ProtocolError,
    batch::{Batch, Evidence, Header, Keys, Leaf, MAX_EVIDENCE_BYTES, Suite},
    merkle::Hash,
    sha384,
};

pub mod flash;
mod journal;
mod ram;
pub use journal::{
    BatchJournal, BatchStorage, CURSOR_BYTES, Cursor, CursorStore, DATA_BYTES, Reading, SLOT_BYTES,
};
pub use ram::{RamJournal, RamStorage, VolatileCursor};
#[cfg(feature = "std")]
mod host;
#[cfg(feature = "std")]
pub use host::{Archive, Checkpoint, Journal};

#[derive(Debug)]
pub enum Error {
    #[cfg(feature = "std")]
    Io(std::io::Error),
    Storage,
    Geometry,
    ReadingTooLarge,
    Protocol(ProtocolError),
    InvalidState,
    Corrupt,
    CheckpointMismatch,
}
#[cfg(feature = "std")]
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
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
            digest: Sha384::new()
                // Persisted journal domain. Changing it would invalidate existing checkpoints.
                .chain_update(b"vertices.network/spool")
                .chain_update(device)
                .chain_update(first.to_be_bytes())
                .finalize()
                .into(),
        }
    }

    fn extend(self, record: &[u8]) -> Result<Self, Error> {
        Ok(Self {
            revision: self.revision.checked_add(1).ok_or(Error::Corrupt)?,
            digest: Sha384::new()
                .chain_update(self.digest)
                .chain_update(record)
                .finalize()
                .into(),
        })
    }
}

// Shared lifecycle. Storage adapters publish state only after their commit point.
struct State {
    device: [u8; 16],
    next: Option<u64>,
    deadline: u64,
    batch: Option<Batch>,
    sealed: [u8; MAX_EVIDENCE_BYTES],
    sealed_len: usize,
    failed: bool,
}

impl State {
    fn new(device: [u8; 16], next: Option<u64>, deadline: u64) -> Self {
        Self {
            device,
            next,
            deadline,
            batch: None,
            sealed: [0; MAX_EVIDENCE_BYTES],
            sealed_len: 0,
            failed: false,
        }
    }

    fn ready(&self) -> Result<(), Error> {
        if self.failed {
            return Err(Error::InvalidState);
        }
        Ok(())
    }

    fn stage(&mut self, leaf: &Leaf, keys: Keys, now: u64) -> Result<bool, Error> {
        if self.sealed_len != 0 || keys.device_id != self.device || leaf.device_id != self.device {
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

    /// On a timer tick or rotation, return a header if signing is due.
    pub fn poll(&mut self, now: u64, active: Keys) -> Result<Option<Header>, Error> {
        self.ready()?;
        if self.sealed_len != 0 {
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
        if self.sealed_len != 0 {
            return Err(Error::InvalidState);
        }
        Ok(self.batch.as_mut().ok_or(Error::InvalidState)?.flush()?)
    }

    fn validate_evidence(batch: &mut Option<Batch>, bytes: &[u8]) -> Result<(), Error> {
        let evidence = Evidence::decode(bytes, Suite::Hybrid)?;
        let batch = batch.as_mut().ok_or(Error::InvalidState)?;
        if !batch.is_closed() || *evidence.header() != batch.flush()? {
            return Err(Error::InvalidState);
        }
        Ok(())
    }

    fn set_evidence(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.sealed_len != 0 {
            return Err(Error::InvalidState);
        }
        Self::validate_evidence(&mut self.batch, bytes)?;
        self.sealed[..bytes.len()].copy_from_slice(bytes);
        self.sealed_len = bytes.len();
        Ok(())
    }

    pub fn pending_publication(&self) -> Result<Option<&[u8]>, Error> {
        self.ready()?;
        Ok((self.sealed_len != 0).then_some(&self.sealed[..self.sealed_len]))
    }

    fn clear(&mut self, digest: &[u8]) -> Result<(), Error> {
        let bytes = self.pending_publication()?.ok_or(Error::InvalidState)?;
        if sha384(bytes) != digest {
            return Err(Error::InvalidState);
        }
        self.sealed_len = 0;
        self.batch = None;
        Ok(())
    }
}
