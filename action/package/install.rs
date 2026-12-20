//! Standalone test fixture, compiled outside the archive and never shipped.
#![forbid(unsafe_code)]

use std::{env, error::Error, fs, process::Command};

fn main() -> Result<(), Box<dyn Error>> {
    #[cfg(windows)]
    {
        let user = Command::new("whoami.exe").output()?;
        let identity = String::from_utf8_lossy(&user.stdout);
        if !user.status.success()
            || !identity
                .trim()
                .to_ascii_lowercase()
                .ends_with("\\containeruser")
        {
            return Err("Expected ContainerUser".into());
        }
    }
    #[cfg(target_os = "linux")]
    {
        let uid = Command::new("/usr/bin/id")
            .arg("-u")
            .stdin(std::process::Stdio::inherit())
            .output()?;
        if !uid.status.success() || String::from_utf8(uid.stdout)?.trim().parse::<u32>()? == 0 {
            return Err("Expected an unprivileged UID".into());
        }
    }
    let archive = env::args_os().nth(1).ok_or("Missing sample archive")?;
    let install = env::temp_dir().join("new install");
    fs::create_dir(&install)?;
    let status = Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(&install)
        .status()?;
    if !status.success() {
        return Err("Could not extract sample".into());
    }
    let exe = install.join("taktvale").join(if cfg!(windows) {
        "taktvale.exe"
    } else {
        "taktvale"
    });
    for args in [&["run", "--sample"][..], &["inspect", "3", "--sample"]] {
        let status = Command::new(&exe)
            .current_dir(&install)
            .args(args)
            .status()?;
        if !status.success() {
            return Err(format!("Sample failed: {args:?} ({status})").into());
        }
    }
    Ok(())
}
