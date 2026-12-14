#![forbid(unsafe_code)]

//! Native desktop provider for the allocation-free Vertices interfaces.
//! AWS-LC uses native code and heap memory. Keep this crate off the MCU.
use aws_lc_rs::signature::{ML_DSA_65, UnparsedPublicKey};
use ed25519_dalek::{Signature, VerifyingKey};
use vertices_crypto::{
    Error,
    hybrid::{MlDsa65PublicKey, MlDsa65Signature, Verifier},
};

/// Strict Ed25519 plus pure ML-DSA-65 with an empty context.
pub struct HostVerifier;

impl Verifier for HostVerifier {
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
        signature: &MlDsa65Signature,
    ) -> Result<(), Error> {
        UnparsedPublicKey::new(&ML_DSA_65, key)
            .verify(message, signature)
            .map_err(|_| Error::VerificationFailed)
    }
}

#[cfg(feature = "software")]
pub mod software {
    use super::*;
    use aws_lc_rs::signature::{KeyPair, ML_DSA_65_SIGNING, PqdsaKeyPair};
    use vertices_crypto::hybrid::MlDsa65Signer;

    /// Software key handle for desktop testing. No private-key export API.
    pub struct SoftwareMlDsa65Signer(PqdsaKeyPair);

    impl SoftwareMlDsa65Signer {
        pub fn generate() -> Result<Self, Error> {
            PqdsaKeyPair::generate(&ML_DSA_65_SIGNING)
                .map(Self)
                .map_err(|_| Error::SigningFailed)
        }

        /// Reproduce a test identity. Signatures still use fresh randomness.
        pub fn from_test_seed(seed: &[u8; 32]) -> Result<Self, Error> {
            PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, seed)
                .map(Self)
                .map_err(|_| Error::SigningFailed)
        }
    }

    impl MlDsa65Signer for SoftwareMlDsa65Signer {
        fn public_key(&self) -> &MlDsa65PublicKey {
            self.0
                .public_key()
                .as_ref()
                .try_into()
                .expect("ML-DSA-65 public key length")
        }

        fn sign(&self, message: &[u8], output: &mut MlDsa65Signature) -> Result<(), Error> {
            match self.0.sign(message, output) {
                Ok(n) if n == output.len() => Ok(()),
                _ => {
                    output.fill(0);
                    Err(Error::SigningFailed)
                }
            }
        }
    }
}
