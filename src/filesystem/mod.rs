//! Filesystem facade. Recursive operations never follow symbolic links.

mod archive;
mod archive_view;
mod info;
mod job;
mod listing;
mod paths;
mod search;
mod operations;
mod trash;
mod util;

pub use archive::create_archive;
pub use archive_view::{archive_children, cleanup_temp, extract_archive, extract_member_temp, archive_suffix_len, is_archive_name, list_archive, ArcEntry};
pub use info::{ext_of, free_bytes, fmt_time, has_subdirs, human_kb, subdirs, type_label};
pub use listing::{list_dir, Entry};
pub use search::{now_secs, Query, Search};
pub use job::{Choice, Job, Status};
pub use operations::remove_permanently;
pub(crate) use operations::copy_recursive;
pub use trash::{empty_trash, ensure_trash_dirs, purge_from_trash, restore_from_trash, trash, trash_files_dir};
pub use util::{default_command, human, is_executable, open, open_with, remember_command, run};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io;
    use std::path::PathBuf;
    use std::time::{SystemTime,UNIX_EPOCH};
    struct Temp(PathBuf);
    impl Temp {
        fn new()->Self {
            let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let p=std::env::temp_dir().join(format!("rfm-test-{}-{n}",std::process::id()));
            fs::create_dir(&p).unwrap(); Self(p)
        }
    }
    impl Drop for Temp { fn drop(&mut self){let _=fs::remove_dir_all(&self.0);} }

    #[test] fn symlink_to_folder_is_listed_as_a_folder_marked_as_link() {
        let t=Temp::new();
        fs::create_dir(t.0.join("asli")).unwrap();
        fs::write(t.0.join("asli/isi.txt"),"abc").unwrap();
        fs::write(t.0.join("berkas.txt"),"abc").unwrap();
        std::os::unix::fs::symlink(t.0.join("asli"),t.0.join("pintas")).unwrap();
        std::os::unix::fs::symlink(t.0.join("berkas.txt"),t.0.join("pintas.txt")).unwrap();
        std::os::unix::fs::symlink(t.0.join("hilang"),t.0.join("rusak")).unwrap();
        let es=list_dir(&t.0,false).unwrap();
        let by=|n:&str|es.iter().find(|e|e.name==n).unwrap();
        assert!(by("pintas").is_dir && by("pintas").link);
        assert!(!by("asli").link && by("asli").is_dir);
        assert!(!by("pintas.txt").is_dir && by("pintas.txt").link && by("pintas.txt").size==3);
        assert!(!by("rusak").is_dir && by("rusak").link, "symlink rusak tetap berkas bertanda link");
        // folder (termasuk symlink ke folder) tampil lebih dulu
        assert_eq!(es[0].is_dir && es[1].is_dir, true);
    }

    #[test] fn list_hides_dotfiles_and_sorts_directories_first() {
        let t=Temp::new(); fs::create_dir(t.0.join("folder")).unwrap();
        fs::write(t.0.join("z.txt"),b"z").unwrap(); fs::write(t.0.join(".secret"),b"x").unwrap();
        let visible=list_dir(&t.0,false).unwrap(); assert_eq!(visible.len(),2);
        assert!(visible[0].is_dir); assert_eq!(visible[1].name,"z.txt");
        assert_eq!(list_dir(&t.0,true).unwrap().len(),3);
    }
    #[test] fn recursive_copy_keeps_nested_content() {
        let t=Temp::new(); let src=t.0.join("src"); let dst=t.0.join("dst");
        fs::create_dir(&src).unwrap(); fs::create_dir(src.join("sub")).unwrap();
        fs::write(src.join("sub/file"),b"payload").unwrap(); copy_recursive(&src,&dst).unwrap();
        assert_eq!(fs::read(dst.join("sub/file")).unwrap(),b"payload");
    }
    #[test] fn copy_rejects_destination_inside_source() {
        let t=Temp::new(); let src=t.0.join("src"); fs::create_dir(&src).unwrap();
        assert_eq!(copy_recursive(&src,&src.join("child")).unwrap_err().kind(),io::ErrorKind::InvalidInput);
    }
    #[cfg(unix)] #[test] fn symlink_is_copied_without_following() {
        use std::os::unix::fs::symlink;
        let t=Temp::new(); fs::write(t.0.join("target"),b"target").unwrap();
        symlink("target",t.0.join("link")).unwrap();
        copy_recursive(&t.0.join("link"),&t.0.join("link-copy")).unwrap();
        assert!(fs::symlink_metadata(t.0.join("link-copy")).unwrap().file_type().is_symlink());
    }
    #[test] fn human_size_uses_binary_units() {
        assert_eq!(human(512),"512 B"); assert_eq!(human(1024),"1.0 KiB");
        assert_eq!(human(1024*1024),"1.0 MiB");
    }
}