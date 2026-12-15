#![no_std]
#![no_main]

//! Wi-Fi bring-up follows fouge/zenoh-nostd 4b29a72, examples/embassy/esp.
//! Only the radio uses an allocator. This demo intentionally has no durable cursor.
use embassy_executor::Spawner;
use embassy_net::{Runner, Stack, StackResources};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::{Duration, Instant, Ticker, Timer};
use esp_hal::{
    clock::CpuClock, interrupt::software::SoftwareInterruptControl, peripherals::USB_DEVICE,
    rng::Rng, timer::timg::TimerGroup, usb_serial_jtag::UsbSerialJtag,
};
use esp_println::println;
use esp_radio::{
    Controller,
    wifi::{ClientConfig, ModeConfig, WifiController, WifiDevice, WifiEvent, WifiStaState},
};
use static_cell::StaticCell;
use vertices_c6::{READY, sample, seal, setup};
use vertices_live_zenoh::{Config, Frame, WIDTH, WifiLink, serve_wifi};

esp_bootloader_esp_idf::esp_app_desc!();
getrandom::register_custom_getrandom!(entropy);

fn entropy(bytes: &mut [u8]) -> Result<(), getrandom::Error> {
    Rng::new().read(bytes);
    Ok(())
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    println!("VERTICES-C6 PANIC {}", info);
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
            seq += 1;
        }
        let start = Instant::now();
        let frame = seal(&rows, start.as_secs() as u32, |random| {
            Rng::new().read(random);
            Ok(())
        });
        publish(frame);
        println!(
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
            println!("VERTICES-C6 DISCONNECTED");
        } else if controller.connect_async().await.is_ok() {
            println!("VERTICES-C6 ASSOCIATED");
            continue;
        } else {
            println!("VERTICES-C6 RETRY");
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
            println!("VERTICES-C6 SESSION CLOSED");
        }
        Timer::after_millis(250).await;
    }
}

// Request settings on the native USB port after every reset. Discard partial
// or overlong lines and never log input, including on parse failure.
async fn provision(usb: USB_DEVICE<'static>) -> (ClientConfig, u64) {
    let (mut rx, _tx) = UsbSerialJtag::new(usb).split();
    let mut line = [0; 224];
    let mut name = [0; 32];
    let mut pass = [0; 63];
    loop {
        println!("{}", READY);
        let start = Instant::now();
        let mut n = 0;
        while start.elapsed() < Duration::from_secs(2) {
            let mut chunk = [0u8; 64];
            let count = rx.drain_rx_fifo(&mut chunk);
            for &byte in &chunk[..count] {
                if byte == b'\n' {
                    if let Some((epoch, ssid, password)) = setup(&line[..n], &mut name, &mut pass) {
                        let client = ClientConfig::default()
                            .with_ssid(ssid.into())
                            .with_password(password.into());
                        return (client, epoch);
                    }
                    n = 0;
                } else if n < line.len() {
                    line[n] = byte;
                    n += 1;
                }
            }
            Timer::after_millis(2).await;
        }
    }
}

#[esp_rtos::main]
async fn main(spawner: Spawner) {
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_alloc::heap_allocator!(size: 73744);
    let timer = TimerGroup::new(p.TIMG0);
    let software = SoftwareInterruptControl::new(p.SW_INTERRUPT);
    esp_rtos::start(timer.timer0, software.software_interrupt0);
    let (client, epoch) = provision(p.USB_DEVICE).await;
    let synced = Instant::now();
    println!("VERTICES-C6 CONFIGURED");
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
    spawner.must_spawn(listen(stack));
    spawner.must_spawn(acquire(epoch, synced));
    loop {
        stack.wait_config_up().await;
        if let Some(config) = stack.config_v4() {
            println!("VERTICES-C6 IP {}", config.address.address());
        }
        Timer::after_secs(5).await;
    }
}
