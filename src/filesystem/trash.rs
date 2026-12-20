use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use super::operations::{copy_recursive, remove_recursive};
use super::paths::{absolute_entry, unique_dest};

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
    if let Err(e)=fs::rename(&temp_info,&info_path) {
        // Keep the payload safe if metadata publication fails; attempt to restore it.
        let _=fs::rename(&destination,&absolute);
        let _=fs::remove_file(&temp_info); return Err(e);
    }
    Ok(())
}

