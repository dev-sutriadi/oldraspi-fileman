//! Framebuffer CPU, teks (fontdue) dan konversi ke format piksel server X (16/24/32 bpp).
use ruztpi_bidi::{is_mark, is_needed, layout, visual, Base};
use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;

pub const FACE: u32 = 0xced7c5;
pub const HI: u32 = 0xffffff;
pub const SH: u32 = 0x73866b;
pub const DK: u32 = 0x000000;
pub const NAVY: u32 = 0x296931;
pub const FONT_PX: f32 = 11.0;

pub struct Fb {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Fb {
    pub fn new(w: i32, h: i32) -> Fb {
        let (w, h) = (w.max(1), h.max(1));
        Fb { w, h, px: vec![FACE; (w * h) as usize] }
    }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let (x0, x1) = (x.max(0), (x + w).min(self.w));
        let (y0, y1) = (y.max(0), (y + h).min(self.h));
        if x1 <= x0 {
            return;
        }
        for yy in y0..y1 {
            let r = (yy * self.w) as usize;
            self.px[r + x0 as usize..r + x1 as usize].fill(c);
        }
    }
    pub fn put(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }
    pub fn blend(&mut self, x: i32, y: i32, a: u8, c: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a == 0 {
            return;
        }
        let d = &mut self.px[(y * self.w + x) as usize];
        let a = a as u32;
        let mix = |s: u32, t: u32| (s * a + t * (255 - a)) / 255;
        *d = mix(c >> 16 & 255, *d >> 16 & 255) << 16 | mix(c >> 8 & 255, *d >> 8 & 255) << 8 | mix(c & 255, *d & 255);
    }
    /// Bingkai 1 piksel: `tl` untuk sisi atas/kiri, `br` untuk bawah/kanan.
    pub fn bevel(&mut self, x: i32, y: i32, w: i32, h: i32, tl: u32, br: u32) {
        self.rect(x, y, w, 1, tl);
        self.rect(x, y, 1, h, tl);
        self.rect(x, y + h - 1, w, 1, br);
        self.rect(x + w - 1, y, 1, h, br);
    }
    /// Tombol timbul gaya NT (2 piksel).
    pub fn raised(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.bevel(x, y, w, h, HI, DK);
        self.bevel(x + 1, y + 1, w - 2, h - 2, FACE, SH);
    }
    /// Kolom isian tenggelam gaya NT (2 piksel).
    pub fn sunken(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.bevel(x, y, w, h, SH, HI);
        self.bevel(x + 1, y + 1, w - 2, h - 2, DK, FACE);
    }
    pub fn sunken1(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.bevel(x, y, w, h, SH, HI);
    }
    /// Garis pemisah "etched" 2 piksel.
    pub fn etched_h(&mut self, x: i32, y: i32, w: i32) {
        self.rect(x, y, w, 1, SH);
        self.rect(x, y + 1, w, 1, HI);
    }
    pub fn dotted(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for i in 0..w {
            if i % 2 == 0 {
                self.put(x + i, y, c);
                self.put(x + i, y + h - 1, c);
            }
        }
        for j in 0..h {
            if j % 2 == 0 {
                self.put(x, y + j, c);
                self.put(x + w - 1, y + j, c);
            }
        }
    }
    pub fn line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: u32) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let mut err = dx + dy;
        loop {
            self.put(x0, y0, c);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }
}

pub struct Ui {
    font: Font,
    cache: HashMap<char, (Metrics, Vec<u8>)>,
}

