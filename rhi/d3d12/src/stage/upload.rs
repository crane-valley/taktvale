//! CPU-written globals and dynamic triangle lists for a retired frame slot.
use crate::{
    objects::{self, MeshSource},
    resource::buffer,
};
use anyhow::{Context, Result, ensure};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_CONSTANT_BUFFER_DATA_PLACEMENT_ALIGNMENT, D3D12_HEAP_TYPE_UPLOAD,
    D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ, D3D12_VERTEX_BUFFER_VIEW,
    ID3D12Device, ID3D12Resource,
};

const GLOBALS_BYTES: usize = D3D12_CONSTANT_BUFFER_DATA_PLACEMENT_ALIGNMENT as usize;
const VERTEX_BYTES: usize = 40;
const TRIANGLE_BYTES: usize = 3 * VERTEX_BYTES;
const MIN_CAPACITY: usize = 64 << 10;
const MAX_CAPACITY: usize = 32 << 20;

pub(super) fn use_worker(bytes: usize, budget: usize) -> bool {
    // The owner and the scene pipeline can already occupy two threads.
    bytes >= (64 << 20) && budget >= 3
}

pub(super) fn with_landscape<T>(
    device: &ID3D12Device,
    world: &[u8],
    parallel: bool,
    setup: impl FnOnce() -> Result<T>,
) -> Result<(T, Option<Vec<MeshSource>>)> {
    if !parallel {
        return Ok((setup()?, None));
    }
    let fill = objects::reserve_landscape(device, world.chunks(super::PAGE))?;
    std::thread::scope(|scope| {
        let Ok(worker) = std::thread::Builder::new()
            .name("stage-landscape".into())
            .spawn_scoped(scope, fill)
        else {
            return Ok((setup()?, None));
        };
        let state = setup();
        let pages = worker
            .join()
            .map_err(|_| anyhow::anyhow!("Landscape upload worker panicked"))?;
        Ok((state?, Some(pages?)))
    })
}

#[derive(Default)]
pub(super) struct Upload {
    resource: Option<ID3D12Resource>,
    capacity: usize,
}

pub(super) struct Bindings {
    pub globals: u64,
    pub actors: Option<D3D12_VERTEX_BUFFER_VIEW>,
    pub particles: Option<D3D12_VERTEX_BUFFER_VIEW>,
    pub hud: Option<D3D12_VERTEX_BUFFER_VIEW>,
}

struct Layout {
    actors_at: usize,
    particles_at: usize,
    hud_at: usize,
    bytes: usize,
}

impl Layout {
    fn new(actors: usize, particles: usize, hud: usize, contacts: bool) -> Result<Self> {
        ensure!(
            [actors, particles, hud]
                .into_iter()
                .all(|n| n.is_multiple_of(TRIANGLE_BYTES)),
            "Stage upload requires complete 40-byte vertex triangles"
        );
        let actors_at = if contacts {
            2 * GLOBALS_BYTES
        } else {
            GLOBALS_BYTES
        };
        let particles_at = actors_at
            .checked_add(actors)
            .context("Stage actor upload overflow")?;
        let hud_at = particles_at
            .checked_add(particles)
            .context("Stage particle upload overflow")?;
        let bytes = hud_at
            .checked_add(hud)
            .context("Stage HUD upload overflow")?;
        ensure!(
            bytes <= MAX_CAPACITY,
            "Stage upload exceeds 32 MiB per slot"
        );
        Ok(Self {
            actors_at,
            particles_at,
            hud_at,
            bytes,
        })
    }

    fn capacity(&self) -> usize {
        self.bytes.max(MIN_CAPACITY).next_power_of_two()
    }

    fn bindings(&self, base: u64) -> Result<Bindings> {
        ensure!(
            base != 0
                && base.is_multiple_of(GLOBALS_BYTES as u64)
                && base.checked_add(self.bytes as u64).is_some(),
            "Invalid stage upload GPU address"
        );
        let view = |begin: usize, end: usize| {
            (begin != end).then(|| D3D12_VERTEX_BUFFER_VIEW {
                BufferLocation: base + begin as u64,
                SizeInBytes: (end - begin) as u32,
                StrideInBytes: VERTEX_BYTES as u32,
            })
        };
        Ok(Bindings {
            globals: base,
            actors: view(self.actors_at, self.particles_at),
            particles: view(self.particles_at, self.hud_at),
            hud: view(self.hud_at, self.bytes),
        })
    }
}

