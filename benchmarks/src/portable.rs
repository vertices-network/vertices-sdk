//! Test-only glue for the pinned portable mldsa-native build. Its serial
//! FIPS 202 API uses tiny-keccak on both host and MCU.
use core::{
    ffi::c_int,
    mem::{align_of, size_of},
    slice,
};
use ed25519_dalek::{Signature, VerifyingKey};
use tiny_keccak::{Hasher, Shake, Xof};
use vertices_crypto::{
    Error,
    hybrid::{MlDsa65PublicKey, MlDsa65Signature, MlDsa65Signer, Verifier},
};

// See native/shake.h. Only C calls these private callbacks. Each context is
// initialized before use and lives until release. Input and output never
// overlap the context. SHAKE finalization happens on the first squeeze.
const _: () = assert!(size_of::<Shake>() <= 256 && align_of::<Shake>() <= align_of::<u64>());
const _: () = assert!(!core::mem::needs_drop::<Shake>());

#[unsafe(no_mangle)]
unsafe extern "C" fn bench_xof_init(ctx: *mut Shake, bits: c_int) {
    unsafe {
        ctx.write(if bits == 128 {
            Shake::v128()
        } else {
            Shake::v256()
        })
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn bench_xof_absorb(ctx: *mut Shake, input: *const u8, len: usize) {
    if len != 0 {
        unsafe { (*ctx).update(slice::from_raw_parts(input, len)) }
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn bench_xof_squeeze(output: *mut u8, len: usize, ctx: *mut Shake) {
    if len != 0 {
        unsafe { (*ctx).squeeze(slice::from_raw_parts_mut(output, len)) }
    }
}

unsafe extern "C" {
    fn vertices_mld_keypair_internal(pk: *mut u8, sk: *mut u8, seed: *const u8) -> c_int;
    fn vertices_mld_signature_internal(
        sig: *mut u8,
        m: *const u8,
        n: usize,
        prefix: *const u8,
        prefix_len: usize,
        random: *const u8,
        sk: *const u8,
        external_mu: c_int,
    ) -> c_int;
    fn vertices_mld_verify(
        sig: *const u8,
        m: *const u8,
        n: usize,
        ctx: *const u8,
        ctx_len: usize,
        pk: *const u8,
    ) -> c_int;
}

pub struct TestKey {
    public: MlDsa65PublicKey,
    secret: [u8; 4032],
    pub random: [u8; 32],
}

impl TestKey {
    pub fn generate() -> Result<Self, Error> {
        let mut key = Self {
            public: [0; 1952],
            secret: [0; 4032],
            random: [0; 32],
        };
        // Same public fixture as vertices-sim. Buffers have ML-DSA-65 sizes.
        let rc = unsafe {
            vertices_mld_keypair_internal(
                key.public.as_mut_ptr(),
                key.secret.as_mut_ptr(),
                [0x24; 32].as_ptr(),
            )
        };
        if rc != 0 {
            return Err(Error::SigningFailed);
        }
        Ok(key)
    }
}

impl MlDsa65Signer for TestKey {
    fn public_key(&self) -> &MlDsa65PublicKey {
        &self.public
    }
    fn sign(&self, message: &[u8], output: &mut MlDsa65Signature) -> Result<(), Error> {
        // Pure ML-DSA with empty context uses 0x00 || 0x00 before the message.
        let rc = unsafe {
            vertices_mld_signature_internal(
                output.as_mut_ptr(),
                message.as_ptr(),
                message.len(),
                [0, 0].as_ptr(),
                2,
                self.random.as_ptr(),
                self.secret.as_ptr(),
                0,
            )
        };
        if rc != 0 {
            return Err(Error::SigningFailed);
        }
        Ok(())
    }
}

pub struct Portable;
impl Verifier for Portable {
    fn verify_ed25519(
        &self,
        key: &[u8; 32],
        message: &[u8],
        signature: &[u8; 64],
    ) -> Result<(), Error> {
        VerifyingKey::from_bytes(key)
            .and_then(|k| k.verify_strict(message, &Signature::from_bytes(signature)))
            .map_err(|_| Error::VerificationFailed)
    }
    fn verify_ml_dsa65(
        &self,
        key: &MlDsa65PublicKey,
        message: &[u8],
        sig: &MlDsa65Signature,
    ) -> Result<(), Error> {
        // The fixed-size input references outlive the call. Context is empty.
        let rc = unsafe {
            vertices_mld_verify(
                sig.as_ptr(),
                message.as_ptr(),
                message.len(),
                core::ptr::null(),
                0,
                key.as_ptr(),
            )
        };
        if rc != 0 {
            return Err(Error::VerificationFailed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vertices_crypto_host::HostVerifier;

    #[test]
    fn portable_signature_matches_host_policy() {
        let mut key = TestKey::generate().unwrap();
        key.random = [0x75; 32]; // reproducible signing fixture only
        let mut signature = [0; 3309];
        key.sign(b"fixture", &mut signature).unwrap();
        let public = key.public_key();
        HostVerifier
            .verify_ml_dsa65(public, b"fixture", &signature)
            .unwrap();
        Portable
            .verify_ml_dsa65(public, b"fixture", &signature)
            .unwrap();
        assert!(
            Portable
                .verify_ml_dsa65(public, b"changed", &signature)
                .is_err()
        );
        signature[0] ^= 1;
        assert!(
            Portable
                .verify_ml_dsa65(public, b"fixture", &signature)
                .is_err()
        );
    }
}
