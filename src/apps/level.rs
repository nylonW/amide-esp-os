//! 60 FPS Precision 2D Spirit Level / Inclinometer (`Poziomica 2D`) for `watch-os`.
//!
//! Driven directly by the 60 Hz QMI8658 6-axis IMU (`svc.tilt_x`, `svc.tilt_y`):
//! - Circular bullseye spirit reticle (5 deg / 15 deg / 30 deg rings + crosshair)
//! - Fluid glowing bubble that turns emerald green when level (`<= 2 deg`)
//! - Live X/Y & total tilt degrees computed in pure `f32` (zero `f64`, zero libm)
//! - Tap bottom `ZERO` pill to tare/calibrate to any surface!

use waveshare_175c_hal::color::{isqrt_u32, rgb565};
use waveshare_175c_hal::hw::DISPLAY_RADIUS;

use crate::gfx::draw::{draw_capsule_aa, fill_circle_aa, fill_rounded_rect, stroke_circle_aa};
use crate::gfx::font::{draw_text_centered, fmt_2d};
use crate::gfx::StripCanvas;
use crate::kernel::input::{InputEvent, TouchFrame};
use crate::kernel::services::SystemServices;

const CX: i32 = DISPLAY_RADIUS as i32; // 233
const CY: i32 = DISPLAY_RADIUS as i32; // 233

pub enum LevelAction {
    None,
    BackToLauncher,
}

pub struct LevelApp {
    /// Orthonormal 3D tare frame: `cal_n` = reference "up" gravity unit vector,
    /// `cal_u` / `cal_v` = tangent plane axes (keeps 3D accuracy even on vertical walls!).
    cal_n: [f32; 3],
    cal_u: [f32; 3],
    cal_v: [f32; 3],
    /// Low-pass filtered 3D gravity vector in watch coordinates (`[-ax, ay, az]`).
    filt_g: [f32; 3],
    tared: bool,
    /// Smoothly damped bubble screen offset (pixels from center).
    bx: f32,
    by: f32,
    deg_x: i32,
    deg_y: i32,
    deg_total: i32,
    is_level: bool,
}

impl LevelApp {
    pub const fn new() -> Self {
        Self {
            cal_n: [0.0, 0.0, 1.0],
            cal_u: [1.0, 0.0, 0.0],
            cal_v: [0.0, 1.0, 0.0],
            filt_g: [0.0, 0.0, 1.0],
            tared: false,
            bx: 0.0,
            by: 0.0,
            deg_x: 0,
            deg_y: 0,
            deg_total: 0,
            is_level: true,
        }
    }

    fn set_tare_from_gravity(&mut self, g: [f32; 3]) {
        let n = normalize3(g);
        // Pick a reference vector not parallel to `n` to construct tangent axes `u`, `v`
        let ref_v = if n[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [0.0, 0.0, -1.0]
        };
        let u = normalize3(cross3(ref_v, n));
        let v = normalize3(cross3(n, u));
        self.cal_n = n;
        self.cal_u = u;
        self.cal_v = v;
        self.tared = true;
    }

