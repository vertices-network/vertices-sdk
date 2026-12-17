use vertices_core::{PayloadCodec, batch::*, sha384};
use vertices_storage::{
    BatchJournal, BatchStorage, Cursor, CursorStore, DATA_BYTES, Error, RamJournal, RamStorage,
    SLOT_BYTES, VolatileCursor,
};

const KEYS: Keys = Keys {
    device_id: [5; 16],
    epoch: 1,
    key_set_id: [6; 48],
};
fn leaf(seq: u64) -> Leaf {
    Leaf::new(
        KEYS.device_id,
        seq,
        42,
        b"3.5",
        PayloadCodec { id: 1, version: 1 },
        b"unit",
    )
    .unwrap()
}
fn seal(header: Header) -> Vec<u8> {
    let mut hdr = [0; MAX_HEADER_BYTES];
    let len = header.encode(&mut hdr).unwrap();
    let mut raw = vec![0; MAX_EVIDENCE_BYTES];
    let len = Evidence::new(
        &hdr[..len],
        &[7; 64],
        &[8; PQ_SIGNATURE_BYTES],
        Suite::Hybrid,
    )
    .unwrap()
    .encode(&mut raw)
    .unwrap();
    raw.truncate(len);
    raw
}

#[test]
fn ram_only_session_limits_retries_and_retirement() {
    assert!(matches!(
        RamJournal::<0>::new(KEYS.device_id, 1, 1),
        Err(Error::Geometry)
    ));
    assert!(RamJournal::<1>::new(KEYS.device_id, 0, 1).is_err());
    assert!(RamJournal::<1>::new(KEYS.device_id, 1, 0).is_err());
    assert_eq!(size_of::<RamStorage<8>>(), 8 * SLOT_BYTES);
    let mut j = RamJournal::<2>::new(KEYS.device_id, 7, 60).unwrap();
    assert!(
        j.append(&leaf(7), KEYS, 2, &[1; DATA_BYTES + 1], b"")
            .is_err()
    );
    assert!(!j.append(&leaf(7), KEYS, 2, b"3.5", b"unit").unwrap());
    assert!(j.append(&leaf(7), KEYS, 2, b"3.5", b"unit").is_err());
    assert!(j.append(&leaf(8), KEYS, 3, b"3.5", b"unit").unwrap());
    assert!(j.append(&leaf(9), KEYS, 4, b"3.5", b"unit").is_err());
    let saved = j.reading(1).unwrap();
    assert_eq!(
        (saved.leaf, saved.payload(), saved.uri()),
        (leaf(8), b"3.5".as_slice(), b"unit".as_slice())
    );
    let header = j.flush().unwrap();
    let mut other = header;
    other.first_sequence += 1;
    assert!(j.seal(&seal(other)).is_err());
    let bytes = seal(header);
    j.seal(&bytes).unwrap();
    assert!(j.acknowledge([0; 48]).is_err());
    assert_eq!(j.pending_publication().unwrap().unwrap(), bytes);
    assert!(j.append(&leaf(9), KEYS, 5, b"3.5", b"unit").is_err());
    j.acknowledge(sha384(&bytes)).unwrap();
    assert_eq!(j.count().unwrap(), 0);
    assert!(j.reading(0).is_err());
    assert!(!j.append(&leaf(9), KEYS, 6, b"3.5", b"unit").unwrap());
    assert!(j.poll(65, KEYS).unwrap().is_none());
    assert!(j.poll(66, KEYS).unwrap().is_some());
}

#[test]
fn lost_ram_never_resets_a_retained_checkpoint() {
    let mut j = RamJournal::<2>::new(KEYS.device_id, 7, 60).unwrap();
    j.append(&leaf(7), KEYS, 2, b"3.5", b"unit").unwrap();
    let (_, cursor) = j.into_storage();
    assert_eq!(cursor.load().unwrap().count, 1);
    assert!(matches!(
        BatchJournal::with_storage(RamStorage::<2>::new(), cursor, KEYS.device_id, 60),
        Err(Error::CheckpointMismatch)
    ));
}

// Application-owned storage, independent of any flash geometry or filesystem.
#[derive(Default)]
struct Store {
    slot: Option<[u8; SLOT_BYTES]>,
    evidence: Vec<u8>,
    fail_seal: bool,
}
impl BatchStorage for Store {
    fn capacity(&self) -> usize {
        1
    }
    fn read_slot(&mut self, i: u16, out: &mut [u8; SLOT_BYTES]) -> Result<(), Error> {
        assert_eq!(i, 0);
        *out = self.slot.ok_or(Error::Storage)?;
        Ok(())
    }
    fn write_slot(&mut self, i: u16, bytes: &[u8; SLOT_BYTES]) -> Result<(), Error> {
        assert_eq!(i, 0);
        self.slot = Some(*bytes);
        Ok(())
    }
    fn read_evidence(&mut self, out: &mut [u8]) -> Result<(), Error> {
        out.copy_from_slice(&self.evidence);
        Ok(())
    }
    fn write_evidence(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.evidence = bytes.to_vec();
        if self.fail_seal {
            Err(Error::Storage)
        } else {
            Ok(())
        }
    }
}
#[test]
fn custom_backend_replays_only_committed_bytes() {
    let open = |s, c| BatchJournal::with_storage(s, c, KEYS.device_id, 60).unwrap();
    let mut j = open(
        Store {
            fail_seal: true,
            ..Store::default()
        },
        VolatileCursor::new(KEYS.device_id, u64::MAX).unwrap(),
    );
    assert!(j.append(&leaf(u64::MAX), KEYS, 1, b"3.5", b"unit").unwrap());
    let bytes = seal(j.flush().unwrap());
    assert!(matches!(j.seal(&bytes), Err(Error::Storage)));
    assert!(j.pending_publication().is_err());
    let (mut storage, checkpoint) = j.into_storage();
    storage.fail_seal = false;
    let mut j = open(storage, checkpoint);
    assert_eq!(j.pending_publication().unwrap(), None);
    j.seal(&bytes).unwrap();
    let (storage, checkpoint) = j.into_storage();
    let mut j = open(storage, checkpoint);
    assert_eq!(j.pending_publication().unwrap().unwrap(), bytes);
    j.acknowledge(sha384(&bytes)).unwrap();
    let (storage, checkpoint) = j.into_storage();
    let cursor = checkpoint.load().unwrap();
    assert_eq!(Cursor::decode(&cursor.encode()), cursor);
    assert_eq!(open(storage, checkpoint).next_sequence().unwrap(), None);
}
