//! Operasi berkas: daftar, salin, pindah, tempat sampah (spesifikasi freedesktop), buka.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Entry {
    pub name: String,
    /// Nama huruf kecil, untuk pengurutan tanpa alokasi di pembanding.
    pub lname: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
}

/// Isi folder, belum diurutkan (pengurutan dilakukan pemanggil).
pub fn list_dir(dir: &Path, hidden: bool) -> io::Result<Vec<Entry>> {
    let mut v = Vec::new();
    for e in fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if !hidden && name.starts_with('.') {
            continue;
        }
        let md = fs::metadata(e.path()).or_else(|_| e.metadata());
        let (is_dir, size, mtime) = md
            .map(|m| (m.is_dir(), m.len(), mtime_of(&m)))
            .unwrap_or((false, 0, 0));
        v.push(Entry { lname: name.to_lowercase(), name, is_dir, size, mtime });
    }
    Ok(v)
}

fn mtime_of(m: &fs::Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;
    m.mtime()
}

/// Nama subfolder (diurutkan) untuk pohon folder.
pub fn subdirs(dir: &Path, hidden: bool) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| is_dir_entry(e))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| hidden || !n.starts_with('.'))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// Murah: berhenti di subfolder pertama.
pub fn has_subdirs(dir: &Path, hidden: bool) -> bool {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| is_dir_entry(&e) && (hidden || !e.file_name().to_string_lossy().starts_with('.')))
}

fn is_dir_entry(e: &fs::DirEntry) -> bool {
    match e.file_type() {
        Ok(t) if t.is_dir() => true,
        Ok(t) if t.is_symlink() => fs::metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false),
        _ => false,
    }
}

/// Ruang kosong (byte) pada filesystem yang memuat `p`.
pub fn free_bytes(p: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    Some(st.f_bavail as u64 * st.f_frsize as u64)
}

/// Waktu lokal "dd/mm/yyyy HH:MM".
pub fn fmt_time(t: i64) -> String {
    let tt = t as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&tt, &mut tm) };
    format!("{:02}/{:02}/{:04} {:02}:{:02}", tm.tm_mday, tm.tm_mon + 1, tm.tm_year + 1900, tm.tm_hour, tm.tm_min)
}

pub fn ext_of(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => &name[i + 1..],
        _ => "",
    }
}

/// Teks kolom "Type" ala Explorer.
pub fn type_label(e: &Entry) -> String {
    if e.is_dir {
        "File Folder".into()
    } else {
        match ext_of(&e.name) {
            "" => "File".into(),
            x => format!("{} File", x.to_uppercase()),
        }
    }
}

fn unique_dest(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let mut p = dir.join(name);
    let mut n = 1;
    while fs::symlink_metadata(&p).is_ok() {
        let mut s = name.to_os_string();
        s.push(format!(" ({n})"));
        p = dir.join(s);
        n += 1;
    }
    p
}

pub fn copy_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    let md = fs::symlink_metadata(src)?;
    if md.is_dir() {
        if dst.starts_with(src) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "tidak bisa menyalin folder ke dalam dirinya"));
        }
        fs::create_dir(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_recursive(&e.path(), &dst.join(e.file_name()))?;
        }
        let _ = fs::set_permissions(dst, md.permissions());
    } else if md.file_type().is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(src)?, dst)?;
    } else {
        fs::copy(src, dst)?;
    }
    Ok(())
}

pub fn remove_recursive(p: &Path) -> io::Result<()> {
    if fs::symlink_metadata(p)?.is_dir() {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    }
}

/// Tempel: salin atau pindahkan `src` ke dalam folder `dir`.
pub fn paste(src: &Path, dir: &Path, cut: bool) -> io::Result<()> {
    let name = src.file_name().ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let dst = unique_dest(dir, name);
    if cut {
        if dst.starts_with(src) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "tidak bisa memindah folder ke dalam dirinya"));
        }
        if fs::rename(src, &dst).is_ok() {
            return Ok(());
        }
        copy_recursive(src, &dst)?;
        remove_recursive(src)
    } else {
        copy_recursive(src, &dst)
    }
}

fn trash_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("Trash")
}

fn pct_encode(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::new();
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

fn now_iso() -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    iso(t)
}

