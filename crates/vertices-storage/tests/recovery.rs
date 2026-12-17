#![cfg(feature = "std")]
use std::{cell::Cell, fs, io, path::PathBuf, rc::Rc};
use vertices_core::{PayloadCodec, batch::*, sha384};
use vertices_storage::{Checkpoint, Error, Head, Journal};

const KEYS: Keys = Keys {
    device_id: [3; 16],
    epoch: 1,
    key_set_id: [4; 48],
};

#[derive(Clone)]
struct TestCheckpoint {
    head: Rc<Cell<Head>>,
    fail: Rc<Cell<bool>>,
}

impl Checkpoint for TestCheckpoint {
    fn load(&self) -> io::Result<Head> {
        Ok(self.head.get())
    }
    fn advance(&mut self, previous: Head, next: Head) -> io::Result<()> {
        if self.fail.get() || self.head.get() != previous {
            return Err(io::Error::other("interrupted checkpoint"));
        }
        assert_eq!(next.revision, previous.revision + 1);
        self.head.set(next);
        Ok(())
    }
}

struct TestLog {
    path: PathBuf,
    checkpoint: TestCheckpoint,
}
impl TestLog {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("vertices-storage-{}-{name}", std::process::id()));
        fs::File::create_new(&path).unwrap();
        Self {
            path,
            checkpoint: TestCheckpoint {
                head: Rc::new(Cell::new(Head::initial(KEYS.device_id, 1))),
                fail: Rc::new(Cell::new(false)),
            },
        }
    }
    fn open(&self) -> Result<Journal<TestCheckpoint>, Error> {
        Journal::open(&self.path, KEYS.device_id, 1, 60, self.checkpoint.clone())
    }
}
impl Drop for TestLog {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn leaf(seq: u64) -> Leaf {
    Leaf::new(
        KEYS.device_id,
        seq,
        1,
        b"reading",
        PayloadCodec { id: 1, version: 1 },
        b"uri",
    )
    .unwrap()
}

// Test-only bytes exercise persistence. No signer is being simulated here.
fn encode(h: Header) -> Vec<u8> {
    let mut bytes = [0; MAX_HEADER_BYTES];
    let len = h.encode(&mut bytes).unwrap();
    let mut out = vec![0; MAX_EVIDENCE_BYTES];
    let n = Evidence::new(
        &bytes[..len],
        &[7; 64],
        &[8; PQ_SIGNATURE_BYTES],
        Suite::Hybrid,
    )
    .unwrap()
    .encode(&mut out)
    .unwrap();
    out.truncate(n);
    out
}

#[test]
fn reboot_during_collection_sealing_publication_and_ack() {
    let log = TestLog::new("recover");
    let mut j = log.open().unwrap();
    assert!(j.flush().is_err());
    j.append(&leaf(1), KEYS, 10).unwrap();
    j.append(&leaf(2), KEYS, 11).unwrap();
    drop(j);
    let mut j = log.open().unwrap();
    assert!(j.append(&leaf(3), KEYS, 12).is_err());
    let h = j.flush().unwrap();
    assert_eq!(h.count, 2);
    drop(j);
    let mut j = log.open().unwrap();
    assert_eq!(h, j.flush().unwrap());
    assert!(j.seal(&encode(Header { root: [0; 48], ..h })).is_err());
    let bytes = encode(h);
    j.seal(&bytes).unwrap();
    assert!(j.seal(&bytes).is_err());
    drop(j);
    for _ in 0..2 {
        let mut j = log.open().unwrap();
        assert_eq!(j.pending_publication().unwrap(), Some(bytes.as_slice()));
        assert!(j.acknowledge([0; 48]).is_err());
    }
    log.open().unwrap().acknowledge(sha384(&bytes)).unwrap();
    let mut j = log.open().unwrap();
    assert!(j.pending_publication().unwrap().is_none());
    assert!(j.append(&leaf(2), KEYS, 20).is_err());
    let mut archive = j.archived_batch(1).unwrap().unwrap();
    assert_eq!(archive.evidence, bytes);
    assert_eq!(archive.leaves.len(), 2);
    for index in 0..2 {
        let proof = archive.proof(index).unwrap();
        assert_eq!(*proof.leaf(), leaf(u64::from(index) + 1));
        assert_eq!(proof.siblings().len(), 1);
    }
    assert!(archive.proof(2).is_err());
    archive.leaves[1][0] ^= 1;
    assert!(archive.proof(0).is_err());
    assert!(archive.proof(1).is_err());
    archive.leaves.pop();
    assert!(archive.proof(0).is_err());
    j.append(&leaf(3), KEYS, 20).unwrap();
    assert!(j.poll(79, KEYS).unwrap().is_none());
    assert_eq!(j.poll(80, KEYS).unwrap().unwrap().first_sequence, 3);
}

#[test]
fn rollback_truncation_and_mutation_fail_closed() {
    let log = TestLog::new("rollback");
    let mut j = log.open().unwrap();
    j.append(&leaf(1), KEYS, 0).unwrap();
    let previous = fs::read(&log.path).unwrap();
    j.append(&leaf(2), KEYS, 1).unwrap();
    drop(j);
    let mut current = fs::read(&log.path).unwrap();
    fs::write(&log.path, previous).unwrap();
    assert!(matches!(log.open(), Err(Error::CheckpointMismatch)));
    fs::write(&log.path, &current[..current.len() - 1]).unwrap();
    assert!(log.open().is_err());
    *current.last_mut().unwrap() ^= 1;
    fs::write(&log.path, current).unwrap();
    assert!(matches!(log.open(), Err(Error::CheckpointMismatch)));
}

#[test]
fn interruption_between_sync_and_checkpoint_requires_recovery() {
    for stage in ["append", "seal", "ack"] {
        let log = TestLog::new(stage);
        let mut j = log.open().unwrap();
        if stage == "append" {
            log.checkpoint.fail.set(true);
            assert!(j.append(&leaf(1), KEYS, 0).is_err());
        } else {
            j.append(&leaf(1), KEYS, 0).unwrap();
            let bytes = encode(j.flush().unwrap());
            if stage == "seal" {
                log.checkpoint.fail.set(true);
                assert!(j.seal(&bytes).is_err());
            } else {
                j.seal(&bytes).unwrap();
                log.checkpoint.fail.set(true);
                assert!(j.acknowledge(sha384(&bytes)).is_err());
            }
        }
        assert!(j.pending_publication().is_err());
        assert!(j.flush().is_err());
        drop(j);
        log.checkpoint.fail.set(false);
        assert!(matches!(log.open(), Err(Error::CheckpointMismatch)));
    }
}
