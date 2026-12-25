//! Informasi untuk tampilan: pohon folder, ruang kosong, waktu lokal, jenis berkas.
use super::Entry;
use std::fs;
use std::path::Path;

/// Nama subfolder (diurutkan) untuk pohon folder. Symlink ke folder dihitung sebagai folder.
pub fn subdirs(dir: &Path, hidden: bool) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(is_dir_entry)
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
        crate::text::t("type.folder")
    } else {
        match ext_of(&e.name) {
            "" => crate::text::t("type.file_plain"),
            x if super::is_archive_name(&e.name) => crate::text::tf("type.archive", &[&x.to_uppercase()]),
            x => crate::text::tf("type.file", &[&x.to_uppercase()]),
        }
    }
}

/// Kolom ukuran gaya Explorer: selalu dalam KB (dibulatkan ke atas).
pub fn human_kb(n: u64) -> String {
    format!("{} KB", n.div_ceil(1024).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rfm-info-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn extension_and_type() {
        assert_eq!(ext_of("a.tar.gz"), "gz");
        assert_eq!(ext_of(".bashrc"), "");
        assert_eq!(ext_of("README"), "");
        let e = Entry { name: "x.png".into(), lname: "x.png".into(), is_dir: false, size: 1, mtime: 0, link: false };
        assert_eq!(type_label(&e), crate::text::tf("type.file", &["PNG"]));
        let d = Entry { name: "d".into(), lname: "d".into(), is_dir: true, size: 0, mtime: 0, link: false };
        assert_eq!(type_label(&d), crate::text::t("type.folder"));
        let z = Entry { name: "a.zip".into(), lname: "a.zip".into(), is_dir: false, size: 1, mtime: 0, link: false };
        assert_eq!(type_label(&z), crate::text::tf("type.archive", &["ZIP"]));
        let t = Entry { name: "a.tar.gz".into(), lname: "a.tar.gz".into(), is_dir: false, size: 1, mtime: 0, link: false };
        assert_eq!(type_label(&t), crate::text::tf("type.archive", &["GZ"]));
    }

    #[test]
    fn kb_column_rounds_up() {
        assert_eq!(human_kb(0), "1 KB");
        assert_eq!(human_kb(1024), "1 KB");
        assert_eq!(human_kb(1025), "2 KB");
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
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn free_space_and_time_format() {
        assert!(free_bytes(Path::new("/")).is_some());
        let s = fmt_time(0);
        assert_eq!(s.len(), 16);
        assert_eq!(&s[2..3], "/");
    }
}
