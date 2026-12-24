//! Pantauan perubahan folder lewat inotify (Linux). Tanpa polling: kernel membangunkan proses
//! hanya saat ada berkas dibuat, dihapus, dipindah, atau diubah, jadi CPU idle tetap nol.
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::io::RawFd;
use std::path::{Path, PathBuf};

pub struct Watcher {
    fd: RawFd,
    wd: i32,
    path: Option<PathBuf>,
}

impl Watcher {
    /// None bila inotify tidak tersedia; aplikasi tetap jalan, hanya tanpa pembaruan otomatis.
    pub fn new() -> Option<Watcher> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        (fd >= 0).then_some(Watcher { fd, wd: -1, path: None })
    }

    pub fn fd(&self) -> RawFd {
        self.fd
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Pantau `path` (atau berhenti bila None). Watch lama dilepas.
    pub fn set(&mut self, path: Option<&Path>) {
        if self.wd >= 0 {
            unsafe { libc::inotify_rm_watch(self.fd, self.wd) };
            self.wd = -1;
        }
        self.path = path.map(Path::to_path_buf);
        let Some(p) = path else { return };
        let Ok(c) = CString::new(p.as_os_str().as_bytes()) else { return };
        let mask = libc::IN_CREATE
            | libc::IN_DELETE
            | libc::IN_MOVED_FROM
            | libc::IN_MOVED_TO
            | libc::IN_CLOSE_WRITE
            | libc::IN_ATTRIB
            | libc::IN_DELETE_SELF
            | libc::IN_MOVE_SELF;
        self.wd = unsafe { libc::inotify_add_watch(self.fd, c.as_ptr(), mask) };
    }

    /// Kosongkan antrean kejadian. true bila ada perubahan sejak panggilan terakhir.
    pub fn drain(&mut self) -> bool {
        let mut any = false;
        let mut buf = [0u8; 4096];
        loop {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
            // Lewati IN_IGNORED (watch dilepas) agar tidak dianggap perubahan folder.
            let (mut off, n) = (0usize, n as usize);
            while off + 16 <= n {
                let mask = u32::from_ne_bytes(buf[off + 4..off + 8].try_into().unwrap());
                let len = u32::from_ne_bytes(buf[off + 12..off + 16].try_into().unwrap()) as usize;
                if mask & libc::IN_IGNORED == 0 {
                    any = true;
                }
                off += 16 + len;
            }
        }
        any
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { libc::close(self.fd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_new_files_and_stays_quiet_otherwise() {
        let d = std::env::temp_dir().join(format!("rfm-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let Some(mut w) = Watcher::new() else { return };
        w.set(Some(&d));
        assert!(!w.drain(), "tidak ada perubahan");
        std::fs::write(d.join("dari-rpad.txt"), "x").unwrap();
        assert!(w.drain(), "berkas baru harus terdeteksi");
        assert!(!w.drain());
        std::fs::rename(d.join("dari-rpad.txt"), d.join("b.txt")).unwrap();
        assert!(w.drain(), "rename harus terdeteksi");
        std::fs::remove_file(d.join("b.txt")).unwrap();
        assert!(w.drain(), "hapus harus terdeteksi");
        w.set(None);
        std::fs::write(d.join("c"), "x").unwrap();
        assert!(!w.drain(), "tanpa watch tidak ada kejadian");
        let _ = std::fs::remove_dir_all(&d);
    }
}
