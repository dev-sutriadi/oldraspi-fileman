//! Operasi berkas: daftar, salin, pindah, tempat sampah (spesifikasi freedesktop), buka.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

pub fn list_dir(dir: &Path, hidden: bool) -> io::Result<Vec<Entry>> {
    let mut v = Vec::new();
    for e in fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if !hidden && name.starts_with('.') {
            continue;
        }
        let md = fs::metadata(e.path()).or_else(|_| e.metadata());
        let (is_dir, size) = md.map(|m| (m.is_dir(), m.len())).unwrap_or((false, 0));
        v.push(Entry { name, is_dir, size });
    }
    v.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(v)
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
    // Waktu UTC tanpa dependensi (algoritma tanggal sipil Howard Hinnant).
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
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
