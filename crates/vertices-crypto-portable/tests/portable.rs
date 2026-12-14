//! Public ACVP fixtures and test-only signing randomizers.
use vertices_crypto::{
    Error,
    hybrid::{MlDsa65Signer, Verifier},
};
use vertices_crypto_host::HostVerifier;
use vertices_crypto_portable::{PortableMlDsa65Signer, RamMode};

macro_rules! fixture {
    ($file:literal) => {
        include_bytes!(concat!("../../vertices-crypto-host/tests/fixtures/", $file))
    };
}

const MODES: &[RamMode] = &[
    #[cfg(any(feature = "reduced-ram", not(feature = "full-ram")))]
    RamMode::Reduced,
    #[cfg(feature = "full-ram")]
    RamMode::Full,
];

#[test]
fn enabled_modes_match_nist_keys_and_signature_vectors() {
    assert_eq!(RamMode::default(), MODES[0]);
    for &mode in MODES {
        let key = PortableMlDsa65Signer::from_seed(fixture!("keygen-26.seed"), mode, |_| {
            Err(Error::SigningFailed)
        })
        .unwrap();
        assert_eq!(key.public_key(), fixture!("keygen-26.pk"));
        mode.verify_ml_dsa65(
            fixture!("siggen-45.pk"),
            fixture!("siggen-45.message"),
            fixture!("siggen-45.signature"),
        )
        .unwrap();
        assert_eq!(
            mode.verify_ml_dsa65(
                fixture!("sigver-40.pk"),
                fixture!("sigver-40.message"),
                fixture!("sigver-40.signature"),
            ),
            Err(Error::VerificationFailed)
        );
    }
}

#[test]
fn requests_new_randomness_and_clears_output_on_failure() {
    for &mode in MODES {
        let mut inputs = [0x75, 0x76].into_iter();
        let key = PortableMlDsa65Signer::from_seed(fixture!("keygen-26.seed"), mode, |out| {
            out.fill(inputs.next().ok_or(Error::SigningFailed)?);
            Ok(())
        })
        .unwrap();
        let mut a = [0; 3309];
        let mut b = [0; 3309];
        for out in [&mut a, &mut b] {
            key.sign(b"fixture", out).unwrap();
            HostVerifier
                .verify_ml_dsa65(key.public_key(), b"fixture", out)
                .unwrap();
            for verifier in MODES {
                verifier
                    .verify_ml_dsa65(key.public_key(), b"fixture", out)
                    .unwrap();
                assert!(
                    verifier
                        .verify_ml_dsa65(key.public_key(), b"changed", out)
                        .is_err()
                );
                out[0] ^= 1;
                assert!(
                    verifier
                        .verify_ml_dsa65(key.public_key(), b"fixture", out)
                        .is_err()
                );
                out[0] ^= 1;
            }
        }
        assert_ne!(a, b);
        assert_eq!(key.sign(b"fixture", &mut a), Err(Error::SigningFailed));
        assert_eq!(a, [0; 3309]);
    }
}

#[cfg(all(feature = "reduced-ram", feature = "full-ram"))]
#[test]
fn switching_modes_preserves_the_key_and_signature_for_identical_inputs() {
    let mut key =
        PortableMlDsa65Signer::from_seed(fixture!("keygen-26.seed"), RamMode::Reduced, |out| {
            out.fill(0x75);
            Ok(())
        })
        .unwrap();
    let mut expected = [0; 3309];
    key.sign(b"fixture", &mut expected).unwrap();
    for mode in [RamMode::Full, RamMode::Reduced] {
        key.set_ram_mode(mode);
        assert_eq!(key.ram_mode(), mode);
        assert_eq!(key.public_key(), fixture!("keygen-26.pk"));
        let mut signature = [0; 3309];
        key.sign(b"fixture", &mut signature).unwrap();
        assert_eq!(signature, expected);
    }
}
