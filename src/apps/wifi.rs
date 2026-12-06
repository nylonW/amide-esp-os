//! 60 FPS Wi-Fi Provisioning Manager & Circular Watch QWERTY Keyboard (`Sieci Wi-Fi`) for `watch-os`.
//!
//! Works identically on real ESP32-S3 hardware and inside `espemu`:
//! - Scans nearby 2.4 GHz Access Points (`hal.wifi_scan_start` / `hal.wifi_scan_results`)
//! - 1-tap connect to Open networks (e.g. `Host_Bridge_WiFi` in `espemu`) or saved WPA2 networks
//! - Full Apple Watch-style 466×466 circular QWERTY + 123/Symbol touch keyboard for entering
//!   custom SSIDs and WPA2 passwords directly on the watch!
//! - Live non-blocking Host Internet HTTP test (`TEST NET`) via `hal.http_get` / `hal.http_poll`.

use waveshare_175c_hal::color::rgb565;
use waveshare_175c_hal::hw::DISPLAY_RADIUS;
use waveshare_175c_hal::types::{HttpState, WifiApRecord, WifiState};
use waveshare_175c_hal::BoardHal;

use crate::gfx::draw::fill_rounded_rect;
use crate::gfx::font::{draw_text, draw_text_centered, fmt_u32};
use crate::gfx::StripCanvas;
use crate::kernel::input::{InputEvent, TouchFrame};
use crate::kernel::services::SystemServices;

const CX: i32 = DISPLAY_RADIUS as i32; // 233

const MAX_APS: usize = 4;
const MAX_SAVED: usize = 4;
const MAX_SSID_LEN: usize = 32;
const MAX_PASS_LEN: usize = 63; // IEEE 802.11i WPA2-PSK passphrase max length

const ROW0_ALPHA: &[u8; 10] = b"QWERTYUIOP";
const ROW1_ALPHA: &[u8; 9] = b"ASDFGHJKL";
const ROW2_ALPHA: &[u8; 7] = b"ZXCVBNM";

