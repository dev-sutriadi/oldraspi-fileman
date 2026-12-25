//! Pencarian berkas menurut nama, jenis, ukuran, dan tanggal. Berjalan bertahap dari event loop
//! (tanpa utas dan tanpa memanggil `find`), tidak mengikuti symlink, dan bisa dibatalkan kapan saja.

use super::Entry;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Any,
    File,
    Dir,
}

/// Pencarian yang sudah diurai: semua pola nama dan semua saringan harus cocok.
#[derive(Debug)]
pub struct Query {
    names: Vec<Vec<char>>,
    kind: Kind,
    min: Option<u64>,
    max: Option<u64>,
    /// Waktu ubah paling awal (detik sejak epoch).
    since: Option<i64>,
}

/// Pisahkan menurut spasi; tanda kutip ganda menjaga spasi di dalamnya.
fn words(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (vec![], String::new(), false);
    for c in s.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// "10", "10K", "2M", "1G" (kelipatan 1024).
fn parse_size(s: &str) -> Option<u64> {
    let (num, mul) = match s.chars().last()?.to_ascii_lowercase() {
        'k' => (&s[..s.len() - 1], 1u64 << 10),
        'm' => (&s[..s.len() - 1], 1 << 20),
        'g' => (&s[..s.len() - 1], 1 << 30),
        _ => (s, 1),
    };
    num.parse::<u64>().ok()?.checked_mul(mul)
}

impl Query {
    /// Sintaks: kata nama (boleh `*` dan `?`; tanpa itu berarti "mengandung"), `jenis:berkas|folder`,
    /// `ukuran:>1M` atau `ukuran:<10K`, `hari:7` (diubah dalam 7 hari terakhir). Kata kunci Inggris
    /// (`type:file|dir`, `size:`, `days:`) juga diterima. Mengembalikan kunci pesan galat bila salah.
    pub fn parse(text: &str, now: i64) -> Result<Query, &'static str> {
        let mut q = Query { names: vec![], kind: Kind::Any, min: None, max: None, since: None };
        for w in words(text) {
            match w.split_once(':') {
                Some((k @ ("jenis" | "type"), v)) => {
                    let _ = k;
                    q.kind = match v.to_lowercase().as_str() {
                        "berkas" | "file" | "f" => Kind::File,
                        "folder" | "dir" | "d" => Kind::Dir,
                        _ => return Err("search.bad_type"),
                    };
                }
                Some(("ukuran" | "size", v)) => {
                    let (op, rest) = v.split_at(v.chars().next().map_or(0, |c| c.len_utf8()));
                    let n = parse_size(rest).ok_or("search.bad_size")?;
                    match op {
                        ">" => q.min = Some(n),
                        "<" => q.max = Some(n),
                        _ => return Err("search.bad_size"),
                    }
                }
                Some(("hari" | "days", v)) => {
                    let d: i64 = v.parse().map_err(|_| "search.bad_days")?;
                    q.since = Some(now - d.max(0) * 86_400);
                }
                _ => q.names.push(w.to_lowercase().chars().collect()),
            }
        }
        if q.names.is_empty() && q.kind == Kind::Any && q.min.is_none() && q.max.is_none() && q.since.is_none() {
            return Err("search.empty");
        }
        Ok(q)
    }

    fn matches(&self, lname: &str, is_dir: bool, size: u64, mtime: i64) -> bool {
        match self.kind {
            Kind::File if is_dir => return false,
            Kind::Dir if !is_dir => return false,
            _ => {}
        }
        // ukuran hanya berarti untuk berkas
        if (self.min.is_some() || self.max.is_some()) && (is_dir || self.min.is_some_and(|m| size <= m) || self.max.is_some_and(|m| size >= m)) {
            return false;
        }
        if self.since.is_some_and(|s| mtime < s) {
            return false;
        }
        let name: Vec<char> = lname.chars().collect();
        self.names.iter().all(|p| {
            if p.iter().any(|&c| c == '*' || c == '?') {
                wildcard(p, &name)
            } else {
                name.windows(p.len()).any(|w| w == p.as_slice())
            }
        })
    }
}

