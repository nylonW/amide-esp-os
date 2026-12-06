//! Minimalist 60 FPS AMOLED Watchface App (Hybrid Analog + Minimalist Digital).
//!
//! All geometry endpoints are precomputed once per frame in `update()` using fixed-point LUTs
//! so strip rendering is pure integer bounding-box-clipped anti-aliased rasterization (< 8 ms CPU).

use waveshare_175c_hal::color::rgb565;
use waveshare_175c_hal::hw::DISPLAY_RADIUS;
use waveshare_175c_hal::BoardHal;

use crate::gfx::draw::{draw_capsule_aa, fill_circle_aa, fill_rounded_rect, stroke_circle_aa};
use crate::gfx::font::{draw_geometric_digit, draw_text_centered, fmt_2d, fmt_u32};
use crate::gfx::math::clock_point;
use crate::gfx::StripCanvas;
use crate::kernel::input::InputEvent;
use crate::kernel::services::SystemServices;

const CX: i32 = DISPLAY_RADIUS as i32; // 233
const CY: i32 = DISPLAY_RADIUS as i32; // 233

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WatchStyle {
    HybridAnalog,
    MinimalDigital,
}

#[derive(Clone, Copy)]
struct TickSegment {
    x0: i16,
    y0: i16,
    x1: i16,
    y1: i16,
    major: bool,
    cardinal: bool,
}

pub struct WatchfaceApp {
    style: WatchStyle,
    /// Precomputed 60 radial bezel tick marks (computed once at boot!).
    ticks: [TickSegment; 60],

    // Per-frame precomputed smooth 60 Hz hand endpoints
    hour_tip: (i32, i32),
    min_tip: (i32, i32),
    sec_tip: (i32, i32),
    sec_tail: (i32, i32),
    sec_orb: (i32, i32),
}

impl WatchfaceApp {
    pub const fn new() -> Self {
        Self {
            style: WatchStyle::HybridAnalog,
            ticks: [TickSegment {
                x0: 0,
                y0: 0,
                x1: 0,
                y1: 0,
                major: false,
                cardinal: false,
            }; 60],
            hour_tip: (CX, CY - 100),
            min_tip: (CX, CY - 155),
            sec_tip: (CX, CY - 190),
            sec_tail: (CX, CY + 34),
            sec_orb: (CX, CY - 216),
        }
    }

    pub fn init(&mut self, hal: &mut dyn BoardHal) {
        // Precompute all 60 circular bezel tick endpoints once at boot (zero per-frame cost!)
        for (i, tick) in self.ticks.iter_mut().enumerate() {
            let deg_x16 = (i as i32) * 6 * 16; // 6 degrees per minute tick
            let major = i % 5 == 0;
            let cardinal = i % 15 == 0;
            let r_outer = 220;
            let r_inner = if cardinal {
                194
            } else if major {
                200
            } else {
                213
            };
            let (x0, y0) = clock_point(CX, CY, r_inner, deg_x16);
            let (x1, y1) = clock_point(CX, CY, r_outer, deg_x16);
            *tick = TickSegment {
                x0: x0 as i16,
                y0: y0 as i16,
                x1: x1 as i16,
                y1: y1 as i16,
                major,
                cardinal,
            };
        }
        hal.set_debug_label("AmideOS · Hybrid AMOLED");
    }

    pub fn style(&self) -> WatchStyle {
        self.style
    }

    pub fn toggle_style(&mut self, hal: &mut dyn BoardHal) {
        self.style = match self.style {
            WatchStyle::HybridAnalog => {
                hal.set_debug_label("AmideOS · Digital AMOLED");
                hal.log_str("[watchface] Switched to Minimal Digital AMOLED");
                WatchStyle::MinimalDigital
            }
            WatchStyle::MinimalDigital => {
                hal.set_debug_label("AmideOS · Hybrid AMOLED");
                hal.log_str("[watchface] Switched to Hybrid Analog AMOLED");
                WatchStyle::HybridAnalog
            }
        };
    }

