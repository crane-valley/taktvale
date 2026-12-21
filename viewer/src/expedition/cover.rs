//! Presentation-only vegetation on streamed ground and eligible static faces.
pub mod boulder;
pub(crate) const KERNEL: &str = include_str!("cover/scatter.wgsl");
#[cfg(not(fir_creek_standalone))]
mod faces;
#[cfg(not(fir_creek_standalone))]
pub(crate) mod gpu;
#[cfg(not(fir_creek_standalone))]
mod lab;
#[cfg(test)]
mod tests;

use crate::{capture, math::V};
use anyhow::{Context, Result, bail, ensure};
#[cfg(not(fir_creek_standalone))]
pub use faces::Bed;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path, sync::OnceLock};

pub const BYTES: usize = 8192;
pub const BUDGET: usize = 1024 * 1024;
const SAMPLE: &[u8] = include_bytes!("../../vegetation/cover.json");
static COVER: OnceLock<Recipe> = OnceLock::new();
pub fn get() -> &'static Recipe {
    COVER.get_or_init(|| Recipe::read(SAMPLE).expect("checked cover profile"))
}
pub(crate) fn fallback(v: Recipe) {
    COVER.get_or_init(|| v);
}
pub fn select(value: &str) -> Result<()> {
    COVER
        .set(Recipe::load(value)?)
        .map_err(|_| anyhow::anyhow!("Use --cover only once"))
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    version: u8,
    seed: u32,
    grass: Layer,
    moss: Layer,
}
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Layer {
    terrain_per_m2: f32,
    mesh_per_m2: f32,
    patch_m: i32,
    threshold: f32,
    min_up: f32,
    wet_bias: f32,
    height_m: [f32; 2],
    wind: f32,
    colours: [String; 2],
}
impl Layer {
    fn check(&self) -> Result<()> {
        ensure!(
            (1..=32).contains(&self.patch_m),
            "Choose an integer patch_m in 1..=32"
        );
        for (name, x, min, max) in [
            ("terrain_per_m2", self.terrain_per_m2, 0., 32.),
            ("mesh_per_m2", self.mesh_per_m2, 0., 160.),
            ("threshold", self.threshold, 0., 1.),
            ("min_up", self.min_up, 0., 1.),
            ("wet_bias", self.wet_bias, -1., 1.),
            ("wind", self.wind, 0., 1.),
        ] {
            ensure!((min..=max).contains(&x), "{name} must be in {min}..={max}");
        }
        let [lo, hi] = self.height_m;
        ensure!(
            lo >= 0.01 && lo <= hi && hi <= 0.8,
            "Use ordered height_m in 0.01..=0.8"
        );
        for c in &self.colours {
            ensure!(
                c.len() == 7
                    && c.starts_with('#')
                    && c.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
                "Use #rrggbb colours"
            );
        }
        Ok(())
    }
    fn colours(&self) -> [V; 2] {
        self.colours
            .each_ref()
            .map(|c| V::rgb(u32::from_str_radix(&c[1..], 16).expect("validated tint")))
    }
}
impl Recipe {
    pub fn read(raw: &[u8]) -> Result<Self> {
        ensure!(raw.len() <= BYTES, "Cover profile exceeds 8 KiB");
        let r: Self = serde_json::from_slice(raw)?;
        let value: Value = serde_json::from_slice(raw)?;
        ensure!(
            r.version == 1 && value["grass"].is_object() && value["moss"].is_object(),
            "Expected named fields in a version 1 cover profile"
        );
        r.grass.check().context("Grass settings")?;
        r.moss.check().context("Moss settings")?;
        Ok(r)
    }
    fn load(path: &str) -> Result<Self> {
        match path {
            "default" => Self::read(SAMPLE),
            "off" => {
                let mut r = Self::read(SAMPLE)?;
                for l in [&mut r.grass, &mut r.moss] {
                    l.terrain_per_m2 = 0.;
                    l.mesh_per_m2 = 0.;
                }
                Ok(r)
            }
            _ => {
                let mut raw = vec![];
                File::open(path)?
                    .take(BYTES as u64 + 1)
                    .read_to_end(&mut raw)?;
                Self::read(&raw)
            }
        }
    }
    pub fn text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap() + "\n"
    }
    pub fn enabled(&self) -> bool {
        self.rate(false) > 0. || self.rate(true) > 0.
    }
    fn rate(&self, mesh: bool) -> f32 {
        if mesh {
            self.grass.mesh_per_m2.max(self.moss.mesh_per_m2)
        } else {
            self.grass.terrain_per_m2.max(self.moss.terrain_per_m2)
        }
    }
    pub fn summary(&self) -> Value {
        json!({"version":self.version,"enabled":self.enabled(),"sha256":capture::digest(self.text().as_bytes())})
    }
    fn value(&self) -> Value {
        serde_json::from_str(&self.text()).unwrap()
    }
    fn edit(&self, layer: &str, key: &str, s: &str) -> Result<Self> {
        ensure!(s.len() <= 1024, "Value exceeds one KiB");
        let mut v = self.value();
        let obj = match layer {
            "grass" | "moss" => &mut v[layer],
            "" if key == "seed" => &mut v,
            _ => bail!("Expected grass, moss or seed"),
        };
        *obj.get_mut(key).context("Unknown cover field")? = serde_json::from_str(s)?;
        Self::read(&serde_json::to_vec(&v)?)
    }
    fn diff(&self, other: &Self) -> Value {
        let (a, b) = (self.value(), other.value());
        let mut changes = vec![];
        if self.seed != other.seed {
            changes.push(json!({"field":"seed","before":self.seed,"after":other.seed}));
        }
        for l in ["grass", "moss"] {
            for (k, x) in a[l].as_object().unwrap() {
                if x != &b[l][k] {
                    changes.push(json!({"layer":l,"field":k,"before":x,"after":b[l][k]}));
                }
            }
        }
        json!({"changes":changes})
    }
}
pub fn verify(dir: &Path, look: &Value) -> Result<()> {
    let path = dir.join("cover.json");
    if look.get("cover").is_some() || look.get("cover_shader").is_some() || path.try_exists()? {
        let mut raw = vec![];
        File::open(path)?
            .take(BYTES as u64 + 1)
            .read_to_end(&mut raw)?;
        ensure!(
            look["cover"] == Recipe::read(&raw)?.summary(),
            "Changed ground cover recipe"
        );
    }
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let r = get();
    match args {
        [s] if s == "profile" => print!("{}", r.text()),
        [s] if s == "validate" => println!(
            "{}",
            json!({"profile":r.summary(),"boulder":boulder::summary()})
        ),
        [s] if s == "model" => print!("{}", std::str::from_utf8(boulder::SLATE)?),
        [s, l, k, v] if s == "set" => print!("{}", r.edit(l, k, v)?.text()),
        [s, k, v] if s == "set" && k == "seed" => print!("{}", r.edit("", k, v)?.text()),
        [s, next] if s == "diff" => println!("{}", r.diff(&Recipe::load(next)?)),
        #[cfg(not(fir_creek_standalone))]
        [s] if s == "check" => pollster::block_on(gpu::check(r))?,
        #[cfg(not(fir_creek_standalone))]
        [s, dir] if s == "study" => lab::study(Path::new(dir), None)?,
        #[cfg(not(fir_creek_standalone))]
        [s, view, n, dir] if s == "orbit" => lab::study(Path::new(dir), Some((view, n.parse()?)))?,
        _ => bail!(
            "Expected cover profile | model | validate | set LAYER FIELD JSON | set seed UINT | diff OTHER{}",
            if cfg!(fir_creek_standalone) {
                ""
            } else {
                " | check | study NEW_DIR | orbit VIEW FRAMES NEW_DIR"
            }
        ),
    }
    Ok(())
}
