mod anchor;
mod ingestion;

use std::{collections::BTreeMap, fs, io::Read, path::Path};
use vertices_core::{
    batch::MAX_PROOF_BYTES,
    enrollment::{Enrollment, MAX_RECORD_BYTES, Status},
};
use vertices_crypto::hybrid::TrustStore;
use vertices_crypto_host::HostVerifier;

const USAGE: &str = "usage: vertices-verify batch --proof FILE --trust PIN --payload FILE --metadata-uri-file FILE [--ingest STATE] [--anchor-log FILE --registry ADDRESS --submitter ADDRESS --canonical-block HASH]";

fn bounded(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > limit {
        return Err(format!("{} exceeds {limit} bytes", path.display()));
    }
    Ok(bytes)
}

pub fn run(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut options = BTreeMap::new();
    while let Some(flag) = args.next() {
        if !matches!(
            flag.as_str(),
            "--proof"
                | "--trust"
                | "--payload"
                | "--metadata-uri-file"
                | "--ingest"
                | "--anchor-log"
                | "--registry"
                | "--submitter"
                | "--canonical-block"
        ) {
            return Err(USAGE.into());
        }
        if options
            .insert(flag.clone(), args.next().ok_or(USAGE)?)
            .is_some()
        {
            return Err(format!("duplicate argument {flag}"));
        }
    }
    let pin = bounded(
        Path::new(&options.remove("--trust").ok_or(USAGE)?),
        MAX_RECORD_BYTES,
    )?;
    let records = [Enrollment::decode(&pin).map_err(|e| format!("invalid enrollment: {e:?}"))?];
    let store = TrustStore::new(&records).map_err(|e| format!("trust policy: {e:?}"))?;
    let bytes = bounded(
        Path::new(&options.remove("--proof").ok_or(USAGE)?),
        MAX_PROOF_BYTES,
    )?;
    let payload =
        fs::read(options.remove("--payload").ok_or(USAGE)?).map_err(|e| format!("payload: {e}"))?;
    let uri = fs::read(options.remove("--metadata-uri-file").ok_or(USAGE)?)
        .map_err(|e| format!("metadata URI: {e}"))?;
    let verified = store
        .authenticate_proof(&bytes, &payload, &uri, &HostVerifier)
        .map_err(|e| format!("hybrid proof: {e:?}"))?;
    let header = verified.evidence().header();
    let state = options.remove("--ingest");
    let anchor_status = anchor::check(&options, verified.evidence())?;
    let mode = if let Some(path) = state {
        if records[0].status != Status::Active {
            return Err("only active epochs can be ingested".into());
        }
        ingestion::accept(Path::new(&path), &verified, records[0].first_sequence)?
    } else {
        "historical (freshness unchecked)"
    };
    println!(
        "verified: Ed25519 + ML-DSA-65, device=0x{}, epoch={}, sequence={}, index={}, count={}",
        hex::encode(header.keys.device_id),
        header.keys.epoch,
        verified.leaf().sequence,
        verified.index(),
        header.count
    );
    println!("ingestion: {mode}");
    println!("anchor: {anchor_status}");
    Ok(())
}
