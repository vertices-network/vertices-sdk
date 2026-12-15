//! Host stand-in for a board. The dashboard can reconnect to this loopback listener.
use embassy_time::Timer;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use vertices_core::{
    PayloadCodec,
    batch::{Batch, Leaf, MAX_EVIDENCE_BYTES},
    enrollment::Enrollment,
};
use vertices_crypto::{hybrid::SigningBuffer, software::SoftwareEd25519Signer};
use vertices_crypto_host::software::SoftwareMlDsa65Signer;
use vertices_live_zenoh::{Config, Frame, Sample, WIDTH, serve_once};
use zenoh_std::StdLinkManager;

fn main() {
    let port: u16 = std::env::args()
        .nth(1)
        .map(|p| p.parse().unwrap())
        .unwrap_or(7447);
    let endpoint = format!("tcp/127.0.0.1:{port}");
    eprintln!("Synthetic Zenoh node listening on {endpoint}");
    let config = Config(StdLinkManager.into());
    let boot = Instant::now();
    let pin = Enrollment::decode(include_bytes!("../../../tests/fixtures/device.cbor")).unwrap();
    let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
    let pq = SoftwareMlDsa65Signer::from_test_seed(&[0x24; 32]).unwrap();
    let mut next = 1;
    let mut batch = Batch::new(pin.keys(), next, u64::MAX).unwrap();
    let mut records = Vec::new();
    let mut produce = async || {
        if records.len() < WIDTH {
            Timer::after_secs(1).await;
            let time = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs();
            let payload = format!("{:.2}", 21.5 + (next as f64 * 0.4).sin());
            records.push((next, time, payload));
            next += 1;
        }
        let uptime = boot.elapsed().as_secs();
        let rows: Vec<_> = records
            .iter()
            .map(|(seq, time, payload)| Sample {
                seq: *seq,
                time: *time,
                payload,
                uri: "urn:vertices:demo:temperature",
            })
            .collect();
        if usize::from(batch.len()) < rows.len() {
            let row = *rows.last().unwrap();
            let leaf = Leaf::new(
                pin.device_id,
                row.seq,
                row.time,
                row.payload.as_bytes(),
                PayloadCodec { id: 1, version: 1 },
                row.uri.as_bytes(),
            )
            .unwrap();
            batch.push(&leaf, pin.keys(), uptime).unwrap();
            return Frame::encode(uptime as u32, &[row], &[]).unwrap();
        }
        let mut buffer = SigningBuffer::new();
        let header = batch.flush().unwrap();
        let signed = buffer.sign(&header, &pin, &ed, &pq).unwrap();
        let mut out = [0; MAX_EVIDENCE_BYTES];
        let n = signed.encode(&mut out).unwrap();
        let frame = Frame::encode(uptime as u32, &rows, &out[..n]).unwrap();
        records.clear();
        batch = Batch::new(pin.keys(), next, u64::MAX).unwrap();
        frame
    };
    futures_lite::future::block_on(async {
        loop {
            if let Err(e) = serve_once(&config, &endpoint, &mut produce).await {
                eprintln!("Zenoh: {e}");
                Timer::after_secs(1).await;
            }
        }
    });
}
