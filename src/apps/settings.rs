//! Minimalist Apple Watch-style Settings App (`Ustawienia`) for `watch-os`.
//!
//! Controls real ESP32-S3 hardware subsystems live at 60 FPS:
//! - AMOLED Brightness (`LOW` / `MED` / `HIGH` -> CO5300 `0x51` WRDISBV)
//! - Active Watch Face style (`ANALOG` / `DIGITAL`)
//! - 2.4 GHz Wi-Fi Radio (real SRAM + Core 0 ISR impact!)
//! - Bluetooth 5 LE Radio (real SRAM + BLE ISR impact!)

use waveshare_175c_hal::color::rgb565;
use waveshare_175c_hal::hw::DISPLAY_RADIUS;
use waveshare_175c_hal::BoardHal;

use crate::apps::watchface::WatchStyle;
use crate::gfx::draw::{fill_circle_aa, fill_rounded_rect};
use crate::gfx::font::{draw_text, draw_text_centered, fmt_2d};
use crate::gfx::StripCanvas;
use crate::kernel::input::{InputEvent, TouchFrame};
use crate::kernel::services::SystemServices;

const CX: i32 = DISPLAY_RADIUS as i32; // 233

const ROW_X: i32 = 78;
const ROW_W: i32 = 310;
const ROW_H: i32 = 52;
const ROW_Y: [i32; 4] = [108, 170, 232, 294];

pub enum SettingsAction {
    None,
    BackToLauncher,
    ToggleWatchStyle,
    OpenWifi,
    BrightnessChanged(u8),
}

pub struct SettingsApp {
    /// 0 = LOW (80), 1 = MED (160), 2 = HIGH (240)
    brightness_level: u8,
}

impl SettingsApp {
    pub const fn new() -> Self {
        Self {
            brightness_level: 2,
        }
    }

    /// Configured active AMOLED brightness register value (`80` / `160` / `240`).
    #[inline]
    pub const fn desired_brightness(&self) -> u8 {
        match self.brightness_level {
            0 => 80,
            1 => 160,
            _ => 240,
        }
    }

    pub fn update(
        &mut self,
        touch: TouchFrame,
        svc: &SystemServices,
        hal: &mut dyn BoardHal,
    ) -> SettingsAction {
        match touch.event {
            InputEvent::SwipeRight | InputEvent::BootPressed => {
                return SettingsAction::BackToLauncher;
            }
            InputEvent::Tap { x, y } => {
                let tx = x as i32;
                let ty = y as i32;

                // Top header back pill (`< SETTINGS`)
                if ty < 96 {
                    return SettingsAction::BackToLauncher;
                }

                // Check the 4 watchOS rounded setting rows
                if (ROW_X..=ROW_X + ROW_W).contains(&tx) {
                    if ty >= ROW_Y[0] && ty <= ROW_Y[0] + ROW_H {
                        self.brightness_level = (self.brightness_level + 1) % 3;
                        hal.log_str("[settings] AMOLED brightness updated");
                        return SettingsAction::BrightnessChanged(self.desired_brightness());
                    } else if ty >= ROW_Y[1] && ty <= ROW_Y[1] + ROW_H {
                        return SettingsAction::ToggleWatchStyle;
                    } else if ty >= ROW_Y[2] && ty <= ROW_Y[2] + ROW_H {
                        return SettingsAction::OpenWifi;
                    } else if ty >= ROW_Y[3] && ty <= ROW_Y[3] + ROW_H {
                        let next = !svc.ble_on;
                        hal.ble_set_enabled(next);
                        if next {
                            hal.ble_set_advertising(true, "AmideOS");
                        }
                    }
                }
            }
            _ => {}
        }
        SettingsAction::None
    }