const ROW0_NUM: &[u8; 10] = b"1234567890";
const ROW1_NUM: &[u8; 9] = b"-_@#$%&*!";
const ROW2_NUM: &[u8; 7] = b"./:?+=_";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WifiAction {
    None,
    BackToSettings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WifiView {
    List,
    EnterSsid,
    EnterPass,
}

#[derive(Clone, Copy)]
struct SavedNet {
    used: bool,
    ssid: [u8; MAX_SSID_LEN],
    ssid_len: u8,
    pass: [u8; MAX_PASS_LEN],
    pass_len: u8,
}

impl SavedNet {
    const fn empty() -> Self {
        Self {
            used: false,
            ssid: [0; MAX_SSID_LEN],
            ssid_len: 0,
            pass: [0; MAX_PASS_LEN],
            pass_len: 0,
        }
    }
}

pub struct WifiApp {
    view: WifiView,
    aps: [WifiApRecord; MAX_APS],
    ap_count: usize,
    saved: [SavedNet; MAX_SAVED],

    // Active / target network credentials
    connected_ssid: [u8; MAX_SSID_LEN],
    connected_ssid_len: u8,
    target_ssid: [u8; MAX_SSID_LEN],
    target_ssid_len: u8,

    // Pending credentials committed to `saved` ONLY once authentication succeeds
    pending_ssid: [u8; MAX_SSID_LEN],
    pending_ssid_len: u8,
    pending_pass: [u8; MAX_PASS_LEN],
    pending_pass_len: u8,
    has_pending_creds: bool,
    saw_connecting: bool,

    // On-screen keyboard buffer (supports up to 63-byte WPA2 passphrases)
    kb_buf: [u8; MAX_PASS_LEN],
    kb_len: usize,
    kb_uppercase: bool,
    kb_numbers: bool,

    // Non-blocking host HTTP connectivity test (`TEST NET`)
    http_req_id: u32,
    net_msg: [u8; 24],
    net_msg_len: usize,
    net_ok: bool,
}

impl WifiApp {
    pub const fn new() -> Self {
        Self {
            view: WifiView::List,
            aps: [WifiApRecord {
                ssid: [0; 32],
                ssid_len: 0,
                rssi_dbm: 0,
                channel: 0,
                auth_open: false,
            }; MAX_APS],
            ap_count: 0,
            saved: [SavedNet::empty(); MAX_SAVED],
            connected_ssid: [0; MAX_SSID_LEN],
            connected_ssid_len: 0,
            target_ssid: [0; MAX_SSID_LEN],
            target_ssid_len: 0,
            pending_ssid: [0; MAX_SSID_LEN],
            pending_ssid_len: 0,
            pending_pass: [0; MAX_PASS_LEN],
            pending_pass_len: 0,
            has_pending_creds: false,
            saw_connecting: false,
            kb_buf: [0; MAX_PASS_LEN],
            kb_len: 0,
            kb_uppercase: false,
            kb_numbers: false,
            http_req_id: 0,
            net_msg: [0; 24],
            net_msg_len: 0,
            net_ok: false,
        }
    }

    pub fn on_open(&mut self, svc: &SystemServices, hal: &mut dyn BoardHal) {
        self.view = WifiView::List;
        if svc.wifi_on && self.ap_count == 0 {
            hal.wifi_scan_start();
        }
    }

    fn set_net_msg(&mut self, msg: &[u8], ok: bool) {
        let n = msg.len().min(self.net_msg.len());
        self.net_msg[..n].copy_from_slice(&msg[..n]);
        self.net_msg_len = n;
        self.net_ok = ok;
    }

    fn save_network(&mut self, ssid: &[u8], pass: &[u8]) {
        // Update existing slot or pick first empty / oldest slot
        let mut slot = 0usize;
        let mut found = false;
        for (i, s) in self.saved.iter().enumerate() {
            if s.used && &s.ssid[..s.ssid_len as usize] == ssid {
                slot = i;
                found = true;
                break;
            }
        }
        if !found {
            for (i, s) in self.saved.iter().enumerate() {
                if !s.used {
                    slot = i;
                    break;
                }
            }
        }
        let sn = ssid.len().min(MAX_SSID_LEN);
        let pn = pass.len().min(MAX_PASS_LEN);
        self.saved[slot].used = true;
        self.saved[slot].ssid[..sn].copy_from_slice(&ssid[..sn]);
        self.saved[slot].ssid_len = sn as u8;
        self.saved[slot].pass[..pn].copy_from_slice(&pass[..pn]);
        self.saved[slot].pass_len = pn as u8;
    }

    fn forget_network(&mut self, ssid: &[u8]) {
        for s in &mut self.saved {
            if s.used && &s.ssid[..s.ssid_len as usize] == ssid {
                *s = SavedNet::empty();
            }
        }
    }

    fn find_saved_pass(&self, ssid: &[u8]) -> Option<([u8; MAX_PASS_LEN], usize)> {
        for s in &self.saved {
            if s.used && &s.ssid[..s.ssid_len as usize] == ssid {
                return Some((s.pass, s.pass_len as usize));
            }
        }
        None
    }

    fn connect_with_creds(&mut self, ssid: &[u8], pass: &[u8], hal: &mut dyn BoardHal) {
        let sn = ssid.len().min(MAX_SSID_LEN);
        let pn = pass.len().min(MAX_PASS_LEN);
        self.connected_ssid[..sn].copy_from_slice(&ssid[..sn]);
        self.connected_ssid_len = sn as u8;
        // Stage credentials as pending — only save once authentication actually succeeds!
        self.pending_ssid[..sn].copy_from_slice(&ssid[..sn]);
        self.pending_ssid_len = sn as u8;
        self.pending_pass[..pn].copy_from_slice(&pass[..pn]);
        self.pending_pass_len = pn as u8;
        self.has_pending_creds = true;
        self.saw_connecting = false;
        self.http_req_id = 0;
        self.net_msg_len = 0;

        let ssid_str = core::str::from_utf8(&ssid[..sn]).unwrap_or("WiFi");
        let pass_str = core::str::from_utf8(&pass[..pn]).unwrap_or("");
        hal.wifi_connect(ssid_str, pass_str);
    }

    pub fn update(
        &mut self,
        touch: TouchFrame,
        svc: &SystemServices,
        hal: &mut dyn BoardHal,
    ) -> WifiAction {
        // Commit pending credentials only upon confirmed connection; forget if rejected!
        if self.has_pending_creds {
            match svc.wifi_status.state {
                WifiState::Connecting => {
                    self.saw_connecting = true;
                }
                WifiState::Connected => {
                    let sn = self.pending_ssid_len as usize;
                    let pn = self.pending_pass_len as usize;
                    let ssid_copy = self.pending_ssid;
                    let pass_copy = self.pending_pass;
                    self.save_network(&ssid_copy[..sn], &pass_copy[..pn]);
                    self.has_pending_creds = false;
                    self.saw_connecting = false;
                }
                WifiState::Idle | WifiState::Off if self.saw_connecting => {
                    let sn = self.pending_ssid_len as usize;
                    let ssid_copy = self.pending_ssid;
                    self.forget_network(&ssid_copy[..sn]);
                    self.has_pending_creds = false;
                    self.saw_connecting = false;
                }
                _ => {}
            }
        }

        // Refresh discovered AP list periodically while radio is on
        if svc.wifi_on && svc.frame_count.is_multiple_of(12) {
            self.ap_count = hal.wifi_scan_results(&mut self.aps);
        }

        // Poll in-flight non-blocking host HTTP connectivity test
        if self.http_req_id != 0 {
            let mut resp_buf = [0u8; 96];
            let res = hal.http_poll(self.http_req_id, &mut resp_buf);
            match res.state {
                HttpState::Done => {
                    self.http_req_id = 0;
                    // Format `"200: <body_snippet>"`
                    let mut out = [b' '; 24];
                    let mut cbuf = [0u8; 10];
                    let code_s = fmt_u32(res.http_code as u32, &mut cbuf);
                    let mut pos = 0usize;
                    for &b in code_s {
                        if pos < 24 {
                            out[pos] = b;
                            pos += 1;
                        }
                    }
                    if pos + 2 < 24 {
                        out[pos] = b':';
                        out[pos + 1] = b' ';
                        pos += 2;
                    }
                    let blen = (res.body_len as usize).min(resp_buf.len());
                    for &b in &resp_buf[..blen] {
                        if pos >= 24 || b == b'\n' || b == b'\r' {
                            break;
                        }
                        if (0x20..=0x7E).contains(&b) {
                            out[pos] = b;
                            pos += 1;
                        }
                    }
                    self.set_net_msg(&out[..pos], res.http_code >= 200 && res.http_code < 400);
                }
                HttpState::Error => {
                    self.http_req_id = 0;
                    self.set_net_msg(b"NET OFFLINE", false);
                }
                HttpState::Pending => {}
                HttpState::Idle => {
                    self.http_req_id = 0;
                    self.net_msg_len = 0;
                }
            }
        }

        match self.view {
            WifiView::List => self.update_list(touch, svc, hal),
            WifiView::EnterSsid | WifiView::EnterPass => self.update_keyboard(touch, hal),
        }
    }

    fn update_list(
        &mut self,
        touch: TouchFrame,
        svc: &SystemServices,
        hal: &mut dyn BoardHal,
    ) -> WifiAction {
        match touch.event {
            InputEvent::SwipeRight | InputEvent::BootPressed => {
                return WifiAction::BackToSettings;
            }
            InputEvent::Tap { x, y } => {
                let tx = x as i32;
                let ty = y as i32;

                // Top header `< WI-FI`
                if ty < 76 {
                    return WifiAction::BackToSettings;
                }

                // Top action pill bar (y = 88..126): [ON/OFF] [SCAN] [+ ADD]
                if (86..=128).contains(&ty) {
                    if tx < 170 {
                        let next = !svc.wifi_on;
                        hal.wifi_set_enabled(next);
                        if next {
                            hal.wifi_scan_start();
                        } else {
                            self.ap_count = 0;
                            self.http_req_id = 0;
                            self.net_msg_len = 0;
                        }
                    } else if tx < 274 {
                        hal.wifi_scan_start();
                    } else {
                        // `+ ADD` -> open QWERTY keyboard for custom SSID
                        self.kb_len = 0;
                        self.kb_numbers = false;
                        self.kb_uppercase = true;
                        self.view = WifiView::EnterSsid;
                        hal.set_debug_label("AmideOS · Wi-Fi Keyboard");
                    }
                    return WifiAction::None;
                }

                // Bottom `TEST NET` pill (y = 364..410) when connected
                if (362..=414).contains(&ty) && svc.wifi_status.state == WifiState::Connected {
                    if self.http_req_id == 0 {
                        let req = hal.http_get("https://api.ipify.org");
                        if req != 0 {
                            self.http_req_id = req;
                            self.set_net_msg(b"FETCHING...", true);
                        }
                    }
                    return WifiAction::None;
                }

                // Tap one of the discovered AP cards (y = 136, 192, 248, 304; h = 48)
                if svc.wifi_on && (72..=394).contains(&tx) && (134..=354).contains(&ty) {
                    let idx = ((ty - 134) / 56) as usize;
                    if idx < self.ap_count {
                        let ap = self.aps[idx];
                        let ssid = ap.ssid_bytes();
                        if ap.auth_open {
                            // Open network (e.g. `Host_Bridge_WiFi` in emulator) -> 1-tap connect!
                            self.connect_with_creds(ssid, b"", hal);
                        } else if let Some((pass_arr, plen)) = self.find_saved_pass(ssid) {
                            // Saved WPA2 network -> 1-tap reconnect!
                            self.connect_with_creds(ssid, &pass_arr[..plen], hal);
                        } else {
                            // Secured WPA2 network -> open QWERTY keyboard for password!
                            let sn = ssid.len().min(32);
                            self.target_ssid[..sn].copy_from_slice(&ssid[..sn]);
                            self.target_ssid_len = sn as u8;
                            self.kb_len = 0;
                            self.kb_numbers = false;
                            self.kb_uppercase = false;
                            self.view = WifiView::EnterPass;
                            hal.set_debug_label("AmideOS · Wi-Fi Keyboard");
                        }
                    }
                }
            }
            _ => {}
        }
        WifiAction::None
    }

    fn update_keyboard(&mut self, touch: TouchFrame, hal: &mut dyn BoardHal) -> WifiAction {
        match touch.event {
            InputEvent::BootPressed => {
                self.view = WifiView::List;
                hal.set_debug_label("AmideOS · Wi-Fi");
                return WifiAction::None;
            }
            InputEvent::Tap { x, y } => {
                let tx = x as i32;
                let ty = y as i32;

                // Top header cancel
                if ty < 74 {
                    self.view = WifiView::List;
                    hal.set_debug_label("AmideOS · Wi-Fi");
                    return WifiAction::None;
                }

                // Row 0: 10 keys at y = 134..180, x0 = 44, step = 38
                if (130..=182).contains(&ty) {
                    let col = (tx - 44) / 38;
                    if (0..10).contains(&col) {
                        let row = if self.kb_numbers {
                            ROW0_NUM
                        } else {
                            ROW0_ALPHA
                        };
                        self.push_key(row[col as usize]);
                    }
                    return WifiAction::None;
                }

                // Row 1: 9 keys at y = 186..232, x0 = 54, step = 40
                if (184..=234).contains(&ty) {
                    let col = (tx - 54) / 40;
                    if (0..9).contains(&col) {
                        let row = if self.kb_numbers {
                            ROW1_NUM
                        } else {
                            ROW1_ALPHA
                        };
                        self.push_key(row[col as usize]);
                    }
                    return WifiAction::None;
                }

                // Row 2: [SHIFT] 7 keys [DEL] at y = 238..284
                if (236..=286).contains(&ty) {
                    if tx < 98 {
                        self.kb_uppercase = !self.kb_uppercase;
                    } else if tx >= 368 {
                        if self.kb_len > 0 {
                            self.kb_len -= 1;
                        }
                    } else {
                        let col = (tx - 100) / 38;
                        if (0..7).contains(&col) {
                            let row = if self.kb_numbers {
                                ROW2_NUM
                            } else {
                                ROW2_ALPHA
                            };
                            self.push_key(row[col as usize]);
                        }
                    }
                    return WifiAction::None;
                }

                // Bottom control row: [123/ABC] [SPACE] [NEXT/JOIN] at y = 294..342
                if (290..=348).contains(&ty) {
                    if tx < 160 {
                        self.kb_numbers = !self.kb_numbers;
                    } else if tx < 290 {
                        self.push_key(b' ');
                    } else {
                        // NEXT (SSID -> Pass) or JOIN (Connect!)
                        match self.view {
                            WifiView::EnterSsid => {
                                if self.kb_len > 0 {
                                    let sn = self.kb_len.min(MAX_SSID_LEN);
                                    self.target_ssid[..sn].copy_from_slice(&self.kb_buf[..sn]);
                                    self.target_ssid_len = sn as u8;
                                    self.kb_len = 0;
                                    self.kb_uppercase = false;
                                    self.view = WifiView::EnterPass;
                                }
                            }
                            WifiView::EnterPass => {
                                let sn = self.target_ssid_len as usize;
                                let ssid_copy = self.target_ssid;
                                let pass_copy = self.kb_buf;
                                let plen = self.kb_len;
                                self.connect_with_creds(&ssid_copy[..sn], &pass_copy[..plen], hal);
                                self.view = WifiView::List;
                                hal.set_debug_label("AmideOS · Wi-Fi");
                            }
                            WifiView::List => {}
                        }
                    }
                }
            }
            _ => {}
        }
        WifiAction::None
    }

    #[inline]
    fn push_key(&mut self, ch: u8) {
        let max_len = match self.view {
            WifiView::EnterSsid => MAX_SSID_LEN,
            WifiView::EnterPass => MAX_PASS_LEN,
            WifiView::List => return,
        };
        if self.kb_len >= max_len {
            return;
        }
        let out = if !self.kb_numbers && !self.kb_uppercase && ch.is_ascii_uppercase() {
            ch + 32
        } else {
            ch
        };
        self.kb_buf[self.kb_len] = out;
        self.kb_len += 1;
    }

    pub fn render_strip(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        // Pure AMOLED true black (#000000)
        canvas.clear(0);
        match self.view {
            WifiView::List => self.render_list(canvas, svc),
            WifiView::EnterSsid | WifiView::EnterPass => self.render_keyboard(canvas, svc),
        }
    }

    fn render_list(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        let col_green = rgb565(44, 218, 126);
        let col_cyan = rgb565(56, 198, 255);
        let col_blue = rgb565(64, 146, 255);
        let col_amber = rgb565(255, 174, 48);
        let col_red = rgb565(246, 74, 84);
        let col_white = rgb565(246, 250, 255);
        let col_dim = rgb565(132, 144, 166);
        let col_card = rgb565(22, 26, 36);

        // 1. Header `< WI-FI` + live connection status line
        draw_text_centered(canvas, CX, 38, b"< WI-FI", 2, col_green);

        match svc.wifi_status.state {
            WifiState::Connected => {
                let ip = svc.wifi_status.ip;
                let mut line = [b' '; 24];
                let mut pos = 0usize;
                for &b in b"IP " {
                    line[pos] = b;
                    pos += 1;
                }
                for (i, &oct) in ip.iter().enumerate() {
                    let mut obuf = [0u8; 10];
                    let s = fmt_u32(oct as u32, &mut obuf);
                    for &b in s {
                        if pos < 24 {
                            line[pos] = b;
                            pos += 1;
                        }
                    }
                    if i < 3 && pos < 24 {
                        line[pos] = b'.';
                        pos += 1;
                    }
                }
                draw_text_centered(canvas, CX, 62, &line[..pos], 2, col_green);
            }
            WifiState::Connecting => {
                draw_text_centered(canvas, CX, 62, b"CONNECTING...", 2, col_amber);
            }
            WifiState::Scanning => {
                draw_text_centered(canvas, CX, 62, b"SCANNING...", 2, col_cyan);
            }
            WifiState::Idle => {
                draw_text_centered(canvas, CX, 62, b"SELECT NETWORK", 2, col_dim);
            }
            WifiState::Off => {
                draw_text_centered(canvas, CX, 62, b"RADIO OFF", 2, col_dim);
            }
        }

        // 2. Top control pills: [ON/OFF] [SCAN] [+ ADD] at y = 88..122
        if canvas.y1() > 86 && canvas.y0 < 126 {
            fill_rounded_rect(
                canvas,
                76,
                88,
                88,
                32,
                14,
                if svc.wifi_on { col_green } else { col_card },
            );
            draw_text_centered(
                canvas,
                120,
                97,
                if svc.wifi_on { b"ON" } else { b"OFF" },
                2,
                if svc.wifi_on { 0 } else { col_white },
            );

            fill_rounded_rect(canvas, 174, 88, 92, 32, 14, col_card);
            draw_text_centered(canvas, 220, 97, b"SCAN", 2, col_cyan);

            fill_rounded_rect(canvas, 276, 88, 114, 32, 14, col_card);
            draw_text_centered(canvas, 333, 97, b"+ ADD", 2, col_blue);
        }

        // 3. Discovered AP rows (up to 4 cards at y = 136, 192, 248, 304)
        if !svc.wifi_on {
            draw_text_centered(canvas, CX, 224, b"TAP ON TO SCAN", 2, col_dim);
        } else if self.ap_count == 0 {
            draw_text_centered(canvas, CX, 224, b"SEARCHING APS...", 2, col_dim);
        } else {
            for i in 0..self.ap_count {
                let y = 136 + (i as i32) * 56;
                if y + 48 < canvas.y0 || y >= canvas.y1() {
                    continue;
                }
                let ap = &self.aps[i];
                let ssid = ap.ssid_bytes();
                let is_conn = svc.wifi_status.state == WifiState::Connected
                    && self.connected_ssid_len > 0
                    && &self.connected_ssid[..self.connected_ssid_len as usize] == ssid;

                let card_col = if is_conn {
                    rgb565(18, 44, 34)
                } else {
                    col_card
                };
                fill_rounded_rect(canvas, 74, y, 318, 48, 14, card_col);

                // Signal strength 3-bar indicator on left
                let bars = if ap.rssi_dbm > -50 {
                    3
                } else if ap.rssi_dbm > -68 {
                    2
                } else {
                    1
                };
                let bar_col = if is_conn {
                    col_green
                } else if bars == 3 {
                    col_cyan
                } else {
                    col_amber
                };
                for b in 0..3 {
                    let bh = 6 + b * 5;
                    let bx = 88 + b * 6;
                    let by = y + 34 - bh;
                    let col = if b < bars {
                        bar_col
                    } else {
                        rgb565(46, 52, 66)
                    };
                    fill_rounded_rect(canvas, bx, by, 4, bh, 1, col);
                }

                // Truncated SSID (max 16 chars fit cleanly with badge)
                let show_len = ssid.len().min(16);
                draw_text(canvas, 114, y + 17, &ssid[..show_len], 2, col_white);

                // Right badge: OK / OPEN / WPA2
                let (badge, bcol): (&[u8], u16) = if is_conn {
                    (b"OK", col_green)
                } else if ap.auth_open {
                    (b"OPEN", col_cyan)
                } else {
                    (b"WPA2", col_amber)
                };
                let bw = (badge.len() as i32) * 12;
                draw_text(canvas, 378 - bw, y + 17, badge, 2, bcol);
            }
        }

        // 4. Bottom live Host-Internet HTTP test pill (when connected)
        if canvas.y1() > 364 && canvas.y0 < 410 && svc.wifi_status.state == WifiState::Connected {
            let (pill_bg, txt_col) = if self.http_req_id != 0 {
                (rgb565(24, 40, 64), col_cyan)
            } else if self.net_msg_len > 0 {
                if self.net_ok {
                    (rgb565(18, 52, 36), col_green)
                } else {
                    (rgb565(56, 20, 24), col_red)
                }
            } else {
                (col_blue, 0)
            };
            fill_rounded_rect(canvas, CX - 118, 368, 236, 34, 17, pill_bg);
            if self.net_msg_len > 0 {
                draw_text_centered(
                    canvas,
                    CX,
                    378,
                    &self.net_msg[..self.net_msg_len],
                    2,
                    txt_col,
                );
            } else {
                draw_text_centered(canvas, CX, 378, b"TEST HOST NET", 2, txt_col);
            }
        }
    }

    fn render_keyboard(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        let col_key = rgb565(34, 40, 52);
        let col_spec = rgb565(48, 56, 74);
        let col_blue = rgb565(56, 156, 255);
        let col_green = rgb565(44, 218, 126);
        let col_white = rgb565(246, 250, 255);
        let col_dim = rgb565(136, 148, 170);

        // 1. Header (`< CANCEL` + context title)
        let title: &[u8] = match self.view {
            WifiView::EnterSsid => b"< SSID",
            _ => b"< PASSWORD",
        };
        draw_text_centered(canvas, CX, 42, title, 2, col_blue);

        // 2. Live input box (`y = 74..118`)
        if canvas.y1() > 72 && canvas.y0 < 122 {
            fill_rounded_rect(canvas, 76, 76, 314, 40, 14, rgb565(18, 22, 32));
            let mut disp = [b' '; 22];
            let max_vis = 20;
            let start = self.kb_len.saturating_sub(max_vis);
            let slice = &self.kb_buf[start..self.kb_len];
            let n = slice.len();
            if self.view == WifiView::EnterPass {
                // Mask password characters as `*` so credentials are never shown in cleartext
                for item in disp.iter_mut().take(n) {
                    *item = b'*';
                }
            } else {
                disp[..n].copy_from_slice(slice);
            }
            let show_cursor = (svc.frame_count / 20).is_multiple_of(2);
            let total = if show_cursor && n < 21 {
                disp[n] = b'_';
                n + 1
            } else {
                n
            };
            if total == 0 {
                let hint: &[u8] = if self.view == WifiView::EnterSsid {
                    b"TYPE WIFI NAME"
                } else {
                    b"TYPE PASSWORD"
                };
                draw_text_centered(canvas, CX, 89, hint, 2, col_dim);
            } else {
                draw_text(canvas, 92, 89, &disp[..total], 2, col_white);
            }
        }

        // 3. Row 0: 10 keys (`y = 134..180`)
        if canvas.y1() > 132 && canvas.y0 < 182 {
            let row = if self.kb_numbers {
                ROW0_NUM
            } else {
                ROW0_ALPHA
            };
            for (i, &ch) in row.iter().enumerate() {
                let kx = 44 + (i as i32) * 38;
                fill_rounded_rect(canvas, kx, 134, 34, 46, 8, col_key);
                draw_text_centered(canvas, kx + 17, 150, &[ch], 2, col_white);
            }
        }

        // 4. Row 1: 9 keys (`y = 186..232`)
        if canvas.y1() > 184 && canvas.y0 < 234 {
            let row = if self.kb_numbers {
                ROW1_NUM
            } else {
                ROW1_ALPHA
            };
            for (i, &ch) in row.iter().enumerate() {
                let kx = 54 + (i as i32) * 40;
                fill_rounded_rect(canvas, kx, 186, 36, 46, 8, col_key);
                draw_text_centered(canvas, kx + 18, 202, &[ch], 2, col_white);
            }
        }

        // 5. Row 2: [SHIFT] + 7 keys + [DEL] (`y = 238..284`)
        if canvas.y1() > 236 && canvas.y0 < 286 {
            let sh_col = if self.kb_uppercase && !self.kb_numbers {
                col_blue
            } else {
                col_spec
            };
            fill_rounded_rect(canvas, 46, 238, 48, 46, 10, sh_col);
            draw_text_centered(canvas, 70, 254, b"^", 2, col_white);

            let row = if self.kb_numbers {
                ROW2_NUM
            } else {
                ROW2_ALPHA
            };
            for (i, &ch) in row.iter().enumerate() {
                let kx = 100 + (i as i32) * 38;
                fill_rounded_rect(canvas, kx, 238, 34, 46, 8, col_key);
                draw_text_centered(canvas, kx + 17, 254, &[ch], 2, col_white);
            }

            fill_rounded_rect(canvas, 370, 238, 48, 46, 10, col_spec);
            draw_text_centered(canvas, 394, 254, b"<", 2, col_white);
        }

        // 6. Bottom control row: [123/ABC] [SPACE] [NEXT/JOIN] (`y = 294..338`)
        if canvas.y1() > 292 && canvas.y0 < 342 {
            fill_rounded_rect(canvas, 84, 294, 72, 42, 14, col_spec);
            draw_text_centered(
                canvas,
                120,
                308,
                if self.kb_numbers { b"ABC" } else { b"123" },
                2,
                col_white,
            );

            fill_rounded_rect(canvas, 164, 294, 122, 42, 14, col_key);
            draw_text_centered(canvas, 225, 308, b"SPACE", 2, col_dim);

            let ok_lbl: &[u8] = if self.view == WifiView::EnterSsid {
                b"NEXT"
            } else {
                b"JOIN"
            };
            fill_rounded_rect(canvas, 294, 294, 88, 42, 14, col_green);
            draw_text_centered(canvas, 338, 308, ok_lbl, 2, 0);
        }

        // Target SSID hint at bottom when entering password
        if self.view == WifiView::EnterPass && self.target_ssid_len > 0 && canvas.y1() > 350 {
            let n = (self.target_ssid_len as usize).min(18);
            draw_text_centered(canvas, CX, 358, &self.target_ssid[..n], 2, col_dim);
        }
    }
}

impl Default for WifiApp {
    fn default() -> Self {
        Self::new()
    }
}
