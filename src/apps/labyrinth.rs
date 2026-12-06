//! 60 FPS Tilt-Controlled Circular Marble Labyrinth (`Labirynt`) for `watch-os`.
//!
//! Powered by the 60 Hz QMI8658 IMU (`svc.tilt_x`, `svc.tilt_y`) on the 466×466 circular AMOLED:
//! - 3 handcrafted concentric circular maze levels (exact arc + radial spoke + trap hole physics!)
//! - Pure `f32` 2-substep physics solver with smooth rounded doorway-cap deflection (zero `f64`!)
//! - Metallic golden marble with soft drop shadow & specular glint, pulsing emerald goal vortex.

use waveshare_175c_hal::color::{isqrt_u32, rgb565};
use waveshare_175c_hal::hw::DISPLAY_RADIUS;

use crate::gfx::draw::{
    draw_capsule_aa, fill_circle_aa, fill_rounded_rect, stroke_arc_aa, stroke_circle_aa,
};
use crate::gfx::font::{draw_text_centered, fmt_2d};
use crate::gfx::math::clock_point;
use crate::gfx::StripCanvas;
use crate::kernel::input::{InputEvent, TouchFrame};
use crate::kernel::services::SystemServices;

const CX: i32 = DISPLAY_RADIUS as i32; // 233
const CY: i32 = DISPLAY_RADIUS as i32; // 233

const R_ARENA: f32 = 176.0;
const BALL_R: f32 = 10.5;
const WALL_HT: f32 = 4.5;
const GOAL_R: f32 = 20.0;

#[derive(Clone, Copy)]
struct ArcWall {
    radius: f32,
    start_deg: i16,
    sweep_deg: i16,
}

#[derive(Clone, Copy)]
struct SpokeWall {
    r0: f32,
    r1: f32,
    deg: i16,
}

#[derive(Clone, Copy)]
struct TrapHole {
    x: f32,
    y: f32,
    r: f32,
}

struct LevelDef {
    start_x: f32,
    start_y: f32,
    arcs: &'static [ArcWall],
    spokes: &'static [SpokeWall],
    traps: &'static [TrapHole],
}

// 3 handcrafted solvable circular labyrinth levels!
// Radii: R1 = 56, R2 = 96, R3 = 136, Outer = 176 (40 px corridors for 21 px marble!)
const LEVELS: [LevelDef; 3] = [
    // Level 1: Classic Concentric Entry
    LevelDef {
        start_x: 0.0,
        start_y: -156.0,
        arcs: &[
            ArcWall {
                radius: 136.0,
                start_deg: 210,
                sweep_deg: 300,
            }, // Gap at bottom (150..210)
            ArcWall {
                radius: 96.0,
                start_deg: 30,
                sweep_deg: 300,
            }, // Gap at top (330..30)
            ArcWall {
                radius: 56.0,
                start_deg: 120,
                sweep_deg: 295,
            }, // Gap at right-top (55..120)
        ],
        spokes: &[
            SpokeWall {
                r0: 136.0,
                r1: 176.0,
                deg: 265,
            },
            SpokeWall {
                r0: 96.0,
                r1: 136.0,
                deg: 90,
            },
        ],
        traps: &[
            TrapHole {
                x: -112.0,
                y: 108.0,
                r: 12.0,
            },
            TrapHole {
                x: 82.0,
                y: -82.0,
                r: 11.0,
            },
        ],
    },
    // Level 2: Twin Spoke Spiral
    LevelDef {
        start_x: -110.0,
        start_y: 110.0,
        arcs: &[
            ArcWall {
                radius: 136.0,
                start_deg: 75,
                sweep_deg: 305,
            }, // Gap at top-right (20..75)
            ArcWall {
                radius: 96.0,
                start_deg: 255,
                sweep_deg: 305,
            }, // Gap at bottom-left (200..255)
            ArcWall {
                radius: 56.0,
                start_deg: 345,
                sweep_deg: 300,
            }, // Gap at top-left (285..345)
        ],
        spokes: &[
            SpokeWall {
                r0: 136.0,
                r1: 176.0,
                deg: 140,
            },
            SpokeWall {
                r0: 96.0,
                r1: 136.0,
                deg: 320,
            },
            SpokeWall {
                r0: 56.0,
                r1: 96.0,
                deg: 155,
            },
        ],
        traps: &[
            TrapHole {
                x: 150.0,
                y: 40.0,
                r: 12.0,
            },
            TrapHole {
                x: -42.0,
                y: -108.0,
                r: 11.0,
            },
            TrapHole {
                x: 64.0,
                y: 42.0,
                r: 11.0,
            },
        ],
    },
    // Level 3: Watchmaker's Vault
    LevelDef {
        start_x: 110.0,
        start_y: -110.0,
        arcs: &[
            ArcWall {
                radius: 136.0,
                start_deg: 295,
                sweep_deg: 310,
            }, // Gap at left (245..295)
            ArcWall {
                radius: 96.0,
                start_deg: 115,
                sweep_deg: 310,
            }, // Gap at right (65..115)
            ArcWall {
                radius: 56.0,
                start_deg: 205,
                sweep_deg: 305,
            }, // Gap at bottom (150..205)
        ],
        spokes: &[
            SpokeWall {
                r0: 136.0,
                r1: 176.0,
                deg: 180,
            },
            SpokeWall {
                r0: 136.0,
                r1: 176.0,
                deg: 215,
            },
            SpokeWall {
                r0: 96.0,
                r1: 136.0,
                deg: 20,
            },
            SpokeWall {
                r0: 56.0,
                r1: 96.0,
                deg: 260,
            },
        ],
        traps: &[
            TrapHole {
                x: 66.0,
                y: 141.0,
                r: 11.0,
            },
            TrapHole {
                x: -120.0,
                y: 100.0,
                r: 11.0,
            },
            TrapHole {
                x: 66.0,
                y: -95.0,
                r: 11.0,
            },
            TrapHole {
                x: -75.0,
                y: -13.0,
                r: 10.0,
            },
        ],
    },
];

