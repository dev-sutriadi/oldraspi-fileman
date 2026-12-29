//! Membaca isi arsip supaya bisa dijelajahi seperti folder dan diekstrak, tanpa pustaka tambahan:
//! TAR (tar, tar.gz, tgz, tar.bz2, tar.xz) lewat perintah sistem `tar` (BusyBox atau GNU),
//! tar.zst lewat `zstd` + `tar`, ZIP (juga jar/war/whl/xpi) lewat pembaca central directory
//! sendiri + `unzip`, 7z/rar/iso/cpio/deb/rpm/cab lewat `7z` (paket `7zip`), dan berkas
//! tunggal .gz/.bz2/.xz/.zst lewat perintah dekompresinya.
use super::Entry;
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Batas jumlah entri yang dimuat ke memori (Pi 1 hanya punya 256-512 MB).
const MAX_ENTRIES: usize = 100_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArcEntry {
    /// Jalur di dalam arsip, tanpa "./" di depan dan tanpa "/" di belakang.
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
    /// Target symlink atau hardlink, bila ada.
    pub link: Option<String>,
}

/// Jenis arsip menurut akhiran nama.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Tar,
    TarZst,
    Zip,
    SevenZ,
    /// Satu berkas terkompres (bukan tar): perintah dekompresi dan akhirannya.
    Single(&'static str, &'static str),
}

const TAR_EXT: [&str; 7] = [".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz"];
const TARZST_EXT: [&str; 2] = [".tar.zst", ".tzst"];
const ZIP_EXT: [&str; 5] = [".zip", ".jar", ".war", ".whl", ".xpi"];
const SEVENZ_EXT: [&str; 7] = [".7z", ".rar", ".iso", ".cpio", ".deb", ".rpm", ".cab"];
const SINGLE_EXT: [(&str, &str); 4] = [(".gz", "gzip"), (".bz2", "bzip2"), (".xz", "xz"), (".zst", "zstd")];

/// Jenis dan panjang akhiran dari nama berkas (huruf besar-kecil diabaikan).
fn classify(name: &str) -> Option<(Kind, usize)> {
    let l = name.to_ascii_lowercase();
    let find = |list: &[&str]| list.iter().filter(|e| l.ends_with(**e)).map(|e| e.len()).max();
    if let Some(n) = find(&TARZST_EXT) {
        Some((Kind::TarZst, n))
    } else if let Some(n) = find(&TAR_EXT) {
        Some((Kind::Tar, n))
    } else if let Some(n) = find(&ZIP_EXT) {
        Some((Kind::Zip, n))
    } else if let Some(n) = find(&SEVENZ_EXT) {
        Some((Kind::SevenZ, n))
    } else {
        SINGLE_EXT.iter().find(|(e, _)| l.ends_with(e)).map(|(e, c)| (Kind::Single(c, e), e.len()))
    }
}

fn kind_of(path: &Path) -> Kind {
    classify(&path.file_name().unwrap_or_default().to_string_lossy()).map_or(Kind::Tar, |k| k.0)
}

pub fn is_archive_name(name: &str) -> bool {
    classify(name).is_some()
}

/// Panjang akhiran arsip pada `name` (mis. ".tar.gz" = 7), untuk menamai folder hasil ekstrak.
pub fn archive_suffix_len(name: &str) -> Option<usize> {
    classify(name).map(|k| k.1)
}

/// Nama berkas hasil dekompresi satu berkas terkompres (nama tanpa akhirannya).
fn single_stem(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match classify(&name) {
        Some((_, n)) if name.len() > n => name[..name.len() - n].to_string(),
        _ => "data".to_string(),
    }
}

fn not_installed(cmd: &str, pkg: &str) -> io::Error {
    io::Error::other(format!("perintah {cmd} tidak terpasang (apk add {pkg})"))
}

/// Menjalankan 7-Zip: `7zz` (Alpine 3.25), `7z`, `7za`, atau `7zr`, mana yang ada.
pub(super) fn sevenz_run(dir: Option<&Path>, args: &[std::ffi::OsString]) -> io::Result<std::process::Output> {
    for bin in ["7zz", "7z", "7za", "7zr"] {
        let mut c = Command::new(bin);
        c.args(args).stdin(Stdio::null());
        if let Some(d) = dir {
            c.current_dir(d);
        }
        match c.output() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            r => return r,
        }
    }
    Err(not_installed("7z", "7zip"))
}

fn sevenz_error(out: &std::process::Output) -> io::Error {
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("ERROR") || l.contains("Wrong password") || l.contains("Cannot open") || l.contains("Can not open"))
        .or_else(|| text.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or("7z gagal");
    io::Error::other(format!("7z: {line}"))
}

