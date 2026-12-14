#![no_std]
//! Experimental portable ML-DSA-65 signing and hybrid verification.
//!
//! The default `reduced-ram` feature trades recomputation for stack space.
//! Enable `full-ram` with default features disabled for full-only firmware.
//! Enable both to change modes at runtime. Size the task for the largest
//! mode it can use. This software provider holds the expanded key in RAM.
//!
//! ```
//! use vertices_crypto::Error;
//! use vertices_crypto_portable::{PortableMlDsa65Signer, RamMode};
//!
//! fn configure(seed: &[u8; 32], rng: fn(&mut [u8; 32]) -> Result<(), Error>)
//!     -> Result<(), Error>
//! {
//!     let signer = PortableMlDsa65Signer::from_seed(seed, RamMode::default(), rng)?;
//!     // Pass &signer to SigningBuffer::sign and &signer.ram_mode() to
//!     // TrustStore::verify_evidence.
//!     Ok(())
//! }
//! ```
use core::{
    cell::RefCell,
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
use zeroize::Zeroizing;

// These fixed buffer sizes are part of the native ML-DSA-65 ABI.
const _: () = assert!(size_of::<MlDsa65PublicKey>() == 1952);
const _: () = assert!(size_of::<MlDsa65Signature>() == 3309);

// See native/shake.h. Only C calls these private callbacks. Each context is
// initialized before use and lives until release. Input and output never
// overlap the context. SHAKE finalization happens on the first squeeze.
const _: () = assert!(size_of::<Shake>() <= 256 && align_of::<Shake>() <= align_of::<u64>());
const _: () = assert!(!core::mem::needs_drop::<Shake>());

#[unsafe(no_mangle)]
unsafe extern "C" fn vertices_xof_init(ctx: *mut Shake, bits: c_int) {
    unsafe {
        ctx.write(if bits == 128 {
            Shake::v128()
        } else {
            Shake::v256()
        })
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn vertices_xof_absorb(ctx: *mut Shake, input: *const u8, len: usize) {
    if len != 0 {
        unsafe { (*ctx).update(slice::from_raw_parts(input, len)) }
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn vertices_xof_squeeze(output: *mut u8, len: usize, ctx: *mut Shake) {
    if len != 0 {
        unsafe { (*ctx).squeeze(slice::from_raw_parts_mut(output, len)) }
    }
}

// Both configurations export the same ABI under different C namespaces.
macro_rules! backend {
    ($module:ident, $prefix:literal) => {
        mod $module {
            use super::c_int;
            unsafe extern "C" {
                #[link_name = concat!($prefix, "_keypair_internal")]
                pub(super) fn keypair_internal(pk: *mut u8, sk: *mut u8, seed: *const u8) -> c_int;
                #[link_name = concat!($prefix, "_signature_internal")]
                pub(super) fn signature_internal(
                    sig: *mut u8,
                    m: *const u8,
                    n: usize,
                    prefix: *const u8,
                    prefix_len: usize,
                    random: *const u8,
                    sk: *const u8,
                    external_mu: c_int,
                ) -> c_int;
                #[link_name = concat!($prefix, "_verify")]
                pub(super) fn verify(
                    sig: *const u8,
                    m: *const u8,
                    n: usize,
                    ctx: *const u8,
                    ctx_len: usize,
                    pk: *const u8,
                ) -> c_int;
            }
        }
    };
}

#[cfg(any(feature = "reduced-ram", not(feature = "full-ram")))]
backend!(reduced, "vertices_mld");
#[cfg(feature = "full-ram")]
backend!(full, "vertices_full");

/// Memory strategy for key expansion, signing and hybrid verification.
/// With both features enabled, the default stays reduced even if another
/// dependency enables full RAM via Cargo feature unification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RamMode {
    /// Recompute intermediates to minimize stack use.
    #[cfg(any(feature = "reduced-ram", not(feature = "full-ram")))]
    #[default]
    Reduced,
    /// Retain intermediates on the stack to reduce signing latency.
    #[cfg(feature = "full-ram")]
    #[cfg_attr(not(feature = "reduced-ram"), default)]
    Full,
}

/// Software signing key with a caller-provided source of signing randomness.
/// The expanded secret is cleared on drop. The caller owns the seed.
pub struct PortableMlDsa65Signer<R> {
    mode: RamMode,
    public: MlDsa65PublicKey,
    secret: Zeroizing<[u8; 4032]>,
    random: RefCell<R>,
}

impl<R: FnMut(&mut [u8; 32]) -> Result<(), Error>> PortableMlDsa65Signer<R> {
    /// Expand a provisioned secret seed. The callback must fill all 32 bytes
    /// with fresh cryptographically secure randomness on each call or fail.
    #[inline(never)]
    pub fn from_seed(seed: &[u8; 32], mode: RamMode, random: R) -> Result<Self, Error> {
        let mut key = Self {
            mode,
            public: [0; 1952],
            secret: Zeroizing::new([0; 4032]),
            random: RefCell::new(random),
        };
        let call = match mode {
            #[cfg(any(feature = "reduced-ram", not(feature = "full-ram")))]
            RamMode::Reduced => reduced::keypair_internal,
            #[cfg(feature = "full-ram")]
            RamMode::Full => full::keypair_internal,
        };
        // The fixed-size key buffers and seed match the ML-DSA-65 ABI.
        let rc = unsafe {
            call(
                key.public.as_mut_ptr(),
                key.secret.as_mut_ptr(),
                seed.as_ptr(),
            )
        };
        if rc != 0 {
            return Err(Error::SigningFailed);
        }
        Ok(key)
    }

    /// The current strategy also implements the SDK's hybrid verifier.
    pub fn ram_mode(&self) -> RamMode {
        self.mode
    }

    /// Switch the next operation without regenerating or rotating the key.
    /// The task must have enough stack for the selected mode.
    pub fn set_ram_mode(&mut self, mode: RamMode) {
        self.mode = mode;
    }
}

impl<R: FnMut(&mut [u8; 32]) -> Result<(), Error>> MlDsa65Signer for PortableMlDsa65Signer<R> {
    fn public_key(&self) -> &MlDsa65PublicKey {
        &self.public
    }
    fn sign(&self, message: &[u8], output: &mut MlDsa65Signature) -> Result<(), Error> {
        output.fill(0);
        let mut random = Zeroizing::new([0; 32]);
        let mut fill = self
            .random
            .try_borrow_mut()
            .map_err(|_| Error::SigningFailed)?;
        fill(&mut random)?;
        // Pure ML-DSA with empty context uses 0x00 || 0x00 before the message.
        let call = match self.mode {
            #[cfg(any(feature = "reduced-ram", not(feature = "full-ram")))]
            RamMode::Reduced => reduced::signature_internal,
            #[cfg(feature = "full-ram")]
            RamMode::Full => full::signature_internal,
        };
        let rc = unsafe {
            call(
                output.as_mut_ptr(),
                message.as_ptr(),
                message.len(),
                [0, 0].as_ptr(),
                2,
                random.as_ptr(),
                self.secret.as_ptr(),
                0,
            )
        };
        if rc != 0 {
            output.fill(0);
            return Err(Error::SigningFailed);
        }
        Ok(())
    }
}

impl Verifier for RamMode {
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
        let call = match *self {
            #[cfg(any(feature = "reduced-ram", not(feature = "full-ram")))]
            RamMode::Reduced => reduced::verify,
            #[cfg(feature = "full-ram")]
            RamMode::Full => full::verify,
        };
        let rc = unsafe {
            call(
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
