#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
//! USB recovery fixture. The device owns the journal, signing and ACK policy.
//! The bench runs an independent receiver. NOR builds keep all device state on the C6.
//! A native build uses the same protocol over stdin/stdout for CI.
use core::cell::RefCell;
use vertices_c6::{ENROLLMENT, sample, write_usb_frame};
use vertices_core::{
    PayloadCodec,
    batch::{Leaf, MAX_EVIDENCE_BYTES},
    enrollment::Enrollment,
};
use vertices_crypto::{hybrid::SigningBuffer, receipt, software::SoftwareEd25519Signer};
use vertices_crypto_portable::{PortableMlDsa65Signer, RamMode};
use vertices_storage::{
    BatchJournal, BatchStorage, CURSOR_BYTES, Cursor, CursorStore, Error, SLOT_BYTES,
};

#[cfg(target_os = "none")]
esp_bootloader_esp_idf::esp_app_desc!();

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop()
    }
}

#[cfg(target_os = "none")]
type Port = esp_hal::usb_serial_jtag::UsbSerialJtag<'static, esp_hal::Blocking>;

#[cfg(not(target_os = "none"))]
struct Port;
#[cfg(not(target_os = "none"))]
impl Port {
    fn read_byte(&mut self) -> std::io::Result<u8> {
        use std::io::Read;
        let mut b = [0];
        std::io::stdin().read_exact(&mut b)?;
        Ok(b[0])
    }
    fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        out.write_all(data)?;
        out.flush()
    }
}

fn read(port: &mut Port) -> u8 {
    #[cfg(not(target_os = "none"))]
    return port.read_byte().expect("host pipe closed");
    #[cfg(target_os = "none")]
    loop {
        if let Ok(b) = port.read_byte() {
            return b;
        }
        core::hint::spin_loop();
    }
}

struct Link(RefCell<Port>);
impl Link {
    // Wait for storage sync before allowing the journal to advance.
    fn exchange(&self, op: u8, slot: u8, body: &[u8], reply: &mut [u8]) -> Result<(), Error> {
        let mut io = self.0.borrow_mut();
        write_usb_frame(op, slot, body, |packet| io.write(packet)).map_err(|_| Error::Storage)?;
        match read(&mut io) {
            b'+' => (),
            b'!' if op == b'U' => {
                #[cfg(target_os = "none")]
                esp_hal::system::software_reset();
                #[cfg(not(target_os = "none"))]
                std::process::exit(75);
            }
            _ => return Err(Error::Storage),
        }
        for b in reply {
            *b = read(&mut io);
        }
        Ok(())
    }
}

impl BatchStorage for &Link {
    fn capacity(&self) -> usize {
        8
    }
    fn read_slot(&mut self, index: u16, out: &mut [u8; SLOT_BYTES]) -> Result<(), Error> {
        self.exchange(b'r', index as u8, &[], out)
    }
    fn write_slot(&mut self, index: u16, slot: &[u8; SLOT_BYTES]) -> Result<(), Error> {
        self.exchange(b'w', index as u8, slot, &mut [])
    }
    fn read_evidence(&mut self, out: &mut [u8]) -> Result<(), Error> {
        self.exchange(b'e', 0, &(out.len() as u16).to_be_bytes(), out)
    }
    fn write_evidence(&mut self, data: &[u8]) -> Result<(), Error> {
        self.exchange(b's', 0, data, &mut [])
    }
}
impl CursorStore for &Link {
    fn load(&self) -> Result<Cursor, Error> {
        let mut buf = [0; CURSOR_BYTES];
        self.exchange(b'c', 0, &[], &mut buf)?;
        Ok(Cursor::decode(&buf))
    }
    fn advance(&mut self, previous: Cursor, next: Cursor) -> Result<(), Error> {
        let mut buf = [0; 2 * CURSOR_BYTES];
        buf[..CURSOR_BYTES].copy_from_slice(&previous.encode());
        buf[CURSOR_BYTES..].copy_from_slice(&next.encode());
        self.exchange(b'a', 0, &buf, &mut [])
    }
}

fn random(out: &mut [u8; 32]) -> Result<(), vertices_crypto::Error> {
    #[cfg(target_os = "none")]
    esp_hal::rng::Rng::new().read(out);
    #[cfg(not(target_os = "none"))]
    {
        use std::io::Read;
        std::fs::File::open("/dev/urandom")
            .unwrap()
            .read_exact(out)
            .unwrap();
    }
    Ok(())
}

#[inline(never)]
fn collect<B: BatchStorage, C: CursorStore>(j: &mut BatchJournal<B, C>, pin: &Enrollment<'_>) {
    let keys = pin.keys();
    for i in 0..8 {
        let seq = j.next_sequence().unwrap().unwrap();
        let r = sample(seq, 1_700_000_000 + seq);
        let payload = r.payload.as_bytes();
        let uri = r.uri.as_bytes();
        let leaf = Leaf::new(
            pin.device_id,
            seq,
            r.time,
            payload,
            PayloadCodec { id: 1, version: 1 },
            uri,
        )
        .unwrap();
        j.append(&leaf, keys, i, payload, uri).unwrap();
    }
}