/// Mengurai keluaran `7z l -slt`: blok "kunci = nilai" per entri setelah garis "----------".
pub fn parse_7z_list(text: &str) -> Vec<ArcEntry> {
    let mut out = Vec::new();
    let Some(start) = text.lines().position(|l| l.trim() == "----------") else { return out };
    let mut block: Vec<(&str, &str)> = Vec::new();
    let flush = |block: &mut Vec<(&str, &str)>, out: &mut Vec<ArcEntry>| {
        let get = |k: &str| block.iter().find(|(key, _)| *key == k).map(|(_, v)| *v);
        if let Some(path) = get("Path") {
            let attr = get("Attributes").unwrap_or("");
            let mut tokens = attr.split_whitespace();
            let first = tokens.next().unwrap_or("");
            let mode = tokens.next().unwrap_or("");
            let is_dir = get("Folder") == Some("+") || first.contains('D') || mode.starts_with('d');
            let link = if get("Symbolic Link").is_some_and(|v| !v.is_empty()) || mode.starts_with('l') { Some(ZIP_SYMLINK.to_string()) } else { None };
            let (date, time) = get("Modified").unwrap_or("").split_once(' ').unwrap_or(("", ""));
            let path = normalize(&path.replace('\\', "/"));
            if !path.is_empty() && path != "." {
                out.push(ArcEntry { path, is_dir, size: get("Size").and_then(|v| v.parse().ok()).unwrap_or(0), mtime: parse_time(date, time), link });
            }
        }
        block.clear();
    };
    for line in text.lines().skip(start + 1) {
        if line.trim().is_empty() {
            flush(&mut block, &mut out);
        } else if let Some((k, v)) = line.split_once(" = ") {
            block.push((k.trim(), v.trim()));
        } else if let Some(k) = line.strip_suffix(" =") {
            block.push((k.trim(), ""));
        }
    }
    flush(&mut block, &mut out);
    out
}

fn list_7z(path: &Path) -> io::Result<Vec<ArcEntry>> {
    let out = sevenz_run(None, &["l".into(), "-slt".into(), "-bd".into(), "--".into(), path.into()])?;
    if !out.status.success() {
        return Err(sevenz_error(&out));
    }
    let entries = parse_7z_list(&String::from_utf8_lossy(&out.stdout));
    if entries.len() > MAX_ENTRIES {
        return Err(io::Error::other("arsip terlalu besar untuk dijelajahi"));
    }
    Ok(entries)
}

fn run_7z_extract(archive: &Path, dest: &Path, members: &[String]) -> io::Result<()> {
    let mut args: Vec<std::ffi::OsString> = vec!["x".into(), "-y".into(), "-bd".into(), "-spd".into()];
    let mut o = std::ffi::OsString::from("-o");
    o.push(dest);
    args.push(o);
    args.push("--".into());
    args.push(archive.into());
    args.extend(members.iter().map(std::ffi::OsString::from));
    let out = sevenz_run(None, &args)?;
    if out.status.success() {
        Ok(())
    } else {
        Err(sevenz_error(&out))
    }
}

fn list_single(path: &Path) -> io::Result<Vec<ArcEntry>> {
    let meta = std::fs::metadata(path)?;
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    Ok(vec![ArcEntry { path: single_stem(path), is_dir: false, size: 0, mtime, link: None }])
}

fn run_single_extract(archive: &Path, dest: &Path, members: &[String], cmd: &str) -> io::Result<()> {
    let stem = single_stem(archive);
    if members.iter().any(|m| *m != stem) {
        return Err(io::Error::other("anggota tidak ditemukan di arsip"));
    }
    let target = dest.join(&stem);
    let file = std::fs::File::create(&target)?;
    let out = Command::new(cmd).arg("-dc").arg("--").arg(archive).stdin(Stdio::null()).stdout(file).stderr(Stdio::piped()).output();
    let out = match out {
        Ok(o) => o,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let _ = std::fs::remove_file(&target);
            return Err(not_installed(cmd, if cmd == "bzip2" { "bzip2" } else { cmd }));
        }
        Err(e) => return Err(e),
    };
    if out.status.success() {
        Ok(())
    } else {
        let _ = std::fs::remove_file(&target);
        let msg = String::from_utf8_lossy(&out.stderr);
        Err(io::Error::other(format!("{cmd}: {}", msg.lines().next().unwrap_or("gagal mendekompresi"))))
    }
}

/// `tar` untuk arsip `archive`; tar.zst dialirkan lewat `zstd -dc` ke stdin tar (berkas "-").
/// Mengembalikan perintah tar yang siap diberi argumen lain (berkas arsip sudah ada di `-f`), dan proses zstd.
fn tar_for(archive: &Path, zst: bool, flags: &str) -> io::Result<(Command, Option<std::process::Child>)> {
    let mut c = Command::new("tar");
    c.arg(flags);
    if !zst {
        c.arg(archive);
        return Ok((c, None));
    }
    let mut z = Command::new("zstd")
        .arg("-dc")
        .arg("-q")
        .arg("--")
        .arg(archive)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| if e.kind() == io::ErrorKind::NotFound { not_installed("zstd", "zstd") } else { e })?;
    c.arg("-").stdin(z.stdout.take().map_or_else(Stdio::null, Stdio::from));
    Ok((c, Some(z)))
}

fn take_token<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let s = rest.trim_start();
    if s.is_empty() {
        return None;
    }
    let end = s.find(char::is_whitespace).unwrap_or(s.len());
    let (tok, tail) = s.split_at(end);
    *rest = tail;
    Some(tok)
}

