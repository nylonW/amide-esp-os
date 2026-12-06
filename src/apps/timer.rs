//! 60 FPS Stopwatch & Countdown Timer App (`Stoper & Minutnik`) for `watch-os`.
//!
//! Features:
//! - True microsecond precision via ESP32-S3 SYSTIMER (`svc.now_us`) — keeps running in background!
//! - Stopwatch mode: 60 FPS outer sweep ring, large geometric `MM:SS` + `.CC`, up to 3 saved laps.
//! - Timer mode: 60 FPS draining countdown ring, 1M/3M/5M/10M/25M (Pomodoro) presets, completion pulse.

use waveshare_175c_hal::color::rgb565;
use waveshare_175c_hal::hw::DISPLAY_RADIUS;
use waveshare_175c_hal::BoardHal;

use crate::gfx::draw::{fill_circle_aa, fill_rounded_rect, stroke_arc_aa, stroke_circle_aa};
use crate::gfx::font::{draw_geometric_digit, draw_text_centered, fmt_2d};
use crate::gfx::math::clock_point;
use crate::gfx::StripCanvas;
use crate::kernel::input::{InputEvent, TouchFrame};
use crate::kernel::services::SystemServices;

const CX: i32 = DISPLAY_RADIUS as i32; // 233
const CY: i32 = DISPLAY_RADIUS as i32; // 233

