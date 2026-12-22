//! rfm: pengelola berkas ringan. Render CPU ke framebuffer, ditampilkan lewat X11 (x11rb murni Rust).
mod filesystem;
mod ui;

use filesystem::Entry;
use ui::{draw_icon, load_font, present, Fb, Out, Ui, BG, BAR, FG, DIM, SELBG, CURBG, ACCENT, BORDER, ROW, TOP, BOT};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

enum Prompt {
    Rename(PathBuf),
    NewDir,
    NewFile,
    GoTo,
    TarArchive(Vec<PathBuf>),
    ConfirmDelete(Vec<PathBuf>),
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
        match filesystem::list_dir(&self.cwd, self.hidden) {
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
        } else if let Err(err) = filesystem::open(&p) {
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
            match filesystem::trash(p) {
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
    fn do_permanent_delete(&mut self, paths: Vec<PathBuf>) {
        let mut ok = 0usize;
        let mut errors = Vec::new();
        for path in paths {
            match filesystem::remove_permanently(&path) {
                Ok(()) => ok += 1,
                Err(e) => errors.push(format!("{}: {e}", path.display())),
            }
        }
        self.load(None);
        self.msg = if errors.is_empty() { format!("{ok} item dihapus permanen") }
            else { format!("{ok} item dihapus; gagal: {}", errors.join("; ")) };
    }
    fn do_paste(&mut self) {
        let Some((items, cut)) = self.clip.clone() else { return };
        let mut err = None;
        for p in &items {
            if let Err(e) = filesystem::paste(p, &self.cwd, cut) {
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
        let kind = match kind {
            Prompt::TarArchive(entries) => {
                if text.is_empty() || text.contains('/') {
                    self.msg = "Nama arsip tidak valid".into();
                    return;
                }
                match filesystem::create_archive(&entries, &self.cwd, &text) {
                    Ok(path) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        self.load(Some(&name));
                        self.msg = format!("Arsip dibuat: {name}");
                    }
                    Err(e) => self.msg = format!("Gagal membuat arsip: {e}"),
                }
                return;
            }
            other => other,
        };
        if text.is_empty() || text.contains('/') {
            self.msg = "Nama tidak valid".into();
            return;
        }
        if matches!(&kind, Prompt::GoTo) {
            let target = PathBuf::from(&text);
            let target = if target.is_absolute() { target } else { self.cwd.join(target) };
            match std::fs::canonicalize(&target) {
                Ok(path) if path.is_dir() => self.go(path, None),
                Ok(path) if path.is_file() => match filesystem::open(&path) {
                    Ok(()) => self.msg = format!("Dibuka: {}", path.display()),
                    Err(e) => self.msg = format!("Gagal membuka: {e}"),
                },
                Ok(_) => self.msg = "Lokasi bukan berkas atau folder".into(),
                Err(e) => self.msg = format!("Lokasi tidak ditemukan: {e}"),
            }
            return;
        }
        if text.contains('/') {
            self.msg = "Nama tidak valid".into();
            return;
        }
        let r = match kind {
            Prompt::NewDir => std::fs::create_dir(self.cwd.join(&text)),
            Prompt::NewFile => std::fs::OpenOptions::new().write(true).create_new(true).open(self.cwd.join(&text)).map(|_| ()),
            Prompt::Rename(p) => std::fs::rename(&p, self.cwd.join(&text)),
            Prompt::GoTo | Prompt::TarArchive(_) | Prompt::ConfirmDelete(_) => unreachable!(),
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
        fb.rect(16, 42, (w - 32).max(20), 26, BG);
        ui.text(fb, 26, 60, &self.cwd.to_string_lossy(), FG, w - 52);
        fb.rect(0, 77, w, 1, BORDER);

        // Navigation and creation toolbar.
        fb.rect(0, 78, w, 34, BG);
        fb.rect(0, 111, w, 1, BORDER);
        let tools = [
            (12, 58, "Back"), (76, 58, "Up"), (140, 72, "Refresh"),
            (220, 104, "New folder"), (332, 96, "New file"), (436, 86, "Archive"),
        ];
        for (x, bw, label) in tools {
            fb.rect(x, 83, bw, 24, BAR);
            fb.rect(x, 83, bw, 1, BORDER);
            fb.rect(x, 106, bw, 1, BORDER);
            fb.rect(x, 83, 1, 24, BORDER);
            fb.rect(x + bw - 1, 83, 1, 24, BORDER);
            let tw = ui.width(label);
            ui.text(fb, x + (bw - tw) / 2, 100, label, FG, bw - 8);
        }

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

            draw_icon(fb, 19, y + 7, e.is_dir);
            let size = if e.is_dir { String::new() } else { filesystem::human(e.size) };
            let size_width = ui.width(&size);
            ui.text(fb, 46, y + 19, &e.name, if e.is_dir { ACCENT } else { FG }, w - 205 - size_width);
            ui.text(fb, w - size_width - 24, y + 19, &size, DIM, size_width + 2);
        }

        // Status bar.
        let bottom = fb.h - BOT;
        fb.rect(0, bottom, w, BOT, BAR);
        fb.rect(0, bottom, w, 1, BORDER);
        let line = if let Some((kind, text)) = &self.prompt {
            let label = match kind {
                Prompt::NewDir => "New folder",
                Prompt::NewFile => "New file",
                Prompt::Rename(_) => "Rename",
                Prompt::GoTo => "Go to",
                Prompt::TarArchive(_) => "Create archive (.tar/.tar.gz)",
                Prompt::ConfirmDelete(_) => "Hapus permanen? Tekan Y untuk lanjut, N batal",
            };
            format!("{label}: {text}_")
        } else if !self.msg.is_empty() {
            self.msg.clone()
        } else {
            if self.sel.is_empty() {
                format!("{} items", self.entries.len())
            } else {
                let bytes: u64 = self.sel.iter().filter_map(|i| self.entries.get(*i)).map(|e| e.size).sum();
                format!("{} items  ·  {} selected  ·  {}", self.entries.len(), self.sel.len(), filesystem::human(bytes))
            }
        };
        ui.text(fb, 16, bottom + 21, &line, DIM, w - 32);

        // Explicit centered dialogs for archive creation and permanent deletion.
        if let Some((kind, value)) = &self.prompt {
            if matches!(kind, Prompt::TarArchive(_) | Prompt::ConfirmDelete(_)) {
                let mw = (w - 48).min(440).max(280);
                let mh = if matches!(kind, Prompt::ConfirmDelete(_)) { 142 } else { 158 };
                let x = (w - mw) / 2;
                let y = (fb.h - mh) / 2;
                fb.rect(x - 2, y - 2, mw + 4, mh + 4, BORDER);
                fb.rect(x, y, mw, mh, BAR);
                fb.rect(x, y, mw, 30, ACCENT);
                let title = if matches!(kind, Prompt::TarArchive(_)) { "Create archive" } else { "Permanent deletion" };
                ui.text(fb, x + 14, y + 20, title, BAR, mw - 28);
                if matches!(kind, Prompt::TarArchive(_)) {
                    ui.text(fb, x + 16, y + 54, "Nama arsip:", FG, mw - 32);
                    fb.rect(x + 14, y + 64, mw - 28, 30, BG);
                    ui.text(fb, x + 22, y + 84, &format!("{value}_"), FG, mw - 44);
                    ui.text(fb, x + 16, y + 122, "Akhiran .tar atau .tar.gz  |  Enter: buat  Esc: batal", DIM, mw - 32);
                } else if let Prompt::ConfirmDelete(paths) = kind {
                    ui.text(fb, x + 16, y + 58, &format!("Hapus permanen {} item?", paths.len()), FG, mw - 32);
                    ui.text(fb, x + 16, y + 94, "Y: Hapus permanen     N / Esc: Batal", DIM, mw - 32);
                }
            }
        }
    }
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
    // Some lightweight window managers do not assign focus immediately on map.
    // Request it explicitly so arrow-key navigation works as soon as the window opens.
    conn.set_input_focus(InputFocus::PARENT, win, 0u32)?;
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
                            let mx = b.event_x as i32;
                            let my = b.event_y as i32;
                            if (78..112).contains(&my) {
                                match mx {
                                    12..=69 => {
                                        if let Some(p) = app.back.pop() {
                                            app.cwd = p;
                                            app.load(None);
                                        }
                                    }
                                    76..=134 => app.up(),
                                    140..=212 => {
                                        let selected = app.entries.get(app.cur).map(|e| e.name.clone());
                                        app.load(selected.as_deref());
                                        app.msg = "Direktori diperbarui".into();
                                    }
                                    220..=324 => app.prompt = Some((Prompt::NewDir, String::new())),
                                    332..=428 => app.prompt = Some((Prompt::NewFile, String::new())),
                                    436..=522 => {
                                        let targets = app.targets();
                                        if !targets.is_empty() {
                                            app.prompt = Some((Prompt::TarArchive(targets), "archive.tar.gz".into()));
                                        }
                                    }
                                    _ => {}
                                }
                                last_click = (0, usize::MAX);
                            } else {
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
                        if let Some((Prompt::ConfirmDelete(_), _)) = app.prompt.as_ref() {
                            match ks {
                                0x79 | 0x59 => if let Some((Prompt::ConfirmDelete(paths), _)) = app.prompt.take() { app.do_permanent_delete(paths); },
                                0x6e | 0x4e | 0xff1b => { app.prompt = None; app.msg = "Penghapusan permanen dibatalkan".into(); },
                                _ => {}
                            }
                        } else { match ks {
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
                        }}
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
                            (0xffff, ..) if shift => {
                                let targets = app.targets();
                                if !targets.is_empty() { app.prompt = Some((Prompt::ConfirmDelete(targets), String::new())); }
                            }
                            (0xffff, ..) => app.do_trash(),
                            (0xffbf, ..) => {
                                if let Some(e) = app.entries.get(app.cur) {
                                    app.prompt = Some((Prompt::Rename(app.cwd.join(&e.name)), e.name.clone()));
                                }
                            }
                            // F5: refresh the current directory while keeping the cursor item.
                            (0xffc2, ..) => {
                                let selected = app.entries.get(app.cur).map(|e| e.name.clone());
                                app.load(selected.as_deref());
                                app.msg = "Direktori diperbarui".into();
                            }
                            // Escape: clear multi-selection.
                            (0xff1b, ..) => {
                                app.sel.clear();
                                app.msg = "Pilihan dibersihkan".into();
                            }
                            // Ctrl+I: invert the current selection.
                            (0x69 | 0x49, true, _) => {
                                app.sel = (0..app.entries.len())
                                    .filter(|i| !app.sel.contains(i))
                                    .collect();
                                app.msg = format!("{} item dipilih", app.sel.len());
                            }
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
                            (0x6c | 0x4c, true, _) => {
                                app.prompt = Some((Prompt::GoTo, app.cwd.to_string_lossy().into_owned()));
                            }
                            (0x6e | 0x4e, true, _) if shift => app.prompt = Some((Prompt::NewFile, String::new())),
                            (0x6e | 0x4e, true, _) => app.prompt = Some((Prompt::NewDir, String::new())),
                            (0x74 | 0x54, true, _) => {
                                let targets = app.targets();
                                if !targets.is_empty() {
                                    app.prompt = Some((Prompt::TarArchive(targets), "archive.tar.gz".into()));
                                }
                            }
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
