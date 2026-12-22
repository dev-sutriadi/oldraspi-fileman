use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn exists(path:&Path)->bool { fs::symlink_metadata(path).is_ok() }

// Canonicalize the parent, not the final path component: the final component
// may itself be a symlink and must remain the object being moved or copied.
pub(super) fn absolute_entry(path:&Path)->io::Result<PathBuf> {
    let parent=path.parent().unwrap_or(Path::new("."));
    let name=path.file_name().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"path has no filename"))?;
    Ok(fs::canonicalize(parent)?.join(name))
}

pub(super) fn unique_dest(dir:&Path,name:&std::ffi::OsStr)->PathBuf {
    let original=dir.join(name);
    if !exists(&original) { return original; }
    let path=Path::new(name);
    let stem=path.file_stem().unwrap_or(name);
    let ext=path.extension();
    for n in 1u64.. {
        let mut candidate=stem.to_os_string();
        candidate.push(format!(" ({n})"));
        if let Some(ext)=ext { candidate.push("."); candidate.push(ext); }
        let candidate=dir.join(candidate);
        if !exists(&candidate) { return candidate; }
    }
    unreachable!()
}

pub(super) fn destination_inside_source(source:&Path,destination:&Path)->io::Result<bool> {
    let source=fs::canonicalize(source)?;
    let parent=fs::canonicalize(destination.parent().unwrap_or(Path::new(".")))?;
    let name=destination.file_name().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"invalid destination"))?;
    Ok(parent.join(name).starts_with(source))
}

