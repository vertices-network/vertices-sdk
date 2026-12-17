#![forbid(unsafe_code)]
//! Single-writer host archive for one independently enrolled device epoch.
//! Each contiguous batch becomes one immutable file before an ACK is signed.
//! Use a private, trusted local filesystem that supports hard links, locks
//! and directory sync. External deletion and rollback require separate protection.
//! No socket, dashboard, transport framing or MCU dependency is required.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use vertices_core::{
    batch::{Batch, Evidence, Leaf, MAX_LEAF_BYTES, Suite},
    enrollment::{Enrollment, Status},
    sha384,
};
use vertices_crypto::{Ed25519Signer, hybrid::TrustStore, receipt};
use vertices_crypto_host::HostVerifier;

/// Limit an incoming archive record before allocating or decoding it.
pub const MAX_RECORD: usize = 16 * 1024 * 1024;
const MAGIC: &[u8] = b"VTX1";

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Invalid,
    WrongEnrollment,
    Gap { expected: u64, received: u64 },
    Conflict,
    Signing,
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// The exact content committed by a leaf, including non-text payloads.
pub struct Reading<'a> {
    pub leaf: Leaf,
    pub payload: &'a [u8],
    pub uri: &'a [u8],
}

/// A local archive encoding, separate from the SDK's canonical signed CBOR.
/// Each field has a four-byte big-endian size. No input is trusted until accepted.
pub fn encode(evidence: &[u8], rows: &[Reading<'_>]) -> Result<Vec<u8>, Error> {
    fn field(out: &mut Vec<u8>, value: &[u8]) -> Result<(), Error> {
        if value.len().saturating_add(4) > MAX_RECORD - out.len() {
            return Err(Error::Invalid);
        }
        out.extend_from_slice(&(value.len() as u32).to_be_bytes());
        out.extend_from_slice(value);
        Ok(())
    }
    let signed = Evidence::decode(evidence, Suite::Hybrid).map_err(|_| Error::Invalid)?;
    if rows.len() != usize::from(signed.header().count) {
        return Err(Error::Invalid);
    }
    let mut out = MAGIC.to_vec();
    field(&mut out, evidence)?;
    let mut buf = [0; MAX_LEAF_BYTES];
    for r in rows {
        let n = r.leaf.encode(&mut buf).map_err(|_| Error::Invalid)?;
        field(&mut out, &buf[..n])?;
        field(&mut out, r.payload)?;
        field(&mut out, r.uri)?;
    }
    Ok(out)
}

fn field<'a>(input: &mut &'a [u8]) -> Result<&'a [u8], Error> {
    let (size, rest) = input.split_first_chunk::<4>().ok_or(Error::Invalid)?;
    *input = rest;
    input
        .split_off(..u32::from_be_bytes(*size) as usize)
        .ok_or(Error::Invalid)
}

struct Verified<'a> {
    evidence: &'a [u8],
    first: u64,
    next: Option<u64>,
}

fn verify<'a>(pin: &Enrollment<'_>, record: &'a [u8]) -> Result<Verified<'a>, Error> {
    if record.len() > MAX_RECORD {
        return Err(Error::Invalid);
    }
    let mut data = record.strip_prefix(MAGIC).ok_or(Error::Invalid)?;
    let evidence = field(&mut data)?;
    let signed = Evidence::decode(evidence, Suite::Hybrid).map_err(|_| Error::Invalid)?;
    TrustStore::new(&[*pin])
        .and_then(|t| t.verify_evidence(&signed, &HostVerifier))
        .map_err(|_| Error::Invalid)?;
    let h = signed.header();
    let mut batch = Batch::new(h.keys, h.first_sequence, 1).map_err(|_| Error::Invalid)?;
    for _ in 0..h.count {
        let leaf = Leaf::decode(field(&mut data)?).map_err(|_| Error::Invalid)?;
        let payload = field(&mut data)?;
        let uri = field(&mut data)?;
        if payload.is_empty()
            || leaf.payload_hash != sha384(payload)
            || leaf.metadata_uri_hash != sha384(uri)
        {
            return Err(Error::Invalid);
        }
        batch.push(&leaf, h.keys, 0).map_err(|_| Error::Invalid)?;
    }
    if !data.is_empty() || batch.flush().as_ref() != Ok(h) {
        return Err(Error::Invalid);
    }
    Ok(Verified {
        evidence,
        first: h.first_sequence,
        next: h.first_sequence.checked_add(h.count.into()),
    })
}

#[derive(Debug)]
pub struct Receipt {
    pub first: u64,
    pub duplicate: bool,
    pub signature: [u8; 64],
}