/// Detik sejak epoch dari tanggal/jam yang dicetak `tar -tv`. Dihitung sendiri (anggap UTC) agar tidak
/// memakai mktime, yang menarik kunci tz dari libc; selisih zona waktu tidak penting untuk kolom Modified.
fn parse_time(date: &str, time: &str) -> i64 {
    let d: Vec<i64> = date.split('-').filter_map(|v| v.parse().ok()).collect();
    let t: Vec<i64> = time.split(':').filter_map(|v| v.parse().ok()).collect();
    if d.len() != 3 || t.len() < 2 {
        return 0;
    }
    epoch(d[0], d[1], d[2], t[0], t[1], t.get(2).copied().unwrap_or(0))
}

/// Detik sejak epoch dari tanggal sipil (algoritma days_from_civil), dianggap UTC.
fn epoch(year: i64, month: i64, day: i64, h: i64, mi: i64, sec: i64) -> i64 {
    let (y, m) = (if month <= 2 { year - 1 } else { year }, month);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * 86_400 + h * 3600 + mi * 60 + sec
}

fn is_zip(path: &Path) -> bool {
    kind_of(path) == Kind::Zip
}

fn le16(b: &[u8], o: usize) -> usize {
    u16::from_le_bytes([b[o], b[o + 1]]) as usize
}
fn le32(b: &[u8], o: usize) -> u64 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as u64
}

/// Isi `link` untuk entri symlink di zip (target tersimpan di data, bukan di central directory).
const ZIP_SYMLINK: &str = "(symlink)";

/// Mengurai central directory ZIP dari byte `tail` (akhir berkas) dan `cd` (central directory).
fn parse_zip_central(cd: &[u8], count: usize) -> io::Result<Vec<ArcEntry>> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "central directory zip rusak");
    let mut out = Vec::with_capacity(count.min(MAX_ENTRIES));
    let mut o = 0usize;
    while o + 46 <= cd.len() && out.len() < count {
        if le32(cd, o) != 0x0201_4b50 {
            return Err(bad());
        }
        let made_by = le16(cd, o + 4);
        let flags = le16(cd, o + 8);
        let (time, date) = (le16(cd, o + 12) as i64, le16(cd, o + 14) as i64);
        let size = le32(cd, o + 24);
        let (nl, el, cl) = (le16(cd, o + 28), le16(cd, o + 30), le16(cd, o + 32));
        let ext = le32(cd, o + 38);
        let name_end = o + 46 + nl;
        if name_end + el + cl > cd.len() {
            return Err(bad());
        }
        let raw = String::from_utf8_lossy(&cd[o + 46..name_end]).replace('\\', "/");
        let unix = made_by >> 8 == 3;
        let mode = (ext >> 16) as u32;
        let symlink = unix && mode & 0o170_000 == 0o120_000;
        let path = normalize(&raw);
        if out.len() >= MAX_ENTRIES {
            return Err(io::Error::other("arsip terlalu besar untuk dijelajahi"));
        }
        let _ = flags;
        if !path.is_empty() && path != "." {
            out.push(ArcEntry {
                is_dir: raw.ends_with('/') || (unix && mode & 0o170_000 == 0o040_000),
                size,
                mtime: epoch(((date >> 9) & 0x7f) + 1980, ((date >> 5) & 0xf).max(1), (date & 0x1f).max(1), time >> 11, (time >> 5) & 0x3f, (time & 0x1f) * 2),
                link: symlink.then(|| ZIP_SYMLINK.to_string()),
                path,
            });
        }
        o = name_end + el + cl;
    }
    Ok(out)
}

fn list_zip(path: &Path) -> io::Result<Vec<ArcEntry>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let tail_len = len.min(65_557);
    f.seek(SeekFrom::Start(len - tail_len))?;
    let mut tail = vec![0u8; tail_len as usize];
    f.read_exact(&mut tail)?;
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "bukan berkas zip yang valid");
    let eocd = (0..tail.len().saturating_sub(21)).rev().find(|&i| le32(&tail, i) == 0x0605_4b50).ok_or_else(bad)?;
    let count = le16(&tail, eocd + 10);
    let (cd_size, cd_off) = (le32(&tail, eocd + 12), le32(&tail, eocd + 16));
    if count == 0xffff || cd_size == 0xffff_ffff || cd_off == 0xffff_ffff {
        return Err(io::Error::other("zip64 belum didukung"));
    }
    if count == 0 {
        return Ok(vec![]);
    }
    if cd_size > 64 * 1024 * 1024 || cd_off + cd_size > len {
        return Err(bad());
    }
    f.seek(SeekFrom::Start(cd_off))?;
    let mut cd = vec![0u8; cd_size as usize];
    f.read_exact(&mut cd)?;
    parse_zip_central(&cd, count)
}

/// Pola untuk `unzip`: tiap anggota yang diminta, ditambah `anggota/*` hanya bila itu folder
/// (pola yang tidak cocok membuat unzip menolak seluruh perintah).
fn zip_patterns(all: &[ArcEntry], members: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for m in members {
        let prefix = format!("{m}/");
        let is_dir = all.iter().any(|e| (e.path == *m && e.is_dir) || e.path.starts_with(&prefix));
        if all.iter().any(|e| e.path == *m && !e.is_dir) {
            out.push(unzip_escape(m));
        }
        if is_dir {
            out.push(unzip_escape(&format!("{m}/")));
            out.push(format!("{}/*", unzip_escape(m)));
        }
    }
    out
}

