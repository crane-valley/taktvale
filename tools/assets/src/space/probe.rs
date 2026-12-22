//! A bounded interchange check for evaluated data, independent of any DCC runtime.
use super::{Frame, cook, object, transform::*};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const HALF: i64 = 1 << 49;
type Units = [i64; 3];

#[derive(Deserialize)]
#[serde(transparent)]
struct Named<T>(
    #[serde(
        deserialize_with = "object",
        bound(deserialize = "T: Deserialize<'de>")
    )]
    T,
);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    version: u32,
    nodes: Vec<Named<Node>>,
    poses: Vec<Named<Pose>>,
    triangles: Vec<Named<Triangle>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    id: String,
    parent: Option<usize>,
    pivot: Point,
    rotation_order: String,
    bind: Affine,
    markers: Vec<Point>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pose {
    time: u32,
    local: Vec<Affine>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Skin {
    joint: usize,
    inverse_bind: Affine,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Triangle {
    node: usize,
    skin: Option<Named<Skin>>,
    points: [Point; 3],
    uv: [[f64; 2]; 3],
    normal: Point,
    tangent: [f64; 4],
}

#[derive(Serialize)]
struct Location {
    metres: Point,
    world_units: Units,
    region: [i32; 3],
    local: [u32; 3],
}

fn address(position: Units) -> Result<()> {
    ensure!(
        position.iter().all(|v| (-HALF..HALF).contains(v)),
        "World coordinate out of range"
    );
    Ok(())
}

fn locate(metres: Point, anchor: Units) -> Result<Location> {
    let mut world_units = anchor;
    for (v, m) in world_units.iter_mut().zip(metres) {
        let offset = (m * 4096.0).round();
        ensure!(
            offset.abs() < (2 * HALF) as f64,
            "Displacement out of range"
        );
        *v += offset as i64;
    }
    address(world_units)?;
    Ok(Location {
        metres,
        world_units,
        region: world_units.map(|x| x.div_euclid(262144) as i32),
        local: world_units.map(|x| x.rem_euclid(262144) as u32),
    })
}

fn globals(s: &Sample, frame: &Frame, local: impl Iterator<Item = Affine>) -> Result<Vec<Affine>> {
    let mut matrices: Vec<Affine> = Vec::new();
    for (Named(node), local) in s.nodes.iter().zip(local) {
        let m = frame
            .affine(local)
            .with_context(|| format!("Node {}", node.id))?;
        let m = match node.parent {
            Some(parent) => matrices[parent]
                .compose(m)
                .with_context(|| format!("Node {}", node.id))?,
            None => m,
        };
        matrices.push(m);
    }
    Ok(matrices)
}

fn unpack(s: &Sample, frame: &Frame) -> Result<Vec<Value>> {
    ensure!((1..=64).contains(&s.nodes.len()), "Expected 1 to 64 nodes");
    ensure!(
        s.poses.len() <= 64 && s.triangles.len() <= 64,
        "Too many poses or surface samples"
    );
    let mut ids = BTreeSet::new();
    let mut count = 0;
    let mut nodes = Vec::new();
    for (i, Named(node)) in s.nodes.iter().enumerate() {
        cook::token(&node.id).context("Node name")?;
        ensure!(ids.insert(&node.id), "Duplicate node {}", node.id);
        ensure!(
            node.parent.is_none_or(|p| p < i),
            "{} needs an earlier parent",
            node.id
        );
        ensure!(
            matches!(
                node.rotation_order.as_str(),
                "xyz" | "xzy" | "yxz" | "yzx" | "zxy" | "zyx" | "quaternion" | "matrix"
            ),
            "Unsupported rotation order"
        );
        count += node.markers.len();
        ensure!(count <= 256, "Too many markers");
        let pivot = frame.position(node.pivot)?;
        nodes.push(json!({
            "id":node.id, "parent":node.parent, "rotation_order":node.rotation_order,
            "pivot_m":pivot, "pivot_payload":frame.restore(pivot),
            "bind":frame.affine(node.bind).with_context(||format!("Node {}",node.id))?
        }));
    }
    let mut time = 0;
    for Named(pose) in &s.poses {
        ensure!(
            pose.time > time,
            "Pose times must increase after bind at zero"
        );
        time = pose.time;
        ensure!(
            pose.local.len() == s.nodes.len(),
            "Pose must describe each node"
        );
    }
    Ok(nodes)
}

fn triangle(
    face: &Triangle,
    frame: &Frame,
    flip_v: bool,
    bind: &[Affine],
    pose: &[Affine],
    anchor: Units,
) -> Result<Value> {
    let mesh = *bind.get(face.node).context("Missing mesh node")?;
    let transform = if let Some(Named(skin)) = &face.skin {
        let joint = *bind.get(skin.joint).context("Missing joint")?;
        let inverse = frame.affine(skin.inverse_bind)?;
        let posed = joint.compose(inverse)?;
        let close = |v: Point| v.iter().all(|d| d.abs() <= 1e-6);
        ensure!(
            close(minus(posed.offset(), mesh.offset()))
                && posed
                    .linear()
                    .into_iter()
                    .zip(mesh.linear())
                    .all(|(a, b)| close(minus(a, b))),
            "Joint and inverse bind do not recover the mesh"
        );
        pose[skin.joint].compose(inverse)?
    } else {
        pose[face.node]
    };
    let [tx, ty, tz, sign] = face.tangent;
    ensure!(sign.abs() == 1.0, "Expected tangent sign +1 or -1");
    let uv = face.uv.map(|[u, v]| [u, if flip_v { 1.0 - v } else { v }]);
    ensure!(
        uv.iter().flatten().all(|v| v.abs() <= 1e6),
        "UV out of range"
    );
    let [a, b, c] = face.points;
    for p in [a, b, c, face.normal, [tx, ty, tz]] {
        check(p)?;
    }
    let authored_normal = unit(face.normal)?;
    let authored_tangent = unit([tx, ty, tz])?;
    ensure!(
        dot(authored_normal, authored_tangent).abs() <= 1e-5,
        "Expected a tangent perpendicular to the normal"
    );
    let geom = unit(cross(minus(b, a), minus(c, a)))?;
    ensure!(
        dot(authored_normal, geom) > 0.0,
        "Winding disagrees with normal"
    );
    let points = [a, b, c]
        .into_iter()
        .map(|p| locate(transform.apply(frame.position(p)?)?, anchor))
        .collect::<Result<Vec<_>>>()?;
    let basis = frame.basis();
    let normal = transform.normal(mul(basis, authored_normal))?;
    let raw_tangent = mul(transform.linear(), mul(basis, authored_tangent));
    let parallel = dot(raw_tangent, normal);
    let tangent = unit(minus(raw_tangent, normal.map(|d| d * parallel)))?;
    let reversed = (det(basis) < 0.0) ^ (det(transform.linear()) < 0.0);
    let w = if reversed ^ flip_v { -sign } else { sign };
    let order = if reversed { [0, 2, 1] } else { [0, 1, 2] };
    Ok(json!({
        "node":face.node,"positions":points,"indices":order,"normal":normal,
        "uv":uv,"tangent":[tangent[0],tangent[1],tangent[2],w],
        "bitangent":cross(normal,tangent).map(|v|v*w)
    }))
}

pub(super) fn inspect(bytes: &[u8], frame: &Frame, flip_v: bool, anchor: Units) -> Result<Value> {
    address(anchor)?;
    let sample: Sample = crate::parse_object(bytes).context("Invalid space sample")?;
    ensure!(sample.version == 1, "Expected space sample version 1");
    let nodes = unpack(&sample, frame)?;
    let bind = globals(&sample, frame, sample.nodes.iter().map(|n| n.0.bind))?;
    let mut frames = Vec::new();
    let mut previous = Vec::<Units>::new();
    let mut render = |time: u32, world: &[Affine]| -> Result<()> {
        let mut objects = Vec::new();
        let mut current = Vec::new();
        for (i, Named(node)) in sample.nodes.iter().enumerate() {
            let m = world[i];
            let origin = locate(m.offset(), anchor)?;
            let step = previous.get(i).map(|last| {
                std::array::from_fn::<_, 3, _>(|axis| origin.world_units[axis] - last[axis])
            });
            current.push(origin.world_units);
            let mut markers = Vec::new();
            for &p in &node.markers {
                markers.push(locate(m.apply(frame.position(p)?)?, anchor)?);
            }
            objects.push(json!({"id":node.id,"matrix":m,"origin":origin,"step_units":step,"markers":markers}));
        }
        let triangles = sample
            .triangles
            .iter()
            .enumerate()
            .map(|(i, Named(t))| {
                triangle(t, frame, flip_v, &bind, world, anchor)
                    .with_context(|| format!("Triangle {i}"))
            })
            .collect::<Result<Vec<_>>>()?;
        let [n, d] = frame.seconds_per_unit;
        frames.push(json!({"time":time,"seconds":f64::from(time)*f64::from(n)/f64::from(d),"nodes":objects,"triangles":triangles}));
        previous = current;
        Ok(())
    };
    render(0, &bind)?;
    for Named(pose) in &sample.poses {
        let world = globals(&sample, frame, pose.local.iter().copied())?;
        render(pose.time, &world)?;
    }
    Ok(json!({"anchor_units":anchor,"nodes":nodes,"frames":frames}))
}