impl Ui {
    pub fn new() -> Ui {
        Ui::load().unwrap_or_else(|| {
            eprintln!("rfm: font DejaVu Sans tidak ditemukan");
            std::process::exit(1);
        })
    }
    /// Memuat font DejaVu Sans; `None` bila tidak terpasang (dipakai tes agar bisa dilewati).
    pub fn load() -> Option<Ui> {
        Some(Ui { font: load_font()?, cache: HashMap::new() })
    }
    fn glyph(&mut self, ch: char) -> &(Metrics, Vec<u8>) {
        let f = &self.font;
        self.cache.entry(ch).or_insert_with(|| f.rasterize(ch, FONT_PX))
    }
    pub fn width(&mut self, s: &str) -> i32 {
        visual(s).chars().filter(|&c| !is_mark(c)).map(|c| self.glyph(c).0.advance_width.round() as i32).sum()
    }
    /// Teks pada garis dasar `base`, dipotong di `maxw`. Mengembalikan lebar terpakai.
    pub fn text(&mut self, fb: &mut Fb, x: i32, base: i32, s: &str, c: u32, maxw: i32) -> i32 {
        self.text_style(fb, x, base, s, c, maxw, false)
    }
    /// Seperti `text`; `italic` memiringkan huruf (geser per baris, sekitar 14 derajat) untuk menandai symlink.
    pub fn text_style(&mut self, fb: &mut Fb, x: i32, base: i32, s: &str, c: u32, maxw: i32, italic: bool) -> i32 {
        self.text_cells(fb, x, base, s, c, maxw, italic, None)
    }
    /// Teks dengan bagian terpilih (byte `a..b` dari `s`) dalam warna `fg` di atas latar `bg`
    /// setinggi `h` mulai dari `top`.
    #[allow(clippy::too_many_arguments)]
    pub fn text_selected(&mut self, fb: &mut Fb, x: i32, base: i32, s: &str, c: u32, maxw: i32, sel: Sel) -> i32 {
        self.text_cells(fb, x, base, s, c, maxw, false, Some(sel))
    }
    #[allow(clippy::too_many_arguments)]
    fn text_cells(&mut self, fb: &mut Fb, x: i32, base: i32, s: &str, c: u32, maxw: i32, italic: bool, sel: Option<Sel>) -> i32 {
        // A right-to-left name is cut at its end before it is put in drawing order.
        let mut end = s.len();
        if is_needed(s) {
            while end > 0 && self.width(&s[..end]) > maxw {
                end = s[..end].char_indices().next_back().map_or(0, |c| c.0);
            }
        }
        let cells = layout(&s[..end], Base::Ltr);
        let chosen = |at: usize| sel.is_some_and(|k| at >= k.from && at < k.to);
        if let Some(k) = sel {
            let mut pen = 0;
            for cell in &cells {
                if is_mark(cell.ch) {
                    continue;
                }
                let adv = self.glyph(cell.ch).0.advance_width.round() as i32;
                if pen + adv > maxw {
                    break;
                }
                if chosen(cell.at) {
                    fb.rect(x + pen, k.top, adv, k.h, k.bg);
                }
                pen += adv;
            }
        }
        let mut pen = 0;
        // The width of the letter a mark goes over.
        let mut under = 0;
        for cell in &cells {
            let ch = cell.ch;
            let color = if chosen(cell.at) { sel.map_or(c, |k| k.fg) } else { c };
            let (m, bm) = self.glyph(ch);
            // Marks are centred on their letter and take no room of their own.
            let (left, adv) = if is_mark(ch) {
                (-(under + m.width as i32) / 2 - m.xmin, 0)
            } else {
                (0, m.advance_width.round() as i32)
            };
            if adv > 0 {
                under = adv;
            }
            if pen + adv > maxw {
                break;
            }
            let gx = x + pen + left + m.xmin;
            let gy = base - m.height as i32 - m.ymin;
            for row in 0..m.height {
                // tinggi baris di atas garis dasar menentukan geseran miring
                let shear = if italic { (m.height as i32 + m.ymin - row as i32) / 4 } else { 0 };
                for col in 0..m.width {
                    fb.blend(gx + col as i32 + shear, gy + row as i32, bm[row * m.width + col], color);
                }
            }
            pen += adv;
        }
        pen
    }
    /// Kotak setiap huruf (tanpa tanda) dalam urutan gambar, untuk kursor dan klik.
    pub fn spans(&mut self, s: &str) -> Vec<Span> {
        let mut pen = 0;
        let mut out = Vec::new();
        for cell in layout(s, Base::Ltr) {
            if is_mark(cell.ch) {
                continue;
            }
            let w = self.glyph(cell.ch).0.advance_width.round() as i32;
            out.push(Span { at: cell.at, rtl: cell.rtl, x: pen, w });
            pen += w;
        }
        out
    }
    pub fn text_right(&mut self, fb: &mut Fb, right: i32, base: i32, s: &str, c: u32, maxw: i32) {
        let w = self.width(s).min(maxw);
        self.text(fb, right - w, base, s, c, maxw);
    }
}

fn load_font() -> Option<Font> {
    let paths = [
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ];
    for p in paths {
        if let Ok(b) = std::fs::read(p) {
            if let Ok(f) = Font::from_bytes(b, FontSettings::default()) {
                return Some(f);
            }
        }
    }
    None
}

