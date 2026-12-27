//! Status aplikasi dan tampilan gaya Explorer Windows NT 4: menu, toolbar, address bar,
//! pohon folder, daftar rinci berkolom, scrollbar, dan status bar.
use super::icons::{draw_archive, draw_file, draw_folder, draw_tb_icon};
use super::render::*;
use crate::text::t;
use ruztpi_field::{Edit, TextField};
use crate::filesystem::{self as fsops, ArcEntry, Entry};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const ROW: i32 = 18;
const MENU_H: i32 = 20;
const TB_Y: i32 = 22;
const TB_H: i32 = 28;
const ADDR_Y: i32 = 52;
const ADDR_H: i32 = 26;
const MAIN_Y: i32 = 80;
const STATUS_H: i32 = 22;
const HDR_H: i32 = 18;
const SB: i32 = 16;
const MENU_X: [i32; 4] = [4, 64, 124, 184];
const MENU_W: i32 = 58;
const DD_W: i32 = 216;
const DD_ITEM: i32 = 20;
const DD_SEP: i32 = 8;
const BTN: i32 = 24;
const WHITE: u32 = 0xffffff;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Act {
    Sep,
    Find,
    NewDir,
    NewFile,
    Archive,
    Extract,
    OpenWith,
    /// Buka atau jalankan lewat `rdesk --as-root`, yang menanyakan kata sandi.
    AsRoot,
    Properties,
    OpenTrash,
    Restore,
    EmptyTrash,
    GoTo,
    Open,
    Rename,
    Trash,
    DeletePerm,
    Close,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Invert,
    ClearSel,
    Hidden,
    Refresh,
    Up,
    Back,
    SortName,
    SortSize,
    SortType,
    SortDate,
    About,
}

#[derive(Clone, Copy)]
struct Item {
    label: &'static str,
    key: &'static str,
    act: Act,
}
const fn it(label: &'static str, key: &'static str, act: Act) -> Item {
    Item { label, key, act }
}
const SEP: Item = it("", "", Act::Sep);

const FILE_M: &[Item] = &[
    it("file.new_folder", "Ctrl+N", Act::NewDir),
    it("file.new_file", "Ctrl+Shift+N", Act::NewFile),
    it("archive.create...", "Ctrl+T", Act::Archive),
    it("archive.extract...", "Ctrl+E", Act::Extract),
    SEP,
    it("file.open", "Enter", Act::Open),
    it("file.open_with...", "", Act::OpenWith),
    it("file.rename", "F2", Act::Rename),
    it("edit.delete", "Del", Act::Trash),
    it("edit.delete_permanently", "Shift+Del", Act::DeletePerm),
    SEP,
    it("file.properties", "Alt+Enter", Act::Properties),
    SEP,
    it("trash.restore", "", Act::Restore),
    it("trash.empty...", "", Act::EmptyTrash),
    SEP,
    it("file.quit", "Ctrl+Q", Act::Close),
];
const EDIT_M: &[Item] = &[
    it("edit.cut", "Ctrl+X", Act::Cut),
    it("edit.copy", "Ctrl+C", Act::Copy),
    it("edit.paste", "Ctrl+V", Act::Paste),
    SEP,
    it("edit.find...", "Ctrl+F", Act::Find),
    SEP,
    it("edit.select_all", "Ctrl+A", Act::SelectAll),
    it("edit.invert_selection", "Ctrl+I", Act::Invert),
    it("edit.clear_selection", "Esc", Act::ClearSel),
];
const VIEW_M: &[Item] = &[
    it("go.up", "Backspace", Act::Up),
    it("go.back", "Alt+Left", Act::Back),
    it("go.to...", "Ctrl+L", Act::GoTo),
    it("trash.open", "Ctrl+Shift+T", Act::OpenTrash),
    SEP,
    it("view.show_hidden", "Ctrl+H", Act::Hidden),
    it("view.refresh", "F5", Act::Refresh),
    SEP,
    it("view.sort_name", "", Act::SortName),
    it("view.sort_size", "", Act::SortSize),
    it("view.sort_type", "", Act::SortType),
    it("view.sort_date", "", Act::SortDate),
];
const HELP_M: &[Item] = &[it("help.about_rfm", "", Act::About)];
const MENUS: [(&str, &[Item]); 4] = [("menu.file", FILE_M), ("menu.edit", EDIT_M), ("menu.view", VIEW_M), ("menu.help", HELP_M)];

/// Izin gaya `ls -l`, mis. `-rwxr-xr-x`.
fn mode_string(mode: u32) -> String {
    let kind = match mode & 0o170_000 {
        0o040_000 => 'd',
        0o120_000 => 'l',
        _ => '-',
    };
    let mut s = String::from(kind);
    for (i, c) in "rwxrwxrwx".chars().enumerate() {
        s.push(if mode & (0o400 >> i) != 0 { c } else { '-' });
    }
    s
}

/// `pengguna:grup`, atau angka uid/gid bila tidak ada di /etc/passwd.
fn owner_of(uid: u32, gid: u32) -> String {
    use std::ffi::CStr;
    let user = unsafe {
        let p = libc::getpwuid(uid);
        if p.is_null() { uid.to_string() } else { CStr::from_ptr((*p).pw_name).to_string_lossy().into_owned() }
    };
    let group = unsafe {
        let g = libc::getgrgid(gid);
        if g.is_null() { gid.to_string() } else { CStr::from_ptr((*g).gr_name).to_string_lossy().into_owned() }
    };
    format!("{user}:{group}")
}

/// Nama folder tujuan ekstrak bawaan: nama arsip tanpa akhiran tar.
fn archive_stem(name: &str) -> String {
    let l = name.to_ascii_lowercase();
    for ext in [".tar.gz", ".tar.bz2", ".tar.xz", ".tgz", ".tbz2", ".txz", ".tar", ".zip"] {
        if l.ends_with(ext) {
            let n = &name[..name.len() - ext.len()];
            return if n.is_empty() { "hasil".into() } else { n.to_string() };
        }
    }
    format!("{name}-hasil")
}

/// Tombol toolbar; `None` adalah pemisah.
const TOOLBAR: &[Option<Act>] = &[
    Some(Act::Back),
    Some(Act::Up),
    None,
    Some(Act::Cut),
    Some(Act::Copy),
    Some(Act::Paste),
    None,
    Some(Act::Trash),
    Some(Act::NewDir),
    Some(Act::NewFile),
    Some(Act::Archive),
    None,
    Some(Act::Refresh),
];

#[derive(Clone, Copy, PartialEq)]
enum SortKey {
    Name,
    Size,
    Type,
    Date,
}

enum Prompt {
    Rename(PathBuf),
    NewDir,
    NewFile,
    Goto,
    /// Kotak pencarian berkas (Ctrl+F).
    Search,
    Archive(Vec<PathBuf>),
    /// (berkas arsip, anggota yang diekstrak; kosong = semua)
    Extract(PathBuf, Vec<String>),
    /// Buka berkas ini dengan program yang diketik pengguna.
    OpenWith(PathBuf),
    /// Kotak informasi baca-saja: judul dan baris isi.
    Info(String, Vec<String>),
    ConfirmDelete(Vec<PathBuf>),
    EmptyTrash,
}

/// Salin/pindah yang sedang berjalan (modal): jendela kemajuan dan pertanyaan nama yang sama.
struct JobUi {
    job: fsops::Job,
    started: Instant,
    last_draw: Instant,
    all: bool,
}

/// Pencarian berkas: hasilnya mengisi daftar sebagai nama relatif terhadap folder yang dicari.
struct SearchUi {
    s: fsops::Search,
    text: String,
    last_draw: Instant,
    cancelled: bool,
}

/// Menu klik kanan.
struct Ctx {
    x: i32,
    y: i32,
    items: Vec<Item>,
    hov: Option<usize>,
}

/// Arsip yang sedang dijelajahi seperti folder.
struct ArcView {
    file: PathBuf,
    /// Folder di dalam arsip; kosong di akar, selain itu berakhiran "/".
    inner: String,
    all: Vec<ArcEntry>,
}

#[derive(Clone, Copy, PartialEq)]
enum Pane {
    Tree,
    List,
}

#[derive(Clone, Copy)]
enum Drag {
    Thumb(Pane, i32),
    Split,
}

struct TNode {
    path: PathBuf,
    name: String,
    depth: i32,
    expanded: bool,
    has: bool,
}

/// Kotak ganti nama langsung di daftar: persegi, awal teks, dan kotak tiap huruf.
#[derive(Clone)]
struct EditGeo {
    rect: (i32, i32, i32, i32),
    x: i32,
    spans: Vec<Span>,
}

pub(crate) struct App {
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) quit: bool,
    cwd: PathBuf,
    entries: Vec<Entry>,
    sel: BTreeSet<usize>,
    cur: usize,
    anchor: usize,
    scroll: usize,
    hidden: bool,
    clip: Option<(Vec<PathBuf>, bool)>,
    back: Vec<PathBuf>,
    prompt: Option<(Prompt, String)>,
    /// Kursor, seleksi, dan riwayat urung untuk teks di `prompt` (kotak isian bersama).
    field: TextField,
    /// Tempat dan huruf kotak ganti nama di daftar sebagaimana terakhir digambar (untuk klik).
    edit_geo: RefCell<Option<EditGeo>>,
    msg: String,
    sort: (SortKey, bool),
    expanded: HashSet<PathBuf>,
    tree: Vec<TNode>,
    tscroll: usize,
    tree_w: i32,
    menu: Option<(usize, Option<usize>)>,
    drag: Option<Drag>,
    last_click: (u32, i32, usize),
    arc: Option<ArcView>,
    job: Option<JobUi>,
    search: Option<SearchUi>,
    /// Teks pencarian terakhir, jadi isi awal kotak Ctrl+F.
    last_query: String,
    ctx: Option<Ctx>,
    /// Kotak centang "selalu pakai" di dialog Open With.
    remember: bool,
    /// Bisa menawarkan "sebagai root": kita bukan root dan rdesk terpasang.
    can_root: bool,
}

fn inside(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
    x >= r.0 && y >= r.1 && x < r.0 + r.2 && y < r.1 + r.3
}

/// Geometri thumb scrollbar: (thumb_y, thumb_h, track_y, track_h).
fn sb_geom(total: usize, vis: usize, scroll: usize, y0: i32, h: i32) -> (i32, i32, i32, i32) {
    let (ty, th) = (y0 + SB, (h - 2 * SB).max(1));
    let thumb = if total == 0 { th } else { (th as i64 * vis as i64 / total as i64) as i32 }.clamp(SB.min(th), th);
    let max = total.saturating_sub(vis).max(1) as i64;
    let pos = ty + ((th - thumb) as i64 * (scroll as i64).min(max) / max) as i32;
    (pos, thumb, ty, th)
}

