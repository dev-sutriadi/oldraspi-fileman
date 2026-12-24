//! Filesystem facade. Recursive operations never follow symbolic links.

mod archive;
mod archive_view;
mod info;
mod listing;
mod paths;
mod operations;
mod trash;
mod util;

pub use archive::{create_archive, create_tar};
pub use archive_view::{archive_children, cleanup_temp, extract_archive, extract_member_temp, is_archive_name, list_archive, ArcEntry};
pub use info::{ext_of, free_bytes, fmt_time, has_subdirs, human_kb, subdirs, type_label};
pub use listing::{list_dir, Entry};
pub use operations::{copy_recursive, paste, remove_permanently};
pub use trash::{empty_trash, ensure_trash_dirs, purge_from_trash, restore_from_trash, trash, trash_files_dir, trash_origin};
pub use util::{human, open};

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
    #[test] fn paste_does_not_overwrite_existing_file() {
        let t=Temp::new(); let src=t.0.join("src"); let dst=t.0.join("dst");
        fs::create_dir(&src).unwrap(); fs::create_dir(&dst).unwrap();
        fs::write(src.join("data"),b"new").unwrap(); fs::write(dst.join("data"),b"old").unwrap();
        paste(&src.join("data"),&dst,false).unwrap();
        assert_eq!(fs::read(dst.join("data")).unwrap(),b"old");
        assert_eq!(fs::read(dst.join("data (1)")).unwrap(),b"new");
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
    #[cfg(unix)] #[test] fn paste_moves_symlink_without_moving_its_target() {
        use std::os::unix::fs::symlink;
        let t=Temp::new(); let target=t.0.join("target"); let source=t.0.join("source");
        let destination=t.0.join("destination");
        fs::write(&target,b"keep").unwrap(); fs::create_dir(&source).unwrap(); fs::create_dir(&destination).unwrap();
        symlink(&target,source.join("link")).unwrap();
        paste(&source.join("link"),&destination,true).unwrap();
        assert!(fs::symlink_metadata(destination.join("link")).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&target).unwrap(),b"keep");
        assert!(!source.join("link").exists());
    }
    #[test] fn human_size_uses_binary_units() {
        assert_eq!(human(512),"512 B"); assert_eq!(human(1024),"1.0 KiB");
        assert_eq!(human(1024*1024),"1.0 MiB");
    }
}