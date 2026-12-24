use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handler {
    TextEditor,
    PictureViewer,
    PdfViewer,
    AudioPlayer,
    DesktopDefault,
}

/// Format suara yang dibuka `rplay`.
const AUDIO: [&str; 10] = ["mp3", "ogg", "oga", "opus", "wav", "flac", "m4a", "aac", "wma", "mid"];

fn handler_for(path: &Path) -> io::Result<Handler> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();

    let text_extensions = [
        "txt", "text", "md", "markdown", "rst", "log", "conf", "cfg", "ini", "toml",
        "yaml", "yml", "json", "jsonc", "xml", "html", "htm", "css", "scss", "sass",
        "less", "js", "mjs", "cjs", "jsx", "ts", "tsx", "vue", "svelte", "rs", "c",
        "h", "cc", "cpp", "cxx", "hpp", "hh", "hxx", "py", "pyw", "sh", "bash",
        "zsh", "fish", "php", "phtml", "sql", "go", "java", "kt", "kts", "lua",
        "rb", "pl", "pm", "perl", "swift", "scala", "sc", "cs", "fs", "fsx",
        "vb", "dart", "ex", "exs", "erl", "hrl", "hs", "lhs", "elm", "clj",
        "cljs", "cljc", "edn", "lisp", "lsp", "scm", "r", "jl", "vim",
        "el", "tex", "bib", "diff", "patch", "make", "mk", "cmake", "service",
        "desktop", "rules", "properties", "env", "gitignore", "gitattributes",
        "editorconfig", "dockerfile", "containerfile",
    ];
    if text_extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)) {
        return Ok(Handler::TextEditor);
    }

    // Supported by oldraspi-picture-viewer (JPEG, PNG, BMP and GIF).
    if ["jpg", "jpeg", "png", "bmp", "gif"].contains(&ext.as_str()) {
        return Ok(Handler::PictureViewer);
    }

    if ext == "pdf" {
        return Ok(Handler::PdfViewer);
    }
    if AUDIO.contains(&ext.as_str()) {
        return Ok(Handler::AudioPlayer);
    }

    // Common text files without a useful extension.
    if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
        if ["Makefile", "GNUmakefile", "Dockerfile", "Containerfile", "justfile",
            "PKGBUILD", "meson.build", "CMakeLists.txt", "Kconfig", "LICENSE",
            "COPYING", "NOTICE", "README", "CHANGELOG", "AUTHORS"]
            .iter().any(|n| name.eq_ignore_ascii_case(n)) {
            return Ok(Handler::TextEditor);
        }
    }

    // Extensionless and uncommon text files: inspect only a small prefix.
    // NUL bytes or invalid UTF-8 indicate that the file should use another handler.
    let mut file = File::open(path)?;
    let mut sample = [0u8; 4096];
    let n = file.read(&mut sample)?;
    let sample = &sample[..n];
    let valid_utf8 = match std::str::from_utf8(sample) {
        Ok(_) => true,
        // The sample may end in the middle of a multibyte UTF-8 character.
        Err(e) => e.error_len().is_none(),
    };
    if !sample.contains(&0) && valid_utf8 {
        return Ok(Handler::TextEditor);
    }
    Ok(Handler::DesktopDefault)
}

fn spawn_detached(program: &str, path: &Path) -> io::Result<()> {
    let mut child = Command::new(program)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn open_with_desktop_default(path: &Path) -> io::Result<()> {
    let opener = std::env::var("RFM_OPENER").unwrap_or_else(|_| "xdg-open".into());
    spawn_detached(&opener, path)
}

/// Jalankan `program` dengan `path`; bila programnya belum terpasang, pakai aplikasi bawaan desktop.
fn spawn_or_desktop(program: &str, path: &Path) -> io::Result<()> {
    match spawn_detached(program, path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => open_with_desktop_default(path),
        Err(error) => Err(error),
    }
}

/// Tempat asosiasi buatan pengguna: `~/.config/rfm/apps.conf`, baris `ekstensi=perintah`.
fn assoc_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("rfm").join("apps.conf"))
}

