//! Bind a compact trip and its presentation without installing code.
use super::{Book, Scene, Take, draft, files};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::Path;
use taktvale_action::frontier::campaign::{MAX_PROJECT_BYTES, ProjectError, outline};
use taktvale_expedition::{game, identity, publish};

mod journeys;
pub(in crate::road) mod outfit;
pub(in crate::road) mod passage;
pub(in crate::road) mod refit;
#[cfg(test)]
mod tests;

pub(super) struct Adventure {
    pub book: Book,
    pub scene: Scene,
    pub info: Value,
}

pub(super) fn setting(path: Option<&str>) -> Result<Vec<u8>> {
    match path {
        Some(file) => files::read(Path::new(file), game::MAX_SCENE),
        None => Ok(include_bytes!("../../examples/trail.json").to_vec()),
    }
}

fn validate(book: &Book, scene: Scene) -> Result<Scene> {
    ensure!(scene.expedition, "Expected an expedition scene");
    files::validate(book, &scene.landmarks)?;
    Ok(scene)
}

fn decode(bytes: &[u8], id: &str) -> Result<Adventure> {
    let loaded = game::open(bytes, id).map_err(anyhow::Error::msg)?;
    let scene = validate(&loaded.book, crate::scene::cook::in_game(loaded.scene)?)?;
    let info = json!({"format":game::FORMAT,"book":loaded.book.id(),"file_blake3_256":id,
        "book_blake3_256":loaded.product_id,"scene_blake3_256":loaded.scene_id,
        "scene_sha256":crate::digest(loaded.scene),"bytes":bytes.len(),
        "book_bytes":loaded.product.len(),"scene_bytes":loaded.scene.len()});
    Ok(Adventure {
        book: loaded.book,
        scene,
        info,
    })
}

pub(super) fn open(file: &Path, id: &str) -> Result<Adventure> {
    decode(&files::read(file, game::MAX_GAME)?, id)
}

pub(crate) fn capture(file: &Path, id: &str, route: &str) -> Result<(Take, Scene, Value)> {
    let Adventure { book, scene, info } = open(file, id)?;
    draft::rehearse(book, scene, info, route)
}

pub(crate) fn is_game(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("tvg"))
}

pub(super) fn build(first: &str, args: &[String]) -> Result<Value> {
    let (project, source, tail) = if first == "--project" {
        let (path, tail) = args
            .split_first()
            .context("Expected the expanded project file")?;
        (true, path.as_str(), tail)
    } else {
        (false, first, args)
    };
    let (dst, opts) = tail
        .split_first()
        .context("Use road build OUTLINE NEW.tvg [--scene FILE | --view FILE ID]")?;
    ensure!(is_game(Path::new(dst)), "Choose a new .tvg file");
    let input = match opts {
        [] => None,
        [flag, file, tail @ ..] => {
            let (input, rest) = crate::scene::cook::Input::parse(flag, file, tail)?;
            ensure!(rest.is_empty(), "Use only one view");
            Some(input)
        }
        _ => bail!("Expected --scene FILE or --view FILE ID"),
    };
    let data = files::read(
        Path::new(source),
        if project {
            MAX_PROJECT_BYTES
        } else {
            outline::MAX_OUTLINE
        },
    )?;
    let problem = |error: ProjectError| {
        crate::project::Problem(json!({"file":source,"code":error.code,"pointer":error.field}))
    };
    let (scene, view) = match input {
        None => {
            let view = setting(None)?;
            (Scene::read(&view)?, view)
        }
        Some(input) => input.read()?,
    };
    let (source, mut report) = if project {
        let book = Book::read_project(&data).map_err(problem)?;
        let report = super::Progress::new(&book)
            .check()
            .map_err(anyhow::Error::msg)?;
        (book, report)
    } else {
        outline::review(&data).map_err(problem)?
    };
    validate(&source, scene)?;
    if report["ok"] != true {
        return Ok(report);
    }
    let bytes = game::cook(&source, &view).map_err(anyhow::Error::msg)?;
    let checked = decode(&bytes, &identity(&bytes))?;
    ensure!(
        checked.book.id() == source.id(),
        "Campaign did not round-trip"
    );
    report["title"] = json!(source.definition().title);
    report["game"] = checked.info;
    publish(dst.as_ref(), &bytes).map_err(anyhow::Error::msg)?;
    Ok(report)
}

pub(crate) fn launch(file: &Path, expected: Option<&str>) -> Result<Value> {
    ensure!(is_game(file), "Choose a .tvg adventure");
    // Dropping one's own file is a local open. Only the explicit command
    // compares the entire file with a digest obtained out of band.
    let bytes = files::read(file, game::MAX_GAME)?;
    let id = identity(&bytes);
    let adventure = decode(&bytes, expected.unwrap_or(&id))?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        let (road, output) = journeys::next(file, &adventure.book)?;
        let mut result =
            super::interactive(&adventure.book, adventure.scene, road, &output, None, false)?;
        result["journey"] = json!(output);
        result["game"] = adventure.info;
        Ok(result)
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = adventure;
        bail!("Play requires Windows x64 with D3D12")
    }
}
