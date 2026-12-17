use std::{fs, path::PathBuf};
use vertices_core::{
    PayloadCodec,
    batch::{Batch, Leaf, MAX_EVIDENCE_BYTES},
    enrollment::{Enrollment, Status},
    sha384,
};
use vertices_crypto::{
    Ed25519Signer, hybrid::SigningBuffer, receipt, software::SoftwareEd25519Signer,
};
use vertices_crypto_host::software::SoftwareMlDsa65Signer;
use vertices_receiver::{Error, Reading, Receiver, encode};

fn pin() -> Enrollment<'static> {
    Enrollment::decode(include_bytes!("../../../tests/fixtures/device.cbor")).unwrap()
}

fn packet(first: u64) -> (Vec<u8>, Vec<u8>) {
    let pin = pin();
    let mut batch = Batch::new(pin.keys(), first, 60).unwrap();
    let mut rows = vec![];
    for seq in first..first + 8 {
        let payload = b"\x00\xff";
        let uri = b"urn:example";
        let leaf = Leaf::new(
            pin.device_id,
            seq,
            123,
            payload,
            PayloadCodec { id: 1, version: 1 },
            uri,
        )
        .unwrap();
        batch.push(&leaf, pin.keys(), 0).unwrap();
        rows.push(Reading { leaf, payload, uri });
    }
    let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
    let pq = SoftwareMlDsa65Signer::from_test_seed(&[0x24; 32]).unwrap();
    let mut buf = SigningBuffer::new();
    let signed = buf.sign(&batch.flush().unwrap(), &pin, &ed, &pq).unwrap();
    let mut evidence = vec![0; MAX_EVIDENCE_BYTES];
    let len = signed.encode(&mut evidence).unwrap();
    evidence.truncate(len);
    (encode(&evidence, &rows).unwrap(), evidence)
}

struct Directory(PathBuf);
impl Directory {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("vertices-delivery-{}-{name}", std::process::id())))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn retry_after_reboot_authenticates_the_original_bytes() {
    let dir = Directory::new("retry");
    let path = &dir.0;
    let key = SoftwareEd25519Signer::from_seed([3; 32]);
    let (a, ea) = packet(1);
    let (b, eb) = packet(9);
    let mut receiver = Receiver::create(path, pin()).unwrap();
    assert!(Receiver::open(path, pin()).is_err());
    assert!(Receiver::create(path, pin()).is_err());
    assert!(matches!(
        receiver.accept(&b, &key),
        Err(Error::Gap {
            expected: 1,
            received: 9
        })
    ));
    let ack = receiver.accept(&a, &key).unwrap();
    assert!(!ack.duplicate);
    drop(receiver);
    // Simulate process death after linking the batch but before unlinking the staging name.
    let first = path.join("00000000000000000001.batch");
    fs::hard_link(&first, path.join("pending")).unwrap();
    let mut receiver = Receiver::open(path, pin()).unwrap();
    assert_eq!(receiver.next_sequence(), Some(9));
    let retry = receiver.accept(&a, &key).unwrap();
    assert!(retry.duplicate);
    assert_eq!(retry.signature, ack.signature);
    assert_eq!(
        receipt::verify(&key.public_key(), &ea, &retry.signature),
        Ok(sha384(&ea))
    );
    assert!(receipt::verify(&key.public_key(), &eb, &retry.signature).is_err());
    assert!(receipt::verify(&[0; 32], &ea, &retry.signature).is_err());
    let mut forged = ack.signature;
    forged[5] ^= 1;
    assert!(receipt::verify(&key.public_key(), &ea, &forged).is_err());
    assert!(matches!(
        receiver.accept(&packet(1).0, &key),
        Err(Error::Conflict)
    ));
    assert!(matches!(
        receiver.accept(&packet(5).0, &key),
        Err(Error::Conflict)
    ));
    assert!(!receiver.accept(&b, &key).unwrap().duplicate);
    assert!(receiver.accept(&a, &key).unwrap().duplicate);
    drop(receiver);
    assert_eq!(fs::read(&first).unwrap(), a);
    assert_eq!(
        Receiver::open(path, pin()).unwrap().next_sequence(),
        Some(17)
    );
    fs::write(first, b"bad record").unwrap();
    assert!(Receiver::open(path, pin()).is_err());
}

#[test]
fn malformed_or_untrusted_data_never_advances_state() {
    let dir = Directory::new("invalid");
    let key = SoftwareEd25519Signer::from_seed([3; 32]);
    let (a, evidence) = packet(1);
    let mut receiver = Receiver::create(&dir.0, pin()).unwrap();
    for i in [0, 4, 8 + evidence.len() - 1, a.len() - 17, a.len() - 1] {
        let mut modified = a.clone();
        modified[i] ^= 1;
        assert!(matches!(
            receiver.accept(&modified, &key),
            Err(Error::Invalid)
        ));
    }
    assert!(receiver.accept(&a[..a.len() - 1], &key).is_err());
    let mut extra = a.clone();
    extra.push(0);
    assert!(receiver.accept(&extra, &key).is_err());
    assert_eq!(receiver.next_sequence(), Some(1));
    drop(receiver);
    let mut wrong = pin();
    wrong.epoch += 1;
    assert!(Receiver::open(&dir.0, wrong).is_err());
    wrong = pin();
    wrong.status = Status::Revoked;
    assert!(Receiver::open(&dir.0, wrong).is_err());
    fs::write(dir.0.join("pending"), b"partial").unwrap();
    assert!(
        !Receiver::open(&dir.0, pin())
            .unwrap()
            .accept(&a, &key)
            .unwrap()
            .duplicate
    );
}

#[test]
fn signer_failure_after_commit_can_be_retried() {
    struct Offline;
    impl Ed25519Signer for Offline {
        fn public_key(&self) -> [u8; 32] {
            [0; 32]
        }
        fn sign(&self, _: &[u8]) -> Result<[u8; 64], vertices_crypto::Error> {
            Err(vertices_crypto::Error::SigningFailed)
        }
    }
    let dir = Directory::new("failure");
    let mut receiver = Receiver::create(&dir.0, pin()).unwrap();
    let (a, _) = packet(1);
    assert!(matches!(receiver.accept(&a, &Offline), Err(Error::Signing)));
    drop(receiver);
    let mut receiver = Receiver::open(&dir.0, pin()).unwrap();
    let key = SoftwareEd25519Signer::from_seed([3; 32]);
    assert!(receiver.accept(&a, &key).unwrap().duplicate);
}
