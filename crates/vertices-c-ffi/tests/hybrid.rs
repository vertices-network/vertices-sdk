#![cfg(any(feature = "hybrid-reduced", feature = "hybrid-full"))]
use core::{
    ffi::{c_int, c_void},
    ptr, slice,
};
use vertices_c_ffi::{VerticesStatus as Status, hybrid::*};
use vertices_core::enrollment::Enrollment;
use vertices_crypto::{Ed25519Signer, hybrid::TrustStore, software::SoftwareEd25519Signer};
use vertices_crypto_host::HostVerifier;

unsafe extern "C" fn ed(_: *mut c_void, msg: *const u8, len: usize, out: *mut u8) -> c_int {
    let signer = SoftwareEd25519Signer::from_seed([0x42; 32]);
    let signature = signer
        .sign(unsafe { slice::from_raw_parts(msg, len) })
        .unwrap();
    unsafe { ptr::copy_nonoverlapping(signature.as_ptr(), out, 64) };
    0
}

unsafe extern "C" fn random(_: *mut c_void, out: *mut u8) -> c_int {
    unsafe { out.write_bytes(0x75, 32) };
    0
}

unsafe extern "C" fn fail(_: *mut c_void, _: *mut u8) -> c_int {
    -1
}
unsafe extern "C" fn fail_ed(_: *mut c_void, _: *const u8, _: usize, _: *mut u8) -> c_int {
    -1
}

fn signer() -> Signer {
    Signer {
        device_id: *b"vertices-device1",
        epoch: 1,
        codec_id: 1,
        codec_version: 1,
        ed_public: SoftwareEd25519Signer::from_seed([0x42; 32]).public_key(),
        pq_seed: &[0x24; 32],
        context: ptr::null_mut(),
        sign_ed: Some(ed),
        random: Some(random),
    }
}
fn readings(count: usize) -> Vec<Reading> {
    (0..count)
        .map(|i| Reading {
            sequence: 10 + i as u64,
            timestamp: 1725000000 + i as u64,
            elapsed: i as u64 / 10,
            payload: b"temperature".as_ptr(),
            payload_len: 11,
            uri: b"ipfs://uri".as_ptr(),
            uri_len: 10,
        })
        .collect()
}
fn output() -> Output {
    Output {
        proof_len: 1,
        enrollment_len: 1,
        proof: [0; 4111],
        enrollment: [0; 2062],
    }
}

#[test]
fn disclosures_verify_with_independent_host_provider() {
    for (count, index) in [(1, 0), (5, 0), (5, 2), (5, 4), (256, 255)] {
        let inputs = readings(count);
        let mut out = output();
        assert_eq!(
            unsafe { vertices_batch_sign(&signer(), inputs.as_ptr(), count, index, &mut out) },
            Status::Ok
        );
        let record = Enrollment::decode(&out.enrollment[..out.enrollment_len]).unwrap();
        let store_records = [record];
        let store = TrustStore::new(&store_records).unwrap();
        let bytes = &out.proof[..out.proof_len];
        let proof = store
            .authenticate_proof(bytes, b"temperature", b"ipfs://uri", &HostVerifier)
            .unwrap();
        assert_eq!(proof.index() as usize, index);
        assert_eq!(proof.leaf().sequence, 10 + index as u64);
        assert_eq!(proof.evidence().header().count as usize, count);
        assert!(
            store
                .verify_proof(bytes, b"changed", b"ipfs://uri", &HostVerifier)
                .is_err()
        );
    }
}

