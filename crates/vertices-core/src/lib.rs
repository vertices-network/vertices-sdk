#![no_std]
#![forbid(unsafe_code)]

//! Canonical, fixed-buffer Merkle batch encoding and singleton observations.
//! The exact CBOR batch header is the signing input.

use batch::Leaf;
use sha2::{Digest, Sha256, Sha384};

pub mod batch;
pub mod enrollment;
pub mod merkle;

pub const ED25519_SIGNATURE_LEN: usize = 64;
/// The registered single-reading header uses one-byte epoch and count fields.
pub const MAX_SIGNING_BYTES: usize = batch::MAX_HEADER_BYTES - 6;
/// Proof with index zero, no siblings and an empty PQ signature.
pub const MAX_ENVELOPE_BYTES: usize =
    1 + 2 + batch::MAX_LEAF_BYTES + 1 + 1 + 1 + 2 + MAX_SIGNING_BYTES + 66 + 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    BufferTooSmall,
    MetadataUriTooLong,
    EmptyPayload,
    SequenceZero,
    TimestampZero,
    MalformedCbor,
    NonCanonicalCbor,
    UnsupportedEnvelopeVersion,
    InvalidEnvelope,
    UnsupportedSuite,
    DeviceMismatch,
    KeyMismatch,
    SequenceMismatch,
    SequenceOverflow,
    DeadlineReached,
    ClockRollback,
    BatchClosed,
    Merkle(merkle::Error),
}

/// Identifies a deterministic payload encoding owned by the application.
/// `0` is reserved for opaque immutable bytes; decoders must not re-encode it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PayloadCodec {
    pub id: u16,
    pub version: u16,
}

/// A fixed-capacity observation. `URI` is the maximum metadata URI length.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Observation<const URI: usize> {
    pub signed: SignedObservation,
    metadata_uri: [u8; URI],
    metadata_uri_len: usize,
}

/// A single-reading proof using the externally registered Ed25519 key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SignedObservation {
    pub leaf: Leaf,
    pub signature: [u8; ED25519_SIGNATURE_LEN],
}

impl SignedObservation {
    pub fn from_canonical_cbor(input: &[u8]) -> Result<Self, Error> {
        let proof = batch::Proof::decode(input, batch::Suite::RegisteredEd25519)?;
        Ok(Self {
            leaf: *proof.leaf(),
            signature: *proof.evidence().ed_signature,
        })
    }

    pub fn signing_bytes(&self, out: &mut [u8]) -> Result<usize, Error> {
        batch::Header::single(&self.leaf)?.encode(out)
    }

    pub fn encode_cbor(&self, out: &mut [u8]) -> Result<usize, Error> {
        let mut header = [0; MAX_SIGNING_BYTES];
        let len = self.signing_bytes(&mut header)?;
        let evidence = batch::Evidence::new(
            &header[..len],
            &self.signature,
            &[],
            batch::Suite::RegisteredEd25519,
        )?;
        batch::Proof::new(self.leaf, 0, &[], evidence)?.encode(out)
    }

    /// The existing Base event stores a separate 32-byte envelope commitment.
    pub fn content_hash(&self) -> Result<[u8; 32], Error> {
        let mut bytes = [0; MAX_ENVELOPE_BYTES];
        let len = self.encode_cbor(&mut bytes)?;
        Ok(sha256(&bytes[..len]))
    }
}

pub struct ObservationBuilder<const URI: usize> {
    leaf: Leaf,
    metadata_uri: [u8; URI],
    metadata_uri_len: usize,
}

impl<const URI: usize> ObservationBuilder<URI> {
    pub fn new(
        device_id: [u8; 16],
        sequence: u64,
        timestamp: u64,
        payload: &[u8],
        payload_codec: PayloadCodec,
        metadata_uri: &[u8],
    ) -> Result<Self, Error> {
        let leaf = Leaf::new(
            device_id,
            sequence,
            timestamp,
            payload,
            payload_codec,
            metadata_uri,
        )?;
        if metadata_uri.len() > URI {
            return Err(Error::MetadataUriTooLong);
        }

        let mut uri = [0; URI];
        uri[..metadata_uri.len()].copy_from_slice(metadata_uri);
        Ok(Self {
            leaf,
            metadata_uri: uri,
            metadata_uri_len: metadata_uri.len(),
        })
    }

    pub fn build(self, signature: [u8; ED25519_SIGNATURE_LEN]) -> Observation<URI> {
        Observation {
            signed: self.signed_observation(signature),
            metadata_uri: self.metadata_uri,
            metadata_uri_len: self.metadata_uri_len,
        }
    }

    /// Bytes to be signed, including domain separation.
    pub fn signing_bytes(&self, out: &mut [u8]) -> Result<usize, Error> {
        self.signed_observation([0; ED25519_SIGNATURE_LEN])
            .signing_bytes(out)
    }

    fn signed_observation(&self, signature: [u8; ED25519_SIGNATURE_LEN]) -> SignedObservation {
        SignedObservation {
            leaf: self.leaf,
            signature,
        }
    }
}

impl<const URI: usize> Observation<URI> {
    pub fn metadata_uri(&self) -> &[u8] {
        &self.metadata_uri[..self.metadata_uri_len]
    }

    pub fn signing_bytes(&self, out: &mut [u8]) -> Result<usize, Error> {
        self.signed.signing_bytes(out)
    }