#[inline(never)]
fn seal<B: BatchStorage, C: CursorStore>(j: &mut BatchJournal<B, C>, pin: &Enrollment<'_>) {
    let header = j.flush().unwrap();
    let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
    let pq = PortableMlDsa65Signer::from_seed(&[0x24; 32], RamMode::Reduced, random).unwrap();
    let mut buffer = SigningBuffer::new();
    let signed = buffer.sign(&header, pin, &ed, &pq).unwrap();
    let mut out = [0; MAX_EVIDENCE_BYTES];
    let len = signed.encode(&mut out).unwrap();
    j.seal(&out[..len]).unwrap();
}

fn handshake(port: &mut Port, marker: &[u8]) -> u8 {
    loop {
        match read(port) {
            b'?' => port.write(marker).unwrap(),
            cmd @ (b'I' | b'O' | b'V') => return cmd,
            _ => (),
        }
    }
}

#[cfg(not(all(feature = "nor-delivery", target_os = "none")))]
fn run(mut port: Port) {
    let pin = Enrollment::decode(ENROLLMENT).unwrap();
    let fresh = handshake(&mut port, b"VX-READY\n") == b'I';
    let link = Link(RefCell::new(port));
    if fresh {
        let cursor = Cursor::initial(pin.device_id, 1).unwrap();
        link.exchange(b'i', 0, &cursor.encode(), &mut []).unwrap();
    }
    let mut j = BatchJournal::with_storage(&link, &link, pin.device_id, 60).unwrap();
    deliver(&link, &mut j, &pin, fresh);
}

#[cfg(all(feature = "nor-delivery", target_os = "none"))]
fn run_nor(mut port: Port, mut flash: esp_storage::FlashStorage<'_>) {
    use vertices_c6::nor;
    let pin = Enrollment::decode(ENROLLMENT).unwrap();
    let layout = nor::check_layout(&mut flash);
    let flash = RefCell::new(flash);
    let reason = esp_hal::system::reset_reason();
    let cold = reason == Some(esp_hal::rtc_cntl::SocResetReason::ChipPowerOn);
    let boot = layout.and_then(|_| nor::observe_boot(&flash, pin.device_id, cold));
    let cmd = handshake(&mut port, b"VX-NOR\n");
    let link = Link(RefCell::new(port));
    let Ok(power_on) = boot else {
        let _ = link.exchange(b'X', 0, b"partition table or boot record", &mut []);
        return;
    };
    let Ok(mut j) = nor::open(&flash, pin.device_id, cmd == b'I') else {
        let _ = link.exchange(b'X', 0, b"checkpoint or journal", &mut []);
        return;
    };
    if cmd == b'V' {
        if j.count().unwrap() == 0 && j.pending_publication().unwrap().is_none() {
            let next = j.next_sequence().unwrap().unwrap();
            link.exchange(b'Q', 0, &next.to_be_bytes(), &mut [])
                .unwrap();
        } else {
            let _ = link.exchange(b'X', 0, b"batch still pending", &mut []);
        }
        return;
    }
    if cmd == b'O' {
        let reason = reason.map_or(0, |r| r as u8);
        link.exchange(b'B', 0, &[reason, power_on as u8], &mut [])
            .unwrap();
    }
    deliver(&link, &mut j, &pin, cmd == b'I');
    esp_hal::system::software_reset();
}

fn deliver<B: BatchStorage, C: CursorStore>(
    link: &Link,
    j: &mut BatchJournal<B, C>,
    pin: &Enrollment<'_>,
    fresh: bool,
) {
    if fresh {
        collect(j, pin);
        seal(j, pin);
    } else if j.count().unwrap() != 8 || j.pending_publication().unwrap().is_none() {
        // The retry must come entirely from the sealed journal.
        let _ = link.exchange(b'X', 0, b"missing sealed batch", &mut []);
        return;
    }
    loop {
        for i in 0..j.count().unwrap() {
            let row = j.reading(i).unwrap();
            let mut buf = [0; 256];
            buf[..8].copy_from_slice(&row.leaf.sequence.to_be_bytes());
            buf[8..16].copy_from_slice(&row.leaf.timestamp.to_be_bytes());
            buf[16] = row.payload().len() as u8;
            let split = 17 + row.payload().len();
            let end = split + row.uri().len();
            buf[17..split].copy_from_slice(row.payload());
            buf[split..end].copy_from_slice(row.uri());
            link.exchange(b'D', i as u8, &buf[..end], &mut []).unwrap();
        }
        let bytes = j.pending_publication().unwrap().unwrap();
        let mut ack = [0; 64];
        link.exchange(b'U', 0, bytes, &mut ack).unwrap();
        let key = include_bytes!("../../../../tests/fixtures/receiver.ed25519");
        if let Ok(digest) = receipt::verify(key, bytes, &ack) {
            j.acknowledge(digest).unwrap();
            break;
        }
    }
    let next = j.next_sequence().unwrap().unwrap();
    link.exchange(b'N', 0, &next.to_be_bytes(), &mut [])
        .unwrap();
}

#[cfg(target_os = "none")]
#[esp_hal::main]
fn main() -> ! {
    let p =
        esp_hal::init(esp_hal::Config::default().with_cpu_clock(esp_hal::clock::CpuClock::max()));
    #[cfg(feature = "nor-delivery")]
    run_nor(
        Port::new(p.USB_DEVICE),
        esp_storage::FlashStorage::new(p.FLASH),
    );
    #[cfg(not(feature = "nor-delivery"))]
    run(Port::new(p.USB_DEVICE));
    loop {
        core::hint::spin_loop()
    }
}

#[cfg(not(target_os = "none"))]
fn main() {
    run(Port);
}