pub enum LabyrinthAction {
    None,
    BackToLauncher,
}

pub struct LabyrinthApp {
    level_idx: usize,
    bx: f32,
    by: f32,
    vx: f32,
    vy: f32,
    /// Non-zero while marble shrinks into a trap hole before respawn.
    fall_frames: u8,
    /// Non-zero after reaching center goal before advancing to next level.
    win_frames: u8,
    run_frames: u32,
}

impl LabyrinthApp {
    pub const fn new() -> Self {
        Self {
            level_idx: 0,
            bx: 0.0,
            by: -156.0,
            vx: 0.0,
            vy: 0.0,
            fall_frames: 0,
            win_frames: 0,
            run_frames: 0,
        }
    }

    pub fn on_open(&mut self) {
        self.reset_level(self.level_idx);
    }

    fn reset_level(&mut self, idx: usize) {
        let lvl = &LEVELS[idx % LEVELS.len()];
        self.level_idx = idx % LEVELS.len();
        self.bx = lvl.start_x;
        self.by = lvl.start_y;
        self.vx = 0.0;
        self.vy = 0.0;
        self.fall_frames = 0;
        self.win_frames = 0;
        self.run_frames = 0;
    }

    pub fn update(&mut self, touch: TouchFrame, svc: &SystemServices) -> LabyrinthAction {
        match touch.event {
            InputEvent::SwipeRight | InputEvent::BootPressed => {
                return LabyrinthAction::BackToLauncher;
            }
            InputEvent::Tap { x: _, y } => {
                let ty = y as i32;
                if ty < 72 {
                    return LabyrinthAction::BackToLauncher;
                }
                if self.win_frames > 0 {
                    self.reset_level((self.level_idx + 1) % LEVELS.len());
                    return LabyrinthAction::None;
                }
                if ty > 392 {
                    self.reset_level(self.level_idx);
                    return LabyrinthAction::None;
                }
            }
            _ => {}
        }

        // Handle trap fall respawn animation
        if self.fall_frames > 0 {
            self.fall_frames -= 1;
            if self.fall_frames == 0 {
                self.reset_level(self.level_idx);
            }
            return LabyrinthAction::None;
        }

        // Handle level clear celebration & auto-advance
        if self.win_frames > 0 {
            self.win_frames -= 1;
            if self.win_frames == 0 {
                self.reset_level((self.level_idx + 1) % LEVELS.len());
            }
            return LabyrinthAction::None;
        }

        self.run_frames = self.run_frames.saturating_add(1);

        // 2-substep 60 FPS marble physics (120 Hz effective solver -> rock-solid collisions!)
        let lvl = &LEVELS[self.level_idx];
        let ax = svc.tilt_x * 0.42;
        let ay = svc.tilt_y * 0.42;

        for _ in 0..2 {
            self.vx = (self.vx + ax * 0.5) * 0.985;
            self.vy = (self.vy + ay * 0.5) * 0.985;

            // Clamp terminal marble speed
            let sp2 = self.vx * self.vx + self.vy * self.vy;
            if sp2 > 36.0 {
                let inv = 6.0 / fast_sqrt_f32(sp2).max(0.001);
                self.vx *= inv;
                self.vy *= inv;
            }

            self.bx += self.vx * 0.5;
            self.by += self.vy * 0.5;

            // 1. Outer circular arena containment
            let max_r = R_ARENA - WALL_HT - BALL_R;
            let r2 = self.bx * self.bx + self.by * self.by;
            if r2 > max_r * max_r {
                let r = fast_sqrt_f32(r2).max(0.001);
                let nx = self.bx / r;
                let ny = self.by / r;
                self.bx = nx * max_r;
                self.by = ny * max_r;
                let vn = self.vx * nx + self.vy * ny;
                if vn > 0.0 {
                    self.vx -= 1.35 * vn * nx;
                    self.vy -= 1.35 * vn * ny;
                }
            }

            // 2. Concentric arc walls + rounded doorway endcaps
            for arc in lvl.arcs {
                self.collide_arc(arc);
            }

            // 3. Radial spoke walls
            for spoke in lvl.spokes {
                self.collide_spoke(spoke);
            }

            // 4. Hazard trap holes
            for trap in lvl.traps {
                let dx = self.bx - trap.x;
                let dy = self.by - trap.y;
                let tr = trap.r - 1.5;
                if dx * dx + dy * dy < tr * tr {
                    self.bx = trap.x;
                    self.by = trap.y;
                    self.vx = 0.0;
                    self.vy = 0.0;
                    self.fall_frames = 22;
                    return LabyrinthAction::None;
                }
            }

            // 5. Center goal vortex!
            let gd2 = self.bx * self.bx + self.by * self.by;
            if gd2 < (GOAL_R - 3.0) * (GOAL_R - 3.0) {
                self.bx = 0.0;
                self.by = 0.0;
                self.vx = 0.0;
                self.vy = 0.0;
                self.win_frames = 75;
                return LabyrinthAction::None;
            }
        }

        LabyrinthAction::None
    }