    /// Deterministic CBOR containing the signature. This is the public,
    /// transportable envelope whose SHA-256 value becomes the commitment.
    pub fn encode_cbor(&self, out: &mut [u8]) -> Result<usize, Error> {
        self.signed.encode_cbor(out)
    }

    pub fn content_hash(&self) -> Result<[u8; 32], Error> {
        self.signed.content_hash()
    }
}

impl From<merkle::Error> for Error {
    fn from(error: merkle::Error) -> Self {
        Self::Merkle(error)
    }
}

pub fn sha384(input: &[u8]) -> merkle::Hash {
    Sha384::digest(input).into()
}

pub fn sha256(input: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(input);
    hash.finalize().into()
}

struct Writer<'a> {
    bytes: &'a mut [u8],
    len: usize,
}
impl<'a> Writer<'a> {
    fn new(bytes: &'a mut [u8]) -> Self {
        Self { bytes, len: 0 }
    }
    fn len(&self) -> usize {
        self.len
    }
    fn byte(&mut self, value: u8) -> Result<(), Error> {
        if self.len == self.bytes.len() {
            return Err(Error::BufferTooSmall);
        }
        self.bytes[self.len] = value;
        self.len += 1;
        Ok(())
    }
    fn bytes(&mut self, value: &[u8]) -> Result<(), Error> {
        self.major(2, value.len() as u64)?;
        if self.bytes.len() - self.len < value.len() {
            return Err(Error::BufferTooSmall);
        }
        self.bytes[self.len..self.len + value.len()].copy_from_slice(value);
        self.len += value.len();
        Ok(())
    }
    fn uint(&mut self, value: u64) -> Result<(), Error> {
        self.major(0, value)
    }
    fn array(&mut self, len: u64) -> Result<(), Error> {
        self.major(4, len)
    }
    fn major(&mut self, major: u8, value: u64) -> Result<(), Error> {
        let prefix = major << 5;
        if value < 24 {
            self.byte(prefix | value as u8)
        } else if value <= u8::MAX as u64 {
            self.byte(prefix | 24)?;
            self.byte(value as u8)
        } else if value <= u16::MAX as u64 {
            self.byte(prefix | 25)?;
            for b in (value as u16).to_be_bytes() {
                self.byte(b)?;
            }
            Ok(())
        } else if value <= u32::MAX as u64 {
            self.byte(prefix | 26)?;
            for b in (value as u32).to_be_bytes() {
                self.byte(b)?;
            }
            Ok(())
        } else {
            self.byte(prefix | 27)?;
            for b in value.to_be_bytes() {
                self.byte(b)?;
            }
            Ok(())
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn finished(&self) -> bool {
        self.offset == self.bytes.len()
    }

    fn uint(&mut self) -> Result<u64, Error> {
        self.major(0)
    }

    fn array(&mut self, expected: u64) -> Result<(), Error> {
        if self.major(4)? != expected {
            return Err(Error::InvalidEnvelope);
        }
        Ok(())
    }

    fn finish(self) -> Result<(), Error> {
        if !self.finished() {
            return Err(Error::InvalidEnvelope);
        }
        Ok(())
    }

    fn slice(&mut self) -> Result<&'a [u8], Error> {
        let len = usize::try_from(self.major(2)?).map_err(|_| Error::MalformedCbor)?;
        let end = self.offset.checked_add(len).ok_or(Error::MalformedCbor)?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or(Error::MalformedCbor)?;
        self.offset = end;
        Ok(value)
    }

    fn fixed<const N: usize>(&mut self) -> Result<&'a [u8; N], Error> {
        self.slice()?.try_into().map_err(|_| Error::InvalidEnvelope)
    }

    fn domain(&mut self, expected: &[u8]) -> Result<(), Error> {
        if self.slice()? != expected {
            return Err(Error::InvalidEnvelope);
        }
        Ok(())
    }

    fn small(&mut self) -> Result<u16, Error> {
        self.uint()?.try_into().map_err(|_| Error::InvalidEnvelope)
    }

    fn major(&mut self, expected: u8) -> Result<u64, Error> {
        let initial = *self.bytes.get(self.offset).ok_or(Error::MalformedCbor)?;
        self.offset += 1;
        if initial >> 5 != expected {
            return Err(Error::InvalidEnvelope);
        }
        let additional = initial & 0x1f;
        if additional < 24 {
            return Ok(additional as u64);
        }
        let width = match additional {
            24 => 1,
            25 => 2,
            26 => 4,
            27 => 8,
            _ => return Err(Error::MalformedCbor),
        };
        let end = self.offset.checked_add(width).ok_or(Error::MalformedCbor)?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or(Error::MalformedCbor)?;
        self.offset = end;
        let number = match width {
            1 => value[0] as u64,
            2 => u16::from_be_bytes(value.try_into().map_err(|_| Error::MalformedCbor)?) as u64,
            4 => u32::from_be_bytes(value.try_into().map_err(|_| Error::MalformedCbor)?) as u64,
            8 => u64::from_be_bytes(value.try_into().map_err(|_| Error::MalformedCbor)?),
            _ => return Err(Error::MalformedCbor),
        };
        if number < 24
            || (width == 2 && number <= u8::MAX as u64)
            || (width == 4 && number <= u16::MAX as u64)
            || (width == 8 && number <= u32::MAX as u64)
        {
            return Err(Error::NonCanonicalCbor);
        }
        Ok(number)
    }
}
