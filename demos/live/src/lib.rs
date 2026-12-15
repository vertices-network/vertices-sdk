//! Host-only conversion from raw disclosures to dashboard events.
use serde_json::{Value, json};
use vertices_core::{
    batch::{Evidence, Leaf, MAX_LEAF_BYTES, MAX_PROOF_BYTES, Proof, Suite},
    enrollment::Enrollment,
    sha384,
};
use vertices_crypto::hybrid::TrustStore;
use vertices_crypto_host::HostVerifier;

pub struct Reading<'a> {
    pub leaf: Leaf,
    pub payload: &'a str,
    pub uri: &'a str,
}

impl Reading<'_> {
    pub fn preview(&self) -> Value {
        let mut encoded = [0; MAX_LEAF_BYTES + 1];
        let len = self.leaf.encode(&mut encoded[1..]).expect("validated leaf");
        json!({"seq": self.leaf.sequence, "time": self.leaf.timestamp,
            "payload": self.payload, "uri": self.uri,
            "leaf":hex::encode(sha384(&encoded[..=len])),
            "payloadHash":hex::encode(self.leaf.payload_hash)})
    }
}

/// Emit a sealed event only when every row authenticates against the local pin.
/// Never accept a sender's verification flags, Merkle path or digest.
pub fn verified_batch(
    pin: &Enrollment<'_>,
    bytes: &[u8],
    rows: &[Reading<'_>],
    recovered: bool,
) -> Option<Value> {
    let signed = Evidence::decode(bytes, Suite::Hybrid).ok()?;
    if rows.len() != usize::from(signed.header().count) {
        return None;
    }
    let pins = [*pin];
    let verifier = TrustStore::new(&pins).ok()?;
    let mut readings = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let proof = Proof::from_leaves(i as u16, signed, |k| Ok(rows[k as usize].leaf)).ok()?;
        let mut out = [0; MAX_PROOF_BYTES];
        let n = proof.encode(&mut out).ok()?;
        let verified = verifier
            .authenticate_proof(
                &out[..n],
                r.payload.as_bytes(),
                r.uri.as_bytes(),
                &HostVerifier,
            )
            .ok()?;
        let mut entry = r.preview();
        entry["path"] = json!(
            verified
                .siblings()
                .iter()
                .map(hex::encode)
                .collect::<Vec<_>>()
        );
        entry["proofBytes"] = json!(n);
        readings.push(entry);
    }
    Some(
        json!({"event":"sealed","first":signed.header().first_sequence,"rows":readings,
        "root":hex::encode(signed.header().root),"digest":hex::encode(sha384(bytes)),
        "ed":hex::encode(signed.ed_signature),"pq":hex::encode(signed.pq_signature()),
        "bytes":bytes.len(),"recovered":recovered}),
    )
}
