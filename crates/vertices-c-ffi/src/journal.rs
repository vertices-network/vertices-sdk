//! Optional fixed-buffer C journal. See `vertices_journal.h` for ownership,
//! callback durability and provisioning requirements.
use super::VerticesStatus as Status;
use core::{
    ffi::{c_int, c_void},
    mem::{MaybeUninit, align_of, size_of},
    ptr, slice,
};
use vertices_core::{
    PayloadCodec,
    batch::{Keys, Leaf, MAX_EVIDENCE_BYTES, MAX_HEADER_BYTES, MAX_PROOF_BYTES, Proof, Suite},
    merkle::MAX_LEAVES,
    sha384,
};
use vertices_storage::{
    BatchJournal, BatchStorage, CURSOR_BYTES, Cursor, CursorStore, DATA_BYTES, Error, SLOT_BYTES,
    VolatileCursor,
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Config {
    pub device_id: [u8; 16],
    pub first: u64,
    pub deadline_secs: u64,
    pub capacity: u16,
    pub slots: *mut u8,
    pub context: *mut c_void,
    pub read: Option<unsafe extern "C" fn(*mut c_void, u16, *mut u8, usize) -> c_int>,
    pub write: Option<unsafe extern "C" fn(*mut c_void, u16, *const u8, usize) -> c_int>,
    pub load: Option<unsafe extern "C" fn(*mut c_void, *mut u8) -> c_int>,
    pub advance: Option<unsafe extern "C" fn(*mut c_void, *const u8, *const u8) -> c_int>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Identity {
    pub device_id: [u8; 16],
    pub epoch: u32,
    pub key_set_id: [u8; 48],
}

impl From<Identity> for Keys {
    fn from(k: Identity) -> Self {
        Self {
            device_id: k.device_id,
            epoch: k.epoch,
            key_set_id: k.key_set_id,
        }
    }
}

#[repr(C)]
pub struct Sample {
    pub keys: Identity,
    pub sequence: u64,
    pub timestamp: u64,
    pub codec_id: u16,
    pub codec_version: u16,
    pub payload_len: u16,
    pub uri_len: u16,
    pub data: [u8; DATA_BYTES],
}

#[repr(C)]
pub struct Info {
    pub next_sequence: u64,
    pub count: u16,
    pub pending: *const u8,
    pub pending_len: usize,
    pub digest: [u8; 48],
}

// Only open constructs these wrappers after validating callbacks. Safe Rust
// cannot invoke callbacks through arbitrary public Config fields.
struct Backend(Config);
enum Checkpoint {
    Session(VolatileCursor),
    External(Config),
}
type Journal = BatchJournal<Backend, Checkpoint>;

#[repr(C)]
pub struct Handle {
    opaque: [MaybeUninit<u64>; 640],
}

const _: () = assert!(
    size_of::<Option<Journal>>() <= size_of::<Handle>()
        && align_of::<Option<Journal>>() <= align_of::<Handle>()
        && !core::mem::needs_drop::<Option<Journal>>()
        && CURSOR_BYTES == 84
        && SLOT_BYTES == 256
        && DATA_BYTES == 188
        && MAX_HEADER_BYTES == 160
        && MAX_EVIDENCE_BYTES == 3541
        && MAX_LEAVES == 256
);

fn io(code: c_int) -> Result<(), Error> {
    if code == 0 {
        Ok(())
    } else {
        Err(Error::Storage)
    }
}
impl Backend {
    fn read(&self, key: u16, out: &mut [u8]) -> Result<(), Error> {
        let read = self.0.read.ok_or(Error::CheckpointMismatch)?;
        io(unsafe { read(self.0.context, key, out.as_mut_ptr(), out.len()) })
    }
    fn write(&self, key: u16, bytes: &[u8]) -> Result<(), Error> {
        let write = self.0.write.ok_or(Error::Storage)?;
        io(unsafe { write(self.0.context, key, bytes.as_ptr(), bytes.len()) })
    }
}
impl BatchStorage for Backend {
    fn capacity(&self) -> usize {
        self.0.capacity.into()
    }
    fn can_reopen(&self) -> bool {
        self.0.slots.is_null()
    }
    fn read_slot(&mut self, i: u16, out: &mut [u8; SLOT_BYTES]) -> Result<(), Error> {
        if i >= self.0.capacity {
            return Err(Error::Geometry);
        }
        if self.0.slots.is_null() {
            return self.read(i, out);
        }
        unsafe {
            ptr::copy_nonoverlapping(
                self.0.slots.add(usize::from(i) * SLOT_BYTES),
                out.as_mut_ptr(),
                SLOT_BYTES,
            )
        };
        Ok(())
    }
    fn write_slot(&mut self, i: u16, slot: &[u8; SLOT_BYTES]) -> Result<(), Error> {
        if i >= self.0.capacity {
            return Err(Error::Geometry);
        }
        if self.0.slots.is_null() {
            return self.write(i, slot);
        }
        unsafe {
            ptr::copy_nonoverlapping(
                slot.as_ptr(),
                self.0.slots.add(usize::from(i) * SLOT_BYTES),
                SLOT_BYTES,
            )
        };
        Ok(())
    }
    fn read_evidence(&mut self, out: &mut [u8]) -> Result<(), Error> {
        self.read(MAX_LEAVES, out)
    }
    fn write_evidence(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.0.slots.is_null() {
            self.write(MAX_LEAVES, bytes)
        } else {
            Ok(())
        }
    }
}
impl CursorStore for Checkpoint {
    fn load(&self) -> Result<Cursor, Error> {
        match self {
            Self::Session(s) => s.load(),
            Self::External(c) => {
                let mut bytes = [0; CURSOR_BYTES];
                let load = c.load.ok_or(Error::Storage)?;
                io(unsafe { load(c.context, bytes.as_mut_ptr()) })?;
                Ok(Cursor::decode(&bytes))
            }
        }
    }
    fn advance(&mut self, previous: Cursor, next: Cursor) -> Result<(), Error> {
        match self {
            Self::Session(s) => s.advance(previous, next),
            Self::External(c) => {
                let advance = c.advance.ok_or(Error::Storage)?;
                io(unsafe {
                    advance(
                        c.context,
                        previous.encode().as_ptr(),
                        next.encode().as_ptr(),
                    )
                })
            }
        }
    }
}

fn status(result: Result<(), Error>) -> Status {
    match result {
        Ok(()) => Status::Ok,
        Err(Error::InvalidState) => Status::InvalidState,
        Err(Error::Geometry) => Status::InvalidArgument,
        Err(Error::Storage) => Status::StorageError,
        Err(Error::CheckpointMismatch | Error::Corrupt) => Status::CheckpointMismatch,
        Err(Error::ReadingTooLarge) => Status::BufferTooSmall,
        Err(Error::Protocol(e)) => super::status(e),
        // The workspace can also enable the std filesystem backend.
        #[allow(unreachable_patterns)]
        Err(_) => Status::StorageError,
    }
}

/// # Safety
/// Supply a readable 16-byte identity and a separate writable 84-byte cursor.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_journal_initial_cursor(
    device: *const [u8; 16],
    first: u64,
    out: *mut [u8; CURSOR_BYTES],
) -> Status {
    if device.is_null() || out.is_null() {
        return Status::InvalidArgument;
    }
    let Ok(cursor) = Cursor::initial(unsafe { *device }, first) else {
        return Status::InvalidArgument;
    };
    unsafe { out.write(cursor.encode()) };
    Status::Ok
}

/// # Safety
/// Provide exclusive aligned handle storage. The initialized configuration,
/// callback targets and any slot buffer must meet vertices_journal.h's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_journal_open(h: *mut Handle, config: *const Config) -> Status {
    if h.is_null() {
        return Status::InvalidArgument;
    }
    let place = h.cast::<Option<Journal>>();
    unsafe { place.write(None) };
    let Some(&c) = (unsafe { config.as_ref() }) else {
        return Status::InvalidArgument;
    };
    match (c.slots.is_null(), c.read, c.write) {
        (true, Some(_), Some(_)) | (false, None, None) => (),
        _ => return Status::InvalidArgument,
    }
    let store = match (c.first, c.load, c.advance) {
        (0, Some(_), Some(_)) => Checkpoint::External(c),
        (1.., None, None) => {
            Checkpoint::Session(VolatileCursor::new(c.device_id, c.first).unwrap())
        }
        _ => return Status::InvalidArgument,
    };
    status(
        Journal::with_storage(Backend(c), store, c.device_id, c.deadline_secs)
            .map(|j| unsafe { place.write(Some(j)) }),
    )
}

