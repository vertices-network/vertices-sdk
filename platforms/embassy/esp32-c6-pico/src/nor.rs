//! One C6 bench run. The checkpoint log tolerates interrupted writes but is
//! unkeyed and shares the chip with the journal. It cannot prevent rollback.
use core::cell::RefCell;
use embedded_storage::nor_flash::{self, ErrorType, NorFlash, NorFlashErrorKind, ReadNorFlash};
use vertices_core::sha256;
use vertices_storage::{CURSOR_BYTES, Cursor, CursorStore, Error, flash::FlashJournal};

const SECTOR: u32 = 4096;
const END: u32 = 0x400000;
const LOG: u32 = END - SECTOR;
const DATA: u32 = LOG - 2 * SECTOR;

#[cfg(target_os = "none")]
pub fn check_layout(flash: &mut esp_storage::FlashStorage<'_>) -> Result<(), Error> {
    use esp_bootloader_esp_idf::partitions::{PARTITION_TABLE_MAX_LEN, read_partition_table};
    let mut buf = [0; PARTITION_TABLE_MAX_LEN];
    let table = read_partition_table(flash, &mut buf).map_err(|_| Error::Geometry)?;
    let expected = [
        ("nvs", 1, 0x9000, 0xf000),
        ("phy_init", 1, 0xf000, 0x10000),
        ("factory", 0, 0x10000, DATA),
        ("vx_journal", 0x40, DATA, LOG),
        ("vx_cursor", 0x40, LOG, END),
    ];
    if table.len() != expected.len() {
        return Err(Error::Geometry);
    }
    for (p, (label, kind, start, end)) in table.iter().zip(expected) {
        if p.label_as_str() != label
            || p.raw_type() != kind
            || p.offset() != start
            || p.len() != end - start
            || p.flags() != 0
        {
            return Err(Error::Geometry);
        }
    }
    Ok(())
}

// Only the journal gets a relative address space. Bounds are checked before
// translation so even a bad erase request cannot reach the checkpoint or app.
pub struct Data<'a, F>(&'a RefCell<F>);
impl<F> ErrorType for Data<'_, F> {
    type Error = NorFlashErrorKind;
}
impl<F: NorFlash> ReadNorFlash for Data<'_, F> {
    const READ_SIZE: usize = F::READ_SIZE;
    fn capacity(&self) -> usize {
        (LOG - DATA) as usize
    }
    fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
        nor_flash::check_read(self, offset, buf.len())?;
        self.0
            .borrow_mut()
            .read(DATA + offset, buf)
            .map_err(|_| NorFlashErrorKind::Other)
    }
}
impl<F: NorFlash> NorFlash for Data<'_, F> {
    const WRITE_SIZE: usize = F::WRITE_SIZE;
    const ERASE_SIZE: usize = F::ERASE_SIZE;
    fn write(&mut self, offset: u32, buf: &[u8]) -> Result<(), Self::Error> {
        nor_flash::check_write(self, offset, buf.len())?;
        self.0
            .borrow_mut()
            .write(DATA + offset, buf)
            .map_err(|_| NorFlashErrorKind::Other)
    }
    fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        nor_flash::check_erase(self, from, to)?;
        self.0
            .borrow_mut()
            .erase(DATA + from, DATA + to)
            .map_err(|_| NorFlashErrorKind::Other)
    }
}

// Commit a new record in erased space, writing its commit word last. A torn
// record consumes a slot. Never erase the previous checkpoint on advance.
const RECORD: usize = 128;
// Reserve the last slot for the power-on observation, outside the cursor chain.
const WITNESS: u32 = END - RECORD as u32;
const HASH: usize = 4 + CURSOR_BYTES;
const COMMIT: usize = RECORD - 4;
pub struct Checkpoints<'a, F>(&'a RefCell<F>);

