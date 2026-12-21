//! Retain immutable terrain blocks as players move across the map.
use crate::{
    lighting::Lamp,
    math::{Lens, V},
    mesh::Mesh,
};
use anyhow::{Result, ensure};
use std::sync::{Arc, Weak};
use wgpu::{Buffer, Device, RenderPass};

pub const MAX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_PAGES: usize = 192;

#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub centre: V,
    pub radius: f32,
}

impl Bounds {
    fn from_positions(data: &[u8]) -> Self {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in data.as_chunks::<40>().0 {
            for axis in 0..3 {
                let i = axis * 4;
                let p = f32::from_ne_bytes(v[i..i + 4].try_into().unwrap());
                lo[axis] = lo[axis].min(p);
                hi[axis] = hi[axis].max(p);
            }
        }
        let a = V(lo[0], lo[1], lo[2]);
        let b = V(hi[0], hi[1], hi[2]);
        Self {
            centre: (a + b) * 0.5,
            radius: (b - a).length() * 0.5 + 0.2,
        }
    }
    pub(super) fn visible(self, camera: Lens) -> bool {
        let d = self.centre - camera.eye;
        let z = d.dot(camera.forward);
        let inside = |axis, slope: f32| {
            d.dot(axis).abs() <= slope * z + self.radius * (1. + slope * slope).sqrt()
        };
        z + self.radius >= Lens::NEAR
            && z - self.radius <= Lens::FAR
            && inside(camera.right, camera.aspect / camera.focal)
            && inside(camera.up, 1. / camera.focal)
    }
}

pub struct Page {
    pub(crate) data: Box<[u8]>,
    pub(crate) bed: Option<Box<crate::cover::Bed>>,
    pub(crate) plants: Box<[crate::forest::Plant]>,
    pub lamps: Vec<Lamp>,
    bounds: Bounds,
}
impl Page {
    pub fn new(m: Mesh) -> Result<Arc<Self>> {
        ensure!(
            !m.data.is_empty() && m.data.len().is_multiple_of(120) && m.data.len() <= MAX_BYTES,
            "Invalid terrain block"
        );
        let bounds = Bounds::from_positions(&m.data);
        ensure!(
            bounds.radius.is_finite(),
            "Terrain outside the render frame"
        );
        Ok(Arc::new(Self {
            data: m.data.into_boxed_slice(),
            bed: m.bed,
            plants: m.plants.into_boxed_slice(),
            lamps: m.lights,
            bounds,
        }))
    }
    pub fn cpu_bytes(&self) -> usize {
        self.bytes()
            + std::mem::size_of_val(&*self.plants)
            + self.bed.as_deref().map_or(0, std::mem::size_of_val)
    }
    pub fn bytes(&self) -> usize {
        self.data.len()
    }
}
struct Resident {
    owner: Weak<Page>,
    buffer: Buffer,
    bounds: Bounds,
    count: u32,
}
impl Resident {
    fn matches(&self, p: &Arc<Page>) -> bool {
        self.owner.as_ptr() == Arc::as_ptr(p)
    }
}

