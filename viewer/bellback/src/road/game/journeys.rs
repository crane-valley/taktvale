//! Keep every completed session. A close marker is written last by Road.
use super::{Book, files};
use crate::road::Road;
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const MAX_ENTRIES: u32 = 4096;

pub(super) fn local(path: &Path) -> Result<Option<fs::Metadata>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(!meta.is_symlink(), "Unexpected link in saved journeys");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Unexpected reparse point in saved journeys"
        );
    }
    Ok(Some(meta))
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
pub(super) fn next<'a>(file: &Path, book: &'a Book) -> Result<(Road<'a>, PathBuf)> {
    let root = file
        .parent()
        .context("Expected a game file")?
        .join(format!("Trips-{}", book.id()));
    if let Some(meta) = local(&root)? {
        ensure!(meta.is_dir(), "Expected a directory for saved journeys");
    } else {
        fs::create_dir(&root).context("Choose a writable folder beside the game")?;
    }
    let (mut road, slot) = restore(&root, book)?;
    let out = slot.context("Archive this set of journeys")?;
    if road.choice().is_none() {
        road = files::open(book, None, None)?;
    }
    Ok((road, out))
}

pub(super) fn restore<'a>(root: &Path, book: &'a Book) -> Result<(Road<'a>, Option<PathBuf>)> {
    let history = scan(root, book)?;
    Ok((history.road, history.out))
}

pub(super) struct History<'a> {
    pub road: Road<'a>,
    pub open: Option<PathBuf>,
    pub out: Option<PathBuf>,
}

pub(super) fn scan<'a>(root: &Path, book: &'a Book) -> Result<History<'a>> {
    let mut latest = None;
    let mut open = None;
    let mut highest = 0u32;
    let mut count = 0;
    for entry in fs::read_dir(root)? {
        count += 1;
        ensure!(
            count < MAX_ENTRIES,
            "Archive old journeys before starting another"
        );
        let entry = entry?;
        let name = entry.file_name();
        let Some(digits) = name.to_str().and_then(|s| s.strip_prefix("Trip-")) else {
            continue;
        };
        if digits.len() != 4 || !digits.bytes().all(|v| v.is_ascii_digit()) {
            continue;
        }
        let serial = digits.parse::<u32>()?;
        let path = entry.path();
        ensure!(
            local(&path)?.is_some_and(|m| m.is_dir()),
            "Expected a journey folder"
        );
        if let Some(marker) = local(&path.join("resume.json"))? {
            ensure!(marker.is_file(), "Invalid journey marker");
            if serial >= highest {
                open = None;
            }
            latest = latest.max(Some((serial, path)));
        } else if serial >= highest {
            open = Some(path);
        }
        highest = highest.max(serial);
    }
    let out = (highest < 9999 && count < MAX_ENTRIES - 1)
        .then(|| root.join(format!("Trip-{:04}", highest + 1)));
    let mut prior = None;
    if let Some((_, dir)) = &latest {
        for name in ["active.json", "progress.json"] {
            if let Some(meta) = local(&dir.join(name))? {
                ensure!(meta.is_file(), "Expected a local save file")
            }
        }
        prior = Some(dir.as_path());
    }
    let road =
        files::open(book, None, prior).context("Cannot restore the most recent closed journey")?;
    Ok(History { road, open, out })
}
