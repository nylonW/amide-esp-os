# AGENTS.md — Developing **AmideOS** (`amide-esp-os`)

**AmideOS** (`amide-esp-os`) is a universal, zero-allocation `#![no_std]` 60 FPS operating system written from scratch in Rust for **ESP32-family smart displays and embedded devices**, starting with the **Waveshare ESP32-S3-Touch-AMOLED-1.75C** (ESP32-S3R8 240 MHz, 512 KB Internal SRAM, 8 MB Octal PSRAM, CO5300 466×466 circular AMOLED).

## Architecture
- `src/kernel/` — Micro-kernel scheduler (`mod.rs`), capacitive touch & button gesture recognizer (`input.rs`), throttled 2 Hz RTC/PMIC + 60 Hz IMU & background pedometer services (`services.rs`).
- `src/gfx/` — Zero-allocation 60 FPS ping-pong strip compositor (`mod.rs`), fixed-point sin/cos LUT (`math.rs`), solid-span anti-aliased RGB565 vector primitives (`draw.rs`), geometric & 5×7 UI fonts (`font.rs`).
- `src/apps/` — Navigation router (`mod.rs`) and built-in apps:
  - `watchface.rs` — Hybrid Analog & Minimal Digital 60 Hz AMOLED faces
  - `launcher.rs` — 19-slot spherical fisheye Honeycomb Launcher with inertia
  - `settings.rs` — Live Brightness, Face, Wi-Fi, and BLE controls
  - `wifi.rs` — 2.4 GHz Wi-Fi scanner, 466×466 circular QWERTY touch keyboard, and non-blocking HTTP connectivity test
  - `timer.rs` — Microsecond-accurate Stopwatch (with laps) & Countdown Timer (with presets)
  - `activity.rs` — Triple concentric Activity Rings & live QMI8658 IMU step tracker
  - `level.rs` — Precision 60 Hz 2D Spirit Level with surface tare (`ZERO`)
  - `labyrinth.rs` — 3-level tilt-controlled circular Marble Labyrinth

## Performance Invariants (ESP32-S3R8)
- **Zero `f64`** (`f64_softfloat_cycles == 0`) — ESP32-S3 has hardware `f32` FPU only.
- **Zero heap allocations** (`#![no_std]`, no `alloc`), staying well inside the **512 KB Internal SRAM** cap even with Wi-Fi (+72 KB) and BLE (+42 KB) enabled.
- **Locked 60 FPS / 0 Tearing** (`avg_fps >= 58.0`, `tearing_events == 0`) on 80 MHz QSPI with ping-pong Internal SRAM strip DMA.

## Closed-Loop Build & 60 FPS Verification Workflow
1. Format, lint, and build the `#![no_std]` guest:
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --target wasm32-unknown-unknown --all-targets -- -D warnings
   cargo build --target wasm32-unknown-unknown --profile release-guest
   ```
2. Verify deterministically using `espsim`:
   ```powershell
   ..\espemulator\target\release\espsim.exe run `
     --wasm target\wasm32-unknown-unknown\release-guest\amide_esp_os.wasm `
     --frames 260 `
     --scenario scenarios\watch_60fps.json `
     --screenshot-dir out\screenshots `
     --report out\perf_report.json `
     --assert-min-fps 58.0 `
     --assert-max-tears 0
   ```
3. Inspect `out/perf_report.json` (`f64_softfloat_cycles == 0`, `tearing_events == 0`, `avg_fps >= 58.0`, `sram_oom_faults == 0`) and visually check `out/screenshots/*.png`.
