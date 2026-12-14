#![cfg(feature = "software")]

use vertices_core::{
    PayloadCodec,
    batch::{
        Batch, Evidence, Header, Leaf, MAX_EVIDENCE_BYTES, MAX_HEADER_BYTES, MAX_LEAF_BYTES,
        MAX_PROOF_BYTES, PQ_SIGNATURE_BYTES, Proof, Suite,
    },
    enrollment::{Enrollment, MAX_RECORD_BYTES, Status},
    merkle::Accumulator,
    sha384,
};
use vertices_crypto::{
    Ed25519Signer, Error,
    hybrid::{MlDsa65Signer, SigningBuffer, TrustStore},
    software::SoftwareEd25519Signer,
};
use vertices_crypto_host::{HostVerifier, software::SoftwareMlDsa65Signer};
use vertices_spool::{Checkpoint, Head, Journal};

const DEVICE: [u8; 16] = *b"vertices-device1";
const URI: &[u8] = b"ipfs://readings";

struct Identity {
    ed: SoftwareEd25519Signer,
    ed_public: [u8; 32],
    pq: SoftwareMlDsa65Signer,
}

impl Identity {
    fn new() -> Self {
        let ed = SoftwareEd25519Signer::from_seed([42; 32]);
        Self {
            ed_public: ed.public_key(),
            ed,
            pq: SoftwareMlDsa65Signer::generate().unwrap(),
        }
    }

    fn record(&self) -> Enrollment<'_> {
        Enrollment {
            device_id: DEVICE,
            epoch: 7,
            suite: Suite::Hybrid,
            first_sequence: 10,
            last_sequence: 14,
            status: Status::Active,
            ed_public: &self.ed_public,
            pq_public: self.pq.public_key(),
        }
    }

    fn header(&self) -> Header {
        let mut b = Batch::new(self.record().keys(), 10, 60).unwrap();
        for i in 0..5 {
            b.push(&reading(i), self.record().keys(), i.into()).unwrap();
        }
        b.flush().unwrap()
    }
}

fn reading(i: u8) -> Leaf {
    Leaf::new(
        DEVICE,
        10 + u64::from(i),
        100 + u64::from(i),
        &[i],
        PayloadCodec { id: 1, version: 1 },
        URI,
    )
    .unwrap()
}

fn subtree(indices: &[u8]) -> [u8; 48] {
    let mut tree = Accumulator::new();
    for &i in indices {
        let mut buf = [0; MAX_LEAF_BYTES];
        let n = reading(i).encode(&mut buf).unwrap();
        tree.push(&buf[..n]).unwrap();
    }
    tree.root().unwrap()
}

fn proof(e: Evidence<'_>) -> Vec<u8> {
    let p = Proof::new(
        reading(2),
        2,
        &[subtree(&[3]), subtree(&[0, 1]), subtree(&[4])],
        e,
    )
    .unwrap();
    let mut out = vec![0; MAX_PROOF_BYTES];
    let len = p.encode(&mut out).unwrap();
    out.truncate(len);
    out
}

#[test]
fn signed_third_reading_of_five_requires_exact_external_content() {
    let id = Identity::new();
    let mut storage = [0; MAX_RECORD_BYTES];
    let n = id.record().encode(&mut storage).unwrap();
    let records = [Enrollment::decode(&storage[..n]).unwrap()];
    let trust = TrustStore::new(&records).unwrap();
    let mut buffer = SigningBuffer::new();
    let e = buffer
        .sign(&id.header(), &id.record(), &id.ed, &id.pq)
        .unwrap();
    let mut bytes = proof(e);
    assert_eq!(
        trust
            .verify_proof(&bytes, &[2], URI, &HostVerifier)
            .unwrap(),
        reading(2)
    );
    assert_eq!(
        trust.verify_proof(&bytes, &[3], URI, &HostVerifier),
        Err(Error::ContentMismatch)
    );
    assert_eq!(
        trust.verify_proof(&bytes, &[2], b"ipfs://readingS", &HostVerifier),
        Err(Error::ContentMismatch)
    );
    bytes[100] ^= 1;
    assert!(
        trust
            .verify_proof(&bytes, &[2], URI, &HostVerifier)
            .is_err()
    );
}

