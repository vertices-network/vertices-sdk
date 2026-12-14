use std::{fs, path::PathBuf};
use vertices_base::batch::BatchAnchor;
use vertices_core::{
    PayloadCodec,
    batch::{
        Batch, DEFAULT_DEADLINE_SECS, Leaf, MAX_EVIDENCE_BYTES, MAX_LEAF_BYTES, MAX_PROOF_BYTES,
    },
    enrollment::Enrollment,
    merkle::MAX_LEAVES,
};
use vertices_crypto::{
    hybrid::{SigningBuffer, TrustStore},
    software::SoftwareEd25519Signer,
};
use vertices_crypto_host::{HostVerifier, software::SoftwareMlDsa65Signer};
use vertices_spool::Archive;

const USAGE: &str = "usage: vertices-sim batch --count 1..256 --index N [--index M ...] [--first-sequence N] --out NEW_DIR [--anchor]";
// Test-only public pin, generated independently of the simulator with OpenSSL.
const PIN: &[u8] = include_bytes!("../../../tests/fixtures/device.cbor");

struct Args {
    count: u16,
    first: u64,
    indices: Vec<u16>,
    out: PathBuf,
    anchor: bool,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let (mut count, mut first, mut out) = (None, None, None);
    let mut indices = Vec::new();
    let mut anchor = false;
    while let Some(flag) = args.next() {
        if flag == "--anchor" && !anchor {
            anchor = true;
            continue;
        }
        let value = args.next().ok_or(USAGE)?;
        match flag.as_str() {
            "--count" if count.is_none() => count = Some(value.parse::<u16>().map_err(|_| USAGE)?),
            "--first-sequence" if first.is_none() => {
                first = Some(value.parse::<u64>().map_err(|_| USAGE)?)
            }
            "--out" if out.is_none() => out = Some(PathBuf::from(value)),
            "--index" => {
                let index = value.parse::<u16>().map_err(|_| USAGE)?;
                if index >= MAX_LEAVES || indices.contains(&index) {
                    return Err("invalid or duplicate index".into());
                }
                indices.push(index);
            }
            _ => return Err(USAGE.into()),
        }
    }
    let count = count.ok_or(USAGE)?;
    if !(1..=MAX_LEAVES).contains(&count)
        || indices.is_empty()
        || indices.iter().any(|i| *i >= count)
    {
        return Err(USAGE.into());
    }
    let first = first.unwrap_or(1);
    if first == 0 || first.checked_add(u64::from(count - 1)).is_none() {
        return Err("invalid sequence range".into());
    }
    Ok(Args {
        count,
        first,
        indices,
        out: out.ok_or(USAGE)?,
        anchor,
    })
}

fn sample(sequence: u64) -> (Vec<u8>, Vec<u8>) {
    let tenths = 210 + sequence % 100;
    let payload = format!("temperature-celsius={}.{}", tenths / 10, tenths % 10);
    let uri = format!("ipfs://vertices-demo/reading-{sequence}.json");
    (payload.into_bytes(), uri.into_bytes())
}

fn simulate(count: u16, first: u64) -> Result<Archive, vertices_crypto::Error> {
    let record = Enrollment::decode(PIN)?;
    let keys = record.keys();
    let mut batch = Batch::new(keys, first, DEFAULT_DEADLINE_SECS)?;
    let mut leaves = Vec::with_capacity(usize::from(count));
    for index in 0..count {
        let sequence = first
            .checked_add(index.into())
            .ok_or(vertices_core::Error::SequenceOverflow)?;
        let (payload, uri) = sample(sequence);
        // Ten simulated samples per second keep even the largest demo under the deadline.
        let seconds = u64::from(index) / 10;
        let leaf = Leaf::new(
            keys.device_id,
            sequence,
            1_725_000_000 + seconds,
            &payload,
            PayloadCodec { id: 1, version: 1 },
            &uri,
        )?;
        batch.push(&leaf, keys, seconds)?;
        let mut bytes = [0; MAX_LEAF_BYTES];
        let len = leaf.encode(&mut bytes)?;
        leaves.push(bytes[..len].to_vec());
    }
    // Both seeds are public test material. ML-DSA signing remains randomized.
    let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
    let pq = SoftwareMlDsa65Signer::from_test_seed(&[0x24; 32])?;
    let mut buffer = SigningBuffer::new();
    let signed = buffer.sign(&batch.flush()?, &record, &ed, &pq)?;
    TrustStore::new(&[record])?.verify_evidence(&signed, &HostVerifier)?;
    let mut evidence = vec![0; MAX_EVIDENCE_BYTES];
    let len = signed.encode(&mut evidence)?;
    evidence.truncate(len);
    Ok(Archive { leaves, evidence })
}

pub fn run(args: impl Iterator<Item = String>) -> Result<(), String> {
    let args = parse(args)?;
    let archive = simulate(args.count, args.first).map_err(|e| format!("batch creation: {e:?}"))?;
    if let Some(parent) = args.out.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::create_dir(&args.out)
        .map_err(|e| format!("need a fresh directory {}: {e}", args.out.display()))?;
    if args.anchor {
        let anchor =
            BatchAnchor::decode(&archive.evidence).map_err(|e| format!("anchor: {e:?}"))?;
        fs::write(args.out.join("evidence.cbor"), &archive.evidence)
            .and_then(|_| fs::write(args.out.join("commit.bin"), anchor.calldata()))
            .map_err(|e| format!("export anchor: {e}"))?;
        println!("evidence SHA-256: 0x{}", hex::encode(anchor.evidence_hash));
    }
    for (n, index) in args.indices.into_iter().enumerate() {
        let proof = archive.proof(index).map_err(|e| format!("proof: {e:?}"))?;
        let dir = if n == 0 {
            args.out.clone()
        } else {
            let child = args.out.join(format!("index-{index}"));
            fs::create_dir(&child).map_err(|e| e.to_string())?;
            child
        };
        let mut bytes = [0; MAX_PROOF_BYTES];
        let len = proof
            .encode(&mut bytes)
            .map_err(|e| format!("encoding: {e:?}"))?;
        let (payload, uri) = sample(proof.leaf().sequence);
        for (name, data) in [
            ("payload.bin", payload.as_slice()),
            ("uri.bin", uri.as_slice()),
            ("proof.cbor", &bytes[..len]),
        ] {
            let path = dir.join(name);
            fs::write(&path, data).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        println!(
            "reading {}/{} (index {index}), {} siblings, {len} proof bytes in {}",
            index + 1,
            args.count,
            proof.siblings().len(),
            dir.display()
        );
    }
    Ok(())
}
