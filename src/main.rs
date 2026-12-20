//! rfm: pengelola berkas ringan. Render CPU ke framebuffer, ditampilkan lewat X11 (x11rb murni Rust).
mod fsops;

use fontdue::{Font, FontSettings, Metrics};
use fsops::Entry;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

const ROW: i32 = 28;
const TOP: i32 = 104;
const BOT: i32 = 32;
const FONT_PX: f32 = 13.0;

const BG: u32 = 0xf5f7fa;
const BAR: u32 = 0xffffff;
const FG: u32 = 0x253247;
const DIM: u32 = 0x718096;
const SELBG: u32 = 0xe7efff;
const CURBG: u32 = 0xf0f4fa;
const ACCENT: u32 = 0x2864dc;
const BORDER: u32 = 0xe4e8ef;

enum Prompt {
    Rename(PathBuf),
    NewDir,
}

struct Fb {
    w: i32,
    h: i32,
    px: Vec<u32>,
}

impl Fb {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let (x0, x1) = (x.max(0), (x + w).min(self.w));
        let (y0, y1) = (y.max(0), (y + h).min(self.h));
        for yy in y0..y1 {
            let r = (yy * self.w) as usize;
            self.px[r + x0 as usize..r + x1.max(x0) as usize].fill(c);
        }
    }
    fn blend(&mut self, x: i32, y: i32, a: u8, c: u32) {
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

struct Ui {
    font: Font,
    cache: HashMap<char, (Metrics, Vec<u8>)>,
}

impl Ui {
    fn glyph(&mut self, ch: char) -> &(Metrics, Vec<u8>) {
        let f = &self.font;
        self.cache.entry(ch).or_insert_with(|| f.rasterize(ch, FONT_PX))
    }
    fn width(&mut self, s: &str) -> i32 {
        s.chars().map(|c| self.glyph(c).0.advance_width.round() as i32).sum()
    }
    /// Gambar teks dengan garis dasar `base`, dipotong pada `maxw`. Mengembalikan lebar yang terpakai.
    fn text(&mut self, fb: &mut Fb, x: i32, base: i32, s: &str, c: u32, maxw: i32) -> i32 {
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

struct App {
    cwd: PathBuf,
    entries: Vec<Entry>,
    sel: BTreeSet<usize>,
    cur: usize,
    scroll: usize,
    hidden: bool,
    clip: Option<(Vec<PathBuf>, bool)>,
    back: Vec<PathBuf>,
    prompt: Option<(Prompt, String)>,
    msg: String,
}

impl App {
    fn load(&mut self, select: Option<&str>) {
        match fsops::list_dir(&self.cwd, self.hidden) {
            Ok(e) => self.entries = e,
            Err(e) => {
                self.msg = format!("Gagal membuka: {e}");
                self.entries.clear();
            }
        }
        self.sel.clear();
        self.cur = select.and_then(|n| self.entries.iter().position(|e| e.name == n)).unwrap_or(0);
        self.scroll = 0;
    }
    fn go(&mut self, p: PathBuf, select: Option<&str>) {
        if std::fs::read_dir(&p).is_err() {
            self.msg = "Tidak bisa membuka folder itu".into();
            return;
        }
        let old = std::mem::replace(&mut self.cwd, p);
        self.back.push(old);
        self.msg.clear();
        self.load(select);
    }
    fn up(&mut self) {
        if let Some(par) = self.cwd.parent() {
            let name = self.cwd.file_name().map(|n| n.to_string_lossy().into_owned());
            self.go(par.to_path_buf(), name.as_deref());
        }
    }
    fn open_cur(&mut self) {
        let Some(e) = self.entries.get(self.cur) else { return };
        let p = self.cwd.join(&e.name);
        if e.is_dir {
            self.go(p, None);
        } else if let Err(err) = fsops::open(&p) {
            self.msg = format!("Gagal membuka: {err}");
        }
    }
    fn targets(&self) -> Vec<PathBuf> {
        let idx: Vec<usize> = if self.sel.is_empty() { vec![self.cur] } else { self.sel.iter().copied().collect() };
        idx.into_iter().filter_map(|i| self.entries.get(i)).map(|e| self.cwd.join(&e.name)).collect()
    }
    fn do_trash(&mut self) {
        let t = self.targets();
        let (mut ok, mut err) = (0, None);
        for p in &t {
            match fsops::trash(p) {
                Ok(()) => ok += 1,
                Err(e) => err = Some(e.to_string()),
            }
        }
        let keep = self.cur;
        self.load(None);
        self.cur = keep.min(self.entries.len().saturating_sub(1));
        self.msg = match err {
            Some(e) => format!("{ok} ke tempat sampah, galat: {e}"),
            None => format!("{ok} item dipindah ke tempat sampah"),
        };
    }
    fn do_paste(&mut self) {
        let Some((items, cut)) = self.clip.clone() else { return };
        let mut err = None;
        for p in &items {
            if let Err(e) = fsops::paste(p, &self.cwd, cut) {
                err = Some(e.to_string());
            }
        }
        if cut {
            self.clip = None;
        }
        self.load(None);
        self.msg = err.map(|e| format!("Galat: {e}")).unwrap_or_else(|| "Selesai menempel".into());
    }
    fn finish_prompt(&mut self) {
        let Some((kind, text)) = self.prompt.take() else { return };
        let text = text.trim().to_string();
        if text.is_empty() || text.contains('/') {
            self.msg = "Nama tidak valid".into();
            return;
        }
        let r = match kind {
            Prompt::NewDir => std::fs::create_dir(self.cwd.join(&text)),
            Prompt::Rename(p) => std::fs::rename(&p, self.cwd.join(&text)),
        };
        match r {
            Ok(()) => {
                self.load(Some(&text));
                self.msg.clear();
            }
            Err(e) => self.msg = format!("Galat: {e}"),
        }
    }
    fn visible_rows(&self, h: i32) -> usize {
        ((h - TOP - BOT) / ROW).max(1) as usize
    }
    fn ensure_visible(&mut self, h: i32) {
        let n = self.visible_rows(h);
        if self.cur < self.scroll {
            self.scroll = self.cur;
        } else if self.cur >= self.scroll + n {
            self.scroll = self.cur + 1 - n;
        }
    }
    fn move_cur(&mut self, d: i64, h: i32) {
        if self.entries.is_empty() {
            return;
        }
        let max = self.entries.len() as i64 - 1;
        self.cur = (self.cur as i64 + d).clamp(0, max) as usize;
        self.ensure_visible(h);
    }
    fn draw(&self, ui: &mut Ui, fb: &mut Fb) {
        fb.px.fill(BG);
        let w = fb.w;

        // Compact title bar.
        fb.rect(0, 0, w, 34, BAR);
        fb.rect(0, 33, w, 1, BORDER);
        ui.text(fb, 16, 22, "Files", FG, 120);
        ui.text(fb, w - 164, 22, "RFM  •  Raspberry Pi", DIM, 150);

        // Location bar.
        fb.rect(0, 34, w, 44, BAR);
        fb.rect(12, 42, 32, 26, 0xf0f3f8);
        ui.text(fb, 23, 60, "‹", FG, 18);
        fb.rect(50, 42, 32, 26, 0xf0f3f8);
        ui.text(fb, 61, 60, "↑", FG, 18);
        fb.rect(90, 42, (w - 102).max(20), 26, BG);
        ui.text(fb, 100, 60, &self.cwd.to_string_lossy(), FG, w - 120);
        fb.rect(0, 77, w, 1, BORDER);

        // File list heading.
        fb.rect(0, TOP - 26, w, 26, BG);
        ui.text(fb, 18, TOP - 9, "NAME", DIM, w - 180);
        ui.text(fb, w - 142, TOP - 9, "SIZE", DIM, 65);
        fb.rect(0, TOP - 1, w, 1, BORDER);

        let n = self.visible_rows(fb.h);
        for (row, i) in (self.scroll..self.entries.len().min(self.scroll + n)).enumerate() {
            let e = &self.entries[i];
            let y = TOP + row as i32 * ROW;
            if self.sel.contains(&i) {
                fb.rect(8, y, w - 16, ROW, SELBG);
            } else if i == self.cur {
                fb.rect(8, y, w - 16, ROW, CURBG);
            }

            let icon_color = if e.is_dir { 0xd69b32 } else { 0x7890aa };
            draw_icon(fb, 19, y + 7, e.is_dir);
            let size = if e.is_dir { String::new() } else { fsops::human(e.size) };
            let size_width = ui.width(&size);
            ui.text(fb, 46, y + 19, &e.name, if e.is_dir { ACCENT } else { FG }, w - 205 - size_width);
            ui.text(fb, w - size_width - 24, y + 19, &size, DIM, size_width + 2);
            let _ = icon_color;
        }

        // Status bar.
        let bottom = fb.h - BOT;
        fb.rect(0, bottom, w, BOT, BAR);
        fb.rect(0, bottom, w, 1, BORDER);
        let line = if let Some((kind, text)) = &self.prompt {
            let label = if matches!(kind, Prompt::NewDir) { "New folder" } else { "Rename" };
            format!("{label}: {text}_")
        } else if !self.msg.is_empty() {
            self.msg.clone()
        } else {
            format!("{} items  ·  {} selected", self.entries.len(), self.sel.len())
        };
        ui.text(fb, 16, bottom + 21, &line, DIM, w - 32);
    }
}

fn draw_icon(fb: &mut Fb, x: i32, y: i32, dir: bool) {
    if dir {
        fb.rect(x, y, 7, 3, 0xd8a020);
        fb.rect(x, y + 3, 16, 11, 0xf0c040);
        fb.rect(x, y + 5, 16, 1, 0xd8a020);
    } else {
        fb.rect(x + 2, y, 11, 14, 0x808080);
        fb.rect(x + 3, y + 1, 9, 12, 0xffffff);
        fb.rect(x + 5, y + 4, 5, 1, 0xb0b0b0);
        fb.rect(x + 5, y + 7, 5, 1, 0xb0b0b0);
        fb.rect(x + 5, y + 10, 5, 1, 0xb0b0b0);
    }
}

fn load_font() -> Font {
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
struct Out {
    depth: u8,
    bpp: u8,
    pad: u8,
    rmask: u32,
    gmask: u32,
    bmask: u32,
    msb_first: bool,
}

impl Out {
    fn detect(conn: &impl Connection, sn: usize) -> Out {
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

fn present(conn: &impl Connection, win: u32, gc: u32, fb: &Fb, o: Out, maxreq: usize) -> Result<(), Box<dyn std::error::Error>> {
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let start = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| "/".into());
    let start = std::fs::canonicalize(start).unwrap_or_else(|_| "/".into());

    let (conn, sn) = x11rb::connect(None)?;
    let screen = &conn.setup().roots[sn];
    let out = Out::detect(&conn, sn);
    let depth = out.depth;
    let maxreq = conn.maximum_request_bytes();
    let (win, gc) = (conn.generate_id()?, conn.generate_id()?);
    conn.create_window(
        depth, win, screen.root, 0, 0, 640, 480, 0, WindowClass::INPUT_OUTPUT, 0,
        &CreateWindowAux::new()
            .background_pixel(screen.white_pixel)
            .event_mask(EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY),
    )?;
    conn.create_gc(gc, win, &CreateGCAux::new())?;
    let title = b"rfm";
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, title)?;
    let wm_protocols = conn.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
    let wm_delete = conn.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
    conn.change_property32(PropMode::REPLACE, win, wm_protocols, AtomEnum::ATOM, &[wm_delete])?;
    conn.map_window(win)?;
    conn.flush()?;

    let (kmin, kmax) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let km = conn.get_keyboard_mapping(kmin, kmax - kmin + 1)?.reply()?;
    let per = km.keysyms_per_keycode as usize;
    let keysym = |code: u8, shift: bool| -> u32 {
        let base = (code - kmin) as usize * per;
        let col = if shift && per > 1 { 1 } else { 0 };
        km.keysyms.get(base + col).copied().unwrap_or(0)
    };

    let mut ui = Ui { font: load_font(), cache: HashMap::new() };
    let mut fb = Fb { w: 640, h: 480, px: vec![BG; 640 * 480] };
    let mut app = App {
        cwd: start, entries: vec![], sel: BTreeSet::new(), cur: 0, scroll: 0, hidden: false,
        clip: None, back: vec![], prompt: None, msg: String::new(),
    };
    app.load(None);
    let mut last_click: (u32, usize) = (0, usize::MAX);

    'main: loop {
        let mut ev = Some(conn.wait_for_event()?);
        while let Some(e) = ev.take() {
            match e {
                Event::ConfigureNotify(c) => {
                    if (c.width as i32, c.height as i32) != (fb.w, fb.h) {
                        fb = Fb { w: c.width as i32, h: c.height as i32, px: vec![BG; c.width as usize * c.height as usize] };
                        app.ensure_visible(fb.h);
                    }
                }
                Event::ClientMessage(m) if m.data.as_data32()[0] == wm_delete => break 'main,
                Event::ButtonPress(b) => {
                    let n = app.visible_rows(fb.h) as i64;
                    match b.detail {
                        4 => app.scroll = app.scroll.saturating_sub(3),
                        5 => app.scroll = (app.scroll + 3).min(app.entries.len().saturating_sub(n as usize)),
                        1 => {
                            let y = b.event_y as i32 - TOP;
                            if y >= 0 && y < n as i32 * ROW {
                                let i = app.scroll + (y / ROW) as usize;
                                if i < app.entries.len() {
                                    let ctrl = u16::from(b.state) & 4 != 0;
                                    app.cur = i;
                                    if ctrl {
                                        if !app.sel.remove(&i) {
                                            app.sel.insert(i);
                                        }
                                    } else {
                                        app.sel.clear();
                                    }
                                    if !ctrl && last_click.1 == i && b.time.wrapping_sub(last_click.0) < 400 {
                                        app.open_cur();
                                        last_click = (0, usize::MAX);
                                    } else {
                                        last_click = (b.time, i);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Event::KeyPress(k) => {
                    let st = u16::from(k.state);
                    let (shift, ctrl, alt) = (st & 1 != 0, st & 4 != 0, st & 8 != 0);
                    let ks = keysym(k.detail, shift);
                    let h = fb.h;
                    if app.prompt.is_some() {
                        match ks {
                            0xff0d => app.finish_prompt(),
                            0xff1b => app.prompt = None,
                            0xff08 => {
                                if let Some((_, t)) = app.prompt.as_mut() {
                                    t.pop();
                                }
                            }
                            0x20..=0x7e | 0xa0..=0xff if !ctrl => {
                                if let (Some((_, t)), Some(c)) = (app.prompt.as_mut(), char::from_u32(ks)) {
                                    t.push(c);
                                }
                            }
                            _ => {}
                        }
                    } else {
                        let page = app.visible_rows(h) as i64;
                        match (ks, ctrl, alt) {
                            (0xff52, _, true) => app.up(),
                            (0xff52, ..) => app.move_cur(-1, h),
                            (0xff54, ..) => app.move_cur(1, h),
                            (0xff55, ..) => app.move_cur(-page, h),
                            (0xff56, ..) => app.move_cur(page, h),
                            (0xff50, ..) => app.move_cur(i64::MIN / 2, h),
                            (0xff57, ..) => app.move_cur(i64::MAX / 2, h),
                            (0xff0d, ..) => app.open_cur(),
                            (0xff08, ..) => app.up(),
                            (0xff51, _, true) => {
                                if let Some(p) = app.back.pop() {
                                    app.cwd = p;
                                    app.load(None);
                                }
                            }
                            (0x20, ..) | (0xff63, ..) => {
                                if !app.sel.remove(&app.cur) {
                                    app.sel.insert(app.cur);
                                }
                                app.move_cur(1, h);
                            }
                            (0xff, ..) => {}
                            (0xffff, ..) => app.do_trash(),
                            (0xffbf, ..) => {
                                if let Some(e) = app.entries.get(app.cur) {
                                    app.prompt = Some((Prompt::Rename(app.cwd.join(&e.name)), e.name.clone()));
                                }
                            }
                            (0xffc2, ..) => app.load(None),
                            (0x61 | 0x41, true, _) => app.sel = (0..app.entries.len()).collect(),
                            (0x63 | 0x43, true, _) => {
                                app.clip = Some((app.targets(), false));
                                app.msg = "Disalin".into();
                            }
                            (0x78 | 0x58, true, _) => {
                                app.clip = Some((app.targets(), true));
                                app.msg = "Dipotong".into();
                            }
                            (0x76 | 0x56, true, _) => app.do_paste(),
                            (0x68 | 0x48, true, _) => {
                                app.hidden = !app.hidden;
                                app.load(None);
                            }
                            (0x6e | 0x4e, true, _) => app.prompt = Some((Prompt::NewDir, String::new())),
                            (0x71 | 0x51, true, _) => break 'main,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            ev = conn.poll_for_event()?;
        }
        app.draw(&mut ui, &mut fb);
        present(&conn, win, gc, &fb, out, maxreq)?;
    }
    Ok(())
}
