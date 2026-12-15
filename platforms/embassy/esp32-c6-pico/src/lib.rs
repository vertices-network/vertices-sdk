#![no_std]
//! Host-testable parts of the C6 demonstration. All signing seeds are public.
use vertices_core::{
    PayloadCodec,
    batch::{Batch, Leaf, MAX_EVIDENCE_BYTES},
    enrollment::Enrollment,
};
use vertices_crypto::{hybrid::SigningBuffer, software::SoftwareEd25519Signer};
use vertices_crypto_portable::{PortableMlDsa65Signer, RamMode};
use vertices_live_zenoh::{Frame, Sample, WIDTH};

pub const ENROLLMENT: &[u8] = include_bytes!("../../../../tests/fixtures/device.cbor");
pub const READY: &str = "VERTICES-C6 READY 1";

/// Decode one host setup line. No credentials are stored in the ELF or flash.
pub fn setup<'a>(
    line: &[u8],
    ssid: &'a mut [u8; 32],
    password: &'a mut [u8; 63],
) -> Option<(u64, &'a str, &'a str)> {
    fn field<'b>(input: &str, buf: &'b mut [u8]) -> Option<&'b str> {
        let bytes = buf.get_mut(..input.len() / 2)?;
        hex::decode_to_slice(input, &mut *bytes).ok()?;
        core::str::from_utf8(bytes)
            .ok()
            .filter(|s| !s.contains('\0'))
    }
    let mut parts = core::str::from_utf8(line).ok()?.split_ascii_whitespace();
    if parts.next()? != "VTX1" {
        return None;
    }
    let time = parts.next()?.parse().ok()?;
    let name = field(parts.next()?, ssid)?;
    let pass = field(parts.next()?, password)?;
    if parts.next().is_some()
        || name.is_empty()
        || pass.len() < 8
        || !(1..=253_402_300_799).contains(&time)
    {
        return None;
    }
    Some((time, name, pass))
}

const TEMPERATURES: [&str; 16] = [
    "22.43", "22.67", "22.90", "23.35", "23.46", "23.33", "23.14", "22.88", "22.49", "22.21",
    "21.87", "21.67", "21.42", "21.61", "21.82", "22.14",
];

pub fn sample(seq: u64, time: u64) -> Sample<'static> {
    Sample {
        seq,
        time,
        payload: TEMPERATURES[seq as usize % TEMPERATURES.len()],
        uri: "urn:vertices:demo:esp32-c6:synthetic-temperature",
    }
}

/// Sign only the final root. The subscriber recreates all leaves from these
/// exact bytes, including their timestamps and metadata URIs.
#[inline(never)]
pub fn seal(
    rows: &[Sample<'_>; WIDTH],
    uptime: u32,
    random: fn(&mut [u8; 32]) -> Result<(), vertices_crypto::Error>,
) -> Frame {
    let pin = Enrollment::decode(ENROLLMENT).unwrap();
    let mut batch = Batch::new(pin.keys(), rows[0].seq, 60).unwrap();
    for row in rows {
        let leaf = Leaf::new(
            pin.device_id,
            row.seq,
            row.time,
            row.payload.as_bytes(),
            PayloadCodec { id: 1, version: 1 },
            row.uri.as_bytes(),
        )
        .unwrap();
        batch.push(&leaf, pin.keys(), uptime.into()).unwrap();
    }
    let header = batch.flush().unwrap();
    let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
    let pq = PortableMlDsa65Signer::from_seed(&[0x24; 32], RamMode::Reduced, random).unwrap();
    let mut buffer = SigningBuffer::new();
    let signed = buffer.sign(&header, &pin, &ed, &pq).unwrap();
    let mut out = [0; MAX_EVIDENCE_BYTES];
    let len = signed.encode(&mut out).unwrap();
    Frame::encode(uptime, rows, &out[..len]).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vertices_live_view::{Reading, verified_batch};
    use vertices_live_zenoh::Message;

    #[test]
    fn setup_checks_boundaries() {
        let (mut name, mut pass) = ([0; 32], [0; 63]);
        assert_eq!(
            setup(b"VTX1 42 412042 3132333435363738", &mut name, &mut pass),
            Some((42, "A B", "12345678"))
        );
        for bad in [
            "VTX1 0 41 3132333435363738",
            "VTX1 1 4 3132333435363738",
            "VTX1 1 41 31",
            "VTX1 1 00 3132333435363738",
            "VTX1 1 41 3132333435363738 extra",
        ] {
            assert!(setup(bad.as_bytes(), &mut name, &mut pass).is_none());
        }
    }

    #[test]
    fn dashboard_authenticates_the_board_batch() {
        let input = core::array::from_fn(|i| sample(i as u64 + 9, 1700000000 + i as u64));
        let frame = seal(&input, 18, |b| {
            b.fill(7);
            Ok(())
        });
        let message = Message::decode(frame.bytes()).unwrap();
        assert_eq!(message.rows.as_slice(), input);
        let pin = Enrollment::decode(ENROLLMENT).unwrap();
        let disclosures = input.map(|r| Reading {
            leaf: Leaf::new(
                pin.device_id,
                r.seq,
                r.time,
                r.payload.as_bytes(),
                PayloadCodec { id: 1, version: 1 },
                r.uri.as_bytes(),
            )
            .unwrap(),
            payload: r.payload,
            uri: r.uri,
        });
        let result = verified_batch(&pin, message.evidence, &disclosures, false).unwrap();
        assert_eq!(result["first"], 9);
        assert_eq!(result["rows"][7]["seq"], 16);
    }
}
