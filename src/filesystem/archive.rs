//! Lightweight TAR creation using the system tar implementation (BusyBox or GNU tar).
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fmt {
    Tar,
    Gz,
    Bz2,
    Xz,
    Zip,
}

fn format_of(name: &str) -> (Fmt, &'static str) {
    let l = name.to_ascii_lowercase();
    let has = |e: &str| l.ends_with(e);
    if has(".tar.gz") || has(".tgz") {
        (Fmt::Gz, "")
    } else if has(".tar.bz2") || has(".tbz2") {
        (Fmt::Bz2, "")
    } else if has(".tar.xz") || has(".txz") {
        (Fmt::Xz, "")
    } else if has(".zip") {
        (Fmt::Zip, "")
    } else if has(".tar") {
        (Fmt::Tar, "")
    } else {
        (Fmt::Tar, ".tar")
    }
}

/// Create an archive whose format is chosen by the filename suffix:
/// .tar, .tar.gz/.tgz, .tar.bz2/.tbz2, .tar.xz/.txz (system `tar`) or .zip (system `zip`).
/// A name without a known suffix becomes a plain .tar.
pub fn create_archive(entries: &[PathBuf], directory: &Path, name: &str) -> io::Result<PathBuf> {
    let (fmt, suffix) = format_of(name);
    create_archive_with(entries, directory, &format!("{name}{suffix}"), fmt)
}

fn create_archive_with(entries: &[PathBuf], directory: &Path, name: &str, fmt: Fmt) -> io::Result<PathBuf> {
    if entries.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no entries selected"));
    }
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') || name.starts_with('-') {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid archive name"));
    }

    let directory = std::fs::canonicalize(directory)?;
    let archive_name = name.to_string();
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

    let mut command;
    if fmt == Fmt::Zip {
        // zip tidak punya -C: jalankan di folder sumber. -y menyimpan symlink sebagai symlink (tidak diikuti).
        command = Command::new("zip");
        command.current_dir(&directory).arg("-q").arg("-r").arg("-y").arg(&archive_name).arg("--").args(&names);
    } else {
        command = Command::new("tar");
        command.arg(match fmt {
            Fmt::Gz => "-czf",
            Fmt::Bz2 => "-cjf",
            Fmt::Xz => "-cJf",
            _ => "-cf",
        });
        command.arg(&output).arg("-C").arg(&directory).arg("--").args(&names);
    }
    let result = command.stdin(std::process::Stdio::null()).output();
    let out = match result {
        Ok(o) => o,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(io::Error::other(if fmt == Fmt::Zip { "perintah zip tidak terpasang (apk add zip)" } else { "perintah tar tidak ditemukan" }));
        }
        Err(e) => return Err(e),
    };
    if !out.status.success() {
        let _ = std::fs::remove_file(&output);
        let msg = String::from_utf8_lossy(&out.stderr);
        return Err(io::Error::other(format!("{} gagal: {}", if fmt == Fmt::Zip { "zip" } else { "tar" }, msg.lines().next().unwrap_or("status galat"))));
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
    fn picks_format_from_suffix() {
        assert_eq!(format_of("a.tar.gz").0, Fmt::Gz);
        assert_eq!(format_of("A.TGZ").0, Fmt::Gz);
        assert_eq!(format_of("a.tar.bz2").0, Fmt::Bz2);
        assert_eq!(format_of("a.tar.xz").0, Fmt::Xz);
        assert_eq!(format_of("a.ZIP").0, Fmt::Zip);
        assert_eq!(format_of("a.tar"), (Fmt::Tar, ""));
        assert_eq!(format_of("polos"), (Fmt::Tar, ".tar"));
    }

    #[test]
    fn creates_tar_with_selected_files_and_directories() {
        let t = Temp::new();
        std::fs::write(t.0.join("hello.txt"), b"hello").unwrap();
        std::fs::create_dir(t.0.join("folder")).unwrap();
        std::fs::write(t.0.join("folder/data.bin"), b"data").unwrap();
        let archive = create_archive(&[t.0.join("hello.txt"), t.0.join("folder")], &t.0, "backup").unwrap();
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
        let err = create_archive(&[t.0.join("existing.tar")], &t.0, "existing.tar").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(t.0.join("existing.tar")).unwrap(), b"keep");
    }
}
