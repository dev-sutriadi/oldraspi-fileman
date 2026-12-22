//! Lightweight TAR creation using the system tar implementation (BusyBox or GNU tar).
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Create an uncompressed .tar archive from entries in one directory.
/// Paths are passed as separate argv values; no shell is involved.
pub fn create_tar(entries: &[PathBuf], directory: &Path, name: &str) -> io::Result<PathBuf> {
    create_archive_with(entries, directory, name, false)
}

/// Create a .tar or gzip-compressed .tar.gz archive, selected by filename suffix.
pub fn create_archive(entries: &[PathBuf], directory: &Path, name: &str) -> io::Result<PathBuf> {
    let lower = name.to_ascii_lowercase();
    create_archive_with(entries, directory, name, lower.ends_with(".tar.gz") || lower.ends_with(".tgz"))
}

fn create_archive_with(entries: &[PathBuf], directory: &Path, name: &str, compressed: bool) -> io::Result<PathBuf> {
    if entries.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no entries selected"));
    }
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid archive name"));
    }

    let directory = std::fs::canonicalize(directory)?;
    let mut archive_name = name.to_string();
    let lower = archive_name.to_ascii_lowercase();
    if compressed {
        if !lower.ends_with(".tar.gz") && !lower.ends_with(".tgz") { archive_name.push_str(".tar.gz"); }
    } else if !lower.ends_with(".tar") { archive_name.push_str(".tar"); }
    let output = directory.join(&archive_name);
    if output.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "archive already exists"));
    }

    let mut names = Vec::with_capacity(entries.len());
    for entry in entries {
        let parent = entry.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "entry has no parent"))?;
        if std::fs::canonicalize(parent)? != directory {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "all entries must be in the current directory"));
        }
        let file_name = entry.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "entry has no filename"))?;
        if file_name == archive_name.as_str() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "archive cannot include itself"));
        }
        names.push(file_name);
    }

    let mut command = Command::new("tar");
    if compressed { command.arg("-czf"); } else { command.arg("-cf"); }
    let status = command
        .arg(&output)
        .arg("-C")
        .arg(&directory)
        .arg("--")
        .args(&names)
        .status()?;

    if !status.success() {
        let _ = std::fs::remove_file(&output);
        return Err(io::Error::other(format!("tar exited with status {status}")));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let p = std::env::temp_dir().join(format!("rfm-tar-{}-{n}", std::process::id()));
            std::fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn creates_tar_with_selected_files_and_directories() {
        let t = Temp::new();
        std::fs::write(t.0.join("hello.txt"), b"hello").unwrap();
        std::fs::create_dir(t.0.join("folder")).unwrap();
        std::fs::write(t.0.join("folder/data.bin"), b"data").unwrap();
        let archive = create_tar(&[t.0.join("hello.txt"), t.0.join("folder")], &t.0, "backup").unwrap();
        let listing = Command::new("tar").arg("-tf").arg(archive).output().unwrap();
        assert!(listing.status.success());
        let text = String::from_utf8_lossy(&listing.stdout);
        assert!(text.contains("hello.txt"));
        assert!(text.contains("folder/data.bin"));
    }

    #[test]
    fn creates_gzip_compressed_tar_archive() {
        let t = Temp::new();
        std::fs::write(t.0.join("hello.txt"), b"hello").unwrap();
        let archive = create_archive(&[t.0.join("hello.txt")], &t.0, "backup.tar.gz").unwrap();
        let listing = Command::new("tar").arg("-tzf").arg(archive).output().unwrap();
        assert!(listing.status.success());
        assert!(String::from_utf8_lossy(&listing.stdout).contains("hello.txt"));
    }

    #[test]
    fn refuses_to_overwrite_existing_archive() {
        let t = Temp::new();
        std::fs::write(t.0.join("existing.tar"), b"keep").unwrap();
        let err = create_tar(&[t.0.join("existing.tar")], &t.0, "existing.tar").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(t.0.join("existing.tar")).unwrap(), b"keep");
    }
}
