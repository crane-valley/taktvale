//! Stable addresses make it possible to prune one bough without rerolling the rest.
use super::{Form, Library, Plant};
use crate::{
    capture,
    math::{V, Y},
    mesh::Noise,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path, sync::OnceLock};
#[cfg(not(fir_creek_standalone))]
mod lab;
#[cfg(not(fir_creek_standalone))]
mod probe;
pub(super) mod skeleton;
#[cfg(test)]
mod tests;

const SOURCE: &[u8] = include_bytes!("../../../vegetation/trees.json");
const MAX: usize = 16384;
static ACTIVE: OnceLock<Profile> = OnceLock::new();

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    version: u8,
    fir: Species,
    maple: Species,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Species {
    seed: u32,
    growth: f32,
    levels: u8,
    spokes: u8,
    forks: u8,
    first_branch: f32,
    spread: f32,
    lift: f32,
    twist_deg: f32,
    lean: f32,
    leaf_scale: f32,
    pub wind: f32,
    wood: String,
    leaves: [String; 4],
    pruned: Vec<[u8; 2]>,
}

fn colour(hex: &str) -> u32 {
    u32::from_str_radix(&hex[1..], 16).expect("validated colour")
}
impl Species {
    fn verify(&mut self, form: Form) -> Result<()> {
        let fir = form == Form::Fir;
        let limbs = usize::from(self.levels) * usize::from(self.spokes);
        ensure!(
            (3..=16).contains(&self.levels)
                && (1..=9).contains(&self.spokes)
                && limbs <= if fir { 96 } else { 20 },
            "Choose 3 to 16 levels and 1 to 9 spokes, up to 96 fir or 20 maple limbs"
        );
        ensure!(
            (1..=if fir { 5 } else { 3 }).contains(&self.forks),
            "Use 1 to 5 fir or 1 to 3 maple forks"
        );
        for (field, value, lower, upper) in [
            ("growth", self.growth, 0.2, 1.),
            ("first_branch", self.first_branch, 0.12, 0.49),
            ("spread", self.spread, 0.08, if fir { 0.265 } else { 0.32 }),
            (
                "lift",
                self.lift,
                if fir { -0.075 } else { 0.08 },
                if fir { 0.14 } else { 0.34 },
            ),
            ("twist_deg", self.twist_deg, -180., 180.),
            ("lean", self.lean, -0.11, 0.11),
            ("leaf_scale", self.leaf_scale, 0.48, 1.28),
            ("wind", self.wind, 0., 2.),
        ] {
            ensure!(
                (lower..=upper).contains(&value),
                "{field} must be in {lower}..={upper}"
            );
        }
        for c in self.leaves.iter().chain([&self.wood]) {
            ensure!(
                c.len() == 7
                    && c.starts_with('#')
                    && c.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
                "Expected #rrggbb"
            );
        }
        self.pruned.sort_unstable();
        ensure!(
            self.pruned.len() < limbs
                && self
                    .pruned
                    .iter()
                    .all(|&[l, i]| l < self.levels && i < self.spokes)
                && self.pruned.windows(2).all(|p| p[0] != p[1]),
            "Use unique in-range [level,spoke] pairs and retain at least one bough"
        );
        Ok(())
    }
    pub fn wood(&self) -> u32 {
        colour(&self.wood)
    }
    pub fn palette(&self, index: usize) -> u32 {
        colour(&self.leaves[index])
    }
    pub fn spine(&self, u: f32) -> V {
        let y = u.clamp(-0.068, 0.994);
        let point = |v: f32| V(self.lean * v, v, self.lean * 0.58 * (v * 5.).sin());
        for pair in HEIGHTS.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if y <= b {
                return point(a).blend(point(b), (y - a) / (b - a));
            }
        }
        point(y)
    }
    pub fn stem(&self) -> [(V, f32); 6] {
        std::array::from_fn(|i| {
            (
                self.spine(HEIGHTS[i]),
                [0.047, 0.033, 0.022, 0.014, 0.008, 0.0018][i],
            )
        })
    }
    pub fn clearance(&self, form: Form) -> (V, V) {
        let lo = self.first_branch;
        let fir = form == Form::Fir;
        let radius = self.spread * if fir { 1.03 } else { 0.78 }
            + if fir { 0.01 } else { 0.106 * self.leaf_scale };
        let middle = if fir {
            lo + (1. - lo) * 0.386
        } else {
            (1. + lo + self.lift * 0.52) * 0.5
        };
        let height = if fir {
            (1. - lo) * 0.42
        } else {
            (1. - lo) * 0.34 + 0.047
        };
        (self.spine(middle), V(radius, height, radius))
    }
    pub fn scale(&self) -> f32 {
        0.28 + 0.72 * self.growth
    }
}
const HEIGHTS: [f32; 6] = [-0.068, 0.041, 0.26, 0.52, 0.76, 0.994];

pub fn get() -> &'static Profile {
    ACTIVE.get_or_init(|| Profile::read(SOURCE).expect("checked tree profile"))
}
pub(crate) fn fallback(v: Profile) {
    ACTIVE.get_or_init(|| v);
}
pub fn select(name: &str) -> Result<()> {
    let p = Profile::load(name)?;
    p.check_budget()?;
    ACTIVE
        .set(p)
        .map_err(|_| anyhow::anyhow!("Use --trees only once"))
}
pub fn verify(dir: &Path, look: &Value) -> Result<()> {
    let path = dir.join("trees.json");
    if look.get("trees").is_some() || path.try_exists()? {
        ensure!(
            look["trees"] == Profile::file(&path)?.summary(),
            "Changed tree profile"
        );
    }
    Ok(())
}

