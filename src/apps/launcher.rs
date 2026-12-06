//! Apple Watch-inspired 60 FPS Hexagonal Honeycomb App Launcher with spherical fisheye scaling,
//! 2D finger panning, viscous flick inertia, and elastic rubber-band spring-back.

use waveshare_175c_hal::color::rgb565;
use waveshare_175c_hal::hw::DISPLAY_RADIUS;

use crate::gfx::draw::{
    draw_capsule_aa, fill_circle_aa, fill_rounded_rect, stroke_arc_aa, stroke_circle_aa,
};
use crate::gfx::font::draw_text_centered;
use crate::gfx::math::clock_point;
use crate::gfx::StripCanvas;
use crate::kernel::input::{InputEvent, TouchFrame};
use crate::kernel::services::SystemServices;

const CX: i32 = DISPLAY_RADIUS as i32; // 233
const CY: i32 = DISPLAY_RADIUS as i32; // 233

/// Hexagonal grid pitch between bubble centers in virtual launcher space (pixels).
const HEX_PITCH: f32 = 96.0;
/// Base radius of a bubble right at the center of the circular AMOLED lens.
const BASE_RADIUS: f32 = 42.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppId {
    Watch,
    Settings,
    Timer,
    Activity,
    Level,
    Labyrinth,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BubbleKind {
    App(AppId),
    /// Minimalist dark frosted placeholder slot (ready for future watch-os apps!).
    EmptySlot,
}

#[derive(Clone, Copy)]
struct HexBubbleDef {
    /// Axial hex coordinates `(q, r)`.
    q: i8,
    r: i8,
    kind: BubbleKind,
}

#[derive(Clone, Copy)]
struct ProjectedBubble {
    x: i32,
    y: i32,
    radius: i32,
    visible: bool,
    kind: BubbleKind,
}

/// 19-slot Apple Watch honeycomb (1 center + 6 inner ring + 12 outer ring).
/// Hero apps (`Watch` & `Settings`) sit right in the center-front; surrounding hex slots
/// provide the unmistakable watchOS spherical honeycomb geometry ready for future apps.
const BUBBLE_DEFS: [HexBubbleDef; 19] = [
    // Center & inner ring hero apps (all immediately visible & large at rest!)
    HexBubbleDef {
        q: 0,
        r: 0,
        kind: BubbleKind::App(AppId::Watch),
    },
    HexBubbleDef {
        q: 1,
        r: 0,
        kind: BubbleKind::App(AppId::Settings),
    },
    HexBubbleDef {
        q: 0,
        r: 1,
        kind: BubbleKind::App(AppId::Timer),
    },
    HexBubbleDef {
        q: -1,
        r: 1,
        kind: BubbleKind::App(AppId::Activity),
    },
    HexBubbleDef {
        q: -1,
        r: 0,
        kind: BubbleKind::App(AppId::Level),
    },
    HexBubbleDef {
        q: 0,
        r: -1,
        kind: BubbleKind::App(AppId::Labyrinth),
    },
    HexBubbleDef {
        q: 1,
        r: -1,
        kind: BubbleKind::EmptySlot,
    },
    // Outer ring (12 slots -> curves & shrinks smoothly around circular 1.75" edge)
    HexBubbleDef {
        q: 2,
        r: 0,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: 1,
        r: 1,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: 0,
        r: 2,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: -1,
        r: 2,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: -2,
        r: 2,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: -2,
        r: 1,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: -2,
        r: 0,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: -1,
        r: -1,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: 0,
        r: -2,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: 1,
        r: -2,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: 2,
        r: -2,
        kind: BubbleKind::EmptySlot,
    },
    HexBubbleDef {
        q: 2,
        r: -1,
        kind: BubbleKind::EmptySlot,
    },
];

pub struct HoneycombLauncher {
    /// Virtual camera pan offset `(pan_x, pan_y)` in pixels.
    pan_x: f32,
    pan_y: f32,
    /// Inertial velocity `(vel_x, vel_y)` in pixels/frame.
    vel_x: f32,
    vel_y: f32,
    /// Smooth zoom-in entrance factor (`0.35 -> 1.0` at 60 FPS).
    zoom: f32,
    /// Precomputed per-frame projected bubble positions & fisheye radii (zero trig in strip pass!).
    projected: [ProjectedBubble; 19],
    /// Currently focused active app near center (for bottom floating pill label).
    focused_app: Option<AppId>,
    /// Precomputed live miniature watch-hand tips for the Watch bubble icon.
    mini_hour: (i32, i32),
    mini_min: (i32, i32),
    mini_sec: (i32, i32),
}

impl HoneycombLauncher {
    pub const fn new() -> Self {
        Self {
            // Centered so Watch (0,0) and all 5 inner-ring apps sit symmetrically around the lens!
            pan_x: 0.0,
            pan_y: 0.0,
            vel_x: 0.0,
            vel_y: 0.0,
            zoom: 1.0,
            projected: [ProjectedBubble {
                x: CX,
                y: CY,
                radius: 0,
                visible: false,
                kind: BubbleKind::EmptySlot,
            }; 19],
            focused_app: Some(AppId::Watch),
            mini_hour: (0, -10),
            mini_min: (0, -16),
            mini_sec: (10, -14),
        }
    }

    /// Trigger smooth Apple Watch zoom-in entrance when opening the menu.
    pub fn on_open(&mut self) {
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.vel_x = 0.0;
        self.vel_y = 0.0;
        self.zoom = 0.55;
    }

    /// Update 60 FPS panning physics, spherical fisheye projection, and tap hit-testing.
    /// Returns `Some(AppId)` when the user taps an active app bubble.
    pub fn update(&mut self, touch: TouchFrame, svc: &SystemServices) -> Option<AppId> {
        // 1. Smooth zoom-in animation
        if self.zoom < 0.999 {
            self.zoom += (1.0 - self.zoom) * 0.24;
            if self.zoom > 0.995 {
                self.zoom = 1.0;
            }
        }

        // 2. 1:1 finger tracking + flick inertia + elastic rubber-band bounds
        if touch.is_down {
            self.pan_x += touch.drag_dx;
            self.pan_y += touch.drag_dy;
            self.vel_x = 0.0;
            self.vel_y = 0.0;
        } else {
            if touch.just_released_drag {
                self.vel_x = touch.flick_vx;
                self.vel_y = touch.flick_vy;
            }
            self.pan_x += self.vel_x;
            self.pan_y += self.vel_y;
            self.vel_x *= 0.87;
            self.vel_y *= 0.87;
            if self.vel_x.abs() < 0.08 {
                self.vel_x = 0.0;
            }
            if self.vel_y.abs() < 0.08 {
                self.vel_y = 0.0;
            }

            // Soft elastic spring-back if panned outside the hex cluster radius (~150 px)
            let max_pan = 148.0f32;
            let pan_d2 = self.pan_x * self.pan_x + self.pan_y * self.pan_y;
            if pan_d2 > max_pan * max_pan {
                let d = fast_sqrt_f32(pan_d2);
                let target_x = self.pan_x * (max_pan / d);
                let target_y = self.pan_y * (max_pan / d);
                self.pan_x += (target_x - self.pan_x) * 0.22;
                self.pan_y += (target_y - self.pan_y) * 0.22;
            }
        }

        // 3. Spherical Apple Watch fisheye lens projection for all 19 hex bubbles (pure f32!)
        // Hex axial -> Cartesian:
        //   x = pitch * (q + r * 0.5)
        //   y = pitch * (r * sqrt(3)/2)
        const SQRT3_HALF: f32 = 0.866_025_4;
        let lens_r = 228.0f32;
        let mut best_app: Option<AppId> = None;
        let mut best_app_d2 = f32::MAX;

        for (i, def) in BUBBLE_DEFS.iter().enumerate() {
            let q = def.q as f32;
            let r = def.r as f32;
            let vx = (q + r * 0.5) * HEX_PITCH + self.pan_x;
            let vy = (r * SQRT3_HALF) * HEX_PITCH + self.pan_y;

            let dist2 = vx * vx + vy * vy;
            let dist = fast_sqrt_f32(dist2);
            let norm = (dist / lens_r).min(1.35);

            // Spherical lens compression: pulls outer icons softly inward & shrinks them smoothly!
            let radial_warp = (1.0 - 0.14 * norm * norm) * self.zoom;
            let sx = CX as f32 + vx * radial_warp;
            let sy = CY as f32 + vy * radial_warp;

            // Smooth cosine-like scale falloff from center (1.08x) down to edge (0.30x)
            let scale = if norm < 1.0 {
                let t = 1.0 - norm * norm;
                (0.28 + 0.80 * t * t) * self.zoom
            } else {
                ((0.28 - (norm - 1.0) * 0.75).max(0.0)) * self.zoom
            };

            let rad = (BASE_RADIUS * scale) as i32;
            let edge_dist = fast_sqrt_f32(
                (sx - CX as f32) * (sx - CX as f32) + (sy - CY as f32) * (sy - CY as f32),
            );
            let visible = rad >= 8 && (edge_dist - rad as f32) < 232.0;

            self.projected[i] = ProjectedBubble {
                x: sx as i32,
                y: sy as i32,
                radius: rad,
                visible,
                kind: def.kind,
            };

            if let BubbleKind::App(id) = def.kind {
                if dist2 < best_app_d2 {
                    best_app_d2 = dist2;
                    best_app = Some(id);
                }
            }
        }
        self.focused_app = best_app;

        // 4. Precompute live miniature watch hands inside the Watch icon!
        let watch_b = self.projected[0];
        let r_scale = watch_b.radius.max(12) - 5;
        let sec_ms = (svc.rtc.second as i32) * 1000 + (svc.subsec_ms as i32);
        let sec_deg = (sec_ms * 12) / 125;
        let min_deg = ((svc.rtc.minute as i32) * 60 + (svc.rtc.second as i32)) * 8 / 5;
        let hour_deg = (((svc.rtc.hour % 12) as i32) * 60 + (svc.rtc.minute as i32)) * 8;
        self.mini_hour = clock_point(watch_b.x, watch_b.y, (r_scale * 55) / 100, hour_deg);
        self.mini_min = clock_point(watch_b.x, watch_b.y, (r_scale * 82) / 100, min_deg);
        self.mini_sec = clock_point(watch_b.x, watch_b.y, (r_scale * 88) / 100, sec_deg);

        // 5. Hit-test Tap against projected bubbles (pick closest bubble center to tap)!
        if let InputEvent::Tap { x, y } = touch.event {
            let tx = x as i32;
            let ty = y as i32;
            let mut best_hit: Option<(AppId, i32)> = None;
            for b in &self.projected {
                if !b.visible {
                    continue;
                }
                if let BubbleKind::App(id) = b.kind {
                    let dx = tx - b.x;
                    let dy = ty - b.y;
                    let d2 = dx * dx + dy * dy;
                    let hit_r = b.radius + 8;
                    if d2 <= hit_r * hit_r && best_hit.is_none_or(|(_, best_d2)| d2 < best_d2) {
                        best_hit = Some((id, d2));
                    }
                }
            }
            if let Some((id, _)) = best_hit {
                return Some(id);
            }
        }

        None
    }

    pub fn render_strip(&self, canvas: &mut StripCanvas<'_>) {
        // Pure AMOLED true black (#000000)
        canvas.clear(0);

        let sy0 = canvas.y0;
        let sy1 = canvas.y1();

        for b in &self.projected {
            if !b.visible {
                continue;
            }
            // Fast vertical strip culling
            if b.y + b.radius + 3 < sy0 || b.y - b.radius - 3 >= sy1 {
                continue;
            }

            match b.kind {
                BubbleKind::EmptySlot => {
                    // Ultra-minimalist dark frosted obsidian slot (Apple Watch empty honeycomb tile)
                    fill_circle_aa(canvas, b.x, b.y, b.radius, rgb565(15, 18, 25));
                }
                BubbleKind::App(AppId::Watch) => {
                    self.draw_watch_icon(canvas, b.x, b.y, b.radius);
                }
                BubbleKind::App(AppId::Settings) => {
                    self.draw_settings_icon(canvas, b.x, b.y, b.radius);
                }
                BubbleKind::App(AppId::Timer) => {
                    self.draw_timer_icon(canvas, b.x, b.y, b.radius);
                }
                BubbleKind::App(AppId::Activity) => {
                    self.draw_activity_icon(canvas, b.x, b.y, b.radius);
                }
                BubbleKind::App(AppId::Level) => {
                    self.draw_level_icon(canvas, b.x, b.y, b.radius);
                }
                BubbleKind::App(AppId::Labyrinth) => {
                    self.draw_labyrinth_icon(canvas, b.x, b.y, b.radius);
                }
            }
        }

        // Minimalist floating focus label pill at bottom of circular dial
        if sy1 > 382 && sy0 < 424 {
            if let Some(app) = self.focused_app {
                let label: &[u8] = match app {
                    AppId::Watch => b"WATCH",
                    AppId::Settings => b"SETTINGS",
                    AppId::Timer => b"TIMER",
                    AppId::Activity => b"ACTIVITY",
                    AppId::Level => b"LEVEL",
                    AppId::Labyrinth => b"LABYRINTH",
                };
                fill_rounded_rect(canvas, CX - 72, 386, 144, 28, 14, rgb565(18, 22, 30));
                draw_text_centered(canvas, CX, 393, label, 2, rgb565(228, 234, 246));
            }
        }
    }

    /// Live miniature Apple Watch analog clock icon (actual ticking 60 Hz hands!).
    fn draw_watch_icon(&self, canvas: &mut StripCanvas<'_>, x: i32, y: i32, r: i32) {
        let col_bg = rgb565(16, 19, 26);
        let col_rim = rgb565(215, 222, 236);
        let col_white = rgb565(248, 250, 255);
        let col_orange = rgb565(255, 94, 58);

        fill_circle_aa(canvas, x, y, r, col_bg);
        stroke_circle_aa(canvas, x, y, r - 1, 2, col_rim, 30);

        if r >= 18 {
            // 4 cardinal micro-dots (12, 3, 6, 9)
            let d = (r * 76) / 100;
            fill_circle_aa(canvas, x, y - d, 1, col_rim);
            fill_circle_aa(canvas, x + d, y, 1, col_rim);
            fill_circle_aa(canvas, x, y + d, 1, col_rim);
            fill_circle_aa(canvas, x - d, y, 1, col_rim);

            // Live hour, minute, and 60 Hz orange second hand!
            draw_capsule_aa(
                canvas,
                x,
                y,
                self.mini_hour.0,
                self.mini_hour.1,
                4,
                col_rim,
                31,
            );
            draw_capsule_aa(
                canvas,
                x,
                y,
                self.mini_min.0,
                self.mini_min.1,
                3,
                col_white,
                31,
            );
            draw_capsule_aa(
                canvas,
                x,
                y,
                self.mini_sec.0,
                self.mini_sec.1,
                2,
                col_orange,
                31,
            );
            fill_circle_aa(canvas, x, y, 3, col_orange);
        }
    }

    /// Crisp Apple Watch brushed-titanium Settings gear icon!
    fn draw_settings_icon(&self, canvas: &mut StripCanvas<'_>, x: i32, y: i32, r: i32) {
        let col_bg = rgb565(56, 62, 74);
        let col_inner = rgb565(34, 38, 46);
        let col_gear = rgb565(232, 238, 248);

        fill_circle_aa(canvas, x, y, r, col_bg);
        stroke_circle_aa(canvas, x, y, r - 1, 1, rgb565(126, 134, 150), 26);

        if r >= 16 {
            let gear_r = (r * 48) / 100;
            let tooth_r = (r * 62) / 100;
            let tooth_rad = ((r * 14) / 100).max(3);

            // 8 symmetric gear teeth drawn as ultra-fast AA circles
            for k in 0..8 {
                let deg_x16 = k * 45 * 16;
                let (px, py) = clock_point(x, y, tooth_r, deg_x16);
                fill_circle_aa(canvas, px, py, tooth_rad, col_gear);
            }

            // Gear body ring & recessed center bore
            fill_circle_aa(canvas, x, y, gear_r, col_gear);
            fill_circle_aa(canvas, x, y, (r * 24) / 100, col_inner);
        }
    }

    /// Crisp amber-orange Stopwatch / Timer icon.
    fn draw_timer_icon(&self, canvas: &mut StripCanvas<'_>, x: i32, y: i32, r: i32) {
        let col_bg = rgb565(34, 24, 16);
        let col_amber = rgb565(255, 162, 36);
        let col_white = rgb565(248, 250, 255);

        fill_circle_aa(canvas, x, y, r, col_bg);
        stroke_circle_aa(canvas, x, y, r - 1, 1, col_amber, 26);

        if r >= 16 {
            let dial_r = (r * 58) / 100;
            // Top stopwatch crown button
            fill_rounded_rect(canvas, x - 4, y - dial_r - 6, 8, 4, 2, col_amber);
            // Glowing 250 deg stopwatch sweep arc
            stroke_arc_aa(
                canvas,
                x,
                y + 2,
                dial_r,
                2,
                0,
                250 * 16,
                col_amber,
                31,
                false,
            );
            // Stopwatch needle pointing to ~2 o'clock
            let (hx, hy) = clock_point(x, y + 2, (dial_r * 72) / 100, 55 * 16);
            draw_capsule_aa(canvas, x, y + 2, hx, hy, 3, col_white, 31);
            fill_circle_aa(canvas, x, y + 2, 3, col_amber);
        }
    }

    /// Iconic Apple Watch triple concentric Activity Rings icon.
    fn draw_activity_icon(&self, canvas: &mut StripCanvas<'_>, x: i32, y: i32, r: i32) {
        let col_bg = rgb565(12, 14, 18);
        let col_red = rgb565(250, 44, 88);
        let col_lime = rgb565(152, 242, 44);
        let col_cyan = rgb565(44, 214, 250);

        fill_circle_aa(canvas, x, y, r, col_bg);
        stroke_circle_aa(canvas, x, y, r - 1, 1, rgb565(56, 62, 74), 22);

        if r >= 16 {
            let r1 = (r * 72) / 100;
            let r2 = (r * 50) / 100;
            let r3 = (r * 28) / 100;
            let ht = (r / 12).max(2);
            stroke_arc_aa(canvas, x, y, r1, ht, 0, 285 * 16, col_red, 31, false);
            stroke_arc_aa(canvas, x, y, r2, ht, 0, 235 * 16, col_lime, 31, false);
            stroke_arc_aa(canvas, x, y, r3, ht, 0, 195 * 16, col_cyan, 31, false);
        }
    }

    /// Precision emerald/cyan 2D Spirit Level bullseye icon.
    fn draw_level_icon(&self, canvas: &mut StripCanvas<'_>, x: i32, y: i32, r: i32) {
        let col_bg = rgb565(14, 34, 30);
        let col_green = rgb565(42, 232, 134);

        fill_circle_aa(canvas, x, y, r, col_bg);
        stroke_circle_aa(canvas, x, y, r - 1, 1, col_green, 28);

        if r >= 16 {
            let outer = (r * 64) / 100;
            // Fast crosshair lines
            if y >= canvas.y0 && y < canvas.y1() {
                canvas.fill_hline(x - outer, x + outer + 1, y, rgb565(46, 94, 78));
            }
            for py in (y - outer).max(canvas.y0)..=(y + outer).min(canvas.y1() - 1) {
                canvas.set_px(x, py, rgb565(46, 94, 78));
            }
            // Center glowing fluid bubble
            let br = (r * 30) / 100;
            fill_circle_aa(canvas, x, y, br, col_green);
            fill_circle_aa(
                canvas,
                x - br / 3,
                y - br / 3,
                (br / 3).max(2),
                rgb565(220, 255, 240),
            );
        }
    }

    /// Miniature circular Marble Labyrinth icon (concentric maze walls + golden marble).
    fn draw_labyrinth_icon(&self, canvas: &mut StripCanvas<'_>, x: i32, y: i32, r: i32) {
        let col_bg = rgb565(18, 22, 42);
        let col_wall = rgb565(78, 162, 246);
        let col_gold = rgb565(255, 198, 64);
        let col_goal = rgb565(42, 232, 134);

        fill_circle_aa(canvas, x, y, r, col_bg);
        stroke_circle_aa(canvas, x, y, r - 1, 1, col_wall, 28);

        if r >= 16 {
            let r1 = (r * 66) / 100;
            let r2 = (r * 38) / 100;
            stroke_arc_aa(canvas, x, y, r1, 2, 200 * 16, 290 * 16, col_wall, 31, false);
            stroke_arc_aa(canvas, x, y, r2, 2, 25 * 16, 280 * 16, col_wall, 31, false);
            // Goal dot at center + golden marble in corridor
            fill_circle_aa(canvas, x, y, (r / 7).max(3), col_goal);
            let (mx, my) = clock_point(x, y, (r * 52) / 100, 315 * 16);
            fill_circle_aa(canvas, mx, my, (r / 6).max(3), col_gold);
        }
    }
}

impl Default for HoneycombLauncher {
    fn default() -> Self {
        Self::new()
    }
}

/// Fast single-precision `f32` sqrt using hardware `isqrt_u32` (zero `f64`, zero libm!).
#[inline]
fn fast_sqrt_f32(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    // Scale by 16 for quarter-pixel precision, integer sqrt, then multiply by 0.25
    let scaled = (v * 16.0) as u32;
    (waveshare_175c_hal::color::isqrt_u32(scaled) as f32) * 0.25
}