impl Upload {
    /// The slot's previous use must have retired. The slot must retain this
    /// upload through completion of commands using the returned addresses.
    pub(super) fn write(
        &mut self,
        device: &ID3D12Device,
        globals: &[u8; GLOBALS_BYTES],
        contacts: Option<&[u8; GLOBALS_BYTES]>,
        frame: &super::Frame<'_>,
        particles: &[u8],
        draws: &[super::Textured<'_>],
    ) -> Result<Bindings> {
        let (actors, hud) = (frame.actors, frame.overlay);
        let actor_bytes = draws
            .iter()
            .try_fold(actors.len(), |bytes, draw| {
                bytes.checked_add(draw.vertices.len())
            })
            .context("Stage upload overflow")?;
        let layout = Layout::new(actor_bytes, particles.len(), hud.len(), contacts.is_some())?;
        if self.capacity < layout.bytes {
            let capacity = layout.capacity();
            self.resource = Some(buffer(
                device,
                capacity as u64,
                D3D12_HEAP_TYPE_UPLOAD,
                D3D12_RESOURCE_STATE_GENERIC_READ,
                D3D12_RESOURCE_FLAG_NONE,
            )?);
            self.capacity = capacity;
        }
        let resource = self
            .resource
            .as_ref()
            .context("Missing stage upload buffer")?;
        let bindings = layout.bindings(crate::objects::address(resource))?;
        let ground: &[u8] = contacts.map_or(&[], |block| block);
        if draws.is_empty() {
            crate::objects::write_frame(resource, &[globals, ground, actors, particles, hud])?;
        } else {
            let mut parts = Vec::with_capacity(5 + draws.len());
            parts.extend([globals.as_slice(), ground, actors]);
            parts.extend(draws.iter().map(|draw| draw.vertices));
            parts.extend([particles, hud]);
            crate::objects::write_frame(resource, &parts)?;
        }
        Ok(bindings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_rejects_incomplete_triangles_and_overflow() {
        for (actors, hud) in [(40, 0), (0, 119), (80, 120), (120, 121)] {
            assert!(Layout::new(actors, 0, hud, false).is_err());
        }
        let huge = usize::MAX - usize::MAX % TRIANGLE_BYTES;
        assert!(Layout::new(huge, 0, 0, false).is_err());
        assert!(Layout::new(0, huge, 0, false).is_err());
        assert!(Layout::new(0, 119, 0, false).is_err());
        assert!(Layout::new(0, 0, huge, false).is_err());
        let max_vertices = (MAX_CAPACITY - GLOBALS_BYTES) / TRIANGLE_BYTES * TRIANGLE_BYTES;
        let full = Layout::new(max_vertices - TRIANGLE_BYTES, 0, TRIANGLE_BYTES, false).unwrap();
        assert_eq!(full.bytes, GLOBALS_BYTES + max_vertices);
        assert_eq!(full.capacity(), MAX_CAPACITY);
        assert!(Layout::new(max_vertices, 0, 0, true).is_err());
        assert!(Layout::new(max_vertices, 0, TRIANGLE_BYTES, false).is_err());
    }

    #[test]
    fn growth_and_views_cover_only_the_written_vertex_ranges() {
        let small = Layout::new(0, 0, 0, false).unwrap();
        assert_eq!(small.bytes, GLOBALS_BYTES);
        assert_eq!(small.capacity(), MIN_CAPACITY);
        let empty = small.bindings(0x1000).unwrap();
        assert_eq!(empty.globals, 0x1000);
        assert!(empty.actors.is_none() && empty.particles.is_none() && empty.hud.is_none());

        let layers = Layout::new(120, 240, 360, false)
            .unwrap()
            .bindings(0x1000)
            .unwrap();
        let particles = layers.particles.unwrap();
        assert_eq!(particles.BufferLocation, 0x1100 + 120);
        assert_eq!(particles.SizeInBytes, 240);
        assert_eq!(layers.hud.unwrap().BufferLocation, 0x1100 + 360);
        assert_eq!(layers.actors.unwrap().SizeInBytes, 120);

        let valley = Layout::new(TRIANGLE_BYTES, 0, TRIANGLE_BYTES, true)
            .unwrap()
            .bindings(0x1100)
            .unwrap();
        assert_eq!(valley.actors.unwrap().BufferLocation, 0x1300);
        assert_eq!(valley.hud.unwrap().BufferLocation, 0x1300 + 120);
        let hud_only = Layout::new(0, 0, TRIANGLE_BYTES, false)
            .unwrap()
            .bindings(0x1000)
            .unwrap();
        assert!(hud_only.actors.is_none());
        assert_eq!(hud_only.hud.unwrap().BufferLocation, 0x1100);
        let layout = Layout::new(TRIANGLE_BYTES, 0, 2 * TRIANGLE_BYTES, false).unwrap();
        let packed = layout.bindings(0x1000).unwrap();
        let (actors, hud) = (packed.actors.unwrap(), packed.hud.unwrap());
        assert_eq!(
            (
                actors.BufferLocation,
                actors.SizeInBytes,
                actors.StrideInBytes
            ),
            (0x1100, 120, 40)
        );
        assert_eq!(
            (hud.BufferLocation, hud.SizeInBytes, hud.StrideInBytes),
            (0x1100 + 120, 240, 40)
        );
        assert!(layout.bindings(0).is_err());
        assert!(layout.bindings(0x1001).is_err());
        assert!(layout.bindings(u64::MAX - 255).is_err());

        let over_min =
            (MIN_CAPACITY - GLOBALS_BYTES) / TRIANGLE_BYTES * TRIANGLE_BYTES + TRIANGLE_BYTES;
        assert_eq!(
            Layout::new(over_min, 0, 0, false).unwrap().capacity(),
            MIN_CAPACITY * 2
        );
    }
}
