# AmideOS (`amide-esp-os`)

[![CI](https://img.shields.io/badge/CI-60%20FPS%20Gate-34D399?style=flat-square)](.github/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/Rust-no__std%20%2F%20Zero--Alloc-4F8BFF?style=flat-square)](#architecture)
[![Target](https://img.shields.io/badge/Target-ESP32--S3%20%2F%20Multi--Board-F59E0B?style=flat-square)](#supported--planned-hardware)
[![License: MIT](https://img.shields.io/badge/License-MIT-A78BFA?style=flat-square)](LICENSE)

**AmideOS** (`amide-esp-os`) is a portable, zero-allocation `#![no_std]` **60 FPS** operating system written from scratch in Rust for **ESP32-family smart displays, wearables, and embedded touch devices**.

Engineered against hardware-accurate cycle and bus constraints via [`espsim`](https://github.com/nylonW/espsim), AmideOS runs the exact same `#![no_std]` Rust codebase in a deterministic cycle-metered WebAssembly simulator VM and on real ESP32 hardware — with **0 `f64` soft-float cycles**, **0 tearing events**, and **locked 60 FPS** rendering even with Wi-Fi active.

---

## Screenshots (Captured at 60 FPS on Virtual 466×466 AMOLED)

| Watchface | Honeycomb Launcher | Settings |
| :---: | :---: | :---: |
| ![Watchface](docs/screenshots/01_watchface_analog.png) | ![Honeycomb](docs/screenshots/02_apple_watch_honeycomb.png) | ![Settings](docs/screenshots/03_settings_app.png) |

| Stopwatch & Timer | Activity & Pedometer | 2D Spirit Level |
| :---: | :---: | :---: |
| ![Timer](docs/screenshots/04_timer_stopwatch.png) | ![Activity](docs/screenshots/05_activity_rings.png) | ![Level](docs/screenshots/06_spirit_level.png) |

| Marble Labyrinth | Wi-Fi Manager | Circular QWERTY Keyboard |
| :---: | :---: | :---: |
| ![Labyrinth](docs/screenshots/07_marble_labyrinth.png) | ![Wi-Fi](docs/screenshots/08_wifi_manager.png) | ![Keyboard](docs/screenshots/09_wifi_keyboard.png) |

---

## Highlights

- **Zero-Allocation 60 FPS Strip Compositor (`src/gfx/`)**
  - Double-buffered Internal SRAM ping-pong strip DMA (`2 × 466 × 32 × 2 = 59.6 KB`), overlapping CPU rasterization with 80 MHz QSPI transfers.
  - Analytical scanline-clipped anti-aliased circles, rings, arcs, capsules, and geometric digits with `fill_hline` solid interiors — pure integer + hardware `f32` math (**zero `f64`**).
- **Micro-Kernel & Hardware Services (`src/kernel/`)**
  - Continuous 2D capacitive touch drag/flick/swipe recognizer + hardware button routing (`BOOT` / `PWR` low-power dim).
  - Throttled 2 Hz RTC/PMIC polling (protecting the 400 kHz I2C budget) paired with 60 Hz smoothed 3D IMU tilt and background pedometer step detection.
- **Built-in Application Suite (`src/apps/`)**
  - **Watchface**: Hybrid Analog + Minimal Digital 60 Hz continuous sweep faces on true `#000000` AMOLED.
  - **Honeycomb Launcher**: 19-slot spherical fisheye app grid with 2D panning, flick inertia, and elastic spring-back.
  - **Wi-Fi Manager + QWERTY Touch Keyboard**: 2.4 GHz AP scanning, custom SSID/WPA2 entry on a circular watch keyboard, saved networks, and non-blocking HTTP/HTTPS connectivity test (bridged to host internet in `espsim`).
  - **Stopwatch & Countdown Timer**: Microsecond `SYSTIMER` precision (runs in background), laps, and Pomodoro/quick presets.
  - **Activity & Pedometer**: Triple concentric rings (Steps / Kcal / Active Min) driven by the 60 Hz IMU step detector.
  - **2D Spirit Level**: Real-time bubble inclinometer with pitch/roll readout and surface calibration (`ZERO`).
  - **Marble Labyrinth**: 3 handcrafted circular maze levels controlled by tilting the device (120 Hz 2-substep collision solver).

---

## Architecture

```text
amide-esp-os/
├── .cargo/config.toml         # Enforces ESP32-S3 512 KB Internal SRAM limit on wasm32
├── .github/workflows/ci.yml   # rustfmt, clippy, wasm32 build & 260-frame 60 FPS gate
├── scenarios/watch_60fps.json # Automated end-to-end UI + Wi-Fi + IMU 60 FPS benchmark
├── docs/screenshots/          # Verified 466×466 circular AMOLED renders
└── src/
    ├── lib.rs                 # #![no_std] entry & BoardHal integration (AmideKernel)
    ├── kernel/                # Scheduler, touch gesture engine, throttled HW services
    ├── gfx/                   # Ping-pong strip compositor, LUT math, AA vector primitives, fonts
    └── apps/                  # Router + Watchface, Launcher, Settings, Wi-Fi, Timer, Activity, Level, Labyrinth
```

---

## Supported & Planned Hardware

AmideOS talks strictly to a portable `#![no_std]` Hardware Abstraction Layer (`BoardHal`), making it straightforward to bring up new ESP32 boards without rewriting the OS or apps:

- **Supported now**: **Waveshare ESP32-S3-Touch-AMOLED-1.75C** (466×466 round CO5300 AMOLED, CST9217 touch, QMI8658 6-axis IMU, AXP2101 PMIC, PCF85063 RTC, Wi-Fi/BLE).
- **Planned targets**: Additional ESP32-S3 / ESP32-P4 rectangular & round displays, handhelds, and smart home wall panels via board-specific HAL adapters.

---

## Quick Start (Simulator)

### Prerequisites
- Rust stable toolchain + `wasm32-unknown-unknown` target:
  ```bash
  rustup target add wasm32-unknown-unknown
  ```
- Install [`espsim`](https://github.com/nylonW/espsim) (prebuilt binaries in [GitHub Releases](https://github.com/nylonW/espsim/releases), or build from source):
  ```bash
  git clone https://github.com/nylonW/espsim.git
  cd espsim && cargo install --path crates/espsim
  ```

### Build & Run Interactive GUI
On Windows, double-click `run.bat`, or run from `amide-esp-os/`:
```bash
cargo build --target wasm32-unknown-unknown --profile release-guest
espsim gui --wasm target/wasm32-unknown-unknown/release-guest/amide_esp_os.wasm
```

### Run on Android (Real Accelerometer, Gyroscope & Touch)
Test AmideOS (Spirit Level, Marble Labyrinth, Pedometer, Wi-Fi HTTP bridge, Watchface) on a real Android phone using `espsim`'s native Android runner:
```bash
cargo build --target wasm32-unknown-unknown --profile release-guest
../espemulator/scripts/run-android.sh --wasm "$PWD/target/wasm32-unknown-unknown/release-guest/amide_esp_os.wasm"
```
For fast iteration after editing AmideOS, pass `--hot-reload` to push the updated `.wasm` without rebuilding the APK.

### Run Deterministic 60 FPS Verification Suite
```bash
espsim run \
  --wasm target/wasm32-unknown-unknown/release-guest/amide_esp_os.wasm \
  --frames 260 \
  --scenario scenarios/watch_60fps.json \
  --screenshot-dir out/screenshots \
  --report out/perf_report.json \
  --assert-min-fps 58.0 \
  --assert-max-tears 0
```

### Flashing Real Hardware (`.elf` / `.bin`)
Because AmideOS depends only on `waveshare-175c-hal::BoardHal`, see the [`espsim` Hardware Flashing Guide](https://github.com/nylonW/espsim/blob/main/docs/FLASHING_HARDWARE.md) to wire `WaveshareHardwareBoard` and flash directly via `espflash`.

---

## License

MIT — see [LICENSE](LICENSE).