fn form(name: &str) -> Result<Form> {
    match name {
        "fir" => Ok(Form::Fir),
        "maple" => Ok(Form::Maple),
        _ => bail!("Choose fir or maple"),
    }
}
impl Profile {
    pub(crate) fn checked(bytes: &[u8]) -> Result<Self> {
        let p = Self::read(bytes)?;
        p.check_budget()?;
        Ok(p)
    }
    fn read(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= MAX, "Tree profile exceeds 16 KiB");
        let mut p: Self = serde_json::from_slice(bytes)?;
        let shape: Value = serde_json::from_slice(bytes)?;
        ensure!(
            p.version == 1 && shape["fir"].is_object() && shape["maple"].is_object(),
            "Expected named fields in a version 1 tree profile"
        );
        p.fir.verify(Form::Fir).context("Fir settings")?;
        p.maple.verify(Form::Maple).context("Maple settings")?;
        Ok(p)
    }
    fn file(path: &Path) -> Result<Self> {
        let mut bytes = vec![];
        File::open(path)?
            .take(MAX as u64 + 1)
            .read_to_end(&mut bytes)?;
        Self::read(&bytes)
    }
    fn load(name: &str) -> Result<Self> {
        if name == "default" {
            Self::read(SOURCE)
        } else {
            Self::file(Path::new(name))
        }
    }
    pub(super) fn species(&self, form: Form) -> &Species {
        match form {
            Form::Fir => &self.fir,
            Form::Maple => &self.maple,
            _ => unreachable!("a tree species"),
        }
    }
    pub fn text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap() + "\n"
    }
    pub fn summary(&self) -> Value {
        json!({"version":self.version,"sha256":capture::digest(self.text().as_bytes())})
    }
    fn value(&self) -> Value {
        serde_json::from_str(&self.text()).unwrap()
    }
    fn check_budget(&self) -> Result<Library> {
        Library::bake(self)
    }
    fn edit(&self, name: &str, key: &str, raw: &str) -> Result<Self> {
        ensure!(raw.len() <= 2048, "New value exceeds 2 KiB");
        form(name)?;
        let mut v = self.value();
        *v[name].get_mut(key).context("Unknown tree field")? = serde_json::from_str(raw)?;
        let result = Self::read(&serde_json::to_vec(&v)?)?;
        result.check_budget()?;
        Ok(result)
    }
    fn prune(&self, name: &str, id: [u8; 2], cut: bool) -> Result<Self> {
        let mut ids = self.species(form(name)?).pruned.clone();
        match (cut, ids.binary_search(&id)) {
            (true, Err(i)) => ids.insert(i, id),
            (false, Ok(i)) => {
                ids.remove(i);
            }
            (true, Ok(_)) => bail!("Branch already pruned"),
            (false, Err(_)) => bail!("Branch has no cut to restore"),
        }
        self.edit(name, "pruned", &serde_json::to_string(&ids)?)
    }
    fn diff(&self, other: &Self) -> Value {
        let (a, b) = (self.value(), other.value());
        let mut changes = vec![];
        for name in ["fir", "maple"] {
            for (k, v) in a[name].as_object().unwrap() {
                if v != &b[name][k] {
                    changes.push(json!({"species":name,"field":k,"before":v,"after":b[name][k]}));
                }
            }
        }
        json!({"changes":changes})
    }
}
pub fn plant(form: Form, at: V, h: f32, width: [f32; 2], rng: &mut Noise) -> Plant {
    let s = get().species(form);
    let yaw = rng.next() * std::f32::consts::TAU;
    let tint = s.palette((rng.next() * 4.) as usize);
    let height = h * s.scale();
    Plant::new(
        form,
        at,
        height,
        height * rng.between(width[0], width[1]),
        yaw,
        tint,
    )
}
pub fn run(args: &[String]) -> Result<()> {
    let p = get();
    match args {
        #[cfg(not(fir_creek_standalone))]
        [op] if op == "transitions" => lab::transitions()?,
        #[cfg(not(fir_creek_standalone))]
        [op] if op == "check" => pollster::block_on(probe::check(p))?,
        [op] if op == "profile" => print!("{}", p.text()),
        [op] if op == "validate" => println!(
            "{}",
            json!({"profile":p.summary(),"models":p.check_budget()?.stats()})
        ),
        [op, s, k, v] if op == "set" => print!("{}", p.edit(s, k, v)?.text()),
        [op, s, l, b] if op == "prune" || op == "restore" => print!(
            "{}",
            p.prune(s, [l.parse()?, b.parse()?], op == "prune")?.text()
        ),
        [op, name] if op == "diff" => println!("{}", p.diff(&Profile::load(name)?)),
        [op, s, v] if op == "inspect" => {
            let variant = v.parse::<usize>()?;
            ensure!(variant < 2, "Use variant 0 or 1");
            let form = form(s)?;
            let b = skeleton::Crown::new(p.species(form), form, variant);
            println!("{}", b.inspect(s, variant));
        }
        #[cfg(not(fir_creek_standalone))]
        [op, dir] if op == "study" => lab::study(Path::new(dir), None)?,
        #[cfg(not(fir_creek_standalone))]
        [op, s, v, n, dir] if op == "orbit" => {
            lab::study(Path::new(dir), Some((form(s)?, v.parse()?, n.parse()?)))?
        }
        _ => bail!(
            "Expected trees profile | validate | diff FILE | set SPECIES FIELD JSON | prune|restore SPECIES LEVEL SPOKE | inspect SPECIES VARIANT{}",
            if cfg!(fir_creek_standalone) {
                ""
            } else {
                " | check | transitions | study DIR | orbit SPECIES VARIANT FRAMES DIR"
            }
        ),
    }
    Ok(())
}
