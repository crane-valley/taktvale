//! A reusable directory of editable presentation sources for expedition captures.
mod edit;
#[cfg(feature = "fir-creek")]
pub(crate) use edit::changes;
mod files;
#[cfg(feature = "fir-creek")]
pub(crate) use files::{metadata, read as read_regular};
#[cfg(not(fir_creek_standalone))]
mod retake;
#[cfg(not(fir_creek_standalone))]
pub(crate) use retake::Original;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    capture,
    cover::{
        self,
        boulder::{self, Boulder},
    },
    forest::trees,
    lighting::{self, Look},
    particles, wind,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use view::View;

pub(crate) struct Bundle {
    pub lighting: Look,
    cover: cover::Recipe,
    effects: particles::Recipe,
    trees: trees::Profile,
    boulder: Option<Boulder>,
}

fn pretty(v: &impl serde::Serialize) -> String {
    serde_json::to_string_pretty(v).expect("checked presentation source") + "\n"
}
impl Bundle {
    fn active() -> Self {
        Self {
            lighting: lighting::get(),
            cover: cover::get().clone(),
            effects: particles::get().clone(),
            trees: trees::get().clone(),
            boulder: boulder::get().cloned(),
        }
    }
    pub fn install(self) {
        // Explicit flags are parsed first and take precedence over the directory.
        cover::fallback(self.cover);
        particles::fallback(self.effects);
        trees::fallback(self.trees);
        if let Some(asset) = self.boulder {
            boulder::fallback(asset);
        }
    }
    fn view(&self) -> View {
        View::from_look(self.lighting, self.boulder.is_some())
    }
    fn describe(&self) -> Value {
        let mut v = self.lighting.record();
        v["look_file"] = json!(capture::digest(pretty(&self.view()).as_bytes()));
        v["trees"] = self.trees.summary();
        v["cover"] = self.cover.summary();
        v["effects"] = self.effects.summary();
        v["boulder"] = self.boulder.as_ref().map_or(Value::Null, Boulder::record);
        v
    }
    fn check(&self, record: &Value) -> Result<()> {
        let expected = self.describe();
        for (k, v) in expected.as_object().unwrap() {
            match k.as_str() {
                // Compare settings independently of the shader in the current executable.
                "cover_shader" => continue,
                "wind" => ensure!(
                    serde_json::from_value::<wind::Weather>(record[k].clone())?
                        == self.lighting.wind,
                    "Changed wind recipe"
                ),
                _ => ensure!(record[k] == *v, "Changed look setting or file: {k}"),
            }
        }
        Ok(())
    }
}

pub fn save(dir: &Path, hud: bool, rock: bool) -> Result<Value> {
    let mut stored = Bundle::active();
    stored.lighting.clean = !hud;
    if !rock {
        stored.boulder = None;
    }
    stored.write(dir)?;
    Ok(stored.describe())
}

pub fn verify(dir: &Path, record: &Value) -> Result<bool> {
    if record.get("look_file").is_none() && !dir.join("look.json").try_exists()? {
        return Ok(false);
    }
    Bundle::open(dir)?.check(record)?;
    Ok(true)
}

pub fn run(args: &[String]) -> Result<()> {
    let bundle = Bundle::active();
    let data = match args {
        #[cfg(not(fir_creek_standalone))]
        [op, src, out] if op == "retake" => return retake::run(Path::new(src), Path::new(out)),
        [op] if op == "validate" => bundle.describe(),
        [op] if op == "profile" => {
            print!("{}", pretty(&bundle.view()));
            return Ok(());
        }
        [op, dir] if op == "export" => bundle.export(Path::new(dir))?,
        [op, dir] if op == "diff" => bundle.diff(&Bundle::open(Path::new(dir))?)?,
        [op, key, raw, dir] if op == "set" => {
            let next = bundle.edit(key, raw)?;
            let diff = bundle.diff(&next)?;
            next.export(Path::new(dir))?;
            diff
        }
        _ => bail!(
            "Expected look profile | validate | export NEW_DIR | diff DIR | set /FILE/FIELD JSON NEW_DIR{}",
            if cfg!(fir_creek_standalone) {
                ""
            } else {
                " | retake SOURCE NEW_DIR"
            }
        ),
    };
    println!("{data}");
    Ok(())
}