    pub fn update(&mut self, event: InputEvent, svc: &SystemServices, hal: &mut dyn BoardHal) {
        if matches!(
            event,
            InputEvent::Tap { .. } | InputEvent::SwipeLeft | InputEvent::SwipeRight
        ) {
            self.toggle_style(hal);
        }

        // Compute silky 60 Hz continuous angles in 1/16th degrees (0..5760)
        // Second angle: (sec * 1000 + subsec_ms) * 5760 / 60000 = total_ms * 12 / 125
        let sec_ms = (svc.rtc.second as i32) * 1000 + (svc.subsec_ms as i32);
        let sec_deg_x16 = (sec_ms * 12) / 125;

        // Minute angle: (min * 60 + sec) * 5760 / 3600 = (min * 60 + sec) * 8 / 5
        let min_sec = (svc.rtc.minute as i32) * 60 + (svc.rtc.second as i32);
        let min_deg_x16 = (min_sec * 8) / 5;

        // Hour angle: ((hour % 12) * 60 + min) * 5760 / 720 = ((hour % 12) * 60 + min) * 8
        let hour_min = ((svc.rtc.hour % 12) as i32) * 60 + (svc.rtc.minute as i32);
        let hour_deg_x16 = hour_min * 8;

        self.hour_tip = clock_point(CX, CY, 112, hour_deg_x16);
        self.min_tip = clock_point(CX, CY, 166, min_deg_x16);
        self.sec_tip = clock_point(CX, CY, 190, sec_deg_x16);
        self.sec_tail = clock_point(CX, CY, 34, sec_deg_x16 + 180 * 16);
        self.sec_orb = clock_point(CX, CY, 216, sec_deg_x16);
    }

    pub fn render_strip(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        // Pure AMOLED true black (#000000) -> infinite contrast & minimum OLED mW power!
        canvas.clear(0);

        match self.style {
            WatchStyle::HybridAnalog => self.render_hybrid_analog(canvas, svc),
            WatchStyle::MinimalDigital => self.render_minimal_digital(canvas, svc),
        }
    }

