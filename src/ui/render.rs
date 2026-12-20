use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use crate::ui::FONT_PX;

pub(crate) struct Fb {
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) px: Vec<u32>,
}

impl Fb {
    pub(crate) fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let (x0, x1) = (x.max(0), (x + w).min(self.w));
        let (y0, y1) = (y.max(0), (y + h).min(self.h));
        for yy in y0..y1 {
            let r = (yy * self.w) as usize;
            self.px[r + x0 as usize..r + x1.max(x0) as usize].fill(c);
        }
    }
    pub(crate) fn blend(&mut self, x: i32, y: i32, a: u8, c: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a == 0 {
            return;
        }
        let d = &mut self.px[(y * self.w + x) as usize];
        let a = a as u32;
        let mix = |s: u32, t: u32| (s * a + t * (255 - a)) / 255;
        let r = mix(c >> 16 & 255, *d >> 16 & 255);
        let g = mix(c >> 8 & 255, *d >> 8 & 255);
        let b = mix(c & 255, *d & 255);
        *d = r << 16 | g << 8 | b;
    }
}

pub(crate) struct Ui {
    pub(crate) font: Font,
    pub(crate) cache: HashMap<char, (Metrics, Vec<u8>)>,
}

impl Ui {
    fn glyph(&mut self, ch: char) -> &(Metrics, Vec<u8>) {
        let f = &self.font;
        self.cache.entry(ch).or_insert_with(|| f.rasterize(ch, FONT_PX))
    }
    pub(crate) fn width(&mut self, s: &str) -> i32 {
        s.chars().map(|c| self.glyph(c).0.advance_width.round() as i32).sum()
    }
    /// Gambar teks dengan garis dasar `base`, dipotong pada `maxw`. Mengembalikan lebar yang terpakai.
    pub(crate) fn text(&mut self, fb: &mut Fb, x: i32, base: i32, s: &str, c: u32, maxw: i32) -> i32 {
        let mut pen = 0;
        for ch in s.chars() {
            let (m, bm) = self.glyph(ch).clone_ref();
            let adv = m.advance_width.round() as i32;
            if pen + adv > maxw {
                break;
            }
            let gx = x + pen + m.xmin;
            let gy = base - m.height as i32 - m.ymin;
            for row in 0..m.height {
                for col in 0..m.width {
                    fb.blend(gx + col as i32, gy + row as i32, bm[row * m.width + col], c);
                }
            }
            pen += adv;
        }
        pen
    }
}

trait CloneRef {
    fn clone_ref(&self) -> (Metrics, &[u8]);
}
impl CloneRef for (Metrics, Vec<u8>) {
    fn clone_ref(&self) -> (Metrics, &[u8]) {
        (self.0, &self.1)
    }
}

pub(crate) fn draw_icon(fb: &mut Fb, x: i32, y: i32, dir: bool) {
    // Tiny 16x16 pixel-art glyphs: no PNG, SVG, image decoder, or extra assets.
    // Inspired by classic desktop file-manager icons.
    const FOLDER: [&str; 16] = [
        "                ",
        "                ",
        "  ########      ",
        " #++++++++##### ",
        " #++++++++++++# ",
        " ################",
        " #:::::::::::::#",
        " #:::::::::::::#",
        " #:::::::::::::#",
        " #:::::::::::::#",
        " #:::::::::::::#",
        " #:::::::::::::#",
        " #:::::::::::::#",
        " ###############",
        "                ",
        "                ",
    ];
    const FILE: [&str; 16] = [
        "     ########## ",
        "     #++++++++# ",
        "     #++++++++# ",
        "     #+++++#### ",
        "     #+++##:::  ",
        "     #+++#::::# ",
        "     #+++#::::# ",
        "     #+++#::::# ",
        "     #+++#::::# ",
        "     #+++#::::# ",
        "     #+++#::::# ",
        "     #+++#::::# ",
        "     #+++#::::# ",
        "     #++++++++# ",
        "     ########## ",
        "                ",
    ];
    let rows = if dir { &FOLDER } else { &FILE };
    for (dy, row) in rows.iter().enumerate() {
        for (dx, ch) in row.bytes().enumerate() {
            let color = match ch {
                b'#' => 0x66502b,
                b'+' if dir => 0xf4c65e,
                b'+' => 0xffffff,
                b':' if dir => 0xe3a82f,
                b':' => 0x9aa7b5,
                _ => continue,
            };
            fb.rect(x + dx as i32, y + dy as i32, 1, 1, color);
        }
    }
}

pub(crate) fn load_font() -> Font {
    let paths = [
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ];
    for p in paths {
        if let Ok(b) = std::fs::read(p) {
            if let Ok(f) = Font::from_bytes(b, FontSettings::default()) {
                return f;
            }
        }
    }
    eprintln!("rfm: font DejaVu Sans tidak ditemukan");
    std::process::exit(1);
}

/// Format piksel server X: dibaca dari pixmap_formats dan visual root, supaya jalan di 16/24/32 bpp.
#[derive(Clone, Copy)]
pub(crate) struct Out {
    pub(crate) depth: u8,
    bpp: u8,
    pad: u8,
    rmask: u32,
    gmask: u32,
    bmask: u32,
    msb_first: bool,
}

impl Out {
    pub(crate) fn detect(conn: &impl Connection, sn: usize) -> Out {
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
    /// Geser/lebar bit sebuah kanal 8-bit ke posisi mask-nya.
    fn pack(c: u32, mask: u32) -> u32 {
        if mask == 0 {
            return 0;
        }
        let sh = mask.trailing_zeros();
        let bits = (mask >> sh).count_ones();
        ((c >> (8 - bits.min(8))) << sh) & mask
    }
    fn row_bytes(&self, w: usize) -> usize {
        let pad = (self.pad as usize).max(8);
        (w * self.bpp as usize + pad - 1) / pad * pad / 8
    }
    fn convert_row(&self, src: &[u32], out: &mut Vec<u8>) {
        let start = out.len();
        for &p in src {
            let v = Self::pack(p >> 16 & 255, self.rmask) | Self::pack(p >> 8 & 255, self.gmask) | Self::pack(p & 255, self.bmask);
            match self.bpp {
                32 => out.extend_from_slice(&if self.msb_first { v.to_be_bytes() } else { v.to_le_bytes() }),
                24 => {
                    let b = v.to_le_bytes();
                    if self.msb_first { out.extend_from_slice(&[b[2], b[1], b[0]]) } else { out.extend_from_slice(&b[..3]) }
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

pub(crate) fn present(conn: &impl Connection, win: u32, gc: u32, fb: &Fb, o: Out, maxreq: usize) -> Result<(), Box<dyn std::error::Error>> {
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