// h points to an exclusive handle initialized by open (including failed opens).
unsafe fn with(h: *mut Handle, op: impl FnOnce(&mut Journal) -> Result<(), Error>) -> Status {
    if h.is_null() {
        return Status::InvalidArgument;
    }
    match unsafe { &mut *h.cast::<Option<Journal>>() } {
        Some(j) => status(op(j)),
        None => Status::InvalidState,
    }
}

/// # Safety
/// See vertices_journal.h. Output must be disjoint from the initialized handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_journal_info(h: *mut Handle, out: *mut Info) -> Status {
    if out.is_null() {
        return Status::InvalidArgument;
    }
    unsafe {
        with(h, |j| {
            let pending = j.pending_publication()?;
            out.write(Info {
                next_sequence: j.next_sequence()?.unwrap_or(0),
                count: j.count()?,
                pending: pending.map_or(ptr::null(), |b| b.as_ptr()),
                pending_len: pending.map_or(0, <[u8]>::len),
                digest: pending.map_or([0; 48], sha384),
            });
            Ok(())
        })
    }
}

/// # Safety
/// Exclusive open handle, initialized sample and separate writable result byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_journal_append(
    h: *mut Handle,
    input: *const Sample,
    now: u64,
    flush: *mut u8,
) -> Status {
    if input.is_null() || flush.is_null() {
        return Status::InvalidArgument;
    }
    unsafe {
        with(h, |j| {
            let r = &*input;
            let split = usize::from(r.payload_len);
            let end = split + usize::from(r.uri_len);
            if end > DATA_BYTES {
                return Err(Error::ReadingTooLarge);
            }
            let (payload, uri) = r.data[..end].split_at(split);
            let leaf = Leaf::new(
                r.keys.device_id,
                r.sequence,
                r.timestamp,
                payload,
                PayloadCodec {
                    id: r.codec_id,
                    version: r.codec_version,
                },
                uri,
            )?;
            flush.write(j.append(&leaf, r.keys.into(), now, payload, uri)? as u8);
            Ok(())
        })
    }
}

