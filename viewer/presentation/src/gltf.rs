mod animation;
mod data;
mod geometry;
mod json;
mod material;
mod transform;

use crate::math::V;
use animation::{Clip, Skeleton};
use anyhow::{Context, Result, ensure};
use geometry::Primitive;
use std::ops::Range;
pub use transform::{Affine, Transform};

pub struct Image {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

pub struct Model {
    skeleton: Skeleton,
    clips: Vec<Clip>,
    images: Vec<Image>,
    primitives: Vec<Primitive>,
}

impl Model {
    pub fn from_glb(bytes: &[u8]) -> Result<Self> {
        let data = data::Data::read(bytes)?;
        let skeleton = Skeleton::read(&data).context("Read node hierarchy and skin")?;
        let clips = animation::clips(&data, &skeleton).context("Read animation clips")?;
        let (images, materials) = material::read(&data).context("Read base colours")?;
        let primitives = geometry::read(&data, &materials, skeleton.joints.len())
            .context("Read mesh primitives")?;
        Ok(Self {
            skeleton,
            clips,
            images,
            primitives,
        })
    }

    pub fn images(&self) -> &[Image] {
        &self.images
    }

    pub fn clips(&self) -> impl ExactSizeIterator<Item = (&str, f32)> {
        self.clips.iter().map(|clip| (clip.name.as_str(), clip.end))
    }

    pub fn joint_names(&self) -> impl ExactSizeIterator<Item = &str> {
        self.skeleton.joints.iter().map(|joint| joint.name.as_str())
    }

    pub fn sample(
        &self,
        clip: Option<usize>,
        seconds: f32,
        placement: Transform,
        out: &mut Pose,
    ) -> Result<()> {
        out.parts.clear();
        out.joints.clear();
        out.stream.clear();
        let result = self.sample_into(clip, seconds, placement, out);
        if result.is_err() {
            out.parts.clear();
            out.joints.clear();
        }
        result
    }

    fn sample_into(
        &self,
        clip: Option<usize>,
        seconds: f32,
        placement: Transform,
        out: &mut Pose,
    ) -> Result<()> {
        ensure!(seconds.is_finite() && seconds >= 0., "Invalid sample time");
        let clip = clip
            .map(|id| self.clips.get(id).context("Unknown clip"))
            .transpose()?;
        let placement = placement.affine()?;
        self.skeleton.evaluate(clip, seconds, placement, out)?;
        for primitive in &self.primitives {
            primitive.skin(out)?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Pose {
    local: Vec<Transform>,
    world: Vec<Affine>,
    joints: Vec<Affine>,
    palette: Vec<Affine>,
    vertices: Vec<([u8; 40], bool)>,
    stream: Vec<u8>,
    parts: Vec<(Range<usize>, material::Material)>,
}

pub struct Part<'a> {
    pub image: usize,
    pub factor: [f32; 3],
    pub double_sided: bool,
    pub vertices: &'a [u8],
}

impl Pose {
    pub fn joints(&self) -> &[Affine] {
        &self.joints
    }

    pub fn parts(&self) -> impl ExactSizeIterator<Item = Part<'_>> {
        self.parts.iter().map(|(range, material)| Part {
            image: material.image,
            factor: material.factor,
            double_sided: material.double_sided,
            vertices: &self.stream[range.clone()],
        })
    }
}

#[cfg(test)]
mod tests;
