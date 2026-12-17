use std::{
    fs,
    io::{self, Read},
    time::Instant,
};
use vertices_bench::{COUNTS, PAYLOAD, PIN, RUNS, Sample, URI, leaf, run};
use vertices_core::{
    batch::{Evidence, MAX_PROOF_BYTES, Suite},
    enrollment::Enrollment,
    sha384,
};
use vertices_crypto::{
    Ed25519Signer, Error,
    hybrid::TrustStore,
    se050::{Applet, Se050Signer},
    software::SoftwareEd25519Signer,
};
use vertices_crypto_host::HostVerifier;
use vertices_storage::{Checkpoint, Head, Journal};

struct Volatile(Head);
impl Checkpoint for Volatile {
    fn load(&self) -> io::Result<Head> {
        Ok(self.0)
    }
    fn advance(&mut self, previous: Head, next: Head) -> io::Result<()> {
        assert_eq!(self.0, previous);
        self.0 = next;
        Ok(())
    }
}

fn storage(count: u16, evidence: &[u8]) -> (u64, usize, usize, usize) {
    let records = [Enrollment::decode(PIN).unwrap()];
    let store = TrustStore::new(&records).unwrap();
    let keys = records[0].keys();
    let path = std::env::temp_dir().join(format!("vertices-bench-{}-{count}", std::process::id()));
    fs::File::create_new(&path).unwrap();
    let checkpoint = Volatile(Head::initial(keys.device_id, 1));
    let mut journal = Journal::open(&path, keys.device_id, 1, 60, checkpoint).unwrap();
    for n in 1..=u64::from(count) {
        journal.append(&leaf(n), keys, (n - 1) / 10).unwrap();
    }
    journal.flush().unwrap();
    journal.seal(evidence).unwrap();
    journal.acknowledge(sha384(evidence)).unwrap();
    let journal_bytes = fs::metadata(&path).unwrap().len();
    let archive = journal.archived_batch(1).unwrap().unwrap();
    drop(journal);
    fs::remove_file(path).unwrap();

    let upload = archive.leaves.iter().map(Vec::len).sum::<usize>() + evidence.len();
    let (mut min, mut max) = (usize::MAX, 0);
    for index in 0..count {
        let mut buf = [0; MAX_PROOF_BYTES];
        let size = archive.proof(index).unwrap().encode(&mut buf).unwrap();
        let reading = store
            .verify_proof(&buf[..size], PAYLOAD, URI, &HostVerifier)
            .unwrap();
        assert_eq!(reading.sequence, u64::from(index) + 1);
        min = min.min(size);
        max = max.max(size);
    }
    (journal_bytes, upload, min, max)
}

// Exercise the SE050 wire format with a software stand-in. Do not include
// these runs in timing results or treat them as physical device evidence.
struct TestApplet<'a>(&'a SoftwareEd25519Signer);
impl Applet for TestApplet<'_> {
    fn exchange(&self, cmd: &[u8], response: &mut [u8]) -> Result<usize, Error> {
        assert_eq!(
            &cmd[7..17],
            &[
                1,
                2,
                3,
                4,
                0x42,
                1,
                0xa3,
                0x43,
                0x81,
                (cmd.len() - 18) as u8
            ]
        );
        let mut signature = self.0.sign(&cmd[17..cmd.len() - 1])?;
        signature[..32].reverse();
        signature[32..].reverse();
        response[..2].copy_from_slice(&[0x41, 64]);
        response[2..66].copy_from_slice(&signature);
        response[66..].copy_from_slice(&[0x90, 0]);
        Ok(68)
    }
}

fn main() {
    let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
    let records = [Enrollment::decode(PIN).unwrap()];
    let store = TrustStore::new(&records).unwrap();
    let mut random = fs::File::open("/dev/urandom").unwrap();
    let session = TestApplet(&ed);
    let simulated = Se050Signer::new(&session, 0x01020304, ed.public_key());
    run(
        &simulated,
        || 0,
        |out| random.read_exact(out).unwrap(),
        |_, bytes| {
            let evidence = Evidence::decode(bytes, Suite::Hybrid).unwrap();
            store.verify_evidence(&evidence, &HostVerifier).unwrap();
        },
    )
    .unwrap();
    let mut rows = Vec::new();
    let start = Instant::now();
    run(
        &ed,
        || start.elapsed().as_micros() as u64,
        |out| random.read_exact(out).unwrap(),
        |s, bytes| {
            let evidence = Evidence::decode(bytes, Suite::Hybrid).unwrap();
            store.verify_evidence(&evidence, &HostVerifier).unwrap();
            rows.push((s, bytes.to_vec()));
        },
    )
    .unwrap();
    println!(
        "count,build_us,sign_us,verify_us,evidence_B,spool_B,upload_B,per_reading_B,proof_min_B,proof_max_B"
    );
    for count in COUNTS {
        let group: Vec<_> = rows.iter().filter(|(s, _)| s.count == count).collect();
        assert_eq!(group.len(), RUNS);
        let median = |field: fn(&Sample) -> u32| {
            let mut values: Vec<_> = group.iter().map(|(s, _)| field(s)).collect();
            values.sort_unstable();
            values[RUNS / 2]
        };
        let bytes = &group[0].1;
        let (journal_bytes, upload, min, max) = storage(count, bytes);
        println!(
            "{count},{},{},{},{},{journal_bytes},{upload},{:.2},{min},{max}",
            median(|s| s.build_us),
            median(|s| s.sign_us),
            median(|s| s.verify_us),
            bytes.len(),
            upload as f64 / f64::from(count)
        );
    }
}
