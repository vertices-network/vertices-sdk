//! A classical Ed25519 receipt for a specific immutable evidence envelope.
//! Pin a separate receiver key. The digest covers the signed header (including
//! device, epoch, sequence range and root) and both original signatures.
use crate::{Ed25519Signer, Error};
use vertices_core::sha384;

const DOMAIN: &[u8] = b"vertices.network/delivery-ack/v1";

fn message(evidence: &[u8]) -> [u8; DOMAIN.len() + 48] {
    let mut bytes = [0; DOMAIN.len() + 48];
    bytes[..DOMAIN.len()].copy_from_slice(DOMAIN);
    bytes[DOMAIN.len()..].copy_from_slice(&sha384(evidence));
    bytes
}

/// Only sign after verifying and durably storing the complete batch.
pub fn sign(signer: &impl Ed25519Signer, evidence: &[u8]) -> Result<[u8; 64], Error> {
    signer.sign(&message(evidence))
}

/// Authenticate an ACK against locally retained evidence. Pass the returned
/// digest to the journal only on success. Never take the key from the ACK.
#[cfg(feature = "software")]
pub fn verify(
    receiver: &[u8; 32],
    evidence: &[u8],
    signature: &[u8; 64],
) -> Result<[u8; 48], Error> {
    use ed25519_dalek::{Signature, VerifyingKey};
    let bytes = message(evidence);
    VerifyingKey::from_bytes(receiver)
        .and_then(|key| key.verify_strict(&bytes, &Signature::from_bytes(signature)))
        .map_err(|_| Error::VerificationFailed)?;
    Ok(bytes[DOMAIN.len()..].try_into().unwrap())
}
