//! Encoding for a locally provisioned hybrid key record. Decoding a record
//! cannot establish its origin. Keep the trust store separate from proofs.
use crate::{
    Error, Reader, Writer,
    batch::{Keys, PQ_PUBLIC_KEY_BYTES, Suite, key_set_id},
};

const DOMAIN: &[u8] = b"vertices.network/enrollment";
const VERSION: u64 = 1;
pub const MAX_RECORD_BYTES: usize =
    1 + 2 + DOMAIN.len() + 1 + 1 + 17 + 5 + 9 + 9 + 1 + 34 + 3 + PQ_PUBLIC_KEY_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Status {
    Active = 0,
    /// Verification of the final authorized range remains possible.
    Retired = 1,
    /// Reject the whole epoch, including signatures claiming an earlier date.
    Revoked = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Enrollment<'a> {
    pub device_id: [u8; 16],
    pub epoch: u32,
    pub suite: Suite,
    pub first_sequence: u64,
    pub last_sequence: u64,
    pub status: Status,
    pub ed_public: &'a [u8; 32],
    pub pq_public: &'a [u8; PQ_PUBLIC_KEY_BYTES],
}

impl<'a> Enrollment<'a> {
    pub fn keys(&self) -> Keys {
        Keys {
            device_id: self.device_id,
            epoch: self.epoch,
            key_set_id: key_set_id(self.ed_public, self.pq_public),
        }
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.suite != Suite::Hybrid {
            return Err(Error::UnsupportedSuite);
        }
        if self.first_sequence == 0 {
            return Err(Error::SequenceZero);
        }
        if self.last_sequence < self.first_sequence {
            return Err(Error::SequenceMismatch);
        }
        Ok(())
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, Error> {
        self.validate()?;
        let mut w = Writer::new(out);
        w.array(10)?;
        w.bytes(DOMAIN)?;
        w.uint(VERSION)?;
        w.uint(self.suite as u64)?;
        w.bytes(&self.device_id)?;
        w.uint(self.epoch.into())?;
        w.uint(self.first_sequence)?;
        w.uint(self.last_sequence)?;
        w.uint(self.status as u64)?;
        w.bytes(self.ed_public)?;
        w.bytes(self.pq_public)?;
        Ok(w.len())
    }

    pub fn decode(input: &'a [u8]) -> Result<Self, Error> {
        let mut r = Reader::new(input);
        r.array(10)?;
        r.domain(DOMAIN)?;
        if r.uint()? != VERSION {
            return Err(Error::UnsupportedEnvelopeVersion);
        }
        if r.uint()? != Suite::Hybrid as u64 {
            return Err(Error::UnsupportedSuite);
        }
        let record = Self {
            suite: Suite::Hybrid,
            device_id: *r.fixed()?,
            epoch: r.uint()?.try_into().map_err(|_| Error::InvalidEnvelope)?,
            first_sequence: r.uint()?,
            last_sequence: r.uint()?,
            status: match r.uint()? {
                0 => Status::Active,
                1 => Status::Retired,
                2 => Status::Revoked,
                _ => return Err(Error::InvalidEnvelope),
            },
            ed_public: r.fixed()?,
            pq_public: r.fixed()?,
        };
        r.finish()?;
        record.validate()?;
        Ok(record)
    }
}
