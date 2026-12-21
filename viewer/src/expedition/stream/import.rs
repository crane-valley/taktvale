mod object;
mod reduce;
#[cfg(test)]
mod tests;

use super::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs::File, io::Read};

const MAX_FACES: usize = 800_000;
const MAX_COPIES: usize = 1_200_000;
const MAX_CLUSTERS: usize = 3_200;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u8,
    scene: String,
    cluster_triangles: usize,
    max_displacement_m: [f32; 2],
    materials: Vec<Finish>,
    instances: Vec<Instance>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Finish {
    name: String,
    rgb: [u8; 3],
    surface: Surface,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Surface {
    Stone,
    Grass,
    Gold,
    Wood,
    Cloth,
    Glaze,
}
impl Surface {
    fn kind(self) -> f32 {
        match self {
            Self::Stone => crate::mesh::STONE,
            Self::Grass => crate::mesh::TURF,
            Self::Gold => crate::mesh::GOLD,
            Self::Wood => crate::mesh::WOOD,
            Self::Cloth => crate::mesh::CLOTH,
            Self::Glaze => 19.,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Instance {
    name: String,
    position: [f32; 3],
    yaw_deg: f32,
    scale: f32,
}
fn names<'a>(items: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut names = BTreeSet::new();
    for name in items {
        ensure!(
            (1..=64).contains(&name.len())
                && name
                    .bytes()
                    .all(|x| x.is_ascii_alphanumeric() || b"_-.".contains(&x))
                && names.insert(name),
            "Use unique, short ASCII names"
        );
    }
    Ok(())
}
impl Plan {
    fn parse(bytes: &[u8]) -> Result<(Plan, Scene)> {
        let p: Self = serde_json::from_slice(bytes).context("Invalid mesh plan")?;
        ensure!(
            p.version == 1
                && (128..=8192).contains(&p.cluster_triangles)
                && (1..=64).contains(&p.materials.len())
                && (1..=32).contains(&p.instances.len()),
            "Unsupported mesh plan, cluster size, material or instance count"
        );
        let [base, middle] = p.max_displacement_m;
        ensure!(
            (0.0001..=64.).contains(&base) && (0.0001..base).contains(&middle),
            "Use decreasing positive displacement limits in metres"
        );
        names(p.instances.iter().map(|v| v.name.as_str()))?;
        names(p.materials.iter().map(|v| v.name.as_str()))?;
        for v in &p.instances {
            ensure!(
                v.yaw_deg.abs() <= 360.
                    && (0.001..=256.).contains(&v.scale)
                    && v.position.iter().all(|x| x.abs() <= 480.),
                "Invalid transform for {}",
                v.name
            );
        }
        let scene = Scene::parse(&p.scene)?;
        Ok((p, scene))
    }
}

pub fn template(scene: Scene) -> Result<()> {
    let p = json!({"version":1,"scene":scene.name(),"cluster_triangles":2048,"max_displacement_m":[0.25,0.08],
        "materials":[{"name":"default","rgb":[179,175,148],"surface":"stone"}],
        "instances":[{"name":"landmark","position":[0,0,-15],"yaw_deg":0,"scale":1}]});
    println!("{}", serde_json::to_string_pretty(&p)?);
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    p: V,
    n: V,
    material: usize,
}
type Face = [u32; 3];
struct Model {
    vertices: Vec<Sample>,
    faces: Vec<Face>,
}
struct Levels {
    base: Vec<Face>,
    middle: Vec<Face>,
    fine: Vec<Face>,
    error: [f32; 2],
}
impl Instance {
    fn place(&self, vertices: &[Sample]) -> Result<Vec<Sample>> {
        let yaw = self.yaw_deg.to_radians();
        let [x, y, z] = self.position;
        let mut out = Vec::with_capacity(vertices.len());
        for v in vertices {
            let p = V(x, y, z) + v.p.offset(yaw) * self.scale;
            ensure!(
                p.array().iter().all(|a| a.abs() <= 500.),
                "Vertex outside scene for {}",
                self.name
            );
            out.push(Sample {
                p,
                n: v.n.offset(yaw),
                material: v.material,
            });
        }
        Ok(out)
    }
}
fn validate_placement(
    levels: &[Levels],
    source: &[Sample],
    placed: &[Sample],
    instance: &Instance,
) -> Result<()> {
    let yaw = instance.yaw_deg.to_radians();
    for piece in levels {
        for &f in piece.fine.iter().chain(&piece.middle).chain(&piece.base) {
            let [a, b, c] = f.map(|i| source[i as usize].p);
            let [u, v, w] = f.map(|i| placed[i as usize].p);
            let reference = (b - a).cross(c - a).offset(yaw);
            let normal = (v - u).cross(w - u);
            ensure!(
                normal.dot(normal) > 1e-20 && normal.dot(reference) > 0.,
                "Transform for {} collapses or flips a triangle",
                instance.name
            );
        }
    }
    Ok(())
}
fn bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let file = File::open(path).with_context(|| format!("Open {}", path.display()))?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file() && metadata.len() <= limit as u64,
        "Input must be a bounded regular file"
    );
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "Input grew past its limit");
    Ok(bytes)
}

