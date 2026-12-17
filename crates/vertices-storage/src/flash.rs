//! One pending batch on an exclusive NOR partition. The first erase region
//! holds evidence. The commit point is a separate, rollback-resistant cursor.

use super::{BatchJournal, BatchStorage, Error};
pub use super::{Cursor, CursorStore, DATA_BYTES, Reading, SLOT_BYTES};
use embedded_storage::nor_flash::NorFlash;
use vertices_core::{batch::MAX_EVIDENCE_BYTES, merkle::MAX_LEAVES};

const SEAL_BYTES: usize = MAX_EVIDENCE_BYTES.next_multiple_of(16);

/// A NOR partition with a reserved evidence area and fixed-size data slots.
pub struct NorStorage<F> {
    flash: F,
    data: usize,
    limit: u16,
}

impl<F: NorFlash> NorStorage<F> {
    pub fn new(flash: F) -> Result<Self, Error> {
        if F::READ_SIZE == 0
            || F::WRITE_SIZE == 0
            || F::ERASE_SIZE == 0
            || !16usize.is_multiple_of(F::READ_SIZE)
            || !16usize.is_multiple_of(F::WRITE_SIZE)
            || !F::ERASE_SIZE.is_multiple_of(SLOT_BYTES)
            || flash.capacity() > u32::MAX as usize
            || !flash.capacity().is_multiple_of(F::ERASE_SIZE)
        {
            return Err(Error::Geometry);
        }
        let data = SEAL_BYTES
            .checked_next_multiple_of(F::ERASE_SIZE)
            .ok_or(Error::Geometry)?;
        let limit =
            (flash.capacity().saturating_sub(data) / SLOT_BYTES).min(MAX_LEAVES.into()) as u16;
        if limit == 0 {
            return Err(Error::Geometry);
        }

        Ok(Self { flash, data, limit })
    }

    fn offset(&self, index: u16) -> Result<usize, Error> {
        if index >= self.limit {
            return Err(Error::Geometry);
        }
        Ok(self.data + usize::from(index) * SLOT_BYTES)
    }

    pub fn into_inner(self) -> F {
        self.flash
    }
}

impl<F: NorFlash> BatchStorage for NorStorage<F> {
    fn capacity(&self) -> usize {
        self.limit.into()
    }

    fn read_slot(&mut self, index: u16, out: &mut [u8; SLOT_BYTES]) -> Result<(), Error> {
        let offset = self.offset(index)?;
        self.flash
            .read(offset as u32, out)
            .map_err(|_| Error::Storage)
    }

    fn write_slot(&mut self, index: u16, slot: &[u8; SLOT_BYTES]) -> Result<(), Error> {
        let offset = self.offset(index)?;
        // A fresh erase unit contains no committed slots for this batch.
        if offset.is_multiple_of(F::ERASE_SIZE) {
            self.flash
                .erase(offset as u32, (offset + F::ERASE_SIZE) as u32)
                .map_err(|_| Error::Storage)?;
        }
        self.flash
            .write(offset as u32, slot)
            .map_err(|_| Error::Storage)
    }

    fn read_evidence(&mut self, out: &mut [u8]) -> Result<(), Error> {
        if out.len() > MAX_EVIDENCE_BYTES {
            return Err(Error::Corrupt);
        }
        let mut buf = [0; SEAL_BYTES];
        self.flash.read(0, &mut buf).map_err(|_| Error::Storage)?;
        out.copy_from_slice(&buf[..out.len()]);
        Ok(())
    }

    fn write_evidence(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() > MAX_EVIDENCE_BYTES {
            return Err(Error::Corrupt);
        }
        let mut buf = [0xff; SEAL_BYTES];
        buf[..bytes.len()].copy_from_slice(bytes);
        self.flash
            .erase(0, self.data as u32)
            .map_err(|_| Error::Storage)?;
        self.flash.write(0, &buf).map_err(|_| Error::Storage)
    }
}

/// NOR convenience API. The cursor and slot encoding are unchanged.
pub type FlashJournal<F, C> = BatchJournal<NorStorage<F>, C>;

impl<F: NorFlash, C: CursorStore> BatchJournal<NorStorage<F>, C> {
    /// Open an exclusive NOR partition with its original checkpoint.
    pub fn open(flash: F, store: C, device: [u8; 16], deadline: u64) -> Result<Self, Error> {
        Self::with_storage(NorStorage::new(flash)?, store, device, deadline)
    }

    pub fn into_parts(self) -> (F, C) {
        let (storage, store) = self.into_storage();
        (storage.into_inner(), store)
    }
}
