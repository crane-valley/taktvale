//! A scene is a client asset. Only the player binds it to a mission or campaign.
#[cfg(test)]
mod tests;
mod wire;

use super::Scene;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use taktvale_expedition::{game::MAX_SCENE, identity, publish};

const FORMAT: &str = "TVVIEW01";

#[derive(Clone, Copy)]
pub(crate) enum Input<'a> {
    Json(&'a str),
    View(&'a str, &'a str),
}

impl<'a> Input<'a> {
    pub(crate) fn parse(
        flag: &str,
        file: &'a str,
        tail: &'a [String],
    ) -> Result<(Self, &'a [String])> {
        match flag {
            "--scene" => Ok((Self::Json(file), tail)),
            "--view" => {
                let (id, rest) = tail.split_first().context("Missing view identity")?;
                Ok((Self::View(file, id), rest))
            }
            _ => bail!("Use --scene FILE or --view FILE ID"),
        }
    }

    pub(crate) fn read(self) -> Result<(Scene, Vec<u8>)> {
        match self {
            Self::Json(path) => {
                let bytes =
                    crate::bytes(path, MAX_SCENE).with_context(|| format!("Read scene {path}"))?;
                Ok((Scene::read(&bytes)?, bytes))
            }
            Self::View(path, expected) => {
                let bytes =
                    crate::bytes(path, wire::LIMIT).with_context(|| format!("Read view {path}"))?;
                Ok((open(&bytes, expected)?, bytes))
            }
        }
    }
}

fn open(data: &[u8], expected: &str) -> Result<Scene> {
    ensure!(identity(data) == expected, "View identity mismatch");
    wire::decode(data)
}

// TVGAME01 has already checked both the file and the opaque scene section.
pub(crate) fn in_game(data: &[u8]) -> Result<Scene> {
    if data.starts_with(b"TVVIEW") {
        wire::decode(data)
    } else {
        Scene::read(data)
    }
}

fn cook(source: &[u8]) -> Result<Vec<u8>> {
    let scene = Scene::read(source)?;
    let bytes = wire::encode(&scene)?;
    let checked = wire::decode(&bytes)?;
    let export = checked.export()?;
    ensure!(
        scene.export()? == export && wire::encode(&Scene::read(&export)?)? == bytes,
        "View changed during cooking"
    );
    Ok(bytes)
}

fn report(bytes: &[u8]) -> Value {
    json!({
        "format":FORMAT, "file_blake3_256":identity(bytes), "bytes":bytes.len()
    })
}

pub(crate) fn run(args: &[String]) -> Result<Value> {
    match args {
        [] => Ok(serde_json::to_value(Scene::read(
            super::DEFAULT.as_bytes(),
        )?)?),
        [op] if op == "schema" => Ok(json!({
            "format":FORMAT, "max_bytes":wire::LIMIT, "source_format":1,
            "max_source_bytes":MAX_SCENE, "identity":"blake3-256",
            "commands":["scene cook SOURCE NEW.tvv","scene inspect FILE ID","scene export FILE ID NEW.json"],
            "select":["--view", "FILE", "ID"], "author":["--scene", "FILE"],
        })),
        [op, file, dst] if op == "cook" => {
            let source = crate::bytes(file, MAX_SCENE)?;
            let bytes = cook(&source)?;
            let mut receipt = report(&bytes);
            receipt["source_blake3_256"] = json!(identity(&source));
            receipt["source_bytes"] = json!(source.len());
            publish(dst.as_ref(), &bytes).map_err(anyhow::Error::msg)?;
            Ok(receipt)
        }
        [op, file, id] if op == "inspect" => {
            let (scene, bytes) = Input::View(file, id).read()?;
            let mut receipt = report(&bytes);
            receipt["scene"] = json!(scene);
            Ok(receipt)
        }
        [op, file, id, dst] if op == "export" => {
            let (scene, bytes) = Input::View(file, id).read()?;
            let source = scene.export()?;
            ensure!(
                wire::encode(&Scene::read(&source)?)? == bytes,
                "Export changes the view"
            );
            publish(dst.as_ref(), &source).map_err(anyhow::Error::msg)?;
            let mut receipt = report(&bytes);
            receipt["export_blake3_256"] = json!(identity(&source));
            Ok(receipt)
        }
        _ => bail!(
            "Use scene, scene schema, scene cook SOURCE NEW.tvv, scene inspect FILE ID or scene export FILE ID NEW.json. Select a cooked scene with --view FILE ID"
        ),
    }
}
