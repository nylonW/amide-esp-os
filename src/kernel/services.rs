//! Throttled hardware services: 1–2 Hz RTC/PMIC polling (protects 400 kHz I2C budget),
//! 60 Hz smoothed 3D IMU vector, and smooth sub-second 60 FPS wall clock.

use waveshare_175c_hal::types::{
    BleState, ImuSample, PmicStatus, RtcDateTime, WifiState, WifiStatus,
};
use waveshare_175c_hal::BoardHal;

pub struct SystemServices {
    pub rtc: RtcDateTime,
    pub pmic: PmicStatus,
    pub imu_raw: ImuSample,
    /// Low-pass filtered 3D gravity tilt in `[-1.0, 1.0]` for silky 60 FPS UI motion.
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub wifi_on: bool,
    pub wifi_status: WifiStatus,
    pub ble_on: bool,

    /// Sub-second millisecond phase (`0..999`) for buttery 60 Hz continuous second-hand sweep.
    pub subsec_ms: u16,
    /// Monotonic frame counter since cold boot.
    pub frame_count: u32,
    /// Smoothed FPS × 10 (e.g. `600` = 60.0 FPS).
    pub fps_x10: u16,
    /// Latest monotonic ESP32-S3 SYSTIMER timestamp in microseconds.
    pub now_us: u64,

    /// Daily step counter updated continuously in the background from 60 Hz QMI8658 IMU.
    pub steps: u32,
    /// Live steps detected during the current boot session.
    pub session_steps: u32,
    /// Estimated active kilocalories burned today.
    pub active_kcal: u16,
    /// Active movement minutes today.
    pub active_min: u16,
    /// Short visual pulse counter (`0..15`) triggered when a live step is detected.
    pub step_pulse: u8,

    last_time_us: u64,
    last_hw_rtc_sec: u8,
    last_rtc_day: u8,
    sec_anchor_us: u64,
    imu_mag_lp: f32,
    step_cooldown: u8,
    step_above: bool,
}

impl SystemServices {
    pub const fn new() -> Self {
        Self {
            rtc: RtcDateTime {
                year: 2026,
                month: 12,
                day: 5,
                hour: 17,
                minute: 0,
                second: 0,
            },
            pmic: PmicStatus {
                battery_mv: 4050,
                battery_pct: 86,
                charging: true,
                vbus_present: true,
                power_mw: 180,
            },
            imu_raw: ImuSample {
                ax: 0.0,
                ay: 0.0,
                az: 1.0,
                gx: 0.0,
                gy: 0.0,
                gz: 0.0,
                temp_c: 31.0,
            },
            tilt_x: 0.0,
            tilt_y: 0.0,
            wifi_on: false,
            wifi_status: WifiStatus {
                state: WifiState::Off,
                rssi_dbm: 0,
                channel: 0,
                ip: [0; 4],
                tx_packets: 0,
                rx_packets: 0,
            },
            ble_on: false,
            subsec_ms: 0,
            frame_count: 0,
            fps_x10: 600,
            now_us: 0,
            steps: 0,
            session_steps: 0,
            active_kcal: 0,
            active_min: 0,
            step_pulse: 0,
            last_time_us: 0,
            last_hw_rtc_sec: 0,
            last_rtc_day: 0,
            sec_anchor_us: 0,
            imu_mag_lp: 1.0,
            step_cooldown: 0,
            step_above: false,
        }
    }

    pub fn init(&mut self, hal: &mut dyn BoardHal) {
        let now = hal.time_us();
        self.now_us = now;
        self.last_time_us = now;
        self.sec_anchor_us = now;
        self.rtc = hal.rtc_read();
        self.last_hw_rtc_sec = self.rtc.second;
        self.last_rtc_day = self.rtc.day;
        self.pmic = hal.pmic_read();
        self.imu_raw = hal.imu_read();
    }

