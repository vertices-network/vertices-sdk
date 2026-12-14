//! NIST's FIPS 204 ACVP sample corpus. See fixtures/README.md for provenance.
use vertices_crypto::hybrid::Verifier;
use vertices_crypto_host::HostVerifier;

#[test]
fn accepts_nist_pure_signature_with_empty_context() {
    HostVerifier
        .verify_ml_dsa65(
            include_bytes!("fixtures/siggen-45.pk"),
            include_bytes!("fixtures/siggen-45.message"),
            include_bytes!("fixtures/siggen-45.signature"),
        )
        .unwrap();
}

#[test]
fn rejects_nist_signature_with_modified_hint() {
    assert!(
        HostVerifier
            .verify_ml_dsa65(
                include_bytes!("fixtures/sigver-40.pk"),
                include_bytes!("fixtures/sigver-40.message"),
                include_bytes!("fixtures/sigver-40.signature"),
            )
            .is_err()
    );
}

#[cfg(feature = "software")]
#[test]
fn reproduces_nist_public_key_and_uses_randomized_signatures() {
    use vertices_core::batch::PQ_SIGNATURE_BYTES;
    use vertices_crypto::hybrid::MlDsa65Signer;
    use vertices_crypto_host::software::SoftwareMlDsa65Signer;
    let key =
        SoftwareMlDsa65Signer::from_test_seed(include_bytes!("fixtures/keygen-26.seed")).unwrap();
    assert_eq!(key.public_key(), include_bytes!("fixtures/keygen-26.pk"));
    let mut a = [0; PQ_SIGNATURE_BYTES];
    let mut b = [0; PQ_SIGNATURE_BYTES];
    for out in [&mut a, &mut b] {
        key.sign(b"test", out).unwrap();
        HostVerifier
            .verify_ml_dsa65(key.public_key(), b"test", out)
            .unwrap();
    }
    assert!(a != b);
}
