//! Ultra-fast, bounding-box-clipped, anti-aliased RGB565 vector primitives for 60 FPS AMOLED UI.
//!
//! Optimized for ESP32-S3R8 (240 MHz Xtensa LX7 with hardware `f32` FPU, NO `f64` FPU,
//! slow 32-cycle integer division):
//! - Zero `f64`, zero `i64` in pixel loops, zero integer division in pixel loops!
//! - Exact squared-distance anti-aliasing (no per-pixel `sqrt`!).
//! - Solid `fill_hline` interior fast paths for circles, rings, and arcs!

use waveshare_175c_hal::color::isqrt_u32;

use super::math::clock_dir_q14;
use super::StripCanvas;

/// Smoothly anti-aliased filled circle (`radius` in pixels, ~1.25 px smooth AA border).
/// Uses fast horizontal scanline span fill for the interior and runs AA only on the 2-pixel rim!
pub fn fill_circle_aa(canvas: &mut StripCanvas<'_>, cx: i32, cy: i32, radius: i32, color: u16) {
    let r_pad = radius + 1;
    let y0 = (cy - r_pad).max(canvas.y0);
    let y1 = (cy + r_pad).min(canvas.y1() - 1);
    if y0 > y1 {
        return;
    }
    let x0 = (cx - r_pad).max(canvas.x0);
    let x1 = (cx + r_pad).min(canvas.x1() - 1);
    if x0 > x1 {
        return;
    }

    let rf = radius as f32;
    let r_in = (rf - 0.75).max(0.0);
    let r_out = rf + 0.75;
    let r_in2 = r_in * r_in;
    let r_out2 = r_out * r_out;
    let inv_band = 31.0f32 / (r_out2 - r_in2).max(1.0);

    let r_in_i = (radius - 1).max(0);
    let r_in_i2 = r_in_i * r_in_i;
    let r_out_i2 = r_pad * r_pad;

    for y in y0..=y1 {
        let dy = y - cy;
        let dy_i2 = dy * dy;
        let dy_f2 = dy_i2 as f32;

        let outer_dx = isqrt_u32((r_out_i2 - dy_i2).max(0) as u32) as i32;
        if dy_i2 < r_in_i2 {
            let inner_dx = isqrt_u32((r_in_i2 - dy_i2).max(0) as u32) as i32;
            // 1. Ultra-fast solid interior horizontal span (zero f32 math!)
            canvas.fill_hline(cx - inner_dx, cx + inner_dx + 1, y, color);

            // 2. Smooth AA only on the ~2px left & right rim edges!
            let lx0 = (cx - outer_dx).max(x0);
            let lx1 = (cx - inner_dx - 1).min(x1);
            for x in lx0..=lx1 {
                let dx = x - cx;
                let d2 = (dx * dx) as f32 + dy_f2;
                if d2 < r_out2 {
                    let cov = ((r_out2 - d2) * inv_band) as i32;
                    canvas.blend_px(x, y, color, cov.clamp(0, 31) as u8);
                }
            }
            let rx0 = (cx + inner_dx + 1).max(x0);
            let rx1 = (cx + outer_dx).min(x1);
            for x in rx0..=rx1 {
                let dx = x - cx;
                let d2 = (dx * dx) as f32 + dy_f2;
                if d2 < r_out2 {
                    let cov = ((r_out2 - d2) * inv_band) as i32;
                    canvas.blend_px(x, y, color, cov.clamp(0, 31) as u8);
                }
            }
        } else {
            // Top/bottom cap rows (~2 rows total)
            let sx0 = (cx - outer_dx).max(x0);
            let sx1 = (cx + outer_dx).min(x1);
            for x in sx0..=sx1 {
                let dx = x - cx;
                let d2 = (dx * dx) as f32 + dy_f2;
                if d2 <= r_in2 {
                    canvas.set_px(x, y, color);
                } else if d2 < r_out2 {
                    let cov = ((r_out2 - d2) * inv_band) as i32;
                    canvas.blend_px(x, y, color, cov.clamp(0, 31) as u8);
                }
            }
        }
    }
}

