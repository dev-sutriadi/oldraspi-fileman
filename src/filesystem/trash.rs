use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use super::operations::{copy_recursive, remove_recursive};
use super::paths::{absolute_entry, unique_dest};

pub(super) fn trash_dir()->PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(||std::env::var_os("HOME").map(|h|PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(||PathBuf::from("/tmp")).join("Trash")
}
fn pct_encode(path:&Path)->String {
    use std::os::unix::ffi::OsStrExt;
    let mut out=String::new();
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric()||b"/-_.~".contains(&b) { out.push(b as char); }
        else { out.push_str(&format!("%{b:02X}")); }
    }
    out
}
fn now_iso()->String {
    let t=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_secs() as i64).unwrap_or(0);
    let (days,rem)=(t.div_euclid(86400),t.rem_euclid(86400));
    let z=days+719468; let era=z.div_euclid(146097); let doe=z.rem_euclid(146097);
    let yoe=(doe-doe/1460+doe/36524-doe/146096)/365;
    let doy=doe-(365*yoe+yoe/4-yoe/100); let mp=(5*doy+2)/153;
    let day=doy-(153*mp+2)/5+1; let month=if mp<10{mp+3}else{mp-9};
    let year=yoe+era*400+(month<=2) as i64;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",rem/3600,rem%3600/60,rem%60)
}

pub fn trash(path:&Path)->io::Result<()> {
    let absolute=absolute_entry(path)?;
    let name=absolute.file_name().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"cannot trash filesystem root"))?;
    let root=trash_dir(); let files=root.join("files"); let info=root.join("info");
    fs::create_dir_all(&files)?; fs::create_dir_all(&info)?;
    let destination=unique_dest(&files,name);
    let trash_name=destination.file_name().unwrap().to_string_lossy();
    let info_path=info.join(format!("{trash_name}.trashinfo"));
    let temp_info=info.join(format!(".{trash_name}.{}.tmp",std::process::id()));
    fs::write(&temp_info,format!("[Trash Info]\nPath={}\nDeletionDate={}\n",pct_encode(&absolute),now_iso()))?;
    let moved=match fs::rename(&absolute,&destination) {
        Ok(())=>Ok(()),
        Err(e) if e.raw_os_error()==Some(18)=>copy_recursive(&absolute,&destination).and_then(|_|remove_recursive(&absolute).map_err(|e|{let _=remove_recursive(&destination);e})),
        Err(e)=>Err(e),
    };
    if let Err(e)=moved { let _=fs::remove_file(&temp_info); return Err(e); }
    if let Err(e)=fs::rename(&temp_info,&info_path) {
        // Keep the payload safe if metadata publication fails; attempt to restore it.
        let _=fs::rename(&destination,&absolute);
        let _=fs::remove_file(&temp_info); return Err(e);
    }
    Ok(())
}


/// Folder berkas di Trash (`~/.local/share/Trash/files`), spesifikasi freedesktop.
pub fn trash_files_dir() -> PathBuf { trash_dir().join("files") }

/// Pastikan folder Trash ada supaya bisa dibuka walau belum ada yang dihapus.
pub fn ensure_trash_dirs() -> io::Result<()> {
    let root = trash_dir();
    fs::create_dir_all(root.join("files"))?;
    fs::create_dir_all(root.join("info"))
}

fn pct_decode(s: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    PathBuf::from(std::ffi::OsString::from_vec(out))
}

fn info_path(root: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let mut n = name.to_os_string();
    n.push(".trashinfo");
    root.join("info").join(n)
}

fn origin_in(root: &Path, name: &std::ffi::OsStr) -> Option<PathBuf> {
    let text = fs::read_to_string(info_path(root, name)).ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("Path="))?;
    Some(pct_decode(line.trim()))
}

/// Lokasi asal berkas yang ada di Trash (dari berkas .trashinfo).
pub fn trash_origin(item: &Path) -> Option<PathBuf> {
    origin_in(&trash_dir(), item.file_name()?)
}

fn restore_in(root: &Path, item: &Path) -> io::Result<PathBuf> {
    let name = item.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "bukan item Trash"))?;
    if item.parent() != Some(root.join("files").as_path()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "bukan item Trash"));
    }
    let origin = origin_in(root, name).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "lokasi asal tidak diketahui (.trashinfo hilang)"))?;
    if !origin.is_absolute() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "lokasi asal tidak valid"));
    }
    let parent = origin.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "lokasi asal tidak valid"))?;
    fs::create_dir_all(parent)?;
    let dest = unique_dest(parent, origin.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "lokasi asal tidak valid"))?);
    match fs::rename(item, &dest) {
        Ok(()) => {}
        Err(e) if e.raw_os_error() == Some(18) => {
            copy_recursive(item, &dest)?;
            remove_recursive(item)?;
        }
        Err(e) => return Err(e),
    }
    let _ = fs::remove_file(info_path(root, name));
    Ok(dest)
}