const PRESETS_SECS: [u32; 5] = [60, 180, 300, 600, 1500];
const PRESET_LABELS: [&[u8]; 5] = [b"1M", b"3M", b"5M", b"10M", b"25M"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TimerMode {
    Stopwatch,
    Countdown,
}

pub enum TimerAction {
    None,
    BackToLauncher,
}

pub struct TimerApp {
    mode: TimerMode,

    // Stopwatch state (microseconds)
    sw_running: bool,
    sw_accum_us: u64,
    sw_start_us: u64,
    lap_ms: [u32; 3],
    lap_count: u8,

    // Countdown timer state (microseconds)
    cd_preset_idx: usize,
    cd_total_us: u64,
    cd_rem_us: u64,
    cd_running: bool,
    cd_end_us: u64,
    cd_finished: bool,
}

impl TimerApp {
    pub const fn new() -> Self {
        Self {
            mode: TimerMode::Stopwatch,
            sw_running: false,
            sw_accum_us: 0,
            sw_start_us: 0,
            lap_ms: [0; 3],
            lap_count: 0,
            cd_preset_idx: 2, // default 5M
            cd_total_us: 300_000_000,
            cd_rem_us: 300_000_000,
            cd_running: false,
            cd_end_us: 0,
            cd_finished: false,
        }
    }

    #[inline]
    fn sw_elapsed_us(&self, now_us: u64) -> u64 {
        if self.sw_running {
            self.sw_accum_us
                .saturating_add(now_us.saturating_sub(self.sw_start_us))
        } else {
            self.sw_accum_us
        }
    }

    #[inline]
    fn cd_remaining_us(&self, now_us: u64) -> u64 {
        if self.cd_running {
            self.cd_end_us.saturating_sub(now_us)
        } else {
            self.cd_rem_us
        }
    }

    /// Advance background countdown expiry regardless of which screen is currently active.
    pub fn tick_background(&mut self, svc: &SystemServices, hal: &mut dyn BoardHal) {
        if self.cd_running && svc.now_us >= self.cd_end_us {
            self.cd_running = false;
            self.cd_rem_us = 0;
            self.cd_finished = true;
            hal.log_str("[timer] Countdown finished!");
        }
    }

    pub fn update(
        &mut self,
        touch: TouchFrame,
        svc: &SystemServices,
        hal: &mut dyn BoardHal,
    ) -> TimerAction {
        let now = svc.now_us;
        self.tick_background(svc, hal);

        match touch.event {
            InputEvent::SwipeRight | InputEvent::BootPressed => {
                return TimerAction::BackToLauncher;
            }
            InputEvent::Tap { x, y } => {
                let tx = x as i32;
                let ty = y as i32;

                // Top `< TIMER` back bar
                if ty < 82 {
                    return TimerAction::BackToLauncher;
                }

                // Mode switcher pills (`STOP` | `TIMER`) at y = 84..122
                if (82..=126).contains(&ty) {
                    if tx < CX {
                        self.mode = TimerMode::Stopwatch;
                    } else {
                        self.mode = TimerMode::Countdown;
                    }
                    return TimerAction::None;
                }

                // Countdown preset chips when stopped (y = 248..292)
                if self.mode == TimerMode::Countdown
                    && !self.cd_running
                    && (246..=294).contains(&ty)
                {
                    let chip_x0 = 83;
                    let chip_step = 62;
                    if tx >= chip_x0 && tx < chip_x0 + 5 * chip_step {
                        let idx = ((tx - chip_x0) / chip_step) as usize;
                        if idx < PRESETS_SECS.len() {
                            self.cd_preset_idx = idx;
                            self.cd_total_us = (PRESETS_SECS[idx] as u64) * 1_000_000;
                            self.cd_rem_us = self.cd_total_us;
                            self.cd_finished = false;
                            return TimerAction::None;
                        }
                    }
                }

                // Bottom left circular button (LAP / RST) centered at (154, 344), r = 36
                let dlx = tx - 154;
                let dly = ty - 344;
                if dlx * dlx + dly * dly <= 44 * 44 {
                    match self.mode {
                        TimerMode::Stopwatch => {
                            if self.sw_running {
                                // Record lap (shift latest 3)
                                let ms = (self.sw_elapsed_us(now) / 1000) as u32;
                                self.lap_ms[2] = self.lap_ms[1];
                                self.lap_ms[1] = self.lap_ms[0];
                                self.lap_ms[0] = ms;
                                self.lap_count = self.lap_count.saturating_add(1);
                                hal.log_str("[timer] Lap recorded");
                            } else {
                                // Reset stopwatch
                                self.sw_accum_us = 0;
                                self.lap_ms = [0; 3];
                                self.lap_count = 0;
                            }
                        }
                        TimerMode::Countdown => {
                            self.cd_running = false;
                            self.cd_rem_us = self.cd_total_us;
                            self.cd_finished = false;
                        }
                    }
                    return TimerAction::None;
                }

                // Bottom right circular button (START / PAUSE) centered at (312, 344), r = 36
                let drx = tx - 312;
                let dry = ty - 344;
                if drx * drx + dry * dry <= 44 * 44 {
                    match self.mode {
                        TimerMode::Stopwatch => {
                            if self.sw_running {
                                self.sw_accum_us = self.sw_elapsed_us(now);
                                self.sw_running = false;
                            } else {
                                self.sw_start_us = now;
                                self.sw_running = true;
                            }
                        }
                        TimerMode::Countdown => {
                            if self.cd_running {
                                self.cd_rem_us = self.cd_remaining_us(now);
                                self.cd_running = false;
                            } else {
                                if self.cd_rem_us == 0 || self.cd_finished {
                                    self.cd_rem_us = self.cd_total_us;
                                    self.cd_finished = false;
                                }
                                self.cd_end_us = now.saturating_add(self.cd_rem_us);
                                self.cd_running = true;
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        TimerAction::None
    }

    pub fn render_strip(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        // Pure AMOLED true black (#000000)
        canvas.clear(0);

        let now = svc.now_us;
        let col_track = rgb565(26, 30, 40);
        let col_amber = rgb565(255, 162, 36);
        let col_orange = rgb565(255, 96, 48);
        let col_cyan = rgb565(52, 206, 255);
        let col_green = rgb565(44, 214, 122);
        let col_red = rgb565(248, 68, 76);
        let col_white = rgb565(246, 250, 255);
        let col_dim = rgb565(126, 138, 160);
        let col_card = rgb565(24, 28, 38);

        // 1. Outer 60 FPS progress ring (radius = 214, thick = 12 px)
        let (sweep_deg_x16, ring_col, total_ms, is_running) = match self.mode {
            TimerMode::Stopwatch => {
                let elapsed_ms = (self.sw_elapsed_us(now) / 1000) as u32;
                let sub_min_ms = (elapsed_ms % 60_000) as i32;
                let sweep = (sub_min_ms * 12) / 125; // 60000 ms -> 5760 (360*16)
                (sweep, col_amber, elapsed_ms, self.sw_running)
            }
            TimerMode::Countdown => {
                let rem_us = self.cd_remaining_us(now);
                let rem_ms = (rem_us / 1000) as u32;
                let total_ms_cfg = (self.cd_total_us / 1000).max(1) as u32;
                let sweep = if self.cd_finished {
                    360 * 16
                } else {
                    (((rem_ms as u64) * 5760) / (total_ms_cfg as u64)) as i32
                };
                let col = if self.cd_finished {
                    if (svc.frame_count / 15).is_multiple_of(2) {
                        col_red
                    } else {
                        rgb565(96, 20, 24)
                    }
                } else if rem_ms <= 10_000 {
                    col_orange
                } else {
                    col_cyan
                };
                (sweep, col, rem_ms, self.cd_running)
            }
        };

        if sweep_deg_x16 < 5760 {
            stroke_arc_aa(
                canvas,
                CX,
                CY,
                214,
                6,
                sweep_deg_x16,
                5760 - sweep_deg_x16,
                col_track,
                31,
                false,
            );
        }
        if sweep_deg_x16 > 0 {
            stroke_arc_aa(canvas, CX, CY, 214, 6, 0, sweep_deg_x16, ring_col, 31, true);
        }

        // 12 subtle radial tick marks inside bezel
        for k in 0..12 {
            let deg = k * 30 * 16;
            let (px, py) = clock_point(CX, CY, 198, deg);
            if py + 3 >= canvas.y0 && py - 3 < canvas.y1() {
                fill_circle_aa(canvas, px, py, 2, rgb565(56, 64, 82));
            }
        }

        // 2. Top header: `< TIMER`
        draw_text_centered(
            canvas,
            CX,
            52,
            b"< TIMER",
            2,
            if self.mode == TimerMode::Stopwatch {
                col_amber
            } else {
                col_cyan
            },
        );

        // 3. Mode toggle pills (`STOPW` | `COUNT`) at y = 84..116
        if canvas.y1() > 82 && canvas.y0 < 120 {
            let sw_active = self.mode == TimerMode::Stopwatch;
            fill_rounded_rect(
                canvas,
                CX - 110,
                84,
                104,
                30,
                15,
                if sw_active { col_amber } else { col_card },
            );
            draw_text_centered(
                canvas,
                CX - 58,
                92,
                b"STOPW",
                2,
                if sw_active { 0 } else { col_dim },
            );

            fill_rounded_rect(
                canvas,
                CX + 6,
                84,
                104,
                30,
                15,
                if !sw_active { col_cyan } else { col_card },
            );
            draw_text_centered(
                canvas,
                CX + 58,
                92,
                b"COUNT",
                2,
                if !sw_active { 0 } else { col_dim },
            );
        }

        // 4. Large geometric `MM:SS` readout centered at y = 148..208
        let total_secs = total_ms / 1000;
        let mins = ((total_secs / 60) % 100) as u8;
        let secs = (total_secs % 60) as u8;
        let centis = ((total_ms / 10) % 100) as u8;

        let dw = 38;
        let dh = 62;
        let y_dig = 148;
        let dig_col = if self.mode == TimerMode::Countdown && self.cd_finished {
            col_red
        } else {
            col_white
        };

        draw_geometric_digit(canvas, mins / 10, CX - 96, y_dig, dw, dh, 6, dig_col);
        draw_geometric_digit(canvas, mins % 10, CX - 52, y_dig, dw, dh, 6, dig_col);
        // Colon dots
        fill_circle_aa(canvas, CX, y_dig + 20, 4, ring_col);
        fill_circle_aa(canvas, CX, y_dig + 42, 4, ring_col);
        draw_geometric_digit(canvas, secs / 10, CX + 14, y_dig, dw, dh, 6, dig_col);
        draw_geometric_digit(canvas, secs % 10, CX + 58, y_dig, dw, dh, 6, dig_col);

        // 5. Sub-readout: centiseconds + laps (Stopwatch) OR preset chips / TIME UP (Countdown)
        match self.mode {
            TimerMode::Stopwatch => {
                let c2 = fmt_2d(centis);
                let cs_txt = [b'.', c2[0], c2[1]];
                draw_text_centered(canvas, CX, 222, &cs_txt, 3, col_amber);

                // Latest recorded lap pill (up to 2 lines cleanly above buttons)
                if self.lap_count > 0 && canvas.y1() > 256 && canvas.y0 < 298 {
                    let show = (self.lap_count as usize).min(2);
                    for i in 0..show {
                        let lm = self.lap_ms[i];
                        let lsec = lm / 1000;
                        let m2 = fmt_2d(((lsec / 60) % 100) as u8);
                        let s2 = fmt_2d((lsec % 60) as u8);
                        let cc = fmt_2d(((lm / 10) % 100) as u8);
                        let num = b'0' + (self.lap_count.saturating_sub(i as u8) % 10);
                        let line = [
                            b'L', num, b' ', m2[0], m2[1], b':', s2[0], s2[1], b'.', cc[0], cc[1],
                        ];
                        let col = if i == 0 { col_white } else { col_dim };
                        draw_text_centered(canvas, CX, 258 + (i as i32) * 18, &line, 2, col);
                    }
                } else {
                    draw_text_centered(
                        canvas,
                        CX,
                        266,
                        if self.sw_running {
                            b"RUNNING"
                        } else {
                            b"READY"
                        },
                        2,
                        col_dim,
                    );
                }
            }
            TimerMode::Countdown => {
                if self.cd_finished {
                    draw_text_centered(canvas, CX, 232, b"TIME UP!", 3, col_red);
                } else if self.cd_running {
                    let c2 = fmt_2d(centis);
                    let cs_txt = [b'.', c2[0], c2[1]];
                    draw_text_centered(canvas, CX, 224, &cs_txt, 3, ring_col);
                    draw_text_centered(canvas, CX, 266, b"COUNTING", 2, col_dim);
                } else if canvas.y1() > 246 && canvas.y0 < 292 {
                    draw_text_centered(canvas, CX, 224, b"PRESETS", 2, col_dim);
                    for (idx, lbl) in PRESET_LABELS.iter().enumerate() {
                        let x = 83 + (idx as i32) * 62;
                        let sel = idx == self.cd_preset_idx;
                        fill_rounded_rect(
                            canvas,
                            x,
                            252,
                            56,
                            32,
                            12,
                            if sel { col_cyan } else { col_card },
                        );
                        draw_text_centered(
                            canvas,
                            x + 28,
                            261,
                            lbl,
                            2,
                            if sel { 0 } else { col_white },
                        );
                    }
                }
            }
        }

        // 6. Bottom twin circular action buttons (Left: LAP/RST, Right: GO/STOP)
        if canvas.y1() > 304 && canvas.y0 < 386 {
            let left_col = if self.mode == TimerMode::Stopwatch && is_running {
                rgb565(46, 86, 148)
            } else {
                rgb565(40, 46, 58)
            };
            let left_lbl: &[u8] = if self.mode == TimerMode::Stopwatch && is_running {
                b"LAP"
            } else {
                b"RST"
            };
            fill_circle_aa(canvas, 154, 344, 36, left_col);
            stroke_circle_aa(canvas, 154, 344, 36, 1, rgb565(92, 106, 130), 22);
            draw_text_centered(canvas, 154, 337, left_lbl, 2, col_white);

            let right_col = if is_running { col_orange } else { col_green };
            let right_lbl: &[u8] = if is_running { b"STOP" } else { b"GO" };
            fill_circle_aa(canvas, 312, 344, 36, right_col);
            draw_text_centered(canvas, 312, 337, right_lbl, 2, 0);
        }
    }
}

impl Default for TimerApp {
    fn default() -> Self {
        Self::new()
    }
}