#[test]
fn no_signature_can_be_stripped_substituted_or_reused_on_another_header() {
    let id = Identity::new();
    let records = [id.record()];
    let trust = TrustStore::new(&records).unwrap();
    let h = id.header();
    let mut buffer = SigningBuffer::new();
    let e = buffer.sign(&h, &records[0], &id.ed, &id.pq).unwrap();
    let mut bad_ed = *e.ed_signature;
    bad_ed[0] ^= 1;
    let mut bad_pq = e.pq_signature().to_vec();
    bad_pq[PQ_SIGNATURE_BYTES - 1] ^= 1;
    let mut other_bytes = [0; MAX_HEADER_BYTES];
    let n = Header { count: 4, ..h }.encode(&mut other_bytes).unwrap();
    let changed = &other_bytes[..n];
    let changed_ed = id.ed.sign(changed).unwrap();
    let mut changed_pq = [0; PQ_SIGNATURE_BYTES];
    id.pq.sign(changed, &mut changed_pq).unwrap();
    for bad in [
        Evidence::new(e.signing_bytes(), &bad_ed, e.pq_signature(), Suite::Hybrid),
        Evidence::new(e.signing_bytes(), e.ed_signature, &bad_pq, Suite::Hybrid),
        Evidence::new(changed, &changed_ed, e.pq_signature(), Suite::Hybrid),
        Evidence::new(changed, e.ed_signature, &changed_pq, Suite::Hybrid),
    ] {
        assert_eq!(
            trust.verify_evidence(&bad.unwrap(), &HostVerifier),
            Err(Error::VerificationFailed)
        );
    }
    assert!(Evidence::new(e.signing_bytes(), e.ed_signature, &[], Suite::Hybrid).is_err());
    let mut wire = [0; MAX_EVIDENCE_BYTES];
    let len = e.encode(&mut wire).unwrap();
    let ed_offset = 1 + 2 + e.signing_bytes().len();
    let mut stripped = wire[..len].to_vec();
    stripped.drain(ed_offset..ed_offset + 66);
    assert!(Evidence::decode(&stripped, Suite::Hybrid).is_err());
    let mut downgrade = e.signing_bytes().to_vec();
    downgrade[25] = 0;
    assert!(Evidence::new(&downgrade, e.ed_signature, &[], Suite::Hybrid).is_err());
    assert!(Evidence::decode(&wire[..len], Suite::RegisteredEd25519).is_err());
}

#[test]
fn key_policy_covers_the_whole_batch_and_has_no_untrusted_fallback() {
    let id = Identity::new();
    let r = id.record();
    let mut buf = SigningBuffer::new();
    let e = buf.sign(&id.header(), &r, &id.ed, &id.pq).unwrap();
    let other = Identity::new();
    for (record, error) in [
        (
            Enrollment {
                first_sequence: 11,
                ..r
            },
            Error::OutsideSequenceRange,
        ),
        (
            Enrollment {
                last_sequence: 13,
                ..r
            },
            Error::OutsideSequenceRange,
        ),
        (
            Enrollment {
                device_id: [3; 16],
                ..r
            },
            Error::UnknownEpoch,
        ),
        (Enrollment { epoch: 8, ..r }, Error::UnknownEpoch),
        (
            Enrollment {
                ed_public: &[7; 32],
                ..r
            },
            Error::KeyMismatch,
        ),
        (
            Enrollment {
                pq_public: other.pq.public_key(),
                ..r
            },
            Error::KeyMismatch,
        ),
        (
            Enrollment {
                status: Status::Revoked,
                ..r
            },
            Error::Revoked,
        ),
    ] {
        assert_eq!(
            TrustStore::new(&[record])
                .unwrap()
                .verify_evidence(&e, &HostVerifier),
            Err(error)
        );
    }
    assert!(
        TrustStore::new(&[Enrollment {
            suite: Suite::RegisteredEd25519,
            ..r
        }])
        .is_err()
    );
    assert!(
        TrustStore::new(&[])
            .unwrap()
            .verify_evidence(&e, &HostVerifier)
            .is_err()
    );
    let mut other_signing = SigningBuffer::new();
    assert!(matches!(
        other_signing.sign(&id.header(), &r, &id.ed, &other.pq),
        Err(Error::KeyMismatch)
    ));
    let wrong_ed = SoftwareEd25519Signer::from_seed([99; 32]);
    assert!(matches!(
        other_signing.sign(&id.header(), &r, &wrong_ed, &id.pq),
        Err(Error::KeyMismatch)
    ));
}