    fn render_hybrid_analog(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        let col_ring = rgb565(26, 30, 38);
        let col_tick_minor = rgb565(66, 74, 88);
        let col_tick_major = rgb565(178, 188, 204);
        let col_tick_cardinal = rgb565(245, 248, 255);
        let col_pill = rgb565(18, 21, 28);
        let col_dim_text = rgb565(128, 138, 156);
        let col_white = rgb565(246, 248, 252);
        let col_mint = rgb565(52, 214, 146);
        let col_cyan = rgb565(64, 200, 255);
        let col_hand_hour = rgb565(212, 220, 232);
        let col_hand_sec = rgb565(255, 92, 58); // Iconic coral-orange sweep needle

        // 1. Subtle outer obsidian rim hairline
        stroke_circle_aa(canvas, CX, CY, 227, 1, col_ring, 28);

        // 2. 60 precision radial tick marks (strip-clipped in O(visible ticks)!)
        let sy0 = canvas.y0 - 4;
        let sy1 = canvas.y1() + 4;
        for t in &self.ticks {
            let ty_min = (t.y0 as i32).min(t.y1 as i32);
            let ty_max = (t.y0 as i32).max(t.y1 as i32);
            if ty_max < sy0 || ty_min > sy1 {
                continue;
            }
            if t.cardinal {
                draw_capsule_aa(
                    canvas,
                    t.x0 as i32,
                    t.y0 as i32,
                    t.x1 as i32,
                    t.y1 as i32,
                    4,
                    col_tick_cardinal,
                    31,
                );
            } else if t.major {
                draw_capsule_aa(
                    canvas,
                    t.x0 as i32,
                    t.y0 as i32,
                    t.x1 as i32,
                    t.y1 as i32,
                    3,
                    col_tick_major,
                    29,
                );
            } else {
                // Crisp subtle minute dot at outer tick
                fill_circle_aa(canvas, t.x1 as i32, t.y1 as i32, 1, col_tick_minor);
            }
        }

        // 3. Top Date & Digital Pill Complication (12 o'clock)
        fill_rounded_rect(canvas, CX - 56, 86, 112, 28, 14, col_pill);
        let mon = month_abbr(svc.rtc.month);
        let d2 = fmt_2d(svc.rtc.day);
        let date_str = [mon[0], mon[1], mon[2], b' ', d2[0], d2[1]];
        draw_text_centered(canvas, CX, 93, &date_str, 2, col_dim_text);

        let h2 = fmt_2d(svc.rtc.hour);
        let m2 = fmt_2d(svc.rtc.minute);
        let hm_str = [h2[0], h2[1], b':', m2[0], m2[1]];
        draw_text_centered(canvas, CX, 126, &hm_str, 2, rgb565(170, 182, 200));

        // 4. Bottom-Left Complication: Battery Sub-Dial
        let bat_cx = 148;
        let bat_cy = 316;
        fill_circle_aa(canvas, bat_cx, bat_cy, 34, col_pill);
        let bat_ring_col = if svc.pmic.battery_pct > 25 {
            col_mint
        } else {
            col_hand_sec
        };
        stroke_circle_aa(canvas, bat_cx, bat_cy, 31, 2, bat_ring_col, 24);
        let mut pct_buf = [0u8; 10];
        let pct_s = fmt_u32(svc.pmic.battery_pct.min(100) as u32, &mut pct_buf);
        let mut bat_txt = [b' '; 4];
        let plen = pct_s.len().min(3);
        bat_txt[..plen].copy_from_slice(&pct_s[..plen]);
        bat_txt[plen] = b'%';
        draw_text_centered(
            canvas,
            bat_cx,
            bat_cy - 6,
            &bat_txt[..plen + 1],
            2,
            col_white,
        );
        draw_text_centered(canvas, bat_cx, bat_cy + 11, b"BAT", 1, col_dim_text);

        // 5. Bottom-Right Complication: Live 60 Hz 3D IMU Micro-Horizon
        let imu_cx = 318;
        let imu_cy = 316;
        fill_circle_aa(canvas, imu_cx, imu_cy, 34, col_pill);
        stroke_circle_aa(canvas, imu_cx, imu_cy, 31, 1, rgb565(46, 56, 72), 26);
        stroke_circle_aa(canvas, imu_cx, imu_cy, 12, 1, rgb565(34, 42, 54), 22);
        let dot_x = imu_cx + (svc.tilt_x * 20.0) as i32;
        let dot_y = imu_cy + (svc.tilt_y * 20.0) as i32;
        fill_circle_aa(canvas, dot_x, dot_y, 7, col_cyan);
        fill_circle_aa(canvas, dot_x, dot_y, 3, col_white);

        // 6. Anti-Aliased Analog Watch Hands (Hour -> Minute -> 60 Hz Sweeping Second!)
        draw_capsule_aa(
            canvas,
            CX,
            CY,
            self.hour_tip.0,
            self.hour_tip.1,
            9,
            col_hand_hour,
            31,
        );
        draw_capsule_aa(
            canvas,
            CX,
            CY,
            self.min_tip.0,
            self.min_tip.1,
            6,
            col_white,
            31,
        );
        draw_capsule_aa(
            canvas,
            self.sec_tail.0,
            self.sec_tail.1,
            self.sec_tip.0,
            self.sec_tip.1,
            3,
            col_hand_sec,
            31,
        );

        // 7. Precision Center Pivot Jewel
        fill_circle_aa(canvas, CX, CY, 9, col_white);
        fill_circle_aa(canvas, CX, CY, 6, col_hand_sec);
        fill_circle_aa(canvas, CX, CY, 2, 0);
    }