/// Format piksel server X: dibaca dari pixmap_formats dan visual root, supaya jalan di 16/24/32 bpp.
#[derive(Clone, Copy)]
pub struct Out {
    pub depth: u8,
    pub bpp: u8,
    pub pad: u8,
    pub rmask: u32,
    pub gmask: u32,
    pub bmask: u32,
    pub msb_first: bool,
}

impl Out {
    pub fn detect(conn: &impl Connection, sn: usize) -> Out {
        let setup = conn.setup();
        let screen = &setup.roots[sn];
        let depth = screen.root_depth;
        let (bpp, pad) = setup
            .pixmap_formats
            .iter()
            .find(|f| f.depth == depth)
            .map(|f| (f.bits_per_pixel, f.scanline_pad))
            .unwrap_or((32, 32));
        let vis = screen
            .allowed_depths
            .iter()
            .flat_map(|d| d.visuals.iter())
            .find(|v| v.visual_id == screen.root_visual);
        let (r, g, b) = vis.map(|v| (v.red_mask, v.green_mask, v.blue_mask)).unwrap_or((0xff0000, 0xff00, 0xff));
        Out { depth, bpp, pad, rmask: r, gmask: g, bmask: b, msb_first: setup.image_byte_order == ImageOrder::MSB_FIRST }
    }
    /// Kanal 8-bit ke posisi dan lebar bit mask-nya.
    pub fn pack(c: u32, mask: u32) -> u32 {
        if mask == 0 {
            return 0;
        }
        let sh = mask.trailing_zeros();
        let bits = (mask >> sh).count_ones();
        ((c >> (8 - bits.min(8))) << sh) & mask
    }
    pub fn row_bytes(&self, w: usize) -> usize {
        let pad = (self.pad as usize).max(8);
        (w * self.bpp as usize + pad - 1) / pad * pad / 8
    }
    pub fn convert_row(&self, src: &[u32], out: &mut Vec<u8>) {
        let start = out.len();
        for &p in src {
            let v = Self::pack(p >> 16 & 255, self.rmask) | Self::pack(p >> 8 & 255, self.gmask) | Self::pack(p & 255, self.bmask);
            match self.bpp {
                32 => out.extend_from_slice(&if self.msb_first { v.to_be_bytes() } else { v.to_le_bytes() }),
                24 => {
                    let b = v.to_le_bytes();
                    if self.msb_first {
                        out.extend_from_slice(&[b[2], b[1], b[0]])
                    } else {
                        out.extend_from_slice(&b[..3])
                    }
                }
                _ => {
                    let h = v as u16;
                    out.extend_from_slice(&if self.msb_first { h.to_be_bytes() } else { h.to_le_bytes() })
                }
            }
        }
        out.resize(start + self.row_bytes(src.len()), 0);
    }
}

pub fn present(conn: &impl Connection, win: u32, gc: u32, fb: &Fb, o: Out, maxreq: usize) -> Result<(), Box<dyn std::error::Error>> {
    let rowb = o.row_bytes(fb.w as usize);
    let rows = ((maxreq.saturating_sub(64)) / rowb).clamp(1, fb.h as usize);
    let mut y = 0usize;
    let mut data = Vec::with_capacity(rows * rowb);
    while y < fb.h as usize {
        let n = rows.min(fb.h as usize - y);
        data.clear();
        for r in y..y + n {
            o.convert_row(&fb.px[r * fb.w as usize..(r + 1) * fb.w as usize], &mut data);
        }
        conn.put_image(ImageFormat::Z_PIXMAP, win, gc, fb.w as u16, n as u16, 0, y as i16, 0, o.depth, &data)?;
        y += n;
    }
    conn.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o565() -> Out {
        Out { depth: 16, bpp: 16, pad: 32, rmask: 0xf800, gmask: 0x07e0, bmask: 0x001f, msb_first: false }
    }

    #[test]
    fn rgb565_pack() {
        let mut v = Vec::new();
        o565().convert_row(&[0xffffff, 0x000000, 0xff0000, 0x00ff00, 0x0000ff], &mut v);
        let px: Vec<u16> = v.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(&px[..5], &[0xffff, 0, 0xf800, 0x07e0, 0x001f]);
    }

    #[test]
    fn rows_are_padded_to_scanline_pad() {
        let o = o565();
        assert_eq!(o.row_bytes(5), 12); // 10 byte -> 12 (kelipatan 32 bit)
        let mut v = Vec::new();
        o.convert_row(&[FACE; 5], &mut v);
        assert_eq!(v.len(), 12);
        let o32 = Out { depth: 24, bpp: 32, pad: 32, rmask: 0xff0000, gmask: 0xff00, bmask: 0xff, msb_first: false };
        let mut v = Vec::new();
        o32.convert_row(&[0x123456], &mut v);
        assert_eq!(v, vec![0x56, 0x34, 0x12, 0]);
    }

    #[test]
    fn bevel_and_rect_clip_safely() {
        let mut fb = Fb::new(10, 10);
        fb.raised(-5, -5, 30, 30);
        fb.sunken(8, 8, 1, 1);
        fb.rect(5, 5, -3, 2, HI);
    }
}