#[derive(Default)]
pub struct Cache {
    blocks: Vec<Resident>,
    spare: Vec<Resident>,
    promoted: u64,
    urgent: u64,
    warmed: u64,
    changes: u64,
    uploaded: u64,
    evicted: u64,
    writes: u64,
    high: usize,
}
impl Cache {
    pub fn stats(&self) -> serde_json::Value {
        serde_json::json!({"resident":self.blocks.len(),"bytes":self.blocks.iter().map(|p|p.buffer.size()).sum::<u64>(),
            "spares":self.spare.len(),"urgent":self.urgent,"prefetch":self.warmed,"promotions":self.promoted,"changes":self.changes,
            "max_bytes":self.high,"uploaded_bytes":self.uploaded,"uploads":self.writes,"evictions":self.evicted})
    }
    pub fn prepare(
        &mut self,
        device: &Device,
        mesh: &Mesh,
        warm: bool,
        reserved: usize,
    ) -> Result<bool> {
        let pages = &mesh.pages;
        let changed = self.blocks.len() != pages.len()
            || !self.blocks.iter().zip(pages).all(|(b, p)| b.matches(p));
        if !changed && mesh.ahead.is_empty() && self.spare.is_empty() {
            return Ok(false);
        }
        let mut size = reserved + pages.iter().map(|p| p.bytes()).sum::<usize>();
        ensure!(
            pages.len() <= MAX_PAGES && size <= MAX_BYTES,
            "Resident terrain exceeds the page budget"
        );
        let limits = device.limits();
        let valid = |p: &Page| {
            p.bytes() as u64 <= limits.max_buffer_size
                && p.bytes() <= limits.max_storage_buffer_binding_size as usize
                && (p.bytes() / 120).div_ceil(64)
                    <= limits.max_compute_workgroups_per_dimension as usize
        };
        ensure!(
            pages.iter().all(|p| valid(p)),
            "Terrain exceeds device limits"
        );
        let mut old = std::mem::take(&mut self.spare);
        let mut upload = |p: &Arc<Page>| {
            self.writes += 1;
            self.uploaded += p.bytes() as u64;
            Resident {
                owner: Arc::downgrade(p),
                bounds: p.bounds,
                buffer: super::vertex_buffer(device, &p.data),
                count: (p.bytes() / 40) as u32,
            }
        };
        if changed {
            self.changes += 1;
            let mut current = std::mem::take(&mut self.blocks);
            for p in pages {
                let block = if let Some(i) = current.iter().position(|b| b.matches(p)) {
                    current.swap_remove(i)
                } else if let Some(i) = old.iter().position(|b| b.matches(p)) {
                    self.promoted += 1;
                    old.swap_remove(i)
                } else {
                    self.urgent += 1;
                    upload(p)
                };
                self.blocks.push(block);
            }
            old.extend(current);
        }
        if warm {
            let mut wrote = false;
            for p in &mesh.ahead {
                if size + p.bytes() > MAX_BYTES
                    || self.blocks.len() + self.spare.len() >= MAX_PAGES
                    || !valid(p)
                {
                    continue;
                }
                if let Some(i) = old.iter().position(|b| b.matches(p)) {
                    self.spare.push(old.swap_remove(i));
                } else if !wrote {
                    self.spare.push(upload(p));
                    self.warmed += 1;
                    wrote = true;
                } else {
                    continue;
                }
                size += p.bytes();
            }
        }
        self.high = self.high.max(size);
        self.evicted += old.len() as u64;
        Ok(changed)
    }
    pub fn near(&self, at: V, r: f32) -> impl Iterator<Item = (&Buffer, u32)> {
        self.blocks
            .iter()
            .filter(move |p| (p.bounds.centre - at).length() <= p.bounds.radius + r)
            .map(|p| (&p.buffer, p.count))
    }
    pub fn draw(&self, pass: &mut RenderPass<'_>, camera: Option<Lens>) {
        for p in &self.blocks {
            if camera.is_none_or(|c| p.bounds.visible(c)) {
                pass.set_vertex_buffer(0, p.buffer.slice(..));
                pass.draw(0..p.count, 0..1);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Camera, View, X, Z};
    #[test]
    fn frustum_rejection_keeps_blocks_crossing_the_sides() {
        let lens = Camera {
            azimuth: 0.,
            pitch: 0.,
            eye: V::default(),
            ..Camera::new(View::Free)
        }
        .lens(V::default(), V::default(), 1.);
        let visible = |p| {
            Bounds {
                centre: p,
                radius: 1.,
            }
            .visible(lens)
        };
        assert!(!visible(Z * 2.));
        assert!(!visible(-Z * 400.));
        assert!(visible(-Z * 10.));
        assert!(visible(-Z * 10. + X * 6.));
        assert!(!visible(-Z * 10. + X * 8.));
    }
}