pub(crate) fn boulder(bytes: &[u8]) -> Result<Mesh> {
    let materials = [
        ("default", [117, 110, 96]),
        ("stone", [137, 132, 120]),
        ("bare", [89, 83, 82]),
    ]
    .map(|(name, rgb)| Finish {
        name: name.to_owned(),
        rgb,
        surface: Surface::Stone,
    });
    let model = object::parse(
        std::str::from_utf8(bytes).context("Expected a UTF-8 OBJ")?,
        &materials,
    )?;
    ensure!(
        model.faces.len() <= 512,
        "Use at most 512 triangles per boulder"
    );
    let mut mesh = Mesh::default();
    for face in model.faces {
        let [a, b, c] = face.map(|i| model.vertices[i as usize].p);
        ensure!(
            (b - a).cross(c - a).length() > 1e-5,
            "Boulder triangle below minimum area"
        );
        for i in face {
            let Sample { p, n, material } = model.vertices[i as usize];
            ensure!(
                p.0.abs().max(p.2.abs()) <= 1.6 && (-1.0..=2.5).contains(&p.1),
                "Boulder vertices must fit within +/-1.6 m horizontally and -1..=2.5 m vertically"
            );
            let [r, g, b] = materials[material].rgb.map(f32::from);
            let k = if materials[material].name == "bare" {
                crate::mesh::STONE
            } else {
                14.
            };
            mesh.vertex(p, n, V(r, g, b) * (1. / 255.), k);
        }
    }
    Ok(mesh)
}

fn add(m: &mut Mesh, plan: &Plan, source: Model) -> Result<Value> {
    let n = source.faces.len();
    let count = plan.instances.len();
    ensure!(n * count <= MAX_COPIES, "Too many instanced triangles");
    let chunks = reduce::partition(source.faces, &source.vertices, plan.cluster_triangles);
    ensure!(
        chunks.len() * count <= MAX_CLUSTERS,
        "Use fewer copies or larger clusters"
    );
    let largest = plan.instances.iter().map(|v| v.scale).fold(0f32, f32::max);
    let limits = plan.max_displacement_m.map(|v| v / largest);
    let shared = reduce::shared_vertices(&chunks, source.vertices.len());
    let levels = chunks
        .into_iter()
        .map(|faces| reduce::simplify(faces, &source.vertices, &shared, limits))
        .collect::<Result<Vec<_>>>()?;
    let colours = plan
        .materials
        .iter()
        .map(|f| {
            let [r, g, b] = f.rgb;
            (
                V(f32::from(r), f32::from(g), f32::from(b)) * (1. / 255.),
                f.surface.kind(),
            )
        })
        .collect::<Vec<_>>();
    let mut totals = [0usize; 3];
    let mut worst = [0f32; 2];
    let mut fixed = 0;
    for piece in &levels {
        totals[0] += piece.base.len();
        totals[1] += piece.middle.len();
        totals[2] += piece.fine.len();
        if piece.base.len() == piece.fine.len() {
            fixed += 1;
        }
        for (maximum, distance) in worst.iter_mut().zip(piece.error) {
            *maximum = maximum.max(distance);
        }
    }
    ensure!(
        worst
            .iter()
            .zip(limits)
            .all(|(v, limit)| *v <= limit * 1.0001),
        "Reduction exceeded a displacement limit"
    );
    ensure!(
        m.count() as usize / 3 + totals[0] * count <= MAX_ROOT as usize,
        "Source exceeds the base triangle budget"
    );
    let mut placements = vec![];
    for instance in &plan.instances {
        let vertices = instance.place(&source.vertices)?;
        validate_placement(&levels, &source.vertices, &vertices, instance)?;
        let draw = |m: &mut Mesh, faces: &[Face]| {
            for f in faces {
                for &i in f {
                    let v = vertices[i as usize];
                    let (rgb, kind) = colours[v.material];
                    m.vertex(v.p, v.n, rgb, kind);
                }
            }
        };
        for piece in &levels {
            if piece.base.len() == piece.fine.len() {
                draw(m, &piece.fine);
            } else {
                let mid = (piece.error[1] * instance.scale).max(0.0001);
                let base = (piece.error[0] * instance.scale).max(mid + 0.0001);
                m.graded_patch([base, mid], |m, grade| {
                    draw(
                        m,
                        match grade {
                            Grade::Base => &piece.base,
                            Grade::Middle => &piece.middle,
                            Grade::Fine | Grade::Native => &piece.fine,
                        },
                    )
                });
            }
        }
        placements.push(
            json!({"name":instance.name,"max_displacement_m":worst.map(|v|v*instance.scale)}),
        );
    }
    ensure!(totals[2] == n, "Missing source faces");
    Ok(
        json!({"source_vertices":source.vertices.len(),"source_triangles":n,"clusters_per_instance":levels.len(),
        "fixed_clusters_per_instance":fixed,"base_triangles":totals[0]*count,"middle_triangles":totals[1]*count,
        "fine_triangles":totals[2]*count,"instances":placements}),
    )
}

pub fn run(obj: &Path, path: &Path, out: Option<&Path>) -> Result<()> {
    if let Some(out) = out {
        ensure!(!out.try_exists()?, "Use a new archive path");
    }
    let plan_bytes = bounded(path, 64 * 1024)?;
    let (plan, scene) = Plan::parse(&plan_bytes)?;
    let source = bounded(obj, 64 * MIB)?;
    let model = object::parse(
        std::str::from_utf8(&source).context("Expected a UTF-8 OBJ")?,
        &plan.materials,
    )?;
    let mut mesh = cook::compile(scene, true);
    let summary = add(&mut mesh, &plan, model)?;
    cook::check_mesh(&mesh)?;
    let mut result = json!({"version":1,"scene":scene.name(),"import":summary,"collision":"unchanged",
        "source_sha256":codec::digest_hex(&codec::hash(&source)),
        "plan_sha256":codec::digest_hex(&codec::hash(&plan_bytes))});
    if let Some(out) = out {
        result["archive"] = cook::write_archive(scene, out, mesh)?;
    }
    println!("{result}");
    Ok(())
}