/// Pola glob `unzip` harus di-escape agar nama berisi `*?[` dibaca apa adanya.
fn unzip_escape(m: &str) -> String {
    let mut o = String::with_capacity(m.len());
    for c in m.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

fn run_unzip(archive: &Path, dest: &Path, members: &[String]) -> io::Result<()> {
    let mut cmd = Command::new("unzip");
    cmd.arg("-o").arg("-q").arg(archive);
    if !members.is_empty() {
        for pat in members {
            if pat.starts_with('-') {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "nama anggota zip diawali '-' tidak didukung"));
            }
            cmd.arg(pat);
        }
    }
    let out = match cmd.arg("-d").arg(dest).stdin(Stdio::null()).output() {
        Ok(o) => o,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(io::Error::other("perintah unzip tidak terpasang (apk add unzip)")),
        Err(e) => return Err(e),
    };
    // kode 1 = peringatan (mis. pola folder tak cocok); selebihnya galat
    match out.status.code() {
        Some(0) | Some(1) => Ok(()),
        _ => {
            let msg = String::from_utf8_lossy(&out.stderr);
            Err(io::Error::other(msg.lines().next().unwrap_or("unzip gagal").to_string()))
        }
    }
}

fn normalize(name: &str) -> String {
    let mut n = name;
    while let Some(r) = n.strip_prefix("./") {
        n = r;
    }
    n.trim_end_matches('/').to_string()
}

/// Mengurai satu baris keluaran `tar -tv` (format GNU dan BusyBox: mode pemilik ukuran tanggal jam nama).
pub fn parse_tar_line(line: &str) -> Option<ArcEntry> {
    let mut rest = line;
    let mode = take_token(&mut rest)?;
    let _owner = take_token(&mut rest)?;
    let size = take_token(&mut rest)?;
    let date = take_token(&mut rest)?;
    let time = take_token(&mut rest)?;
    let name = rest.trim_start();
    let kind = mode.chars().next()?;
    if mode.len() < 10 || !"-dlhbcps".contains(kind) || name.is_empty() {
        return None;
    }
    let (name, link) = match kind {
        'l' => match name.split_once(" -> ") {
            Some((n, t)) => (n, Some(t.to_string())),
            None => (name, None),
        },
        'h' => match name.split_once(" link to ") {
            Some((n, t)) => (n, Some(t.to_string())),
            None => (name, None),
        },
        _ => (name, None),
    };
    let path = normalize(name);
    if path.is_empty() || path == "." {
        return None;
    }
    Some(ArcEntry { path, is_dir: kind == 'd', size: size.parse().unwrap_or(0), mtime: parse_time(date, time), link })
}

pub fn list_archive(path: &Path) -> io::Result<Vec<ArcEntry>> {
    match kind_of(path) {
        Kind::Zip => list_zip(path),
        Kind::SevenZ => list_7z(path),
        Kind::Single(..) => list_single(path),
        k => list_tar(path, k == Kind::TarZst),
    }
}

fn list_tar(path: &Path, zst: bool) -> io::Result<Vec<ArcEntry>> {
    let (mut cmd, mut feeder) = tar_for(path, zst, "-tvf")?;
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut entries = Vec::new();
    let mut too_big = false;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines() {
            let Ok(line) = line else { break };
            if let Some(e) = parse_tar_line(&line) {
                if entries.len() >= MAX_ENTRIES {
                    too_big = true;
                    break;
                }
                entries.push(e);
            }
        }
    }
    if too_big {
        let _ = child.kill();
        let _ = child.wait();
        if let Some(z) = feeder.as_mut() {
            let _ = z.kill();
            let _ = z.wait();
        }
        return Err(io::Error::other("arsip terlalu besar untuk dijelajahi"));
    }
    let output = child.wait_with_output()?;
    if let Some(z) = feeder.as_mut() {
        let _ = z.wait();
    }
    if !output.status.success() {
        let msg = String::from_utf8_lossy(&output.stderr);
        return Err(io::Error::other(msg.lines().next().unwrap_or("tar gagal membaca arsip").to_string()));
    }
    Ok(entries)
}

/// Isi satu "folder" di dalam arsip. `inner` kosong (akar) atau berakhiran "/".
pub fn archive_children(all: &[ArcEntry], inner: &str) -> Vec<Entry> {
    let mut map: BTreeMap<String, Entry> = BTreeMap::new();
    for e in all {
        let Some(rest) = e.path.strip_prefix(inner) else { continue };
        if rest.is_empty() {
            continue;
        }
        let (name, nested) = match rest.split_once('/') {
            Some((n, _)) => (n, true),
            None => (rest, false),
        };
        let is_dir = nested || e.is_dir;
        let ent = map.entry(name.to_string()).or_insert_with(|| Entry {
            name: name.to_string(),
            lname: name.to_lowercase(),
            is_dir,
            size: 0,
            mtime: 0,
            link: false,
        });
        if !nested {
            ent.is_dir = e.is_dir;
            ent.size = e.size;
            ent.mtime = e.mtime;
        } else {
            ent.is_dir = true;
        }
    }
    map.into_values().collect()
}