    pub fn update(&mut self, touch: TouchFrame, svc: &SystemServices) -> LevelAction {
        // Low-pass filter full 3D gravity vector (`tilt_x = -ax`, `tilt_y = ay`, `z = az`)
        let raw_g = normalize3([-svc.imu_raw.ax, svc.imu_raw.ay, svc.imu_raw.az]);
        self.filt_g[0] += (raw_g[0] - self.filt_g[0]) * 0.25;
        self.filt_g[1] += (raw_g[1] - self.filt_g[1]) * 0.25;
        self.filt_g[2] += (raw_g[2] - self.filt_g[2]) * 0.25;
        let g = normalize3(self.filt_g);

        match touch.event {
            InputEvent::SwipeRight | InputEvent::BootPressed => {
                return LevelAction::BackToLauncher;
            }
            InputEvent::Tap { x: _, y } => {
                let ty = y as i32;
                if ty < 82 {
                    return LevelAction::BackToLauncher;
                }
                if ty > 362 {
                    if self.tared {
                        self.cal_n = [0.0, 0.0, 1.0];
                        self.cal_u = [1.0, 0.0, 0.0];
                        self.cal_v = [0.0, 1.0, 0.0];
                        self.tared = false;
                    } else {
                        self.set_tare_from_gravity(g);
                    }
                }
            }
            _ => {}
        }

        // Project 3D gravity onto the tared orthonormal frame (accurate at any surface angle!)
        let tx = dot3(g, self.cal_u).clamp(-1.0, 1.0);
        let ty = dot3(g, self.cal_v).clamp(-1.0, 1.0);
        let tz = dot3(g, self.cal_n).clamp(-1.0, 1.0);

        // Pure-f32 asin / angle math (zero f64, zero libm!)
        let dx_f = asin_deg_f32(tx);
        let dy_f = asin_deg_f32(ty);
        let sin_total = fast_sqrt_f32((tx * tx + ty * ty).min(1.0));
        let total_f = if tz >= 0.0 {
            asin_deg_f32(sin_total)
        } else {
            180.0 - asin_deg_f32(sin_total)
        };

        self.deg_x = round_i32(dx_f);
        self.deg_y = round_i32(dy_f);
        self.deg_total = round_i32(total_f);
        self.is_level = total_f <= 2.2;

        // Map tilt vector smoothly onto circular spirit vial (max displacement 158 px at ~45 deg)
        let mut target_x = (tx * 224.0).clamp(-158.0, 158.0);
        let mut target_y = (ty * 224.0).clamp(-158.0, 158.0);
        let d2 = target_x * target_x + target_y * target_y;
        if d2 > 158.0 * 158.0 {
            let d = fast_sqrt_f32(d2).max(1.0);
            target_x *= 158.0 / d;
            target_y *= 158.0 / d;
        }
        self.bx += (target_x - self.bx) * 0.28;
        self.by += (target_y - self.by) * 0.28;

        LevelAction::None
    }

    pub fn render_strip(&self, canvas: &mut StripCanvas<'_>, _svc: &SystemServices) {
        // Pure AMOLED true black (#000000)
        canvas.clear(0);

        let col_green = rgb565(42, 232, 134);
        let col_green_soft = rgb565(18, 92, 54);
        let col_cyan = rgb565(52, 202, 255);
        let col_cyan_soft = rgb565(18, 66, 94);
        let col_ring = rgb565(34, 42, 56);
        let col_axis = rgb565(44, 52, 68);
        let col_white = rgb565(246, 250, 255);
        let col_dim = rgb565(132, 146, 168);
        let col_card = rgb565(22, 26, 36);

        let accent = if self.is_level { col_green } else { col_cyan };
        let glow = if self.is_level {
            col_green_soft
        } else {
            col_cyan_soft
        };

        // 1. Precision outer dial & concentric degree rings (15 deg & 30 deg)
        stroke_circle_aa(canvas, CX, CY, 214, 2, rgb565(52, 62, 82), 26);
        stroke_circle_aa(canvas, CX, CY, 164, 1, col_ring, 26);
        stroke_circle_aa(canvas, CX, CY, 108, 1, col_ring, 26);

        // 2. Crosshair reticle lines
        if CY >= canvas.y0 && CY < canvas.y1() {
            canvas.fill_hline(CX - 188, CX - 42, CY, col_axis);
            canvas.fill_hline(CX + 42, CX + 188, CY, col_axis);
        }
        draw_capsule_aa(canvas, CX, CY - 140, CX, CY - 42, 2, col_axis, 24);
        draw_capsule_aa(canvas, CX, CY + 42, CX, CY + 140, 2, col_axis, 24);

        // 3. Glowing spirit bubble (rendered under center target ring so alignment is ultra-clear!)
        let px = CX + self.bx as i32;
        let py = CY + self.by as i32;
        if py + 42 >= canvas.y0 && py - 42 < canvas.y1() {
            fill_circle_aa(canvas, px, py, 36, glow);
            fill_circle_aa(canvas, px, py, 27, accent);
            stroke_circle_aa(canvas, px, py, 27, 1, col_white, 16);
            // Tactile specular glass highlight
            fill_circle_aa(canvas, px - 8, py - 8, 7, rgb565(216, 248, 255));
        }

        // 4. Center bullseye target ring (lights up green when dead level!)
        stroke_circle_aa(
            canvas,
            CX,
            CY,
            34,
            if self.is_level { 3 } else { 2 },
            if self.is_level {
                col_green
            } else {
                rgb565(184, 196, 216)
            },
            31,
        );
        fill_circle_aa(canvas, CX, CY, 3, col_white);

        // 5. Header `< LEVEL` + total angle readout
        draw_text_centered(canvas, CX, 48, b"< LEVEL", 2, accent);
        if self.is_level {
            draw_text_centered(canvas, CX, 76, b"LEVEL!", 2, col_green);
        } else {
            let t2 = fmt_2d(self.deg_total.unsigned_abs().min(90) as u8);
            let txt = [t2[0], t2[1], b'\xF8'];
            draw_text_centered(canvas, CX, 76, &txt, 2, col_white);
        }

        // 6. Live X / Y angle readout + bottom `ZERO` tare pill
        if canvas.y1() > 342 && canvas.y0 < 418 {
            let x_sgn = if self.deg_x < 0 { b'-' } else { b'+' };
            let y_sgn = if self.deg_y < 0 { b'-' } else { b'+' };
            let x2 = fmt_2d(self.deg_x.unsigned_abs().min(90) as u8);
            let y2 = fmt_2d(self.deg_y.unsigned_abs().min(90) as u8);
            let xy = [
                b'X', x_sgn, x2[0], x2[1], b'\xF8', b' ', b' ', b'Y', y_sgn, y2[0], y2[1], b'\xF8',
            ];
            draw_text_centered(canvas, CX, 348, &xy, 2, col_dim);

            let pill_col = if self.tared { col_cyan } else { col_card };
            let pill_txt: &[u8] = if self.tared { b"TARE ON" } else { b"ZERO" };
            fill_rounded_rect(canvas, CX - 64, 378, 128, 30, 15, pill_col);
            draw_text_centered(
                canvas,
                CX,
                386,
                pill_txt,
                2,
                if self.tared { 0 } else { col_white },
            );
        }
    }
}

