//! WiFi bring-up for the Pico W: cyw43 driver on PIO0, embassy-net TCP/IP
//! stack on top, DHCPv4 for an IPv4 lease. Phase transitions are pushed
//! into [`crate::oled::OLED_STATUS`] so the user sees status on the OLED.

use cyw43_pio::{PioSpi, DEFAULT_CLOCK_DIVIDER};
use embassy_executor::Spawner;
use embassy_net::{Config as NetConfig, Stack, StackResources};
use embassy_rp::bind_interrupts;
use embassy_rp::dma::Channel;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::peripherals::{DMA_CH0, PIN_23, PIN_24, PIN_25, PIN_29, PIO0};
use embassy_rp::pio::Pio;
use embassy_rp::Peri;
use embassy_time::{Duration, Timer};
use static_cell::StaticCell;

use crate::oled::{OledStatus, OLED_STATUS};

bind_interrupts!(pub struct Irqs {
    PIO0_IRQ_0 => embassy_rp::pio::InterruptHandler<PIO0>;
    DMA_IRQ_0  => embassy_rp::dma::InterruptHandler<DMA_CH0>;
});

// Pico W (RP2040 + CYW43439): wifi firmware + NVRAM tuned for the RP2040
// reference board + CLM (regulatory/country data). The firmware and NVRAM
// must be 4-byte-aligned; cyw43's aligned_bytes! macro arranges that.
const CLM: &[u8] = include_bytes!("../cyw43-firmware/43439A0_clm.bin");

static CYW43_STATE: StaticCell<cyw43::State> = StaticCell::new();
static STACK_RES: StaticCell<StackResources<4>> = StaticCell::new();

type CywRunner = cyw43::Runner<
    'static,
    cyw43::SpiBus<Output<'static>, PioSpi<'static, PIO0, 0>>,
>;

#[embassy_executor::task]
async fn cyw43_task(runner: CywRunner) -> ! {
    runner.run().await
}

#[embassy_executor::task]
async fn net_task(mut runner: embassy_net::Runner<'static, cyw43::NetDriver<'static>>) -> ! {
    runner.run().await
}

pub struct WifiResources {
    pub pio0: Peri<'static, PIO0>,
    pub pwr: Peri<'static, PIN_23>,
    pub cs: Peri<'static, PIN_25>,
    pub dio: Peri<'static, PIN_24>,
    pub clk: Peri<'static, PIN_29>,
    pub dma: Peri<'static, DMA_CH0>,
}

/// Bring up the CYW43 chip, join the configured network, and wait until a
/// DHCPv4 lease arrives. Returns the live network stack + a Control handle
/// that can be used later (e.g. to toggle the on-board LED).
pub async fn setup(
    spawner: Spawner,
    res: WifiResources,
    ssid: &'static str,
    password: &'static str,
) -> (Stack<'static>, cyw43::Control<'static>) {
    OLED_STATUS.signal(OledStatus::Connecting);

    let pwr = Output::new(res.pwr, Level::Low);
    let cs = Output::new(res.cs, Level::High);

    let mut pio = Pio::new(res.pio0, Irqs);
    let dma = Channel::new(res.dma, Irqs);
    let spi = PioSpi::new(
        &mut pio.common,
        pio.sm0,
        DEFAULT_CLOCK_DIVIDER,
        pio.irq0,
        cs,
        res.dio,
        res.clk,
        dma,
    );

    let fw = cyw43::aligned_bytes!("../cyw43-firmware/43439A0.bin");
    let nvram = cyw43::aligned_bytes!("../cyw43-firmware/nvram_rp2040.bin");

    let state = CYW43_STATE.init(cyw43::State::new());
    let (net_device, mut control, runner) = cyw43::new(state, pwr, spi, fw, nvram).await;
    spawner.spawn(cyw43_task(runner).unwrap());

    control.init(CLM).await;
    // `None` keeps the radio always-on so incoming TCP SYNs aren't dropped
    // between beacon intervals. We're tethered to the Pico's USB / 5V rail
    // so battery isn't a concern.
    control
        .set_power_management(cyw43::PowerManagementMode::None)
        .await;

    // Retry the join indefinitely; on each failure we publish the *specific*
    // error to the OLED so the user can tell credentials from a 5 GHz
    // hotspot etc.
    loop {
        match control
            .join(ssid, cyw43::JoinOptions::new(password.as_bytes()))
            .await
        {
            Ok(_) => break,
            Err(cyw43::JoinError::NetworkNotFound) => {
                OLED_STATUS.signal(OledStatus::NetworkNotFound);
            }
            Err(cyw43::JoinError::AuthenticationFailure) => {
                OLED_STATUS.signal(OledStatus::AuthFailed);
            }
            Err(cyw43::JoinError::JoinFailure(code)) => {
                OLED_STATUS.signal(OledStatus::JoinFailed(code));
            }
        }
        Timer::after(Duration::from_secs(5)).await;
        OLED_STATUS.signal(OledStatus::Reconnecting);
    }

    OLED_STATUS.signal(OledStatus::AssociatedNoIp);

    // Seed smoltcp's RNG with something not-quite-constant. For a LAN tool
    // this is plenty — we just need a reasonably unique transport ISN.
    let seed = mix_seed(embassy_time::Instant::now().as_ticks());

    let resources = STACK_RES.init(StackResources::<4>::new());
    let (stack, net_runner) =
        embassy_net::new(net_device, NetConfig::dhcpv4(Default::default()), resources, seed);
    spawner.spawn(net_task(net_runner).unwrap());

    // Block until DHCP gives us an address, then publish it to the OLED.
    stack.wait_config_up().await;
    if let Some(cfg) = stack.config_v4() {
        let ip = cfg.address.address().octets();
        OLED_STATUS.signal(OledStatus::Online { ip });
    }

    (stack, control)
}

fn mix_seed(x: u64) -> u64 {
    // Splitmix64 — deterministic but well-distributed.
    let mut z = x.wrapping_add(0x9E3779B97F4A7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}
