//! Apple Watch-inspired 60 FPS Activity & Pedometer App (`Aktywnosc / Krokomierz`) for `watch-os`.
//!
//! Powered by the background 60 Hz QMI8658 IMU step detector in `SystemServices`:
//! - Outer Crimson Ring: Daily Steps vs Goal (6000 / 8000 / 10000)
//! - Middle Lime Ring: Active Calories (kcal / 400)
//! - Inner Cyan Ring: Active Minutes (min / 30)
//! - Tap center to toggle between Triple Rings & Detailed Stats cards; tap bottom pill to change goal.

use waveshare_175c_hal::color::rgb565;
use waveshare_175c_hal::hw::DISPLAY_RADIUS;

use crate::gfx::draw::{fill_circle_aa, fill_rounded_rect, stroke_arc_aa};
use crate::gfx::font::{draw_text, draw_text_centered, fmt_2d, fmt_u32};
use crate::gfx::StripCanvas;
use crate::kernel::input::{InputEvent, TouchFrame};
use crate::kernel::services::SystemServices;

const CX: i32 = DISPLAY_RADIUS as i32; // 233

const STEP_GOALS: [u32; 3] = [6000, 8000, 10000];

pub enum ActivityAction {
    None,
    BackToLauncher,
}

pub struct ActivityApp {
    goal_idx: usize,
    show_stats: bool,
    /// Smooth 60 FPS entrance animation (`0.0 -> 1.0`) when opening the app.
    anim_t: f32,
}

impl ActivityApp {
    pub const fn new() -> Self {
        Self {
            goal_idx: 0,
            show_stats: false,
            anim_t: 1.0,
        }
    }

    pub fn on_open(&mut self) {
        self.anim_t = 0.08;
    }

    pub fn update(&mut self, touch: TouchFrame) -> ActivityAction {
        if self.anim_t < 0.999 {
            self.anim_t += (1.0 - self.anim_t) * 0.14;
            if self.anim_t > 0.994 {
                self.anim_t = 1.0;
            }
        }

        match touch.event {
            InputEvent::SwipeRight | InputEvent::BootPressed => {
                return ActivityAction::BackToLauncher;
            }
            InputEvent::Tap { x: _, y } => {
                let ty = y as i32;
                if ty < 82 {
                    return ActivityAction::BackToLauncher;
                }
                if ty > 372 {
                    if self.show_stats {
                        // Bottom `RINGS` pill returns cleanly to the Triple Rings view!
                        self.show_stats = false;
                        self.anim_t = 0.25;
                    } else {
                        // Cycle daily step goal (6K -> 8K -> 10K)
                        self.goal_idx = (self.goal_idx + 1) % STEP_GOALS.len();
                    }
                } else {
                    // Toggle Triple Rings <-> Detailed Stats view
                    self.show_stats = !self.show_stats;
                    if !self.show_stats {
                        self.anim_t = 0.25;
                    }
                }
            }
            _ => {}
        }

        ActivityAction::None
    }

