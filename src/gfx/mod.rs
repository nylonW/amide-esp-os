//! Zero-allocation 60 FPS Ping-Pong Strip Compositor for Chipone CO5300 (466×466 AMOLED).
//!
//! Uses two 32-row Internal SRAM DMA buffers (`2 × 466 × 32 × 2 = 59.6 KB`), clips every strip
//! horizontally to the circular AMOLED aperture, and overlaps CPU rendering with async QSPI DMA.

pub mod draw;
pub mod font;
pub mod math;

use waveshare_175c_hal::color::{blend_rgb565_5bit, circle_row_span_even};
use waveshare_175c_hal::hw::{DISPLAY_HEIGHT, DISPLAY_WIDTH};
use waveshare_175c_hal::types::MemoryRegion;
use waveshare_175c_hal::BoardHal;

pub const STRIP_H: usize = 32;
const STRIP_BYTES: usize = (DISPLAY_WIDTH as usize) * STRIP_H * 2;
const NUM_STRIPS: usize = (DISPLAY_HEIGHT as usize).div_ceil(STRIP_H); // 15 strips

#[derive(Clone, Copy)]
struct StripWindow {
    y0: u16,
    h: u16,
    min_x: u16,
    w: u16,
}

impl StripWindow {
    const fn empty() -> Self {
        Self {
            y0: 0,
            h: 0,
            min_x: 0,
            w: 0,
        }
    }
}

pub struct StripCompositor {
    strips: [[u8; STRIP_BYTES]; 2],
    windows: [StripWindow; NUM_STRIPS],
    windows_ready: bool,
}

impl StripCompositor {
    pub const fn new() -> Self {
        Self {
            strips: [[0u8; STRIP_BYTES]; 2],
            windows: [StripWindow::empty(); NUM_STRIPS],
            windows_ready: false,
        }
    }

    /// Precompute the 15 tight even-aligned circular strip windows once at boot.
    pub fn init(&mut self) {
        let mut y0: u16 = 0;
        for win in &mut self.windows {
            if y0 >= DISPLAY_HEIGHT {
                *win = StripWindow::empty();
                continue;
            }
            let h = (DISPLAY_HEIGHT - y0).min(STRIP_H as u16);
            let (mut min_x, mut max_x) = (DISPLAY_WIDTH, 0u16);
            for dy in 0..h {
                let (lx0, lx1) = circle_row_span_even(y0 + dy);
                if lx0 < min_x {
                    min_x = lx0;
                }
                if lx1 > max_x {
                    max_x = lx1;
                }
            }
            let w = max_x.saturating_sub(min_x);
            *win = StripWindow { y0, h, min_x, w };
            y0 += h;
        }
        self.windows_ready = true;
    }

    /// Render a complete 466×466 frame band-by-band with circular clipping & async ping-pong DMA.
    pub fn render_frame<F>(&mut self, hal: &mut dyn BoardHal, mut draw_strip: F)
    where
        F: FnMut(&mut StripCanvas<'_>),
    {
        if !self.windows_ready {
            self.init();
        }
        let mut strip_idx = 0usize;

        for win in self.windows {
            if win.w == 0 || win.h == 0 {
                continue;
            }

            let byte_len = (win.w as usize) * (win.h as usize) * 2;
            let buf = &mut self.strips[strip_idx][..byte_len];

            {
                let mut canvas = StripCanvas {
                    buf,
                    x0: win.min_x as i32,
                    y0: win.y0 as i32,
                    w: win.w as i32,
                    h: win.h as i32,
                };
                draw_strip(&mut canvas);
            }

            // Stream asynchronously from Internal SRAM while Core 0 renders the other ping-pong buffer!
            hal.display_flush_rect(
                win.min_x,
                win.y0,
                win.w,
                win.h,
                buf,
                MemoryRegion::InternalSram,
                true,
            );
            strip_idx ^= 1;
        }

        hal.display_wait_dma_done();
    }
}

impl Default for StripCompositor {
    fn default() -> Self {
        Self::new()
    }
}

/// Active strip drawing surface clipped to `(x0..x0+w, y0..y0+h)` in global 466×466 screen coordinates.
pub struct StripCanvas<'a> {
    pub buf: &'a mut [u8],
    pub x0: i32,
    pub y0: i32,
    pub w: i32,
    pub h: i32,
}

