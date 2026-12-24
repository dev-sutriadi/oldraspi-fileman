//! Membaca isi arsip TAR (tar, tar.gz, tgz, tar.bz2, tar.xz) lewat perintah sistem `tar`
//! (BusyBox atau GNU) supaya arsip bisa dijelajahi seperti folder dan diekstrak. Tanpa pustaka tambahan.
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

pub fn is_archive_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    [".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz"].iter().any(|e| l.ends_with(e))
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
    // hari sejak 1970-01-01 (algoritma days_from_civil)
    let (y, m, day) = (if d[1] <= 2 { d[0] - 1 } else { d[0] }, d[1], d[2]);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * 86_400 + t[0] * 3600 + t[1] * 60 + t.get(2).copied().unwrap_or(0)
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
    let mut child = Command::new("tar")
        .arg("-tvf")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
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
        return Err(io::Error::other("arsip terlalu besar untuk dijelajahi"));
    }
    let output = child.wait_with_output()?;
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
        let link_bad = e.link.as_deref().map(|t| !safe_member(t)).unwrap_or(false);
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
    let output = Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-o")
        .arg("-C")
        .arg(dest)
        .arg("--")
        .args(members)
        .stdin(Stdio::null())
        .output()?;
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
        assert!(!is_archive_name("a.zip") && !is_archive_name("targz") && !is_archive_name("notes.txt"));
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
}
