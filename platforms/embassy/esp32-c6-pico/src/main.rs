#![no_std]
#![no_main]

//! Wi-Fi bring-up follows fouge/zenoh-nostd 4b29a72, examples/embassy/esp.
//! Only the radio uses an allocator. This demo intentionally has no durable cursor.
use core::{cell::Cell, fmt::Write};
use embassy_executor::Spawner;
use embassy_net::{Runner, Stack, StackResources};
use embassy_sync::{
    blocking_mutex::{Mutex, raw::CriticalSectionRawMutex},
    channel::Channel,
};
use embassy_time::{Duration, Instant, Ticker, Timer};
use esp_hal::{
    Blocking,
    clock::CpuClock,
    interrupt::software::SoftwareInterruptControl,
    peripherals::USB_DEVICE,
    rng::Rng,
    timer::timg::TimerGroup,
    uart::{self, UartTx},
    usb_serial_jtag::UsbSerialJtag,
};

use esp_radio::{
    Controller,
    wifi::{ClientConfig, ModeConfig, WifiController, WifiDevice, WifiEvent, WifiStaState},
};
use static_cell::StaticCell;
use vertices_c6::{clock, sample, seal};
use vertices_live_zenoh::{Config, Frame, WIDTH, WifiLink, serve_wifi};

esp_bootloader_esp_idf::esp_app_desc!();
getrandom::register_custom_getrandom!(entropy);

static UART: Mutex<CriticalSectionRawMutex, Cell<Option<UartTx<'static, Blocking>>>> =
    Mutex::new(Cell::new(None));

fn log(args: core::fmt::Arguments<'_>) {
    esp_println::println!("{}", args);
    // Keep interrupts enabled during the blocking UART write.
    if let Some(mut tx) = UART.lock(Cell::take) {
        let _ = writeln!(tx, "{args}\r");
        UART.lock(|slot| slot.set(Some(tx)));
    }
}

macro_rules! log {
    ($($arg:tt)*) => { log(format_args!($($arg)*)) };
}

fn entropy(bytes: &mut [u8]) -> Result<(), getrandom::Error> {
    Rng::new().read(bytes);
    Ok(())
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    log!("VERTICES-C6 PANIC {}", info);
    loop {
        core::hint::spin_loop();
    }
}

// A slow viewer must never block acquisition. Prefer the newest frames.
static FRAMES: Channel<CriticalSectionRawMutex, Frame, 2> = Channel::new();

fn publish(frame: Frame) {
    if FRAMES.is_full() {
        let _ = FRAMES.try_receive();
    }
    let _ = FRAMES.try_send(frame);
}

#[embassy_executor::task]
async fn acquire(epoch: u64, synced: Instant) {
    let mut ticks = Ticker::every(Duration::from_secs(1));
    let mut seq = 1;
    loop {
        let mut rows = [sample(seq, epoch); WIDTH];
        for row in &mut rows {
            ticks.next().await;
            let now = Instant::now();
            *row = sample(seq, epoch + (now - synced).as_secs());
            publish(Frame::encode(now.as_secs() as u32, core::slice::from_ref(row), &[]).unwrap());
            log!("VERTICES-C6 READING #{} {} C", seq, row.payload);
            seq += 1;
        }
        let start = Instant::now();
        let frame = seal(&rows, start.as_secs() as u32, |random| {
            Rng::new().read(random);
            Ok(())
        });
        publish(frame);
        log!(
            "VERTICES-C6 SEALED {}-{} {}ms free_heap={}",
            seq - WIDTH as u64,
            seq - 1,
            start.elapsed().as_millis(),
            esp_alloc::HEAP.free()
        );
    }
}

#[embassy_executor::task]
async fn network(mut runner: Runner<'static, WifiDevice<'static>>) {
    runner.run().await
}