/// Smoothly anti-aliased circular ring stroke (`radius` = center radius, `half_thick` = half width).
/// Uses ultra-fast `fill_hline` for solid ring interiors and runs per-pixel AA only on the 2 px rims!
pub fn stroke_circle_aa(
    canvas: &mut StripCanvas<'_>,
    cx: i32,
    cy: i32,
    radius: i32,
    half_thick: i32,
    color: u16,
    alpha_max: u8,
) {
    let r_outer_i = radius + half_thick + 1;
    let y0 = (cy - r_outer_i).max(canvas.y0);
    let y1 = (cy + r_outer_i).min(canvas.y1() - 1);
    if y0 > y1 {
        return;
    }
    let x0 = (cx - r_outer_i).max(canvas.x0);
    let x1 = (cx + r_outer_i).min(canvas.x1() - 1);
    if x0 > x1 {
        return;
    }

    let rf = radius as f32;
    let ht = (half_thick as f32).max(0.6);
    let r_outer = rf + ht + 0.75;
    let r_outer_solid = rf + (ht - 0.5).max(0.0);
    let r_inner_solid = (rf - (ht - 0.5).max(0.0)).max(0.0);
    let r_inner = (rf - ht - 0.75).max(0.0);

    let r_out2 = r_outer * r_outer;
    let r_out_s2 = r_outer_solid * r_outer_solid;
    let r_in_s2 = r_inner_solid * r_inner_solid;
    let r_in2 = r_inner * r_inner;

    let inv_out_band = (alpha_max as f32) / (r_out2 - r_out_s2).max(1.0);
    let inv_in_band = (alpha_max as f32) / (r_in_s2 - r_in2).max(1.0);

    let r_in_i2 = (r_inner as i32) * (r_inner as i32);
    let r_out_i2 = r_outer_i * r_outer_i;
    let use_solid_fast = alpha_max >= 31 && half_thick >= 2;
    let r_out_si = (r_outer_solid as i32).max(0);
    let r_in_si = (r_inner_solid as i32) + 1;
    let r_out_si2 = r_out_si * r_out_si;
    let r_in_si2 = r_in_si * r_in_si;

    for y in y0..=y1 {
        let dy = y - cy;
        let dy_i2 = dy * dy;
        let dy_f2 = dy_i2 as f32;

        let outer_dx = isqrt_u32((r_out_i2 - dy_i2).max(0) as u32) as i32;
        let inner_dx = if dy_i2 < r_in_i2 {
            isqrt_u32((r_in_i2 - dy_i2).max(0) as u32) as i32
        } else {
            0
        };

        if use_solid_fast && dy_i2 < r_out_si2 {
            let outer_s_dx = isqrt_u32((r_out_si2 - dy_i2) as u32) as i32;
            let inner_s_dx = if dy_i2 < r_in_si2 {
                isqrt_u32((r_in_si2 - dy_i2) as u32) as i32
            } else {
                0
            };

            if inner_s_dx > 0 {
                canvas.fill_hline(cx - outer_s_dx, cx - inner_s_dx + 1, y, color);
                canvas.fill_hline(cx + inner_s_dx, cx + outer_s_dx + 1, y, color);
            } else {
                canvas.fill_hline(cx - outer_s_dx, cx + outer_s_dx + 1, y, color);
            }

            let aa_spans: [(i32, i32); 4] = if inner_s_dx > 0 {
                [
                    ((cx - outer_dx).max(x0), (cx - outer_s_dx - 1).min(x1)),
                    ((cx - inner_s_dx + 1).max(x0), (cx - inner_dx).min(x1)),
                    ((cx + inner_dx).max(x0), (cx + inner_s_dx - 1).min(x1)),
                    ((cx + outer_s_dx + 1).max(x0), (cx + outer_dx).min(x1)),
                ]
            } else {
                [
                    ((cx - outer_dx).max(x0), (cx - outer_s_dx - 1).min(x1)),
                    ((cx + outer_s_dx + 1).max(x0), (cx + outer_dx).min(x1)),
                    (1, 0),
                    (1, 0),
                ]
            };

            for (sx0, sx1) in aa_spans {
                for x in sx0..=sx1 {
                    let dx = x - cx;
                    let d2 = (dx * dx) as f32 + dy_f2;
                    if d2 <= r_in2 || d2 >= r_out2 {
                        continue;
                    }
                    let a = if d2 >= r_in_s2 && d2 <= r_out_s2 {
                        31
                    } else if d2 > r_out_s2 {
                        ((r_out2 - d2) * inv_out_band) as i32 as u8
                    } else {
                        ((d2 - r_in2) * inv_in_band) as i32 as u8
                    };
                    canvas.blend_px(x, y, color, a.min(31));
                }
            }
            continue;
        }

        let spans: [(i32, i32); 2] = if inner_dx > 0 {
            [
                ((cx - outer_dx).max(x0), (cx - inner_dx).min(x1)),
                ((cx + inner_dx).max(x0), (cx + outer_dx).min(x1)),
            ]
        } else {
            [((cx - outer_dx).max(x0), (cx + outer_dx).min(x1)), (1, 0)]
        };

        for (sx0, sx1) in spans {
            for x in sx0..=sx1 {
                let dx = x - cx;
                let d2 = (dx * dx) as f32 + dy_f2;
                if d2 <= r_in2 || d2 >= r_out2 {
                    continue;
                }
                let a = if d2 >= r_in_s2 && d2 <= r_out_s2 {
                    alpha_max
                } else if d2 > r_out_s2 {
                    ((r_out2 - d2) * inv_out_band) as i32 as u8
                } else {
                    ((d2 - r_in2) * inv_in_band) as i32 as u8
                };
                canvas.blend_px(x, y, color, a.min(alpha_max));
            }
        }
    }
}