impl Default for LevelApp {
    fn default() -> Self {
        Self::new()
    }
}

/// Fast pure-`f32` `asin(x)` in degrees (`[-90, +90]`, zero `f64`, zero libm!).
#[inline]
fn asin_deg_f32(x: f32) -> f32 {
    let sign = if x < 0.0 { -1.0f32 } else { 1.0f32 };
    let a = x.abs().min(1.0);
    // Abramowitz & Stegun 4.4.45 minimax: pi/2 - sqrt(1-a)*(a0 + a*(a1 + a*(a2 + a*a3)))
    let s = fast_sqrt_f32((1.0 - a).max(0.0));
    let poly = 1.570_728_8 + a * (-0.212_114_4 + a * (0.074_261_0 - a * 0.018_729_3));
    let rad = core::f32::consts::FRAC_PI_2 - s * poly;
    sign * rad * 57.295_78
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let m2 = dot3(v, v);
    let m = fast_sqrt_f32(m2);
    if m > 1e-4 {
        [v[0] / m, v[1] / m, v[2] / m]
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[inline]
fn round_i32(v: f32) -> i32 {
    if v >= 0.0 {
        (v + 0.5) as i32
    } else {
        (v - 0.5) as i32
    }
}

#[inline]
fn fast_sqrt_f32(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    let scaled = (v * 65536.0) as u32;
    (isqrt_u32(scaled) as f32) * (1.0 / 256.0)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn vertical_wall_3d_tare_detects_ten_degree_tilt() {
        let mut app = LevelApp::new();
        let mut svc = SystemServices::new();

        // Hold watch vertically against a wall: ay = +1.0g, az = 0.0g
        svc.imu_raw.ax = 0.0;
        svc.imu_raw.ay = 1.0;
        svc.imu_raw.az = 0.0;
        for _ in 0..40 {
            app.update(TouchFrame::default(), &svc);
        }
        // Tap bottom ZERO tare button
        let tare_tap = TouchFrame {
            event: InputEvent::Tap { x: 233, y: 400 },
            ..Default::default()
        };
        app.update(tare_tap, &svc);
        assert!(app.tared);
        assert!(app.is_level, "expected level right after tare");

        // Now tilt 10 degrees forward off the vertical wall (cos 10° = 0.9848, sin 10° = 0.1736)
        svc.imu_raw.ay = 0.9848;
        svc.imu_raw.az = 0.1736;
        for _ in 0..40 {
            app.update(TouchFrame::default(), &svc);
        }
        assert!(
            !app.is_level && (app.deg_total - 10).abs() <= 1,
            "expected ~10 deg tilt off vertical tare, got {} deg (is_level={})",
            app.deg_total,
            app.is_level
        );
    }
}
