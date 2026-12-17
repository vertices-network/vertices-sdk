//! Hybrid signing and pin-based verification for canonical batch headers.
//! The caller supplies trusted key records separately from network evidence.
use crate::{Ed25519Signer, Error};
use vertices_core::{
    batch::{
        Evidence, Header, MAX_HEADER_BYTES, PQ_PUBLIC_KEY_BYTES, PQ_SIGNATURE_BYTES, Proof, Suite,
    },
    enrollment::{Enrollment, Status},
    sha384,
};

pub type MlDsa65PublicKey = [u8; PQ_PUBLIC_KEY_BYTES];
pub type MlDsa65Signature = [u8; PQ_SIGNATURE_BYTES];

/// An opaque signing handle. A hardware implementation can hold a slot ID
/// plus the enrolled public key. Use pure ML-DSA-65 with an empty context.
pub trait MlDsa65Signer {
    fn public_key(&self) -> &MlDsa65PublicKey;
    fn sign(&self, message: &[u8], output: &mut MlDsa65Signature) -> Result<(), Error>;
}

/// Implement both checks using the supplied public keys and exact message.
/// A backend must reject invalid signatures and unsupported parameters.
pub trait Verifier {
    fn verify_ed25519(
        &self,
        key: &[u8; 32],
        message: &[u8],
        signature: &[u8; 64],
    ) -> Result<(), Error>;
    fn verify_ml_dsa65(
        &self,
        key: &MlDsa65PublicKey,
        message: &[u8],
        signature: &MlDsa65Signature,
    ) -> Result<(), Error>;
}

/// Caller-owned storage, reusable after the borrowed evidence is consumed.
/// No partial output is exposed if either signing operation fails.
pub struct SigningBuffer {
    header: [u8; MAX_HEADER_BYTES],
    ed: [u8; 64],
    pq: MlDsa65Signature,
}

impl Default for SigningBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl SigningBuffer {
    pub const fn new() -> Self {
        Self {
            header: [0; MAX_HEADER_BYTES],
            ed: [0; 64],
            pq: [0; PQ_SIGNATURE_BYTES],
        }
    }

    /// The two signers see the same header buffer. The returned evidence
    /// borrows the caller's storage and can be encoded directly into a journal.
    pub fn sign(
        &mut self,
        header: &Header,
        enrollment: &Enrollment<'_>,
        ed: &impl Ed25519Signer,
        pq: &impl MlDsa65Signer,
    ) -> Result<Evidence<'_>, Error> {
        self.ed.fill(0);
        self.pq.fill(0);
        let len = header.encode(&mut self.header)?;
        authorize(enrollment, header)?;
        if enrollment.status == Status::Retired {
            return Err(Error::Retired);
        }
        if &ed.public_key() != enrollment.ed_public || pq.public_key() != enrollment.pq_public {
            return Err(Error::KeyMismatch);
        }
        let message = &self.header[..len];
        let ed_signature = ed.sign(message)?;
        if let Err(error) = pq.sign(message, &mut self.pq) {
            self.pq.fill(0);
            return Err(error);
        }
        self.ed = ed_signature;
        Ok(Evidence::new(message, &self.ed, &self.pq, Suite::Hybrid)?)
    }
}

fn authorize(record: &Enrollment<'_>, header: &Header) -> Result<(), Error> {
    record.validate()?;
    if header.suite != Suite::Hybrid {
        return Err(vertices_core::Error::UnsupportedSuite.into());
    }
    if record.status == Status::Revoked {
        return Err(Error::Revoked);
    }
    if record.keys() != header.keys {
        return Err(Error::KeyMismatch);
    }
    // Both entry points have already validated the header and its nonzero count.
    let last = header
        .first_sequence
        .checked_add(u64::from(header.count - 1))
        .ok_or(Error::OutsideSequenceRange)?;
    if header.first_sequence < record.first_sequence || last > record.last_sequence {
        return Err(Error::OutsideSequenceRange);
    }
    Ok(())
}

/// A small, locally pinned device history. Construction checks for duplicate
/// epochs, overlapping ranges and active keys superseded by newer epochs.
pub struct TrustStore<'a> {
    records: &'a [Enrollment<'a>],
}