/// Buttery-smooth, anti-aliased rounded capsule segment from `(x0, y0)` to `(x1, y1)`
/// with radius `half_w_q2` in **half-pixels** (e.g. `half_w_q2 = 6` -> 3.0 px radius -> 6 px thick).
///
/// Uses ESP32-S3 hardware `f32` FPU (2 cyc/op) with exact squared-distance AA and
/// tight per-row scanline bounds so long watch hands render in < 50k cycles total!
#[allow(clippy::too_many_arguments)]
pub fn draw_capsule_aa(
    canvas: &mut StripCanvas<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    half_w_q2: i32,
    color: u16,
    alpha_max: u8,
) {
    let rf = (half_w_q2 as f32) * 0.5;
    let pad = (rf as i32) + 2;

    let cy0 = (y0.min(y1) - pad).max(canvas.y0);
    let cy1 = (y0.max(y1) + pad).min(canvas.y1() - 1);
    if cy0 > cy1 {
        return;
    }

    let cx0 = (x0.min(x1) - pad).max(canvas.x0);
    let cx1 = (x0.max(x1) + pad).min(canvas.x1() - 1);
    if cx0 > cx1 {
        return;
    }

    let abx = (x1 - x0) as f32;
    let aby = (y1 - y0) as f32;
    let ab_len2 = abx * abx + aby * aby;
    if ab_len2 < 1.0 {
        let r_in = (rf - 0.65).max(0.0);
        let r_out = rf + 0.75;
        let r_in2 = r_in * r_in;
        let r_out2 = r_out * r_out;
        let inv_band = (alpha_max as f32) / (r_out2 - r_in2).max(0.5);
        for y in cy0..=cy1 {
            let dy = (y - y0) as f32;
            let dy2 = dy * dy;
            for x in cx0..=cx1 {
                let dx = (x - x0) as f32;
                let d2 = dx * dx + dy2;
                if d2 <= r_in2 {
                    if alpha_max >= 31 {
                        canvas.set_px(x, y, color);
                    } else {
                        canvas.blend_px(x, y, color, alpha_max);
                    }
                } else if d2 < r_out2 {
                    let a = ((r_out2 - d2) * inv_band) as u8;
                    if a > 0 {
                        canvas.blend_px(x, y, color, a.min(alpha_max));
                    }
                }
            }
        }
        return;
    }

    let inv_len2 = 1.0f32 / ab_len2;
    let r_in = (rf - 0.65).max(0.0);
    let r_out = rf + 0.75;
    let r_in2 = r_in * r_in;
    let r_out2 = r_out * r_out;
    let inv_band = (alpha_max as f32) / (r_out2 - r_in2).max(0.5);

    // Precompute horizontal slope for diagonal segments so we ONLY scan near the line on each row!
    let steep = aby.abs() > 2.0;
    let inv_aby = if steep { 1.0f32 / aby } else { 0.0 };
    let x_half_band = if steep {
        let len_approx = isqrt_u32(ab_len2 as u32) as f32;
        ((r_out * len_approx) * inv_aby.abs()) as i32 + 2
    } else {
        0
    };

    for y in cy0..=cy1 {
        let apy = (y - y0) as f32;
        let (row_x0, row_x1) = if steep {
            let t_row = (apy * inv_aby).clamp(0.0, 1.0);
            let x_center = x0 + (abx * t_row) as i32;
            (
                (x_center - x_half_band).max(cx0),
                (x_center + x_half_band).min(cx1),
            )
        } else {
            (cx0, cx1)
        };

        let apy_dot = apy * aby;
        for x in row_x0..=row_x1 {
            let apx = (x - x0) as f32;
            let t = ((apx * abx + apy_dot) * inv_len2).clamp(0.0, 1.0);
            let dx = apx - abx * t;
            let dy = apy - aby * t;
            let d2 = dx * dx + dy * dy;

            if d2 <= r_in2 {
                canvas.blend_px(x, y, color, alpha_max);
            } else if d2 < r_out2 {
                let cov = ((r_out2 - d2) * inv_band) as i32;
                canvas.blend_px(x, y, color, cov.clamp(0, alpha_max as i32) as u8);
            }
        }
    }
}

