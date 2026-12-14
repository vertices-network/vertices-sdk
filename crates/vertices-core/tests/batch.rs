use vertices_core::{
    Error, MAX_ENVELOPE_BYTES, MAX_SIGNING_BYTES, ObservationBuilder, PayloadCodec,
    SignedObservation,
    batch::*,
    merkle::{Accumulator, MAX_DEPTH},
};

fn keys() -> Keys {
    Keys {
        device_id: core::array::from_fn(|i| i as u8),
        epoch: 7,
        key_set_id: key_set_id(&[0x11; 32], &[0x22; PQ_PUBLIC_KEY_BYTES]),
    }
}

fn leaf(i: u8) -> Leaf {
    Leaf::new(
        keys().device_id,
        u64::from(i) + 1,
        1_725_000_000 + u64::from(i),
        &[i],
        PayloadCodec { id: 1, version: 1 },
        b"ipfs://batch",
    )
    .unwrap()
}

fn batch() -> Batch {
    Batch::new(keys(), 1, DEFAULT_DEADLINE_SECS).unwrap()
}

#[test]
fn independent_unsigned_vectors() {
    for (count, fixture) in [
        (1, include_str!("fixtures/1.hex")),
        (5, include_str!("fixtures/5.hex")),
        (256, include_str!("fixtures/256.hex")),
    ] {
        let mut lines = fixture.lines();
        let mut b = batch();
        for i in 0..count {
            assert_eq!(b.push(&leaf(i as u8), keys(), 100).unwrap(), i == 255);
        }
        let mut buf = [0; MAX_LEAF_BYTES];
        let last = leaf((count - 1) as u8);
        let len = last.encode(&mut buf).unwrap();
        assert_eq!(hex::encode(&buf[..len]), lines.next().unwrap());
        assert_eq!(Leaf::decode(&buf[..len]).unwrap(), last);
        let header = b.flush().unwrap();
        assert_eq!(b.flush().unwrap(), header);
        let len = header.encode(&mut buf).unwrap();
        assert_eq!(hex::encode(&buf[..len]), lines.next().unwrap());
        assert_eq!(Header::decode(&buf[..len], Suite::Hybrid).unwrap(), header);
    }
}

#[test]
fn max_sizes_and_short_buffers() {
    let mut l = leaf(0);
    l.sequence = u64::MAX;
    l.timestamp = u64::MAX;
    l.payload_codec = PayloadCodec {
        id: u16::MAX,
        version: u16::MAX,
    };
    let mut bytes = [0; MAX_LEAF_BYTES];
    assert_eq!(l.encode(&mut bytes), Ok(MAX_LEAF_BYTES));
    assert_eq!(
        l.encode(&mut bytes[..MAX_LEAF_BYTES - 1]),
        Err(Error::BufferTooSmall)
    );
    let mut tree = Accumulator::new();
    let mut siblings = [[0; 48]; MAX_DEPTH];
    for (height, sibling) in siblings.iter_mut().enumerate().rev() {
        let mut subtree = Accumulator::new();
        for _ in 0..(1 << height) {
            let item = Leaf {
                sequence: u64::MAX - 255 + u64::from(tree.len()),
                ..l
            };
            let n = item.encode(&mut bytes).unwrap();
            subtree.push(&bytes[..n]).unwrap();
            tree.push(&bytes[..n]).unwrap();
        }
        *sibling = subtree.root().unwrap();
    }
    l.encode(&mut bytes).unwrap();
    tree.push(&bytes).unwrap();
    let h = Header {
        suite: Suite::Hybrid,
        keys: Keys {
            epoch: u32::MAX,
            ..keys()
        },
        first_sequence: u64::MAX - 255,
        count: 256,
        root: tree.root().unwrap(),
    };
    let mut header = [0; MAX_HEADER_BYTES];
    assert_eq!(h.encode(&mut header), Ok(MAX_HEADER_BYTES));
    assert_eq!(
        h.encode(&mut header[..MAX_HEADER_BYTES - 1]),
        Err(Error::BufferTooSmall)
    );
    let pq = [9; PQ_SIGNATURE_BYTES];
    let e = Evidence::new(&header, &[1; 64], &pq, Suite::Hybrid).unwrap();
    let mut encoded = [0; MAX_EVIDENCE_BYTES];
    assert_eq!(e.encode(&mut encoded), Ok(MAX_EVIDENCE_BYTES));
    assert_eq!(
        e.encode(&mut encoded[..MAX_EVIDENCE_BYTES - 1]),
        Err(Error::BufferTooSmall)
    );
    let proof = Proof::new(l, 255, &siblings, e).unwrap();
    let mut wire = [0; MAX_PROOF_BYTES];
    assert_eq!(proof.encode(&mut wire), Ok(MAX_PROOF_BYTES));
    assert_eq!(
        proof.encode(&mut wire[..MAX_PROOF_BYTES - 1]),
        Err(Error::BufferTooSmall)
    );
    let decoded = Proof::decode(&wire, Suite::Hybrid).unwrap();
    assert_eq!(decoded.leaf(), &l);
    assert_eq!(decoded.index(), 255);
    assert_eq!(decoded.evidence().signing_bytes(), header);
    assert_eq!(decoded.evidence().pq_signature(), pq);
    assert!(SignedObservation::from_canonical_cbor(&wire).is_err());
    for end in 0..wire.len() {
        assert!(Proof::decode(&wire[..end], Suite::Hybrid).is_err());
    }
    let mut extended = wire.to_vec();
    extended.push(0);
    assert!(Proof::decode(&extended, Suite::Hybrid).is_err());
    wire[3 + MAX_LEAF_BYTES - 1] ^= 1;
    assert!(Proof::decode(&wire, Suite::Hybrid).is_err());
}