#[embassy_executor::task]
async fn connect(mut controller: WifiController<'static>, client: ClientConfig) {
    controller
        .set_config(&ModeConfig::Client(client))
        .expect("Wi-Fi configuration");
    controller.start_async().await.expect("Wi-Fi startup");
    loop {
        if matches!(esp_radio::wifi::sta_state(), WifiStaState::Connected) {
            controller.wait_for_event(WifiEvent::StaDisconnected).await;
            log!("VERTICES-C6 DISCONNECTED");
        } else if controller.connect_async().await.is_ok() {
            log!("VERTICES-C6 ASSOCIATED");
            continue;
        } else {
            log!("VERTICES-C6 RETRY");
        }
        Timer::after_secs(3).await;
    }
}

#[embassy_executor::task]
async fn listen(stack: Stack<'static>) {
    static CONFIG: StaticCell<Config<WifiLink<'static>>> = StaticCell::new();
    let config = CONFIG.init_with(|| Config(WifiLink::new(stack).into()));
    loop {
        stack.wait_config_up().await;
        if serve_wifi(config, FRAMES.receiver().into()).await.is_err() {
            log!("VERTICES-C6 SESSION CLOSED");
        }
        Timer::after_millis(250).await;
    }
}

async fn sync_clock(usb: USB_DEVICE<'static>) -> u64 {
    let (mut rx, _tx) = UsbSerialJtag::new(usb).split();
    let mut line = [0; 32];
    loop {
        log!("VERTICES-C6 CLOCK");
        let start = Instant::now();
        let mut n = 0;
        while start.elapsed() < Duration::from_secs(2) {
            let mut chunk = [0u8; 64];
            let count = rx.drain_rx_fifo(&mut chunk);
            for &byte in &chunk[..count] {
                if byte == b'\n' {
                    if let Some(epoch) = line.get(..n).and_then(clock) {
                        return epoch;
                    }
                    n = 0;
                } else if n < line.len() {
                    line[n] = byte;
                    n += 1;
                } else {
                    n = line.len() + 1;
                }
            }
            Timer::after_millis(2).await;
        }
    }
}

#[esp_rtos::main]
async fn main(spawner: Spawner) {
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    let tx = UartTx::new(p.UART0, uart::Config::default())
        .unwrap()
        .with_tx(p.GPIO16);
    UART.lock(|slot| slot.set(Some(tx)));
    log!("VERTICES-C6 BOOT");
    esp_alloc::heap_allocator!(size: 73744);
    let timer = TimerGroup::new(p.TIMG0);
    let software = SoftwareInterruptControl::new(p.SW_INTERRUPT);
    esp_rtos::start(timer.timer0, software.software_interrupt0);
    let client = ClientConfig::default()
        .with_ssid(include_str!(concat!(env!("OUT_DIR"), "/ssid")).into())
        .with_password(include_str!(concat!(env!("OUT_DIR"), "/password")).into());
    static RADIO: StaticCell<Controller<'static>> = StaticCell::new();
    let radio = RADIO.init(esp_radio::init().expect("radio startup"));
    let (controller, interfaces) =
        esp_radio::wifi::new(radio, p.WIFI, Default::default()).expect("Wi-Fi startup");
    static RESOURCES: StaticCell<StackResources<4>> = StaticCell::new();
    let rng = Rng::new();
    let seed = u64::from(rng.random()) | (u64::from(rng.random()) << 32);
    let (stack, runner) = embassy_net::new(
        interfaces.sta,
        embassy_net::Config::dhcpv4(Default::default()),
        RESOURCES.init_with(StackResources::new),
        seed,
    );
    spawner.must_spawn(network(runner));
    spawner.must_spawn(connect(controller, client));
    let epoch = sync_clock(p.USB_DEVICE).await;
    let synced = Instant::now();
    log!("VERTICES-C6 CLOCK SYNCED");
    spawner.must_spawn(listen(stack));
    spawner.must_spawn(acquire(epoch, synced));
    loop {
        stack.wait_config_up().await;
        if let Some(config) = stack.config_v4() {
            log!("VERTICES-C6 IP {}", config.address.address());
        }
        Timer::after_secs(5).await;
    }
}
