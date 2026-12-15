//! Public test keys and synthetic temperature data. Run through just live.
mod storage;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read, Write},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use storage::{Checkpoint, Partition};
use vertices_core::{
    PayloadCodec,
    batch::{Evidence, Leaf, MAX_EVIDENCE_BYTES, MAX_LEAF_BYTES, MAX_PROOF_BYTES, Proof, Suite},
    enrollment::Enrollment,
    sha384,
};
use vertices_crypto::{
    hybrid::{SigningBuffer, TrustStore},
    software::SoftwareEd25519Signer,
};
use vertices_crypto_host::HostVerifier;
use vertices_crypto_portable::{PortableMlDsa65Signer, RamMode};
use vertices_spool::flash::{FlashJournal, Reading};

const PIN: &[u8] = include_bytes!("../../../tests/fixtures/device.cbor");
const WIDTH: u16 = 8;
type Journal = FlashJournal<Partition, Checkpoint>;

fn emit(event: Value) {
    println!("{event}");
    io::stdout().flush().unwrap();
}

fn reading(r: &Reading) -> Value {
    let mut encoded = [0; MAX_LEAF_BYTES + 1];
    let len = r.leaf.encode(&mut encoded[1..]).unwrap();
    json!({"seq":r.leaf.sequence,"time":r.leaf.timestamp,
        "payload":std::str::from_utf8(r.payload()).unwrap(),
        "uri":std::str::from_utf8(r.uri()).unwrap(),
        "leaf":hex::encode(sha384(&encoded[..=len])),
        "payloadHash":hex::encode(r.leaf.payload_hash)})
}

fn deliver(j: &mut Journal, record: &Enrollment<'_>, recovered: bool) {
    if j.pending_publication().unwrap().is_none() {
        let header = j.flush().unwrap();
        let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
        let mut random = File::open("/dev/urandom").unwrap();
        let pq = PortableMlDsa65Signer::from_seed(&[0x24; 32], RamMode::Reduced, |buf| {
            random
                .read_exact(buf)
                .map_err(|_| vertices_crypto::Error::SigningFailed)
        })
        .unwrap();
        let mut buffer = SigningBuffer::new();
        let signed = buffer.sign(&header, record, &ed, &pq).unwrap();
        let mut out = [0; MAX_EVIDENCE_BYTES];
        let n = signed.encode(&mut out).unwrap();
        j.seal(&out[..n]).unwrap();
    }

    // Always reconstruct disclosures from committed storage, even before a reboot.
    let rows: Vec<_> = (0..j.count().unwrap())
        .map(|i| j.reading(i).unwrap())
        .collect();
    let bytes = j.pending_publication().unwrap().unwrap();
    let signed = Evidence::decode(bytes, Suite::Hybrid).unwrap();
    let pins = [Enrollment::decode(PIN).unwrap()];
    let verifier = TrustStore::new(&pins).unwrap();
    let mut readings = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let proof = Proof::from_leaves(i as u16, signed, |k| Ok(rows[k as usize].leaf)).unwrap();
        let mut out = [0; MAX_PROOF_BYTES];
        let n = proof.encode(&mut out).unwrap();
        let verified = verifier
            .authenticate_proof(&out[..n], r.payload(), r.uri(), &HostVerifier)
            .unwrap();
        let mut entry = reading(r);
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
    let digest = sha384(bytes);
    emit(
        json!({"event":"sealed","first":signed.header().first_sequence,"rows":readings,
        "root":hex::encode(signed.header().root),"digest":hex::encode(digest),
        "ed":hex::encode(signed.ed_signature),"pq":hex::encode(signed.pq_signature()),
        "bytes":bytes.len(),"recovered":recovered}),
    );
    // The local supervisor can kill us here to model a lost acknowledgement.
    let mut ack = String::new();
    io::stdin().read_line(&mut ack).unwrap();
    assert_eq!(ack.trim(), hex::encode(digest));
    j.acknowledge(digest).unwrap();
}

fn main() {
    let pin = Enrollment::decode(PIN).unwrap();
    let keys = pin.keys();
    let init = std::env::args().nth(1).as_deref() == Some("--init");
    let partition = Partition::open(init, keys.device_id);
    let mut journal = FlashJournal::open(partition, Checkpoint, keys.device_id, 60).unwrap();
    let start = Instant::now();
    emit(
        json!({"event":"boot","count":journal.count().unwrap(),"width":WIDTH,
        "device":std::str::from_utf8(&keys.device_id).unwrap()}),
    );
    if journal.count().unwrap() > 0 {
        deliver(&mut journal, &pin, true);
    }
    loop {
        let seq = journal.next_sequence().unwrap().unwrap();
        let t = seq as f64;
        let temp = 22.5 + (t * 0.31).sin() * 1.23 + (t * 1.72).cos() * 0.23;
        let payload = format!("{temp:.2}");
        let uri = format!("urn:vertices:demo:temperature:{seq}");
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let leaf = Leaf::new(
            keys.device_id,
            seq,
            time,
            payload.as_bytes(),
            PayloadCodec { id: 1, version: 1 },
            uri.as_bytes(),
        )
        .unwrap();
        let now = start.elapsed().as_secs();
        if journal.poll(now, keys).unwrap().is_some() {
            deliver(&mut journal, &pin, false);
        }
        journal
            .append(&leaf, keys, now, payload.as_bytes(), uri.as_bytes())
            .unwrap();
        let count = journal.count().unwrap();
        emit(
            json!({"event":"reading","row":reading(&journal.reading(count-1).unwrap()),
            "count":count,"uptime":now}),
        );
        if count == WIDTH {
            deliver(&mut journal, &pin, false);
        }
        thread::sleep(Duration::from_secs(1));
    }
}