    fn collide_arc(&mut self, arc: &ArcWall) {
        let min_sep = BALL_R + WALL_HT;
        let r2 = self.bx * self.bx + self.by * self.by;
        let r = fast_sqrt_f32(r2);
        let dr = r - arc.radius;

        if dr.abs() < min_sep && r > 0.5 {
            let ang = clock_angle_deg_f32(self.bx, self.by);
            let mut rel = ang - (arc.start_deg as f32);
            if rel < 0.0 {
                rel += 360.0;
            }
            if rel >= 360.0 {
                rel -= 360.0;
            }

            if rel <= (arc.sweep_deg as f32) {
                // Inside solid arc span -> push radially outward or inward
                let nx = self.bx / r;
                let ny = self.by / r;
                let sign = if dr >= 0.0 { 1.0 } else { -1.0 };
                let target_r = arc.radius + sign * min_sep;
                self.bx = nx * target_r;
                self.by = ny * target_r;

                let vn = (self.vx * nx + self.vy * ny) * sign;
                if vn < 0.0 {
                    self.vx -= 1.35 * vn * sign * nx;
                    self.vy -= 1.35 * vn * sign * ny;
                }
                return;
            }
        }

        // Smooth circle-circle collision against both rounded doorway endcaps
        let (sx, sy) = clock_point(0, 0, arc.radius as i32, (arc.start_deg as i32) * 16);
        let (ex, ey) = clock_point(
            0,
            0,
            arc.radius as i32,
            ((arc.start_deg + arc.sweep_deg) as i32) * 16,
        );
        self.collide_point(sx as f32, sy as f32, min_sep);
        self.collide_point(ex as f32, ey as f32, min_sep);
    }

