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
#[cfg(feature = "nor-delivery")]
pub mod nor;
pub mod sntp;

/// Write a delivery request over the C6 USB Serial/JTAG endpoint.
/// A full 64-byte packet can leave the host waiting for more bytes while the
/// board waits for a reply. Use short packets even for 256-byte journal slots.
pub fn write_usb_frame<E>(
    op: u8,
    slot: u8,
    body: &[u8],
    mut write: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<(), E> {
    const MAX_PACKET: usize = 64;
    let [hi, lo] = u16::try_from(body.len()).unwrap().to_be_bytes();
    write(&[b'V', b'X', b'0', b'1', op, slot, hi, lo])?;
    for packet in body.chunks(MAX_PACKET - 1) {
        write(packet)?;
    }
    Ok(())
}

/// Reply to a versioned LAN probe, echoing only the eight-byte request ID.
/// The host learns the address from the datagram source, never the payload.
pub fn discovery_reply(query: &[u8], ready: bool) -> Option<[u8; 17]> {
    let mut reply: [u8; 17] = query.try_into().ok()?;
    if !reply.starts_with(b"VTX-C6/1?") {
        return None;
    }
    reply[8] = if ready { b'+' } else { b'~' };
    Some(reply)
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
    fn usb_request_delivers_the_entire_frame_before_waiting_for_a_reply() {
        let body: [u8; MAX_EVIDENCE_BYTES] = core::array::from_fn(|i| i as u8);
        for len in [0, 1, 63, 64, 65, 128, 255, 256, 257, MAX_EVIDENCE_BYTES] {
            let mut frame = [0; 8 + MAX_EVIDENCE_BYTES];
            let mut sent = 0;
            let mut delivered = 0;
            write_usb_frame(b'w', 3, &body[..len], |write| {
                frame[sent..sent + write.len()].copy_from_slice(write);
                sent += write.len();
                // Model a host that only releases buffered data on a short packet.
                if write.len() % 64 != 0 {
                    delivered = sent;
                }
                Ok::<_, ()>(())
            })
            .unwrap();
            assert_eq!(delivered, 8 + len, "body length {len}");
            assert_eq!(&frame[..6], b"VX01w\x03");
            assert_eq!(&frame[6..8], &(len as u16).to_be_bytes());
            assert_eq!(&frame[8..delivered], &body[..len]);
        }
    }

    #[test]
    fn discovery_matches_version_length_and_nonce() {
        let query = b"VTX-C6/1?abcdefgh";
        assert_eq!(discovery_reply(query, true), Some(*b"VTX-C6/1+abcdefgh"));
        assert_eq!(discovery_reply(query, false), Some(*b"VTX-C6/1~abcdefgh"));
        assert_eq!(discovery_reply(&query[..16], true), None);
        assert_eq!(discovery_reply(b"VTX-C6/1+abcdefgh", true), None);
        assert_eq!(discovery_reply(b"VTX-C6/2?abcdefgh", true), None);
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