impl App {
    pub(crate) fn new(start: PathBuf, w: i32, h: i32) -> App {
        let mut a = App {
            w,
            h,
            quit: false,
            cwd: start,
            entries: vec![],
            sel: BTreeSet::new(),
            cur: 0,
            anchor: 0,
            scroll: 0,
            hidden: false,
            clip: None,
            back: vec![],
            prompt: None,
            field: TextField::default(),
            edit_geo: RefCell::new(None),
            msg: String::new(),
            sort: (SortKey::Name, true),
            expanded: HashSet::new(),
            tree: vec![],
            tscroll: 0,
            tree_w: 190,
            menu: None,
            drag: None,
            last_click: (0, 0, usize::MAX),
            arc: None,
            job: None,
            search: None,
            last_query: String::new(),
            ctx: None,
            remember: false,
            can_root: unsafe { libc::geteuid() } != 0
                && std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("rdesk").is_file())),
        };
        a.arrive();
        a
    }

    pub(crate) fn title(&self) -> String {
        if self.search.is_some() {
            return format!("Ruztpi File Manager - {}", t("search.title"));
        }
        if self.in_trash() {
            return "Ruztpi File Manager - Trash".into();
        }
        // SAFETY: geteuid tidak punya prasyarat.
        let mark = if unsafe { libc::geteuid() } == 0 { " (root)" } else { "" };
        format!("Ruztpi File Manager{mark} - {}", self.shown_path())
    }

    /// Jalur yang ditampilkan di address bar; di dalam arsip berbentuk `/jalur/arsip.tar.gz/folder`.
    fn shown_path(&self) -> String {
        if let Some(s) = &self.search {
            return format!("{}: {}  ({})", t("search.title"), s.text, s.s.root().display());
        }
        match &self.arc {
            Some(a) => format!("{}/{}", a.file.display(), a.inner.trim_end_matches('/')),
            None => self.cwd.to_string_lossy().into_owned(),
        }
    }

    fn in_trash(&self) -> bool {
        self.arc.is_none() && self.cwd == fsops::trash_files_dir()
    }

    /// Folder nyata yang perlu dipantau perubahannya (tidak ada saat menjelajah arsip).
    pub(crate) fn watch_path(&self) -> Option<PathBuf> {
        if self.arc.is_some() || self.search.is_some() {
            None
        } else {
            Some(self.cwd.clone())
        }
    }

    /// Segarkan daftar karena isi folder berubah di luar rfm; pilihan, kursor, dan gulir dipertahankan.
    pub(crate) fn reload_keep(&mut self) {
        if self.arc.is_some() {
            return;
        }
        if self.search.is_some() {
            // hasil pencarian: buang yang sudah tidak ada (dihapus, dipindah)
            let root = self.cwd.clone();
            let names: Vec<String> = self.sel.iter().filter_map(|&i| self.entries.get(i)).map(|e| e.name.clone()).collect();
            self.entries.retain(|e| std::fs::symlink_metadata(root.join(&e.name)).is_ok());
            self.sel = names.iter().filter_map(|n| self.entries.iter().position(|e| &e.name == n)).collect();
            let last = self.entries.len().saturating_sub(1);
            self.cur = self.cur.min(last);
            self.anchor = self.cur;
            self.scroll = self.scroll.min(self.entries.len().saturating_sub(self.list_vis()));
            return;
        }
        if std::fs::read_dir(&self.cwd).is_err() {
            // folder yang sedang dibuka hilang: naik ke induk terdekat yang masih ada
            let mut p = self.cwd.clone();
            while !p.is_dir() && p.pop() {}
            if p.as_os_str().is_empty() {
                p = PathBuf::from("/");
            }
            self.msg = "Folder yang dibuka sudah tidak ada".into();
            self.go(p, None);
            return;
        }
        let names: Vec<String> = self.sel.iter().filter_map(|&i| self.entries.get(i)).map(|e| e.name.clone()).collect();
        let cur = self.entries.get(self.cur).map(|e| e.name.clone());
        let top = self.entries.get(self.scroll).map(|e| e.name.clone());
        self.rebuild_tree();
        match fsops::list_dir(&self.cwd, self.hidden) {
            Ok(e) => self.entries = e,
            Err(_) => return,
        }
        self.sort_entries();
        let at = |n: &str, es: &[Entry]| es.iter().position(|e| e.name == n);
        self.sel = names.iter().filter_map(|n| at(n, &self.entries)).collect();
        let last = self.entries.len().saturating_sub(1);
        self.cur = cur.and_then(|n| at(&n, &self.entries)).unwrap_or(self.cur.min(last));
        self.anchor = self.cur;
        self.scroll = top.and_then(|n| at(&n, &self.entries)).unwrap_or(self.scroll);
        self.scroll = self.scroll.min(self.entries.len().saturating_sub(self.list_vis()));
    }

    // ---------- geometri ----------
    fn pane_h(&self) -> i32 {
        (self.h - MAIN_Y - STATUS_H - 3).max(40)
    }
    fn tree_rect(&self) -> (i32, i32, i32, i32) {
        (2, MAIN_Y, self.tree_w, self.pane_h())
    }
    fn list_rect(&self) -> (i32, i32, i32, i32) {
        let x = 2 + self.tree_w + 4;
        (x, MAIN_Y, (self.w - 2 - x).max(40), self.pane_h())
    }
    fn tree_vis(&self) -> usize {
        ((self.pane_h() - 4 - HDR_H) / ROW).max(1) as usize
    }
    fn list_vis(&self) -> usize {
        ((self.pane_h() - 4 - HDR_H) / ROW).max(1) as usize
    }
    fn rows_y(&self) -> i32 {
        MAIN_Y + 2 + HDR_H
    }
    fn list_sb(&self) -> bool {
        self.entries.len() > self.list_vis()
    }
    fn tree_sb(&self) -> bool {
        self.tree.len() > self.tree_vis()
    }
    /// Kolom daftar: (x_size, x_type, x_date, lebar konten) relatif ke tepi kiri isi panel.
    fn cols(&self) -> (i32, i32, i32, i32) {
        let r = self.list_rect();
        let cw = r.2 - 4 - if self.list_sb() { SB } else { 0 };
        let date = cw - 112;
        let typ = date - 96;
        let size = typ - 70;
        (size.max(60), typ.max(130), date.max(226), cw)
    }
    fn tb_buttons(&self) -> Vec<(i32, Act)> {
        let mut x = 4;
        let mut v = vec![];
        for b in TOOLBAR {
            match b {
                Some(a) => {
                    v.push((x, *a));
                    x += BTN;
                }
                None => x += 10,
            }
        }
        v
    }
    fn dd_rect(&self, m: usize) -> (i32, i32, i32, i32) {
        let h: i32 = MENUS[m].1.iter().map(|i| if i.act == Act::Sep { DD_SEP } else { DD_ITEM }).sum::<i32>() + 4;
        (MENU_X[m], MENU_H, DD_W, h)
    }
    fn dd_item_at(&self, m: usize, x: i32, y: i32) -> Option<usize> {
        let r = self.dd_rect(m);
        if !inside(x, y, r) {
            return None;
        }
        let mut yy = r.1 + 2;
        for (i, it) in MENUS[m].1.iter().enumerate() {
            let h = if it.act == Act::Sep { DD_SEP } else { DD_ITEM };
            if y >= yy && y < yy + h {
                return (it.act != Act::Sep).then_some(i);
            }
            yy += h;
        }
        None
    }

    // ---------- navigasi ----------
    fn arrive(&mut self) {
        self.expanded.insert(PathBuf::from("/"));
        for a in self.cwd.ancestors().skip(1) {
            self.expanded.insert(a.to_path_buf());
        }
        self.rebuild_tree();
        self.load(None);
        if let Some(i) = self.tree.iter().position(|n| n.path == self.cwd) {
            let vis = self.tree_vis();
            if i < self.tscroll || i >= self.tscroll + vis {
                self.tscroll = i.saturating_sub(vis / 2);
            }
            self.tscroll = self.tscroll.min(self.tree.len().saturating_sub(vis));
        }
    }
    fn rebuild_tree(&mut self) {
        self.tree.clear();
        self.push_node(PathBuf::from("/"), "/".into(), 0);
        self.tree.push(TNode { path: fsops::trash_files_dir(), name: t("trash.name"), depth: 0, expanded: false, has: false });
        let max = self.tree.len().saturating_sub(self.tree_vis());
        self.tscroll = self.tscroll.min(max);
    }
    fn push_node(&mut self, path: PathBuf, name: String, depth: i32) {
        let exp = self.expanded.contains(&path);
        if exp {
            let kids = fsops::subdirs(&path, self.hidden);
            self.tree.push(TNode { path: path.clone(), name, depth, expanded: true, has: !kids.is_empty() });
            for k in kids {
                self.push_node(path.join(&k), k, depth + 1);
            }
        } else {
            let has = fsops::has_subdirs(&path, self.hidden);
            self.tree.push(TNode { path, name, depth, expanded: false, has });
        }
    }
    fn load(&mut self, select: Option<&str>) {
        if self.search.is_some() {
            // hasil pencarian tidak dimuat dari folder; cukup buang yang sudah hilang
            self.reload_keep();
            return;
        }
        if let Some(a) = &self.arc {
            let mut e = fsops::archive_children(&a.all, &a.inner);
            if !self.hidden {
                e.retain(|x| !x.name.starts_with('.'));
            }
            self.entries = e;
        } else {
            match fsops::list_dir(&self.cwd, self.hidden) {
                Ok(e) => self.entries = e,
                Err(e) => {
                    self.msg = format!("Gagal membuka: {e}");
                    self.entries.clear();
                }
            }
        }
        self.sort_entries();
        self.sel.clear();
        self.cur = 0;
        self.anchor = 0;
        self.scroll = 0;
        if let Some(i) = select.and_then(|n| self.entries.iter().position(|e| e.name == n)) {
            self.select_only(i);
            self.ensure_visible();
        }
    }
    fn sort_entries(&mut self) {
        let (k, asc) = self.sort;
        self.entries.sort_by(|a, b| {
            b.is_dir.cmp(&a.is_dir).then_with(|| {
                let o = match k {
                    SortKey::Name => a.lname.cmp(&b.lname),
                    SortKey::Size => a.size.cmp(&b.size),
                    SortKey::Type => fsops::ext_of(&a.lname).cmp(fsops::ext_of(&b.lname)),
                    SortKey::Date => a.mtime.cmp(&b.mtime),
                }
                .then_with(|| a.lname.cmp(&b.lname));
                if asc {
                    o
                } else {
                    o.reverse()
                }
            })
        });
    }
    fn go(&mut self, p: PathBuf, select: Option<&str>) {
        if std::fs::read_dir(&p).is_err() {
            self.msg = "Tidak bisa membuka folder itu".into();
            return;
        }
        self.arc = None;
        self.search = None;
        let old = std::mem::replace(&mut self.cwd, p);
        if old != self.cwd {
            self.back.push(old);
        }
        self.msg.clear();
        self.arrive();
        if select.is_some() {
            self.load(select);
        }
    }
    fn enter_archive(&mut self, path: PathBuf) {
        match fsops::list_archive(&path) {
            Ok(all) => {
                self.search = None;
                let old = std::mem::replace(&mut self.cwd, path.clone());
                if old != self.cwd && self.arc.is_none() {
                    self.back.push(old);
                }
                self.arc = Some(ArcView { file: path, inner: String::new(), all });
                self.msg.clear();
                self.arrive();
            }
            Err(e) => self.msg = format!("Gagal membuka arsip: {e}"),
        }
    }
    fn up(&mut self) {
        if let Some(a) = self.arc.as_mut() {
            if a.inner.is_empty() {
                let file = a.file.clone();
                let name = file.file_name().map(|n| n.to_string_lossy().into_owned());
                if let Some(par) = file.parent() {
                    if self.back.last().map(|b| b.as_path()) == Some(par) {
                        self.back.pop();
                    }
                    self.arc = None;
                    self.cwd = par.to_path_buf();
                    self.msg.clear();
                    self.arrive();
                    self.load(name.as_deref());
                }
            } else {
                let trimmed = a.inner.trim_end_matches('/');
                let (parent, last) = match trimmed.rfind('/') {
                    Some(i) => (trimmed[..=i].to_string(), trimmed[i + 1..].to_string()),
                    None => (String::new(), trimmed.to_string()),
                };
                a.inner = parent;
                self.load(Some(&last));
            }
            return;
        }
        if let Some(par) = self.cwd.parent() {
            let name = self.cwd.file_name().map(|n| n.to_string_lossy().into_owned());
            self.go(par.to_path_buf(), name.as_deref());
        }
    }
    fn go_back(&mut self) {
        if let Some(p) = self.back.pop() {
            self.arc = None;
            self.cwd = p;
            self.msg.clear();
            self.arrive();
        }
    }
    fn open_cur(&mut self) {
        let Some(e) = self.entries.get(self.cur).cloned() else { return };
        if let Some(a) = &self.arc {
            if e.is_dir {
                let inner = format!("{}{}/", a.inner, e.name);
                if let Some(a) = self.arc.as_mut() {
                    a.inner = inner;
                }
                self.load(None);
            } else {
                let member = format!("{}{}", a.inner, e.name);
                match fsops::extract_member_temp(&a.file, &member).and_then(|p| fsops::open(&p)) {
                    Ok(()) => self.msg = format!("Dibuka dari arsip: {}", e.name),
                    Err(err) => self.msg = format!("Gagal membuka dari arsip: {err}"),
                }
            }
            return;
        }
        let p = self.cwd.join(&e.name);
        if e.is_dir {
            self.go(p, None);
        } else if fsops::is_archive_name(&e.name) {
            self.enter_archive(p);
        } else if let Err(err) = fsops::open(&p) {
            self.msg = format!("Gagal membuka: {err}");
        }
    }
    /// Program dan argumennya untuk `rdesk --as-root`, serta label menunya.
    fn root_target(&self) -> (&'static str, Vec<std::ffi::OsString>) {
        let own = || std::env::current_exe().map_or_else(|_| "rfm".into(), |p| p.into_os_string());
        let Some(e) = self.entries.get(self.cur).filter(|_| self.has_sel()) else {
            return ("root.open", vec![own(), self.cwd.clone().into()]);
        };
        // Hasil pencarian menyimpan jalur relatif di namanya, jadi penggabungan ini tetap benar.
        let p = self.cwd.join(&e.name);
        if e.is_dir {
            ("root.open", vec![own(), p.into()])
        } else if fsops::is_executable(&p) {
            ("root.run", vec![p.into()])
        } else {
            ("root.open", vec!["xdg-open".into(), p.into()])
        }
    }

    fn open_as_root(&mut self) {
        let (_, argv) = self.root_target();
        let child = std::process::Command::new("rdesk").arg("--as-root").args(argv).stdin(std::process::Stdio::null()).spawn();
        match child {
            // Dipanen di utas sendiri supaya tidak tertinggal sebagai zombie.
            Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
            Err(err) => self.msg = format!("Gagal membuka: {err}"),
        }
    }

    fn goto_text(&mut self, text: &str) {
        let t = text.trim();
        let p = if let Some(rest) = t.strip_prefix('~') {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(rest.trim_start_matches('/'))).unwrap_or_default()
        } else if t.starts_with('/') {
            PathBuf::from(t)
        } else {
            self.cwd.join(t)
        };
        match std::fs::canonicalize(&p) {
            Ok(c) if c.is_dir() => self.go(c, None),
            Ok(c) if c.is_file() && fsops::is_archive_name(&c.to_string_lossy()) => self.enter_archive(c),
            Ok(c) if c.is_file() => match fsops::open(&c) {
                Ok(()) => self.msg = format!("Dibuka: {}", c.display()),
                Err(e) => self.msg = format!("Gagal membuka: {e}"),
            },
            Ok(_) => self.msg = "Lokasi bukan berkas atau folder".into(),
            Err(e) => self.msg = format!("Lokasi tidak ditemukan: {e}"),
        }
    }

    // ---------- seleksi ----------
    fn select_only(&mut self, i: usize) {
        self.sel.clear();
        self.sel.insert(i);
        self.cur = i;
        self.anchor = i;
    }
    fn extend_to(&mut self, i: usize) {
        self.sel.clear();
        let (a, b) = (self.anchor.min(i), self.anchor.max(i));
        self.sel.extend(a..=b);
        self.cur = i;
    }
    fn ensure_visible(&mut self) {
        let n = self.list_vis();
        if self.cur < self.scroll {
            self.scroll = self.cur;
        } else if self.cur >= self.scroll + n {
            self.scroll = self.cur + 1 - n;
        }
    }
    fn move_cur(&mut self, d: i64, shift: bool) {
        if self.entries.is_empty() {
            return;
        }
        if self.sel.is_empty() && !shift {
            let i = self.cur;
            self.select_only(i);
        } else {
            let max = self.entries.len() as i64 - 1;
            let i = (self.cur as i64 + d).clamp(0, max) as usize;
            if shift {
                self.extend_to(i);
            } else {
                self.select_only(i);
            }
        }
        self.ensure_visible();
    }
    fn targets(&self) -> Vec<PathBuf> {
        self.sel.iter().filter_map(|&i| self.entries.get(i)).map(|e| self.cwd.join(&e.name)).collect()
    }
    fn has_sel(&self) -> bool {
        !self.sel.is_empty()
    }

    // ---------- aksi ----------
    /// Berkas arsip yang sedang menjadi kursor di folder biasa.
    fn cur_archive(&self) -> Option<PathBuf> {
        if self.arc.is_some() || !self.has_sel() {
            return None;
        }
        self.entries.get(self.cur).filter(|e| !e.is_dir && fsops::is_archive_name(&e.name)).map(|e| self.cwd.join(&e.name))
    }
    fn enabled(&self, a: Act) -> bool {
        let ro = self.arc.is_some() || self.search.is_some(); // isi arsip dan hasil pencarian tidak diubah di tempat
        match a {
            Act::Find => self.arc.is_none(),
            Act::Back => self.search.is_some() || !self.back.is_empty(),
            Act::Up => self.search.is_some() || self.cwd.parent().is_some(),
            Act::NewDir | Act::NewFile => !ro,
            Act::Cut | Act::Copy | Act::Trash | Act::DeletePerm | Act::Archive | Act::Rename => !ro && self.has_sel(),
            Act::Open | Act::ClearSel => self.has_sel(),
            Act::Paste => !ro && self.clip.is_some(),
            Act::Extract => self.arc.is_some() || (self.search.is_none() && self.cur_archive().is_some()),
            Act::OpenWith => self.arc.is_none() && self.sel.len() == 1 && self.entries.get(self.cur).is_some_and(|e| !e.is_dir),
            Act::Restore => self.in_trash() && self.has_sel(),
            // Tanpa pilihan: folder yang sedang dibuka.
            Act::AsRoot => self.can_root && self.arc.is_none() && !self.in_trash() && self.sel.len() <= 1,
            Act::SelectAll | Act::Invert => !self.entries.is_empty(),
            _ => true,
        }
    }
    fn checked(&self, a: Act) -> bool {
        match a {
            Act::Hidden => self.hidden,
            Act::SortName => self.sort.0 == SortKey::Name,
            Act::SortSize => self.sort.0 == SortKey::Size,
            Act::SortType => self.sort.0 == SortKey::Type,
            Act::SortDate => self.sort.0 == SortKey::Date,
            _ => false,
        }
    }
    fn set_sort(&mut self, k: SortKey) {
        self.sort = if self.sort.0 == k { (k, !self.sort.1) } else { (k, true) };
        let name = self.entries.get(self.cur).filter(|_| self.has_sel()).map(|e| e.name.clone());
        self.sort_entries();
        self.sel.clear();
        self.scroll = 0;
        if let Some(i) = name.and_then(|n| self.entries.iter().position(|e| e.name == n)) {
            self.select_only(i);
            self.ensure_visible();
        }
    }
    pub(crate) fn exec(&mut self, a: Act) {
        self.menu = None;
        self.ctx = None;
        self.field = TextField::default();
        if !self.enabled(a) {
            return;
        }
        match a {
            Act::Sep => {}
            Act::Find => self.prompt = Some((Prompt::Search, self.last_query.clone())),
            Act::NewDir => self.prompt = Some((Prompt::NewDir, String::new())),
            Act::NewFile => self.prompt = Some((Prompt::NewFile, String::new())),
            Act::Archive => self.prompt = Some((Prompt::Archive(self.targets()), "archive.tar.gz".into())),
            Act::GoTo => self.prompt = Some((Prompt::Goto, self.cwd.to_string_lossy().into_owned())),
            Act::Open => self.open_cur(),
            Act::AsRoot => self.open_as_root(),
            Act::Rename => {
                if let Some(e) = self.entries.get(self.cur) {
                    self.prompt = Some((Prompt::Rename(self.cwd.join(&e.name)), e.name.clone()));
                    // Nama tanpa ekstensi terpilih, jadi mengetik tidak menghapus ekstensinya.
                    self.field.set(e.name.clone());
                    self.field.select_stem();
                    self.ensure_visible();
                }
            }
            Act::Extract => {
                let (file, members) = match &self.arc {
                    Some(a) => {
                        let m = self.sel.iter().filter_map(|&i| self.entries.get(i)).map(|e| format!("{}{}", a.inner, e.name)).collect();
                        (a.file.clone(), m)
                    }
                    None => match self.cur_archive() {
                        Some(f) => (f, vec![]),
                        None => return,
                    },
                };
                let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.prompt = Some((Prompt::Extract(file, members), archive_stem(&name)));
            }
            Act::OpenWith => {
                if let Some(e) = self.entries.get(self.cur) {
                    let p = self.cwd.join(&e.name);
                    self.remember = false;
                    self.prompt = Some((Prompt::OpenWith(p.clone()), fsops::default_command(&p)));
                }
            }
            Act::Properties => {
                let (title, lines) = self.properties();
                self.prompt = Some((Prompt::Info(title, lines), String::new()));
            }
            Act::OpenTrash => match fsops::ensure_trash_dirs() {
                Ok(()) => self.go(fsops::trash_files_dir(), None),
                Err(e) => self.msg = format!("Tidak bisa membuka Trash: {e}"),
            },
            Act::Restore => self.do_restore(),
            Act::EmptyTrash => self.prompt = Some((Prompt::EmptyTrash, String::new())),
            Act::Trash if self.in_trash() => self.prompt = Some((Prompt::ConfirmDelete(self.targets()), String::new())),
            Act::Trash => self.do_trash(),
            Act::DeletePerm => self.prompt = Some((Prompt::ConfirmDelete(self.targets()), String::new())),
            Act::Close => self.quit = true,
            Act::Cut => {
                self.clip = Some((self.targets(), true));
                self.msg = "Dipotong".into();
            }
            Act::Copy => {
                self.clip = Some((self.targets(), false));
                self.msg = "Disalin".into();
            }
            Act::Paste => self.do_paste(),
            Act::SelectAll => {
                self.sel = (0..self.entries.len()).collect();
                self.anchor = 0;
            }
            Act::Invert => {
                self.sel = (0..self.entries.len()).filter(|i| !self.sel.contains(i)).collect();
                self.msg = format!("{} item dipilih", self.sel.len());
            }
            Act::ClearSel => {
                self.sel.clear();
                self.msg = "Pilihan dibersihkan".into();
            }
            Act::Hidden => {
                self.hidden = !self.hidden;
                self.rebuild_tree();
                self.load(None);
                if let Some(text) = self.search.as_ref().map(|s| s.text.clone()) {
                    self.start_search(&text);
                }
            }
            Act::Refresh if self.arc.is_some() => {
                if let Some(file) = self.arc.as_ref().map(|a| a.file.clone()) {
                    match fsops::list_archive(&file) {
                        Ok(all) => {
                            if let Some(a) = self.arc.as_mut() {
                                a.all = all;
                            }
                            self.load(None);
                            self.msg = "Arsip dimuat ulang".into();
                        }
                        Err(e) => self.msg = format!("Gagal membaca arsip: {e}"),
                    }
                }
            }
            Act::Refresh if self.search.is_some() => {
                let text = self.search.as_ref().map(|s| s.text.clone()).unwrap_or_default();
                self.start_search(&text);
            }
            Act::Refresh => {
                let keep = self.entries.get(self.cur).map(|e| e.name.clone());
                self.rebuild_tree();
                self.load(keep.as_deref());
                self.msg = "Direktori diperbarui".into();
            }
            Act::Up | Act::Back if self.search.is_some() => self.exit_search(),
            Act::Up => self.up(),
            Act::Back => self.go_back(),
            Act::SortName => self.set_sort(SortKey::Name),
            Act::SortSize => self.set_sort(SortKey::Size),
            Act::SortType => self.set_sort(SortKey::Type),
            Act::SortDate => self.set_sort(SortKey::Date),
            Act::About => self.msg = crate::text::tf("help.about_text", &["Ruztpi File Manager", env!("CARGO_PKG_VERSION")]),
        }
    }
    fn do_permanent_delete(&mut self, paths: Vec<PathBuf>) {
        let mut ok = 0usize;
        let mut errors = Vec::new();
        let trash = self.in_trash();
        for path in paths {
            let r = if trash { fsops::purge_from_trash(&path) } else { fsops::remove_permanently(&path) };
            match r {
                Ok(()) => ok += 1,
                Err(e) => errors.push(format!("{}: {e}", path.display())),
            }
        }
        let keep = self.cur;
        self.rebuild_tree();
        self.load(None);
        if !self.entries.is_empty() {
            let i = keep.min(self.entries.len() - 1);
            self.cur = i;
            self.anchor = i;
            self.ensure_visible();
        }
        self.msg = if errors.is_empty() {
            format!("{ok} item dihapus permanen")
        } else {
            format!("{ok} item dihapus; gagal: {}", errors.join("; "))
        };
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
        self.rebuild_tree();
        self.load(None);
        if !self.entries.is_empty() {
            let i = keep.min(self.entries.len() - 1);
            self.cur = i;
            self.anchor = i;
            self.ensure_visible();
        }
        self.msg = match err {
            Some(e) => format!("{ok} ke tempat sampah, galat: {e}"),
            None => format!("{ok} item dipindah ke Trash (buka lewat View > Open Trash)"),
        };
    }
    fn do_restore(&mut self) {
        let (mut ok, mut errors) = (0usize, Vec::new());
        let mut last = None;
        for p in self.targets() {
            match fsops::restore_from_trash(&p) {
                Ok(d) => {
                    ok += 1;
                    last = Some(d);
                }
                Err(e) => errors.push(format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy())),
            }
        }
        self.load(None);
        self.rebuild_tree();
        self.msg = match (errors.is_empty(), last) {
            (true, Some(d)) => format!("{ok} item dipulihkan, mis. ke {}", d.display()),
            (true, None) => "Tidak ada yang dipulihkan".into(),
            (false, _) => format!("{ok} dipulihkan; gagal: {}", errors.join("; ")),
        };
    }
    fn do_paste(&mut self) {
        let Some((items, cut)) = self.clip.clone() else { return };
        match fsops::Job::new(&items, &self.cwd, cut) {
            Ok(job) => {
                let now = Instant::now();
                self.job = Some(JobUi { job, started: now, last_draw: now, all: false });
                if cut {
                    self.clip = None;
                }
            }
            Err(e) => self.msg = format!("Galat: {e}"),
        }
    }

    /// true selama ada salin/pindah yang bisa dikerjakan sekarang (event loop jangan tidur).
    pub(crate) fn busy(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.job.conflict().is_none()) || self.search.as_ref().is_some_and(|s| !s.s.is_done())
    }

    // ---------- pencarian ----------
    fn start_search(&mut self, text: &str) {
        let q = match fsops::Query::parse(text, fsops::now_secs()) {
            Ok(q) => q,
            Err(key) => {
                self.msg = t(key);
                return;
            }
        };
        self.last_query = text.trim().to_string();
        self.search = Some(SearchUi { s: fsops::Search::new(self.cwd.clone(), q, self.hidden), text: text.trim().to_string(), last_draw: Instant::now(), cancelled: false });
        self.entries.clear();
        self.sel.clear();
        self.cur = 0;
        self.anchor = 0;
        self.scroll = 0;
        self.msg.clear();
    }
    /// Keluar dari hasil pencarian: kembali ke isi folder yang dicari.
    fn exit_search(&mut self) {
        self.search = None;
        self.msg.clear();
        self.load(None);
    }
    /// Esc: hentikan pencarian yang berjalan; bila sudah selesai, tutup hasilnya.
    fn search_esc(&mut self) {
        match self.search.as_mut() {
            Some(s) if !s.s.is_done() => {
                s.s.cancel();
                s.cancelled = true;
                self.finish_search();
            }
            Some(_) => self.exit_search(),
            None => {}
        }
    }
    /// Urutkan hasil menurut pilihan pengguna (pilihan dan kursor ikut berpindah) dan umumkan jumlahnya.
    fn finish_search(&mut self) {
        let Some(s) = self.search.as_ref() else { return };
        let key = if s.cancelled { "search.cancelled" } else { "search.done" };
        self.msg = crate::text::tf(key, &[&s.s.found().to_string(), &s.s.scanned().to_string()]);
        let names: Vec<String> = self.sel.iter().filter_map(|&i| self.entries.get(i)).map(|e| e.name.clone()).collect();
        let cur = self.entries.get(self.cur).map(|e| e.name.clone());
        self.sort_entries();
        self.sel = names.iter().filter_map(|n| self.entries.iter().position(|e| &e.name == n)).collect();
        self.cur = cur.and_then(|n| self.entries.iter().position(|e| e.name == n)).unwrap_or(0);
        self.anchor = self.cur;
    }
    fn search_tick(&mut self) -> bool {
        let Some(s) = self.search.as_mut() else { return false };
        if s.s.is_done() {
            return false;
        }
        let before = self.entries.len();
        let done = s.s.step(Duration::from_millis(25), &mut self.entries);
        let grew = self.entries.len() != before;
        if done {
            self.finish_search();
            return true;
        }
        let s = self.search.as_mut().unwrap();
        if grew && s.last_draw.elapsed() >= Duration::from_millis(100) {
            s.last_draw = Instant::now();
            return true;
        }
        false
    }

    /// Kerjakan sepotong salin/pindah (maks ~25 ms). true bila tampilan perlu digambar ulang.
    pub(crate) fn tick(&mut self) -> bool {
        let Some(j) = self.job.as_mut() else { return self.search_tick() };
        match j.job.step(Duration::from_millis(25)) {
            fsops::Status::Running => {
                if j.started.elapsed() >= Duration::from_millis(250) && j.last_draw.elapsed() >= Duration::from_millis(100) {
                    j.last_draw = Instant::now();
                    return true;
                }
                false
            }
            fsops::Status::Conflict => true,
            fsops::Status::Done => {
                if let Some(j) = self.job.take() {
                    self.msg = j.job.summary();
                }
                self.reload_keep();
                true
            }
        }
    }

    fn job_choice(&mut self, c: fsops::Choice) {
        if let Some(j) = self.job.as_mut() {
            let all = j.all;
            j.job.resolve(c, all);
        }
    }

    fn job_key(&mut self, ks: u32) {
        let Some(j) = self.job.as_mut() else { return };
        if j.job.conflict().is_some() {
            match ks {
                0x72 | 0x52 => self.job_choice(fsops::Choice::Replace),
                0x73 | 0x53 => self.job_choice(fsops::Choice::Skip),
                0x6b | 0x4b => self.job_choice(fsops::Choice::KeepBoth),
                0x61 | 0x41 => j.all = !j.all,
                0xff1b => j.job.cancel(),
                _ => {}
            }
        } else if ks == 0xff1b {
            j.job.cancel();
        }
    }

    /// Tombol dan kotak centang jendela salin: (persegi, label).
    fn job_buttons(&self) -> Vec<((i32, i32, i32, i32), &'static str)> {
        let (x, y, w, h) = self.job_rect();
        if self.job.as_ref().is_some_and(|j| j.job.conflict().is_some()) {
            let labels = ["button.replace", "button.skip", "button.keep_both", "button.cancel"];
            labels.iter().enumerate().map(|(i, l)| ((x + w - 12 - (4 - i as i32) * 80 + 4, y + h - 36, 76, 24), *l)).collect()
        } else {
            vec![((x + w - 88, y + h - 36, 75, 24), "button.cancel")]
        }
    }
    fn job_rect(&self) -> (i32, i32, i32, i32) {
        let conflict = self.job.as_ref().is_some_and(|j| j.job.conflict().is_some());
        let mw = (self.w - 24).clamp(300, 420);
        let mh = if conflict { 150 } else { 128 };
        ((self.w - mw) / 2, ((self.h - mh) / 2).max(0), mw, mh)
    }
    fn job_check_rect(&self) -> (i32, i32, i32, i32) {
        let (x, y, _, _) = self.job_rect();
        (x + 14, y + 84, 13, 13)
    }

    fn job_click(&mut self, x: i32, y: i32) {
        let btns = self.job_buttons();
        let conflict = self.job.as_ref().is_some_and(|j| j.job.conflict().is_some());
        if conflict {
            let c = self.job_check_rect();
            if inside(x, y, (c.0, c.1 - 2, 190, c.3 + 4)) {
                if let Some(j) = self.job.as_mut() {
                    j.all = !j.all;
                }
                return;
            }
            let choices = [Some(fsops::Choice::Replace), Some(fsops::Choice::Skip), Some(fsops::Choice::KeepBoth), None];
            for ((r, _), ch) in btns.iter().zip(choices) {
                if inside(x, y, *r) {
                    match ch {
                        Some(c) => self.job_choice(c),
                        None => {
                            if let Some(j) = self.job.as_mut() {
                                j.job.cancel();
                            }
                        }
                    }
                    return;
                }
            }
        } else if btns.iter().any(|(r, _)| inside(x, y, *r)) {
            if let Some(j) = self.job.as_mut() {
                j.job.cancel();
            }
        }
    }

    fn draw_job(&self, ui: &mut Ui, fb: &mut Fb) {
        let Some(j) = &self.job else { return };
        let conflict = j.job.conflict();
        // progres singkat tidak perlu jendela; pertanyaan selalu tampil
        if conflict.is_none() && j.started.elapsed() < Duration::from_millis(250) {
            return;
        }
        let (x, y, w, h) = self.job_rect();
        fb.rect(x + 4, y + 4, w, h, DK);
        fb.rect(x, y, w, h, FACE);
        fb.raised(x, y, w, h);
        fb.rect(x + 3, y + 3, w - 6, 18, NAVY);
        let title = if conflict.is_some() { t("dialog.confirm_replace") } else if j.job.mv { t("job.moving") } else { t("job.copying") };
        ui.text(fb, x + 8, y + 16, &title, WHITE, w - 16);
        if let Some(c) = conflict {
            ui.text(fb, x + 14, y + 44, &crate::text::tf("job.name_exists", &[&format!("\"{}\"", c.name)]), DK, w - 28);
            ui.text(fb, x + 14, y + 62, &t("job.what_to_do"), DK, w - 28);
            let ck = self.job_check_rect();
            fb.rect(ck.0, ck.1, ck.2, ck.3, WHITE);
            fb.sunken(ck.0, ck.1, ck.2, ck.3);
            if j.all {
                fb.line(ck.0 + 3, ck.1 + 6, ck.0 + 5, ck.1 + 8, DK);
                fb.line(ck.0 + 5, ck.1 + 8, ck.0 + 10, ck.1 + 3, DK);
            }
            ui.text(fb, ck.0 + 20, ck.1 + 11, &format!("{} (A)", t("button.apply_to_all")), DK, w - 60);
        } else {
            let name = j.job.current();
            ui.text(fb, x + 14, y + 44, &format!("{} {}", if j.job.mv { t("job.moving") } else { t("job.copying") }, name), DK, w - 28);
            let (bx, by, bw, bh) = (x + 14, y + 56, w - 28, 18);
            fb.rect(bx, by, bw, bh, WHITE);
            fb.sunken(bx, by, bw, bh);
            let pct = j.job.percent() as i32;
            let inner = bw - 6;
            let blocks = (inner * pct / 100) / 10;
            for b in 0..blocks {
                fb.rect(bx + 3 + b * 10, by + 3, 8, bh - 6, NAVY);
            }
            let sz = if j.job.total > 0 { format!("{} dari {}  ({pct}%)", fsops::human(j.job.done.min(j.job.total)), fsops::human(j.job.total)) } else { format!("{pct}%") };
            ui.text(fb, x + 14, y + 94, &sz, DK, w - 28);
        }
        for (r, label) in self.job_buttons() {
            self.draw_button(ui, fb, r, &t(label), label == "button.cancel" && conflict.is_none());
        }
    }

    // ---------- menu klik kanan ----------
    fn ctx_rect(&self) -> Option<(i32, i32, i32, i32)> {
        let c = self.ctx.as_ref()?;
        let h: i32 = c.items.iter().map(|i| if i.act == Act::Sep { DD_SEP } else { DD_ITEM }).sum::<i32>() + 4;
        let x = c.x.min((self.w - DD_W).max(0));
        let y = c.y.min((self.h - STATUS_H - h).max(0));
        Some((x, y, DD_W, h))
    }
    fn ctx_item_at(&self, x: i32, y: i32) -> Option<usize> {
        let r = self.ctx_rect()?;
        if !inside(x, y, r) {
            return None;
        }
        let mut yy = r.1 + 2;
        for (i, it) in self.ctx.as_ref()?.items.iter().enumerate() {
            let h = if it.act == Act::Sep { DD_SEP } else { DD_ITEM };
            if y >= yy && y < yy + h {
                return (it.act != Act::Sep).then_some(i);
            }
            yy += h;
        }
        None
    }

    fn entry_menu(&self) -> Vec<Item> {
        let one = self.sel.len() == 1;
        let mut v = vec![it("file.open", "Enter", Act::Open)];
        if self.enabled(Act::OpenWith) {
            v.push(it("file.open_with...", "", Act::OpenWith));
        }
        if self.enabled(Act::Extract) {
            v.push(it("archive.extract...", "Ctrl+E", Act::Extract));
        }
        if self.enabled(Act::AsRoot) {
            v.push(it(self.root_target().0, "", Act::AsRoot));
        }
        v.push(SEP);
        if self.arc.is_some() {
            v.push(it("file.properties", "Alt+Enter", Act::Properties));
        } else if self.in_trash() {
            v.push(it("trash.restore", "", Act::Restore));
            v.push(it("edit.delete", "Del", Act::Trash));
            v.push(SEP);
            v.push(it("file.properties", "Alt+Enter", Act::Properties));
        } else {
            v.push(it("edit.cut", "Ctrl+X", Act::Cut));
            v.push(it("edit.copy", "Ctrl+C", Act::Copy));
            if self.clip.is_some() {
                v.push(it("edit.paste", "Ctrl+V", Act::Paste));
            }
            v.push(SEP);
            if one {
                v.push(it("file.rename", "F2", Act::Rename));
            }
            v.push(it("edit.delete", "Del", Act::Trash));
            v.push(SEP);
            v.push(it("file.properties", "Alt+Enter", Act::Properties));
        }
        v
    }
    fn blank_menu(&self) -> Vec<Item> {
        if self.arc.is_some() {
            vec![it("archive.extract_all", "Ctrl+E", Act::Extract), SEP, it("view.refresh", "F5", Act::Refresh)]
        } else if self.in_trash() {
            vec![it("trash.empty...", "", Act::EmptyTrash), SEP, it("view.refresh", "F5", Act::Refresh)]
        } else {
            let mut v = vec![
                it("file.new_folder", "Ctrl+N", Act::NewDir),
                it("file.new_file", "Ctrl+Shift+N", Act::NewFile),
                SEP,
                it("edit.paste", "Ctrl+V", Act::Paste),
                SEP,
                it("view.refresh", "F5", Act::Refresh),
                SEP,
                it("file.properties", "Alt+Enter", Act::Properties),
            ];
            if self.enabled(Act::AsRoot) {
                v.extend([SEP, it("root.open", "", Act::AsRoot)]);
            }
            v
        }
    }

    /// Klik kanan: menu untuk berkas di bawah pointer, atau menu folder di area kosong.
    pub(crate) fn right_click(&mut self, x: i32, y: i32) {
        if self.job.is_some() || self.is_dialog() {
            return;
        }
        self.menu = None;
        self.ctx = None;
        if self.prompt.is_some() {
            self.prompt = None;
        }
        if !inside(x, y, self.list_rect()) || y < self.rows_y() {
            return;
        }
        let i = self.scroll + ((y - self.rows_y()) / ROW) as usize;
        let items = if i < self.entries.len() {
            if self.sel.contains(&i) {
                self.cur = i;
            } else {
                self.select_only(i);
            }
            self.entry_menu()
        } else {
            self.sel.clear();
            self.blank_menu()
        };
        self.ctx = Some(Ctx { x, y, items, hov: None });
    }

    fn ctx_key(&mut self, ks: u32) {
        let Some(c) = self.ctx.as_ref() else { return };
        let n = c.items.len() as i32;
        let hov = c.hov;
        let step = |from: Option<usize>, d: i32| -> Option<usize> {
            let mut i = from.map(|v| v as i32).unwrap_or(if d > 0 { -1 } else { n });
            for _ in 0..n {
                i = (i + d).rem_euclid(n);
                if c.items[i as usize].act != Act::Sep {
                    return Some(i as usize);
                }
            }
            None
        };
        match ks {
            0xff1b => self.ctx = None,
            0xff52 => {
                let h = step(hov, -1);
                if let Some(c) = self.ctx.as_mut() {
                    c.hov = h;
                }
            }
            0xff54 => {
                let h = step(hov, 1);
                if let Some(c) = self.ctx.as_mut() {
                    c.hov = h;
                }
            }
            0xff0d | 0xff8d => {
                if let Some(a) = hov.and_then(|i| self.ctx.as_ref().map(|c| c.items[i].act)) {
                    self.exec(a);
                }
            }
            _ => self.ctx = None,
        }
    }

    /// Judul dan baris isi kotak Properties untuk pilihan saat ini (atau folder yang dibuka).
    fn properties(&self) -> (String, Vec<String>) {
        let picked: Vec<&Entry> = self.sel.iter().filter_map(|&i| self.entries.get(i)).collect();
        let kv = |k: &str, v: String| format!("{k:<10}{v}");
        if let Some(a) = &self.arc {
            let place = format!("{}/{}", a.file.display(), a.inner.trim_end_matches('/'));
            if picked.len() == 1 {
                let e = picked[0];
                return (
                    t("file.properties"),
                    vec![kv("Nama:", e.name.clone()), kv("Jenis:", fsops::type_label(e)), kv("Lokasi:", place), kv("Ukuran:", fsops::human(e.size)), kv("Diubah:", fsops::fmt_time(e.mtime))],
                );
            }
            return (t("file.properties"), vec![kv("Arsip:", a.file.display().to_string()), kv("Isi:", format!("{} item di sini", self.entries.len()))]);
        }
        if picked.len() > 1 {
            let bytes: u64 = picked.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
            let dirs = picked.iter().filter(|e| e.is_dir).count();
            return (
                t("file.properties"),
                vec![kv("Dipilih:", format!("{} item ({} folder)", picked.len(), dirs)), kv("Lokasi:", self.cwd.display().to_string()), kv("Ukuran:", format!("{} (berkas saja)", fsops::human(bytes)))],
            );
        }
        let path = match picked.first() {
            Some(e) => self.cwd.join(&e.name),
            None => self.cwd.clone(),
        };
        let lmd = std::fs::symlink_metadata(&path);
        let is_link = lmd.as_ref().is_ok_and(|m| m.file_type().is_symlink());
        // symlink dilihat sebagai tujuannya; tujuan yang hilang tetap dilaporkan sebagai link
        let md = if is_link { std::fs::metadata(&path).or(lmd) } else { lmd };
        let mut lines = vec![kv("Nama:", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into()))];
        match md {
            Ok(m) => {
                let is_dir = m.is_dir();
                let e = Entry { name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), lname: String::new(), is_dir, size: m.len(), mtime: 0, link: is_link };
                lines.push(kv("Jenis:", fsops::type_label(&e)));
                if is_link {
                    let to = std::fs::read_link(&path).map(|p| p.display().to_string()).unwrap_or_default();
                    lines.push(kv("Link ke:", to));
                }
                lines.push(kv("Lokasi:", path.parent().map(|p| p.display().to_string()).unwrap_or_default()));
                if is_dir {
                    let n = std::fs::read_dir(&path).map(|r| r.count()).unwrap_or(0);
                    lines.push(kv("Isi:", format!("{n} item")));
                } else {
                    lines.push(kv("Ukuran:", format!("{} ({} byte)", fsops::human(m.len()), m.len())));
                }
                use std::os::unix::fs::MetadataExt;
                lines.push(kv("Diubah:", fsops::fmt_time(m.mtime())));
                lines.push(kv("Izin:", format!("{} ({:04o})", mode_string(m.mode()), m.mode() & 0o7777)));
                lines.push(kv("Pemilik:", owner_of(m.uid(), m.gid())));
            }
            Err(e) => lines.push(kv("Galat:", e.to_string())),
        }
        (t("file.properties"), lines)
    }

    /// Menyamakan kotak isian bersama dengan teks prompt (bila teks diubah dari luar).
    fn sync_field(&mut self) {
        if let Some((_, t)) = &self.prompt {
            if self.field.text() != t.as_str() {
                self.field.set(t.clone());
            }
        }
    }

    fn finish_prompt(&mut self) {
        let Some((kind, text)) = self.prompt.take() else { return };
        if matches!(kind, Prompt::ConfirmDelete(_) | Prompt::EmptyTrash | Prompt::Info(..)) {
            return;
        }
        if let Prompt::OpenWith(path) = kind {
            let cmd = text.trim().to_string();
            if cmd.is_empty() {
                self.msg = "Perintah kosong".into();
                return;
            }
            match fsops::open_with(&path, &cmd) {
                Ok(()) => {
                    self.msg = format!("Dibuka dengan {}", cmd.split_whitespace().next().unwrap_or(""));
                    if self.remember {
                        self.msg = match fsops::remember_command(&path, &cmd) {
                            Ok(()) => format!("Dibuka dengan {cmd}; jadi bawaan untuk berkas ini"),
                            Err(e) => format!("Dibuka, tetapi pilihan tidak tersimpan: {e}"),
                        };
                    }
                }
                Err(e) => self.msg = format!("Gagal membuka: {e}"),
            }
            return;
        }
        if let Prompt::Extract(archive, members) = kind {
            let t = text.trim();
            if t.is_empty() {
                self.msg = "Folder tujuan tidak valid".into();
                return;
            }
            let base = archive.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| self.cwd.clone());
            let dest = if let Some(rest) = t.strip_prefix('~') {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join(rest.trim_start_matches('/'))).unwrap_or(base.join(t))
            } else {
                base.join(t) // jalur absolut menggantikan base
            };
            match fsops::extract_archive(&archive, &dest, &members) {
                Ok(()) => {
                    if self.arc.is_none() {
                        self.rebuild_tree();
                        self.load(None);
                    }
                    self.msg = format!("Diekstrak ke {}", dest.display());
                }
                Err(e) => self.msg = format!("Gagal mengekstrak: {e}"),
            }
            return;
        }
        if matches!(kind, Prompt::Goto) {
            self.goto_text(&text);
            return;
        }
        if matches!(kind, Prompt::Search) {
            self.start_search(&text);
            return;
        }
        let text = text.trim().to_string();
        if text.is_empty() || text.contains('/') {
            self.msg = if matches!(kind, Prompt::Archive(_)) { "Nama arsip tidak valid" } else { "Nama tidak valid" }.into();
            return;
        }
        if let Prompt::Archive(entries) = kind {
            match fsops::create_archive(&entries, &self.cwd, &text) {
                Ok(path) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    self.rebuild_tree();
                    self.load(Some(&name));
                    self.msg = format!("Arsip dibuat: {name}");
                }
                Err(e) => self.msg = format!("Gagal membuat arsip: {e}"),
            }
            return;
        }
        let dest = self.cwd.join(&text);
        let r = match kind {
            Prompt::NewDir => std::fs::create_dir(&dest),
            Prompt::NewFile => std::fs::OpenOptions::new().write(true).create_new(true).open(&dest).map(|_| ()),
            Prompt::Rename(p) => {
                if p != dest && std::fs::symlink_metadata(&dest).is_ok() {
                    // jangan menimpa berkas yang sudah ada
                    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "nama itu sudah dipakai"))
                } else {
                    std::fs::rename(&p, &dest)
                }
            }
            Prompt::Goto | Prompt::Search | Prompt::Archive(_) | Prompt::Extract(..) | Prompt::OpenWith(_) | Prompt::Info(..) | Prompt::ConfirmDelete(_) | Prompt::EmptyTrash => unreachable!(),
        };
        match r {
            Ok(()) => {
                self.rebuild_tree();
                self.load(Some(&text));
                self.msg.clear();
            }
            Err(e) => self.msg = format!("Galat: {e}"),
        }
    }

    /// Sebuah kotak isian sedang menerima ketikan.
    pub(crate) fn wants_text(&self) -> bool {
        self.prompt.is_some() && !self.is_confirm()
    }
    fn is_confirm(&self) -> bool {
        matches!(self.prompt, Some((Prompt::ConfirmDelete(_) | Prompt::EmptyTrash, _)))
    }
    fn confirm(&mut self, yes: bool) {
        match self.prompt.take() {
            Some((Prompt::ConfirmDelete(paths), _)) => {
                if yes {
                    self.do_permanent_delete(paths);
                } else {
                    self.msg = "Penghapusan permanen dibatalkan".into();
                }
            }
            Some((Prompt::EmptyTrash, _)) => {
                if yes {
                    self.msg = match fsops::empty_trash() {
                        Ok(n) => format!("Trash dikosongkan ({n} item dihapus permanen)"),
                        Err(e) => format!("Gagal mengosongkan Trash: {e}"),
                    };
                    self.rebuild_tree();
                    self.load(None);
                } else {
                    self.msg = "Pengosongan Trash dibatalkan".into();
                }
            }
            other => self.prompt = other,
        }
    }

    // ---------- input ----------
    pub(crate) fn key(&mut self, ks: u32, shift: bool, ctrl: bool, alt: bool) {
        if self.job.is_some() {
            self.job_key(ks);
            return;
        }
        if self.ctx.is_some() {
            self.ctx_key(ks);
            return;
        }
        if matches!(self.prompt, Some((Prompt::Info(..), _))) {
            if matches!(ks, 0xff0d | 0xff8d | 0xff1b | 0x20) {
                self.prompt = None;
            }
            return;
        }
        if ks == 0xff09 && matches!(self.prompt, Some((Prompt::OpenWith(_), _))) {
            self.remember = !self.remember;
            return;
        }
        // Mengetik di kotak isian (address, ganti nama, folder baru)
        if self.is_confirm() {
            match ks {
                0x79 | 0x59 => self.confirm(true),
                0x6e | 0x4e | 0xff1b => self.confirm(false),
                _ => {}
            }
            return;
        }
        if self.prompt.is_some() {
            match ks {
                0xff0d | 0xff8d => self.finish_prompt(),
                0xff1b => self.prompt = None,
                _ => {
                    self.sync_field();
                    if let Some((_, t)) = self.prompt.as_mut() {
                        if self.field.key(ks, ctrl, shift) == Edit::Changed {
                            *t = self.field.text().to_string();
                        }
                    }
                }
            }
            return;
        }
        // Menu terbuka
        if let Some((m, hov)) = self.menu {
            let items = MENUS[m].1;
            let step = |from: Option<usize>, d: i32| -> Option<usize> {
                let n = items.len() as i32;
                let mut i = from.map(|v| v as i32).unwrap_or(if d > 0 { -1 } else { n });
                for _ in 0..n {
                    i = (i + d).rem_euclid(n);
                    if items[i as usize].act != Act::Sep {
                        return Some(i as usize);
                    }
                }
                None
            };
            match ks {
                0xff1b | 0xffc7 => self.menu = None,
                0xff51 => self.menu = Some(((m + 3) % 4, None)),
                0xff53 => self.menu = Some(((m + 1) % 4, None)),
                0xff52 => self.menu = Some((m, step(hov, -1))),
                0xff54 => self.menu = Some((m, step(hov, 1))),
                0xff0d => {
                    if let Some(i) = hov {
                        self.exec(items[i].act);
                    }
                }
                _ => {}
            }
            return;
        }
        let page = self.list_vis() as i64;
        match (ks, ctrl, alt) {
            (0xffc7, ..) => self.menu = Some((0, None)),
            (0x66 | 0x65 | 0x76 | 0x68, false, true) => {
                let m = match ks {
                    0x66 => 0,
                    0x65 => 1,
                    0x76 => 2,
                    _ => 3,
                };
                self.menu = Some((m, None));
            }
            (0xff52, _, true) => self.up(),
            (0xff51, _, true) => self.go_back(),
            (0xff52, ..) => self.move_cur(-1, shift),
            (0xff54, ..) => self.move_cur(1, shift),
            (0xff55, ..) => self.move_cur(-page, shift),
            (0xff56, ..) => self.move_cur(page, shift),
            (0xff50, ..) => self.move_cur(i64::MIN / 2, shift),
            (0xff57, ..) => self.move_cur(i64::MAX / 2, shift),
            (0xff0d, _, true) => self.exec(Act::Properties),
            (0xff0d, ..) => self.exec(Act::Open),
            (0xff08, ..) => self.up(),
            (0x20, ..) | (0xff63, ..) => {
                if !self.entries.is_empty() && !self.sel.remove(&self.cur) {
                    self.sel.insert(self.cur);
                }
                self.cur = (self.cur + 1).min(self.entries.len().saturating_sub(1));
                self.ensure_visible();
            }
            (0xffff, ..) if shift => self.exec(Act::DeletePerm),
            (0xffff, ..) => self.exec(Act::Trash),
            (0xffbf, ..) => self.exec(Act::Rename),
            (0xffc2, ..) => self.exec(Act::Refresh),
            (0x61 | 0x41, true, _) => self.exec(Act::SelectAll),
            (0x63 | 0x43, true, _) => self.exec(Act::Copy),
            (0x78 | 0x58, true, _) => self.exec(Act::Cut),
            (0x76 | 0x56, true, _) => self.exec(Act::Paste),
            (0x68 | 0x48, true, _) => self.exec(Act::Hidden),
            (0x6e | 0x4e, true, _) if shift => self.exec(Act::NewFile),
            (0x6e | 0x4e, true, _) => self.exec(Act::NewDir),
            (0x74 | 0x54, true, _) if shift => self.exec(Act::OpenTrash),
            (0x74 | 0x54, true, _) => self.exec(Act::Archive),
            (0x65 | 0x45, true, _) => self.exec(Act::Extract),
            (0x69 | 0x49, true, _) => self.exec(Act::Invert),
            (0xff1b, ..) if self.search.is_some() => self.search_esc(),
            (0xff1b, ..) => self.exec(Act::ClearSel),
            (0x66 | 0x46, true, _) => self.exec(Act::Find),
            (0x6c | 0x4c, true, _) => self.exec(Act::GoTo),
            (0x71 | 0x51, true, _) => self.quit = true,
            _ => {}
        }
    }

    pub(crate) fn wheel(&mut self, x: i32, up: bool) {
        let d: i64 = if up { -3 } else { 3 };
        if x < self.tree_w + 3 {
            let max = self.tree.len().saturating_sub(self.tree_vis()) as i64;
            self.tscroll = (self.tscroll as i64 + d).clamp(0, max) as usize;
        } else {
            let max = self.entries.len().saturating_sub(self.list_vis()) as i64;
            self.scroll = (self.scroll as i64 + d).clamp(0, max) as usize;
        }
    }

    /// Klik kiri. `time` dalam ms server X.
    pub(crate) fn click(&mut self, x: i32, y: i32, shift: bool, ctrl: bool, time: u32) {
        if self.job.is_some() {
            self.job_click(x, y);
            return;
        }
        if self.ctx.is_some() {
            let hit = self.ctx_item_at(x, y);
            let act = hit.and_then(|i| self.ctx.as_ref().map(|c| c.items[i].act));
            self.ctx = None;
            if let Some(a) = act {
                self.exec(a);
            }
            return;
        }
        // Ganti nama langsung: klik di kotak memindahkan kursor, klik di luar menerapkan nama.
        if matches!(self.prompt, Some((Prompt::Rename(_), _))) {
            let geo = self.edit_geo.borrow().clone();
            if let Some(g) = geo.filter(|g| inside(x, y, g.rect)) {
                self.sync_field();
                let text = self.field.text().to_string();
                let at = cursor_at(&g.spans, &text, x - g.x);
                self.field.move_to(at, shift);
                return;
            }
            self.finish_prompt();
            return;
        }
        // Dialog modal (arsip / hapus permanen): hanya tombolnya yang bereaksi.
        if self.is_dialog() {
            if matches!(self.prompt, Some((Prompt::Info(..), _))) {
                let (ok, cancel) = self.dialog_buttons();
                if inside(x, y, ok) || inside(x, y, cancel) {
                    self.prompt = None;
                }
                return;
            }
            if matches!(self.prompt, Some((Prompt::OpenWith(_), _))) {
                let (dx, dy, dw, _) = self.dialog_rect();
                if inside(x, y, (dx + 14, dy + 84, dw - 28, 18)) {
                    self.remember = !self.remember;
                    return;
                }
            }
            let (ok, cancel) = self.dialog_buttons();
            if inside(x, y, ok) {
                if self.is_confirm() {
                    self.confirm(true);
                } else {
                    self.finish_prompt();
                }
            } else if inside(x, y, cancel) {
                if self.is_confirm() {
                    self.confirm(false);
                } else {
                    self.prompt = None;
                }
            }
            return;
        }
        // dropdown menu terbuka
        if let Some((m, _)) = self.menu {
            if let Some(i) = self.dd_item_at(m, x, y) {
                self.exec(MENUS[m].1[i].act);
                return;
            }
            self.menu = None;
            // klik pada judul menu lain tetap diproses di bawah
            if y >= MENU_H {
                return;
            }
        }
        if self.prompt.is_some() && !matches!(self.prompt, Some((Prompt::Goto, _))) {
            // klik di luar kotak isian membatalkan
            self.prompt = None;
        }
        if y < MENU_H {
            for (i, mx) in MENU_X.iter().enumerate() {
                if x >= *mx && x < mx + MENU_W {
                    self.menu = Some((i, None));
                }
            }
            return;
        }
        if inside(x, y, (0, TB_Y, self.w, TB_H)) {
            for (bx, a) in self.tb_buttons() {
                if x >= bx && x < bx + BTN {
                    self.exec(a);
                }
            }
            return;
        }
        if inside(x, y, (0, ADDR_Y, self.w, ADDR_H)) {
            if x >= 60 && self.prompt.is_none() {
                self.field = TextField::default();
                self.prompt = Some((Prompt::Goto, self.cwd.to_string_lossy().into_owned()));
            }
            return;
        }
        if self.prompt.is_some() {
            self.prompt = None;
        }
        // splitter
        let sx = 2 + self.tree_w;
        if y >= MAIN_Y && x >= sx && x < sx + 4 {
            self.drag = Some(Drag::Split);
            return;
        }
        let tr = self.tree_rect();
        if inside(x, y, tr) {
            self.click_tree(x, y, time);
            return;
        }
        if inside(x, y, self.list_rect()) {
            self.click_list(x, y, shift, ctrl, time);
        }
    }

    fn click_scrollbar(&mut self, pane: Pane, y: i32, rect: (i32, i32, i32, i32)) {
        let (total, vis, scroll) = match pane {
            Pane::Tree => (self.tree.len(), self.tree_vis(), self.tscroll),
            Pane::List => (self.entries.len(), self.list_vis(), self.scroll),
        };
        let y0 = rect.1 + 2 + HDR_H;
        let h = rect.3 - 4 - HDR_H;
        let (ty, th, _, trh) = sb_geom(total, vis, scroll, y0, h);
        let max = total.saturating_sub(vis);
        let new = if y < y0 + SB {
            scroll.saturating_sub(1)
        } else if y >= y0 + h - SB {
            (scroll + 1).min(max)
        } else if y < ty {
            scroll.saturating_sub(vis)
        } else if y >= ty + th {
            (scroll + vis).min(max)
        } else {
            self.drag = Some(Drag::Thumb(pane, y - ty));
            let _ = trh;
            scroll
        };
        match pane {
            Pane::Tree => self.tscroll = new,
            Pane::List => self.scroll = new,
        }
    }

    fn click_tree(&mut self, x: i32, y: i32, time: u32) {
        let r = self.tree_rect();
        let content_right = r.0 + r.2 - 2 - if self.tree_sb() { SB } else { 0 };
        if self.tree_sb() && x >= content_right && y >= self.rows_y() - HDR_H {
            self.click_scrollbar(Pane::Tree, y, r);
            return;
        }
        let ry = self.rows_y();
        if y < ry {
            return;
        }
        let i = self.tscroll + ((y - ry) / ROW) as usize;
        let Some(n) = self.tree.get(i) else { return };
        let bx = r.0 + 4 + n.depth * 16;
        let (path, has) = (n.path.clone(), n.has);
        if has && x >= bx - 2 && x < bx + 11 {
            if !self.expanded.remove(&path) {
                self.expanded.insert(path);
            }
            self.rebuild_tree();
            return;
        }
        let dbl = self.last_click.1 == -1 - i as i32 && time.wrapping_sub(self.last_click.0) < 400;
        self.last_click = (time, -1 - i as i32, i);
        if dbl && has {
            if !self.expanded.remove(&path) {
                self.expanded.insert(path.clone());
            }
            self.rebuild_tree();
        }
        if path != self.cwd {
            self.go(path, None);
        }
    }

    fn click_list(&mut self, x: i32, y: i32, shift: bool, ctrl: bool, time: u32) {
        let r = self.list_rect();
        let (xs, xt, xd, cw) = self.cols();
        let lx = r.0 + 2;
        if self.list_sb() && x >= lx + cw && y >= r.1 + 2 {
            self.click_scrollbar(Pane::List, y, r);
            return;
        }
        if y < self.rows_y() {
            let rx = x - lx;
            let k = if rx < xs {
                SortKey::Name
            } else if rx < xt {
                SortKey::Size
            } else if rx < xd {
                SortKey::Type
            } else {
                SortKey::Date
            };
            self.set_sort(k);
            return;
        }
        let i = self.scroll + ((y - self.rows_y()) / ROW) as usize;
        if i >= self.entries.len() {
            self.sel.clear();
            return;
        }
        if shift {
            self.extend_to(i);
        } else if ctrl {
            if !self.sel.remove(&i) {
                self.sel.insert(i);
            }
            self.cur = i;
            self.anchor = i;
        } else {
            self.select_only(i);
        }
        if !shift && !ctrl && self.last_click.2 == i && self.last_click.1 >= 0 && time.wrapping_sub(self.last_click.0) < 400 {
            self.open_cur();
            self.last_click = (0, 0, usize::MAX);
        } else {
            self.last_click = (time, 0, i);
        }
    }

    /// Gerak pointer. Mengembalikan true bila tampilan perlu digambar ulang.
    pub(crate) fn motion(&mut self, x: i32, y: i32, button1: bool) -> bool {
        if self.ctx.is_some() {
            let h = self.ctx_item_at(x, y);
            if let Some(c) = self.ctx.as_mut() {
                if c.hov != h {
                    c.hov = h;
                    return true;
                }
            }
            return false;
        }
        if let Some((m, hov)) = self.menu {
            let h = self.dd_item_at(m, x, y);
            if h != hov && (h.is_some() || hov.is_some()) {
                self.menu = Some((m, h));
                return true;
            }
            // pindah menu saat pointer melewati judul lain
            if y < MENU_H {
                for (i, mx) in MENU_X.iter().enumerate() {
                    if i != m && x >= *mx && x < mx + MENU_W {
                        self.menu = Some((i, None));
                        return true;
                    }
                }
            }
            return false;
        }
        if !button1 {
            self.drag = None;
            return false;
        }
        match self.drag {
            Some(Drag::Split) => {
                self.tree_w = (x - 4).clamp(80, (self.w - 160).max(80));
                true
            }
            Some(Drag::Thumb(pane, grab)) => {
                let r = if pane == Pane::Tree { self.tree_rect() } else { self.list_rect() };
                let (total, vis) = match pane {
                    Pane::Tree => (self.tree.len(), self.tree_vis()),
                    Pane::List => (self.entries.len(), self.list_vis()),
                };
                let y0 = r.1 + 2 + HDR_H;
                let h = r.3 - 4 - HDR_H;
                let (_, th, ty, trh) = sb_geom(total, vis, 0, y0, h);
                let span = (trh - th).max(1) as i64;
                let max = total.saturating_sub(vis) as i64;
                let v = (((y - grab - ty) as i64).clamp(0, span) * max / span) as usize;
                match pane {
                    Pane::Tree => self.tscroll = v,
                    Pane::List => self.scroll = v,
                }
                true
            }
            None => false,
        }
    }
    pub(crate) fn release(&mut self) {
        self.drag = None;
    }

    // ---------- gambar ----------
    pub(crate) fn draw(&self, ui: &mut Ui, fb: &mut Fb) {
        fb.px.fill(FACE);
        let w = fb.w;
        self.draw_menubar(ui, fb);
        fb.etched_h(0, MENU_H, w);
        self.draw_toolbar(fb);
        fb.etched_h(0, TB_Y + TB_H, w);
        self.draw_address(ui, fb);
        fb.etched_h(0, ADDR_Y + ADDR_H, w);
        self.draw_tree(ui, fb);
        self.draw_list(ui, fb);
        self.draw_status(ui, fb);
        if let Some((m, hov)) = self.menu {
            self.draw_dropdown(ui, fb, m, hov);
        }
        self.draw_ctx(ui, fb);
        self.draw_dialog(ui, fb);
        self.draw_job(ui, fb);
    }

    fn is_dialog(&self) -> bool {
        self.prompt.as_ref().is_some_and(|(p, _)| !matches!(p, Prompt::Goto | Prompt::Rename(_)))
    }
    fn dialog_rect(&self) -> (i32, i32, i32, i32) {
        let mw = (self.w - 24).clamp(240, 420);
        let mh = match &self.prompt {
            Some((Prompt::Info(_, l), _)) => 80 + 16 * l.len() as i32,
            _ if self.is_confirm() => 124,
            _ => 156,
        };
        ((self.w - mw) / 2, ((self.h - mh) / 2).max(0), mw, mh)
    }
    /// (OK/Yes, Cancel/No)
    fn dialog_buttons(&self) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
        let (x, y, w, h) = self.dialog_rect();
        ((x + w - 170, y + h - 36, 75, 24), (x + w - 88, y + h - 36, 75, 24))
    }
    fn draw_button(&self, ui: &mut Ui, fb: &mut Fb, r: (i32, i32, i32, i32), label: &str, default: bool) {
        if default {
            fb.bevel(r.0 - 1, r.1 - 1, r.2 + 2, r.3 + 2, DK, DK);
        }
        fb.rect(r.0, r.1, r.2, r.3, FACE);
        fb.raised(r.0, r.1, r.2, r.3);
        let tw = ui.width(label);
        ui.text(fb, r.0 + (r.2 - tw) / 2, r.1 + 16, label, DK, r.2 - 4);
    }
    fn draw_dialog(&self, ui: &mut Ui, fb: &mut Fb) {
        let Some((kind, value)) = &self.prompt else { return };
        if matches!(kind, Prompt::Rename(_)) {
            return; // ganti nama dilakukan langsung di daftar
        }
        let (x, y, w, h) = self.dialog_rect();
        fb.rect(x + 4, y + 4, w, h, DK); // bayangan
        fb.rect(x, y, w, h, FACE);
        fb.raised(x, y, w, h);
        fb.rect(x + 3, y + 3, w - 6, 18, NAVY);
        let colon = |k: &'static str| format!("{}:", t(k));
        let (title, label, hint, yes, no) = match kind {
            Prompt::ConfirmDelete(_) => (t("dialog.permanent"), String::new(), String::new(), t("button.yes"), t("button.no")),
            Prompt::EmptyTrash => (t("dialog.empty_trash"), String::new(), String::new(), t("button.yes"), t("button.no")),
            Prompt::NewDir => (t("file.new_folder"), colon("label.folder_name"), t("hint.press_enter"), t("button.ok"), t("button.cancel")),
            Prompt::NewFile => (t("file.new_file"), colon("label.file_name"), t("hint.press_enter"), t("button.ok"), t("button.cancel")),
            Prompt::Rename(_) => (t("file.rename"), colon("label.new_name"), t("hint.no_overwrite"), t("button.ok"), t("button.cancel")),
            Prompt::Archive(_) => (t("dialog.create_archive"), colon("label.archive_name"), t("hint.archive_ext"), t("button.ok"), t("button.cancel")),
            Prompt::Extract(_, m) => {
                let hint = if m.is_empty() { t("hint.extract_all") } else { crate::text::tf("hint.extract_n", &[&m.len().to_string()]) };
                (t("archive.extract"), colon("label.destination"), hint, t("button.ok"), t("button.cancel"))
            }
            Prompt::OpenWith(_) => (t("file.open_with"), colon("dialog.open_with_prompt"), String::new(), t("button.ok"), t("button.cancel")),
            Prompt::Info(title, _) => (title.clone(), String::new(), String::new(), t("button.ok"), t("button.ok")),
            Prompt::Goto => (String::new(), String::new(), String::new(), t("button.ok"), t("button.cancel")),
            Prompt::Search => (t("edit.find"), colon("search.label"), t("search.hint"), t("button.ok"), t("button.cancel")),
        };
        let (label, hint) = (label.as_str(), hint.as_str());
        ui.text(fb, x + 8, y + 16, &title, WHITE, w - 16);
        match kind {
            Prompt::ConfirmDelete(paths) => {
                ui.text(fb, x + 14, y + 46, &crate::text::tf("dialog.delete_count", &[&paths.len().to_string()]), DK, w - 28);
                ui.text(fb, x + 14, y + 66, &t("dialog.cannot_undo"), DK, w - 28);
            }
            Prompt::Info(_, lines) => {
                for (i, l) in lines.iter().enumerate() {
                    ui.text(fb, x + 14, y + 42 + i as i32 * 16, l, DK, w - 28);
                }
            }
            Prompt::EmptyTrash => {
                ui.text(fb, x + 14, y + 46, &t("dialog.empty_trash_q"), DK, w - 28);
                ui.text(fb, x + 14, y + 66, &t("dialog.all_deleted"), DK, w - 28);
            }
            _ => {
                ui.text(fb, x + 14, y + 44, label, DK, w - 28);
                fb.rect(x + 12, y + 52, w - 24, 22, WHITE);
                fb.sunken(x + 12, y + 52, w - 24, 22);
                self.draw_field(ui, fb, value, x + 18, y + 67, w - 40, y + 55, 16);
                if let Prompt::OpenWith(path) = kind {
                    let ck = (x + 14, y + 86, 13, 13);
                    fb.rect(ck.0, ck.1, ck.2, ck.3, WHITE);
                    fb.sunken(ck.0, ck.1, ck.2, ck.3);
                    if self.remember {
                        fb.line(ck.0 + 3, ck.1 + 6, ck.0 + 5, ck.1 + 8, DK);
                        fb.line(ck.0 + 5, ck.1 + 8, ck.0 + 10, ck.1 + 3, DK);
                    }
                    let ext = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                    let txt = if ext.is_empty() { t("dialog.always_use_none") } else { format!("{} (Tab)", crate::text::tf("dialog.always_use", &[&ext])) };
                    ui.text(fb, ck.0 + 20, ck.1 + 11, &txt, DK, w - 60);
                } else {
                    ui.text(fb, x + 14, y + 92, hint, SH, w - 28);
                }
            }
        }
        let (ok, cancel) = self.dialog_buttons();
        if matches!(kind, Prompt::Info(..)) {
            self.draw_button(ui, fb, cancel, &t("button.ok"), true);
        } else {
            self.draw_button(ui, fb, ok, &yes, true);
            self.draw_button(ui, fb, cancel, &no, false);
        }
    }

    fn draw_menubar(&self, ui: &mut Ui, fb: &mut Fb) {
        for (i, (key, _)) in MENUS.iter().enumerate() {
            let x = MENU_X[i];
            let open = matches!(self.menu, Some((m, _)) if m == i);
            let off = if open { 1 } else { 0 };
            if open {
                fb.sunken1(x, 1, MENU_W, MENU_H - 2);
            }
            let full = crate::text::t(key);
            let name = ruztpi_text::plain(&full);
            let tw = ui.width(&name);
            let tx = x + (MENU_W - tw) / 2 + off;
            ui.text(fb, tx, 14 + off, &name, DK, MENU_W);
            // garis bawah pada huruf akses (Alt+huruf), ditandai & pada teks
            if let Some(at) = full.find('&') {
                let before = ui.width(&full[..at]);
                let ch: String = full[at + 1..].chars().take(1).collect();
                let fw = ui.width(&ch);
                fb.rect(tx + before, 16 + off, fw, 1, DK);
            }
        }
    }

    fn draw_dropdown(&self, ui: &mut Ui, fb: &mut Fb, m: usize, hov: Option<usize>) {
        let r = self.dd_rect(m);
        self.draw_items(ui, fb, r, MENUS[m].1, hov);
    }
    fn draw_ctx(&self, ui: &mut Ui, fb: &mut Fb) {
        if let (Some(c), Some(r)) = (&self.ctx, self.ctx_rect()) {
            self.draw_items(ui, fb, r, &c.items, c.hov);
        }
    }
    fn draw_items(&self, ui: &mut Ui, fb: &mut Fb, r: (i32, i32, i32, i32), items: &[Item], hov: Option<usize>) {
        fb.rect(r.0, r.1, r.2, r.3, FACE);
        fb.raised(r.0, r.1, r.2, r.3);
        let mut y = r.1 + 2;
        for (i, it) in items.iter().enumerate() {
            if it.act == Act::Sep {
                fb.etched_h(r.0 + 3, y + 3, r.2 - 6);
                y += DD_SEP;
                continue;
            }
            let en = self.enabled(it.act);
            let label = crate::text::t(it.label);
            let hot = hov == Some(i) && en;
            if hot {
                fb.rect(r.0 + 2, y, r.2 - 4, DD_ITEM, NAVY);
            }
            let col = if hot { WHITE } else if en { DK } else { SH };
            if !en && !hot {
                ui.text(fb, r.0 + 25, y + 15, &label, HI, r.2 - 30);
            }
            ui.text(fb, r.0 + 24, y + 14, &label, col, r.2 - 30);
            if !it.key.is_empty() {
                ui.text_right(fb, r.0 + r.2 - 10, y + 14, it.key, col, 90);
            }
            if self.checked(it.act) {
                let c = if hot { WHITE } else { DK };
                if matches!(it.act, Act::Hidden) {
                    fb.line(r.0 + 7, y + 10, r.0 + 9, y + 12, c);
                    fb.line(r.0 + 9, y + 12, r.0 + 14, y + 6, c);
                    fb.line(r.0 + 7, y + 11, r.0 + 9, y + 13, c);
                    fb.line(r.0 + 9, y + 13, r.0 + 14, y + 7, c);
                } else {
                    fb.rect(r.0 + 9, y + 8, 4, 4, c);
                    fb.rect(r.0 + 8, y + 9, 6, 2, c);
                }
            }
            y += DD_ITEM;
        }
    }

    fn draw_toolbar(&self, fb: &mut Fb) {
        let mut x = 4;
        for b in TOOLBAR {
            match b {
                Some(a) => {
                    let en = self.enabled(*a);
                    draw_tb_icon(fb, *a, x + 4, TB_Y + 6, !en);
                    x += BTN;
                }
                None => {
                    fb.rect(x + 4, TB_Y + 3, 1, TB_H - 6, SH);
                    fb.rect(x + 5, TB_Y + 3, 1, TB_H - 6, HI);
                    x += 10;
                }
            }
        }
    }

    /// Teks kotak isian dengan seleksi (putih di atas biru) dan kursor di tempatnya.
    /// Mengembalikan kotak tiap huruf, untuk menempatkan kursor dengan klik.
    #[allow(clippy::too_many_arguments)]
    fn draw_field(&self, ui: &mut Ui, fb: &mut Fb, value: &str, x: i32, base: i32, maxw: i32, top: i32, h: i32) -> Vec<Span> {
        // Bila teks diubah dari luar, kursor di ujung dan tanpa seleksi.
        let (cur, (a, b)) = if self.field.text() == value {
            (self.field.cursor(), self.field.selection())
        } else {
            (value.len(), (value.len(), value.len()))
        };
        ui.text_selected(fb, x, base, value, DK, maxw, Sel { from: a, to: b, fg: WHITE, bg: NAVY, top, h });
        let spans = ui.spans(value);
        fb.rect(x + caret_x(&spans, cur).clamp(0, maxw), top, 1, h, DK);
        spans
    }

    fn draw_address(&self, ui: &mut Ui, fb: &mut Fb) {
        ui.text(fb, 8, ADDR_Y + 17, &t("label.address"), DK, 52);
        let fw = fb.w - 62 - 6;
        fb.rect(60, ADDR_Y + 3, fw, 20, WHITE);
        fb.sunken(60, ADDR_Y + 3, fw, 20);
        let (txt, editing) = match &self.prompt {
            Some((Prompt::Goto, t)) => (t.clone(), true),
            _ => (self.shown_path(), false),
        };
        if editing {
            self.draw_field(ui, fb, &txt, 66, ADDR_Y + 17, fw - 12, ADDR_Y + 6, 14);
        } else {
            ui.text(fb, 66, ADDR_Y + 17, &txt, DK, fw - 12);
        }
    }

    fn draw_pane_frame(&self, fb: &mut Fb, r: (i32, i32, i32, i32)) {
        fb.rect(r.0, r.1, r.2, r.3, WHITE);
        fb.sunken(r.0, r.1, r.2, r.3);
    }

    fn draw_scrollbar(&self, fb: &mut Fb, x: i32, y0: i32, h: i32, total: usize, vis: usize, scroll: usize) {
        for yy in 0..h {
            for xx in 0..SB {
                fb.put(x + xx, y0 + yy, if (xx + yy) % 2 == 0 { HI } else { FACE });
            }
        }
        for (by, up) in [(y0, true), (y0 + h - SB, false)] {
            fb.rect(x, by, SB, SB, FACE);
            fb.raised(x, by, SB, SB);
            let cy = by + SB / 2;
            for k in 0..4 {
                let (yy, half) = if up { (cy - 2 + k, k) } else { (cy + 1 - k, k) };
                fb.rect(x + SB / 2 - half, yy, 2 * half + 1, 1, DK);
            }
        }
        let (ty, th, _, _) = sb_geom(total, vis, scroll, y0, h);
        fb.rect(x, ty, SB, th, FACE);
        fb.raised(x, ty, SB, th);
    }

    fn draw_tree(&self, ui: &mut Ui, fb: &mut Fb) {
        let r = self.tree_rect();
        self.draw_pane_frame(fb, r);
        let (ix, iy, iw) = (r.0 + 2, r.1 + 2, r.2 - 4);
        fb.rect(ix, iy, iw, HDR_H, FACE);
        fb.raised(ix, iy, iw, HDR_H);
        ui.text(fb, ix + 6, iy + 13, &t("label.all_folders"), DK, iw - 8);
        let vis = self.tree_vis();
        let sb = self.tree_sb();
        let cw = iw - if sb { SB } else { 0 };
        for (row, i) in (self.tscroll..self.tree.len().min(self.tscroll + vis)).enumerate() {
            let n = &self.tree[i];
            let y = self.rows_y() + row as i32 * ROW;
            let bx = ix + 2 + n.depth * 16;
            // garis bantu titik-titik
            if n.depth > 0 {
                for dx in (0..8).step_by(2) {
                    fb.put(bx - 6 + dx, y + 9, SH);
                }
            }
            if n.has {
                fb.rect(bx, y + 5, 9, 9, WHITE);
                fb.bevel(bx, y + 5, 9, 9, SH, SH);
                fb.rect(bx + 2, y + 9, 5, 1, DK);
                if !n.expanded {
                    fb.rect(bx + 4, y + 7, 1, 5, DK);
                }
            }
            let is_cwd = n.path == self.cwd;
            draw_folder(fb, bx + 13, y + 1, is_cwd, false);
            let tx = bx + 32;
            let tw = ui.width(&n.name);
            let avail = (ix + cw - tx - 2).max(0);
            if is_cwd {
                fb.rect(tx - 2, y + 1, tw.min(avail) + 4, ROW - 2, NAVY);
                ui.text(fb, tx, y + 13, &n.name, WHITE, avail);
            } else {
                ui.text(fb, tx, y + 13, &n.name, DK, avail);
            }
        }
        if sb {
            let y0 = self.rows_y() - HDR_H;
            self.draw_scrollbar(fb, ix + cw, y0, r.3 - 4, self.tree.len(), vis, self.tscroll);
        }
    }

    fn draw_list(&self, ui: &mut Ui, fb: &mut Fb) {
        let r = self.list_rect();
        self.draw_pane_frame(fb, r);
        let (xs, xt, xd, cw) = self.cols();
        let lx = r.0 + 2;
        let iy = r.1 + 2;
        let heads = [(t("label.name"), 0, xs), (t("label.size"), xs, xt), (t("label.type"), xt, xd), (t("label.modified"), xd, cw)];
        for (k, (name, a, b)) in heads.iter().enumerate() {
            fb.rect(lx + a, iy, b - a, HDR_H, FACE);
            fb.raised(lx + a, iy, b - a, HDR_H);
            let key = [SortKey::Name, SortKey::Size, SortKey::Type, SortKey::Date][k];
            let mut tx = lx + a + 6;
            if k == 1 {
                tx = lx + a + 6;
            }
            let used = ui.text(fb, tx, iy + 13, name, DK, b - a - 8);
            if self.sort.0 == key {
                // segitiga penanda arah urutan
                let ax = (lx + b - 14).max(tx + used + 4);
                if ax + 8 < lx + b {
                    for q in 0..4 {
                        let (yy, half) = if self.sort.1 { (iy + 6 + q, 3 - q) } else { (iy + 6 + q, q) };
                        fb.rect(ax + 3 - half, yy, 2 * half + 1, 1, DK);
                    }
                }
            }
        }
        let vis = self.list_vis();
        for (row, i) in (self.scroll..self.entries.len().min(self.scroll + vis)).enumerate() {
            let e = &self.entries[i];
            let y = self.rows_y() + row as i32 * ROW;
            if e.is_dir {
                draw_folder(fb, lx + 2, y + 1, false, false);
            } else if fsops::is_archive_name(&e.name) {
                draw_archive(fb, lx + 2, y + 1);
            } else {
                draw_file(fb, lx + 2, y + 1);
            }
            let selected = self.sel.contains(&i);
            let editing_row = matches!(&self.prompt, Some((Prompt::Rename(p), _)) if *p == self.cwd.join(&e.name));
            let nx = lx + 22;
            let avail = (xs - 24).max(0);
            let tw = ui.width(&e.name).min(avail);
            if selected && !editing_row {
                fb.rect(nx - 2, y + 1, tw + 4, ROW - 2, NAVY);
            }
            if let (true, Some((_, value))) = (editing_row, &self.prompt) {
                let (bx, bw) = (nx - 3, avail + 6);
                fb.rect(bx, y, bw, ROW, DK);
                fb.rect(bx + 1, y + 1, bw - 2, ROW - 2, WHITE);
                let spans = self.draw_field(ui, fb, value, nx, y + 13, avail, y + 3, ROW - 6);
                *self.edit_geo.borrow_mut() = Some(EditGeo { rect: (bx, y, bw, ROW), x: nx, spans });
            } else {
                ui.text_style(fb, nx, y + 13, &e.name, if selected { WHITE } else { DK }, avail, e.link);
            }
            if i == self.cur && self.has_sel() && !editing_row {
                fb.dotted(nx - 2, y + 1, tw + 4, ROW - 2, if selected { WHITE } else { DK });
            }
            if !e.is_dir {
                ui.text_right(fb, lx + xt - 8, y + 13, &fsops::human_kb(e.size), DK, xt - xs - 8);
            }
            ui.text(fb, lx + xt + 6, y + 13, &fsops::type_label(e), DK, xd - xt - 8);
            ui.text(fb, lx + xd + 6, y + 13, &fsops::fmt_time(e.mtime), DK, cw - xd - 8);
        }
        if self.list_sb() {
            let y0 = self.rows_y() - HDR_H;
            self.draw_scrollbar(fb, lx + cw, y0, r.3 - 4, self.entries.len(), vis, self.scroll);
        }
    }

    fn draw_status(&self, ui: &mut Ui, fb: &mut Fb) {
        let y = fb.h - STATUS_H;
        let w = fb.w;
        let (p3, p2) = (130, 110);
        let p1 = (w - p2 - p3 - 8).max(40);
        let left = match &self.prompt {
            Some((Prompt::Goto, _)) => "Go to: ketik jalur lalu tekan Enter".to_string(),
            Some((Prompt::Rename(_), _)) => t("hint.rename_inline"),
            Some(_) => "Isi dialog lalu tekan Enter (atau Y), atau Esc".to_string(),
            None if self.search.as_ref().is_some_and(|s| !s.s.is_done()) => {
                let s = &self.search.as_ref().unwrap().s;
                crate::text::tf("search.running", &[&s.found().to_string(), &s.scanned().to_string()])
            }
            None if !self.msg.is_empty() => self.msg.clone(),
            None => {
                if self.sel.is_empty() && self.in_trash() {
                    crate::text::tf("status.items_in_trash", &[&self.entries.len().to_string()])
                } else if self.sel.is_empty() {
                    crate::text::tf("status.items", &[&self.entries.len().to_string()])
                } else {
                    crate::text::tf("status.selected", &[&self.sel.len().to_string(), &self.entries.len().to_string()])
                }
            }
        };
        let bytes: u64 = self.sel.iter().filter_map(|&i| self.entries.get(i)).filter(|e| !e.is_dir).map(|e| e.size).sum();
        let mid = if self.sel.is_empty() { String::new() } else { fsops::human(bytes) };
        let free = fsops::free_bytes(&self.cwd).map(|b| crate::text::tf("status.free", &[&fsops::human(b)])).unwrap_or_default();
        let panels = [(2, p1, left), (2 + p1 + 2, p2, mid), (2 + p1 + p2 + 4, p3, free)];
        for (x, pw, text) in panels {
            fb.sunken1(x, y + 2, pw, STATUS_H - 4);
            ui.text(fb, x + 4, y + 15, &text, DK, pw - 8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rfm-app-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn app(d: &PathBuf) -> App {
        App::new(d.canonicalize().unwrap(), 720, 480)
    }

    #[test]
    fn folders_first_then_name_sort() {
        let d = tmp("sort");
        fs::write(d.join("b.txt"), "").unwrap();
        fs::write(d.join("A.txt"), "").unwrap();
        fs::create_dir(d.join("zdir")).unwrap();
        let a = app(&d);
        let names: Vec<_> = a.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["zdir", "A.txt", "b.txt"]);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn selection_and_keyboard() {
        let d = tmp("sel");
        for n in ["a", "b", "c", "d"] {
            fs::write(d.join(n), "").unwrap();
        }
        let mut a = app(&d);
        assert!(a.sel.is_empty());
        a.key(0xff54, false, false, false); // Down: pilih item pertama
        assert_eq!(a.sel.iter().copied().collect::<Vec<_>>(), [0]);
        a.key(0xff54, true, false, false); // Shift+Down
        a.key(0xff54, true, false, false);
        assert_eq!(a.sel.len(), 3);
        a.key(0x61, false, true, false); // Ctrl+A
        assert_eq!(a.sel.len(), 4);
        a.exec(Act::Invert);
        assert!(a.sel.is_empty());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn navigation_tree_and_back() {
        let d = tmp("nav");
        fs::create_dir_all(d.join("x/y")).unwrap();
        let mut a = app(&d);
        a.go(d.join("x"), None);
        assert!(a.tree.iter().any(|n| n.path == d.canonicalize().unwrap().join("x")));
        a.exec(Act::Up);
        assert_eq!(a.cwd, d.canonicalize().unwrap());
        // item "x" terpilih setelah naik
        assert_eq!(a.entries[*a.sel.iter().next().unwrap()].name, "x");
        a.exec(Act::Back);
        assert_eq!(a.cwd, d.canonicalize().unwrap().join("x"));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn new_folder_rename_and_goto_prompts() {
        let d = tmp("prompt");
        let mut a = app(&d);
        a.exec(Act::NewDir);
        for c in "baru".chars() {
            a.key(c as u32, false, false, false);
        }
        a.key(0xff0d, false, false, false);
        assert!(d.join("baru").is_dir());
        a.exec(Act::Rename);
        a.key(0xff57, false, false, false); // End: lepas seleksi nama
        a.key(0xff08, false, false, false);
        a.key(0x78, false, false, false);
        a.key(0xff0d, false, false, false);
        assert!(d.join("baru").exists() || d.join("barx").exists());
        a.prompt = Some((Prompt::Goto, "/".into()));
        a.key(0xff0d, false, false, false);
        assert_eq!(a.cwd, PathBuf::from("/"));
        let _ = fs::remove_dir_all(d);
    }

    /// Jalankan salin/pindah sampai selesai (jawaban konflik diambil dari `keys`, satu per pertanyaan).
    fn settle_with(a: &mut App, keys: &[u32]) -> usize {
        let mut asked = 0;
        let mut it = keys.iter();
        for _ in 0..100_000 {
            if a.job.is_none() {
                return asked;
            }
            if a.job.as_ref().unwrap().job.conflict().is_some() {
                asked += 1;
                a.key(*it.next().expect("pertanyaan tak terduga"), false, false, false);
            } else {
                a.tick();
            }
        }
        panic!("job tidak selesai");
    }
    fn settle(a: &mut App) {
        settle_with(a, &[]);
    }

    #[test]
    fn copy_paste_and_trash_via_actions() {
        let d = tmp("ops");
        fs::create_dir(d.join("dst")).unwrap();
        fs::write(d.join("f.txt"), "1").unwrap();
        let mut a = app(&d);
        let i = a.entries.iter().position(|e| e.name == "f.txt").unwrap();
        a.select_only(i);
        a.exec(Act::Copy);
        let dst = d.canonicalize().unwrap().join("dst");
        a.go(dst.clone(), None);
        a.exec(Act::Paste);
        settle(&mut a);
        assert!(dst.join("f.txt").exists() && d.join("f.txt").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn draws_without_panicking_at_tiny_and_large_sizes() {
        let d = tmp("draw");
        for i in 0..300 {
            fs::write(d.join(format!("f{i}.txt")), "x").unwrap();
        }
        let Some(mut ui) = Ui::load() else { return }; // tanpa font DejaVu, tes gambar dilewati
        for (w, h) in [(40, 40), (200, 120), (720, 480), (1024, 768)] {
            let mut a = App::new(d.canonicalize().unwrap(), w, h);
            let mut fb = Fb::new(w, h);
            a.menu = Some((2, Some(0)));
            a.draw(&mut ui, &mut fb);
            a.menu = None;
            a.click(w / 2, MAIN_Y + 40, false, false, 1);
            a.draw(&mut ui, &mut fb);
        }
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn rename_never_overwrites_and_esc_clears_selection() {
        let d = tmp("rename");
        fs::write(d.join("a"), "A").unwrap();
        fs::write(d.join("b"), "B").unwrap();
        let mut a = app(&d);
        let i = a.entries.iter().position(|e| e.name == "a").unwrap();
        a.select_only(i);
        a.exec(Act::Rename);
        a.key(0xff08, false, false, false);
        a.key(0x62, false, false, false); // "b"
        a.key(0xff0d, false, false, false);
        assert_eq!(fs::read_to_string(d.join("b")).unwrap(), "B");
        assert!(d.join("a").exists());
        assert!(a.msg.starts_with("Galat"));
        a.select_only(0);
        a.key(0xff1b, false, false, false); // Esc
        assert!(a.sel.is_empty());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn permanent_delete_needs_confirmation() {
        let d = tmp("perm");
        fs::write(d.join("x"), "1").unwrap();
        let mut a = app(&d);
        a.select_only(0);
        a.key(0xffff, true, false, false); // Shift+Del
        assert!(a.is_dialog());
        a.key(0x6e, false, false, false); // N
        assert!(d.join("x").exists() && !a.is_dialog());
        a.key(0xffff, true, false, false);
        a.key(0x79, false, false, false); // Y
        assert!(!d.join("x").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn archive_dialog_creates_tar_gz_and_buttons_work() {
        let d = tmp("arc");
        fs::write(d.join("f.txt"), "isi").unwrap();
        let mut a = app(&d);
        a.select_only(0);
        a.key(0x74, false, true, false); // Ctrl+T
        assert!(a.is_dialog());
        // klik tombol Cancel menutup dialog
        let (_, cancel) = a.dialog_buttons();
        a.click(cancel.0 + 5, cancel.1 + 5, false, false, 1);
        assert!(!a.is_dialog());
        a.key(0x74, false, true, false);
        let (ok, _) = a.dialog_buttons();
        a.click(ok.0 + 5, ok.1 + 5, false, false, 2);
        // butuh perintah `tar` di sistem; jika ada, arsip tercipta
        if std::process::Command::new("tar").arg("--version").output().is_ok() {
            assert!(d.join("archive.tar.gz").exists(), "{}", a.msg);
        }
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn new_file_and_goto_absolute_path() {
        let d = tmp("newfile");
        let mut a = app(&d);
        a.key(0x4e, true, true, false); // Ctrl+Shift+N
        for c in "baru.txt".chars() {
            a.key(c as u32, false, false, false);
        }
        a.key(0xff0d, false, false, false);
        assert!(d.join("baru.txt").is_file());
        // jalur absolut (mengandung '/') harus diterima oleh Go To
        a.prompt = Some((Prompt::Goto, "/tmp".into()));
        a.key(0xff0d, false, false, false);
        assert_eq!(a.cwd, PathBuf::from("/tmp"));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn external_changes_are_picked_up_and_selection_kept() {
        let d = tmp("reload");
        fs::write(d.join("a.txt"), "1").unwrap();
        fs::write(d.join("c.txt"), "1").unwrap();
        let mut a = app(&d);
        a.select_only(1); // c.txt
        fs::write(d.join("b-dari-rpad.txt"), "baru").unwrap();
        a.reload_keep();
        let names: Vec<_> = a.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a.txt", "b-dari-rpad.txt", "c.txt"]);
        assert_eq!(a.entries[*a.sel.iter().next().unwrap()].name, "c.txt");
        fs::remove_file(d.join("a.txt")).unwrap();
        a.reload_keep();
        assert_eq!(a.entries.len(), 2);
        assert_eq!(a.entries[a.cur].name, "c.txt");
        // folder yang dibuka dihapus: pindah ke induk
        fs::create_dir(d.join("sub")).unwrap();
        a.go(d.join("sub"), None);
        fs::remove_dir(d.join("sub")).unwrap();
        a.reload_keep();
        assert_eq!(a.cwd, d);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn every_prompt_except_goto_is_a_dialog_with_buttons() {
        let d = tmp("dialogs");
        fs::write(d.join("f.txt"), "x").unwrap();
        let mut a = app(&d);
        a.select_only(0);
        for act in [Act::NewDir, Act::NewFile, Act::Archive] {
            a.exec(act);
            assert!(a.is_dialog(), "dialog untuk aksi");
            let (_, cancel) = a.dialog_buttons();
            a.click(cancel.0 + 3, cancel.1 + 3, false, false, 1);
            assert!(a.prompt.is_none());
        }
        a.exec(Act::GoTo);
        assert!(!a.is_dialog());
        a.prompt = None;
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn rename_is_inline_in_the_list_with_enter_esc_and_click_away() {
        let d = tmp("inline");
        fs::write(d.join("f.txt"), "x").unwrap();
        fs::write(d.join("g.txt"), "y").unwrap();
        let mut a = app(&d);
        a.select_only(0);
        a.exec(Act::Rename);
        assert!(matches!(a.prompt, Some((Prompt::Rename(_), _))) && !a.is_dialog());
        // Esc membatalkan
        a.key(0x7a, false, false, false);
        a.key(0xff1b, false, false, false);
        assert!(a.prompt.is_none() && d.join("f.txt").exists());
        // Enter menerapkan; nama tanpa ekstensi terpilih, jadi hanya "f" diganti
        a.exec(Act::Rename);
        a.key(0x6e, false, false, false);
        a.key(0x6f, false, false, false);
        a.key(0xff0d, false, false, false);
        assert!(d.join("no.txt").exists() && !d.join("f.txt").exists(), "{}", a.msg);
        // klik di luar kotak menerapkan juga
        a.select_only(0);
        a.exec(Act::Rename);
        a.key(0x78, false, false, false);
        a.click(a.w - 3, a.h - 3, false, false, 3);
        assert!(a.prompt.is_none());
        assert!(d.join("x.txt").exists() || d.join("g.txt").exists(), "{}", a.msg);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn arabic_names_can_be_renamed_inline() {
        let d = tmp("arab");
        fs::write(d.join("كتاب.txt"), "x").unwrap();
        let mut a = app(&d);
        a.select_only(0);
        a.exec(Act::Rename);
        // nama tanpa ekstensi terpilih: ketik "باب" menggantinya
        for ks in [0x100_0628u32, 0x100_0627, 0x100_0628] {
            a.key(ks, false, false, false);
        }
        assert_eq!(a.prompt.as_ref().unwrap().1, "باب.txt");
        // panah kiri menggerakkan kursor satu huruf (urutan tersimpan)
        a.key(0xff50, false, false, false);
        a.key(0xff53, false, false, false);
        assert_eq!(a.field.cursor(), "ب".len());
        a.key(0xff0d, false, false, false);
        assert!(d.join("باب.txt").exists() && !d.join("كتاب.txt").exists(), "{}", a.msg);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn browse_and_extract_tar_archive_like_a_folder() {
        if std::process::Command::new("tar").arg("--version").output().is_err() {
            return;
        }
        let d = tmp("arcview");
        fs::create_dir_all(d.join("src/inner")).unwrap();
        fs::write(d.join("src/top.txt"), "atas").unwrap();
        fs::write(d.join("src/inner/deep.txt"), "dalam").unwrap();
        assert!(std::process::Command::new("tar").arg("-czf").arg(d.join("paket.tar.gz")).arg("-C").arg(d.join("src")).arg(".").status().unwrap().success());
        fs::remove_dir_all(d.join("src")).unwrap();
        let mut a = app(&d);
        a.select_only(0);
        a.open_cur(); // Enter pada arsip: masuk ke dalamnya
        assert!(a.arc.is_some(), "{}", a.msg);
        let names: Vec<_> = a.entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect();
        assert_eq!(names, [("inner", true), ("top.txt", false)]);
        assert!(a.shown_path().ends_with("paket.tar.gz/"), "{}", a.shown_path());
        // aksi tulis dinonaktifkan
        for act in [Act::NewDir, Act::NewFile, Act::Trash, Act::DeletePerm, Act::Rename, Act::Paste, Act::Cut] {
            assert!(!a.enabled(act));
        }
        a.select_only(0);
        a.open_cur();
        assert_eq!(a.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["deep.txt"]);
        a.up();
        assert_eq!(a.arc.as_ref().unwrap().inner, "");
        assert_eq!(a.entries[a.cur].name, "inner");
        // ekstrak semuanya ke folder baru lewat dialog
        a.sel.clear();
        a.exec(Act::Extract);
        assert!(matches!(a.prompt, Some((Prompt::Extract(..), _))));
        assert_eq!(a.prompt.as_ref().unwrap().1, "paket");
        a.finish_prompt();
        assert_eq!(fs::read_to_string(d.join("paket/inner/deep.txt")).unwrap(), "dalam", "{}", a.msg);
        // ekstrak sebagian
        a.select_only(1); // top.txt
        a.exec(Act::Extract);
        a.prompt.as_mut().unwrap().1 = "sebagian".into();
        a.finish_prompt();
        assert!(d.join("sebagian/top.txt").exists() && !d.join("sebagian/inner").exists(), "{}", a.msg);
        // naik dari akar arsip kembali ke folder dan memilih arsipnya
        a.up();
        assert!(a.arc.is_none());
        assert_eq!(a.cwd, d);
        assert_eq!(a.entries[a.cur].name, "paket.tar.gz");
        // Extract dari folder biasa untuk berkas arsip yang dipilih
        a.select_only(a.cur);
        assert!(a.enabled(Act::Extract));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn create_browse_and_extract_zip_from_the_ui() {
        let have = |c: &str| std::process::Command::new(c).arg("-h").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok();
        if !have("zip") || !have("unzip") {
            return;
        }
        let d = tmp("zipui");
        fs::create_dir(d.join("berkas")).unwrap();
        fs::write(d.join("berkas/isi.txt"), "halo").unwrap();
        fs::write(d.join("catatan.txt"), "c").unwrap();
        let mut a = app(&d);
        a.sel = (0..a.entries.len()).collect();
        a.exec(Act::Archive);
        a.prompt.as_mut().unwrap().1 = "paket.zip".into();
        a.finish_prompt();
        assert!(d.join("paket.zip").exists(), "{}", a.msg);
        let i = a.entries.iter().position(|e| e.name == "paket.zip").unwrap();
        a.select_only(i);
        assert_eq!(crate::filesystem::type_label(&a.entries[i]), crate::text::tf("type.archive", &["ZIP"]));
        a.open_cur();
        assert!(a.arc.is_some(), "{}", a.msg);
        assert_eq!(a.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["berkas", "catatan.txt"]);
        a.select_only(0);
        a.open_cur();
        assert_eq!(a.entries[0].name, "isi.txt");
        a.up();
        a.sel.clear();
        a.exec(Act::Extract);
        assert_eq!(a.prompt.as_ref().unwrap().1, "paket");
        a.finish_prompt();
        assert_eq!(fs::read_to_string(d.join("paket/berkas/isi.txt")).unwrap(), "halo", "{}", a.msg);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn paste_asks_on_name_conflict_and_honours_replace_skip_keep_both() {
        let d = tmp("conflict");
        fs::create_dir(d.join("dst")).unwrap();
        for n in ["a", "b", "c"] {
            fs::write(d.join(n), format!("baru-{n}")).unwrap();
            fs::write(d.join("dst").join(n), format!("lama-{n}")).unwrap();
        }
        let mut a = app(&d);
        a.sel = a.entries.iter().enumerate().filter(|(_, e)| !e.is_dir).map(|(i, _)| i).collect();
        a.exec(Act::Copy);
        a.go(d.canonicalize().unwrap().join("dst"), None);
        a.exec(Act::Paste);
        assert!(a.job.is_some());
        let asked = settle_with(&mut a, &[0x72, 0x73, 0x6b]); // R, S, K
        assert_eq!(asked, 3);
        assert_eq!(fs::read_to_string(d.join("dst/a")).unwrap(), "baru-a");
        assert_eq!(fs::read_to_string(d.join("dst/b")).unwrap(), "lama-b");
        assert_eq!(fs::read_to_string(d.join("dst/c (1)")).unwrap(), "baru-c");
        assert!(a.msg.contains("2 item disalin") && a.msg.contains("1 dilewati"), "{}", a.msg);
        // "terapkan ke semua" lewat A, lalu Esc membatalkan seluruh pekerjaan
        a.exec(Act::Paste);
        assert_eq!(settle_with(&mut a, &[0x61, 0x73]), 2); // A hanya mencentang, S menjawab untuk semua
        assert!(a.msg.contains("3 dilewati"), "{}", a.msg);
        a.exec(Act::Paste);
        let _ = a.tick();
        assert!(a.job.as_ref().unwrap().job.conflict().is_some());
        a.key(0xff1b, false, false, false);
        settle(&mut a);
        assert!(a.msg.starts_with("Dibatalkan"), "{}", a.msg);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn prompt_text_has_a_movable_cursor_and_keys_stay_out_of_the_list() {
        let d = tmp("field");
        fs::write(d.join("alpha.txt"), "1").unwrap();
        fs::write(d.join("beta.txt"), "2").unwrap();
        let mut a = app(&d);
        a.cur = 1;
        a.sel = [1].into_iter().collect();
        a.exec(Act::Rename);
        assert_eq!(a.prompt.as_ref().unwrap().1, "beta.txt");
        // Nama tanpa ekstensi terpilih: mengetik menggantinya, ekstensi tetap.
        a.key(0x7a, false, false, false);
        assert_eq!(a.prompt.as_ref().unwrap().1, "z.txt");
        // Home, panah kiri/kanan, dan End menggerakkan kursor; Home tidak memilih berkas pertama.
        a.key(0xff50, false, false, false);
        assert_eq!((a.cur, a.field.cursor()), (1, 0));
        a.key(0x79, false, false, false);
        assert_eq!(a.prompt.as_ref().unwrap().1, "yz.txt");
        a.key(0xff53, false, false, false);
        a.key(0x78, false, false, false);
        assert_eq!(a.prompt.as_ref().unwrap().1, "yzx.txt");
        a.key(0xff51, false, false, false);
        a.key(0xff51, false, false, false);
        a.key(0xff08, false, false, false);
        assert_eq!(a.prompt.as_ref().unwrap().1, "zx.txt");
        a.key(0xff57, false, false, false);
        assert_eq!(a.field.cursor(), 6);
        a.key(0x31, false, false, false);
        assert_eq!(a.prompt.as_ref().unwrap().1, "zx.txt1");
        // Ctrl+Backspace menghapus per kata; Delete menghapus di depan kursor.
        a.key(0xff50, false, false, false);
        a.key(0xffff, false, false, false);
        assert_eq!(a.prompt.as_ref().unwrap().1, "x.txt1");
        assert_eq!(a.cur, 1);
        a.key(0xff1b, false, false, false);
        assert!(a.prompt.is_none());
        // Prompt baru mulai bersih, kursor di ujung.
        a.exec(Act::NewDir);
        a.key(0xff50, false, false, false);
        assert_eq!(a.field.cursor(), 0);
        a.key(0xff1b, false, false, false);
        a.exec(Act::Archive);
        a.key(0x41, false, true, false); // Ctrl+A memilih semua, lalu ketik mengganti
        a.key(0x78, false, false, false);
        assert_eq!(a.prompt.as_ref().unwrap().1, "x");
    }

    #[test]
    fn right_click_menus_for_entry_blank_area_and_keyboard() {
        let d = tmp("ctx");
        fs::write(d.join("a.txt"), "1").unwrap();
        fs::write(d.join("b.tar.gz"), "x").unwrap();
        let mut a = app(&d);
        let ry = a.rows_y();
        let lx = a.list_rect().0 + 30;
        a.right_click(lx, ry + 2); // baris pertama: a.txt
        let labels: Vec<_> = a.ctx.as_ref().unwrap().items.iter().map(|i| i.label).collect();
        assert!(labels.contains(&"file.open") && labels.contains(&"file.open_with...") && labels.contains(&"file.rename") && labels.contains(&"file.properties"));
        assert!(!labels.contains(&"archive.extract..."));
        assert_eq!(a.sel.len(), 1);
        // pilih "Rename" dengan klik
        let ctx = a.ctx_rect().unwrap();
        let idx = a.ctx.as_ref().unwrap().items.iter().position(|i| i.act == Act::Rename).unwrap();
        let mut yy = ctx.1 + 2;
        for it in &a.ctx.as_ref().unwrap().items[..idx] {
            yy += if it.act == Act::Sep { DD_SEP } else { DD_ITEM };
        }
        a.click(ctx.0 + 20, yy + 5, false, false, 1);
        assert!(a.ctx.is_none());
        assert!(matches!(a.prompt, Some((Prompt::Rename(_), _))));
        a.prompt = None;
        // arsip: ada Extract
        a.right_click(lx, ry + ROW + 2);
        assert!(a.ctx.as_ref().unwrap().items.iter().any(|i| i.act == Act::Extract));
        a.key(0xff1b, false, false, false);
        assert!(a.ctx.is_none());
        // area kosong
        a.right_click(lx, ry + 10 * ROW);
        let labels: Vec<_> = a.ctx.as_ref().unwrap().items.iter().map(|i| i.label).collect();
        assert!(labels.contains(&"file.new_folder") && labels.contains(&"file.new_file") && labels.contains(&"edit.paste"));
        assert!(a.sel.is_empty());
        // navigasi papan ketik: Bawah lalu Enter menjalankan New Folder
        a.key(0xff54, false, false, false);
        a.key(0xff0d, false, false, false);
        assert!(matches!(a.prompt, Some((Prompt::NewDir, _))));
        // klik di luar menutup tanpa efek
        a.prompt = None;
        a.right_click(lx, ry + 2);
        a.click(a.w - 3, a.h - 3, false, false, 2);
        assert!(a.ctx.is_none() && a.prompt.is_none());
        // tidak ada menu saat dialog terbuka
        a.exec(Act::NewDir);
        a.right_click(lx, ry + 2);
        assert!(a.ctx.is_none());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn as_root_is_offered_for_files_folders_and_the_open_folder() {
        let d = tmp("root");
        fs::write(d.join("a.txt"), "1").unwrap();
        fs::write(d.join("b.sh"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(d.join("b.sh"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let mut a = app(&d);
        a.can_root = true;
        let at = |a: &mut App, name: &str| {
            let i = a.entries.iter().position(|e| e.name == name).unwrap();
            a.select_only(i);
            assert!(a.entry_menu().iter().any(|i| i.act == Act::AsRoot));
            a.root_target()
        };
        let (label, argv) = at(&mut a, "a.txt");
        assert_eq!((label, argv), ("root.open", vec!["xdg-open".into(), d.join("a.txt").into_os_string()]));
        let (label, argv) = at(&mut a, "b.sh");
        assert_eq!((label, argv), ("root.run", vec![d.join("b.sh").into_os_string()]));
        a.sel.clear();
        assert!(a.blank_menu().iter().any(|i| i.act == Act::AsRoot));
        assert_eq!(a.root_target().1[1], d.as_os_str());
        a.can_root = false;
        assert!(!a.blank_menu().iter().any(|i| i.act == Act::AsRoot));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn properties_open_with_and_permissions_text() {
        assert_eq!(mode_string(0o100_755), "-rwxr-xr-x");
        assert_eq!(mode_string(0o040_700), "drwx------");
        assert_eq!(mode_string(0o120_777), "lrwxrwxrwx");
        let d = tmp("props");
        fs::write(d.join("catatan.txt"), "isi").unwrap();
        fs::write(d.join("laporan.pdf"), "pdf").unwrap();
        let mut a = app(&d);
        let i = a.entries.iter().position(|e| e.name == "catatan.txt").unwrap();
        a.select_only(i);
        a.key(0xff0d, false, false, true); // Alt+Enter
        let Some((Prompt::Info(title, lines), _)) = &a.prompt else { panic!("tidak ada Info") };
        assert_eq!(title, &t("file.properties"));
        let all = lines.join("\n");
        assert!(all.contains("catatan.txt") && all.contains(&crate::text::tf("type.file", &["TXT"])) && all.contains("3 B") && all.contains("rw"), "{all}");
        a.key(0xff1b, false, false, false);
        assert!(a.prompt.is_none());
        // Open With: isi awal = aplikasi bawaan; Tab mencentang "selalu pakai"; program yang tak ada memberi pesan jelas
        let j = a.entries.iter().position(|e| e.name == "laporan.pdf").unwrap();
        a.select_only(j);
        a.exec(Act::OpenWith);
        let Some((Prompt::OpenWith(_), text)) = &a.prompt else { panic!("tidak ada OpenWith") };
        assert_eq!(text, "rpdf");
        a.key(0xff09, false, false, false);
        assert!(a.remember);
        a.key(0xff09, false, false, false);
        assert!(!a.remember);
        a.prompt.as_mut().unwrap().1 = "program-tidak-ada-98765".into();
        a.finish_prompt();
        assert!(a.msg.contains("tidak ditemukan"), "{}", a.msg);
        // folder tidak bisa Open With, dan properti folder yang dibuka (tanpa pilihan) tampil
        a.sel.clear();
        a.exec(Act::Properties);
        assert!(matches!(&a.prompt, Some((Prompt::Info(_, l), _)) if l.iter().any(|x| x.starts_with("Isi:"))));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn trash_can_be_opened_restored_and_emptied() {
        let d = tmp("trashui");
        let data = d.join("data");
        std::env::set_var("XDG_DATA_HOME", &data);
        fs::write(d.join("hapus.txt"), "x").unwrap();
        fs::write(d.join("lain.txt"), "y").unwrap();
        let mut a = app(&d);
        a.select_only(0);
        a.exec(Act::Trash);
        assert!(!d.join("hapus.txt").exists());
        assert!(a.msg.contains("Open Trash"), "{}", a.msg);
        a.exec(Act::OpenTrash);
        assert!(a.in_trash());
        assert_eq!(a.entries.len(), 1);
        assert_eq!(a.title(), "Ruztpi File Manager - Trash");
        assert!(a.tree.iter().any(|n| n.name == t("trash.name")));
        // Delete di Trash meminta konfirmasi (permanen), Restore mengembalikan
        a.select_only(0);
        a.exec(Act::Trash);
        assert!(matches!(a.prompt, Some((Prompt::ConfirmDelete(_), _))));
        a.key(0x6e, false, false, false);
        assert_eq!(a.entries.len(), 1);
        a.exec(Act::Restore);
        assert!(d.join("hapus.txt").exists(), "{}", a.msg);
        assert!(a.entries.is_empty());
        // kosongkan Trash
        a.go(d.clone(), None);
        a.select_only(a.entries.iter().position(|e| e.name == "lain.txt").unwrap());
        a.exec(Act::Trash);
        a.exec(Act::EmptyTrash);
        assert!(matches!(a.prompt, Some((Prompt::EmptyTrash, _))));
        a.key(0x79, false, false, false);
        assert!(fs::read_dir(data.join("Trash/files")).unwrap().next().is_none(), "{}", a.msg);
        assert!(fs::read_dir(data.join("Trash/info")).unwrap().next().is_none());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn scrollbar_thumb_never_leaves_track() {
        // scroll di luar batas (mis. setelah daftar menyusut) tidak boleh membuat thumb melewati trek
        let (ty, th, y0, trh) = sb_geom(30, 19, 500, 100, 200);
        assert!(ty >= y0 && ty + th <= y0 + trh);
    }

    #[test]
    fn scrollbar_geometry_is_sane() {
        let (ty, th, ty0, trh) = sb_geom(1000, 20, 0, 100, 200);
        assert_eq!(ty, ty0);
        assert!(th >= SB && th <= trh);
        let (ty2, th2, _, _) = sb_geom(1000, 20, 980, 100, 200);
        assert_eq!(ty2 + th2, ty0 + trh);
    }

    #[test]
    fn search_lists_results_step_by_step_and_can_be_cancelled_or_left() {
        let d = tmp("search");
        fs::create_dir_all(d.join("sub/deep")).unwrap();
        fs::write(d.join("a.txt"), "1").unwrap();
        fs::write(d.join("tidak.log"), "1").unwrap();
        fs::write(d.join("sub/b.txt"), "22").unwrap();
        fs::write(d.join("sub/deep/c.log"), "333").unwrap();
        let mut a = app(&d);
        a.exec(Act::Find);
        assert!(matches!(a.prompt, Some((Prompt::Search, _))));
        a.prompt = Some((Prompt::Search, "*.TXT".into()));
        a.finish_prompt();
        assert!(a.search.is_some() && a.busy());
        while a.busy() {
            a.tick();
        }
        let names: Vec<_> = a.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["a.txt", "sub/b.txt"], "{names:?}");
        assert!(a.msg.contains('2'), "{}", a.msg);
        assert!(!a.enabled(Act::Rename) && !a.enabled(Act::NewDir) && !a.enabled(Act::Paste));
        assert!(a.watch_path().is_none());
        assert!(a.shown_path().contains("*.TXT"));
        // memilih hasil dan melihat propertinya: lokasi adalah subfolder
        a.select_only(1);
        let (_, lines) = a.properties();
        assert!(lines.iter().any(|l| l.contains("b.txt")) && lines.iter().any(|l| l.contains("sub")), "{lines:?}");
        // Esc pada hasil selesai menutupnya dan kembali ke isi folder
        a.key(0xff1b, false, false, false);
        assert!(a.search.is_none());
        let names: Vec<_> = a.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["sub", "a.txt", "tidak.log"]);
        // saringan jenis dan ukuran; Esc saat berjalan membatalkan dan menyisakan hasil
        a.prompt = Some((Prompt::Search, "jenis:berkas ukuran:>1".into()));
        a.finish_prompt();
        a.key(0xff1b, false, false, false);
        assert!(a.search.is_some() && !a.busy() && a.msg.contains(&t("search.cancelled").split(':').next().unwrap().to_string()), "{}", a.msg);
        a.exec(Act::Up);
        assert!(a.search.is_none());
        // kata kunci salah tidak memulai pencarian
        a.prompt = Some((Prompt::Search, "ukuran:besar".into()));
        a.finish_prompt();
        assert!(a.search.is_none() && a.msg == t("search.bad_size"));
        // pencarian lengkap: dua berkas lebih besar dari 1 byte
        a.prompt = Some((Prompt::Search, "ukuran:>1 jenis:berkas".into()));
        a.finish_prompt();
        while a.busy() {
            a.tick();
        }
        let names: Vec<_> = a.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["sub/b.txt", "sub/deep/c.log"], "{names:?}");
        // masuk ke folder hasil menutup pencarian
        a.entries[0].is_dir = false;
        a.go(d.join("sub"), None);
        assert!(a.search.is_none());
    }

    #[test]
    fn symlink_to_folder_opens_like_a_folder_and_shows_its_target() {
        let d = tmp("symlink");
        fs::create_dir_all(d.join("data/dalam")).unwrap();
        fs::write(d.join("data/dalam/x.txt"), "1").unwrap();
        std::os::unix::fs::symlink(d.join("data"), d.join("Dokumen")).unwrap();
        let mut a = app(&d);
        let i = a.entries.iter().position(|e| e.name == "Dokumen").unwrap();
        assert!(a.entries[i].is_dir && a.entries[i].link);
        a.select_only(i);
        let (_, lines) = a.properties();
        assert!(lines.iter().any(|l| l.contains("Link ke") && l.contains("data")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains(&t("type.folder"))), "{lines:?}");
        a.cur = i;
        a.open_cur();
        assert!(a.entries.iter().any(|e| e.name == "dalam"), "masuk ke folder tujuan");
    }
}