    fn collide_spoke(&mut self, spoke: &SpokeWall) {
        let deg_x16 = (spoke.deg as i32) * 16;
        let (p0x, p0y) = clock_point(0, 0, spoke.r0 as i32, deg_x16);
        let (p1x, p1y) = clock_point(0, 0, spoke.r1 as i32, deg_x16);
        let ax = p0x as f32;
        let ay = p0y as f32;
        let abx = (p1x - p0x) as f32;
        let aby = (p1y - p0y) as f32;
        let ab_len2 = (abx * abx + aby * aby).max(1.0);
        let t = (((self.bx - ax) * abx + (self.by - ay) * aby) / ab_len2).clamp(0.0, 1.0);
        let cx = ax + abx * t;
        let cy = ay + aby * t;
        self.collide_point(cx, cy, BALL_R + WALL_HT);
    }

    #[inline]
    fn collide_point(&mut self, px: f32, py: f32, min_sep: f32) {
        let dx = self.bx - px;
        let dy = self.by - py;
        let d2 = dx * dx + dy * dy;
        if d2 < min_sep * min_sep {
            let d = fast_sqrt_f32(d2);
            let (nx, ny) = if d > 0.01 {
                (dx / d, dy / d)
            } else {
                // Near-zero contact: derive safe unit normal from incoming velocity or fallback axis
                let v2 = self.vx * self.vx + self.vy * self.vy;
                let v = fast_sqrt_f32(v2);
                if v > 0.01 {
                    (-self.vx / v, -self.vy / v)
                } else {
                    (0.0, -1.0)
                }
            };
            self.bx = px + nx * min_sep;
            self.by = py + ny * min_sep;
            let vn = self.vx * nx + self.vy * ny;
            if vn < 0.0 {
                self.vx -= 1.35 * vn * nx;
                self.vy -= 1.35 * vn * ny;
            }
        }
    }

    pub fn render_strip(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        // Pure AMOLED true black (#000000)
        canvas.clear(0);

        let col_wall = rgb565(74, 156, 240);
        let col_bezel = rgb565(82, 98, 132);
        let col_trap_rim = rgb565(192, 54, 68);
        let col_goal = rgb565(42, 232, 134);
        let col_goal_soft = rgb565(16, 76, 46);
        let col_gold = rgb565(255, 196, 62);
        let col_gold_hi = rgb565(255, 244, 200);
        let col_dim = rgb565(132, 146, 168);

        let lvl = &LEVELS[self.level_idx];

        // 1. Pulsing emerald goal vortex at center (over pure AMOLED #000000!)
        let pulse = ((svc.frame_count / 6) % 6) as i32;
        let glow_r = 22 + if pulse < 3 { pulse } else { 6 - pulse };
        fill_circle_aa(canvas, CX, CY, glow_r, col_goal_soft);
        fill_circle_aa(canvas, CX, CY, 15, col_goal);
        fill_circle_aa(canvas, CX, CY, 7, rgb565(10, 44, 28));

        // 2. Hazard trap holes
        for trap in lvl.traps {
            let tx = CX + trap.x as i32;
            let ty = CY + trap.y as i32;
            let tr = trap.r as i32;
            if ty + tr + 4 >= canvas.y0 && ty - tr - 4 < canvas.y1() {
                fill_circle_aa(canvas, tx, ty, tr, rgb565(36, 10, 16));
                stroke_circle_aa(canvas, tx, ty, tr, 1, col_trap_rim, 31);
            }
        }

        // 3. Outer arena boundary ring + concentric arc maze walls
        stroke_circle_aa(
            canvas,
            CX,
            CY,
            R_ARENA as i32,
            WALL_HT as i32,
            col_bezel,
            31,
        );
        for arc in lvl.arcs {
            stroke_arc_aa(
                canvas,
                CX,
                CY,
                arc.radius as i32,
                WALL_HT as i32,
                (arc.start_deg as i32) * 16,
                (arc.sweep_deg as i32) * 16,
                col_wall,
                31,
                true,
            );
        }

        // 5. Radial spoke walls
        for spoke in lvl.spokes {
            let deg_x16 = (spoke.deg as i32) * 16;
            let (p0x, p0y) = clock_point(CX, CY, spoke.r0 as i32, deg_x16);
            let (p1x, p1y) = clock_point(CX, CY, spoke.r1 as i32, deg_x16);
            draw_capsule_aa(canvas, p0x, p0y, p1x, p1y, 9, col_wall, 31);
        }

        // 6. Metallic golden marble (shrinks smoothly if falling into trap!)
        let mx = CX + self.bx as i32;
        let my = CY + self.by as i32;
        let mr = if self.fall_frames > 0 {
            ((BALL_R * (self.fall_frames as f32) / 22.0) as i32).max(2)
        } else {
            BALL_R as i32
        };
        if my + mr + 6 >= canvas.y0 && my - mr - 6 < canvas.y1() {
            // Soft shadow
            if self.fall_frames == 0 {
                fill_circle_aa(canvas, mx + 2, my + 3, mr, rgb565(6, 8, 12));
            }
            fill_circle_aa(canvas, mx, my, mr, col_gold);
            if mr >= 6 {
                fill_circle_aa(canvas, mx - 3, my - 3, 3, col_gold_hi);
            }
        }

        // 7. Victory banner overlay when level cleared
        if self.win_frames > 0 && canvas.y1() > 206 && canvas.y0 < 262 {
            fill_rounded_rect(canvas, CX - 86, 210, 172, 46, 18, rgb565(14, 48, 32));
            draw_text_centered(canvas, CX, 224, b"CLEAR!", 3, col_goal);
        }

        // 8. Curved top header (`< MAZE  L1/3`) & bottom live timer / RST
        if canvas.y0 < 56 {
            let lvl_ch = b'1' + (self.level_idx as u8);
            let hdr = [
                b'<', b' ', b'M', b'A', b'Z', b'E', b' ', b'L', lvl_ch, b'/', b'3',
            ];
            draw_text_centered(canvas, CX, 24, &hdr, 2, col_gold);
        }
        if canvas.y1() > 416 {
            let secs = (self.run_frames / 60).min(5999);
            let m2 = fmt_2d(((secs / 60) % 100) as u8);
            let s2 = fmt_2d((secs % 60) as u8);
            let foot = [
                m2[0], m2[1], b':', s2[0], s2[1], b' ', b'-', b' ', b'R', b'S', b'T',
            ];
            draw_text_centered(canvas, CX, 424, &foot, 2, col_dim);
        }
    }
}

