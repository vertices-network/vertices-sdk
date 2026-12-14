#![cfg_attr(target_os = "none", no_std)]
//! Platform-neutral adapters for keys owned by external crypto providers.

use core::{ffi::c_void, ptr};
use tiny_keccak::{Hasher, Keccak};
use vertices_crypto::{Ed25519Signer, EvmSigner};

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

pub const EVM_ADDRESS_LEN: usize = 20;
pub const EVM_SIGNATURE_LEN: usize = 65;
pub const ED25519_PUBLIC_KEY_LEN: usize = 32;
pub const ED25519_SIGNATURE_LEN: usize = 64;
const HALF_ORDER: [u8; 32] = [
    0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0x5d, 0x57, 0x6e, 0x73, 0x57, 0xa4, 0x50, 0x1d, 0xdf, 0xe9, 0x2f, 0x46, 0x68, 0x1b, 0x20, 0xa0,
];

pub trait CryptoProvider {
    fn secp256k1_public_key(&self, key: &[u8]) -> Result<[u8; 64], vertices_crypto::Error>;
    fn secp256k1_sign_digest(
        &self,
        key: &[u8],
        digest: &[u8; 32],
    ) -> Result<[u8; EVM_SIGNATURE_LEN], vertices_crypto::Error>;
}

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

pub struct PlatformEvmSigner<'a, P: CryptoProvider> {
    provider: &'a P,
    key: &'a [u8],
    address: [u8; EVM_ADDRESS_LEN],
}

impl<'a, P: CryptoProvider> PlatformEvmSigner<'a, P> {
    pub fn new(provider: &'a P, key: &'a [u8]) -> Result<Self, vertices_crypto::Error> {
        let public_key = provider.secp256k1_public_key(key)?;
        Ok(Self {
            provider,
            key,
            address: ethereum_address(&public_key),
        })
    }
}

impl<P: CryptoProvider> EvmSigner for PlatformEvmSigner<'_, P> {
    fn address(&self) -> [u8; EVM_ADDRESS_LEN] {
        self.address
    }
    fn sign_digest(
        &self,
        digest: &[u8; 32],
    ) -> Result<[u8; EVM_SIGNATURE_LEN], vertices_crypto::Error> {
        let signature = self.provider.secp256k1_sign_digest(self.key, digest)?;
        if !canonical(&signature) {
            return Err(vertices_crypto::Error::SigningFailed);
        }
        Ok(signature)
    }
}

fn ethereum_address(public_key: &[u8; 64]) -> [u8; EVM_ADDRESS_LEN] {
    let mut hash = [0; 32];
    let mut hasher = Keccak::v256();
    hasher.update(public_key);
    hasher.finalize(&mut hash);
    let mut address = [0; EVM_ADDRESS_LEN];
    address.copy_from_slice(&hash[12..]);
    address
}

fn canonical(signature: &[u8; EVM_SIGNATURE_LEN]) -> bool {
    signature[64] <= 1 && signature[32..64] <= HALF_ORDER[..]
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KeyRef {
    pub bytes: *const u8,
    pub len: usize,
}
pub type PublicKeyFn = unsafe extern "C" fn(*mut c_void, KeyRef, *mut u8) -> i32;
pub type SignDigestFn = unsafe extern "C" fn(*mut c_void, KeyRef, *const u8, *mut u8) -> i32;
#[repr(C)]
pub struct Provider {
    pub context: *mut c_void,
    pub public_key: Option<PublicKeyFn>,
    pub sign_digest: Option<SignDigestFn>,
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
///
/// `provider`, `key.bytes` when `key.len` is non-zero, and `output` must be
/// valid for the callback and output buffer contracts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_crypto_evm_address(
    provider: *const Provider,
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
    let mut public_key = [0; 64];
    if unsafe { callback(provider.context, key, public_key.as_mut_ptr()) } != 0 {
        return Status::SigningFailed;
    }
    let address = ethereum_address(&public_key);
    unsafe { ptr::copy_nonoverlapping(address.as_ptr(), output, EVM_ADDRESS_LEN) };
    Status::Ok
}

/// # Safety
///
/// `provider`, `key.bytes` when `key.len` is non-zero, `digest`, and `output`
/// must be valid for the callback and output buffer contracts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_crypto_evm_sign_digest(
    provider: *const Provider,
    key: KeyRef,
    digest: *const u8,
    output: *mut u8,
) -> Status {
    if provider.is_null() || digest.is_null() || output.is_null() || !valid(key) {
        return Status::InvalidArgument;
    }
    let provider = unsafe { &*provider };
    let Some(callback) = provider.sign_digest else {
        return Status::InvalidArgument;
    };
    let mut signature = [0; EVM_SIGNATURE_LEN];
    if unsafe { callback(provider.context, key, digest, signature.as_mut_ptr()) } != 0
        || !canonical(&signature)
    {
        return Status::SigningFailed;
    }
    unsafe { ptr::copy_nonoverlapping(signature.as_ptr(), output, EVM_SIGNATURE_LEN) };
    Status::Ok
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_address() {
        let key = [
            0x79, 0xbe, 0x66, 0x7e, 0xf9, 0xdc, 0xbb, 0xac, 0x55, 0xa0, 0x62, 0x95, 0xce, 0x87,
            0x0b, 0x07, 0x02, 0x9b, 0xfc, 0xdb, 0x2d, 0xce, 0x28, 0xd9, 0x59, 0xf2, 0x81, 0x5b,
            0x16, 0xf8, 0x17, 0x98, 0x48, 0x3a, 0xda, 0x77, 0x26, 0xa3, 0xc4, 0x65, 0x5d, 0xa4,
            0xfb, 0xfc, 0x0e, 0x11, 0x08, 0xa8, 0xfd, 0x17, 0xb4, 0x48, 0xa6, 0x85, 0x54, 0x19,
            0x9c, 0x47, 0xd0, 0x8f, 0xfb, 0x10, 0xd4, 0xb8,
        ];
        assert_eq!(
            ethereum_address(&key),
            [
                0x7e, 0x5f, 0x45, 0x52, 0x09, 0x1a, 0x69, 0x12, 0x5d, 0x5d, 0xfc, 0xb7, 0xb8, 0xc2,
                0x65, 0x90, 0x29, 0x39, 0x5b, 0xdf,
            ]
        );
    }
    #[test]
    fn enforces_low_s_and_parity() {
        let mut signature = [0; EVM_SIGNATURE_LEN];
        signature[32..64].copy_from_slice(&HALF_ORDER);
        assert!(canonical(&signature));
        signature[63] += 1;
        assert!(!canonical(&signature));
        signature[32..64].copy_from_slice(&HALF_ORDER);
        signature[64] = 2;
        assert!(!canonical(&signature));
    }
}
