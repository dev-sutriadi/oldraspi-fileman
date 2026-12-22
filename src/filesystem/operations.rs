use std::fs;
use std::io;
use std::path::Path;
use super::paths::{absolute_entry, destination_inside_source, unique_dest};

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

/// Copy or move an item into a directory. Existing destination files are preserved.
pub fn paste(src:&Path,dir:&Path,cut:bool)->io::Result<()> {
    let src=absolute_entry(src)?;
    let dir=fs::canonicalize(dir)?;
    if !fs::metadata(&dir)?.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotADirectory,"destination is not a directory"));
    }
    let name=src.file_name().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"source has no filename"))?;
    let dst=unique_dest(&dir,name);
    if destination_inside_source(&src,&dst)? {
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"cannot paste a directory into itself"));
    }
    if cut {
        match fs::rename(&src,&dst) {
            Ok(())=>return Ok(()),
            Err(e) if e.raw_os_error()==Some(18)=>{},
            Err(e)=>return Err(e),
        }
        copy_recursive(&src,&dst)?;
        if let Err(e)=remove_recursive(&src) { let _=remove_recursive(&dst); return Err(e); }
    } else { copy_recursive(&src,&dst)?; }
    Ok(())
}