impl Default for LabyrinthApp {
    fn default() -> Self {
        Self::new()
    }
}

/// Fast pure-`f32` clock angle in degrees `[0.0, 360.0)` where `0` = 12 o'clock (0, -1)
/// and increases clockwise (`90` = right, `180` = bottom, `270` = left). Zero `f64`, zero libm!
#[inline]
fn clock_angle_deg_f32(dx: f32, dy: f32) -> f32 {
    // In standard math coords (x_m = -dy, y_m = dx), clock angle = atan2(dx, -dy)
    let x = -dy;
    let y = dx;
    let ax = x.abs();
    let ay = y.abs();
    let base = if ax >= ay {
        if ax < 1e-6 {
            0.0
        } else {
            atan_unit_deg(ay / ax)
        }
    } else {
        90.0 - atan_unit_deg(ax / ay)
    };
    let ang = match (x >= 0.0, y >= 0.0) {
        (true, true) => base,
        (false, true) => 180.0 - base,
        (false, false) => 180.0 + base,
        (true, false) => 360.0 - base,
    };
    if ang >= 360.0 {
        ang - 360.0
    } else {
        ang
    }
}

/// Minimax `atan(z)` in degrees for `z in [0, 1]` (< 0.01 deg max error, pure `f32`).
#[inline]
fn atan_unit_deg(z: f32) -> f32 {
    let z2 = z * z;
    let rad = z
        * (0.999_866 + z2 * (-0.330_299_5 + z2 * (0.180_141 + z2 * (-0.085_133 + z2 * 0.020_835))));
    rad * 57.295_78
}

