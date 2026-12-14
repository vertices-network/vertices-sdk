//! The registry publishes a digest of the *entire* canonical evidence array.
//! Matching the ABI does not authenticate a device, receipt or block.
use tiny_keccak::{Hasher, Keccak};
use vertices_core::{
    Error,
    batch::{Evidence, Suite},
    sha256,
};

const CALL: &[u8] = b"commitBatch(bytes16,bytes32,uint32,uint64,uint16)";
const EVENT: &[u8] = b"BatchCommitted(bytes16,bytes32,uint32,uint64,uint16,address)";

fn keccak(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Keccak::v256();
    hash.update(bytes);
    let mut out = [0; 32];
    hash.finalize(&mut out);
    out
}

#[derive(Debug, PartialEq, Eq)]
pub struct BatchAnchor {
    pub device_id: [u8; 16],
    pub evidence_hash: [u8; 32],
    pub epoch: u32,
    pub first_sequence: u64,
    pub count: u16,
}

/// Exact ABI topics and data for comparison with a log from a trusted registry.
#[derive(Debug, PartialEq, Eq)]
pub struct BatchLog {
    pub topics: [[u8; 32]; 4],
    pub data: [u8; 96],
}

impl BatchAnchor {
    /// Decode strictly, without verifying signatures. Verify the proof against
    /// the enrollment before relying on an event match.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let evidence = Evidence::decode(bytes, Suite::Hybrid)?;
        let header = evidence.header();
        // Epoch zero is reserved for the singleton path on the registry.
        if header.keys.epoch == 0 {
            return Err(Error::InvalidEnvelope);
        }
        Ok(Self {
            device_id: header.keys.device_id,
            evidence_hash: sha256(bytes),
            epoch: header.keys.epoch,
            first_sequence: header.first_sequence,
            count: header.count,
        })
    }

    fn range_words(&self) -> [u8; 96] {
        let mut words = [0; 96];
        words[28..32].copy_from_slice(&self.epoch.to_be_bytes());
        words[56..64].copy_from_slice(&self.first_sequence.to_be_bytes());
        words[94..96].copy_from_slice(&self.count.to_be_bytes());
        words
    }

    /// The selector and five static ABI words. Solidity bytes16 is left-aligned.
    pub fn calldata(&self) -> [u8; 164] {
        let mut bytes = [0; 164];
        bytes[..4].copy_from_slice(&keccak(CALL)[..4]);
        bytes[4..20].copy_from_slice(&self.device_id);
        bytes[36..68].copy_from_slice(&self.evidence_hash);
        bytes[68..].copy_from_slice(&self.range_words());
        bytes
    }

    pub fn expected_log(&self, submitter: [u8; 20]) -> BatchLog {
        let mut topics = [[0; 32]; 4];
        topics[0] = keccak(EVENT);
        topics[1][..16].copy_from_slice(&self.device_id);
        topics[2] = self.evidence_hash;
        topics[3][12..].copy_from_slice(&submitter);
        BatchLog {
            topics,
            data: self.range_words(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vertices_core::batch::{
        Header, Keys, MAX_EVIDENCE_BYTES, MAX_HEADER_BYTES, PQ_SIGNATURE_BYTES,
    };

    #[test]
    fn commits_to_both_signatures_and_full_width_fields() {
        let header = Header {
            suite: Suite::Hybrid,
            keys: Keys {
                device_id: [1; 16],
                epoch: u32::MAX,
                key_set_id: [2; 48],
            },
            first_sequence: u64::MAX - 255,
            count: 256,
            root: [3; 48],
        };
        let mut buf = [0; MAX_HEADER_BYTES];
        let n = header.encode(&mut buf).unwrap();
        let evidence =
            Evidence::new(&buf[..n], &[4; 64], &[5; PQ_SIGNATURE_BYTES], Suite::Hybrid).unwrap();
        let mut bytes = [0; MAX_EVIDENCE_BYTES + 1];
        let len = evidence.encode(&mut bytes).unwrap();
        let anchor = BatchAnchor::decode(&bytes[..len]).unwrap();
        assert_eq!(anchor.evidence_hash, sha256(&bytes[..len]));
        assert_eq!(&anchor.calldata()[..4], &[0x47, 0x95, 0xe0, 0x2b]);
        let log = anchor.expected_log([6; 20]);
        assert_eq!(&log.data[28..32], &[0xff; 4]);
        assert_eq!(&log.data[56..64], &header.first_sequence.to_be_bytes());
        assert_eq!(&log.data[94..], &[1, 0]);
        assert!(BatchAnchor::decode(&bytes[..len + 1]).is_err());
        for pos in [len - PQ_SIGNATURE_BYTES - 4, len - 1] {
            bytes[pos] ^= 1;
            assert_ne!(BatchAnchor::decode(&bytes[..len]).unwrap(), anchor);
            bytes[pos] ^= 1;
        }
    }
}
