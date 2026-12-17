mod batch;

use ed25519_dalek::{Signature, VerifyingKey};
use std::collections::BTreeMap;
use vertices_core::{MAX_SIGNING_BYTES, SignedObservation, sha384};

struct Arguments {
    public_key: [u8; 32],
    canonical_cbor: Vec<u8>,
    metadata_uri: String,
    device_id: [u8; 16],
    payload: Vec<u8>,
}

fn decode_hex<const N: usize>(value: &str, name: &str) -> Result<[u8; N], String> {
    let decoded = hex::decode(value.strip_prefix("0x").unwrap_or(value))
        .map_err(|_| format!("{name} must be hexadecimal"))?;
    decoded
        .try_into()
        .map_err(|_: Vec<u8>| format!("{name} must be {N} bytes"))
}

fn parse_arguments() -> Result<Arguments, String> {
    let values: Vec<String> = std::env::args().skip(1).collect();
    if values.len() != 10
        || values
            .iter()
            .step_by(2)
            .any(|value| !value.starts_with("--"))
    {
        return Err("usage: vertices-verify --public-key <hex> --canonical-cbor <hex> --metadata-uri <uri> --device-id <hex> --payload <file>".to_owned());
    }
    let options: BTreeMap<&str, &str> = values
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| (pair[0].as_str(), pair[1].as_str()))
        .collect();
    let required = |name| {
        options
            .get(name)
            .copied()
            .ok_or_else(|| format!("missing {name}"))
    };
    let cbor = required("--canonical-cbor")?;
    Ok(Arguments {
        public_key: decode_hex(required("--public-key")?, "public key")?,
        canonical_cbor: hex::decode(cbor.strip_prefix("0x").unwrap_or(cbor))
            .map_err(|_| "canonical CBOR must be hexadecimal".to_owned())?,
        metadata_uri: required("--metadata-uri")?.to_owned(),
        device_id: decode_hex(required("--device-id")?, "device ID")?,
        payload: std::fs::read(required("--payload")?).map_err(|e| format!("payload: {e}"))?,
    })
}

fn verify(arguments: Arguments) -> Result<(), String> {
    let envelope = SignedObservation::from_canonical_cbor(&arguments.canonical_cbor)
        .map_err(|error| format!("invalid canonical envelope: {error:?}"))?;
    if sha384(arguments.metadata_uri.as_bytes()) != envelope.leaf.metadata_uri_hash {
        return Err("metadata URI does not match the signed metadata_uri_hash".to_owned());
    }
    let key = VerifyingKey::from_bytes(&arguments.public_key)
        .map_err(|_| "invalid Ed25519 public key".to_owned())?;
    let mut message = [0; MAX_SIGNING_BYTES];
    let length = envelope
        .signing_bytes(&mut message)
        .map_err(|error| format!("could not reconstruct signing bytes: {error:?}"))?;
    key.verify_strict(
        &message[..length],
        &Signature::from_bytes(&envelope.signature),
    )
    .map_err(|_| "Ed25519 signature is invalid".to_owned())?;
    let content_hash = envelope
        .content_hash()
        .map_err(|error| format!("could not hash envelope: {error:?}"))?;
    if arguments.device_id != envelope.leaf.device_id {
        return Err("device ID does not match the signed envelope".to_owned());
    }
    if sha384(&arguments.payload) != envelope.leaf.payload_hash {
        return Err("payload does not match the signed payload_hash".to_owned());
    }
    println!(
        "verified: device_id=0x{} content_hash=0x{} sequence={} timestamp={}",
        hex::encode(envelope.leaf.device_id),
        hex::encode(content_hash),
        envelope.leaf.sequence,
        envelope.leaf.timestamp
    );
    Ok(())
}

fn main() {
    let result = if std::env::args().nth(1).as_deref() == Some("batch") {
        batch::run(std::env::args().skip(2))
    } else {
        parse_arguments().and_then(verify)
    };
    if let Err(error) = result {
        eprintln!("verification failed: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reference() -> Arguments {
        Arguments {
            public_key: decode_hex("2152f8d19b791d24453242e15f2eab6cb7cffa7b6a5ed30097960e069881db12", "key").unwrap(),
            canonical_cbor: hex::decode("845894885576657274696365732e6e6574776f726b2f6c6561665076657274696365732d64657669636531011a66d1694001015830e877044cba9f66e911cf6b210c7c8c1a1d849d39f88cb24a0fa90ef58a7ab8bbbff497fefdc434c50d3f1c37cf0574da58300090dcf4927bcf6aba2a97320487bc71570a1d999e0c0d7ae1e7cefbda982c454b8f85aee6c31f4db9f43880db1e93500080835892895676657274696365732e6e6574776f726b2f626174636801005076657274696365732d64657669636531005830000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000010158308408ebdd3b4c46dc5bff2b91236cc494e8fdad28f2b98a037de8a3b939ab939c7b8d160b27bf11f78af5dee3ab1b6033584023695b3a4278faceb2a6ba4b187cdd30bb91cfe5868a5836ec84dc95676fd34d8a4849ed20d04654dcc2ac4c7e832f93910ea6d65c8ada8f967cd23664f3890140").unwrap(),
            metadata_uri: "ipfs://bafy-vertices-reference-example".to_owned(),
            device_id: *b"vertices-device1",
            payload: b"temperature-celsius=21.5".to_vec(),
        }
    }

    #[test]
    fn verifies_simulator_vector() {
        verify(reference()).unwrap();
    }

    #[test]
    fn rejects_tampered_signature() {
        let mut args = reference();
        let pos = args.canonical_cbor.len() - 2;
        args.canonical_cbor[pos] ^= 1;
        assert!(verify(args).unwrap_err().contains("signature is invalid"));
    }
}
