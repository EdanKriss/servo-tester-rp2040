//! SSD1306 OLED status display on I2C0 (SDA=GP4, SCL=GP5, addr 0x3C).
//!
//! The OLED is the primary way to discover the device's IP — no log scraping
//! required. WiFi phase transitions push an [`OledStatus`] into the
//! [`OLED_STATUS`] signal; `oled_task` watches that signal and redraws.
//!
//! All I2C errors are silently dropped: an absent or disconnected panel must
//! not bring down the rest of the firmware.

use core::fmt::Write;

use embassy_rp::i2c::{Blocking, I2c};
use embassy_rp::peripherals::I2C0;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embedded_graphics::{
    mono_font::{ascii::FONT_6X10, MonoTextStyle},
    pixelcolor::BinaryColor,
    prelude::*,
    text::{Baseline, Text},
};
use heapless::String;
use ssd1306::{
    mode::{BufferedGraphicsMode, DisplayConfig},
    prelude::{DisplayRotation, I2CInterface},
    size::DisplaySize128x64,
    I2CDisplayInterface, Ssd1306,
};

pub type I2cBus = I2c<'static, I2C0, Blocking>;
pub type Display = Ssd1306<
    I2CInterface<I2cBus>,
    DisplaySize128x64,
    BufferedGraphicsMode<DisplaySize128x64>,
>;

#[derive(Clone, Copy)]
pub enum OledStatus {
    Connecting,
    AssociatedNoIp,
    Online { ip: [u8; 4] },
    /// SSID not seen on any channel. Pico W is 2.4 GHz only — if you're
    /// using an iPhone hotspot, enable "Maximize Compatibility".
    NetworkNotFound,
    /// WPA handshake refused. Wrong passphrase (or wrong cipher / WPA3).
    AuthFailed,
    /// Association failed for some other reason — `code` is the raw cyw43
    /// SET_SSID status byte (useful for forum searches).
    JoinFailed(u8),
    Reconnecting,
}

/// Signalled by the WiFi task on every phase transition. The OLED task
/// blocks on this and redraws when a new status arrives. CriticalSection
/// mutex so the signal is safe to fire from any context.
pub static OLED_STATUS: Signal<CriticalSectionRawMutex, OledStatus> = Signal::new();

/// Initialise an SSD1306 in 128×64 buffered-graphics mode. Returns the
/// display even if `init()` failed — a later `flush()` will simply error
/// silently. Mirrors the silent-failure pattern from the reference project
/// at `/Users/edan/Desktop/raspberry-pi-pico/pico-project/src/board.rs`.
pub fn init_display(i2c: I2cBus) -> Display {
    let interface = I2CDisplayInterface::new(i2c);
    let mut display = Ssd1306::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    // ssd1306's blocking variant (no "async" feature) exposes sync init/flush.
    // We swallow errors so a missing/unresponsive panel doesn't brick boot.
    let _ = display.init();
    let _ = display.flush();
    display
}

#[embassy_executor::task]
pub async fn oled_task(mut display: Display, ssid: &'static str, pin_label: &'static str) {
    // Draw the initial "Connecting..." frame before waiting for any signal,
    // so the user sees something the instant the firmware boots.
    render(&mut display, &OledStatus::Connecting, ssid, pin_label);
    loop {
        let status = OLED_STATUS.wait().await;
        render(&mut display, &status, ssid, pin_label);
    }
}

fn render(display: &mut Display, status: &OledStatus, ssid: &str, pin_label: &str) {
    display.clear_buffer();

    let style = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    // 128 / 6 = 21 cols, 64 / 10 = 6 rows. We use 4: title, wifi, ip, pin.
    let title = "Servo Tester";
    let wifi_line: String<32> = wifi_line(status, ssid);
    let ip_line: String<32> = ip_line(status);
    let mut pin: String<32> = String::new();
    let _ = write!(pin, "Pin: {}", pin_label);

    let _ = Text::with_baseline(title, Point::new(0, 0), style, Baseline::Top).draw(display);
    let _ = Text::with_baseline(&wifi_line, Point::new(0, 14), style, Baseline::Top).draw(display);
    let _ = Text::with_baseline(&ip_line, Point::new(0, 28), style, Baseline::Top).draw(display);
    let _ = Text::with_baseline(&pin, Point::new(0, 42), style, Baseline::Top).draw(display);

    let _ = display.flush();
}

fn wifi_line(status: &OledStatus, ssid: &str) -> String<32> {
    let mut s: String<32> = String::new();
    match status {
        OledStatus::Connecting => { let _ = write!(s, "WiFi: connecting..."); }
        OledStatus::Reconnecting => { let _ = write!(s, "WiFi: reconnecting"); }
        OledStatus::NetworkNotFound => { let _ = write!(s, "WiFi: not found"); }
        OledStatus::AuthFailed => { let _ = write!(s, "WiFi: bad password"); }
        OledStatus::JoinFailed(code) => { let _ = write!(s, "WiFi: join err {}", code); }
        OledStatus::AssociatedNoIp | OledStatus::Online { .. } => {
            let _ = write!(s, "WiFi: ");
            // Truncate the SSID if it would push us past the line width.
            let max_ssid = 32 - "WiFi: ".len();
            let ssid_trunc = &ssid[..ssid.len().min(max_ssid)];
            let _ = s.push_str(ssid_trunc);
        }
    }
    s
}

fn ip_line(status: &OledStatus) -> String<32> {
    let mut s: String<32> = String::new();
    match status {
        OledStatus::Online { ip } => {
            let _ = write!(s, "IP: {}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
        }
        OledStatus::AssociatedNoIp => { let _ = write!(s, "IP: waiting..."); }
        OledStatus::NetworkNotFound => { let _ = write!(s, "5GHz? hidden?"); }
        OledStatus::AuthFailed => { let _ = write!(s, "Check WiFi creds"); }
        OledStatus::JoinFailed(_) => { let _ = write!(s, "Retrying..."); }
        OledStatus::Connecting | OledStatus::Reconnecting => { let _ = write!(s, "IP: ---"); }
    }
    s
}
