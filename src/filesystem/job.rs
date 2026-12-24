//! Pekerjaan salin/pindah bertahap. Dijalankan potong-potong dari event loop (tanpa thread) supaya
//! jendela tetap responsif, bisa dibatalkan, menampilkan kemajuan, dan bertanya saat nama sudah ada.
use super::paths::{absolute_entry, destination_inside_source, unique_dest};
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Jawaban saat nama tujuan sudah dipakai.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Replace,
    Skip,
    KeepBoth,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Conflict {
    pub name: String,
    pub dst: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Running,
    Conflict,
    Done,
}

enum Op {
    Top { src: PathBuf, dir: PathBuf, size: u64 },
    Mkdir { dst: PathBuf, perm: fs::Permissions },
    /// Berkas biasa (`link` = None) atau symlink (`link` = target).
    Leaf { src: PathBuf, dst: PathBuf, size: u64, link: Option<PathBuf> },
    /// Hapus sumber setelah pindah lintas filesystem, hanya bila tidak ada galat/lewati sejak `errs`/`skips`.
    Cleanup { items: Vec<(PathBuf, bool)>, errs: usize, skips: usize },
}

struct Cur {
    r: File,
    w: File,
    dst: PathBuf,
    perm: fs::Permissions,
    left: u64,
}

enum Res {
    Ask,
    Skip,
    Go(PathBuf, bool),
}