/// Filled rounded pill/rectangle (clean AMOLED complication backdrop).
pub fn fill_rounded_rect(
    canvas: &mut StripCanvas<'_>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    color: u16,
) {
    let r = radius.min(w / 2).min(h / 2).max(0);
    let cy0 = y.max(canvas.y0);
    let cy1 = (y + h - 1).min(canvas.y1() - 1);
    if cy0 > cy1 {
        return;
    }

    let r2 = r * r;
    for py in cy0..=cy1 {
        let local_y = py - y;
        let inset = if local_y < r {
            let dy = r - local_y;
            r - isqrt_u32((r2 - dy * dy).max(0) as u32) as i32
        } else if local_y >= h - r {
            let dy = local_y - (h - 1 - r);
            r - isqrt_u32((r2 - dy * dy).max(0) as u32) as i32
        } else {
            0
        };
        canvas.fill_hline(x + inset, x + w - inset, py, color);
    }
}

/// Fast anti-aliased circular arc (`start_deg_x16` and `sweep_deg_x16` in 1/16th clock degrees,
/// where `0` = 12 o'clock, increasing clockwise; `5760` = full 360°).
///
/// Analytically clips each horizontal scanline against the two linear half-planes in O(1) per row,
/// fills solid interior spans via `fill_hline` (~1.5 cyc/px), and runs per-pixel AA only on the
/// ~2 px radial rim edges (zero `atan2`, zero `f64`!).
#[allow(clippy::too_many_arguments)]
pub fn stroke_arc_aa(
    canvas: &mut StripCanvas<'_>,
    cx: i32,
    cy: i32,
    radius: i32,
    half_thick: i32,
    start_deg_x16: i32,
    sweep_deg_x16: i32,
    color: u16,
    alpha_max: u8,
    rounded_caps: bool,
) {
    if sweep_deg_x16 <= 0 || radius <= 0 || alpha_max == 0 {
        return;
    }
    if sweep_deg_x16 >= 360 * 16 {
        stroke_circle_aa(canvas, cx, cy, radius, half_thick, color, alpha_max);
        return;
    }

    let r_outer_i = radius + half_thick + 1;
    let y0 = (cy - r_outer_i).max(canvas.y0);
    let y1 = (cy + r_outer_i).min(canvas.y1() - 1);
    if y0 > y1 {
        return;
    }
    let x0 = (cx - r_outer_i).max(canvas.x0);
    let x1 = (cx + r_outer_i).min(canvas.x1() - 1);
    if x0 > x1 {
        return;
    }

    let end_deg_x16 = start_deg_x16 + sweep_deg_x16;
    let (sx, sy) = clock_dir_q14(start_deg_x16);
    let (ex, ey) = clock_dir_q14(end_deg_x16);
    let reflex = sweep_deg_x16 > 180 * 16;

    let rf = radius as f32;
    let ht = (half_thick as f32).max(0.6);
    let r_outer = rf + ht + 0.75;
    let r_outer_solid = rf + (ht - 0.5).max(0.0);
    let r_inner_solid = (rf - (ht - 0.5).max(0.0)).max(0.0);
    let r_inner = (rf - ht - 0.75).max(0.0);

    let r_out2 = r_outer * r_outer;
    let r_out_s2 = r_outer_solid * r_outer_solid;
    let r_in_s2 = r_inner_solid * r_inner_solid;
    let r_in2 = r_inner * r_inner;

    let inv_out_band = (alpha_max as f32) / (r_out2 - r_out_s2).max(1.0);
    let inv_in_band = (alpha_max as f32) / (r_in_s2 - r_in2).max(1.0);

    let r_in_i2 = (r_inner as i32) * (r_inner as i32);
    let r_out_i2 = r_outer_i * r_outer_i;
    let use_solid_fast = alpha_max >= 31 && half_thick >= 2;
    let r_out_si = (r_outer_solid as i32).max(0);
    let r_in_si = (r_inner_solid as i32) + 1;
    let r_out_si2 = r_out_si * r_out_si;
    let r_in_si2 = r_in_si * r_in_si;

    for y in y0..=y1 {
        let dy = y - cy;
        let dy_i2 = dy * dy;
        let dy_f2 = dy_i2 as f32;

        // Analytical O(1) horizontal bounds for H_start (sx*dy - sy*dx >= 0) & H_end (ex*dy - ey*dx <= 0)
        let (s_lo, s_hi) = if sy == 0 {
            if sx * dy >= 0 {
                (-10000, 10000)
            } else {
                (1, 0)
            }
        } else if sy > 0 {
            (-10000, cx + floor_div_i32(sx * dy, sy))
        } else {
            (cx + ceil_div_i32(-sx * dy, -sy), 10000)
        };

        let (e_lo, e_hi) = if ey == 0 {
            if ex * dy <= 0 {
                (-10000, 10000)
            } else {
                (1, 0)
            }
        } else if ey > 0 {
            (cx + ceil_div_i32(ex * dy, ey), 10000)
        } else {
            (-10000, cx + floor_div_i32(-ex * dy, -ey))
        };

        let outer_dx = isqrt_u32((r_out_i2 - dy_i2).max(0) as u32) as i32;
        let inner_dx = if dy_i2 < r_in_i2 {
            isqrt_u32((r_in_i2 - dy_i2).max(0) as u32) as i32
        } else {
            0
        };

        if use_solid_fast && dy_i2 < r_out_si2 {
            let outer_s_dx = isqrt_u32((r_out_si2 - dy_i2) as u32) as i32;
            let inner_s_dx = if dy_i2 < r_in_si2 {
                isqrt_u32((r_in_si2 - dy_i2) as u32) as i32
            } else {
                0
            };

            let solid_spans: [(i32, i32); 2] = if inner_s_dx > 0 {
                [
                    (cx - outer_s_dx, cx - inner_s_dx),
                    (cx + inner_s_dx, cx + outer_s_dx),
                ]
            } else {
                [(cx - outer_s_dx, cx + outer_s_dx), (1, 0)]
            };
            for (sa, sb) in solid_spans {
                for (ca, cb) in clip_arc_span(sa, sb, s_lo, s_hi, e_lo, e_hi, reflex) {
                    if ca <= cb {
                        canvas.fill_hline(ca, cb + 1, y, color);
                    }
                }
            }

            let aa_spans: [(i32, i32); 4] = if inner_s_dx > 0 {
                [
                    ((cx - outer_dx).max(x0), (cx - outer_s_dx - 1).min(x1)),
                    ((cx - inner_s_dx + 1).max(x0), (cx - inner_dx).min(x1)),
                    ((cx + inner_dx).max(x0), (cx + inner_s_dx - 1).min(x1)),
                    ((cx + outer_s_dx + 1).max(x0), (cx + outer_dx).min(x1)),
                ]
            } else {
                [
                    ((cx - outer_dx).max(x0), (cx - outer_s_dx - 1).min(x1)),
                    ((cx + outer_s_dx + 1).max(x0), (cx + outer_dx).min(x1)),
                    (1, 0),
                    (1, 0),
                ]
            };

            for (sa, sb) in aa_spans {
                for (ca, cb) in clip_arc_span(sa, sb, s_lo, s_hi, e_lo, e_hi, reflex) {
                    for x in ca..=cb {
                        let dx = x - cx;
                        let d2 = (dx * dx) as f32 + dy_f2;
                        if d2 <= r_in2 || d2 >= r_out2 {
                            continue;
                        }
                        let a = if d2 >= r_in_s2 && d2 <= r_out_s2 {
                            31
                        } else if d2 > r_out_s2 {
                            ((r_out2 - d2) * inv_out_band) as i32 as u8
                        } else {
                            ((d2 - r_in2) * inv_in_band) as i32 as u8
                        };
                        canvas.blend_px(x, y, color, a.min(31));
                    }
                }
            }
            continue;
        }

        let spans: [(i32, i32); 2] = if inner_dx > 0 {
            [
                ((cx - outer_dx).max(x0), (cx - inner_dx).min(x1)),
                ((cx + inner_dx).max(x0), (cx + outer_dx).min(x1)),
            ]
        } else {
            [((cx - outer_dx).max(x0), (cx + outer_dx).min(x1)), (1, 0)]
        };

        for (sa, sb) in spans {
            for (ca, cb) in clip_arc_span(sa, sb, s_lo, s_hi, e_lo, e_hi, reflex) {
                for x in ca..=cb {
                    let dx = x - cx;
                    let d2 = (dx * dx) as f32 + dy_f2;
                    if d2 <= r_in2 || d2 >= r_out2 {
                        continue;
                    }
                    let a = if d2 >= r_in_s2 && d2 <= r_out_s2 {
                        alpha_max
                    } else if d2 > r_out_s2 {
                        ((r_out2 - d2) * inv_out_band) as i32 as u8
                    } else {
                        ((d2 - r_in2) * inv_in_band) as i32 as u8
                    };
                    canvas.blend_px(x, y, color, a.min(alpha_max));
                }
            }
        }
    }

    if rounded_caps && alpha_max >= 28 && half_thick >= 2 {
        let p0x = cx + ((sx * radius + 8192) >> 14);
        let p0y = cy + ((sy * radius + 8192) >> 14);
        let p1x = cx + ((ex * radius + 8192) >> 14);
        let p1y = cy + ((ey * radius + 8192) >> 14);
        fill_circle_aa(canvas, p0x, p0y, half_thick, color);
        fill_circle_aa(canvas, p1x, p1y, half_thick, color);
    }
}