fn safe_member(p: &str) -> bool {
    !p.starts_with('/') && !p.split('/').any(|c| c == "..")
}

/// Menolak arsip yang jalur atau target link-nya keluar dari folder tujuan.
fn check_safe(all: &[ArcEntry]) -> io::Result<()> {
    for e in all {
        let link_bad = e.link.as_deref().map(|t| t == ZIP_SYMLINK || !safe_member(t)).unwrap_or(false);
        if !safe_member(&e.path) || link_bad {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("arsip tidak aman (jalur keluar folder): {}", e.path),
            ));
        }
    }
    Ok(())
}

/// Anggota arsip yang dibuat dengan `tar -C dir .` bernama "./x"; nama di tampilan sudah tanpa "./",
/// jadi coba tanpa lalu dengan awalan "./".
fn run_extract(archive: &Path, dest: &Path, members: &[String]) -> io::Result<()> {
    match kind_of(archive) {
        Kind::SevenZ => return run_7z_extract(archive, dest, members),
        Kind::Single(cmd, _) => return run_single_extract(archive, dest, members, cmd),
        _ => {}
    }
    if is_zip(archive) {
        let patterns = zip_patterns(&list_archive(archive)?, members);
        if patterns.is_empty() && !members.is_empty() {
            return Err(io::Error::other("anggota tidak ditemukan di arsip"));
        }
        return run_unzip(archive, dest, &patterns);
    }
    match run_extract_raw(archive, dest, members) {
        Ok(()) => Ok(()),
        Err(e) if members.is_empty() => Err(e),
        Err(e) => {
            let dotted: Vec<String> = members.iter().map(|m| format!("./{m}")).collect();
            run_extract_raw(archive, dest, &dotted).map_err(|_| e)
        }
    }
}

fn run_extract_raw(archive: &Path, dest: &Path, members: &[String]) -> io::Result<()> {
    let (mut cmd, mut feeder) = tar_for(archive, kind_of(archive) == Kind::TarZst, "-xf")?;
    let output = cmd.arg("-o").arg("-C").arg(dest).arg("--").args(members).stderr(Stdio::piped()).output()?;
    if let Some(z) = feeder.as_mut() {
        let _ = z.wait();
    }
    if output.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&output.stderr);
        Err(io::Error::other(msg.lines().next().unwrap_or("tar gagal mengekstrak").to_string()))
    }
}

/// Ekstrak seluruh arsip (`members` kosong) atau hanya anggota tertentu ke `dest`.
/// `dest` harus belum ada atau kosong, supaya berkas yang ada tidak tertimpa.
pub fn extract_archive(archive: &Path, dest: &Path, members: &[String]) -> io::Result<()> {
    check_safe(&list_archive(archive)?)?;
    if members.iter().any(|m| !safe_member(m)) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "jalur anggota arsip tidak valid"));
    }
    let created = match std::fs::symlink_metadata(dest) {
        Ok(m) if m.is_dir() => {
            if std::fs::read_dir(dest)?.next().is_some() {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, "folder tujuan tidak kosong; pilih nama folder baru"));
            }
            false
        }
        Ok(_) => return Err(io::Error::new(io::ErrorKind::AlreadyExists, "tujuan sudah ada dan bukan folder")),
        Err(_) => {
            std::fs::create_dir_all(dest)?;
            true
        }
    };
    let r = run_extract(archive, dest, members);
    if r.is_err() && created {
        let _ = std::fs::remove_dir_all(dest);
    }
    r
}

fn temp_root() -> PathBuf {
    std::env::temp_dir().join(format!("rfm-{}-arc", std::process::id()))
}

/// Ekstrak satu berkas ke folder sementara dan kembalikan jalurnya (untuk dibuka dengan aplikasi).
pub fn extract_member_temp(archive: &Path, member: &str) -> io::Result<PathBuf> {
    check_safe(&list_archive(archive)?)?;
    if !safe_member(member) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "jalur anggota arsip tidak valid"));
    }
    let root = temp_root();
    std::fs::create_dir_all(&root)?;
    run_extract(archive, &root, &[member.to_string()])?;
    Ok(root.join(member))
}

