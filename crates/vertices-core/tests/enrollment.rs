use vertices_core::{
    Error,
    batch::{PQ_PUBLIC_KEY_BYTES, Suite},
    enrollment::{Enrollment, MAX_RECORD_BYTES, Status},
};

fn record() -> Enrollment<'static> {
    Enrollment {
        device_id: [1; 16],
        epoch: u32::MAX,
        suite: Suite::Hybrid,
        first_sequence: u64::MAX - 1,
        last_sequence: u64::MAX,
        status: Status::Active,
        ed_public: &[2; 32],
        pq_public: &[3; PQ_PUBLIC_KEY_BYTES],
    }
}

#[test]
fn pinned_record_round_trip_and_length_limits() {
    let mut bytes = [0; MAX_RECORD_BYTES];
    for status in [Status::Active, Status::Retired, Status::Revoked] {
        let r = Enrollment { status, ..record() };
        assert_eq!(r.encode(&mut bytes).unwrap(), MAX_RECORD_BYTES);
        assert_eq!(Enrollment::decode(&bytes).unwrap(), r);
        assert_eq!(
            r.encode(&mut bytes[..MAX_RECORD_BYTES - 1]),
            Err(Error::BufferTooSmall)
        );
    }
    for end in 0..MAX_RECORD_BYTES {
        assert!(Enrollment::decode(&bytes[..end]).is_err());
    }
    assert!(Enrollment::decode(&[&bytes[..], &[0]].concat()).is_err());
}

#[test]
fn malformed_policy_cannot_be_loaded() {
    let mut bytes = [0; MAX_RECORD_BYTES];
    record().encode(&mut bytes).unwrap();
    // Field offsets for the maximum-width encoding in this fixture.
    for (offset, byte) in [(0, 0x89), (3, b'x'), (30, 2), (31, 0), (31, 2), (72, 3)] {
        let mut bad = bytes;
        bad[offset] = byte;
        assert!(Enrollment::decode(&bad).is_err(), "offset {offset}");
    }
    let mut wide = bytes.to_vec();
    wide.splice(31..32, [0x18, 1]);
    assert_eq!(Enrollment::decode(&wide), Err(Error::NonCanonicalCbor));
    for r in [
        Enrollment {
            first_sequence: 0,
            ..record()
        },
        Enrollment {
            last_sequence: 1,
            ..record()
        },
        Enrollment {
            suite: Suite::RegisteredEd25519,
            ..record()
        },
    ] {
        assert!(r.encode(&mut bytes).is_err());
    }
}