#[inline(always)]
fn floor_div_i32(a: i32, b: i32) -> i32 {
    let q = a / b;
    let r = a % b;
    if r < 0 {
        q - 1
    } else {
        q
    }
}

#[inline(always)]
fn ceil_div_i32(a: i32, b: i32) -> i32 {
    let q = a / b;
    let r = a % b;
    if r > 0 {
        q + 1
    } else {
        q
    }
}

#[inline(always)]
fn clip_arc_span(
    xa: i32,
    xb: i32,
    s_lo: i32,
    s_hi: i32,
    e_lo: i32,
    e_hi: i32,
    reflex: bool,
) -> [(i32, i32); 2] {
    if xa > xb {
        return [(1, 0), (1, 0)];
    }
    if !reflex {
        [(xa.max(s_lo).max(e_lo), xb.min(s_hi).min(e_hi)), (1, 0)]
    } else {
        let a0 = xa.max(s_lo);
        let a1 = xb.min(s_hi);
        let b0 = xa.max(e_lo);
        let b1 = xb.min(e_hi);
        match (a0 <= a1, b0 <= b1) {
            (false, false) => [(1, 0), (1, 0)],
            (true, false) => [(a0, a1), (1, 0)],
            (false, true) => [(b0, b1), (1, 0)],
            (true, true) => {
                if a0 <= b1 + 1 && b0 <= a1 + 1 {
                    [(a0.min(b0), a1.max(b1)), (1, 0)]
                } else {
                    [(a0, a1), (b0, b1)]
                }
            }
        }
    }
}