#[inline]
fn fast_sqrt_f32(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    if v < 65_000.0 {
        let scaled = (v * 65_536.0) as u32;
        (isqrt_u32(scaled) as f32) * (1.0 / 256.0)
    } else {
        let scaled = (v * 256.0) as u32;
        (isqrt_u32(scaled) as f32) * (1.0 / 16.0)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    fn angle_in_arc(ang: f32, start: i16, sweep: i16) -> bool {
        let mut rel = ang - (start as f32);
        while rel < 0.0 {
            rel += 360.0;
        }
        while rel >= 360.0 {
            rel -= 360.0;
        }
        rel <= (sweep as f32)
    }

    fn point_is_free(lvl: &LevelDef, x: f32, y: f32) -> bool {
        let r = (x * x + y * y).sqrt();
        let min_sep = BALL_R + WALL_HT;
        if r > R_ARENA - min_sep {
            return false;
        }
        for trap in lvl.traps {
            let dx = x - trap.x;
            let dy = y - trap.y;
            if dx * dx + dy * dy < (trap.r + 3.0) * (trap.r + 3.0) {
                return false;
            }
        }
        let ang = clock_angle_deg_f32(x, y);
        for arc in lvl.arcs {
            if (r - arc.radius).abs() < min_sep && angle_in_arc(ang, arc.start_deg, arc.sweep_deg) {
                return false;
            }
            let (sx, sy) = clock_point(0, 0, arc.radius as i32, (arc.start_deg as i32) * 16);
            let (ex, ey) = clock_point(
                0,
                0,
                arc.radius as i32,
                ((arc.start_deg + arc.sweep_deg) as i32) * 16,
            );
            if (x - sx as f32).hypot(y - sy as f32) < min_sep
                || (x - ex as f32).hypot(y - ey as f32) < min_sep
            {
                return false;
            }
        }
        for spoke in lvl.spokes {
            let deg_x16 = (spoke.deg as i32) * 16;
            let (p0x, p0y) = clock_point(0, 0, spoke.r0 as i32, deg_x16);
            let (p1x, p1y) = clock_point(0, 0, spoke.r1 as i32, deg_x16);
            let ax = p0x as f32;
            let ay = p0y as f32;
            let abx = (p1x - p0x) as f32;
            let aby = (p1y - p0y) as f32;
            let t = (((x - ax) * abx + (y - ay) * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
            let cx = ax + abx * t;
            let cy = ay + aby * t;
            if (x - cx).hypot(y - cy) < min_sep {
                return false;
            }
        }
        true
    }

    #[test]
    fn all_three_labyrinth_levels_are_solvable_with_full_marble_clearance() {
        const STEP: i32 = 4;
        const HALF: i32 = 46; // covers [-184, 184] in 4px grid
        const GRID: usize = (HALF * 2 + 1) as usize;

        for (idx, lvl) in LEVELS.iter().enumerate() {
            let mut visited = std::vec![false; GRID * GRID];
            let mut q = VecDeque::new();
            let sx = ((lvl.start_x / STEP as f32).round() as i32 + HALF) as usize;
            let sy = ((lvl.start_y / STEP as f32).round() as i32 + HALF) as usize;
            assert!(
                point_is_free(lvl, lvl.start_x, lvl.start_y),
                "Level {} start overlaps wall/trap",
                idx + 1
            );
            visited[sy * GRID + sx] = true;
            q.push_back((sx, sy));

            let mut reached_goal = false;
            while let Some((gx, gy)) = q.pop_front() {
                let wx = (gx as i32 - HALF) * STEP;
                let wy = (gy as i32 - HALF) * STEP;
                if (wx as f32).hypot(wy as f32) <= GOAL_R {
                    reached_goal = true;
                    break;
                }
                for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = gx as i32 + dx;
                    let ny = gy as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= GRID as i32 || ny >= GRID as i32 {
                        continue;
                    }
                    let (ux, uy) = (nx as usize, ny as usize);
                    if visited[uy * GRID + ux] {
                        continue;
                    }
                    let nwx = ((nx - HALF) * STEP) as f32;
                    let nwy = ((ny - HALF) * STEP) as f32;
                    if point_is_free(lvl, nwx, nwy) {
                        visited[uy * GRID + ux] = true;
                        q.push_back((ux, uy));
                    }
                }
            }
            assert!(
                reached_goal,
                "Labyrinth Level {} is unreachable from start to goal!",
                idx + 1
            );
        }
    }

    #[test]
    fn near_zero_collision_never_produces_nan_or_inf() {
        let mut app = LabyrinthApp::new();
        app.bx = 10.02;
        app.by = 10.0;
        app.vx = -1.0;
        app.vy = 0.0;
        app.collide_point(10.0, 10.0, BALL_R + WALL_HT);
        assert!(app.bx.is_finite() && app.by.is_finite());
        assert!(app.vx.is_finite() && app.vy.is_finite());

        // Exact zero offset too
        app.bx = 10.0;
        app.by = 10.0;
        app.vx = 0.0;
        app.vy = 0.0;
        app.collide_point(10.0, 10.0, BALL_R + WALL_HT);
        assert!(app.bx.is_finite() && app.by.is_finite());
    }
}