/// Kembalikan item Trash ke lokasi asalnya (nama dibuat unik bila sudah dipakai).
pub fn restore_from_trash(item: &Path) -> io::Result<PathBuf> {
    restore_in(&trash_dir(), item)
}

fn purge_in(root: &Path, item: &Path) -> io::Result<()> {
    let name = item.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "bukan item Trash"))?;
    if item.parent() != Some(root.join("files").as_path()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "bukan item Trash"));
    }
    remove_recursive(item)?;
    let _ = fs::remove_file(info_path(root, name));
    Ok(())
}

/// Hapus permanen satu item Trash beserta metadatanya.
pub fn purge_from_trash(item: &Path) -> io::Result<()> {
    purge_in(&trash_dir(), item)
}

fn empty_in(root: &Path) -> io::Result<usize> {
    let mut n = 0;
    if let Ok(rd) = fs::read_dir(root.join("files")) {
        for e in rd.flatten() {
            remove_recursive(&e.path())?;
            n += 1;
        }
    }
    if let Ok(rd) = fs::read_dir(root.join("info")) {
        for e in rd.flatten() {
            let _ = remove_recursive(&e.path());
        }
    }
    Ok(n)
}

/// Kosongkan Trash. Mengembalikan jumlah item yang dihapus.
pub fn empty_trash() -> io::Result<usize> {
    empty_in(&trash_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rfm-trash-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("files")).unwrap();
        fs::create_dir_all(d.join("info")).unwrap();
        d
    }

    #[test]
    fn decodes_percent_paths() {
        assert_eq!(pct_decode("/a%20b/%C3%A9"), PathBuf::from("/a b/é"));
        assert_eq!(pct_decode("/100%"), PathBuf::from("/100%"));
        assert_eq!(pct_decode("/x%2"), PathBuf::from("/x%2"));
        assert_eq!(pct_decode(&pct_encode(Path::new("/tmp/a b/ü.txt"))), PathBuf::from("/tmp/a b/ü.txt"));
    }

    #[test]
    fn restore_returns_item_to_origin_without_overwriting() {
        let root = tmp("restore");
        let home = root.join("home/dir");
        fs::write(root.join("files/note.txt"), "isi").unwrap();
        fs::write(
            root.join("info/note.txt.trashinfo"),
            format!("[Trash Info]\nPath={}\nDeletionDate=2026-12-24T01:00:00\n", pct_encode(&home.join("note.txt"))),
        )
        .unwrap();
        let back = restore_in(&root, &root.join("files/note.txt")).unwrap();
        assert_eq!(back, home.join("note.txt"));
        assert_eq!(fs::read_to_string(&back).unwrap(), "isi");
        assert!(!root.join("info/note.txt.trashinfo").exists());
        // restore kedua dengan nama yang sudah dipakai: tidak menimpa
        fs::write(root.join("files/note.txt"), "baru").unwrap();
        fs::write(
            root.join("info/note.txt.trashinfo"),
            format!("[Trash Info]\nPath={}\n", pct_encode(&home.join("note.txt"))),
        )
        .unwrap();
        let second = restore_in(&root, &root.join("files/note.txt")).unwrap();
        assert_eq!(second, home.join("note (1).txt"));
        assert_eq!(fs::read_to_string(home.join("note.txt")).unwrap(), "isi");
        // item tanpa .trashinfo tidak bisa dipulihkan
        fs::write(root.join("files/orphan"), "x").unwrap();
        assert_eq!(restore_in(&root, &root.join("files/orphan")).unwrap_err().kind(), io::ErrorKind::NotFound);
        // jalur di luar files/ ditolak
        assert!(restore_in(&root, &home.join("note.txt")).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn purge_and_empty_remove_payload_and_info() {
        let root = tmp("empty");
        for n in ["a", "b"] {
            fs::write(root.join("files").join(n), "x").unwrap();
            fs::write(root.join("info").join(format!("{n}.trashinfo")), "[Trash Info]\nPath=/x\n").unwrap();
        }
        fs::create_dir(root.join("files/d")).unwrap();
        fs::write(root.join("files/d/inner"), "x").unwrap();
        purge_in(&root, &root.join("files/a")).unwrap();
        assert!(!root.join("files/a").exists() && !root.join("info/a.trashinfo").exists());
        assert_eq!(empty_in(&root).unwrap(), 2);
        assert!(fs::read_dir(root.join("files")).unwrap().next().is_none());
        assert!(fs::read_dir(root.join("info")).unwrap().next().is_none());
        let _ = fs::remove_dir_all(root);
    }
}