#[test]
fn rotation_preserves_retired_history_and_rejects_ambiguous_enrollment() {
    let id = Identity::new();
    let r = id.record();
    let retired = Enrollment {
        status: Status::Retired,
        ..r
    };
    let other = Identity::new();
    let next = Enrollment {
        epoch: 8,
        first_sequence: 15,
        last_sequence: 30,
        ..other.record()
    };
    assert!(TrustStore::new(&[retired, r]).is_err());
    assert!(TrustStore::new(&[r, next]).is_err());
    assert!(
        TrustStore::new(&[
            retired,
            Enrollment {
                first_sequence: 14,
                ..next
            }
        ])
        .is_err()
    );
    let records = [next, retired];
    let trust = TrustStore::new(&records).unwrap();
    let mut buf = SigningBuffer::new();
    let h = id.header();
    let e = buf.sign(&h, &r, &id.ed, &id.pq).unwrap();
    trust.verify_evidence(&e, &HostVerifier).unwrap();
    assert!(matches!(
        buf.sign(&h, &retired, &id.ed, &id.pq),
        Err(Error::Retired)
    ));
    assert!(matches!(
        buf.sign(
            &h,
            &Enrollment {
                status: Status::Revoked,
                ..r
            },
            &id.ed,
            &id.pq
        ),
        Err(Error::Revoked)
    ));
}

struct MemoryHead(Head);
impl Checkpoint for &mut MemoryHead {
    fn load(&self) -> std::io::Result<Head> {
        Ok(self.0)
    }
    fn advance(&mut self, old: Head, next: Head) -> std::io::Result<()> {
        assert_eq!(self.0, old);
        self.0 = next;
        Ok(())
    }
}

#[test]
fn replay_returns_the_original_verified_signatures() {
    let path = std::env::temp_dir().join(format!("vertices-signed-{}.journal", std::process::id()));
    std::fs::File::create_new(&path).unwrap();
    let id = Identity::new();
    let records = [id.record()];
    let trust = TrustStore::new(&records).unwrap();
    let mut head = MemoryHead(Head::initial(DEVICE, 10));
    let mut j = Journal::open(&path, DEVICE, 10, 60, &mut head).unwrap();
    for i in 0..5 {
        j.append(&reading(i), records[0].keys(), i.into()).unwrap();
    }
    let mut buf = SigningBuffer::new();
    let mut encoded = [0; MAX_EVIDENCE_BYTES];
    let e = buf
        .sign(&j.flush().unwrap(), &records[0], &id.ed, &id.pq)
        .unwrap();
    trust.verify_evidence(&e, &HostVerifier).unwrap();
    let n = e.encode(&mut encoded).unwrap();
    j.seal(&encoded[..n]).unwrap();
    drop(j);
    let mut j = Journal::open(&path, DEVICE, 10, 60, &mut head).unwrap();
    let retry = j.pending_publication().unwrap().unwrap();
    assert_eq!(retry, &encoded[..n]);
    let e = Evidence::decode(retry, Suite::Hybrid).unwrap();
    trust.verify_evidence(&e, &HostVerifier).unwrap();
    let receipt = sha384(retry);
    j.acknowledge(receipt).unwrap();
    drop(j);
    std::fs::remove_file(path).unwrap();
}

#[test]
#[ignore = "run just hybrid-interop with OpenSSL 3.5+ in the Nix shell"]
fn openssl_checks_both_signatures_on_the_same_header() {
    use std::{fs, process::Command};

    let id = Identity::new();
    let mut buffer = SigningBuffer::new();
    let e = buffer
        .sign(&id.header(), &id.record(), &id.ed, &id.pq)
        .unwrap();
    let dir = std::env::temp_dir().join(format!("vertices-interop-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("header.cbor"), e.signing_bytes()).unwrap();
    let mut changed = e.signing_bytes().to_vec();
    *changed.last_mut().unwrap() ^= 1;
    fs::write(dir.join("changed.cbor"), changed).unwrap();

    // DER SubjectPublicKeyInfo prefixes for Ed25519 and id-ml-dsa-65.
    // OpenSSL receives only the public key, raw header and raw signature.
    let ed_prefix = [
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    let pq_prefix = [
        0x30, 0x82, 0x07, 0xb2, 0x30, 0x0b, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04,
        0x03, 0x12, 0x03, 0x82, 0x07, 0xa1, 0x00,
    ];
    for (prefix, key, signature) in [
        (
            ed_prefix.as_slice(),
            id.ed_public.as_slice(),
            e.ed_signature.as_slice(),
        ),
        (
            pq_prefix.as_slice(),
            id.pq.public_key().as_slice(),
            e.pq_signature(),
        ),
    ] {
        fs::write(dir.join("key.der"), [prefix, key].concat()).unwrap();
        fs::write(dir.join("sig.bin"), signature).unwrap();
        for (file, valid) in [("header.cbor", true), ("changed.cbor", false)] {
            let result = Command::new("openssl")
                .current_dir(&dir)
                .args([
                    "pkeyutl", "-verify", "-rawin", "-pubin", "-inkey", "key.der", "-keyform",
                    "DER", "-sigfile", "sig.bin", "-in", file,
                ])
                .output()
                .unwrap();
            assert_eq!(result.status.success(), valid, "{result:?}");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
