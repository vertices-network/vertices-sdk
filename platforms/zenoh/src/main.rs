//! Direct subscriber for the loopback dashboard. No remote control or ACKs.
use embassy_futures::select::select;
use embassy_time::{Duration, Timer, with_timeout};
use serde_json::{Value, json};
use std::net::SocketAddrV4;
use vertices_core::{PayloadCodec, batch::Leaf, enrollment::Enrollment};
use vertices_live_view::{Reading, verified_batch};
use vertices_live_zenoh::{Config, KEY, Message, WIDTH};
use zenoh_nostd::session::{Endpoint, Session, ZSessionConfig, zenoh};
use zenoh_std::StdLinkManager;

fn event(bytes: &[u8], pin: &Enrollment<'_>) -> Option<Value> {
    let msg = Message::decode(bytes)?;
    let mut rows = Vec::with_capacity(msg.rows.len());
    for r in &msg.rows {
        let leaf = Leaf::new(
            pin.device_id,
            r.seq,
            r.time,
            r.payload.as_bytes(),
            PayloadCodec { id: 1, version: 1 },
            r.uri.as_bytes(),
        )
        .ok()?;
        rows.push(Reading {
            leaf,
            payload: r.payload,
            uri: r.uri,
        });
    }
    let mut output = if msg.evidence.is_empty() {
        json!({"event": "reading", "row": rows[0].preview()})
    } else {
        verified_batch(pin, msg.evidence, &rows, false)?
    };
    output["uptime"] = json!(msg.uptime);
    Some(output)
}

async fn receive(address: SocketAddrV4, pin: &Enrollment<'_>) -> zenoh::ZResult<()> {
    let config = Config(StdLinkManager.into());
    let endpoint = format!("tcp/{address}");
    let connect = config
        .transports()
        .connect(Endpoint::try_from(endpoint.as_str())?, config.buff());
    let Ok(result) = with_timeout(Duration::from_secs(5), connect).await else {
        return Ok(());
    };
    let mut transport = result?;
    let session = Session::<Config<StdLinkManager>>::new(&mut transport);
    let watch = async {
        let _subscription = session
            .declare_subscriber(zenoh::keyexpr::new(KEY)?)
            .callback_sync(|sample| {
                let output =
                    event(sample.payload(), pin).unwrap_or_else(|| json!({"event":"invalid"}));
                println!("{output}");
            })
            .finish()
            .await?;
        core::future::pending::<zenoh::ZResult<()>>().await
    };
    match select(session.run(), watch).await {
        embassy_futures::select::Either::First(result) => result?,
        embassy_futures::select::Either::Second(result) => result?,
    }
    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let address = args
        .next()
        .expect("expected IPv4:port")
        .parse()
        .expect("invalid IPv4:port");
    let bytes = std::fs::read(args.next().expect("expected enrollment file"))
        .expect("read local enrollment");
    let pin = Enrollment::decode(&bytes).expect("invalid enrollment");
    let id = std::str::from_utf8(&pin.device_id)
        .ok()
        .filter(|s| s.chars().all(|c| c.is_ascii_graphic()))
        .map(str::to_owned)
        .unwrap_or_else(|| hex::encode(pin.device_id));
    let fixture =
        Enrollment::decode(include_bytes!("../../../tests/fixtures/device.cbor")).unwrap();
    let test_keys = pin.ed_public == fixture.ed_public || pin.pq_public == fixture.pq_public;
    println!(
        "{}",
        json!({"event":"source","device":id,"width":WIDTH,"fixture":test_keys})
    );
    futures_lite::future::block_on(async {
        loop {
            if let Err(e) = receive(address, &pin).await {
                eprintln!("Zenoh {address}: {e}");
            }
            println!("{}", json!({"event":"offline"}));
            Timer::after_secs(2).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use vertices_core::batch::{Batch, MAX_EVIDENCE_BYTES};
    use vertices_crypto::{hybrid::SigningBuffer, software::SoftwareEd25519Signer};
    use vertices_crypto_host::software::SoftwareMlDsa65Signer;
    use vertices_live_zenoh::{Frame, Sample};

    #[test]
    fn only_authentic_disclosures_get_a_path() {
        let pin =
            Enrollment::decode(include_bytes!("../../../tests/fixtures/device.cbor")).unwrap();
        let row = Sample {
            seq: 42,
            time: 1234,
            payload: "21.80",
            uri: "urn:temperature",
        };
        let preview = Frame::encode(1, &[row], &[]).unwrap();
        let pending = event(preview.bytes(), &pin).unwrap();
        assert_eq!(pending["event"], "reading");
        assert!(pending["row"].get("path").is_none());
        let mut batch = Batch::new(pin.keys(), row.seq, 60).unwrap();
        let leaf = Leaf::new(
            pin.device_id,
            row.seq,
            row.time,
            row.payload.as_bytes(),
            PayloadCodec { id: 1, version: 1 },
            row.uri.as_bytes(),
        )
        .unwrap();
        batch.push(&leaf, pin.keys(), 1).unwrap();
        let mut buf = SigningBuffer::new();
        let header = batch.flush().unwrap();
        let signed = buf
            .sign(
                &header,
                &pin,
                &SoftwareEd25519Signer::from_seed([0x42; 32]),
                &SoftwareMlDsa65Signer::from_test_seed(&[0x24; 32]).unwrap(),
            )
            .unwrap();
        let mut evidence = [0; MAX_EVIDENCE_BYTES];
        let n = signed.encode(&mut evidence).unwrap();
        let frame = Frame::encode(2, &[row], &evidence[..n]).unwrap();
        let sealed = event(frame.bytes(), &pin).unwrap();
        assert_eq!(sealed["event"], "sealed");
        assert_eq!(sealed["rows"][0]["leaf"], pending["row"]["leaf"]);
        let mut other = pin;
        other.device_id[0] ^= 1;
        assert!(event(frame.bytes(), &other).is_none());
        for changed in [
            Sample {
                payload: "21.81",
                ..row
            },
            Sample {
                uri: "urn:other",
                ..row
            },
            Sample { seq: 43, ..row },
            Sample { time: 1235, ..row },
        ] {
            let bad = Frame::encode(2, &[changed], &evidence[..n]).unwrap();
            assert!(event(bad.bytes(), &pin).is_none());
        }
        evidence[n - 1] ^= 1;
        assert!(
            event(
                Frame::encode(2, &[row], &evidence[..n]).unwrap().bytes(),
                &pin
            )
            .is_none()
        );
        assert!(event(&frame.bytes()[..frame.bytes().len() - 1], &pin).is_none());
        for n in 0..preview.bytes().len() {
            assert!(Message::decode(&preview.bytes()[..n]).is_none());
        }
    }
}
