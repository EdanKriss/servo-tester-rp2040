# RP2040 Servo Tester

Web-controlled servo testing firmware for the **Raspberry Pi Pico W**, written in Rust on the [embassy](https://embassy.dev/) async framework.

- Pick a servo model from a dropdown — the UI shows the pulse-width / frequency it's actually generating.
- 50 Hz hardware PWM on **GPIO22** by default (build-time configurable).
- Status (and the assigned IP) shown on a **128×64 SSD1306 OLED** at **I2C0, SDA=GP4, SCL=GP5, address 0x3C**, so you never have to read a log to find the device.

- Compatible with the PicoBricks development kit, which includes the SSD1306 OLED already connected on GPIO 4/5.

## Hardware

| Pin | Function |
|---|---|
| **GPIO22** | Servo signal (PWM3A by default — change `SERVO_GPIO` in `src/main.rs` and the matching PWM slice if you move it) |
| **GPIO4**  | OLED SDA (I2C0) |
| **GPIO5**  | OLED SCL (I2C0) |
| 5 V / GND  | Servo power (**do not** power a servo from the Pico's 3V3 — use the VBUS pin or an external 5 V supply, with a common ground) |
| GP23/24/25/29 | CYW43 WiFi chip — already wired on the Pico W |

## Build & flash

This project depends on `cyw43-firmware/43439A0.bin` and `cyw43-firmware/43439A0_clm.bin` from the upstream embassy repo. Fetch them once:

```sh
curl -L -o cyw43-firmware/43439A0.bin     https://raw.githubusercontent.com/embassy-rs/embassy/main/cyw43-firmware/43439A0.bin
curl -L -o cyw43-firmware/43439A0_clm.bin https://raw.githubusercontent.com/embassy-rs/embassy/main/cyw43-firmware/43439A0_clm.bin
```

Then build with your WiFi credentials supplied at compile time:

```sh
rustup target add thumbv6m-none-eabi
cargo install elf2uf2-rs    # one-time, for flashing via BOOTSEL

WIFI_SSID="your-network" WIFI_PASSWORD="your-password" cargo build --release
```

Flash by holding `BOOTSEL` while plugging in the Pico W, then:

```sh
WIFI_SSID="your-network" WIFI_PASSWORD="your-password" cargo run --release
```

(`elf2uf2-rs -d` will detect the RPI-RP2 mass-storage device and copy the UF2 automatically.)

## Using it

1. On boot the OLED shows `Servo Tester / WiFi: connecting...`.
2. Once associated and a DHCP lease arrives, the OLED shows the IP, e.g. `IP: 192.168.1.42`.
3. Open `http://<that-ip>/` in any browser on the same LAN.
4. Pick a servo from the dropdown; drag the slider. The pulse-width readout shows exactly what the firmware is outputting.
5. **Detach** stops driving the PWM (pin idles low) so you can move the servo by hand. Any further slider movement re-engages it.

## Project layout

```
src/
├── main.rs    embassy entry, peripheral init, task spawn
├── servo.rs   servo-model catalog + PWM controller (50 Hz, 1 µs per tick)
├── oled.rs    SSD1306 status display + signal-driven task
├── wifi.rs    cyw43 init, WPA2 join, DHCP, OLED status updates
├── web.rs     picoserve routes + JSON state
└── index.html embedded single-page UI
```

## Notes

- The servo pin is build-time configurable because embassy-rp's PWM API is typed by pin. Change `SERVO_GPIO_*` constants in `src/main.rs` if you need a different pin (and update the PWM slice + channel accordingly).
- OLED I2C errors are silently dropped — if you unplug the display the rest of the firmware keeps working and the web UI is unaffected.
- WiFi credentials are baked into the binary at build time via `env!()`. Change them by rebuilding.