    pub fn render_strip(
        &self,
        canvas: &mut StripCanvas<'_>,
        svc: &SystemServices,
        watch_style: WatchStyle,
    ) {
        // Pure AMOLED true black (#000000)
        canvas.clear(0);

        let col_card = rgb565(22, 25, 34);
        let col_white = rgb565(245, 248, 255);
        let col_dim = rgb565(132, 144, 164);
        let col_amber = rgb565(255, 172, 48);
        let col_blue = rgb565(56, 156, 255);
        let col_green = rgb565(48, 214, 128);
        let col_cyan = rgb565(64, 196, 255);

        // Header: `< SETTINGS` + live clock
        draw_text_centered(canvas, CX, 56, b"< SETTINGS", 2, col_blue);
        let h2 = fmt_2d(svc.rtc.hour);
        let m2 = fmt_2d(svc.rtc.minute);
        let clk = [h2[0], h2[1], b':', m2[0], m2[1]];
        draw_text_centered(canvas, CX, 80, &clk, 2, col_dim);

        // Row 0: Brightness
        let br_label: &[u8] = match self.brightness_level {
            0 => b"LOW",
            1 => b"MED",
            _ => b"HIGH",
        };
        draw_setting_row_value(
            canvas, ROW_Y[0], col_card, col_amber, b"BRIGHT", br_label, col_white,
        );

        // Row 1: Watch Face
        let face_label: &[u8] = match watch_style {
            WatchStyle::HybridAnalog => b"ANALOG",
            WatchStyle::MinimalDigital => b"DIGITAL",
        };
        draw_setting_row_value(
            canvas, ROW_Y[1], col_card, col_blue, b"FACE", face_label, col_white,
        );

        // Row 2: Wi-Fi Manager (opens scanner + QWERTY password setup + Host Net bridge)
        let wifi_label: &[u8] = match svc.wifi_status.state {
            waveshare_175c_hal::types::WifiState::Connected => b"ON >",
            waveshare_175c_hal::types::WifiState::Connecting
            | waveshare_175c_hal::types::WifiState::Scanning => b"... >",
            waveshare_175c_hal::types::WifiState::Idle => b"IDLE >",
            waveshare_175c_hal::types::WifiState::Off => b"OFF >",
        };
        draw_setting_row_value(
            canvas, ROW_Y[2], col_card, col_green, b"WI-FI", wifi_label, col_white,
        );

        // Row 3: Bluetooth 5 LE toggle switch
        draw_setting_row_toggle(
            canvas, ROW_Y[3], col_card, col_cyan, b"BLE 5", svc.ble_on, col_cyan,
        );

        // Minimalist bottom status readout
        let b2 = fmt_2d(svc.pmic.battery_pct.min(99));
        let fps = ((svc.fps_x10 / 10).min(99)) as u8;
        let f2 = fmt_2d(fps);
        let foot = [
            b'B', b'A', b'T', b' ', b2[0], b2[1], b'%', b' ', b'-', b' ', f2[0], f2[1], b' ', b'F',
            b'P', b'S',
        ];
        draw_text_centered(canvas, CX, 376, &foot, 2, col_dim);
    }
}

impl Default for SettingsApp {
    fn default() -> Self {
        Self::new()
    }
}

fn draw_setting_row_value(
    canvas: &mut StripCanvas<'_>,
    y: i32,
    card_col: u16,
    icon_col: u16,
    title: &[u8],
    value: &[u8],
    text_col: u16,
) {
    if y + ROW_H < canvas.y0 || y >= canvas.y1() {
        return;
    }
    fill_rounded_rect(canvas, ROW_X, y, ROW_W, ROW_H, 16, card_col);
    // Colored watchOS circular icon badge on left
    fill_circle_aa(canvas, ROW_X + 26, y + ROW_H / 2, 11, icon_col);
    draw_text(canvas, ROW_X + 48, y + 19, title, 2, text_col);
    let val_w = (value.len() as i32) * 12;
    draw_text(
        canvas,
        ROW_X + ROW_W - 18 - val_w,
        y + 19,
        value,
        2,
        icon_col,
    );
}

fn draw_setting_row_toggle(
    canvas: &mut StripCanvas<'_>,
    y: i32,
    card_col: u16,
    icon_col: u16,
    title: &[u8],
    on: bool,
    accent: u16,
) {
    if y + ROW_H < canvas.y0 || y >= canvas.y1() {
        return;
    }
    fill_rounded_rect(canvas, ROW_X, y, ROW_W, ROW_H, 16, card_col);
    fill_circle_aa(canvas, ROW_X + 26, y + ROW_H / 2, 11, icon_col);
    draw_text(canvas, ROW_X + 48, y + 19, title, 2, rgb565(245, 248, 255));

    // Apple Watch / iOS pill toggle switch on right
    let sw_w = 50;
    let sw_h = 26;
    let sw_x = ROW_X + ROW_W - 16 - sw_w;
    let sw_y = y + (ROW_H - sw_h) / 2;
    let track_col = if on { accent } else { rgb565(50, 56, 68) };
    fill_rounded_rect(canvas, sw_x, sw_y, sw_w, sw_h, 13, track_col);
    let knob_x = if on { sw_x + sw_w - 13 } else { sw_x + 13 };
    fill_circle_aa(canvas, knob_x, sw_y + 13, 10, rgb565(250, 252, 255));
}
