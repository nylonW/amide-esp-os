//! Clean minimalist geometric vector-capsule large clock digits + crisp 5×7 UI font.

use super::draw::draw_capsule_aa;
use super::StripCanvas;

/// Draw a sleek modern minimalist geometric digit (`0..=9`) built from anti-aliased rounded capsules.
/// Looks ultra-crisp at large watch sizes (e.g. `w = 56, h = 96, stroke = 10`) on 466×466 AMOLED!
#[allow(clippy::too_many_arguments)]
pub fn draw_geometric_digit(
    canvas: &mut StripCanvas<'_>,
    digit: u8,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    half_w_q2: i32,
    color: u16,
) {
    // Early vertical strip reject
    if y + h + 8 < canvas.y0 || y - 8 >= canvas.y1() {
        return;
    }

    // 7-segment bitmask (a=top, b=top-right, c=bot-right, d=bot, e=bot-left, f=top-left, g=mid)
    let mask: u8 = match digit {
        0 => 0b011_1111,
        1 => 0b000_0110,
        2 => 0b101_1011,
        3 => 0b100_1111,
        4 => 0b110_0110,
        5 => 0b110_1101,
        6 => 0b111_1101,
        7 => 0b000_0111,
        8 => 0b111_1111,
        9 => 0b110_1111,
        _ => 0,
    };

    let x_l = x + 6;
    let x_r = x + w - 6;
    let y_t = y + 6;
    let y_m = y + h / 2;
    let y_b = y + h - 6;
    let gap = 5;

    // Top (a)
    if (mask & 0b000_0001) != 0 {
        draw_capsule_aa(canvas, x_l + gap, y_t, x_r - gap, y_t, half_w_q2, color, 31);
    }
    // Top-right (b)
    if (mask & 0b000_0010) != 0 {
        draw_capsule_aa(canvas, x_r, y_t + gap, x_r, y_m - gap, half_w_q2, color, 31);
    }
    // Bottom-right (c)
    if (mask & 0b000_0100) != 0 {
        draw_capsule_aa(canvas, x_r, y_m + gap, x_r, y_b - gap, half_w_q2, color, 31);
    }
    // Bottom (d)
    if (mask & 0b000_1000) != 0 {
        draw_capsule_aa(canvas, x_l + gap, y_b, x_r - gap, y_b, half_w_q2, color, 31);
    }
    // Bottom-left (e)
    if (mask & 0b001_0000) != 0 {
        draw_capsule_aa(canvas, x_l, y_m + gap, x_l, y_b - gap, half_w_q2, color, 31);
    }
    // Top-left (f)
    if (mask & 0b010_0000) != 0 {
        draw_capsule_aa(canvas, x_l, y_t + gap, x_l, y_m - gap, half_w_q2, color, 31);
    }
    // Middle (g)
    if (mask & 0b100_0000) != 0 {
        draw_capsule_aa(canvas, x_l + gap, y_m, x_r - gap, y_m, half_w_q2, color, 31);
    }
}

/// Compact 5×7 ASCII font for minimalist date, battery, and status micro-labels.
pub fn glyph_5x7(ch: u8) -> [u8; 7] {
    match ch {
        b'0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        b'1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        b'2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        b'3' => [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E],
        b'4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        b'5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        b'6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        b'7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        b'8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        b'9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        b':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        b'.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x06],
        b'-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        b'<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        b'>' => [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10],
        b'%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        b'+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        b'/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        b'!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        b'_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        b'@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        b'#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        b'$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        b'&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        b'*' => [0x00, 0x0A, 0x04, 0x1F, 0x04, 0x0A, 0x00],
        b'?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        b'=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        b'^' => [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00],
        b'\xF8' => [0x0C, 0x12, 0x12, 0x0C, 0x00, 0x00, 0x00], // degree symbol (°)
        b'A' | b'a' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        b'B' | b'b' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        b'C' | b'c' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        b'D' | b'd' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        b'E' | b'e' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        b'F' | b'f' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        b'G' | b'g' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        b'H' | b'h' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        b'I' | b'i' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        b'J' | b'j' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        b'K' | b'k' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        b'L' | b'l' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        b'M' | b'm' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        b'N' | b'n' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        b'O' | b'o' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        b'P' | b'p' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        b'Q' | b'q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        b'R' | b'r' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        b'S' | b's' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        b'T' | b't' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        b'U' | b'u' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        b'V' | b'v' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        b'W' | b'w' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        b'X' | b'x' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        b'Y' | b'y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        b'Z' | b'z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        _ => [0x00; 7],
    }
}

/// Draw crisp clipped ASCII text centered horizontally at `cx`.
pub fn draw_text_centered(
    canvas: &mut StripCanvas<'_>,
    cx: i32,
    y: i32,
    text: &[u8],
    scale: i32,
    color: u16,
) {
    let total_w = (text.len() as i32) * 6 * scale - scale;
    draw_text(canvas, cx - total_w / 2, y, text, scale, color);
}

pub fn draw_text(
    canvas: &mut StripCanvas<'_>,
    x: i32,
    y: i32,
    text: &[u8],
    scale: i32,
    color: u16,
) {
    if y + 7 * scale <= canvas.y0 || y >= canvas.y1() {
        return;
    }
    for (ci, &ch) in text.iter().enumerate() {
        let gx = x + (ci as i32) * 6 * scale;
        if gx + 5 * scale <= canvas.x0 || gx >= canvas.x1() {
            continue;
        }
        let rows = glyph_5x7(ch);
        for (ry, &mask) in rows.iter().enumerate() {
            if mask == 0 {
                continue;
            }
            let py0 = y + (ry as i32) * scale;
            let py1 = py0 + scale;
            if py1 <= canvas.y0 || py0 >= canvas.y1() {
                continue;
            }
            // Merge contiguous horizontal lit bits in this glyph row into clipped spans (`fill_hline`)
            let mut rx = 0i32;
            while rx < 5 {
                if (mask & (1 << (4 - rx))) == 0 {
                    rx += 1;
                    continue;
                }
                let run_start = rx;
                while rx < 5 && (mask & (1 << (4 - rx))) != 0 {
                    rx += 1;
                }
                let sx0 = gx + run_start * scale;
                let sx1 = gx + rx * scale;
                for py in py0.max(canvas.y0)..py1.min(canvas.y1()) {
                    canvas.fill_hline(sx0, sx1, py, color);
                }
            }
        }
    }
}

pub fn fmt_2d(n: u8) -> [u8; 2] {
    [b'0' + (n / 10) % 10, b'0' + (n % 10)]
}

/// Format an unsigned integer into `buf`, returning the populated slice length.
pub fn fmt_u32(mut n: u32, buf: &mut [u8; 10]) -> &[u8] {
    if n == 0 {
        buf[0] = b'0';
        return &buf[..1];
    }
    let mut i = 10usize;
    while n > 0 && i > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    &buf[i..10]
}