impl<'a> StripCanvas<'a> {
    #[inline(always)]
    pub fn y1(&self) -> i32 {
        self.y0 + self.h
    }

    #[inline(always)]
    pub fn x1(&self) -> i32 {
        self.x0 + self.w
    }

    /// Ultra-fast 32-bit word fill of the entire strip (~1.5 Xtensa cycles/pixel).
    /// Falls back cleanly to pixel-pair writes if the backing slice starts on an odd byte address.
    #[inline]
    pub fn clear(&mut self, rgb565_col: u16) {
        if rgb565_col == 0 {
            // Pure AMOLED black (#000000): memset zero!
            self.buf.fill(0);
            return;
        }
        let be = rgb565_col.to_be_bytes();
        if !(self.buf.as_ptr() as usize).is_multiple_of(2) {
            for px in self.buf.as_chunks_mut::<2>().0 {
                px[0] = be[0];
                px[1] = be[1];
            }
            return;
        }
        let pair = u32::from_ne_bytes([be[0], be[1], be[0], be[1]]);
        let (prefix, words, suffix) = unsafe { self.buf.align_to_mut::<u32>() };
        for b in prefix.as_chunks_mut::<2>().0 {
            b[0] = be[0];
            b[1] = be[1];
        }
        for w in words.iter_mut() {
            *w = pair;
        }
        for b in suffix.as_chunks_mut::<2>().0 {
            b[0] = be[0];
            b[1] = be[1];
        }
    }

    #[inline(always)]
    pub fn set_px(&mut self, x: i32, y: i32, color: u16) {
        if x < self.x0 || x >= self.x1() || y < self.y0 || y >= self.y1() {
            return;
        }
        let off = (((y - self.y0) * self.w + (x - self.x0)) as usize) * 2;
        let be = color.to_be_bytes();
        self.buf[off] = be[0];
        self.buf[off + 1] = be[1];
    }

    /// Fast 5-bit alpha-blended pixel (`alpha5` in `0..=31`, 0 = transparent, 31 = opaque).
    #[inline(always)]
    pub fn blend_px(&mut self, x: i32, y: i32, color: u16, alpha5: u8) {
        if alpha5 == 0 || x < self.x0 || x >= self.x1() || y < self.y0 || y >= self.y1() {
            return;
        }
        let off = (((y - self.y0) * self.w + (x - self.x0)) as usize) * 2;
        let out = if alpha5 >= 31 {
            color
        } else {
            let bg = u16::from_be_bytes([self.buf[off], self.buf[off + 1]]);
            blend_rgb565_5bit(bg, color, alpha5)
        };
        let be = out.to_be_bytes();
        self.buf[off] = be[0];
        self.buf[off + 1] = be[1];
    }

    /// Fast clipped horizontal span fill.
    #[inline]
    pub fn fill_hline(&mut self, x_start: i32, x_end_excl: i32, y: i32, color: u16) {
        if y < self.y0 || y >= self.y1() {
            return;
        }
        let sx0 = x_start.max(self.x0);
        let sx1 = x_end_excl.min(self.x1());
        if sx1 <= sx0 {
            return;
        }
        let be = color.to_be_bytes();
        let row_base = ((y - self.y0) * self.w) as usize;
        let mut off = (row_base + (sx0 - self.x0) as usize) * 2;
        let end = (row_base + (sx1 - self.x0) as usize) * 2;
        while off < end {
            self.buf[off] = be[0];
            self.buf[off + 1] = be[1];
            off += 2;
        }
    }
}
