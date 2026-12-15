use core::cell::Cell;
use vertices_core::{
    PayloadCodec,
    batch::{Batch, DEFAULT_DEADLINE_SECS, Leaf, MAX_EVIDENCE_BYTES},
    enrollment::Enrollment,
};
use vertices_crypto::{
    Ed25519Signer, Error,
    hybrid::{SigningBuffer, TrustStore},
};
use vertices_crypto_portable::PortableMlDsa65Signer;
pub use vertices_crypto_portable::RamMode as Portable;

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
    random: impl FnMut(&mut [u8; 32]),
    report: impl FnMut(Sample, &[u8]),
) -> Result<(), Error> {
    embassy_futures::block_on(measure(
        Portable::Reduced,
        ed,
        now,
        random,
        report,
        async || {},
    ))
}

async fn measure(
    backend: Portable,
    ed: &impl Ed25519Signer,
    now: impl Fn() -> u64,
    mut random: impl FnMut(&mut [u8; 32]),
    mut report: impl FnMut(Sample, &[u8]),
    mut between: impl AsyncFnMut(),
) -> Result<(), Error> {
    let records = [Enrollment::decode(PIN)?];
    let keys = records[0].keys();
    let store = TrustStore::new(&records)?;
    // Only this harness uses the public fixture seed and preloads randomness
    // outside the timers. The SDK asks for fresh bytes on every signature.
    let pending = Cell::new(None);
    let pq = PortableMlDsa65Signer::from_seed(&[0x24; 32], backend, |out| {
        *out = pending.take().ok_or(Error::SigningFailed)?;
        Ok(())
    })?;
    let mut signing = SigningBuffer::new();
    let mut encoded = [0; MAX_EVIDENCE_BYTES];
    for count in COUNTS {
        for _ in 0..RUNS {
            let mut bytes = [0; 32];
            random(&mut bytes);
            pending.set(Some(bytes));
            let start = now();
            let mut batch = Batch::new(keys, 1, DEFAULT_DEADLINE_SECS)?;
            for i in 0..u64::from(count) {
                batch.push(&leaf(i + 1), keys, i / 10)?;
            }
            let header = batch.flush()?;
            let built = now();
            let signed = signing.sign(&header, &records[0], ed, &pq)?;
            let sign_end = now();
            store.verify_evidence(&signed, &backend)?;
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
            between().await;
        }
    }
    Ok(())
}

/// Replay public fixtures in the same order. Check the complete encoded evidence
/// outside the timed sections, retaining only a digest per trial on the MCU.
#[cfg(feature = "compare")]
pub fn compare(
    ed: &impl Ed25519Signer,
    now: impl Fn() -> u64,
    report: impl FnMut(Portable, usize, Sample, &[u8]),
) -> Result<(), Error> {
    embassy_futures::block_on(paired(ed, now, report, async || {}))
}

/// Run on the caller's Embassy time driver and yield after each complete trial.
/// Individual signatures are synchronous. Use a dedicated executor when other
/// tasks cannot tolerate one entire trial of latency.
#[cfg(feature = "embassy")]
pub async fn compare_embassy(
    ed: &impl Ed25519Signer,
    report: impl FnMut(Portable, usize, Sample, &[u8]),
) -> Result<(), Error> {
    paired(
        ed,
        || embassy_time::Instant::now().as_micros(),
        report,
        async || embassy_futures::yield_now().await,
    )
    .await
}

#[cfg(feature = "compare")]
async fn paired(
    ed: &impl Ed25519Signer,
    now: impl Fn() -> u64,
    mut report: impl FnMut(Portable, usize, Sample, &[u8]),
    mut between: impl AsyncFnMut(),
) -> Result<(), Error> {
    let mut digests = [[0; 32]; COUNTS.len() * RUNS];
    for backend in [Portable::Reduced, Portable::Full] {
        let mut trial = 0u8;
        let mut outputs = digests.iter_mut().enumerate();
        let mut mismatch = false;
        measure(
            backend,
            ed,
            &now,
            |out| {
                // Same test-only randomizers as the RV32 fixture.
                *out = core::array::from_fn(|i| trial.wrapping_add(i as u8));
                trial += 1;
            },
            |sample, evidence| {
                let (index, expected) = outputs.next().unwrap();
                let digest = vertices_core::sha256(evidence);
                match backend {
                    Portable::Reduced => *expected = digest,
                    Portable::Full => mismatch |= *expected != digest,
                }
                report(backend, index, sample, evidence);
            },
            &mut between,
        )
        .await?;
        if mismatch || outputs.len() != 0 {
            return Err(Error::VerificationFailed);
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "compare"))]
#[test]
fn paired_evidence_matches_and_verifies_on_host() {
    use std::time::Instant;
    use vertices_core::batch::{Evidence, Suite};
    use vertices_crypto::software::SoftwareEd25519Signer;
    use vertices_crypto_host::HostVerifier;

    let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
    let records = [Enrollment::decode(PIN).unwrap()];
    let store = TrustStore::new(&records).unwrap();
    let mut reduced = Vec::new();
    let mut ratios = Vec::new();
    let start = Instant::now();
    compare(
        &ed,
        || start.elapsed().as_micros() as u64,
        |backend, index, sample, bytes| {
            assert_eq!(sample.count, COUNTS[index / RUNS]);
            let evidence = Evidence::decode(bytes, Suite::Hybrid).unwrap();
            store.verify_evidence(&evidence, &HostVerifier).unwrap();
            match backend {
                Portable::Reduced => {
                    assert_eq!(index, reduced.len());
                    reduced.push((sample, bytes.to_vec()));
                }
                Portable::Full => {
                    assert_eq!(index, ratios.len());
                    let (baseline, expected) = &reduced[index];
                    assert_eq!(expected, bytes);
                    ratios.push(f64::from(baseline.sign_us) / f64::from(sample.sign_us));
                }
            }
        },
    )
    .unwrap();
    assert_eq!(ratios.len(), COUNTS.len() * RUNS);
    ratios.sort_by(f64::total_cmp);
    let mid = ratios.len() / 2;
    println!(
        "Host median paired signing speedup {:.3}x",
        (ratios[mid - 1] + ratios[mid]) / 2.0
    );
}

#[cfg(all(test, feature = "embassy"))]
#[test]
fn embassy_yields_after_each_verified_trial() {
    use core::{pin::pin, task::Poll};
    use vertices_core::batch::{Evidence, Suite};
    use vertices_crypto::software::SoftwareEd25519Signer;
    use vertices_crypto_host::HostVerifier;

    let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
    let records = [Enrollment::decode(PIN).unwrap()];
    let store = TrustStore::new(&records).unwrap();
    let seen = Cell::new(0);
    let trials = COUNTS.len() * RUNS;
    let mut task = pin!(compare_embassy(&ed, |mode, index, sample, bytes| {
        assert_eq!(mode == Portable::Full, seen.get() >= trials);
        assert_eq!(index, seen.get() % trials);
        assert_eq!(sample.count, COUNTS[index / RUNS]);
        let evidence = Evidence::decode(bytes, Suite::Hybrid).unwrap();
        store.verify_evidence(&evidence, &HostVerifier).unwrap();
        seen.set(seen.get() + 1);
    }));
    for expected in 1..=2 * trials {
        assert!(embassy_futures::poll_once(task.as_mut()).is_pending());
        assert_eq!(seen.get(), expected);
    }
    assert!(matches!(
        embassy_futures::poll_once(task),
        Poll::Ready(Ok(()))
    ));
}