/// # Safety
/// Exclusive open handle and separate writable sample storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_journal_read(
    h: *mut Handle,
    index: u16,
    out: *mut Sample,
) -> Status {
    if out.is_null() {
        return Status::InvalidArgument;
    }
    unsafe {
        with(h, |j| {
            let r = j.reading(index)?;
            let mut data = [0; DATA_BYTES];
            let split = r.payload().len();
            data[..split].copy_from_slice(r.payload());
            data[split..split + r.uri().len()].copy_from_slice(r.uri());
            out.write(Sample {
                keys: Identity {
                    device_id: r.keys.device_id,
                    epoch: r.keys.epoch,
                    key_set_id: r.keys.key_set_id,
                },
                sequence: r.leaf.sequence,
                timestamp: r.leaf.timestamp,
                codec_id: r.leaf.payload_codec.id,
                codec_version: r.leaf.payload_codec.version,
                payload_len: split as u16,
                uri_len: r.uri().len() as u16,
                data,
            });
            Ok(())
        })
    }
}

/// # Safety
/// Exclusive open handle, optional readable keys, separate 160-byte output and length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_journal_header(
    h: *mut Handle,
    now: u64,
    active: *const Identity,
    out: *mut [u8; MAX_HEADER_BYTES],
    len: *mut usize,
) -> Status {
    if out.is_null() || len.is_null() {
        return Status::InvalidArgument;
    }
    unsafe {
        len.write(0);
        with(h, |j| {
            let header = match active.as_ref() {
                None => j.flush()?,
                Some(k) => match j.poll(now, (*k).into())? {
                    Some(header) => header,
                    None => return Ok(()),
                },
            };
            out.write([0; MAX_HEADER_BYTES]);
            len.write(header.encode(&mut *out)?);
            Ok(())
        })
    }
}

/// # Safety
/// Exclusive open handle and readable, disjoint evidence bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_journal_seal(
    h: *mut Handle,
    bytes: *const u8,
    len: usize,
) -> Status {
    if bytes.is_null() || len > MAX_EVIDENCE_BYTES {
        return Status::InvalidArgument;
    }
    unsafe { with(h, |j| j.seal(slice::from_raw_parts(bytes, len))) }
}

/// # Safety
/// Exclusive open handle and readable, disjoint proof bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_journal_seal_proof(
    h: *mut Handle,
    bytes: *const u8,
    len: usize,
) -> Status {
    if bytes.is_null() || len > MAX_PROOF_BYTES {
        return Status::InvalidArgument;
    }
    unsafe {
        with(h, |j| {
            let proof = Proof::decode(slice::from_raw_parts(bytes, len), Suite::Hybrid)?;
            let mut evidence = [0; MAX_EVIDENCE_BYTES];
            let n = proof.evidence().encode(&mut evidence)?;
            j.seal(&evidence[..n])
        })
    }
}

/// # Safety
/// Exclusive open handle and readable, disjoint authenticated 48-byte digest.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vertices_journal_acknowledge(
    h: *mut Handle,
    digest: *const [u8; 48],
) -> Status {
    if digest.is_null() {
        return Status::InvalidArgument;
    }
    unsafe { with(h, |j| j.acknowledge(*digest)) }
}