    pub fn tick(&mut self, hal: &mut dyn BoardHal) {
        let now = hal.time_us();
        self.now_us = now;
        if self.frame_count > 0 && now > self.last_time_us {
            let dt_us = (now - self.last_time_us).max(1);
            let inst_fps_x10 = (10_000_000u64 / dt_us).min(999) as u16;
            self.fps_x10 = ((self.fps_x10 as u32 * 7 + inst_fps_x10 as u32) / 8) as u16;
        }
        self.last_time_us = now;

        // 60 Hz IMU read + smooth exponential low-pass filter (pure f32 hardware FPU!)
        self.imu_raw = hal.imu_read();
        let target_x = (-self.imu_raw.ax).clamp(-1.0, 1.0);
        let target_y = self.imu_raw.ay.clamp(-1.0, 1.0);
        self.tilt_x += (target_x - self.tilt_x) * 0.22;
        self.tilt_y += (target_y - self.tilt_y) * 0.22;

        // Background 60 Hz QMI8658 pedometer: detect walking/wrist-swing peaks in |a|^2
        let mag2 = self.imu_raw.ax * self.imu_raw.ax
            + self.imu_raw.ay * self.imu_raw.ay
            + self.imu_raw.az * self.imu_raw.az;
        self.imu_mag_lp += (mag2 - self.imu_mag_lp) * 0.08;
        let dyn_delta = mag2 - self.imu_mag_lp;

        if self.step_pulse > 0 {
            self.step_pulse -= 1;
        }
        // Rearm hysteresis independently of cooldown so falling edges during cooldown aren't missed
        if dyn_delta < 0.08 {
            self.step_above = false;
        }
        if self.step_cooldown > 0 {
            self.step_cooldown -= 1;
        } else if dyn_delta > 0.32 && !self.step_above {
            self.step_above = true;
            self.step_cooldown = 18; // ~300 ms refractory window (max ~3.3 steps/s)
            self.steps = self.steps.saturating_add(1);
            self.session_steps = self.session_steps.saturating_add(1);
            self.step_pulse = 14;
            if self.steps.is_multiple_of(22) {
                self.active_kcal = self.active_kcal.saturating_add(1);
            }
            if self.steps.is_multiple_of(110) {
                self.active_min = self.active_min.saturating_add(1);
            }
        }

        // Poll slow I2C peripherals (RTC & PMIC) at ~2 Hz (every 30 frames) to protect 60 FPS!
        if self.frame_count.is_multiple_of(30) {
            let hw_rtc = hal.rtc_read();
            if hw_rtc.day != self.last_rtc_day && self.last_rtc_day != 0 {
                // New calendar day: reset daily activity counters cleanly
                self.steps = 0;
                self.active_kcal = 0;
                self.active_min = 0;
            }
            self.last_rtc_day = hw_rtc.day;
            if hw_rtc.second != self.last_hw_rtc_sec {
                self.last_hw_rtc_sec = hw_rtc.second;
                self.sec_anchor_us = now;
            }
            self.rtc = hw_rtc;
            self.pmic = hal.pmic_read();
        }

        // Derive continuous 0..999 sub-second millisecond counter for silky 60 Hz sweep!
        let elapsed_since_sec = now.saturating_sub(self.sec_anchor_us);
        let extra_secs = elapsed_since_sec / 1_000_000;
        if extra_secs > 0 {
            self.sec_anchor_us = self.sec_anchor_us.saturating_add(extra_secs * 1_000_000);
            let next_sec = (self.rtc.second as u64).saturating_add(extra_secs);
            if next_sec >= 60 {
                let hw_rtc = hal.rtc_read();
                self.last_hw_rtc_sec = hw_rtc.second;
                self.last_rtc_day = hw_rtc.day;
                self.rtc = hw_rtc;
            } else {
                // Visual prediction only — keep `last_hw_rtc_sec` untouched so hardware sync works!
                self.rtc.second = next_sec as u8;
            }
        }
        let rem_us = now.saturating_sub(self.sec_anchor_us);
        self.subsec_ms = ((rem_us / 1000) % 1000) as u16;

        self.wifi_status = hal.wifi_status();
        self.wifi_on = self.wifi_status.state != WifiState::Off;
        self.ble_on = hal.ble_status().state != BleState::Off;
        self.frame_count = self.frame_count.wrapping_add(1);
    }
}

impl Default for SystemServices {
    fn default() -> Self {
        Self::new()
    }
}
