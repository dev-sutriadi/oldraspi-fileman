use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Nama huruf kecil, supaya pengurutan tidak mengalokasi di dalam pembanding.
    pub lname: String,
    pub is_dir: bool,
    pub size: u64,
    /// Waktu ubah terakhir (detik sejak epoch).
    pub mtime: i64,
    /// Symlink. `is_dir`, `size`, dan `mtime` mengikuti tujuannya (symlink rusak dianggap berkas).
    pub link: bool,
}

pub fn list_dir(dir: &Path, hidden: bool) -> io::Result<Vec<Entry>> {
    let mut entries=Vec::new();
    for item in fs::read_dir(dir)? {
        let item=item?;
        let name=item.file_name().to_string_lossy().into_owned();
        if !hidden && name.starts_with('.') { continue; }
        let path=item.path();
        let lstat=fs::symlink_metadata(&path)?;
        let link=lstat.file_type().is_symlink();
        // symlink dilihat sebagai tujuannya; bila tujuan hilang, tetap berkas bertanda link
        let metadata=if link { fs::metadata(&path).unwrap_or(lstat) } else { lstat };
        entries.push(Entry { lname: name.to_lowercase(), name, is_dir: metadata.file_type().is_dir(), size: metadata.len(), mtime: metadata.mtime(), link });
    }
    entries.sort_by(|a,b| b.is_dir.cmp(&a.is_dir)
        .then_with(||a.lname.cmp(&b.lname))
        .then_with(||a.name.cmp(&b.name)));
    Ok(entries)
}