/// Cocokkan `*` (nol atau lebih karakter) dan `?` (satu karakter) pada seluruh nama.
fn wildcard(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

pub fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Satu pencarian yang sedang berjalan. Nama hasil relatif terhadap folder akar (`sub/a.txt`).
pub struct Search {
    query: Query,
    hidden: bool,
    root: PathBuf,
    /// Folder yang belum dibaca: (jalur nyata, awalan relatif).
    pending: Vec<(PathBuf, String)>,
    found: usize,
    scanned: usize,
    done: bool,
}

impl Search {
    pub fn new(root: PathBuf, query: Query, hidden: bool) -> Search {
        Search { query, hidden, pending: vec![(root.clone(), String::new())], root, found: 0, scanned: 0, done: false }
    }

    pub fn root(&self) -> &PathBuf {
        &self.root
    }
    pub fn found(&self) -> usize {
        self.found
    }
    pub fn scanned(&self) -> usize {
        self.scanned
    }
    pub fn is_done(&self) -> bool {
        self.done
    }
    /// Berhenti sekarang; hasil yang sudah ada tetap dipakai.
    pub fn cancel(&mut self) {
        self.pending.clear();
        self.done = true;
    }

    /// Baca folder sampai `budget` habis; hasil baru ditambahkan ke `out`. true bila selesai.
    pub fn step(&mut self, budget: Duration, out: &mut Vec<Entry>) -> bool {
        let start = Instant::now();
        while let Some((dir, prefix)) = self.pending.pop() {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for item in rd.flatten() {
                    let name = item.file_name().to_string_lossy().into_owned();
                    if !self.hidden && name.starts_with('.') {
                        continue;
                    }
                    let Ok(md) = item.metadata() else { continue };
                    self.scanned += 1;
                    let descend = md.file_type().is_dir(); // symlink tidak diikuti
                    let link = md.file_type().is_symlink();
                    // symlink dilihat sebagai tujuannya (jenis dan ukuran)
                    let shown = if link { std::fs::metadata(item.path()).unwrap_or_else(|_| md.clone()) } else { md.clone() };
                    let (is_dir, size, mtime) = (shown.file_type().is_dir(), shown.len(), shown.mtime());
                    let lname = name.to_lowercase();
                    let rel = format!("{prefix}{name}");
                    if self.query.matches(&lname, is_dir, size, mtime) {
                        self.found += 1;
                        out.push(Entry { lname: rel.to_lowercase(), name: rel.clone(), is_dir, size, mtime, link });
                    }
                    if descend {
                        let path = item.path();
                        // folder semu Linux tidak berisi berkas sungguhan
                        if !(["/proc", "/sys", "/dev"].iter().any(|p| path == std::path::Path::new(p)) && self.root != path) {
                            self.pending.push((path, format!("{rel}/")));
                        }
                    }
                }
            }
            if start.elapsed() >= budget {
                return false;
            }
        }
        self.done = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn q(s: &str) -> Query {
        Query::parse(s, 1_000_000).unwrap()
    }

    #[test]
    fn parses_filters_and_reports_mistakes() {
        assert!(Query::parse("", 0).is_err());
        assert_eq!(Query::parse("jenis:aneh", 0).unwrap_err(), "search.bad_type");
        assert_eq!(Query::parse("ukuran:1M", 0).unwrap_err(), "search.bad_size");
        assert_eq!(Query::parse("hari:x", 0).unwrap_err(), "search.bad_days");
        let k = q("\"my file\" jenis:berkas ukuran:>1K ukuran:<2M hari:2");
        assert_eq!((k.kind, k.min, k.max, k.since), (Kind::File, Some(1024), Some(2 << 20), Some(1_000_000 - 2 * 86_400)));
        assert_eq!(k.names, vec!["my file".chars().collect::<Vec<_>>()]);
    }

    #[test]
    fn name_filters_are_case_insensitive_with_wildcards() {
        assert!(q("por").matches("laporan.pdf", false, 1, 0));
        assert!(q("LAP").matches("laporan.pdf", false, 1, 0));
        assert!(q("*.pdf").matches("laporan.pdf", false, 1, 0));
        assert!(!q("*.pd").matches("laporan.pdf", false, 1, 0));
        assert!(q("l?poran*").matches("laporan.pdf", false, 1, 0));
        assert!(q("lap pdf").matches("laporan.pdf", false, 1, 0));
        assert!(!q("lap zip").matches("laporan.pdf", false, 1, 0));
        assert!(q("jenis:folder").matches("x", true, 0, 0) && !q("jenis:folder").matches("x", false, 0, 0));
        assert!(q("type:dir").matches("x", true, 0, 0));
        assert!(q("ukuran:>10").matches("a", false, 11, 0) && !q("ukuran:>10").matches("a", false, 10, 0));
        assert!(!q("ukuran:>10").matches("d", true, 4096, 0), "folder tidak ikut saringan ukuran");
        assert!(q("hari:1").matches("a", false, 1, 1_000_000 - 3600) && !q("hari:1").matches("a", false, 1, 1_000_000 - 2 * 86_400));
    }

    #[test]
    fn walks_subfolders_skips_hidden_and_never_follows_symlinks() {
        let d = std::env::temp_dir().join(format!("rfm-search-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("a/b")).unwrap();
        fs::create_dir_all(d.join(".tersembunyi")).unwrap();
        fs::write(d.join("catatan.txt"), "1").unwrap();
        fs::write(d.join("a/b/catatan-dalam.txt"), "1").unwrap();
        fs::write(d.join(".tersembunyi/catatan-rahasia.txt"), "1").unwrap();
        std::os::unix::fs::symlink(&d, d.join("a/loop")).unwrap();
        let run = |hidden| {
            let mut s = Search::new(d.clone(), q("catatan"), hidden);
            let mut out = vec![];
            let mut steps = 0;
            while !s.step(Duration::from_millis(5), &mut out) {
                steps += 1;
                assert!(steps < 10_000);
            }
            assert!(s.is_done() && s.found() == out.len());
            let mut names: Vec<_> = out.into_iter().map(|e| e.name).collect();
            names.sort();
            names
        };
        assert_eq!(run(false), vec!["a/b/catatan-dalam.txt", "catatan.txt"]);
        assert_eq!(run(true).len(), 3);
        // pembatalan menghentikan dan menyisakan hasil yang sudah ada
        let mut s = Search::new(d.clone(), q("catatan"), false);
        s.cancel();
        let mut out = vec![];
        assert!(s.step(Duration::from_millis(5), &mut out) && out.is_empty());
        let _ = fs::remove_dir_all(&d);
    }
}