/// Bagian teks yang terpilih saat menggambar.
#[derive(Clone, Copy)]
pub struct Sel {
    pub from: usize,
    pub to: usize,
    pub fg: u32,
    pub bg: u32,
    pub top: i32,
    pub h: i32,
}

/// Satu huruf yang digambar: asalnya di teks tersimpan, arahnya, dan tempatnya (dari kiri teks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub at: usize,
    pub rtl: bool,
    pub x: i32,
    pub w: i32,
}

/// Panjang huruf (byte) yang dimulai di `at`.
fn char_len(s: &str, at: usize) -> usize {
    s[at..].chars().next().map_or(0, char::len_utf8)
}

/// Letak kursor (byte `cursor` dari teks) pada garis gambar, dari kiri teks.
pub fn caret_x(spans: &[Span], cursor: usize) -> i32 {
    if let Some(sp) = spans.iter().find(|sp| sp.at == cursor) {
        return if sp.rtl { sp.x + sp.w } else { sp.x };
    }
    // Di ujung teks atau di dalam huruf gabungan: setelah huruf terakhir sebelum kursor.
    match spans.iter().filter(|sp| sp.at < cursor).max_by_key(|sp| sp.at) {
        Some(sp) => {
            if sp.rtl {
                sp.x
            } else {
                sp.x + sp.w
            }
        }
        None => spans.iter().map(|sp| sp.x).min().unwrap_or(0),
    }
}

/// Posisi kursor (byte) untuk klik di `px` dari kiri teks.
pub fn cursor_at(spans: &[Span], s: &str, px: i32) -> usize {
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else { return 0 };
    let after = |sp: &Span| sp.at + char_len(s, sp.at);
    let before = |sp: &Span| sp.at;
    if px < first.x {
        return if first.rtl { after(first) } else { before(first) };
    }
    for sp in spans {
        if px >= sp.x && px < sp.x + sp.w {
            let left_half = px - sp.x < sp.w / 2;
            return if left_half != sp.rtl { before(sp) } else { after(sp) };
        }
    }
    if last.rtl {
        before(last)
    } else {
        after(last)
    }
}

#[cfg(test)]
mod field_tests {
    use super::*;

    fn spans(s: &str) -> Vec<Span> {
        // Setiap huruf selebar 10, seperti Ui::spans tanpa font.
        let mut pen = 0;
        layout(s, Base::Ltr)
            .into_iter()
            .filter(|c| !is_mark(c.ch))
            .map(|c| {
                let sp = Span { at: c.at, rtl: c.rtl, x: pen, w: 10 };
                pen += 10;
                sp
            })
            .collect()
    }

    #[test]
    fn caret_and_click_in_left_to_right_text() {
        let sp = spans("abc");
        assert_eq!((caret_x(&sp, 0), caret_x(&sp, 1), caret_x(&sp, 3)), (0, 10, 30));
        assert_eq!(cursor_at(&sp, "abc", 4), 0);
        assert_eq!(cursor_at(&sp, "abc", 6), 1);
        assert_eq!(cursor_at(&sp, "abc", 99), 3);
        assert_eq!(cursor_at(&sp, "abc", -5), 0);
    }

    #[test]
    fn caret_and_click_in_right_to_left_text() {
        // "باب": tiga huruf, urutan tersimpan b-a-b, digambar dari kanan ke kiri.
        let s = "باب";
        let sp = spans(s);
        // Awal teks ada di tepi kanan, akhir teks di tepi kiri.
        assert_eq!(caret_x(&sp, 0), 30);
        assert_eq!(caret_x(&sp, s.len()), 0);
        // Klik di tepi kiri: kursor di akhir; di tepi kanan: di awal.
        assert_eq!(cursor_at(&sp, s, 1), s.len());
        assert_eq!(cursor_at(&sp, s, 29), 0);
    }
}