pub fn cleanup_temp() {
    let _ = std::fs::remove_dir_all(temp_root());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rfm-av-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn parses_gnu_and_busybox_lines() {
        let g = parse_tar_line("-rw-r--r-- user/group       123 2026-12-23 10:00 dir/file name.txt").unwrap();
        assert_eq!((g.path.as_str(), g.is_dir, g.size), ("dir/file name.txt", false, 123));
        assert_eq!(parse_time("1970-01-02", "00:00:01"), 86_401);
        assert_eq!(parse_time("2026-12-23", "10:00"), 1_798_020_000);
        assert!(g.mtime > 0);
        let b = parse_tar_line("drwxr-xr-x 1000/1000          0 2026-12-23 10:00:01 ./dir/").unwrap();
        assert_eq!((b.path.as_str(), b.is_dir), ("dir", true));
        let l = parse_tar_line("lrwxrwxrwx u/g 0 2026-12-23 10:00 a -> ../b").unwrap();
        assert_eq!((l.path.as_str(), l.link.as_deref()), ("a", Some("../b")));
        assert!(parse_tar_line("tar: Removing leading `/'").is_none());
        assert!(parse_tar_line("").is_none());
    }

    #[test]
    fn recognizes_archive_names() {
        for n in ["a.tar", "A.TAR.GZ", "x.tgz", "y.tar.bz2", "z.tar.xz"] {
            assert!(is_archive_name(n), "{n}");
        }
        assert!(is_archive_name("a.ZIP") && !is_archive_name("a.zipx") && !is_archive_name("targz") && !is_archive_name("notes.txt"));
    }

    fn sample() -> Vec<ArcEntry> {
        let e = |p: &str, d: bool, s: u64| ArcEntry { path: p.into(), is_dir: d, size: s, mtime: 5, link: None };
        vec![e("top.txt", false, 3), e("dir", true, 0), e("dir/a.txt", false, 10), e("dir/sub/b.txt", false, 20), e("other/c", false, 1)]
    }

    #[test]
    fn children_synthesize_folders() {
        let root = archive_children(&sample(), "");
        let names: Vec<_> = root.iter().map(|e| (e.name.as_str(), e.is_dir)).collect();
        assert_eq!(names, [("dir", true), ("other", true), ("top.txt", false)]);
        let dir = archive_children(&sample(), "dir/");
        let names: Vec<_> = dir.iter().map(|e| (e.name.as_str(), e.is_dir, e.size)).collect();
        assert_eq!(names, [("a.txt", false, 10), ("sub", true, 0)]);
        assert!(archive_children(&sample(), "nope/").is_empty());
    }

    #[test]
    fn list_extract_roundtrip_with_system_tar() {
        if Command::new("tar").arg("--version").output().is_err() {
            return;
        }
        let d = tmp("round");
        fs::create_dir_all(d.join("src/sub")).unwrap();
        fs::write(d.join("src/a.txt"), "isi a").unwrap();
        fs::write(d.join("src/sub/b.txt"), "isi b").unwrap();
        let out = Command::new("tar").arg("-czf").arg(d.join("x.tar.gz")).arg("-C").arg(d.join("src")).arg(".").status().unwrap();
        assert!(out.success());
        let all = list_archive(&d.join("x.tar.gz")).unwrap();
        let root = archive_children(&all, "");
        assert!(root.iter().any(|e| e.name == "a.txt") && root.iter().any(|e| e.name == "sub" && e.is_dir));
        // ekstrak semua ke folder baru
        extract_archive(&d.join("x.tar.gz"), &d.join("out"), &[]).unwrap();
        assert_eq!(fs::read_to_string(d.join("out/sub/b.txt")).unwrap(), "isi b");
        // folder tujuan yang sudah ada isinya ditolak (tidak menimpa)
        let err = extract_archive(&d.join("x.tar.gz"), &d.join("out"), &[]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        // ekstrak satu anggota
        extract_archive(&d.join("x.tar.gz"), &d.join("one"), &["a.txt".to_string()]).unwrap();
        assert!(d.join("one/a.txt").exists() && !d.join("one/sub").exists());
        // satu berkas ke folder sementara
        let p = extract_member_temp(&d.join("x.tar.gz"), "sub/b.txt").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "isi b");
        cleanup_temp();
        let _ = fs::remove_dir_all(d);
    }

    fn have(cmd: &str) -> bool {
        Command::new(cmd).arg("-h").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
    }

    #[test]
    fn zip_list_extract_and_open_member() {
        if !have("zip") || !have("unzip") {
            return;
        }
        let d = tmp("zip");
        fs::create_dir_all(d.join("src/inner")).unwrap();
        fs::write(d.join("src/top.txt"), "atas").unwrap();
        fs::write(d.join("src/inner/deep [1].txt"), "dalam").unwrap();
        assert!(Command::new("zip").current_dir(&d).args(["-q", "-r", "p.zip", "src"]).status().unwrap().success());
        let all = list_zip_for_test(&d.join("p.zip"));
        assert!(all.iter().any(|e| e.path == "src/top.txt" && e.size == 4 && !e.is_dir && e.mtime > 1_600_000_000));
        assert!(all.iter().any(|e| e.path == "src/inner" && e.is_dir));
        let root = archive_children(&all, "");
        assert_eq!(root.iter().map(|e| (e.name.as_str(), e.is_dir)).collect::<Vec<_>>(), [("src", true)]);
        // ekstrak semua
        extract_archive(&d.join("p.zip"), &d.join("all"), &[]).unwrap();
        assert_eq!(fs::read_to_string(d.join("all/src/inner/deep [1].txt")).unwrap(), "dalam");
        // ekstrak sebagian: satu berkas (nama berisi [ ] tidak dianggap pola) dan satu folder
        extract_archive(&d.join("p.zip"), &d.join("one"), &["src/inner/deep [1].txt".into()]).unwrap();
        assert!(d.join("one/src/inner/deep [1].txt").exists() && !d.join("one/src/top.txt").exists());
        extract_archive(&d.join("p.zip"), &d.join("dir"), &["src/inner".into()]).unwrap();
        assert!(d.join("dir/src/inner/deep [1].txt").exists() && !d.join("dir/src/top.txt").exists());
        // tujuan berisi ditolak
        assert_eq!(extract_archive(&d.join("p.zip"), &d.join("all"), &[]).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        // buka satu berkas lewat folder sementara
        let p = extract_member_temp(&d.join("p.zip"), "src/top.txt").unwrap();
        assert_eq!(fs::read_to_string(p).unwrap(), "atas");
        let _ = fs::remove_dir_all(d);
    }

    fn list_zip_for_test(p: &Path) -> Vec<ArcEntry> {
        list_archive(p).unwrap()
    }

    #[test]
    fn zip_with_symlink_is_refused_and_bad_zip_is_an_error() {
        if !have("zip") || !have("unzip") {
            return;
        }
        let d = tmp("zipsym");
        fs::write(d.join("f"), "x").unwrap();
        std::os::unix::fs::symlink("/etc", d.join("ln")).unwrap();
        assert!(Command::new("zip").current_dir(&d).args(["-q", "-y", "s.zip", "f", "ln"]).status().unwrap().success());
        let all = list_archive(&d.join("s.zip")).unwrap();
        assert!(all.iter().any(|e| e.path == "ln" && e.link.is_some()));
        assert_eq!(extract_archive(&d.join("s.zip"), &d.join("o"), &[]).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert!(!d.join("o/ln").exists());
        fs::write(d.join("rusak.zip"), "bukan zip sama sekali, hanya teks panjang").unwrap();
        assert!(list_archive(&d.join("rusak.zip")).is_err());
        fs::write(d.join("kosong.zip"), b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0").unwrap();
        assert!(list_archive(&d.join("kosong.zip")).unwrap().is_empty());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn unzip_patterns_are_escaped() {
        assert_eq!(unzip_escape("a[1]*?.txt"), "a\\[1\\]\\*\\?.txt");
    }

    #[test]
    fn rejects_unsafe_members_and_links() {
        assert!(!safe_member("/etc/passwd") && !safe_member("a/../../b") && safe_member("a/b..c"));
        let bad = ArcEntry { path: "ok".into(), is_dir: false, size: 0, mtime: 0, link: Some("/etc".into()) };
        assert!(check_safe(&[bad]).is_err());
        let d = tmp("unsafe");
        fs::write(d.join("f"), "x").unwrap();
        let _ = Command::new("tar").arg("-cf").arg(d.join("a.tar")).arg("-C").arg(&d).arg("f").status().unwrap();
        let err = extract_archive(&d.join("a.tar"), &d.join("o"), &["../x".to_string()]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        let _ = fs::remove_dir_all(d);
    }

    fn have_7z() -> bool {
        sevenz_run(None, &[]).is_ok()
    }

    #[test]
    fn classifies_every_supported_suffix() {
        for (n, k, len) in [
            ("a.tar.gz", Kind::Tar, 7),
            ("A.TGZ", Kind::Tar, 4),
            ("a.tar.zst", Kind::TarZst, 8),
            ("a.tzst", Kind::TarZst, 5),
            ("a.zip", Kind::Zip, 4),
            ("a.jar", Kind::Zip, 4),
            ("a.7z", Kind::SevenZ, 3),
            ("a.rar", Kind::SevenZ, 4),
            ("a.iso", Kind::SevenZ, 4),
            ("a.deb", Kind::SevenZ, 4),
            ("a.gz", Kind::Single("gzip", ".gz"), 3),
            ("a.zst", Kind::Single("zstd", ".zst"), 4),
        ] {
            assert_eq!(classify(n), Some((k, len)), "{n}");
        }
        assert!(classify("a.txt").is_none() && !is_archive_name("zip") && is_archive_name("x.7Z"));
        assert_eq!(archive_suffix_len("paket.tar.bz2"), Some(8));
        assert_eq!(single_stem(Path::new("/x/log.txt.gz")), "log.txt");
        assert_eq!(single_stem(Path::new("/x/.gz")), "data");
    }

    #[test]
    fn parses_7z_listing() {
        let text = "7-Zip 24.08\n\nListing archive: a.7z\n\n--\nPath = a.7z\nType = 7z\n\n----------\nPath = dir\nFolder = +\nSize = 0\nModified = 2026-12-29 12:30:15.123456789\nAttributes = D drwxr-xr-x\n\nPath = dir/f g.txt\nFolder = -\nSize = 42\nModified = 2026-12-29 12:30:15\nAttributes = A -rw-r--r--\n\nPath = ln\nFolder = -\nSize = 4\nAttributes = A lrwxrwxrwx\n\nPath = win\\sub.txt\nFolder = -\nSize = 1\nAttributes = A\n";
        let e = parse_7z_list(text);
        assert_eq!(e.len(), 4);
        assert!(e[0].is_dir && e[0].path == "dir" && e[0].mtime > 0);
        assert_eq!((e[1].path.as_str(), e[1].size, e[1].is_dir), ("dir/f g.txt", 42, false));
        assert_eq!(e[2].link.as_deref(), Some(ZIP_SYMLINK));
        assert_eq!(e[3].path, "win/sub.txt");
        assert!(parse_7z_list("tidak ada daftar").is_empty());
    }

    #[test]
    fn creates_lists_and_extracts_7z() {
        if !have_7z() {
            return;
        }
        let d = tmp("sevenz");
        fs::create_dir_all(d.join("src/inner")).unwrap();
        fs::write(d.join("src/top [1].txt"), "atas").unwrap();
        fs::write(d.join("src/inner/deep.txt"), "dalam").unwrap();
        let a = crate::filesystem::create_archive(&[d.join("src")], &d, "p.7z").unwrap();
        let all = list_archive(&a).unwrap();
        assert!(all.iter().any(|e| e.path == "src/inner/deep.txt" && e.size == 5), "{all:?}");
        assert!(all.iter().any(|e| e.path == "src/inner" && e.is_dir));
        extract_archive(&a, &d.join("all"), &[]).unwrap();
        assert_eq!(fs::read_to_string(d.join("all/src/top [1].txt")).unwrap(), "atas");
        // satu folder dan satu berkas bernama aneh
        extract_archive(&a, &d.join("one"), &["src/inner".into()]).unwrap();
        assert!(d.join("one/src/inner/deep.txt").exists() && !d.join("one/src/top [1].txt").exists());
        extract_archive(&a, &d.join("two"), &["src/top [1].txt".into()]).unwrap();
        assert!(d.join("two/src/top [1].txt").exists());
        let p = extract_member_temp(&a, "src/inner/deep.txt").unwrap();
        assert_eq!(fs::read_to_string(p).unwrap(), "dalam");
        // tujuan berisi ditolak, arsip rusak adalah galat
        assert_eq!(extract_archive(&a, &d.join("all"), &[]).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        fs::write(d.join("rusak.7z"), "bukan arsip sama sekali").unwrap();
        assert!(list_archive(&d.join("rusak.7z")).is_err());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn symlink_in_7z_is_stored_as_link_and_refused() {
        if !have_7z() {
            return;
        }
        let d = tmp("sevenzsym");
        fs::write(d.join("f"), "x").unwrap();
        std::os::unix::fs::symlink("/etc", d.join("ln")).unwrap();
        let a = crate::filesystem::create_archive(&[d.join("f"), d.join("ln")], &d, "s.7z").unwrap();
        let all = list_archive(&a).unwrap();
        // /etc tidak ikut terarsip, hanya tautannya
        assert!(all.len() <= 2 && all.iter().any(|e| e.path == "ln" && e.link.is_some()), "{all:?}");
        assert_eq!(extract_archive(&a, &d.join("o"), &[]).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn creates_lists_and_extracts_tar_zst() {
        if !have("zstd") || !have("tar") {
            return;
        }
        let d = tmp("zst");
        fs::create_dir_all(d.join("src/inner")).unwrap();
        fs::write(d.join("src/inner/deep.txt"), "dalam").unwrap();
        let a = crate::filesystem::create_archive(&[d.join("src")], &d, "p.tar.zst").unwrap();
        let all = list_archive(&a).unwrap();
        assert!(all.iter().any(|e| e.path == "src/inner/deep.txt"), "{all:?}");
        extract_archive(&a, &d.join("o"), &[]).unwrap();
        assert_eq!(fs::read_to_string(d.join("o/src/inner/deep.txt")).unwrap(), "dalam");
        extract_archive(&a, &d.join("p"), &["src/inner".into()]).unwrap();
        assert!(d.join("p/src/inner/deep.txt").exists());
        let m = extract_member_temp(&a, "src/inner/deep.txt").unwrap();
        assert_eq!(fs::read_to_string(m).unwrap(), "dalam");
        // arsip zstd rusak adalah galat, dan nama .tzst juga dikenali
        fs::write(d.join("rusak.tar.zst"), "bukan zstd").unwrap();
        assert!(list_archive(&d.join("rusak.tar.zst")).is_err());
        assert!(crate::filesystem::create_archive(&[d.join("src")], &d, "q.tzst").unwrap().exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn single_compressed_file_is_a_one_file_archive() {
        if !have("gzip") || !have("xz") {
            return;
        }
        let d = tmp("single");
        fs::write(d.join("log.txt"), "baris").unwrap();
        assert!(Command::new("gzip").arg("-k").arg(d.join("log.txt")).status().unwrap().success());
        assert!(Command::new("xz").arg("-k").arg(d.join("log.txt")).status().unwrap().success());
        fs::remove_file(d.join("log.txt")).unwrap();
        for f in ["log.txt.gz", "log.txt.xz"] {
            let a = d.join(f);
            let all = list_archive(&a).unwrap();
            assert_eq!(all.len(), 1);
            assert_eq!(all[0].path, "log.txt");
            let o = d.join(format!("o-{f}"));
            extract_archive(&a, &o, &[]).unwrap();
            assert_eq!(fs::read_to_string(o.join("log.txt")).unwrap(), "baris");
            let t = extract_member_temp(&a, "log.txt").unwrap();
            assert_eq!(fs::read_to_string(t).unwrap(), "baris");
            assert!(extract_archive(&a, &d.join(format!("x-{f}")), &["lain.txt".into()]).is_err());
        }
        fs::write(d.join("rusak.gz"), "bukan gzip").unwrap();
        assert!(extract_archive(&d.join("rusak.gz"), &d.join("r"), &[]).is_err());
        let _ = fs::remove_dir_all(d);
    }
}
