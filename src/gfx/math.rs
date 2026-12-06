//! Fast `#![no_std]` fixed-point trigonometry (Q14, range `[-16384, +16384]`).
//! Zero `f64`, zero runtime libm calls — ideal for 60 FPS watch hands & radial dials on ESP32-S3.

/// Fixed-point unity (`1.0` in Q14).
pub const Q14_ONE: i32 = 16384;

/// Quarter-wave sine table (`0°..=90°` inclusive) in Q14 (`round(sin(deg) * 16384)`).
const SIN_Q14: [i16; 91] = [
    0, 286, 572, 857, 1143, 1428, 1713, 1997, 2280, 2563, 2845, 3126, 3406, 3686, 3964, 4240, 4516,
    4790, 5063, 5334, 5604, 5872, 6138, 6402, 6664, 6924, 7182, 7438, 7692, 7943, 8192, 8438, 8682,
    8923, 9162, 9397, 9630, 9860, 10087, 10311, 10531, 10749, 10963, 11174, 11381, 11585, 11786,
    11982, 12176, 12365, 12551, 12733, 12911, 13085, 13255, 13421, 13583, 13741, 13894, 14044,
    14189, 14330, 14466, 14598, 14726, 14849, 14968, 15082, 15191, 15296, 15396, 15491, 15582,
    15668, 15749, 15826, 15897, 15964, 16026, 16083, 16135, 16182, 16225, 16262, 16294, 16322,
    16344, 16362, 16374, 16382, 16384,
];

/// Compute `(sin, cos)` in Q14 for a watch-clock angle in **1/16th degrees** (`0..5760`),
/// where `0` = 12 o'clock (top), `1440` (90°) = 3 o'clock (right), `2880` (180°) = 6 o'clock (bottom).
///
/// Returns `(dx_q14, dy_q14)` unit direction vector pointing outward from the watch center:
/// - `dx = +sin(angle)` (positive right)
/// - `dy = -cos(angle)` (negative up)
#[inline]
pub fn clock_dir_q14(deg_x16: i32) -> (i32, i32) {
    let a = deg_x16.rem_euclid(360 * 16);
    let sin_val = sin_deg_x16_q14(a);
    let cos_val = sin_deg_x16_q14((a + 90 * 16) % (360 * 16));
    (sin_val, -cos_val)
}

/// Linearly interpolated sine in Q14 for angle `deg_x16` (`0..5760`).
#[inline]
pub fn sin_deg_x16_q14(deg_x16: i32) -> i32 {
    let a = deg_x16.rem_euclid(360 * 16);
    let (quad_a, neg) = if a <= 90 * 16 {
        (a, false)
    } else if a <= 180 * 16 {
        (180 * 16 - a, false)
    } else if a <= 270 * 16 {
        (a - 180 * 16, true)
    } else {
        (360 * 16 - a, true)
    };

    let idx = (quad_a >> 4) as usize; // integer degree 0..=90
    let frac = quad_a & 15; // 0..15 fractional 1/16 degree
    let v0 = SIN_Q14[idx] as i32;
    let val = if idx < 90 && frac != 0 {
        let v1 = SIN_Q14[idx + 1] as i32;
        v0 + (((v1 - v0) * frac) >> 4)
    } else {
        v0
    };
    if neg {
        -val
    } else {
        val
    }
}

/// Compute screen point `(x, y)` offset by `radius` pixels along clock angle `deg_x16`.
#[inline]
pub fn clock_point(cx: i32, cy: i32, radius: i32, deg_x16: i32) -> (i32, i32) {
    let (dx, dy) = clock_dir_q14(deg_x16);
    (cx + ((dx * radius) >> 14), cy + ((dy * radius) >> 14))
}