/// A single contiguous stream. Opening rechecks every committed file and
/// reconstructs the cursor. A dangling staging file is never a commit.
pub struct Receiver<'a> {
    dir: PathBuf,
    _lock: File,
    pin: Enrollment<'a>,
    next: Option<u64>,
}

fn read_record(path: &Path) -> Result<Vec<u8>, Error> {
    let mut record = Vec::new();
    File::open(path)?
        .take(MAX_RECORD as u64 + 1)
        .read_to_end(&mut record)?;
    if record.len() > MAX_RECORD {
        return Err(Error::Invalid);
    }
    Ok(record)
}

impl<'a> Receiver<'a> {
    /// Explicit provisioning only. The parent must exist and the directory must be new.
    pub fn create(path: &Path, pin: Enrollment<'a>) -> Result<Self, Error> {
        let id = identity(&pin)?;
        fs::create_dir(path)?;
        let mut f = File::create_new(path.join("enrollment"))?;
        f.write_all(&id)?;
        f.sync_all()?;
        File::open(path)?.sync_all()?;
        File::open(path.canonicalize()?.parent().ok_or(Error::Invalid)?)?.sync_all()?;
        Self::open(path, pin)
    }

    /// Never initialize missing state implicitly during recovery.
    pub fn open(path: &Path, pin: Enrollment<'a>) -> Result<Self, Error> {
        let dir = path.canonicalize()?;
        let lock = File::open(dir.join("enrollment"))?;
        lock.try_lock().map_err(io::Error::from)?;
        if fs::read(dir.join("enrollment"))? != identity(&pin)? {
            return Err(Error::WrongEnrollment);
        }
        let mut files = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let name = entry?.file_name();
            if name != "enrollment" && name != "pending" {
                files.push(name);
            }
        }
        files.sort();
        let mut next = Some(pin.first_sequence);
        for name in files {
            let bytes = read_record(&dir.join(&name))?;
            let batch = verify(&pin, &bytes)?;
            if next != Some(batch.first) || dir.join(name) != file_path(&dir, batch.first) {
                return Err(Error::Conflict);
            }
            next = batch.next;
        }
        File::open(&dir)?.sync_all()?;
        Ok(Self {
            dir,
            _lock: lock,
            pin,
            next,
        })
    }

    pub fn next_sequence(&self) -> Option<u64> {
        self.next
    }

    /// Reject gaps, overlaps and altered retries. A failed signer or lost ACK
    /// leaves the durable record available for a byte-identical retry.
    pub fn accept(&mut self, record: &[u8], signer: &impl Ed25519Signer) -> Result<Receipt, Error> {
        let batch = verify(&self.pin, record)?;
        let first = batch.first;
        let path = file_path(&self.dir, first);
        if let Some(expected) = self.next
            && first > expected
        {
            return Err(Error::Gap {
                expected,
                received: first,
            });
        }
        let duplicate = path.try_exists()?;
        if duplicate {
            if read_record(&path)? != record {
                return Err(Error::Conflict);
            }
        } else {
            if Some(first) != self.next {
                return Err(Error::Conflict);
            }
            let staging = self.dir.join("pending");
            // A crash after linking can leave two names for the same inode.
            // Always unlink the staging name before writing a fresh record.
            if staging.try_exists()? {
                fs::remove_file(&staging)?;
            }
            let mut f = File::create_new(&staging)?;
            f.write_all(record)?;
            f.sync_all()?;
            fs::hard_link(&staging, &path)?;
            fs::remove_file(staging)?;
        }
        // Repeat the sync on retries in case a previous sync failed.
        File::open(&self.dir)?.sync_all()?;
        if Some(first) == self.next {
            self.next = batch.next;
        }
        let signature = receipt::sign(signer, batch.evidence).map_err(|_| Error::Signing)?;
        Ok(Receipt {
            first,
            duplicate,
            signature,
        })
    }
}

fn file_path(dir: &Path, first: u64) -> PathBuf {
    dir.join(format!("{first:020}.batch"))
}

fn identity(pin: &Enrollment<'_>) -> Result<Vec<u8>, Error> {
    pin.validate().map_err(|_| Error::WrongEnrollment)?;
    if pin.status == Status::Revoked {
        return Err(Error::WrongEnrollment);
    }
    let mut id = pin.device_id.to_vec();
    id.extend_from_slice(&pin.epoch.to_be_bytes());
    id.extend_from_slice(&pin.keys().key_set_id);
    id.extend_from_slice(&pin.first_sequence.to_be_bytes());
    Ok(id)
}
