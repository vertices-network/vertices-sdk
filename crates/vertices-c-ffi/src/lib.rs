#![cfg_attr(target_os = "none", no_std)]

//! Fixed-buffer, platform-neutral C ABI for the Vertices observation envelope.
//!
//! This adapter is the only SDK crate allowed to use raw pointers. Protocol
//! implementation remains in `vertices-core`, which continues to forbid unsafe
//! code.

use core::{ptr, slice};
use vertices_core::{
    Error, MAX_ENVELOPE_BYTES, MAX_SIGNING_BYTES, ObservationBuilder, PayloadCodec,
};

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

pub const VERTICES_DEVICE_ID_LEN: usize = 16;
pub const VERTICES_SIGNATURE_LEN: usize = 64;
pub const VERTICES_CONTENT_HASH_LEN: usize = 32;
pub const VERTICES_METADATA_URI_MAX_LEN: usize = 96;

// Keep the device adapter tied to the SDK's protocol interfaces while the
// transport and hardware signer are implemented in later milestones. In
// particular, this does not enable `vertices-crypto/software`.
#[allow(dead_code)]
fn protocol_interfaces_are_available<
    S: vertices_crypto::Ed25519Signer,
    T: vertices_base::RpcTransport,
>() {
}

#[repr(C)]
pub struct VerticesObservationInput {
    pub device_id: [u8; VERTICES_DEVICE_ID_LEN],
    pub sequence: u64,
    pub timestamp: u64,
    pub payload: *const u8,
    pub payload_len: usize,
    pub payload_codec_id: u16,
    pub payload_codec_version: u16,
    pub metadata_uri: *const u8,
    pub metadata_uri_len: usize,
    pub signature: [u8; VERTICES_SIGNATURE_LEN],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerticesStatus {
    Ok = 0,
    InvalidArgument = 1,
    BufferTooSmall = 2,
    InvalidObservation = 3,
}

fn status(error: Error) -> VerticesStatus {
    match error {
        Error::BufferTooSmall => VerticesStatus::BufferTooSmall,
        _ => VerticesStatus::InvalidObservation,
    }
}

fn encode(
    input: &VerticesObservationInput,
    payload: &[u8],
    metadata_uri: &[u8],
    signing_bytes: &mut [u8],
    envelope: &mut [u8],
) -> Result<([u8; VERTICES_CONTENT_HASH_LEN], usize, usize), Error> {
    let builder = ObservationBuilder::<VERTICES_METADATA_URI_MAX_LEN>::new(
        input.device_id,
        input.sequence,
        input.timestamp,
        payload,
        PayloadCodec {
            id: input.payload_codec_id,
            version: input.payload_codec_version,
        },
        metadata_uri,
    )?;
    let signing_len = builder.signing_bytes(signing_bytes)?;
    let observation = builder.build(input.signature);
    let envelope_len = observation.encode_cbor(envelope)?;
    Ok((observation.content_hash()?, signing_len, envelope_len))
}

/// Encodes a v1 Vertices observation using only caller-owned fixed buffers.
///
/// All pointers must be valid for their associated lengths. `payload` and
/// `metadata_uri` may be null only when their length is zero. Output pointers
/// must be non-null and their capacities must cover the requested data.
/// # Safety
///
/// The caller must provide valid pointers and capacities matching the
/// documented input and output buffers. Any non-zero-length input pointer
/// must be non-null, and output buffers must be writable for their capacities.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn vertices_observation_encode(
    input: *const VerticesObservationInput,
    signing_output: *mut u8,
    signing_capacity: usize,
    signing_len: *mut usize,
    envelope_output: *mut u8,
    envelope_capacity: usize,
    envelope_len: *mut usize,
    content_hash_output: *mut u8,
) -> VerticesStatus {
    if input.is_null()
        || signing_output.is_null()
        || signing_len.is_null()
        || envelope_output.is_null()
        || envelope_len.is_null()
        || content_hash_output.is_null()
        || signing_capacity < MAX_SIGNING_BYTES
        || envelope_capacity < MAX_ENVELOPE_BYTES
    {
        return VerticesStatus::InvalidArgument;
    }

    // SAFETY: the caller contract above requires each pointer to be valid for
    // the specified length. The supplied buffers remain entirely caller-owned.
    let input = unsafe { &*input };
    if (input.payload_len != 0 && input.payload.is_null())
        || (input.metadata_uri_len != 0 && input.metadata_uri.is_null())
    {
        return VerticesStatus::InvalidArgument;
    }
    let payload = unsafe { slice::from_raw_parts(input.payload, input.payload_len) };
    let metadata_uri = unsafe { slice::from_raw_parts(input.metadata_uri, input.metadata_uri_len) };
    let signing = unsafe { slice::from_raw_parts_mut(signing_output, signing_capacity) };
    let envelope = unsafe { slice::from_raw_parts_mut(envelope_output, envelope_capacity) };

    match encode(input, payload, metadata_uri, signing, envelope) {
        Ok((content_hash, encoded_signing_len, encoded_envelope_len)) => {
            unsafe {
                *signing_len = encoded_signing_len;
                *envelope_len = encoded_envelope_len;
                ptr::copy_nonoverlapping(
                    content_hash.as_ptr(),
                    content_hash_output,
                    VERTICES_CONTENT_HASH_LEN,
                );
            }
            VerticesStatus::Ok
        }
        Err(error) => status(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_the_reference_vector() {
        let payload = b"temperature-celsius=21.5";
        let metadata_uri = b"ipfs://bafy-vertices-reference-example";
        let input = VerticesObservationInput {
            device_id: *b"vertices-device1",
            sequence: 1,
            timestamp: 1_725_000_000,
            payload: payload.as_ptr(),
            payload_len: payload.len(),
            payload_codec_id: 1,
            payload_codec_version: 1,
            metadata_uri: metadata_uri.as_ptr(),
            metadata_uri_len: metadata_uri.len(),
            signature: [
                0x8f, 0x2b, 0x50, 0xa6, 0x7b, 0xca, 0xc8, 0xfe, 0x13, 0xd2, 0x71, 0x01, 0x72, 0x2f,
                0x69, 0x89, 0x74, 0xc6, 0x47, 0x86, 0x28, 0xe3, 0x74, 0x7f, 0x5a, 0x57, 0x9b, 0xba,
                0xed, 0x80, 0x93, 0xd1, 0x40, 0x9c, 0xb0, 0x30, 0x70, 0xf0, 0x38, 0xbf, 0x64, 0xeb,
                0x38, 0x99, 0xb9, 0x82, 0x2f, 0xca, 0xd2, 0xdc, 0xd5, 0xe8, 0xb3, 0xa8, 0x05, 0xa8,
                0xaf, 0x60, 0x48, 0x71, 0x8e, 0xfb, 0x6a, 0x0d,
            ],
        };
        let mut signing = [0; MAX_SIGNING_BYTES];
        let mut envelope = [0; MAX_ENVELOPE_BYTES];
        let (hash, signing_len, envelope_len) =
            encode(&input, payload, metadata_uri, &mut signing, &mut envelope).unwrap();

        assert_eq!(signing_len, 137);
        assert_eq!(envelope_len, 170);
        assert_eq!(
            hash,
            [
                0xf8, 0x6f, 0x51, 0x99, 0x57, 0x59, 0xf8, 0x51, 0x69, 0x57, 0x66, 0x50, 0x9a, 0x5b,
                0x69, 0x9d, 0xc6, 0x7f, 0xf6, 0x8e, 0xf1, 0x18, 0x8d, 0x1f, 0x9b, 0x54, 0x74, 0x7b,
                0x0f, 0x47, 0x4a, 0xca,
            ]
        );
    }
}
