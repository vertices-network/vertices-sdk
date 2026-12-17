//! POSIX power-cut fixture. Atomic file replacement survives process death
//! but cannot provide rollback resistance against a local attacker.
use embedded_storage::nor_flash::{self, ErrorType, NorFlash, NorFlashErrorKind, ReadNorFlash};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use vertices_storage::{
    Error, Head,
    flash::{Cursor, CursorStore},
};

pub struct Partition(File);
const SIZE: usize = 8192;

impl Partition {
    pub fn open(init: bool, device: [u8; 16]) -> Self {
        let f = OpenOptions::new()
            .create_new(init)
            .read(true)
            .write(true)
            .open("flash.bin")
            .unwrap();
        f.try_lock().expect("another node owns the partition");
        if init {
            f.set_len(SIZE as u64).unwrap();
            f.sync_all().unwrap();
            assert!(!std::path::Path::new("cursor").exists());
            Checkpoint::save(Cursor::initial(device, 1).unwrap()).unwrap();
        }
        assert_eq!(f.metadata().unwrap().len(), SIZE as u64);
        Self(f)
    }
    fn persist(&mut self, offset: u32, buf: &[u8]) -> Result<(), NorFlashErrorKind> {
        self.0
            .seek(SeekFrom::Start(offset.into()))
            .and_then(|_| self.0.write_all(buf))
            .and_then(|_| self.0.sync_all())
            .map_err(|_| NorFlashErrorKind::Other)
    }
}

impl ErrorType for Partition {
    type Error = NorFlashErrorKind;
}
impl ReadNorFlash for Partition {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        SIZE
    }
    fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
        nor_flash::check_read(self, offset, bytes.len())?;
        self.0
            .seek(SeekFrom::Start(offset.into()))
            .and_then(|_| self.0.read_exact(bytes))
            .map_err(|_| NorFlashErrorKind::Other)
    }
}
impl NorFlash for Partition {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;
    fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        nor_flash::check_erase(self, from, to)?;
        self.persist(from, &vec![0xff; (to - from) as usize])
    }
    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Self::Error> {
        nor_flash::check_write(self, offset, bytes.len())?;
        let mut old = vec![0; bytes.len()];
        self.read(offset, &mut old)?;
        if !old.iter().all(|b| *b == 0xff) {
            return Err(NorFlashErrorKind::Other);
        }
        self.persist(offset, bytes)
    }
}

pub struct Checkpoint;
impl Checkpoint {
    fn save(c: Cursor) -> io::Result<()> {
        let mut f = File::create("cursor.tmp")?;
        f.write_all(&c.device)?;
        f.write_all(&c.first.unwrap_or(0).to_be_bytes())?;
        f.write_all(&c.count.to_be_bytes())?;
        f.write_all(&c.evidence_len.to_be_bytes())?;
        f.write_all(&c.head.revision.to_be_bytes())?;
        f.write_all(&c.head.digest)?;
        f.sync_all()?;
        fs::rename("cursor.tmp", "cursor")?;
        File::open(".")?.sync_all()
    }
}
impl CursorStore for Checkpoint {
    fn load(&self) -> Result<Cursor, Error> {
        let b = fs::read("cursor").map_err(|_| Error::Storage)?;
        if b.len() != 84 {
            return Err(Error::Corrupt);
        }
        let first = u64::from_be_bytes(b[16..24].try_into().unwrap());
        Ok(Cursor {
            device: b[..16].try_into().unwrap(),
            first: (first != 0).then_some(first),
            count: u16::from_be_bytes(b[24..26].try_into().unwrap()),
            evidence_len: u16::from_be_bytes(b[26..28].try_into().unwrap()),
            head: Head {
                revision: u64::from_be_bytes(b[28..36].try_into().unwrap()),
                digest: b[36..].try_into().unwrap(),
            },
        })
    }
    fn advance(&mut self, previous: Cursor, next: Cursor) -> Result<(), Error> {
        if self.load()? != previous {
            return Err(Error::CheckpointMismatch);
        }
        Self::save(next).map_err(|_| Error::Storage)
    }
}
