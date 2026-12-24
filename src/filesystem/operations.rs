use std::fs;
use std::io;
use std::path::Path;
use super::paths::{absolute_entry, destination_inside_source};

pub fn copy_recursive(src:&Path,dst:&Path)->io::Result<()> {
    let metadata=fs::symlink_metadata(src)?;
    let kind=metadata.file_type();
    if kind.is_symlink() {
        #[cfg(unix)] { return std::os::unix::fs::symlink(fs::read_link(src)?,dst); }
        #[cfg(not(unix))] { return Err(io::Error::new(io::ErrorKind::Unsupported,"symlinks unsupported")); }
    }
    if kind.is_dir() {
        if destination_inside_source(src,dst)? {
            return Err(io::Error::new(io::ErrorKind::InvalidInput,"destination is inside source"));
        }
        fs::create_dir(dst)?;
        let result=(|| {
            for item in fs::read_dir(src)? {
                let item=item?;
                copy_recursive(&item.path(),&dst.join(item.file_name()))?;
            }
            fs::set_permissions(dst,metadata.permissions())?;
            Ok(())
        })();
        if result.is_err() { let _=fs::remove_dir_all(dst); }
        result
    } else if kind.is_file() {
        fs::copy(src,dst)?;
        fs::set_permissions(dst,metadata.permissions())?;
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::Unsupported,"unsupported filesystem object"))
    }
}

pub(super) fn remove_recursive(path:&Path)->io::Result<()> {
    if fs::symlink_metadata(path)?.file_type().is_dir() { fs::remove_dir_all(path) }
    else { fs::remove_file(path) }
}

/// Permanently remove an entry without following symbolic links.
pub fn remove_permanently(path: &Path) -> io::Result<()> {
    let path = absolute_entry(path)?;
    remove_recursive(&path)
}
