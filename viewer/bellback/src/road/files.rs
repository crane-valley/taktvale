use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
};
use taktvale_action::frontier::{
    MAX_BYTES, Mission,
    campaign::{MAX_MANIFEST, MAX_PROGRESS, Manifest},
    world::MAX_WORLD_SAVE,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resume {
    pub version: u8,
    pub head: String,
    pub selected: Option<String>,
    pub active_sha256: Option<String>,
}

pub(super) fn read(file: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(file)
        .with_context(|| format!("Open {}", file.display()))?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() <= limit,
        "{} exceeds the size limit",
        file.display()
    );
    Ok(data)
}
pub(super) fn write(folder: &Path, name: &str, data: &[u8]) -> Result<()> {
    let mut file = File::create_new(folder.join(name))?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}
pub(super) fn load(dir: &Path, marks: &[taktvale_bellback::landmarks::Landmark]) -> Result<Book> {
    let manifest = Manifest::read(&read(&dir.join("campaign.json"), MAX_MANIFEST)?)
        .map_err(anyhow::Error::msg)?;
    let list = manifest
        .files()
        .map(|name| {
            Mission::read(&read(&dir.join(&name), MAX_BYTES)?)
                .map_err(anyhow::Error::msg)
                .with_context(|| name)
        })
        .collect::<Result<Vec<_>>>()?;
    let book = manifest.bind(list).map_err(anyhow::Error::msg)?;
    validate(&book, marks)?;
    Ok(book)
}

pub(super) fn product(
    file: &Path,
    id: &str,
    marks: &[taktvale_bellback::landmarks::Landmark],
) -> Result<Book> {
    use taktvale_expedition::book;
    let bytes = read(file, book::MAX_BOOK)?;
    let loaded = book::open(&bytes, id).map_err(anyhow::Error::msg)?;
    validate(&loaded.book, marks)?;
    Ok(loaded.book)
}

pub(super) fn validate(
    book: &Book,
    marks: &[taktvale_bellback::landmarks::Landmark],
) -> Result<()> {
    let list = book.templates();
    for (c, mission) in book.definition().chapters.iter().zip(list) {
        taktvale_bellback::journey::extents(mission)
            .with_context(|| format!("mission-{}.json", c.id))?;
        taktvale_bellback::landmarks::Landmark::check_map(marks, mission)?;
    }
    for item in marks {
        ensure!(
            list.iter().any(|m| m.land.seed == item.land_seed),
            "No map matches landmark {} on seed {}",
            item.id,
            item.land_seed
        );
    }
    Ok(())
}

pub(super) fn open<'a>(
    book: &'a Book,
    from: Option<&Path>,
    resume: Option<&Path>,
) -> Result<Road<'a>> {
    ensure!(from.is_none() || resume.is_none(), "Use --resume or --from");
    let saved = resume.map(|dir| dir.join("progress.json"));
    let mut road = Road::new(match saved.as_deref().or(from) {
        None => Progress::new(book),
        Some(file) => {
            Progress::read(book, &read(file, MAX_PROGRESS)?).map_err(anyhow::Error::msg)?
        }
    });
    if let Some(dir) = resume {
        let raw = read(&dir.join("resume.json"), 1024)?;
        let marker: Resume = serde_json::from_slice(&raw)?;
        ensure!(
            marker.version == 1
                && road.status["head"] == marker.head
                && serde_json::from_slice::<Value>(&raw)? == json!(&marker),
            "Inconsistent resume marker"
        );
        if let Some(id) = marker.selected {
            road.select(&id)?;
        } else {
            ensure!(road.choice().is_none(), "Choose a chapter");
        }
        let file = dir.join("active.json");
        if let Some(hash) = marker.active_sha256 {
            let data = read(&file, MAX_WORLD_SAVE)?;
            ensure!(digest(&data) == hash, "Changed active checkpoint");
            road.hold(WorldSave::read(&data).map_err(anyhow::Error::msg)?)?;
        } else {
            ensure!(!file.try_exists()?, "Unlisted active checkpoint");
        }
    }
    Ok(road)
}
