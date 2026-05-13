#![no_std]
#![no_main]

use embassy_executor::Spawner;
use embassy_rp::i2c::{Config as I2cConfig, I2c};
use embassy_rp::pwm::Pwm;
use embassy_sync::mutex::Mutex;
use static_cell::StaticCell;

use panic_halt as _;

mod oled;
mod servo;
mod web;
mod wifi;

// WiFi credentials are baked into the binary at build time:
//   WIFI_SSID="..." WIFI_PASSWORD="..." cargo run --release
const WIFI_SSID: &str = env!("WIFI_SSID");
const WIFI_PASSWORD: &str = env!("WIFI_PASSWORD");

// To move the servo to a different pin, update BOTH the pin AND the PWM
// slice/channel below — they're tied by the RP2040 hardware. The current
// defaults map GPIO22 to PWM slice 3, channel A.
//
//   pin | slice | ch        pin | slice | ch
//   ----+-------+----       ----+-------+----
//    0  |   0   | A          16 |   0   | A
//    1  |   0   | B          17 |   0   | B
//    2  |   1   | A          18 |   1   | A
//    3  |   1   | B          19 |   1   | B
//    4  |   2   | A          20 |   2   | A
//    5  |   2   | B          21 |   2   | B
//    6  |   3   | A          22 |   3   | A   <-- default
//    7  |   3   | B          23 |   3   | B   (CYW43 PWR — do not use)
//    8..15 follow the same pattern on slices 4-7.

static SHARED_STATE: StaticCell<web::SharedState> = StaticCell::new();

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_rp::init(Default::default());

    // ---- Servo PWM ------------------------------------------------------
    let pwm = Pwm::new_output_a(p.PWM_SLICE3, p.PIN_22, servo::pwm_config(0));
    let servo_ctl = servo::ServoController::new(pwm);
    let servo_state = web::ServoState::new(servo_ctl);
    let shared_state: &'static web::SharedState = SHARED_STATE.init(Mutex::new(servo_state));

    // ---- OLED (I2C0, SDA=GP4, SCL=GP5, addr 0x3C, 400 kHz) --------------
    let mut i2c_cfg = I2cConfig::default();
    i2c_cfg.frequency = 400_000;
    let i2c = I2c::new_blocking(p.I2C0, p.PIN_5, p.PIN_4, i2c_cfg);
    let display = oled::init_display(i2c);
    spawner.spawn(oled::oled_task(display, WIFI_SSID, "GPIO22").unwrap());

    // ---- WiFi + DHCP (publishes status to the OLED as it progresses) ----
    let (stack, _control) = wifi::setup(
        spawner,
        wifi::WifiResources {
            pio0: p.PIO0,
            pwr: p.PIN_23,
            cs: p.PIN_25,
            dio: p.PIN_24,
            clk: p.PIN_29,
            dma: p.DMA_CH0,
        },
        WIFI_SSID,
        WIFI_PASSWORD,
    )
    .await;

    // ---- Web server -----------------------------------------------------
    spawner.spawn(web::web_task(stack, shared_state).unwrap());
}