impl<F: NorFlash> Checkpoints<'_, F> {
    fn scan(&self) -> Result<(Option<Cursor>, u32), Error> {
        let mut last: Option<Cursor> = None;
        let mut free = LOG;
        let mut buf = [0; RECORD];
        for addr in (LOG..WITNESS).step_by(RECORD) {
            self.0
                .borrow_mut()
                .read(addr, &mut buf)
                .map_err(|_| Error::Storage)?;
            if buf == [0xff; RECORD] {
                continue;
            }
            if free != addr {
                return Err(Error::Corrupt);
            }
            free += RECORD as u32;
            if buf[COMMIT..] != [0; 4] {
                continue;
            }
            if &buf[..4] != b"VXC1" || buf[HASH..HASH + 32] != sha256(&buf[..HASH]) {
                return Err(Error::Corrupt);
            }
            let cursor = Cursor::decode(buf[4..HASH].try_into().unwrap());
            if cursor.head.revision != last.map_or(0, |c| c.head.revision + 1)
                || last.is_some_and(|c| c.device != cursor.device)
            {
                return Err(Error::CheckpointMismatch);
            }
            last = Some(cursor);
        }
        Ok((last, free))
    }

    fn append(&self, addr: u32, cursor: Cursor) -> Result<(), Error> {
        if addr >= WITNESS {
            return Err(Error::Storage);
        }
        let mut record = [0xff; RECORD];
        record[..4].copy_from_slice(b"VXC1");
        record[4..HASH].copy_from_slice(&cursor.encode());
        let hash = sha256(&record[..HASH]);
        record[HASH..HASH + 32].copy_from_slice(&hash);
        let mut flash = self.0.borrow_mut();
        flash
            .write(addr, &record[..COMMIT])
            .map_err(|_| Error::Storage)?;
        flash
            .write(addr + COMMIT as u32, &[0; 4])
            .map_err(|_| Error::Storage)
    }

    fn provision(&self, device: [u8; 16]) -> Result<(), Error> {
        let (prior, free) = self.scan()?;
        // A new test may reuse a completed fixture, never a pending one.
        if let Some(c) = prior {
            let mut done = Cursor::initial(device, 9)?;
            done.head.revision = 10;
            if c != done {
                return Err(Error::CheckpointMismatch);
            }
            self.0
                .borrow_mut()
                .erase(LOG, END)
                .map_err(|_| Error::Storage)?;
        } else {
            if free != LOG {
                return Err(Error::Corrupt);
            }
            let mut witness = [0; RECORD];
            self.0
                .borrow_mut()
                .read(WITNESS, &mut witness)
                .map_err(|_| Error::Storage)?;
            if witness != [0xff; RECORD] {
                return Err(Error::Corrupt);
            }
            let mut buf = [0; 256];
            for addr in (DATA..LOG).step_by(buf.len()) {
                self.0
                    .borrow_mut()
                    .read(addr, &mut buf)
                    .map_err(|_| Error::Storage)?;
                if buf != [0xff; 256] {
                    return Err(Error::CheckpointMismatch);
                }
            }
        }
        self.append(LOG, Cursor::initial(device, 1)?)
    }
}

impl<F: NorFlash> CursorStore for Checkpoints<'_, F> {
    fn load(&self) -> Result<Cursor, Error> {
        self.scan()?.0.ok_or(Error::CheckpointMismatch)
    }
    fn advance(&mut self, previous: Cursor, next: Cursor) -> Result<(), Error> {
        let (current, addr) = self.scan()?;
        if current != Some(previous)
            || next.device != previous.device
            || previous.head.revision.checked_add(1) != Some(next.head.revision)
        {
            return Err(Error::CheckpointMismatch);
        }
        self.append(addr, next)
    }
}

/// Opening the USB serial port can reset the C6 again. Before the handshake,
/// record a power-on while the sealed batch is pending, once per bench run.
pub fn observe_boot<F: NorFlash>(
    flash: &RefCell<F>,
    device: [u8; 16],
    power_on: bool,
) -> Result<bool, Error> {
    let mut word = [0; 4];
    flash
        .borrow_mut()
        .read(WITNESS, &mut word)
        .map_err(|_| Error::Storage)?;
    if power_on
        && word == [0xff; 4]
        && Checkpoints(flash)
            .load()
            .is_ok_and(|c| c.device == device && c.count == 8 && c.evidence_len > 0)
    {
        word.copy_from_slice(b"VXP1");
        flash
            .borrow_mut()
            .write(WITNESS, &word)
            .map_err(|_| Error::Storage)?;
        flash
            .borrow_mut()
            .read(WITNESS, &mut word)
            .map_err(|_| Error::Storage)?;
    }
    Ok(&word == b"VXP1")
}

pub type Journal<'a, F> = FlashJournal<Data<'a, F>, Checkpoints<'a, F>>;