#[test]
fn invalid_inputs_or_failed_callbacks_never_publish_lengths() {
    let mut s = signer();
    let mut inputs = readings(5);
    let reject = |s: &Signer, rows: *const Reading, n, index, status| {
        let mut out = output();
        assert_eq!(
            unsafe { vertices_batch_sign(s, rows, n, index, &mut out) },
            status
        );
        assert_eq!((out.proof_len, out.enrollment_len), (0, 0));
    };
    for (n, i) in [(0, 0), (5, 5), (257, 0)] {
        reject(&s, inputs.as_ptr(), n, i, Status::InvalidArgument);
    }
    reject(&s, ptr::null(), 5, 0, Status::InvalidArgument);
    inputs[2].sequence += 1;
    reject(&s, inputs.as_ptr(), 5, 0, Status::InvalidObservation);
    inputs[2].sequence -= 1;
    inputs[4].elapsed = 60;
    reject(&s, inputs.as_ptr(), 5, 0, Status::InvalidObservation);
    inputs[4].elapsed = 1;
    s.sign_ed = None;
    reject(&s, inputs.as_ptr(), 5, 0, Status::InvalidArgument);
    s.sign_ed = Some(fail_ed);
    reject(&s, inputs.as_ptr(), 5, 0, Status::SigningFailed);
    s.sign_ed = Some(ed);
    s.random = Some(fail);
    reject(&s, inputs.as_ptr(), 5, 0, Status::SigningFailed);
    s.random = Some(random);
    s.ed_public[0] ^= 1;
    reject(&s, inputs.as_ptr(), 5, 0, Status::VerificationFailed);
    inputs[1].payload = ptr::null();
    reject(&s, inputs.as_ptr(), 5, 0, Status::InvalidArgument);
}

#[cfg(feature = "journal")]
#[test]
fn journal_retains_the_exact_verified_batch_until_acknowledgement() {
    use core::mem::MaybeUninit;
    use vertices_c_ffi::journal::*;
    use vertices_core::{
        batch::{Evidence, MAX_HEADER_BYTES, Suite},
        sha384,
    };
    let identity = signer();
    let inputs = readings(1);
    let mut output = output();
    let mut slots = [0; 256];
    let cfg = Config {
        device_id: identity.device_id,
        first: 10,
        deadline_secs: 60,
        capacity: 1,
        slots: slots.as_mut_ptr(),
        context: ptr::null_mut(),
        read: None,
        write: None,
        load: None,
        advance: None,
    };
    let mut memory = MaybeUninit::<Handle>::uninit();
    let log = memory.as_mut_ptr();
    unsafe {
        assert_eq!(
            vertices_batch_sign(&identity, inputs.as_ptr(), 1, 0, &mut output),
            Status::Ok
        );
        let pin = Enrollment::decode(&output.enrollment[..output.enrollment_len]).unwrap();
        let keys = pin.keys();
        let mut sample = Sample {
            keys: Identity {
                device_id: keys.device_id,
                epoch: keys.epoch,
                key_set_id: keys.key_set_id,
            },
            sequence: 10,
            timestamp: inputs[0].timestamp,
            codec_id: 1,
            codec_version: 1,
            payload_len: 11,
            uri_len: 10,
            data: [0; 188],
        };
        sample.data[..21].copy_from_slice(b"temperatureipfs://uri");
        assert_eq!(vertices_journal_open(log, &cfg), Status::Ok);
        let mut full = 0;
        assert_eq!(
            vertices_journal_append(log, &sample, 0, &mut full),
            Status::Ok
        );
        assert_eq!(full, 1);
        let mut header = [0; MAX_HEADER_BYTES];
        let mut len = 0;
        assert_eq!(
            vertices_journal_header(log, 0, ptr::null(), &mut header, &mut len),
            Status::Ok
        );
        assert_eq!(
            vertices_journal_seal_proof(log, output.proof.as_ptr(), output.proof_len),
            Status::Ok
        );
        let mut out = MaybeUninit::<Info>::uninit();
        assert_eq!(vertices_journal_info(log, out.as_mut_ptr()), Status::Ok);
        let info = out.assume_init();
        let bytes = slice::from_raw_parts(info.pending, info.pending_len);
        let evidence = Evidence::decode(bytes, Suite::Hybrid).unwrap();
        assert_eq!(evidence.signing_bytes(), &header[..len]);
        TrustStore::new(&[pin])
            .unwrap()
            .verify_evidence(&evidence, &HostVerifier)
            .unwrap();
        let digest = sha384(bytes);
        assert_eq!(info.digest, digest);
        assert_eq!(
            vertices_journal_acknowledge(log, &[0; 48]),
            Status::InvalidState
        );
        assert_eq!(vertices_journal_acknowledge(log, &digest), Status::Ok);
        let mut after = MaybeUninit::<Info>::uninit();
        assert_eq!(vertices_journal_info(log, after.as_mut_ptr()), Status::Ok);
        let after = after.assume_init();
        assert_eq!(
            (after.count, after.next_sequence, after.pending_len),
            (0, 11, 0)
        );
    }
}
