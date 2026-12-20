use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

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

