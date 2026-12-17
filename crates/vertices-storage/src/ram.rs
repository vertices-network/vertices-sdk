//! Session-only retention. A reboot or dropped journal loses pending evidence.
use super::{BatchJournal, BatchStorage, Cursor, CursorStore, Error, SLOT_BYTES};

/// A session-local checkpoint. Never use this to recover a persistent stream.
pub struct VolatileCursor(Cursor);

impl VolatileCursor {
    pub fn new(device: [u8; 16], first: u64) -> Result<Self, Error> {
        Ok(Self(Cursor::initial(device, first)?))
    }
}

impl CursorStore for VolatileCursor {
    fn load(&self) -> Result<Cursor, Error> {
        Ok(self.0)
    }

    fn advance(&mut self, previous: Cursor, next: Cursor) -> Result<(), Error> {
        if self.0 != previous {
            return Err(Error::CheckpointMismatch);
        }
        self.0 = next;
        Ok(())
    }
}

/// One 256-byte slot per reading. The journal's pending evidence buffer is
/// the only copy of the seal. Dropping the journal discards that buffer.
pub struct RamStorage<const N: usize> {
    slots: [[u8; SLOT_BYTES]; N],
}

impl<const N: usize> RamStorage<N> {
    pub const fn new() -> Self {
        Self {
            slots: [[0; SLOT_BYTES]; N],
        }
    }
}

impl<const N: usize> Default for RamStorage<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> BatchStorage for RamStorage<N> {
    fn capacity(&self) -> usize {
        N
    }
    fn can_reopen(&self) -> bool {
        false
    }
    fn read_slot(&mut self, index: u16, out: &mut [u8; SLOT_BYTES]) -> Result<(), Error> {
        *out = *self.slots.get(usize::from(index)).ok_or(Error::Geometry)?;
        Ok(())
    }
    fn write_slot(&mut self, index: u16, slot: &[u8; SLOT_BYTES]) -> Result<(), Error> {
        *self
            .slots
            .get_mut(usize::from(index))
            .ok_or(Error::Geometry)? = *slot;
        Ok(())
    }
    fn read_evidence(&mut self, _: &mut [u8]) -> Result<(), Error> {
        // A nonempty seal in an external cursor cannot be restored from RAM.
        Err(Error::CheckpointMismatch)
    }
    fn write_evidence(&mut self, _: &[u8]) -> Result<(), Error> {
        // State retains these exact bytes until ACK. Avoid a second 3.5 KiB copy.
        Ok(())
    }
}

/// Single-session journal with up to 256 readings. Supply a starting sequence
/// authorized for this session. This constructor does not establish freshness.
///
/// ```
/// use vertices_storage::RamJournal;
/// use vertices_core::{PayloadCodec, batch::{Keys, Leaf}};
/// let device = [1; 16];
/// let keys = Keys {device_id: device, epoch: 1, key_set_id: [2; 48]};
/// let mut log = RamJournal::<8>::new(device, 1, 60).unwrap();
/// let payload = b"21.5";
/// let leaf = Leaf::new(device, 1, 123, payload, PayloadCodec{id:1,version:1}, b"").unwrap();
/// log.append(&leaf, keys, 0, payload, b"").unwrap();
/// assert_eq!(log.reading(0).unwrap().payload(), payload);
/// let header = log.flush().unwrap();
/// assert_eq!(header.count, 1);
/// ```
pub type RamJournal<const N: usize> = BatchJournal<RamStorage<N>, VolatileCursor>;

impl<const N: usize> BatchJournal<RamStorage<N>, VolatileCursor> {
    pub fn new(device: [u8; 16], first: u64, deadline: u64) -> Result<Self, Error> {
        Self::with_storage(
            RamStorage::new(),
            VolatileCursor::new(device, first)?,
            device,
            deadline,
        )
    }
}
