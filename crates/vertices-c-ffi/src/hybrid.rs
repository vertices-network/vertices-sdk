//! Synchronous fixed-buffer batch signing for the C adapter.
use super::VerticesStatus as Status;
use core::{
    ffi::{c_int, c_void},
    slice,
};
use vertices_core::{
    Error as CoreError, PayloadCodec,
    batch::{Batch, DEFAULT_DEADLINE_SECS, Leaf, MAX_PROOF_BYTES, Proof, Suite},
    enrollment::{Enrollment, MAX_RECORD_BYTES, Status as Policy},
    merkle::MAX_LEAVES,
};
use vertices_crypto::{
    Ed25519Signer, Error,
    hybrid::{MlDsa65Signer, SigningBuffer, TrustStore},
};
use vertices_crypto_portable::{PortableMlDsa65Signer, RamMode};

const _: () = assert!(MAX_LEAVES == 256 && MAX_PROOF_BYTES == 4111 && MAX_RECORD_BYTES == 2062);

#[repr(C)]
pub struct Reading {
    pub sequence: u64,
    pub timestamp: u64,
    pub elapsed: u64,
    pub payload: *const u8,
    pub payload_len: usize,
    pub uri: *const u8,
    pub uri_len: usize,
}

#[repr(C)]
pub struct Signer {
    pub device_id: [u8; 16],
    pub epoch: u32,
    pub codec_id: u16,
    pub codec_version: u16,
    pub ed_public: [u8; 32],
    pub pq_seed: *const [u8; 32],
    pub context: *mut c_void,
    pub sign_ed: Option<unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut u8) -> c_int>,
    pub random: Option<unsafe extern "C" fn(*mut c_void, *mut u8) -> c_int>,
}

#[repr(C)]
pub struct Output {
    pub proof_len: usize,
    pub enrollment_len: usize,
    pub proof: [u8; MAX_PROOF_BYTES],
    pub enrollment: [u8; MAX_RECORD_BYTES],
}

// Only the FFI entry point can construct this wrapper after validating the
// callbacks. A safe Rust caller cannot invoke arbitrary C through Signer.
struct ExternalEd<'a>(&'a Signer);
impl Ed25519Signer for ExternalEd<'_> {
    fn public_key(&self) -> [u8; 32] {
        self.0.ed_public
    }
    fn sign(&self, message: &[u8]) -> Result<[u8; 64], Error> {
        let mut signature = [0; 64];
        let sign = self.0.sign_ed.ok_or(Error::SigningFailed)?;
        let rc = unsafe {
            sign(
                self.0.context,
                message.as_ptr(),
                message.len(),
                signature.as_mut_ptr(),
            )
        };
        if rc != 0 {
            return Err(Error::SigningFailed);
        }
        Ok(signature)
    }
}

/// # Safety
/// See vertices_batch.h. Non-null pointers must be aligned and valid for their
/// declared sizes, output must be exclusive, and callbacks must respect the
/// supplied buffer sizes without changing any input or retaining pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_batch_sign(
    signer: *const Signer,
    readings: *const Reading,
    count: usize,
    selected: usize,
    output: *mut Output,
) -> Status {
    if output.is_null() {
        return Status::InvalidArgument;
    }
    // C may supply uninitialized output storage.
    unsafe { output.write_bytes(0, 1) };
    if signer.is_null()
        || readings.is_null()
        || count > usize::from(MAX_LEAVES)
        || selected >= count
    {
        return Status::InvalidArgument;
    }
    let (signer, inputs, out) = unsafe {
        (
            &*signer,
            slice::from_raw_parts(readings, count),
            &mut *output,
        )
    };
    if signer.pq_seed.is_null()
        || signer.sign_ed.is_none()
        || signer.random.is_none()
        || inputs.iter().any(|r| {
            r.payload.is_null()
                || r.payload_len > isize::MAX as usize
                || (r.uri_len != 0 && r.uri.is_null())
                || r.uri_len > isize::MAX as usize
        })
    {
        return Status::InvalidArgument;
    }
    match unsafe { sign(signer, inputs, selected as u16, out) } {
        Ok(()) => Status::Ok,
        Err(Error::Core(e)) => super::status(e),
        Err(Error::VerificationFailed) => Status::VerificationFailed,
        Err(_) => Status::SigningFailed,
    }
}

// All pointers and callback lifetimes are covered by vertices_batch_sign.
unsafe fn sign(
    s: &Signer,
    inputs: &[Reading],
    selected: u16,
    out: &mut Output,
) -> Result<(), Error> {
    let mode = RamMode::default();
    let random = s.random.ok_or(Error::SigningFailed)?;
    let pq = PortableMlDsa65Signer::from_seed(unsafe { &*s.pq_seed }, mode, |bytes| {
        if unsafe { random(s.context, bytes.as_mut_ptr()) } != 0 {
            return Err(Error::SigningFailed);
        }
        Ok(())
    })?;
    let record = Enrollment {
        device_id: s.device_id,
        epoch: s.epoch,
        suite: Suite::Hybrid,
        first_sequence: 1,
        last_sequence: u64::MAX,
        status: Policy::Active,
        ed_public: &s.ed_public,
        pq_public: pq.public_key(),
    };
    let keys = record.keys();
    let read = |i: u16| -> Result<Leaf, CoreError> {
        let r = &inputs[usize::from(i)];
        let payload = unsafe { slice::from_raw_parts(r.payload, r.payload_len) };
        let uri = if r.uri_len == 0 {
            &[]
        } else {
            unsafe { slice::from_raw_parts(r.uri, r.uri_len) }
        };
        Leaf::new(
            s.device_id,
            r.sequence,
            r.timestamp,
            payload,
            PayloadCodec {
                id: s.codec_id,
                version: s.codec_version,
            },
            uri,
        )
    };
    let mut batch = Batch::new(keys, inputs[0].sequence, DEFAULT_DEADLINE_SECS)?;
    for (i, input) in inputs.iter().enumerate() {
        batch.push(&read(i as u16)?, keys, input.elapsed)?;
    }
    let mut buffer = SigningBuffer::new();
    let signed = buffer.sign(&batch.flush()?, &record, &ExternalEd(s), &pq)?;
    TrustStore::new(&[record])?.verify_evidence(&signed, &mode)?;
    let proof = Proof::from_leaves(selected, signed, read)?;
    let len = proof.encode(&mut out.proof)?;
    out.enrollment_len = record.encode(&mut out.enrollment)?;
    out.proof_len = len;
    Ok(())
}
