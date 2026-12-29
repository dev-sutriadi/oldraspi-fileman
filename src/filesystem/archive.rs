//! Pembuatan arsip dengan perintah sistem: tar (BusyBox atau GNU), zip, zstd, dan 7z.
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
    Zst,
    SevenZ,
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
    } else if has(".tar.zst") || has(".tzst") {
        (Fmt::Zst, "")
    } else if has(".7z") {
        (Fmt::SevenZ, "")
    } else if has(".zip") {
        (Fmt::Zip, "")
    } else if has(".tar") {
        (Fmt::Tar, "")
    } else {
        (Fmt::Tar, ".tar")
    }
}

/// Create an archive whose format is chosen by the filename suffix:
/// .tar, .tar.gz/.tgz, .tar.bz2/.tbz2, .tar.xz/.txz (system `tar`), .tar.zst/.tzst (`tar` + `zstd`),
/// .zip (system `zip`) or .7z (`7z`, package 7zip).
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

    if fmt == Fmt::Zst {
        return create_tar_zst(&output, &directory, &names);
    }
    if fmt == Fmt::SevenZ {
        // -snl menyimpan symlink sebagai symlink (tidak diikuti), seperti -y pada zip.
        let mut args: Vec<std::ffi::OsString> = vec!["a".into(), "-y".into(), "-bd".into(), "-snl".into(), "--".into(), archive_name.clone().into()];
        args.extend(names.iter().map(|n| (*n).to_os_string()));
        let out = super::archive_view::sevenz_run(Some(&directory), &args)?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&output);
            let text = String::from_utf8_lossy(&out.stdout);
            let msg = text.lines().chain(String::from_utf8_lossy(&out.stderr).lines().collect::<Vec<_>>()).find(|l| l.contains("ERROR") || l.contains("Unsupported")).unwrap_or("status galat").to_string();
            return Err(io::Error::other(format!("7z gagal: {msg}")));
        }
        return Ok(output);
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

/// tar dialirkan ke `zstd -c` yang menulis `output`; berkas dihapus bila gagal.
fn create_tar_zst(output: &Path, directory: &Path, names: &[&std::ffi::OsStr]) -> io::Result<PathBuf> {
    use std::process::Stdio;
    let missing = |what: &str, e: io::Error| {
        if e.kind() == io::ErrorKind::NotFound {
            io::Error::other(if what == "zstd" { "perintah zstd tidak terpasang (apk add zstd)".to_string() } else { "perintah tar tidak ditemukan".to_string() })
        } else {
            e
        }
    };
    let file = std::fs::File::create_new(output)?;
    let mut tar = Command::new("tar")
        .arg("-cf")
        .arg("-")
        .arg("-C")
        .arg(directory)
        .arg("--")
        .args(names)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| missing("tar", e))?;
    let zstd = Command::new("zstd")
        .arg("-q")
        .arg("-c")
        .stdin(tar.stdout.take().map_or_else(Stdio::null, Stdio::from))
        .stdout(file)
        .stderr(Stdio::piped())
        .output();
    let tar_out = tar.wait_with_output();
    let fail = |msg: String| {
        let _ = std::fs::remove_file(output);
        Err(io::Error::other(msg))
    };
    let zstd = match zstd {
        Ok(z) => z,
        Err(e) => {
            let _ = std::fs::remove_file(output);
            return Err(missing("zstd", e));
        }
    };
    let tar_out = tar_out?;
    if !tar_out.status.success() {
        return fail(format!("tar gagal: {}", String::from_utf8_lossy(&tar_out.stderr).lines().next().unwrap_or("status galat")));
    }
    if !zstd.status.success() {
        return fail(format!("zstd gagal: {}", String::from_utf8_lossy(&zstd.stderr).lines().next().unwrap_or("status galat")));
    }
    Ok(output.to_path_buf())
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
