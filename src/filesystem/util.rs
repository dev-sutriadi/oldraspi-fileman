use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handler {
    TextEditor,
    PictureViewer,
    DesktopDefault,
}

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

/// Open files through the project's application associations.
/// Text goes to rpad, supported images to the project picture viewer,
/// and other formats to the desktop default application.
pub fn open(path: &Path) -> io::Result<()> {
    match handler_for(path)? {
        Handler::TextEditor => {
            let editor = std::env::var("RFM_TEXT_EDITOR").unwrap_or_else(|_| "rpad".into());
            spawn_detached(&editor, path)
        }
        Handler::PictureViewer => {
            let viewer = std::env::var("RFM_IMAGE_VIEWER")
                .unwrap_or_else(|_| "oldraspi-picture-viewer".into());
            match spawn_detached(&viewer, path) {
                Ok(()) => Ok(()),
                // Keep image opening usable before the project viewer is installed.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    open_with_desktop_default(path)
                }
                Err(error) => Err(error),
            }
        }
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
    fn unsupported_binary_extensions_use_desktop_default() {
        let root = std::env::temp_dir().join(format!("rfm-binary-ext-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in ["archive.tar", "movie.mp4", "document.pdf", "photo.webp"] {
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