pub struct Job {
    queue: VecDeque<Op>,
    cur: Option<Cur>,
    pending: Option<Conflict>,
    policy: Option<Choice>,
    once: Option<Choice>,
    dir_perms: Vec<(PathBuf, fs::Permissions)>,
    buf: Vec<u8>,
    name: String,
    pub mv: bool,
    pub total: u64,
    pub done: u64,
    pub tops: usize,
    pub tops_done: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub cancelled: bool,
    finished: bool,
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

const SCAN_CAP: usize = 200_000;

/// Jumlah byte berkas di bawah `p` (tidak mengikuti symlink); berhenti setelah `SCAN_CAP` entri.
fn scan(p: &Path, budget: &mut usize) -> u64 {
    let Ok(m) = fs::symlink_metadata(p) else { return 0 };
    if m.is_file() {
        return m.len();
    }
    if !m.is_dir() || *budget == 0 {
        return 0;
    }
    let mut sum = 0;
    if let Ok(rd) = fs::read_dir(p) {
        for e in rd.flatten() {
            *budget = budget.saturating_sub(1);
            sum += scan(&e.path(), budget);
        }
    }
    sum
}

impl Job {
    /// Siapkan penyalinan (`mv` = false) atau pemindahan ke folder `dir`.
    pub fn new(items: &[PathBuf], dir: &Path, mv: bool) -> io::Result<Job> {
        let dir = fs::canonicalize(dir)?;
        if !fs::metadata(&dir)?.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotADirectory, "tujuan bukan folder"));
        }
        let mut queue = VecDeque::new();
        let (mut total, mut budget) = (0u64, SCAN_CAP);
        for it in items {
            let src = absolute_entry(it)?;
            let size = scan(&src, &mut budget);
            total += size;
            queue.push_back(Op::Top { src, dir: dir.clone(), size });
        }
        let tops = queue.len();
        Ok(Job {
            queue,
            cur: None,
            pending: None,
            policy: None,
            once: None,
            dir_perms: vec![],
            buf: vec![0; 64 * 1024],
            name: String::new(),
            mv,
            total,
            done: 0,
            tops,
            tops_done: 0,
            skipped: 0,
            errors: vec![],
            cancelled: false,
            finished: false,
        })
    }

    pub fn current(&self) -> &str {
        &self.name
    }
    pub fn conflict(&self) -> Option<&Conflict> {
        self.pending.as_ref()
    }
    pub fn percent(&self) -> u32 {
        if self.total > 0 {
            ((self.done.min(self.total) as u128 * 100) / self.total as u128) as u32
        } else if self.tops > 0 {
            (self.tops_done * 100 / self.tops) as u32
        } else {
            100
        }
    }

    /// Jawab pertanyaan nama yang sudah ada. `all` memakai jawaban yang sama untuk sisanya.
    pub fn resolve(&mut self, c: Choice, all: bool) {
        if self.pending.take().is_some() {
            self.once = Some(c);
            if all {
                self.policy = Some(c);
            }
        }
    }

    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.pending = None;
    }

    pub fn summary(&self) -> String {
        let verb = if self.mv { "dipindah" } else { "disalin" };
        let mut s = if self.cancelled {
            format!("Dibatalkan: {} dari {} item {verb}", self.tops_done, self.tops)
        } else {
            format!("{} item {verb}", self.tops_done)
        };
        if self.skipped > 0 {
            s.push_str(&format!(", {} dilewati", self.skipped));
        }
        if let Some(first) = self.errors.first() {
            s.push_str(&format!(", {} galat: {first}", self.errors.len()));
        }
        s
    }

    fn fail(&mut self, what: &Path, e: &dyn std::fmt::Display) {
        let n = what.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.errors.push(format!("{n}: {e}"));
    }

    fn choose(&mut self, dst: &Path) -> Res {
        match self.once.take().or(self.policy) {
            None => {
                let name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.pending = Some(Conflict { name, dst: dst.to_path_buf() });
                Res::Ask
            }
            Some(Choice::Skip) => Res::Skip,
            Some(Choice::KeepBoth) => {
                let dir = dst.parent().unwrap_or(Path::new("/"));
                Res::Go(unique_dest(dir, dst.file_name().unwrap_or_default()), false)
            }
            Some(Choice::Replace) => Res::Go(dst.to_path_buf(), true),
        }
    }

    /// Kerjakan sebanyak mungkin dalam `budget`, lalu kembali.
    pub fn step(&mut self, budget: Duration) -> Status {
        let t0 = Instant::now();
        loop {
            if self.pending.is_some() {
                return Status::Conflict;
            }
            if self.cancelled {
                self.abort_current();
                self.queue.clear();
                self.finish();
                return Status::Done;
            }
            if self.cur.is_some() {
                self.copy_chunk();
            } else if let Some(op) = self.queue.pop_front() {
                self.run(op);
            } else {
                self.finish();
                return Status::Done;
            }
            if t0.elapsed() >= budget {
                return Status::Running;
            }
        }
    }

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        for (p, perm) in self.dir_perms.drain(..).rev() {
            let _ = fs::set_permissions(&p, perm);
        }
    }

    fn abort_current(&mut self) {
        if let Some(c) = self.cur.take() {
            drop(c.r);
            drop(c.w);
            let _ = fs::remove_file(&c.dst);
        }
    }

    fn copy_chunk(&mut self) {
        let Some(c) = self.cur.as_mut() else { return };
        let want = (self.buf.len() as u64).min(c.left.max(1)) as usize;
        let r = c.r.read(&mut self.buf[..want]).and_then(|n| {
            if n > 0 {
                c.w.write_all(&self.buf[..n])?;
            }
            Ok(n)
        });
        match r {
            Ok(0) => {
                let c = self.cur.take().unwrap();
                let _ = fs::set_permissions(&c.dst, c.perm);
            }
            Ok(n) => {
                c.left = c.left.saturating_sub(n as u64);
                self.done += n as u64;
            }
            Err(e) => {
                let c = self.cur.take().unwrap();
                let dst = c.dst.clone();
                drop(c);
                let _ = fs::remove_file(&dst);
                self.fail(&dst, &e);
            }
        }
    }

    fn expand(&mut self, src: &Path, dst: &Path, ops: &mut Vec<Op>, cleanup: &mut Vec<(PathBuf, bool)>) -> io::Result<()> {
        let md = fs::symlink_metadata(src)?;
        if md.file_type().is_symlink() {
            ops.push(Op::Leaf { src: src.into(), dst: dst.into(), size: 0, link: Some(fs::read_link(src)?) });
            cleanup.push((src.into(), false));
        } else if md.is_dir() {
            if destination_inside_source(src, dst).unwrap_or(false) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "folder tidak bisa disalin ke dalam dirinya sendiri"));
            }
            ops.push(Op::Mkdir { dst: dst.into(), perm: md.permissions() });
            let mut kids: Vec<_> = fs::read_dir(src)?.flatten().map(|e| e.file_name()).collect();
            kids.sort();
            for k in kids {
                if let Err(e) = self.expand(&src.join(&k), &dst.join(&k), ops, cleanup) {
                    self.fail(&src.join(&k), &e);
                }
            }
            cleanup.push((src.into(), true));
        } else if md.is_file() {
            ops.push(Op::Leaf { src: src.into(), dst: dst.into(), size: md.len(), link: None });
            cleanup.push((src.into(), false));
        } else {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "jenis berkas tidak didukung"));
        }
        Ok(())
    }

    fn skip(&mut self, size: u64) {
        self.skipped += 1;
        self.done += size;
    }

    fn run(&mut self, op: Op) {
        match op {
            Op::Top { src, dir, size } => self.run_top(src, dir, size),
            Op::Mkdir { dst, perm } => match fs::symlink_metadata(&dst) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => self.fail(&dst, &"sudah ada dan bukan folder"),
                Err(_) => match fs::create_dir(&dst) {
                    Ok(()) => {
                        // izin diterapkan di akhir agar folder baca-saja tetap bisa diisi
                        self.dir_perms.push((dst, perm));
                    }
                    Err(e) => self.fail(&dst, &e),
                },
            },
            Op::Leaf { src, dst, size, link } => self.run_leaf(src, dst, size, link),
            Op::Cleanup { items, errs, skips } => {
                if self.errors.len() == errs && self.skipped == skips {
                    for (p, is_dir) in items {
                        let r = if is_dir { fs::remove_dir(&p) } else { fs::remove_file(&p) };
                        if let Err(e) = r {
                            self.fail(&p, &e);
                        }
                    }
                }
            }
        }
    }

    fn run_top(&mut self, src: PathBuf, dir: PathBuf, size: u64) {
        let Some(name) = src.file_name().map(|n| n.to_os_string()) else { return };
        self.name = name.to_string_lossy().into_owned();
        let dst0 = dir.join(&name);
        let same_place = src.parent().and_then(|p| fs::canonicalize(p).ok()).as_deref() == Some(dir.as_path());
        let (dst, replace) = if same_place {
            if self.mv {
                // dipindah ke folder yang sama: tidak ada yang berubah
                self.tops_done += 1;
                self.done += size;
                return;
            }
            (unique_dest(&dir, &name), false) // duplikat: "nama (1)"
        } else if exists(&dst0) {
            match self.choose(&dst0) {
                Res::Ask => {
                    self.queue.push_front(Op::Top { src, dir, size });
                    return;
                }
                Res::Skip => {
                    self.skip(size);
                    return;
                }
                Res::Go(d, r) => (d, r),
            }
        } else {
            (dst0, false)
        };
        let src_dir = fs::symlink_metadata(&src).map(|m| m.is_dir()).unwrap_or(false);
        if src_dir && destination_inside_source(&src, &dst).unwrap_or(false) {
            self.done += size;
            self.fail(&src, &"folder tidak bisa disalin ke dalam dirinya sendiri");
            return;
        }
        if replace {
            match fs::symlink_metadata(&dst) {
                Ok(m) if m.is_dir() && src_dir => {} // gabung ke folder yang ada
                Ok(m) if m.is_dir() => {
                    self.done += size;
                    self.fail(&dst, &"tidak bisa menimpa folder dengan berkas");
                    return;
                }
                Ok(_) if src_dir => {
                    self.done += size;
                    self.fail(&dst, &"tidak bisa menimpa berkas dengan folder");
                    return;
                }
                Ok(_) => {
                    if let Err(e) = fs::remove_file(&dst) {
                        self.done += size;
                        self.fail(&dst, &e);
                        return;
                    }
                }
                Err(_) => {}
            }
        }
        if self.mv {
            match fs::rename(&src, &dst) {
                Ok(()) => {
                    self.tops_done += 1;
                    self.done += size;
                    return;
                }
                // lintas filesystem (18), folder tujuan tidak kosong (39) atau sudah ada (17): salin lalu hapus sumber
                Err(e) if matches!(e.raw_os_error(), Some(18) | Some(39) | Some(17)) => {}
                Err(e) => {
                    self.done += size;
                    self.fail(&src, &e);
                    return;
                }
            }
        }
        let (mut ops, mut cleanup) = (Vec::new(), Vec::new());
        let (errs, skips) = (self.errors.len(), self.skipped);
        if let Err(e) = self.expand(&src, &dst, &mut ops, &mut cleanup) {
            self.done += size;
            self.fail(&src, &e);
            return;
        }
        if self.mv {
            ops.push(Op::Cleanup { items: cleanup, errs, skips });
        }
        self.tops_done += 1;
        for op in ops.into_iter().rev() {
            self.queue.push_front(op);
        }
    }

    fn run_leaf(&mut self, src: PathBuf, mut dst: PathBuf, size: u64, link: Option<PathBuf>) {
        self.name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if exists(&dst) {
            match self.choose(&dst) {
                Res::Ask => {
                    self.queue.push_front(Op::Leaf { src, dst, size, link });
                    return;
                }
                Res::Skip => {
                    self.skip(size);
                    return;
                }
                Res::Go(d, replace) => {
                    if replace {
                        if fs::symlink_metadata(&dst).map(|m| m.is_dir()).unwrap_or(false) {
                            self.done += size;
                            self.fail(&dst, &"tidak bisa menimpa folder dengan berkas");
                            return;
                        }
                        if let Err(e) = fs::remove_file(&dst) {
                            self.done += size;
                            self.fail(&dst, &e);
                            return;
                        }
                    } else {
                        dst = d;
                    }
                }
            }
        }
        if let Some(target) = link {
            if let Err(e) = std::os::unix::fs::symlink(&target, &dst) {
                self.fail(&dst, &e);
            }
            return;
        }
        let open = (|| -> io::Result<Cur> {
            let r = File::open(&src)?;
            let perm = r.metadata()?.permissions();
            let w = fs::OpenOptions::new().write(true).create_new(true).open(&dst)?;
            Ok(Cur { r, w, dst: dst.clone(), perm, left: size })
        })();
        match open {
            Ok(c) if size == 0 => {
                let _ = fs::set_permissions(&c.dst, c.perm.clone());
            }
            Ok(c) => self.cur = Some(c),
            Err(e) => {
                self.done += size;
                self.fail(&src, &e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rfm-job-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// Jalankan sampai selesai; `answers` dipakai berurutan untuk setiap pertanyaan.
    fn run(job: &mut Job, answers: &[(Choice, bool)]) -> usize {
        let mut asked = 0;
        let mut it = answers.iter();
        for _ in 0..100_000 {
            match job.step(Duration::from_millis(5)) {
                Status::Done => return asked,
                Status::Conflict => {
                    asked += 1;
                    let (c, all) = *it.next().expect("pertanyaan tak terduga");
                    job.resolve(c, all);
                }
                Status::Running => {}
            }
        }
        panic!("job tidak selesai");
    }

    #[test]
    fn copies_tree_with_progress_and_keeps_source() {
        let d = tmp("copy");
        fs::create_dir_all(d.join("src/sub")).unwrap();
        fs::write(d.join("src/a.bin"), vec![7u8; 300_000]).unwrap();
        fs::write(d.join("src/sub/b.txt"), "b").unwrap();
        std::os::unix::fs::symlink("a.bin", d.join("src/ln")).unwrap();
        fs::create_dir(d.join("dst")).unwrap();
        let mut j = Job::new(&[d.join("src")], &d.join("dst"), false).unwrap();
        assert_eq!(j.total, 300_001);
        assert_eq!(run(&mut j, &[]), 0);
        assert_eq!(j.percent(), 100);
        assert!(j.errors.is_empty(), "{:?}", j.errors);
        assert_eq!(fs::read(d.join("dst/src/a.bin")).unwrap().len(), 300_000);
        assert_eq!(fs::read_to_string(d.join("dst/src/sub/b.txt")).unwrap(), "b");
        assert_eq!(fs::read_link(d.join("dst/src/ln")).unwrap(), PathBuf::from("a.bin"));
        assert!(d.join("src/a.bin").exists());
        assert_eq!(j.summary(), "1 item disalin");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn move_removes_source_and_same_folder_move_is_noop() {
        let d = tmp("move");
        fs::create_dir_all(d.join("dst")).unwrap();
        fs::write(d.join("f.txt"), "x").unwrap();
        let mut j = Job::new(&[d.join("f.txt")], &d.join("dst"), true).unwrap();
        run(&mut j, &[]);
        assert!(d.join("dst/f.txt").exists() && !d.join("f.txt").exists());
        let mut j = Job::new(&[d.join("dst/f.txt")], &d.join("dst"), true).unwrap();
        run(&mut j, &[]);
        assert!(d.join("dst/f.txt").exists() && j.errors.is_empty());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn moving_a_symlink_moves_the_link_not_its_target() {
        let d = tmp("ln");
        fs::create_dir_all(d.join("dst")).unwrap();
        fs::write(d.join("target"), "keep").unwrap();
        std::os::unix::fs::symlink(d.join("target"), d.join("link")).unwrap();
        let mut j = Job::new(&[d.join("link")], &d.join("dst"), true).unwrap();
        run(&mut j, &[]);
        assert!(fs::symlink_metadata(d.join("dst/link")).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(d.join("target")).unwrap(), "keep");
        assert!(fs::symlink_metadata(d.join("link")).is_err());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn copy_into_same_folder_makes_numbered_duplicate() {
        let d = tmp("dup");
        fs::write(d.join("f.txt"), "x").unwrap();
        let mut j = Job::new(&[d.join("f.txt")], &d, false).unwrap();
        assert_eq!(run(&mut j, &[]), 0);
        assert_eq!(fs::read_to_string(d.join("f (1).txt")).unwrap(), "x");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn name_conflicts_ask_and_honour_each_choice() {
        let d = tmp("conf");
        fs::create_dir_all(d.join("dst")).unwrap();
        fs::create_dir_all(d.join("src")).unwrap();
        for n in ["a", "b", "c"] {
            fs::write(d.join("src").join(n), format!("baru-{n}")).unwrap();
            fs::write(d.join("dst").join(n), format!("lama-{n}")).unwrap();
        }
        let items: Vec<_> = ["a", "b", "c"].iter().map(|n| d.join("src").join(n)).collect();
        let mut j = Job::new(&items, &d.join("dst"), false).unwrap();
        let asked = run(&mut j, &[(Choice::Replace, false), (Choice::Skip, false), (Choice::KeepBoth, false)]);
        assert_eq!(asked, 3);
        assert_eq!(fs::read_to_string(d.join("dst/a")).unwrap(), "baru-a");
        assert_eq!(fs::read_to_string(d.join("dst/b")).unwrap(), "lama-b");
        assert_eq!(fs::read_to_string(d.join("dst/c")).unwrap(), "lama-c");
        assert_eq!(fs::read_to_string(d.join("dst/c (1)")).unwrap(), "baru-c");
        assert_eq!(j.skipped, 1);
        // "terapkan ke semua": hanya satu pertanyaan
        let mut j = Job::new(&items, &d.join("dst"), false).unwrap();
        assert_eq!(run(&mut j, &[(Choice::Skip, true)]), 1);
        assert_eq!(j.skipped, 3);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn merging_into_existing_folder_asks_per_file_and_never_deletes_extras() {
        let d = tmp("merge");
        fs::create_dir_all(d.join("src/p")).unwrap();
        fs::create_dir_all(d.join("dst/p")).unwrap();
        fs::write(d.join("src/p/same"), "baru").unwrap();
        fs::write(d.join("src/p/new"), "n").unwrap();
        fs::write(d.join("dst/p/same"), "lama").unwrap();
        fs::write(d.join("dst/p/extra"), "e").unwrap();
        let mut j = Job::new(&[d.join("src/p")], &d.join("dst"), false).unwrap();
        // folder p sudah ada (Replace = gabung), lalu berkas "same" ditanya lagi
        assert_eq!(run(&mut j, &[(Choice::Replace, false), (Choice::Replace, false)]), 2);
        assert_eq!(fs::read_to_string(d.join("dst/p/same")).unwrap(), "baru");
        assert!(d.join("dst/p/new").exists() && d.join("dst/p/extra").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn cancel_stops_and_removes_partial_file() {
        let d = tmp("cancel");
        fs::create_dir_all(d.join("dst")).unwrap();
        fs::write(d.join("big"), vec![1u8; 5_000_000]).unwrap();
        let mut j = Job::new(&[d.join("big")], &d.join("dst"), false).unwrap();
        assert_eq!(j.step(Duration::from_millis(0)), Status::Running);
        assert_eq!(j.step(Duration::from_millis(0)), Status::Running);
        j.cancel();
        assert_eq!(j.step(Duration::from_millis(5)), Status::Done);
        assert!(!d.join("dst/big").exists());
        assert!(j.summary().starts_with("Dibatalkan"));
        assert!(d.join("big").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn refuses_to_copy_folder_into_itself() {
        let d = tmp("self");
        fs::create_dir_all(d.join("a/b")).unwrap();
        let mut j = Job::new(&[d.join("a")], &d.join("a/b"), false).unwrap();
        run(&mut j, &[]);
        assert_eq!(j.errors.len(), 1, "{:?}", j.errors);
        assert!(!d.join("a/b/a").exists());
        let _ = fs::remove_dir_all(d);
    }
}
