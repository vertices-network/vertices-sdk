//! Single-device, append-only demo ledger. Local storage is trusted. The
//! digest chain detects torn or corrupted records, not malicious rollback.
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};
use vertices_core::{
    batch::Proof,
    merkle::{Hash, MAX_LEAVES},
    sha384,
};

const MAGIC: &[u8] = b"vertices.network/ingestion\0";

struct Range {
    header: Hash,
    count: u16,
    seen: [u64; 4],
}

#[derive(Default)]
struct Ledger {
    batches: BTreeMap<u64, Range>,
}

impl Ledger {
    /// A signed range advances the cursor once. Each of its leaves can then
    /// be disclosed independently, even after the next batch has arrived.
    fn record(
        &mut self,
        first: u64,
        count: u16,
        index: u16,
        header: Hash,
    ) -> Result<&'static str, String> {
        if first == 0
            || index >= count
            || count > MAX_LEAVES
            || first.checked_add(u64::from(count - 1)).is_none()
        {
            return Err("invalid ingestion range".into());
        }
        let status = if let Some(previous) = self.batches.get(&first) {
            if previous.header != header || previous.count != count {
                return Err("conflicting batch for accepted range".into());
            }
            "additional disclosure"
        } else {
            if let Some((&start, latest)) = self.batches.last_key_value()
                && start.checked_add(u64::from(latest.count)) != Some(first)
            {
                return Err("batch overlaps an accepted range or leaves a gap".into());
            }
            "new batch"
        };
        let batch = self.batches.entry(first).or_insert(Range {
            header,
            count,
            seen: [0; 4],
        });
        let word = &mut batch.seen[usize::from(index / 64)];
        let bit = 1u64 << (index % 64);
        if *word & bit != 0 {
            return Err("duplicate reading".into());
        }
        *word |= bit;
        Ok(status)
    }
}

// One record is the first sequence, count, index and canonical header digest,
// followed by SHA-384(previous digest || record). Signatures can be randomized.
const BODY: usize = 8 + 2 + 2 + 48;
const SIZE: usize = BODY + 48;

fn append(path: &Path, proof: &Proof<'_>, initial: u64) -> Result<&'static str, io::Error> {
    let header = proof.evidence().header();
    let invalid = |s| io::Error::new(io::ErrorKind::InvalidData, s);
    let mut options = OpenOptions::new();
    options.read(true).append(true);
    let (mut file, new) = match options.open(path) {
        Ok(file) => (file, false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if header.first_sequence != initial {
                return Err(invalid("first batch must start at the pinned sequence"));
            }
            // Only a newly created file can start a ledger. A truncated file
            // must never silently reset replay protection.
            (options.create_new(true).open(path)?, true)
        }
        Err(e) => return Err(e),
    };
    file.lock()?;
    let prefix = [MAGIC, header.keys.device_id.as_slice()].concat();
    let mut prev = sha384(&prefix);
    let mut ledger = Ledger::default();
    if !new {
        let mut stored = vec![0; prefix.len()];
        file.read_exact(&mut stored)?;
        if stored != prefix {
            return Err(invalid("wrong device or ledger format"));
        }
        let mut row = [0; SIZE];
        while file.read(&mut row[..1])? != 0 {
            file.read_exact(&mut row[1..])?;
            prev = sha384(&[prev.as_slice(), &row[..BODY]].concat());
            if row[BODY..] != prev {
                return Err(invalid("corrupt ingestion ledger"));
            }
            let first = u64::from_be_bytes(row[..8].try_into().unwrap());
            let count = u16::from_be_bytes(row[8..10].try_into().unwrap());
            let index = u16::from_be_bytes(row[10..12].try_into().unwrap());
            ledger
                .record(first, count, index, row[12..BODY].try_into().unwrap())
                .map_err(|_| invalid("inconsistent ingestion history"))?;
        }
        if ledger.batches.is_empty() {
            return Err(invalid("incomplete ingestion ledger"));
        }
    }
    let digest = sha384(proof.evidence().signing_bytes());
    let status = ledger
        .record(header.first_sequence, header.count, proof.index(), digest)
        .map_err(io::Error::other)?;
    let mut row = [0; SIZE];
    row[..8].copy_from_slice(&header.first_sequence.to_be_bytes());
    row[8..10].copy_from_slice(&header.count.to_be_bytes());
    row[10..12].copy_from_slice(&proof.index().to_be_bytes());
    row[12..BODY].copy_from_slice(&digest);
    let checksum = sha384(&[prev.as_slice(), &row[..BODY]].concat());
    row[BODY..].copy_from_slice(&checksum);
    if new {
        file.write_all(&prefix)?;
    }
    file.write_all(&row)?;
    file.sync_all()?;
    #[cfg(unix)]
    if new {
        File::open(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?
        .sync_all()?;
    }
    Ok(status)
}

pub(super) fn accept(path: &Path, proof: &Proof<'_>, initial: u64) -> Result<&'static str, String> {
    append(path, proof, initial).map_err(|e| format!("ingestion {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_batch_and_sequence_exhaustion() {
        let mut ledger = Ledger::default();
        let first = u64::MAX - u64::from(MAX_LEAVES - 1);
        assert!(ledger.record(first + 1, MAX_LEAVES, 0, [0; 48]).is_err());
        for index in (0..MAX_LEAVES).rev() {
            ledger.record(first, MAX_LEAVES, index, [0; 48]).unwrap();
            assert!(ledger.record(first, MAX_LEAVES, index, [0; 48]).is_err());
        }
        assert!(ledger.record(1, 1, 0, [1; 48]).is_err());
    }
}
