//! Filesystem operations. Recursive operations never follow symbolic links.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry { pub name: String, pub is_dir: bool, pub size: u64 }

pub fn list_dir(dir: &Path, hidden: bool) -> io::Result<Vec<Entry>> {
    let mut entries=Vec::new();
    for item in fs::read_dir(dir)? {
        let item=item?;
        let name=item.file_name().to_string_lossy().into_owned();
        if !hidden && name.starts_with('.') { continue; }
        let metadata=fs::symlink_metadata(item.path())?;
        entries.push(Entry { name, is_dir: metadata.file_type().is_dir(), size: metadata.len() });
    }
    entries.sort_by(|a,b| b.is_dir.cmp(&a.is_dir)
        .then_with(||a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        .then_with(||a.name.cmp(&b.name)));
    Ok(entries)
}

fn exists(path:&Path)->bool { fs::symlink_metadata(path).is_ok() }

fn absolute_entry(path:&Path)->io::Result<PathBuf> {
    let parent=path.parent().unwrap_or(Path::new("."));
    let name=path.file_name().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"path has no filename"))?;
    Ok(fs::canonicalize(parent)?.join(name))
}

// Canonicalize the parent, not the final path component: the final component
// may itself be a symlink and must remain the object being moved or copied.
fn absolute_entry(path:&Path)->io::Result<PathBuf> {
    let parent=path.parent().unwrap_or(Path::new("."));
    let name=path.file_name().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"path has no filename"))?;
    Ok(fs::canonicalize(parent)?.join(name))
}

fn unique_dest(dir:&Path,name:&std::ffi::OsStr)->PathBuf {
    let original=dir.join(name);
    if !exists(&original) { return original; }
    let path=Path::new(name);
    let stem=path.file_stem().unwrap_or(name);
    let ext=path.extension();
    for n in 1u64.. {
        let mut candidate=stem.to_os_string();
        candidate.push(format!(" ({n})"));
        if let Some(ext)=ext { candidate.push("."); candidate.push(ext); }
        let candidate=dir.join(candidate);
        if !exists(&candidate) { return candidate; }
    }
    unreachable!()
}

fn destination_inside_source(source:&Path,destination:&Path)->io::Result<bool> {
    let source=fs::canonicalize(source)?;
    let parent=fs::canonicalize(destination.parent().unwrap_or(Path::new(".")))?;
    let name=destination.file_name().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"invalid destination"))?;
    Ok(parent.join(name).starts_with(source))
}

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

pub fn remove_recursive(path:&Path)->io::Result<()> {
    if fs::symlink_metadata(path)?.file_type().is_dir() { fs::remove_dir_all(path) }
    else { fs::remove_file(path) }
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

fn trash_dir()->PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(||std::env::var_os("HOME").map(|h|PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(||PathBuf::from("/tmp")).join("Trash")
}
fn pct_encode(path:&Path)->String {
    use std::os::unix::ffi::OsStrExt;
    let mut out=String::new();
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric()||b"/-_.~".contains(&b) { out.push(b as char); }
        else { out.push_str(&format!("%{b:02X}")); }
    }
    out
}
fn now_iso()->String {
    let t=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_secs() as i64).unwrap_or(0);
    let (days,rem)=(t.div_euclid(86400),t.rem_euclid(86400));
    let z=days+719468; let era=z.div_euclid(146097); let doe=z.rem_euclid(146097);
    let yoe=(doe-doe/1460+doe/36524-doe/146096)/365;
    let doy=doe-(365*yoe+yoe/4-yoe/100); let mp=(5*doy+2)/153;
    let day=doy-(153*mp+2)/5+1; let month=if mp<10{mp+3}else{mp-9};
    let year=yoe+era*400+(month<=2) as i64;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",rem/3600,rem%3600/60,rem%60)
}

pub fn trash(path:&Path)->io::Result<()> {
    let absolute=absolute_entry(path)?;
    let name=absolute.file_name().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"cannot trash filesystem root"))?;
    let root=trash_dir(); let files=root.join("files"); let info=root.join("info");
    fs::create_dir_all(&files)?; fs::create_dir_all(&info)?;
    let destination=unique_dest(&files,name);
    let trash_name=destination.file_name().unwrap().to_string_lossy();
    let info_path=info.join(format!("{trash_name}.trashinfo"));
    let temp_info=info.join(format!(".{trash_name}.{}.tmp",std::process::id()));
    fs::write(&temp_info,format!("[Trash Info]\nPath={}\nDeletionDate={}\n",pct_encode(&absolute),now_iso()))?;
    let moved=match fs::rename(&absolute,&destination) {
        Ok(())=>Ok(()),
        Err(e) if e.raw_os_error()==Some(18)=>copy_recursive(&absolute,&destination).and_then(|_|remove_recursive(&absolute).map_err(|e|{let _=remove_recursive(&destination);e})),
        Err(e)=>Err(e),
    };
    if let Err(e)=moved { let _=fs::remove_file(&temp_info); return Err(e); }
    if let Err(_e)=fs::rename(&temp_info,&info_path) {
        // Keep the payload safe if metadata publication fails; attempt to restore it.\n        let _=fs::rename(&destination,&absolute);\n        let _=fs::remove_file(&temp_info); return Err(e);
    }
    Ok(())
}

pub fn open(path:&Path)->io::Result<()> {
    let opener=std::env::var("RFM_OPENER").unwrap_or_else(|_|"xdg-open".into());
    let mut child=Command::new(opener).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move||{let _=child.wait();});
    Ok(())
}
pub fn human(bytes:u64)->String {
    if bytes<1024 {format!("{bytes} B")}
    else if bytes<1<<20 {format!("{:.1} KiB",bytes as f64/1024.0)}
    else if bytes<1<<30 {format!("{:.1} MiB",bytes as f64/1048576.0)}
    else {format!("{:.1} GiB",bytes as f64/1073741824.0)}
}

#[cfg(test)]
mod tests {
    use super::*;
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