use embedded_storage::nor_flash::{ErrorType, NorFlash, NorFlashErrorKind, ReadNorFlash};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use vertices_core::{PayloadCodec, batch::*, sha384};
use vertices_storage::{Error, flash::*};

const KEYS: Keys = Keys {
    device_id: [3; 16],
    epoch: 1,
    key_set_id: [4; 48],
};
const PAYLOAD: &[u8] = b"23.1";
const URI: &[u8] = b"local:temperature";
const SECTOR: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cut {
    Erase,
    Write(usize),
    BeforeCommit,
    AfterCommit,
}

#[derive(Clone)]
struct Device {
    bytes: Rc<RefCell<Vec<u8>>>,
    cursor: Rc<Cell<Cursor>>,
    cut: Rc<Cell<Option<Cut>>>,
}
type Log = FlashJournal<Device, Device>;

impl Device {
    fn new(first: u64) -> Self {
        Self {
            bytes: Rc::new(RefCell::new(vec![0; 2 * SECTOR])),
            cursor: Rc::new(Cell::new(Cursor::initial(KEYS.device_id, first).unwrap())),
            cut: Rc::new(Cell::new(None)),
        }
    }
    fn boot(&self) -> Result<Log, Error> {
        self.cut.set(None);
        Log::open(self.clone(), self.clone(), KEYS.device_id, 60)
    }
}
impl ErrorType for Device {
    type Error = NorFlashErrorKind;
}
impl ReadNorFlash for Device {
    const READ_SIZE: usize = 4;
    fn capacity(&self) -> usize {
        self.bytes.borrow().len()
    }
    fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
        embedded_storage::nor_flash::check_read(self, offset, buf.len())?;
        buf.copy_from_slice(&self.bytes.borrow()[offset as usize..][..buf.len()]);
        Ok(())
    }
}
impl NorFlash for Device {
    const WRITE_SIZE: usize = 16;
    const ERASE_SIZE: usize = SECTOR;
    fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        embedded_storage::nor_flash::check_erase(self, from, to)?;
        let mut bytes = self.bytes.borrow_mut();
        let data = &mut bytes[from as usize..to as usize];
        if self.cut.get() == Some(Cut::Erase) {
            data[..SECTOR / 2].fill(0xdd);
            return Err(NorFlashErrorKind::Other);
        }
        data.fill(0xff);
        Ok(())
    }
    fn write(&mut self, offset: u32, buf: &[u8]) -> Result<(), Self::Error> {
        embedded_storage::nor_flash::check_write(self, offset, buf.len())?;
        let mut bytes = self.bytes.borrow_mut();
        let data = &mut bytes[offset as usize..][..buf.len()];
        assert!(
            data.iter().all(|&x| x == 0xff),
            "second program without erase"
        );
        if let Some(Cut::Write(n)) = self.cut.get() {
            data[..n].copy_from_slice(&buf[..n]);
            return Err(NorFlashErrorKind::Other);
        }
        data.copy_from_slice(buf);
        Ok(())
    }
}
impl CursorStore for Device {
    fn load(&self) -> Result<Cursor, Error> {
        Ok(self.cursor.get())
    }
    fn advance(&mut self, previous: Cursor, next: Cursor) -> Result<(), Error> {
        assert_eq!(previous, self.cursor.get());
        assert_eq!(previous.head.revision + 1, next.head.revision);
        if self.cut.get() == Some(Cut::BeforeCommit) {
            return Err(Error::Storage);
        }
        self.cursor.set(next);
        if self.cut.get() == Some(Cut::AfterCommit) {
            return Err(Error::Storage);
        }
        Ok(())
    }
}
fn leaf(seq: u64) -> Leaf {
    Leaf::new(
        KEYS.device_id,
        seq,
        123,
        PAYLOAD,
        PayloadCodec { id: 1, version: 1 },
        URI,
    )
    .unwrap()
}
fn append(j: &mut Log, n: u64) -> Result<bool, Error> {
    j.append(&leaf(n), KEYS, 1, PAYLOAD, URI)
}
// The lifecycle checks binding. Real signatures are exercised in the live demo.
fn evidence(h: Header) -> Vec<u8> {
    let mut buf = [0; MAX_HEADER_BYTES];
    let len = h.encode(&mut buf).unwrap();
    let mut out = vec![0; MAX_EVIDENCE_BYTES];
    let n = Evidence::new(
        &buf[..len],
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
fn cuts(bytes: usize) -> impl Iterator<Item = Cut> {
    [Cut::BeforeCommit, Cut::AfterCommit]
        .into_iter()
        .chain((0..=bytes).step_by(16).map(Cut::Write))
        .chain([Cut::Write(bytes / 2 + 1)])
}
#[test]
fn loss_during_collection_freezes_exactly_the_committed_prefix() {
    for count in [0, 1, 16] {
        for cut in cuts(SLOT_BYTES).chain((count != 1).then_some(Cut::Erase)) {
            let d = Device::new(1);
            d.bytes.borrow_mut().resize(3 * SECTOR, 0);
            let mut j = d.boot().unwrap();
            for n in 1..=count {
                append(&mut j, n).unwrap();
            }
            d.cut.set(Some(cut));
            assert!(append(&mut j, count + 1).is_err());
            assert!(j.next_sequence().is_err());
            drop(j);
            let mut j = d.boot().unwrap();
            let kept = count + u64::from(cut == Cut::AfterCommit);
            assert_eq!(j.next_sequence().unwrap(), Some(kept + 1));
            if kept == 0 {
                append(&mut j, 1).unwrap();
                continue;
            }
            assert!(append(&mut j, kept + 1).is_err());
            for i in 0..kept as u16 {
                let r = j.reading(i).unwrap();
                assert_eq!(r.leaf, leaf(i as u64 + 1));
                assert_eq!((r.payload(), r.uri()), (PAYLOAD, URI));
            }
            let header = j.flush().unwrap();
            assert_eq!(u64::from(header.count), kept);
            let bytes = evidence(header);
            j.seal(&bytes).unwrap();
            j.acknowledge(sha384(&bytes)).unwrap();
            append(&mut j, kept + 1).unwrap();
        }
    }
}

#[test]
fn signing_and_torn_seal_replay_original_header_or_identical_bytes() {
    for cut in cuts(MAX_EVIDENCE_BYTES.next_multiple_of(16)).chain([Cut::Erase]) {
        let d = Device::new(8);
        let mut j = d.boot().unwrap();
        append(&mut j, 8).unwrap();
        let h = j.flush().unwrap();
        let bytes = evidence(h);
        drop(j); // Reset while the signer is running.
        let mut j = d.boot().unwrap();
        assert_eq!(j.flush().unwrap(), h);
        assert!(j.seal(&evidence(Header { root: [0; 48], ..h })).is_err());
        d.cut.set(Some(cut));
        assert!(j.seal(&bytes).is_err());
        assert!(j.pending_publication().is_err());
        drop(j);
        let mut j = d.boot().unwrap();
        if cut != Cut::AfterCommit {
            assert!(j.pending_publication().unwrap().is_none());
            assert_eq!(j.flush().unwrap(), h);
            j.seal(&bytes).unwrap();
        }
        assert_eq!(j.pending_publication().unwrap().unwrap(), bytes);
        assert!(j.seal(&bytes).is_err());
        assert!(j.acknowledge([1; 48]).is_err());
    }
}

#[test]
fn lost_ack_and_ambiguous_checkpoint_completion_never_reuse_sequence() {
    for cut in [Cut::BeforeCommit, Cut::AfterCommit] {
        let d = Device::new(20);
        let mut j = d.boot().unwrap();
        append(&mut j, 20).unwrap();
        let b = evidence(j.flush().unwrap());
        j.seal(&b).unwrap();
        drop(j);
        for _ in 0..3 {
            let j = d.boot().unwrap();
            assert_eq!(j.pending_publication().unwrap().unwrap(), b);
        }
        let mut j = d.boot().unwrap();
        d.cut.set(Some(cut));
        assert!(j.acknowledge(sha384(&b)).is_err());
        assert!(j.pending_publication().is_err());
        drop(j);
        let mut j = d.boot().unwrap();
        if cut == Cut::BeforeCommit {
            assert_eq!(j.pending_publication().unwrap().unwrap(), b);
            j.acknowledge(sha384(&b)).unwrap();
        }
        assert!(j.pending_publication().unwrap().is_none());
        assert!(append(&mut j, 20).is_err());
        append(&mut j, 21).unwrap();
    }
}

#[test]
fn rejects_mutation_and_rollback_and_handles_full_partition() {
    let d = Device::new(1);
    let mut j = d.boot().unwrap();
    assert!(j.append(&leaf(1), KEYS, 1, b"bad", URI).is_err());
    assert!(
        j.append(&leaf(1), KEYS, 1, &[1; DATA_BYTES + 1], URI)
            .is_err()
    );
    let old = d.bytes.borrow().clone();
    for n in 1..=16 {
        assert_eq!(append(&mut j, n).unwrap(), n == 16);
    }
    assert!(append(&mut j, 17).is_err());
    let bytes = evidence(j.flush().unwrap());
    j.seal(&bytes).unwrap();
    drop(j);
    for offset in [SECTOR + 68, bytes.len() - 1] {
        d.bytes.borrow_mut()[offset] ^= 1;
        assert!(d.boot().is_err());
        d.bytes.borrow_mut()[offset] ^= 1;
    }
    assert!(d.boot().is_ok());
    *d.bytes.borrow_mut() = old;
    assert!(d.boot().is_err());
}

#[test]
fn deadline_rotation_and_sequence_exhaustion() {
    for (time, keys) in [(61, KEYS), (2, Keys { epoch: 2, ..KEYS })] {
        let d = Device::new(1);
        let mut j = d.boot().unwrap();
        append(&mut j, 1).unwrap();
        assert!(j.poll(60, KEYS).unwrap().is_none());
        assert_eq!(j.poll(time.max(60), keys).unwrap().unwrap().count, 1);
    }
    let d = Device::new(u64::MAX);
    let mut j = d.boot().unwrap();
    assert!(append(&mut j, u64::MAX).unwrap());
    let bytes = evidence(j.flush().unwrap());
    j.seal(&bytes).unwrap();
    j.acknowledge(sha384(&bytes)).unwrap();
    drop(j);
    let mut j = d.boot().unwrap();
    assert_eq!(j.next_sequence().unwrap(), None);
    assert!(append(&mut j, 1).is_err());
}