fn ext_key(path: &Path) -> Option<String> {
    path.extension().and_then(|s| s.to_str()).map(|e| e.to_ascii_lowercase()).filter(|e| !e.is_empty())
}

/// Perintah pilihan pengguna untuk jenis berkas ini, bila ada.
pub fn user_command(path: &Path) -> Option<String> {
    let ext = ext_key(path)?;
    let text = std::fs::read_to_string(assoc_file()?).ok()?;
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .find(|(k, v)| k.trim().eq_ignore_ascii_case(&ext) && !v.trim().is_empty())
        .map(|(_, v)| v.trim().to_string())
}

/// Jadikan `cmdline` aplikasi bawaan untuk ekstensi berkas ini (menggantikan pilihan lama).
pub fn remember_command(path: &Path, cmdline: &str) -> io::Result<()> {
    let ext = ext_key(path).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "berkas tanpa ekstensi"))?;
    let file = assoc_file().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "folder konfigurasi tidak ada"))?;
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let mut out: Vec<String> = old
        .lines()
        .filter(|l| l.split_once('=').map(|(k, _)| !k.trim().eq_ignore_ascii_case(&ext)).unwrap_or(true))
        .map(String::from)
        .collect();
    out.push(format!("{ext}={}", cmdline.trim()));
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("conf.tmp");
    std::fs::write(&tmp, out.join("\n") + "\n")?;
    std::fs::rename(tmp, file)
}

/// Nama program yang dipakai untuk membuka berkas ini bila pengguna tidak memilih lain (isi awal dialog Open With).
pub fn default_command(path: &Path) -> String {
    if let Some(c) = user_command(path) {
        return c;
    }
    match handler_for(path).unwrap_or(Handler::DesktopDefault) {
        Handler::TextEditor => "rpad".into(),
        Handler::PictureViewer => std::env::var("RFM_IMAGE_VIEWER").unwrap_or_else(|_| "rpv".into()),
        Handler::PdfViewer => std::env::var("RFM_PDF_VIEWER").unwrap_or_else(|_| "rpdf".into()),
        Handler::AudioPlayer => std::env::var("RFM_PLAYER").unwrap_or_else(|_| "rplay".into()),
        Handler::DesktopDefault => std::env::var("RFM_OPENER").unwrap_or_else(|_| "xdg-open".into()),
    }
}

/// Buka `path` dengan perintah yang diketik pengguna (program dan argumen dipisah spasi; tanpa shell).
pub fn open_with(path: &Path, cmdline: &str) -> io::Result<()> {
    let mut parts = cmdline.split_whitespace();
    let program = parts.next().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "perintah kosong"))?;
    let mut child = Command::new(program)
        .args(parts)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| if e.kind() == io::ErrorKind::NotFound { io::Error::new(e.kind(), format!("{program} tidak ditemukan")) } else { e })?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Open files through the application associations: first the user's choice (apps.conf), then the project's
/// defaults. Text goes to rpad, images to rpv, PDF to rpdf, audio to rplay, and the rest to the desktop default.
pub fn open(path: &Path) -> io::Result<()> {
    if let Some(cmd) = user_command(path) {
        match open_with(path, &cmd) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {} // programnya hilang: pakai bawaan
            Err(e) => return Err(e),
        }
    }
    match handler_for(path)? {
        Handler::TextEditor => {
            // Keep the project association deterministic: text files always open in RPad.
            spawn_detached("rpad", path)
        }
        Handler::PictureViewer => spawn_or_desktop(&std::env::var("RFM_IMAGE_VIEWER").unwrap_or_else(|_| "rpv".into()), path),
        Handler::PdfViewer => spawn_or_desktop(&std::env::var("RFM_PDF_VIEWER").unwrap_or_else(|_| "rpdf".into()), path),
        Handler::AudioPlayer => spawn_or_desktop(&std::env::var("RFM_PLAYER").unwrap_or_else(|_| "rplay".into()), path),
        Handler::DesktopDefault => open_with_desktop_default(path),
    }
}