#[test]
fn singleton_round_trip_and_bounds() {
    let observation = ObservationBuilder::<4>::new(
        [1; 16],
        u64::MAX,
        u64::MAX,
        b"abc",
        PayloadCodec {
            id: u16::MAX,
            version: u16::MAX,
        },
        b"test",
    )
    .unwrap()
    .build([3; 64]);
    assert_eq!(observation.metadata_uri(), b"test");
    let mut bytes = [0; MAX_ENVELOPE_BYTES];
    assert_eq!(observation.signing_bytes(&mut bytes), Ok(MAX_SIGNING_BYTES));
    assert_eq!(
        observation.signing_bytes(&mut bytes[..MAX_SIGNING_BYTES - 1]),
        Err(Error::BufferTooSmall)
    );
    assert_eq!(observation.encode_cbor(&mut bytes), Ok(MAX_ENVELOPE_BYTES));
    assert_eq!(
        observation.encode_cbor(&mut bytes[..MAX_ENVELOPE_BYTES - 1]),
        Err(Error::BufferTooSmall)
    );
    assert_eq!(
        SignedObservation::from_canonical_cbor(&bytes),
        Ok(observation.signed)
    );
    assert!(Proof::decode(&bytes, Suite::Hybrid).is_err());
    assert!(SignedObservation::from_canonical_cbor(&[0xa9, 0, 1]).is_err());
}

#[test]
fn malformed_or_noncanonical_items() {
    let fixture = include_str!("fixtures/1.hex");
    let mut fields = fixture.lines().map(|line| hex::decode(line).unwrap());
    let l = fields.next().unwrap();
    let h = fields.next().unwrap();
    for (position, value) in [(0, 0x87), (0, 0x9f), (1, 0x75), (2, b'x'), (40, 0), (41, 0)] {
        let mut bad = l.clone();
        bad[position] = value;
        assert!(Leaf::decode(&bad).is_err());
    }
    for (position, value) in [(0, 0x88), (0, 0x9f), (2, b'x'), (24, 2), (25, 0), (25, 2)] {
        let mut bad = h.clone();
        bad[position] = value;
        assert!(Header::decode(&bad, Suite::Hybrid).is_err());
    }
    let mut wide = h.clone();
    wide.splice(24..25, [0x18, 1]);
    assert_eq!(
        Header::decode(&wide, Suite::Hybrid),
        Err(Error::NonCanonicalCbor)
    );
    let mut wide = l.clone();
    wide.splice(1..2, [0x58, 21]);
    assert_eq!(Leaf::decode(&wide), Err(Error::NonCanonicalCbor));
    assert!(Leaf::decode(&[&l[..], &[0]].concat()).is_err());
    assert!(Header::decode(&[&h[..], &[0]].concat(), Suite::Hybrid).is_err());
    assert!(Evidence::new(&h, &[1; 64], &[], Suite::Hybrid).is_err());
    let e = Evidence::new(&h, &[1; 64], &[0; PQ_SIGNATURE_BYTES], Suite::Hybrid).unwrap();
    let mut other = leaf(0);
    other.device_id[0] ^= 1;
    assert!(matches!(
        Proof::new(other, 0, &[], e),
        Err(Error::DeviceMismatch)
    ));
    assert!(matches!(
        Proof::new(leaf(1), 0, &[], e),
        Err(Error::SequenceMismatch)
    ));
    assert!(Proof::new(leaf(0), 0, &[[0; 48]], e).is_err());
    for count in [0, 257] {
        let bad = Header {
            count,
            ..*e.header()
        };
        assert!(bad.encode(&mut [0; MAX_HEADER_BYTES]).is_err());
    }
    let overflow = Header {
        count: 2,
        first_sequence: u64::MAX,
        ..*e.header()
    };
    assert_eq!(
        overflow.encode(&mut [0; MAX_HEADER_BYTES]),
        Err(Error::SequenceOverflow)
    );
}

