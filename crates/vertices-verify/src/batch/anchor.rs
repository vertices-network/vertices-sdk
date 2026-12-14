//! Compare one externally supplied registry log to locally authenticated evidence.
//! The caller independently supplies the expected emitter, sender and canonical
//! hash at the log's height. This offline check cannot establish chain finality.
use std::{collections::BTreeMap, path::Path};
use vertices_base::batch::{BatchAnchor, BatchLog};
use vertices_core::batch::{Evidence, MAX_EVIDENCE_BYTES};

use super::{USAGE, bounded};

fn hex_field<const N: usize>(value: &str) -> Result<[u8; N], String> {
    let mut field = [0; N];
    let encoded = value
        .strip_prefix("0x")
        .ok_or("anchor: missing hex prefix")?;
    hex::decode_to_slice(encoded, &mut field).map_err(|_| format!("anchor: expected {N} bytes"))?;
    Ok(field)
}

pub(super) fn check(
    args: &BTreeMap<String, String>,
    evidence: &Evidence<'_>,
) -> Result<&'static str, String> {
    if args.is_empty() {
        return Ok("unchecked (offline)");
    }
    let get = |flag: &str| args.get(flag).ok_or(USAGE);
    let path = Path::new(get("--anchor-log")?);
    let registry = hex_field::<20>(get("--registry")?)?;
    let submitter = hex_field::<20>(get("--submitter")?)?;
    let canonical = hex_field::<32>(get("--canonical-block")?)?;
    if registry == [0; 20] || submitter == [0; 20] || canonical == [0; 32] {
        return Err("anchor: zero address or block hash".into());
    }
    let bytes = bounded(path, 1024).map_err(|e| format!("anchor: {e}"))?;
    let fields = std::str::from_utf8(&bytes)
        .map_err(|_| "anchor: expected an ASCII log")?
        .split_ascii_whitespace()
        .collect::<Vec<_>>();
    let [address, block, removed, topic, device, digest, sender, data] = fields.as_slice() else {
        return Err("anchor: expected one log with four topics".into());
    };
    if *removed != "false" || hex_field(block)? != canonical {
        return Err("anchor: removed log or noncanonical block".into());
    }
    if hex_field(address)? != registry {
        return Err("anchor: wrong registry".into());
    }
    let actual = BatchLog {
        topics: [
            hex_field(topic)?,
            hex_field(device)?,
            hex_field(digest)?,
            hex_field(sender)?,
        ],
        data: hex_field(data)?,
    };
    let mut encoded = [0; MAX_EVIDENCE_BYTES];
    let len = evidence
        .encode(&mut encoded)
        .map_err(|e| format!("anchor: {e:?}"))?;
    let anchor = BatchAnchor::decode(&encoded[..len]).map_err(|e| format!("anchor: {e:?}"))?;
    if actual != anchor.expected_log(submitter) {
        return Err("anchor: BatchCommitted log mismatch".into());
    }
    Ok("event matched (supplied block, finality unchecked)")
}