pub fn open<F: NorFlash>(
    flash: &RefCell<F>,
    device: [u8; 16],
    fresh: bool,
) -> Result<Journal<'_, F>, Error> {
    if flash.borrow().capacity() != END as usize
        || F::ERASE_SIZE != SECTOR as usize
        || F::WRITE_SIZE != 4
        || F::READ_SIZE != 4
    {
        return Err(Error::Geometry);
    }
    let store = Checkpoints(flash);
    if fresh {
        store.provision(device)?;
    }
    FlashJournal::open(Data(flash), store, device, 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vertices_core::{
        PayloadCodec,
        batch::{Keys, Leaf},
    };

    // Back only the reserved tail. Any access to the application would panic.
    struct Flash {
        bytes: [u8; (END - DATA) as usize],
        cut: Option<usize>,
    }

    fn blank() -> RefCell<Flash> {
        RefCell::new(Flash {
            bytes: [0xff; (END - DATA) as usize],
            cut: None,
        })
    }

    impl ErrorType for Flash {
        type Error = NorFlashErrorKind;
    }
    impl ReadNorFlash for Flash {
        const READ_SIZE: usize = 4;
        fn capacity(&self) -> usize {
            END as usize
        }
        fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), Self::Error> {
            nor_flash::check_read(self, offset, buf.len())?;
            buf.copy_from_slice(&self.bytes[(offset - DATA) as usize..][..buf.len()]);
            Ok(())
        }
    }
    impl NorFlash for Flash {
        const ERASE_SIZE: usize = SECTOR as usize;
        const WRITE_SIZE: usize = 4;
        fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
            nor_flash::check_erase(self, from, to)?;
            self.bytes[(from - DATA) as usize..(to - DATA) as usize].fill(0xff);
            Ok(())
        }
        fn write(&mut self, offset: u32, buf: &[u8]) -> Result<(), Self::Error> {
            nor_flash::check_write(self, offset, buf.len())?;
            let out = &mut self.bytes[(offset - DATA) as usize..][..buf.len()];
            assert!(out.iter().all(|b| *b == 0xff));
            if let Some(left) = &mut self.cut {
                if *left <= buf.len() {
                    out[..*left].copy_from_slice(&buf[..*left]);
                    return Err(NorFlashErrorKind::Other);
                }
                *left -= buf.len();
            }
            out.copy_from_slice(buf);
            Ok(())
        }
    }

    const ID: [u8; 16] = [3; 16];

    #[test]
    fn interrupted_checkpoint_recovers_exactly_old_or_new() {
        for cut in 0..=RECORD {
            let flash = blank();
            let mut store = Checkpoints(&flash);
            store.provision(ID).unwrap();
            let old = store.load().unwrap();
            let mut next = old;
            next.head.revision += 1;
            flash.borrow_mut().cut = Some(cut);
            assert!(store.advance(old, next).is_err());
            flash.borrow_mut().cut = None;
            let mut reopened = Checkpoints(&flash);
            if cut < RECORD {
                assert_eq!(reopened.load().unwrap(), old);
                reopened.advance(old, next).unwrap();
            }
            assert_eq!(reopened.load().unwrap(), next);
            assert!(reopened.advance(old, next).is_err());
        }
    }

    #[test]
    fn refuses_missing_or_damaged_checkpoints_and_pending_reprovision() {
        let flash = blank();
        assert!(open(&flash, ID, false).is_err());
        let mut j = open(&flash, ID, true).unwrap();
        let codec = PayloadCodec { id: 1, version: 1 };
        let keys = Keys {
            device_id: ID,
            epoch: 1,
            key_set_id: [4; 48],
        };
        let leaf = Leaf::new(ID, 1, 123, b"23", codec, b"").unwrap();
        j.append(&leaf, keys, 0, b"23", b"").unwrap();
        assert!(open(&flash, ID, true).is_err());
        assert!(open(&flash, [5; 16], false).is_err());
        let mut recovered = open(&flash, ID, false).unwrap();
        assert_eq!(recovered.reading(0).unwrap().payload(), b"23");
        flash.borrow_mut().bytes[(LOG - DATA) as usize + RECORD + HASH] ^= 1;
        assert!(matches!(open(&flash, ID, false), Err(Error::Corrupt)));
        flash.borrow_mut().erase(LOG, END).unwrap();
        assert!(open(&flash, ID, true).is_err());
    }

    #[test]
    fn journal_cannot_touch_checkpoint_or_boot_record() {
        let flash = blank();
        let mut data = Data(&flash);
        assert!(data.erase(0, 3 * SECTOR).is_err());
        assert!(data.write(2 * SECTOR - 4, &[0; 8]).is_err());
        assert!(data.read(u32::MAX, &mut [0; 4]).is_err());
        assert!(!observe_boot(&flash, ID, true).unwrap());
        let mut c = Cursor::initial(ID, 1).unwrap();
        c.count = 8;
        c.evidence_len = 3527;
        Checkpoints(&flash).append(LOG, c).unwrap();
        assert!(!observe_boot(&flash, ID, false).unwrap());
        assert!(!observe_boot(&flash, [0; 16], true).unwrap());
        assert!(observe_boot(&flash, ID, true).unwrap());
        assert!(observe_boot(&flash, ID, false).unwrap());
        assert_eq!(Checkpoints(&flash).load().unwrap(), c);
    }
}
