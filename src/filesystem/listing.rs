use std::fs;
use std::io;
use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry { pub name: String, pub is_dir: bool, pub size: u64 }

pub fn list_dir(dir: &Path, hidden: bool) -> io::Result<Vec<Entry>> {
    let mut entries=Vec::new();
    for item in fs::read_dir(dir)? {
        let item=item?;
        let name=item.file_name().to_string_lossy().into_owned();
        if !hidden && name.starts_with('.') { continue; }
        let metadata=fs::symlink_metadata(item.path())?;
        entries.push(Entry { name, is_dir: metadata.file_type().is_dir(), size: metadata.len() });
    }
    entries.sort_by(|a,b| b.is_dir.cmp(&a.is_dir)
        .then_with(||a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        .then_with(||a.name.cmp(&b.name)));
    Ok(entries)
}

