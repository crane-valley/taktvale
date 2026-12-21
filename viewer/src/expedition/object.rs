use crate::math::V;
use anyhow::{Context, Result, bail, ensure};

const MAX_FACES: usize = 800_000;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub p: V,
    pub n: V,
    pub material: usize,
}
pub(crate) type Face = [u32; 3];
pub(crate) struct Model {
    pub vertices: Vec<Sample>,
    pub faces: Vec<Face>,
}

use std::collections::HashMap;
const MAX_STREAM: usize = 1_200_000;

fn index(raw: &str, count: usize) -> Result<u32> {
    let value: i32 = raw
        .parse()
        .context("Expected a position, texture or normal index")?;
    let offset = if value < 0 {
        count as i64 + i64::from(value)
    } else {
        i64::from(value) - 1
    };
    ensure!(
        offset >= 0 && offset < count as i64,
        "Missing or forward OBJ index"
    );
    Ok(offset as u32)
}
fn number(raw: &str) -> Result<f32> {
    let value: f32 = raw.parse().context("Expected a number")?;
    ensure!(value.abs() <= 1_000_000., "Unbounded OBJ attribute");
    Ok(value)
}
fn triple(raw: &[&str]) -> Result<V> {
    Ok(V(number(raw[0])?, number(raw[1])?, number(raw[2])?))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Basis {
    Provided(u32),
    Group(u32),
    Flat(u32),
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    p: u32,
    uv: Option<u32>,
    basis: Basis,
    material: usize,
}

struct Input<'a> {
    names: HashMap<&'a str, usize>,
    positions: Vec<V>,
    normals: Vec<V>,
    tex: usize,
    material: Option<usize>,
    smooth: Option<u32>,
    keys: HashMap<Key, u32>,
    groups: HashMap<(u32, u32), u32>,
    generated: Vec<Option<u32>>,
    model: Model,
}
impl Input<'_> {
    fn corner(&mut self, s: &str) -> Result<u32> {
        let mut fields = s.split('/');
        let p = index(fields.next().unwrap(), self.positions.len())?;
        let uv = fields.next();
        let normal = fields.next();
        ensure!(
            fields.next().is_none() && !(uv == Some("") && normal.is_none()),
            "Malformed vertex reference"
        );
        let uv = uv
            .filter(|x| !x.is_empty())
            .map(|x| index(x, self.tex))
            .transpose()?;
        let basis = if let Some(v) = normal {
            Basis::Provided(index(v, self.normals.len())?)
        } else if let Some(group) = self.smooth {
            Basis::Group(group)
        } else {
            Basis::Flat(self.model.faces.len() as u32)
        };
        let material = self
            .material
            .context("Choose a material with usemtl or define default")?;
        let key = Key {
            p,
            uv,
            basis,
            material,
        };
        if let Some(&i) = self.keys.get(&key) {
            return Ok(i);
        }
        let n = if let Basis::Provided(id) = basis {
            self.normals[id as usize]
        } else {
            V::default()
        };
        let i = self.model.vertices.len() as u32;
        self.keys.insert(key, i);
        // UV and material splits need distinct render vertices but can
        // still contribute to the same smooth normal.
        self.generated.push(match basis {
            Basis::Provided(_) => None,
            Basis::Group(group) => Some(*self.groups.entry((p, group)).or_insert(i)),
            Basis::Flat(_) => Some(i),
        });
        self.model.vertices.push(Sample {
            p: self.positions[p as usize],
            n,
            material,
        });
        Ok(i)
    }
    fn line(&mut self, line: &str) -> Result<()> {
        ensure!(line.len() <= 4096, "OBJ record too long");
        let line = line.split_once('#').map_or(line, |p| p.0);
        let words = line.split_ascii_whitespace().collect::<Vec<_>>();
        match words.as_slice() {
            [] | ["g" | "o" | "mtllib", ..] => {}
            ["v", xyz @ ..] if xyz.len() == 3 => {
                ensure!(self.positions.len() < MAX_STREAM, "Too many positions");
                self.positions.push(triple(xyz)?);
            }
            ["vt", uvw @ ..] if (1..=3).contains(&uvw.len()) => {
                ensure!(self.tex < MAX_STREAM, "Too many texture coordinates");
                for s in uvw {
                    number(s)?;
                }
                self.tex += 1;
            }
            ["vn", xyz @ ..] if xyz.len() == 3 => {
                ensure!(self.normals.len() < MAX_STREAM, "Too many normals");
                let normal = triple(xyz)?;
                ensure!(normal.length() >= 0.00001, "Zero normal");
                self.normals.push(normal.unit());
            }
            ["usemtl", name] => {
                self.material = Some(
                    *self
                        .names
                        .get(*name)
                        .context("Add the named material to the plan")?,
                )
            }
            ["s", "off" | "0"] => self.smooth = None,
            ["s", "on"] => self.smooth = Some(1),
            ["s", n] => {
                let id: u32 = n.parse().context("Invalid smoothing group")?;
                ensure!(id > 0, "Invalid smoothing group");
                self.smooth = Some(id);
            }
            ["f", a, b, c] => {
                ensure!(self.model.faces.len() < MAX_FACES, "Too many triangles");
                let face = [self.corner(a)?, self.corner(b)?, self.corner(c)?];
                let [a, b, c] = face.map(|i| self.model.vertices[i as usize].p);
                let normal = (b - a).cross(c - a);
                ensure!(normal.dot(normal) > 1e-20, "Degenerate face");
                for i in face {
                    if let Some(index) = self.generated[i as usize] {
                        let sample = &mut self.model.vertices[index as usize];
                        sample.n = sample.n + normal;
                    }
                }
                self.model.faces.push(face);
            }
            ["f", ..] => bail!("Triangulate polygons before import"),
            _ => bail!("Unknown or malformed OBJ record"),
        }
        Ok(())
    }
}

pub(crate) fn parse<'a>(s: &str, materials: impl Iterator<Item = &'a str>) -> Result<Model> {
    let names: HashMap<_, _> = materials.enumerate().map(|(i, name)| (name, i)).collect();
    let mut data = Input {
        material: names.get("default").copied(),
        names,
        positions: vec![],
        normals: vec![],
        tex: 0,
        keys: HashMap::new(),
        smooth: None,
        groups: HashMap::new(),
        generated: vec![],
        model: Model {
            vertices: vec![],
            faces: vec![],
        },
    };
    for (i, line) in s.trim_start_matches('\u{feff}').lines().enumerate() {
        data.line(line)
            .with_context(|| format!("OBJ line {}", i + 1))?;
    }
    ensure!(!data.model.faces.is_empty(), "No OBJ triangles");
    for (i, generated) in data.generated.into_iter().enumerate() {
        if let Some(root) = generated {
            if (root as usize) < i {
                data.model.vertices[i].n = data.model.vertices[root as usize].n;
                continue;
            }
            let v = &mut data.model.vertices[i];
            let length = v.n.length();
            ensure!(
                length > 1e-10 && length.is_finite(),
                "Invalid generated normal"
            );
            v.n = v.n * (1. / length);
        }
    }
    Ok(data.model)
}