    fn render_minimal_digital(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        let col_track = rgb565(24, 28, 38);
        let col_pill = rgb565(18, 21, 28);
        let col_white = rgb565(248, 250, 255);
        let col_accent = rgb565(76, 186, 255);
        let col_coral = rgb565(255, 92, 58);
        let col_mint = rgb565(52, 214, 146);
        let col_dim = rgb565(132, 144, 164);

        // 1. Minimalist outer circular track + glowing 60 Hz orbiting second jewel!
        stroke_circle_aa(canvas, CX, CY, 216, 1, col_track, 28);
        fill_circle_aa(canvas, self.sec_orb.0, self.sec_orb.1, 7, col_coral);
        fill_circle_aa(canvas, self.sec_orb.0, self.sec_orb.1, 3, col_white);

        // 2. Top Date Badge
        let mon = month_abbr(svc.rtc.month);
        let d2 = fmt_2d(svc.rtc.day);
        let date_str = [mon[0], mon[1], mon[2], b' ', d2[0], d2[1]];
        draw_text_centered(canvas, CX, 108, &date_str, 2, col_dim);

        // 3. Giant Crisp Anti-Aliased Geometric Digital Time (HH : MM)
        let h_tens = (svc.rtc.hour / 10) % 10;
        let h_ones = svc.rtc.hour % 10;
        let m_tens = (svc.rtc.minute / 10) % 10;
        let m_ones = svc.rtc.minute % 10;

        let dig_w = 64;
        let dig_h = 114;
        let dig_y = CY - dig_h / 2 - 4;
        let stroke_q2 = 10; // ~5 px half-width -> sleek bold 10 px strokes

        draw_geometric_digit(
            canvas, h_tens, 76, dig_y, dig_w, dig_h, stroke_q2, col_white,
        );
        draw_geometric_digit(
            canvas, h_ones, 150, dig_y, dig_w, dig_h, stroke_q2, col_white,
        );

        // Softly pulsing center colon dots (60 Hz sub-second fade)
        let colon_bright = if svc.subsec_ms < 500 {
            col_white
        } else {
            rgb565(90, 104, 126)
        };
        fill_circle_aa(canvas, CX, CY - 24, 5, colon_bright);
        fill_circle_aa(canvas, CX, CY + 16, 5, colon_bright);

        draw_geometric_digit(
            canvas, m_tens, 252, dig_y, dig_w, dig_h, stroke_q2, col_accent,
        );
        draw_geometric_digit(
            canvas, m_ones, 326, dig_y, dig_w, dig_h, stroke_q2, col_accent,
        );

        // 4. Seconds readout + Bottom Minimalist Status Capsule
        let s2 = fmt_2d(svc.rtc.second);
        draw_text_centered(canvas, CX, CY + 76, &s2, 3, col_dim);

        fill_rounded_rect(canvas, CX - 78, 356, 156, 30, 15, col_pill);
        let mut pct_buf = [0u8; 10];
        let pct_s = fmt_u32(svc.pmic.battery_pct.min(100) as u32, &mut pct_buf);
        let mut status_txt = [b' '; 8];
        status_txt[..4].copy_from_slice(b"BAT ");
        let plen = pct_s.len().min(3);
        status_txt[4..4 + plen].copy_from_slice(&pct_s[..plen]);
        status_txt[4 + plen] = b'%';
        draw_text_centered(canvas, CX - 12, 364, &status_txt[..5 + plen], 2, col_mint);

        // Subtle radio / IMU indicator dot inside bottom capsule
        let dot_col = if svc.wifi_on {
            col_mint
        } else if svc.ble_on {
            col_accent
        } else {
            rgb565(64, 74, 90)
        };
        fill_circle_aa(canvas, CX + 54, 371, 4, dot_col);
    }
}

impl Default for WatchfaceApp {
    fn default() -> Self {
        Self::new()
    }
}

fn month_abbr(month: u8) -> [u8; 3] {
    match month {
        1 => *b"JAN",
        2 => *b"FEB",
        3 => *b"MAR",
        4 => *b"APR",
        5 => *b"MAY",
        6 => *b"JUN",
        7 => *b"JUL",
        8 => *b"AUG",
        9 => *b"SEP",
        10 => *b"OCT",
        11 => *b"NOV",
        _ => *b"DEC",
    }
}
