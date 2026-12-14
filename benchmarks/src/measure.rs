use crate::portable::{Portable, TestKey};
use vertices_core::{
    PayloadCodec,
    batch::{Batch, DEFAULT_DEADLINE_SECS, Leaf, MAX_EVIDENCE_BYTES},
    enrollment::Enrollment,
};
use vertices_crypto::{
    Ed25519Signer, Error,
    hybrid::{SigningBuffer, TrustStore},
};

pub const PIN: &[u8] = include_bytes!("../../tests/fixtures/device.cbor");
pub const COUNTS: [u16; 4] = [1, 5, 64, 256];
pub const RUNS: usize = 9;
pub const URI: &[u8] = b"ipfs://vertices-bench";
pub const PAYLOAD: &[u8] = b"temperature-celsius=21.3";

pub fn leaf(n: u64) -> Leaf {
    Leaf::new(
        *b"vertices-device1",
        n,
        1_725_000_000 + (n - 1) / 10,
        PAYLOAD,
        PayloadCodec { id: 1, version: 1 },
        URI,
    )
    .expect("fixed fixture")
}

pub struct Sample {
    pub count: u16,
    pub build_us: u32,
    pub sign_us: u32,
    pub verify_us: u32,
}

/// Exercise the same batch, providers and trust checks on the host and MCU.
/// The caller may substitute an external Ed25519 signer with the test pin.
pub fn run(
    ed: &impl Ed25519Signer,
    now: impl Fn() -> u64,
    mut random: impl FnMut(&mut [u8; 32]),
    mut report: impl FnMut(Sample, &[u8]),
) -> Result<(), Error> {
    let records = [Enrollment::decode(PIN)?];
    let keys = records[0].keys();
    let store = TrustStore::new(&records)?;
    let mut pq = TestKey::generate()?;
    let mut signing = SigningBuffer::new();
    let mut encoded = [0; MAX_EVIDENCE_BYTES];
    for count in COUNTS {
        for _ in 0..RUNS {
            random(&mut pq.random);
            let start = now();
            let mut batch = Batch::new(keys, 1, DEFAULT_DEADLINE_SECS)?;
            for i in 0..u64::from(count) {
                batch.push(&leaf(i + 1), keys, i / 10)?;
            }
            let header = batch.flush()?;
            let built = now();
            let signed = signing.sign(&header, &records[0], ed, &pq)?;
            let sign_end = now();
            store.verify_evidence(&signed, &Portable)?;
            let verified = now();
            let size = signed.encode(&mut encoded)?;
            report(
                Sample {
                    count,
                    build_us: (built - start) as u32,
                    sign_us: (sign_end - built) as u32,
                    verify_us: (verified - sign_end) as u32,
                },
                &encoded[..size],
            );
        }
    }
    Ok(())
}