pub fn human(bytes: u64) -> String {
    if bytes < 1024 { format!("{bytes} B") }
    else if bytes < 1 << 20 { format!("{:.1} KiB", bytes as f64 / 1024.0) }
    else if bytes < 1 << 30 { format!("{:.1} MiB", bytes as f64 / 1048576.0) }
    else { format!("{:.1} GiB", bytes as f64 / 1073741824.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn common_text_and_source_extensions_use_editor() {
        for name in ["notes.txt", "main.rs", "app.c", "script.py", "index.html",
            "style.css", "query.sql", "config.toml", "data.json", "README.md"] {
            assert_eq!(handler_for(Path::new(name)).unwrap(), Handler::TextEditor, "{name}");
        }
    }

    #[test]
    fn supported_image_extensions_use_picture_viewer() {
        let root = std::env::temp_dir().join(format!("rfm-image-ext-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in ["photo.jpg", "photo.jpeg", "photo.png", "photo.bmp", "photo.gif"] {
            let path = root.join(name);
            std::fs::write(&path, b"image-data").unwrap();
            assert_eq!(handler_for(&path).unwrap(), Handler::PictureViewer, "{name}");
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pdf_and_audio_have_their_own_handlers() {
        assert_eq!(handler_for(Path::new("laporan.PDF")).unwrap(), Handler::PdfViewer);
        for n in ["a.mp3", "b.OGG", "c.flac", "d.wav", "e.opus", "f.m4a"] {
            assert_eq!(handler_for(Path::new(n)).unwrap(), Handler::AudioPlayer, "{n}");
        }
    }

    #[test]
    fn user_choice_is_saved_replaced_and_preferred() {
        let d = std::env::temp_dir().join(format!("rfm-assoc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::env::set_var("XDG_CONFIG_HOME", &d);
        let f = Path::new("/tmp/x/Buku.PDF");
        assert_eq!(user_command(f), None);
        assert_eq!(default_command(f), "rpdf");
        remember_command(f, "evince --fullscreen").unwrap();
        assert_eq!(user_command(Path::new("lain.pdf")).as_deref(), Some("evince --fullscreen"));
        assert_eq!(default_command(f), "evince --fullscreen");
        remember_command(Path::new("a.mp3"), "mpv").unwrap();
        remember_command(f, "zathura").unwrap(); // menggantikan, bukan menambah
        let text = std::fs::read_to_string(d.join("rfm/apps.conf")).unwrap();
        assert_eq!(text.lines().filter(|l| l.starts_with("pdf=")).count(), 1);
        assert!(text.contains("mp3=mpv") && text.contains("pdf=zathura"));
        assert_eq!(remember_command(Path::new("Makefile"), "x").unwrap_err().kind(), io::ErrorKind::InvalidInput);
        // program yang tidak ada memberi galat NotFound yang jelas
        let e = open_with(Path::new("/tmp/x.pdf"), "program-tidak-ada-12345 -v").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        assert!(open_with(Path::new("/tmp/x.pdf"), "   ").is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn unsupported_binary_extensions_use_desktop_default() {
        let root = std::env::temp_dir().join(format!("rfm-binary-ext-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in ["archive.tar", "movie.mp4", "photo.webp"] {
            let path = root.join(name);
            std::fs::write(&path, b"\0binary").unwrap();
            assert_eq!(handler_for(&path).unwrap(), Handler::DesktopDefault, "{name}");
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn extensionless_utf8_file_uses_editor() {
        let path = std::env::temp_dir().join(format!("rfm-text-{}", std::process::id()));
        std::fs::write(&path, b"plain text without extension\n").unwrap();
        assert_eq!(handler_for(&path).unwrap(), Handler::TextEditor);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn extensionless_binary_file_uses_desktop_default() {
        let path = std::env::temp_dir().join(format!("rfm-binary-{}", std::process::id()));
        std::fs::write(&path, b"PNG\0binary").unwrap();
        assert_eq!(handler_for(&path).unwrap(), Handler::DesktopDefault);
        let _ = std::fs::remove_file(path);
    }
}