/// Waktu UTC tanpa dependensi (algoritma tanggal sipil Howard Hinnant).
fn iso(t: i64) -> String {
    let (days, rem) = (t.div_euclid(86400), t.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn trash(p: &Path) -> io::Result<()> {
    let abs = fs::canonicalize(p.parent().unwrap_or(Path::new("/")))?.join(p.file_name().unwrap());
    let td = trash_dir();
    let (files, info) = (td.join("files"), td.join("info"));
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    let dst = unique_dest(&files, p.file_name().unwrap());
    let iname = dst.file_name().unwrap().to_string_lossy().into_owned();
    fs::write(
        info.join(format!("{iname}.trashinfo")),
        format!("[Trash Info]\nPath={}\nDeletionDate={}\n", pct_encode(&abs), now_iso()),
    )?;
    if fs::rename(&abs, &dst).is_err() {
        // lain filesystem: salin lalu hapus
        copy_recursive(&abs, &dst).and_then(|_| remove_recursive(&abs)).map_err(|e| {
            let _ = fs::remove_file(info.join(format!("{iname}.trashinfo")));
            e
        })?;
    }
    Ok(())
}

fn is_supported_image(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
        Some("jpg" | "jpeg" | "png" | "bmp" | "gif")
    )
}

pub fn open(p: &Path) -> io::Result<()> {
    let image = is_supported_image(p);
    let preferred = if image {
        std::env::var("RFM_IMAGE_VIEWER").unwrap_or_else(|_| "rpv".into())
    } else {
        std::env::var("RFM_OPENER").unwrap_or_else(|_| "xdg-open".into())
    };

    let mut command = Command::new(&preferred);
    command.arg(p).stdin(Stdio::null()).stdout(Stdio::null());
    if !image {
        command.stderr(Stdio::null());
    }

    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) if image && error.kind() == io::ErrorKind::NotFound => {
            // RPV belum terpasang: gunakan desktop opener sebagai fallback.
            let opener = std::env::var("RFM_OPENER").unwrap_or_else(|_| "xdg-open".into());
            Command::new(opener)
                .arg(p)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?
        }
        Err(error) => return Err(error),
    };

    // Tunggu di thread agar proses anak tidak menjadi zombie.
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(())
}

/// Kolom ukuran gaya Explorer: selalu dalam KB (pembulatan ke atas).
pub fn human_kb(n: u64) -> String {
    format!("{} KB", n.div_ceil(1024).max(1))
}

pub fn human(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1 << 20 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else if n < 1 << 30 {
        format!("{:.1} MB", n as f64 / 1048576.0)
    } else {
        format!("{:.1} GB", n as f64 / 1073741824.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rfm-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn iso_dates() {
        assert_eq!(iso(0), "1970-01-01T00:00:00");
        assert_eq!(iso(1_700_000_000), "2023-11-14T22:13:20");
    }

    #[test]
    fn percent_encoding() {
        assert_eq!(pct_encode(Path::new("/a b/é")), "/a%20b/%C3%A9");
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human(10), "10 B");
        assert_eq!(human(2048), "2.0 KB");
        assert_eq!(human(3 << 20), "3.0 MB");
    }

    #[test]
    fn extension_and_type() {
        assert_eq!(ext_of("a.tar.gz"), "gz");
        assert_eq!(ext_of(".bashrc"), "");
        assert_eq!(ext_of("README"), "");
        let e = Entry { name: "x.png".into(), lname: "x.png".into(), is_dir: false, size: 1, mtime: 0 };
        assert_eq!(type_label(&e), "PNG File");
    }

    #[test]
    fn paste_copy_and_unique_name() {
        let d = tmp("paste");
        fs::create_dir(d.join("sub")).unwrap();
        fs::write(d.join("a.txt"), "hai").unwrap();
        paste(&d.join("a.txt"), &d, false).unwrap();
        paste(&d.join("a.txt"), &d, false).unwrap();
        assert_eq!(fs::read_to_string(d.join("a.txt (1)")).unwrap(), "hai");
        assert!(d.join("a.txt (2)").exists());
        paste(&d.join("a.txt"), &d.join("sub"), true).unwrap();
        assert!(!d.join("a.txt").exists());
        assert!(d.join("sub/a.txt").exists());
        assert!(paste(&d.join("sub"), &d.join("sub"), true).is_err());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn trash_writes_info_and_moves() {
        let d = tmp("trash");
        std::env::set_var("XDG_DATA_HOME", d.join("data"));
        fs::write(d.join("b b.txt"), "x").unwrap();
        trash(&d.join("b b.txt")).unwrap();
        assert!(!d.join("b b.txt").exists());
        assert!(d.join("data/Trash/files/b b.txt").exists());
        let info = fs::read_to_string(d.join("data/Trash/info/b b.txt.trashinfo")).unwrap();
        assert!(info.starts_with("[Trash Info]\nPath=") && info.contains("b%20b.txt"));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn tree_helpers() {
        let d = tmp("tree");
        fs::create_dir_all(d.join("B/inner")).unwrap();
        fs::create_dir(d.join("a")).unwrap();
        fs::create_dir(d.join(".hid")).unwrap();
        fs::write(d.join("f"), "").unwrap();
        assert_eq!(subdirs(&d, false), vec!["a", "B"]);
        assert_eq!(subdirs(&d, true).len(), 3);
        assert!(has_subdirs(&d, false));
        assert!(!has_subdirs(&d.join("a"), false));
        let l = list_dir(&d, false).unwrap();
        assert_eq!(l.len(), 3);
        let _ = fs::remove_dir_all(d);
    }
}
