//! Local demo adapter. The dashboard relays JSON between separate processes.
//! Only the receiver issues receipts. Both signing seeds are public fixtures.
use crate::{PIN, WIDTH, emit};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead},
    path::Path,
};
use vertices_core::{PayloadCodec, batch::Leaf, enrollment::Enrollment};
use vertices_crypto::software::SoftwareEd25519Signer;
use vertices_live_view::{Reading, verified_batch};
use vertices_receiver::{Error, Receiver, encode};

fn accept(
    receiver: &mut Receiver<'_>,
    pin: &Enrollment<'_>,
    input: &Value,
    signer: &SoftwareEd25519Signer,
) -> Result<Value, Error> {
    let evidence = hex::decode(input["evidence"].as_str().ok_or(Error::Invalid)?)
        .map_err(|_| Error::Invalid)?;
    let rows = input["rows"].as_array().ok_or(Error::Invalid)?;
    if rows.is_empty() || rows.len() > usize::from(WIDTH) {
        return Err(Error::Invalid);
    }
    let mut readings = Vec::new();
    for row in rows {
        let payload = row["payload"].as_str().ok_or(Error::Invalid)?;
        let uri = row["uri"].as_str().ok_or(Error::Invalid)?;
        let leaf = Leaf::new(
            pin.device_id,
            row["seq"].as_u64().ok_or(Error::Invalid)?,
            row["time"].as_u64().ok_or(Error::Invalid)?,
            payload.as_bytes(),
            PayloadCodec { id: 1, version: 1 },
            uri.as_bytes(),
        )
        .map_err(|_| Error::Invalid)?;
        readings.push(Reading { leaf, payload, uri });
    }
    let archive: Vec<_> = readings
        .iter()
        .map(|r| vertices_receiver::Reading {
            leaf: r.leaf,
            payload: r.payload.as_bytes(),
            uri: r.uri.as_bytes(),
        })
        .collect();
    let record = encode(&evidence, &archive)?;
    let ack = receiver.accept(&record, signer)?;
    // Generate the proof paths for display from authenticated content only.
    let mut event = verified_batch(pin, &evidence, &readings, input["recovered"] == true)
        .ok_or(Error::Invalid)?;
    event["duplicate"] = json!(ack.duplicate);
    event["ack"] = json!(hex::encode(ack.signature));
    Ok(event)
}

pub fn run(init: bool) {
    let pin = Enrollment::decode(PIN).unwrap();
    let dir = Path::new("archive");
    let mut receiver = if init {
        Receiver::create(dir, pin)
    } else {
        Receiver::open(dir, pin)
    }
    .expect("open fixture receiver archive");
    let key = SoftwareEd25519Signer::from_seed([0x19; 32]);
    emit(json!({"event":"ready","next":receiver.next_sequence()}));
    let mut input = io::stdin().lock();
    loop {
        let mut line = String::new();
        if std::io::Read::take(&mut input, 65536)
            .read_line(&mut line)
            .unwrap()
            == 0
        {
            break;
        }
        if !line.ends_with('\n') {
            break;
        }
        match serde_json::from_str(&line)
            .map_err(|_| Error::Invalid)
            .and_then(|v| accept(&mut receiver, &pin, &v, &key))
        {
            Ok(event) => emit(event),
            Err(Error::Gap { expected, received }) => {
                emit(json!({"event":"gap","expected":expected,"received":received}))
            }
            Err(e) => {
                eprintln!("Delivery error: {e:?}");
                emit(json!({"event":"rejected"}));
            }
        }
    }
}