#[test]
fn lifecycle_enforces_identity_order_rotation_and_time() {
    let mut b = batch();
    assert!(b.flush().is_err());
    assert_eq!(b.push(&leaf(1), keys(), 0), Err(Error::SequenceMismatch));
    assert!(!b.push(&leaf(0), keys(), 10).unwrap());
    assert_eq!(b.push(&leaf(0), keys(), 11), Err(Error::SequenceMismatch));
    assert_eq!(b.push(&leaf(1), keys(), 9), Err(Error::ClockRollback));
    assert!(!b.push(&leaf(1), keys(), 69).unwrap());
    assert_eq!(b.push(&leaf(2), keys(), 70), Err(Error::DeadlineReached));
    assert_eq!(b.flush().unwrap().count, 2);
    assert_eq!(b.push(&leaf(2), keys(), 71), Err(Error::BatchClosed));
    let mut b = batch();
    b.push(&leaf(0), keys(), 1).unwrap();
    let rotated = Keys { epoch: 8, ..keys() };
    assert_eq!(b.push(&leaf(1), rotated, 2), Err(Error::KeyMismatch));
    assert_eq!(b.flush().unwrap().keys, keys());
    let mut b = Batch::new(keys(), u64::MAX, 1).unwrap();
    assert!(
        b.push(
            &Leaf {
                sequence: u64::MAX,
                ..leaf(0)
            },
            keys(),
            0
        )
        .unwrap()
    );
    assert!(b.is_closed());
}

#[test]
fn third_reading_of_five_binds_leaf_and_sibling_order() {
    fn subtree(indices: &[u8]) -> [u8; 48] {
        let mut tree = Accumulator::new();
        for &i in indices {
            let mut buf = [0; MAX_LEAF_BYTES];
            let n = leaf(i).encode(&mut buf).unwrap();
            tree.push(&buf[..n]).unwrap();
        }
        tree.root().unwrap()
    }
    let h = hex::decode(include_str!("fixtures/5.hex").lines().nth(1).unwrap()).unwrap();
    let evidence = Evidence::new(&h, &[4; 64], &[5; PQ_SIGNATURE_BYTES], Suite::Hybrid).unwrap();
    let mut path = [subtree(&[3]), subtree(&[0, 1]), subtree(&[4])];
    let proof = Proof::new(leaf(2), 2, &path, evidence).unwrap();
    let mut buf = [0; MAX_PROOF_BYTES];
    let n = proof.encode(&mut buf).unwrap();
    let parsed = Proof::decode(&buf[..n], Suite::Hybrid).unwrap();
    assert_eq!(parsed.leaf().payload_hash, vertices_core::sha384(&[2]));
    assert_eq!(
        parsed.leaf().metadata_uri_hash,
        vertices_core::sha384(b"ipfs://batch")
    );
    assert_eq!(parsed.siblings(), &path);
    path.swap(0, 1);
    assert!(Proof::new(leaf(2), 2, &path, evidence).is_err());
}