impl<'a> TrustStore<'a> {
    pub fn new(records: &'a [Enrollment<'a>]) -> Result<Self, Error> {
        for (i, record) in records.iter().enumerate() {
            record.validate()?;
            for other in &records[..i] {
                if record.device_id != other.device_id {
                    continue;
                }
                let (old, new) = if record.epoch < other.epoch {
                    (record, other)
                } else {
                    (other, record)
                };
                if old.epoch == new.epoch
                    || old.last_sequence >= new.first_sequence
                    || old.status == Status::Active
                {
                    return Err(Error::InvalidTrustStore);
                }
            }
        }
        Ok(Self { records })
    }

    /// Authenticate a complete batch range. Freshness and ingestion cursors
    /// are separate from signature verification.
    pub fn verify_evidence(
        &self,
        evidence: &Evidence<'_>,
        verifier: &impl Verifier,
    ) -> Result<(), Error> {
        let header = evidence.header();
        let record = self
            .records
            .iter()
            .find(|r| r.device_id == header.keys.device_id && r.epoch == header.keys.epoch)
            .ok_or(Error::UnknownEpoch)?;
        authorize(record, header)?;
        let message = evidence.signing_bytes();
        let pq = evidence
            .pq_signature()
            .try_into()
            .map_err(|_| Error::VerificationFailed)?;
        verifier.verify_ed25519(record.ed_public, message, evidence.ed_signature)?;
        verifier.verify_ml_dsa65(record.pq_public, message, pq)
    }

    /// Verify a selectively disclosed reading, including its exact payload and URI.
    pub fn verify_proof(
        &self,
        bytes: &[u8],
        payload: &[u8],
        uri: &[u8],
        verifier: &impl Verifier,
    ) -> Result<vertices_core::batch::Leaf, Error> {
        Ok(*self
            .authenticate_proof(bytes, payload, uri, verifier)?
            .leaf())
    }

    /// Retain the authenticated header and index for ingestion decisions.
    pub fn authenticate_proof<'p>(
        &self,
        bytes: &'p [u8],
        payload: &[u8],
        uri: &[u8],
        verifier: &impl Verifier,
    ) -> Result<Proof<'p>, Error> {
        let proof = Proof::decode(bytes, Suite::Hybrid)?;
        self.verify_evidence(proof.evidence(), verifier)?;
        let leaf = proof.leaf();
        if payload.is_empty()
            || leaf.payload_hash != sha384(payload)
            || leaf.metadata_uri_hash != sha384(uri)
        {
            return Err(Error::ContentMismatch);
        }
        Ok(proof)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vertices_core::batch::PQ_PUBLIC_KEY_BYTES;

    struct Ed(bool);
    impl Ed25519Signer for Ed {
        fn public_key(&self) -> [u8; 32] {
            [2; 32]
        }
        fn sign(&self, _: &[u8]) -> Result<[u8; 64], Error> {
            if self.0 {
                Ok([1; 64])
            } else {
                Err(Error::SigningFailed)
            }
        }
    }

    struct PartialPq;
    impl MlDsa65Signer for PartialPq {
        fn public_key(&self) -> &MlDsa65PublicKey {
            &[3; PQ_PUBLIC_KEY_BYTES]
        }
        fn sign(&self, _: &[u8], out: &mut MlDsa65Signature) -> Result<(), Error> {
            out[..100].fill(42);
            Err(Error::SigningFailed)
        }
    }

    #[test]
    fn failure_of_either_signer_clears_previous_and_partial_output() {
        let record = Enrollment {
            device_id: [1; 16],
            epoch: 1,
            suite: Suite::Hybrid,
            first_sequence: 1,
            last_sequence: 5,
            status: Status::Active,
            ed_public: &[2; 32],
            pq_public: PartialPq.public_key(),
        };
        let header = Header {
            suite: Suite::Hybrid,
            keys: record.keys(),
            first_sequence: 1,
            count: 5,
            root: [7; 48],
        };
        let mut buffer = SigningBuffer::new();
        for ed in [Ed(false), Ed(true)] {
            buffer.ed.fill(1);
            buffer.pq.fill(2);
            assert!(matches!(
                buffer.sign(&header, &record, &ed, &PartialPq),
                Err(Error::SigningFailed)
            ));
            assert_eq!(buffer.ed, [0; 64]);
            assert!(buffer.pq.iter().all(|&b| b == 0));
        }
    }
}
