#![cfg_attr(target_os = "none", no_std)]
//! Platform-neutral adapters for keys owned by external crypto providers.

use core::{ffi::c_void, ptr};
use vertices_crypto::Ed25519Signer;

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

pub const ED25519_PUBLIC_KEY_LEN: usize = 32;
pub const ED25519_SIGNATURE_LEN: usize = 64;
pub trait Ed25519Provider {
    fn ed25519_public_key(
        &self,
        key: &[u8],
    ) -> Result<[u8; ED25519_PUBLIC_KEY_LEN], vertices_crypto::Error>;
    fn ed25519_sign(
        &self,
        key: &[u8],
        message: &[u8],
    ) -> Result<[u8; ED25519_SIGNATURE_LEN], vertices_crypto::Error>;
}

pub struct PlatformEd25519Signer<'a, P: Ed25519Provider> {
    provider: &'a P,
    key: &'a [u8],
    public_key: [u8; ED25519_PUBLIC_KEY_LEN],
}

impl<'a, P: Ed25519Provider> PlatformEd25519Signer<'a, P> {
    pub fn new(provider: &'a P, key: &'a [u8]) -> Result<Self, vertices_crypto::Error> {
        Ok(Self {
            provider,
            key,
            public_key: provider.ed25519_public_key(key)?,
        })
    }
}

impl<P: Ed25519Provider> Ed25519Signer for PlatformEd25519Signer<'_, P> {
    fn public_key(&self) -> [u8; ED25519_PUBLIC_KEY_LEN] {
        self.public_key
    }
    fn sign(&self, message: &[u8]) -> Result<[u8; ED25519_SIGNATURE_LEN], vertices_crypto::Error> {
        self.provider.ed25519_sign(self.key, message)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KeyRef {
    pub bytes: *const u8,
    pub len: usize,
}
pub type Ed25519PublicKeyFn = unsafe extern "C" fn(*mut c_void, KeyRef, *mut u8) -> i32;
pub type Ed25519SignFn =
    unsafe extern "C" fn(*mut c_void, KeyRef, *const u8, usize, *mut u8) -> i32;
#[repr(C)]
pub struct Ed25519ProviderFfi {
    pub context: *mut c_void,
    pub public_key: Option<Ed25519PublicKeyFn>,
    pub sign: Option<Ed25519SignFn>,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Ok = 0,
    InvalidArgument = 1,
    SigningFailed = 4,
}

fn valid(key: KeyRef) -> bool {
    key.len == 0 || !key.bytes.is_null()
}

/// # Safety
/// `provider`, key bytes when non-empty, and `output` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_crypto_ed25519_public_key(
    provider: *const Ed25519ProviderFfi,
    key: KeyRef,
    output: *mut u8,
) -> Status {
    if provider.is_null() || output.is_null() || !valid(key) {
        return Status::InvalidArgument;
    }
    let provider = unsafe { &*provider };
    let Some(callback) = provider.public_key else {
        return Status::InvalidArgument;
    };
    let mut public_key = [0; ED25519_PUBLIC_KEY_LEN];
    if unsafe { callback(provider.context, key, public_key.as_mut_ptr()) } != 0 {
        return Status::SigningFailed;
    }
    unsafe { ptr::copy_nonoverlapping(public_key.as_ptr(), output, public_key.len()) };
    Status::Ok
}

/// # Safety
/// `provider`, key bytes when non-empty, `message` when non-empty, and
/// `output` must be valid for the specified lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_crypto_ed25519_sign(
    provider: *const Ed25519ProviderFfi,
    key: KeyRef,
    message: *const u8,
    message_len: usize,
    output: *mut u8,
) -> Status {
    if provider.is_null()
        || output.is_null()
        || !valid(key)
        || (message_len != 0 && message.is_null())
    {
        return Status::InvalidArgument;
    }
    let provider = unsafe { &*provider };
    let Some(callback) = provider.sign else {
        return Status::InvalidArgument;
    };
    let mut signature = [0; ED25519_SIGNATURE_LEN];
    if unsafe {
        callback(
            provider.context,
            key,
            message,
            message_len,
            signature.as_mut_ptr(),
        )
    } != 0
    {
        return Status::SigningFailed;
    }
    unsafe { ptr::copy_nonoverlapping(signature.as_ptr(), output, signature.len()) };
    Status::Ok
}
