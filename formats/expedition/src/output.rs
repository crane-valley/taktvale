use crate::Result;
use std::{
    ffi::OsStr,
    fs::{self, File},
    io::Write,
    path::Path,
    process,
};

/// Stage beside the destination and link once. An existing output wins.
pub fn publish(path: &OsStr, bytes: &[u8]) -> Result<()> {
    let output = Path::new(path);
    if output.try_exists().map_err(|_| "output_path")? {
        return Err("output_exists");
    }
    let parent = output.parent().ok_or("output_path")?;
    let stage = parent.join(format!(".trip-{}.tmp", process::id()));
    if stage == output {
        return Err("output_path");
    }
    let mut f = File::create_new(&stage).map_err(|_| "stage_create")?;
    let result = f.write_all(bytes).and_then(|()| f.sync_all());
    drop(f);
    let published = result
        .map_err(|_| "stage_write")
        .and_then(|()| fs::hard_link(&stage, output).map_err(|_| "publish_failed"));
    fs::remove_file(&stage).map_err(|_| "stage_cleanup")?;
    published
}