    pub fn render_strip(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        // Pure AMOLED true black (#000000)
        canvas.clear(0);

        let col_red = rgb565(250, 44, 88);
        let col_red_bg = rgb565(46, 12, 22);
        let col_lime = rgb565(152, 242, 44);
        let col_lime_bg = rgb565(22, 44, 12);
        let col_cyan = rgb565(44, 214, 250);
        let col_cyan_bg = rgb565(12, 40, 48);
        let col_white = rgb565(246, 250, 255);
        let col_dim = rgb565(132, 144, 166);
        let col_card = rgb565(22, 26, 36);

        let goal = STEP_GOALS[self.goal_idx];

        // Header
        draw_text_centered(canvas, CX, 50, b"< ACTIVITY", 2, col_red);

        if !self.show_stats {
            // === TRIPLE APPLE WATCH CONCENTRIC RINGS ===
            let ring_cy = 232;

            // Compute clamped progress ratios [0.0..1.0] * anim_t
            let p_steps = ((svc.steps as f32) / (goal as f32)).min(1.0) * self.anim_t;
            let p_kcal = ((svc.active_kcal as f32) / 400.0).min(1.0) * self.anim_t;
            let p_min = ((svc.active_min as f32) / 30.0).min(1.0) * self.anim_t;

            let s_steps = (p_steps * 5760.0) as i32;
            let s_kcal = (p_kcal * 5760.0) as i32;
            let s_min = (p_min * 5760.0) as i32;

            // Outer ring: STEPS (r = 138, half_thick = 12) — zero overdraw (track only on remaining arc!)
            if s_steps < 5760 {
                stroke_arc_aa(
                    canvas,
                    CX,
                    ring_cy,
                    138,
                    12,
                    s_steps,
                    5760 - s_steps,
                    col_red_bg,
                    31,
                    false,
                );
            }
            if s_steps > 16 {
                stroke_arc_aa(canvas, CX, ring_cy, 138, 12, 0, s_steps, col_red, 31, true);
            }

            // Middle ring: MOVE KCAL (r = 108, half_thick = 12)
            if s_kcal < 5760 {
                stroke_arc_aa(
                    canvas,
                    CX,
                    ring_cy,
                    108,
                    12,
                    s_kcal,
                    5760 - s_kcal,
                    col_lime_bg,
                    31,
                    false,
                );
            }
            if s_kcal > 16 {
                stroke_arc_aa(canvas, CX, ring_cy, 108, 12, 0, s_kcal, col_lime, 31, true);
            }

            // Inner ring: ACTIVE MIN (r = 78, half_thick = 11)
            if s_min < 5760 {
                stroke_arc_aa(
                    canvas,
                    CX,
                    ring_cy,
                    78,
                    11,
                    s_min,
                    5760 - s_min,
                    col_cyan_bg,
                    31,
                    false,
                );
            }
            if s_min > 16 {
                stroke_arc_aa(canvas, CX, ring_cy, 78, 11, 0, s_min, col_cyan, 31, true);
            }

            // Center step count readout inside inner ring
            let mut nbuf = [0u8; 10];
            let s_txt = fmt_u32(svc.steps, &mut nbuf);
            draw_text_centered(canvas, CX, ring_cy - 18, s_txt, 3, col_white);
            draw_text_centered(canvas, CX, ring_cy + 12, b"STEPS", 2, col_dim);

            // Live IMU cadence pulse dot
            let pulse_col = if svc.step_pulse > 0 {
                col_lime
            } else {
                rgb565(36, 44, 58)
            };
            fill_circle_aa(canvas, CX, ring_cy + 36, 4, pulse_col);

            // Bottom goal pill
            if canvas.y1() > 382 && canvas.y0 < 418 {
                fill_rounded_rect(canvas, CX - 76, 384, 152, 28, 14, col_card);
                let g_lbl: &[u8] = match self.goal_idx {
                    0 => b"GOAL 6000",
                    1 => b"GOAL 8000",
                    _ => b"GOAL 10000",
                };
                draw_text_centered(canvas, CX, 391, g_lbl, 2, col_white);
            }
        } else {
            // === DETAILED STATS VIEW (3 clean watchOS cards) ===
            let row_x = 78;
            let row_w = 310;
            let row_h = 64;

            // Card 1: Steps + Distance (km = steps * 75 cm -> steps * 3 / 4000 km)
            let y0 = 104;
            if y0 + row_h >= canvas.y0 && y0 < canvas.y1() {
                fill_rounded_rect(canvas, row_x, y0, row_w, row_h, 16, col_card);
                fill_circle_aa(canvas, row_x + 26, y0 + 32, 10, col_red);
                draw_text(canvas, row_x + 48, y0 + 12, b"STEPS", 2, col_dim);

                let mut b1 = [0u8; 10];
                let st = fmt_u32(svc.steps, &mut b1);
                draw_text(canvas, row_x + 48, y0 + 34, st, 2, col_white);

                // Distance in km.tenths (approx 0.75 m / step)
                let dist_x10 = (svc.steps * 3) / 400;
                let km_int = (dist_x10 / 10).min(99) as u8;
                let km_frac = (dist_x10 % 10) as u8;
                let k2 = fmt_2d(km_int);
                let dist_txt = [k2[0], k2[1], b'.', b'0' + km_frac, b'K', b'M'];
                draw_text(canvas, row_x + row_w - 88, y0 + 25, &dist_txt, 2, col_red);
            }

            // Card 2: Move Calories
            let y1 = 180;
            if y1 + row_h >= canvas.y0 && y1 < canvas.y1() {
                fill_rounded_rect(canvas, row_x, y1, row_w, row_h, 16, col_card);
                fill_circle_aa(canvas, row_x + 26, y1 + 32, 10, col_lime);
                draw_text(canvas, row_x + 48, y1 + 12, b"ENERGY", 2, col_dim);

                let mut b2 = [0u8; 10];
                let kc = fmt_u32(svc.active_kcal as u32, &mut b2);
                draw_text(canvas, row_x + 48, y1 + 34, kc, 2, col_white);
                draw_text(canvas, row_x + row_w - 86, y1 + 25, b"KCAL", 2, col_lime);
            }

            // Card 3: Active Minutes + Live Session IMU Steps
            let y2 = 256;
            if y2 + row_h >= canvas.y0 && y2 < canvas.y1() {
                fill_rounded_rect(canvas, row_x, y2, row_w, row_h, 16, col_card);
                fill_circle_aa(canvas, row_x + 26, y2 + 32, 10, col_cyan);
                draw_text(canvas, row_x + 48, y2 + 12, b"ACTIVE", 2, col_dim);

                let mut b3 = [0u8; 10];
                let mn = fmt_u32(svc.active_min as u32, &mut b3);
                draw_text(canvas, row_x + 48, y2 + 34, mn, 2, col_white);
                draw_text(canvas, row_x + row_w - 76, y2 + 25, b"MIN", 2, col_cyan);
            }

            // Live session steps footer
            let mut b4 = [0u8; 10];
            let ss = fmt_u32(svc.session_steps, &mut b4);
            let mut foot = [b' '; 16];
            foot[..6].copy_from_slice(b"LIVE +");
            let slen = ss.len().min(9);
            foot[6..6 + slen].copy_from_slice(&ss[..slen]);
            draw_text_centered(canvas, CX, 340, &foot[..6 + slen], 2, col_dim);

            // Bottom tap hint
            if canvas.y1() > 382 && canvas.y0 < 418 {
                fill_rounded_rect(canvas, CX - 64, 384, 128, 28, 14, col_card);
                draw_text_centered(canvas, CX, 391, b"RINGS", 2, col_white);
            }
        }
    }
}

impl Default for ActivityApp {
    fn default() -> Self {
        Self::new()
    }
}
