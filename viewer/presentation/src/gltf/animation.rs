//! An explicit parent-first traversal works even when the skin palette, node
//! array and traversal all use different orders.
use super::{
    Affine, Pose, Transform,
    data::{Data, default_num, fields, floats, id, list, one},
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeSet;

mod tracks;
pub(super) use tracks::Clip;

pub(super) struct Joint {
    pub name: String,
    node: usize,
    inverse_bind: Affine,
}

pub(super) struct Skeleton {
    locals: Vec<Transform>,
    matrices: Vec<Option<Affine>>,
    parents: Vec<Option<usize>>,
    order: Vec<usize>,
    mesh: usize,
    pub joints: Vec<Joint>,
}

impl Skeleton {
    pub fn read(data: &Data<'_>) -> Result<Self> {
        let root = &data.root;
        let nodes = list(root, "nodes", 512)?;
        let count = nodes.len();
        let mut parents = vec![None; count];
        let mut matrices = vec![None; count];
        let mut locals = vec![Transform::default(); count];
        let mut mesh = None;
        let skins = list(root, "skins", 1)?;
        for (i, node) in nodes.iter().enumerate() {
            fields(
                node,
                &[
                    "children",
                    "matrix",
                    "mesh",
                    "rotation",
                    "scale",
                    "skin",
                    "translation",
                ],
            )?;
            if let Some(m) = node.get("matrix") {
                ensure!(
                    ["translation", "rotation", "scale"]
                        .iter()
                        .all(|k| node.get(*k).is_none()),
                    "Mixed matrix and TRS in node {i}"
                );
                let matrix = Affine::from_matrix(floats(m)?)?;
                let [x, y, z, _] = matrix.0;
                ensure!(
                    [(x, y), (x, z), (y, z)]
                        .iter()
                        .all(|(a, b)| a.dot(*b).abs() <= 1e-5 * a.length() * b.length()),
                    "Sheared node matrix"
                );
                matrices[i] = Some(matrix);
            } else {
                let t = &mut locals[i];
                if let Some(v) = node.get("translation") {
                    t.translation = floats(v)?;
                }
                if let Some(v) = node.get("rotation") {
                    t.rotation = floats(v)?;
                }
                if let Some(v) = node.get("scale") {
                    t.scale = floats(v)?;
                }
                t.affine().with_context(|| format!("Node {i}"))?;
            }
            if let Some(m) = node.get("mesh") {
                ensure!(
                    m == 0 && mesh.replace(i).is_none(),
                    "Expected a single mesh node"
                );
                ensure!(
                    skins.is_empty() == node.get("skin").is_none(),
                    "Missing or unexpected skin"
                );
            }
            if let Some(s) = node.get("skin") {
                ensure!(
                    node.get("mesh").is_some() && s == 0,
                    "Invalid skin reference"
                );
            }
            for child in list(node, "children", count)? {
                let child = id(child, count)?;
                ensure!(
                    parents[child].replace(i).is_none(),
                    "Multiple parents for node {child}"
                );
            }
        }
        let mesh = mesh.context("Missing mesh node")?;
        let scene = one(root, "scenes")?;
        fields(scene, &["nodes"])?;
        ensure!(default_num(root, "scene", 0)? == 0, "Invalid default scene");
        let mut order = Vec::new();
        let mut roots = vec![None; count];
        for entry in list(scene, "nodes", count)? {
            let i = id(entry, count)?;
            ensure!(
                parents[i].is_none() && roots[i].is_none(),
                "Invalid scene root"
            );
            roots[i] = Some(i);
            order.push(i);
        }
        let mut cursor = 0;
        while cursor < order.len() {
            let i = order[cursor];
            cursor += 1;
            for child in list(&nodes[i], "children", count)? {
                let child = id(child, count)?;
                roots[child] = roots[i];
                order.push(child);
            }
        }
        ensure!(
            order.len() == count,
            "Node cycle or node outside the selected scene"
        );
        let mut skeleton = Self {
            locals,
            matrices,
            parents,
            order,
            mesh,
            joints: Vec::new(),
        };
        if let [skin] = skins {
            skeleton.read_skin(data, nodes, skin, &roots)?;
        }
        Ok(skeleton)
    }

    fn read_skin(
        &mut self,
        data: &Data<'_>,
        nodes: &[Value],
        skin: &Value,
        roots: &[Option<usize>],
    ) -> Result<()> {
        fields(skin, &["joints", "inverseBindMatrices", "skeleton"])?;
        let joints = list(skin, "joints", 256)?;
        ensure!(!joints.is_empty(), "Missing joint palette");
        let inverse = skin
            .get("inverseBindMatrices")
            .map(|v| data.accessor(v))
            .transpose()?;
        if let Some(inverse) = inverse {
            inverse.packed()?;
            ensure!(inverse.count == joints.len(), "Wrong inverse bind count");
        }
        let top = skin
            .get("skeleton")
            .map(|v| id(v, nodes.len()))
            .transpose()?;
        let mut seen = BTreeSet::new();
        for (i, j) in joints.iter().enumerate() {
            let node = id(j, nodes.len())?;
            ensure!(seen.insert(node), "Duplicate joint node");
            if let Some(root) = top {
                let mut p = Some(node);
                while let Some(ancestor) = p
                    && ancestor != root
                {
                    p = self.parents[ancestor];
                }
                ensure!(p == Some(root), "Joint outside skeleton root");
            }
            if let Some(first) = self.joints.first() {
                ensure!(roots[first.node] == roots[node], "Disconnected joint trees");
            }
            let name = nodes[node]["name"].as_str().unwrap_or_default().to_owned();
            let inverse_bind = match inverse {
                Some(m) => Affine::from_matrix(m.values(i)?)?,
                None => Affine::IDENTITY,
            };
            self.joints.push(Joint {
                name,
                node,
                inverse_bind,
            });
        }
        Ok(())
    }

    pub fn evaluate(
        &self,
        clip: Option<&Clip>,
        seconds: f32,
        placement: Affine,
        pose: &mut Pose,
    ) -> Result<()> {
        pose.local.clone_from(&self.locals);
        if let Some(clip) = clip {
            clip.apply(seconds, &mut pose.local)?;
        }
        pose.world.resize(self.locals.len(), Affine::IDENTITY);
        for &i in &self.order {
            let parent = self.parents[i].map_or(placement, |p| pose.world[p]);
            let local = match self.matrices[i] {
                Some(m) => m,
                None => pose.local[i].affine()?,
            };
            pose.world[i] = parent.compose(local)?;
        }
        pose.palette.clear();
        if self.joints.is_empty() {
            pose.palette.push(pose.world[self.mesh]);
        }
        // A skinned mesh uses joint globals directly, without applying its own node again.
        for joint in &self.joints {
            let world = pose.world[joint.node];
            pose.joints.push(world);
            pose.palette.push(world.compose(joint.inverse_bind)?);
        }
        Ok(())
    }
}

pub(super) fn clips(data: &Data<'_>, skeleton: &Skeleton) -> Result<Vec<Clip>> {
    let mut budget = 262_144usize;
    list(&data.root, "animations", 64)?
        .iter()
        .enumerate()
        .map(|(i, clip)| {
            Clip::read(data, clip, skeleton, &mut budget).with_context(|| format!("Clip {i}"))
        })
        .collect()
}
