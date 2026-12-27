//! A persistent landscape and scenery buffer, with one submission per displayed frame.
use crate::{
    lighting::{self, Look},
    math::{Lens, V, Y, Z},
    mesh::{Lamp, Mesh},
    rig::{self, Book},
    shell::DisplayDevice,
    wind::Volume,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};
use taktvale_d3d12::{
    Options, Presentation, Validation,
    stage::{
        self, Lighting, PointLight, Pose, Sampling, Settings, SettlementView, Shading, Stage, World,
    },
};
use winit::window::Window;
#[path = "../../src/expedition/gpu/frame.rs"]
mod frame;
pub use frame::{Frame, Mode, distribution};
pub const W: u32 = 1280;
pub const H: u32 = 720;
pub const SOURCE: &str = stage::SHADER_MANIFEST;

struct Scene {
    stage: Stage,
    air: Volume,
    revision: u64,
    last: Option<Arc<Vec<u8>>>,
    uploads: u64,
    overlay: Vec<u8>,
    lamps: Vec<Lamp>,
}
pub struct Gpu {
    pub info: Value,
    occluded: Cell<u32>,
    scene: RefCell<Scene>,
    book: Book,
    size: [u32; 2],
    terrain: usize,
    fixtures: Vec<Lamp>,
    follow: bool,
    look: Look,
}

pub(crate) struct Ready {
    device: stage::DeviceRequest,
    book: Book,
}

impl Ready {
    pub(crate) fn prepare(start: stage::DeviceStart) -> Result<Self> {
        let book = rig::load()?;
        let device = start.finish()?;
        Ok(Self { device, book })
    }

    pub(crate) fn start_window_queue(&mut self) {
        self.device.start_window_queue();
    }
}

impl Gpu {
    fn options() -> Options {
        Options {
            validation: if lighting::get().debug {
                Validation::Debug
            } else {
                Validation::Off
            },
            ..Options::default()
        }
    }

    pub(crate) fn begin(late: bool) -> Option<stage::DeviceStart> {
        crate::startup::begin(Self::options(), late)
    }

    pub(crate) fn start(
        window: Option<Arc<Window>>,
        mesh: &Mesh,
        size: [u32; 2],
        ready: Option<Ready>,
    ) -> Result<(Self, stage::Preparation)> {
        let look = lighting::get();
        let settings = Settings {
            shading: Shading::Settlement,
            sampling: if look.lean {
                Sampling::Single
            } else {
                Sampling::Four
            },
        };
        let world = World {
            vertices: &mesh.data,
            shadow: look.shadow(),
            lamp_shadow: look.lamp_side(),
            background: look.palette()[3],
        };
        let (book, request) = match ready {
            Some(ready) => {
                ensure!(!look.debug, "An early device requires validation off");
                (ready.book, ready.device)
            }
            None => (rig::load()?, Self::options().into()),
        };
        let (stage, preparation) = Stage::prepare_with_materials(
            window.map(|w| Box::new(w) as _),
            size,
            world,
            request,
            settings,
            stage::Materials::NoTrail,
            true,
        )?;
        let stage = stage.with_rig(&book.bytes, &book.spans().collect::<Vec<_>>())?;
        let adapter = stage.info()?;
        let info = json!({"backend":"D3D12","name":adapter["name"],"driver":"DXGI","version":adapter["driver_version"].as_str().unwrap_or("unknown"),"validation":adapter["validation"],"device":adapter["device"],"vendor":adapter["vendor"]});
        Ok((
            Self {
                info,
                occluded: Cell::new(0),
                scene: RefCell::new(Scene {
                    stage,
                    air: Volume::default(),
                    revision: 0,
                    last: None,
                    uploads: 0,
                    overlay: Vec::new(),
                    lamps: Vec::new(),
                }),
                book,
                size,
                terrain: mesh.data.len(),
                fixtures: mesh.lights.clone(),
                follow: mesh.cutaway,
                look,
            },
            preparation,
        ))
    }
    pub(crate) fn window(window: Arc<Window>, mesh: &Mesh, ready: Option<Ready>) -> Result<Self> {
        let size = window.inner_size();
        Ok(Self::start(
            Some(window),
            mesh,
            [size.width.max(1), size.height.max(1)],
            ready,
        )?
        .0)
    }

    pub(crate) fn opening(
        &self,
        frame: &Frame<'_>,
        present: bool,
        setup: stage::Preparation,
        clock: crate::startup::Clock,
    ) -> Result<Value> {
        use crate::startup::Output;
        let output = if present {
            Output::Present(self.render(frame, |s, d, p, v| s.present_settlement(d, p, v))?)
        } else {
            Output::Pixels(self.pixels(frame)?)
        };
        clock.report(&mut self.scene.borrow_mut().stage, setup, output)
    }
    pub fn dimensions(&self) -> [u32; 2] {
        self.size
    }
    pub fn aspect(&self) -> f32 {
        self.size[0] as f32 / self.size[1] as f32
    }
    pub fn finish(&self) -> Result<()> {
        let count = self.scene.borrow_mut().stage.finish()?;
        ensure!(count == 0, "D3D12 reported {count} warnings");
        Ok(())
    }
    pub fn stream_view(&self) -> Value {
        let scene = self.scene.borrow();
        json!({"landscape_bytes":self.terrain,"scenery_bytes":scene.last.as_ref().map_or(0,|v|v.len()),"scenery_uploads":scene.uploads,"wind_uploads":scene.stage.wind_uploads(),"rig_bytes":self.book.bytes.len()})
    }
    pub fn water_view(&self) -> Value {
        json!({"mode":"procedural"})
    }
    fn render<T>(
        &self,
        f: &Frame<'_>,
        draw: impl FnOnce(&mut Stage, &stage::Frame<'_>, Pose<'_>, &SettlementView<'_>) -> Result<T>,
    ) -> Result<T> {
        let mut scene = self.scene.borrow_mut();
        let Scene {
            stage,
            air,
            revision,
            last,
            uploads,
            overlay,
            lamps,
        } = &mut *scene;
        let retained = f.moving.retained.as_ref();
        let unchanged = match (last.as_ref(), retained) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !unchanged {
            stage.replace_scenery(retained.map_or(&[], |v| v.as_slice()))?;
            *last = retained.cloned();
            *uploads += 1;
        }
        if air.refresh(self.look.wind, f.seconds, f.focus, &f.moving.gusts) {
            *revision += 1;
        }
        let batch = self.book.batch(f.moving, air)?;
        lamps.clear();
        lamps.extend_from_slice(&self.fixtures);
        lamps.extend_from_slice(&f.moving.lights);
        lamps.sort_by(|a, b| {
            (a.at - f.focus)
                .length()
                .total_cmp(&(b.at - f.focus).length())
        });
        let lamp = lamps.first();
        let mut fill = [PointLight {
            position: [0.; 3],
            radius: 1.,
            intensity: [0.; 3],
        }; 4];
        let fill_count = if self.look.fill {
            lamps.len().saturating_sub(1).min(fill.len())
        } else {
            0
        };
        for (light, src) in fill.iter_mut().zip(lamps.iter().skip(1)) {
            *light = PointLight {
                position: src.at.array(),
                radius: src.radius,
                intensity: radiance(src),
            };
        }
        let mut feet = [[0.; 4]; 4];
        ensure!(f.moving.feet.len() <= feet.len(), "Too many builders");
        for (dst, &(V(x, y, z), radius)) in feet.iter_mut().zip(&f.moving.feet) {
            *dst = [x, y, z, radius];
        }
        let view = SettlementView {
            lamp_spread: lamp.map_or(0., |l| l.spread),
            wind: Some(stage::WindField {
                revision: *revision,
                origin_cell: air.origin_cell().array(),
                cells: air.data.as_ref().try_into()?,
            }),
            lights: &fill[..fill_count],
            contacts: &feet[..f.moving.feet.len()],
            focus: self.follow.then_some((f.focus + Y * 0.484).array()),
            depth: f.mode == Mode::Depth,
        };
        let panel = f.settings.map(|menu| menu.overlay(self.size));
        let overlay = if let Some(vertices) = &panel {
            vertices.as_slice()
        } else {
            hud(overlay, f.overlay, self.size)?;
            overlay.as_slice()
        };
        let frame = stage::Frame {
            light: light(self.look, f, lamp),
            actors: &f.moving.data,
            overlay,
        };
        draw(
            stage,
            &frame,
            Pose {
                joints: &batch.poses,
                tiles: &batch.tiles,
            },
            &view,
        )
    }
    pub fn present(&self, f: &Frame<'_>) -> Result<bool> {
        // DXGI accepts the rendered submission but can report a hidden surface.
        let status = self.render(f, |s, d, p, v| s.present_settlement(d, p, v))?;
        if matches!(status, Presentation::Occluded) {
            self.occluded.set(self.occluded.get().saturating_add(1));
        }
        Ok(true)
    }
    pub fn pixels(&self, f: &Frame<'_>) -> Result<Vec<u8>> {
        self.render(f, |s, d, p, v| s.capture_settlement(d, p, v))
    }
}

impl DisplayDevice for Gpu {
    fn smoke_report(&self, frames: u32, ticks: u32) -> Value {
        let occluded = self.occluded.get();
        json!({"submitted":frames,"presented":frames.saturating_sub(occluded),"occluded":occluded,
            "ticks":ticks,"size":self.size,"adapter":self.info,"geometry":self.stream_view()})
    }
    fn open(window: Arc<Window>, mesh: &Mesh) -> Result<Self> {
        Self::window(window, mesh, None)
    }
    fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        if w > 0 && h > 0 {
            self.scene.get_mut().stage.resize([w, h])?;
            self.size = [w, h];
        }
        Ok(())
    }
    fn set_light(&mut self, index: u8) {
        self.look.light = index % 3;
    }
    fn cycle_light(&mut self, indirect: bool) -> String {
        if indirect {
            self.look.fill = !self.look.fill;
            format!("Fill lights {}", if self.look.fill { "on" } else { "off" })
        } else {
            self.set_light(self.look.light + 1);
            self.look.name().to_owned()
        }
    }
    fn cycle_levels(&mut self) -> String {
        "Resident terrain".into()
    }
    fn cycle_reflections(&mut self) -> String {
        "Procedural water".into()
    }
    fn cycle_post(&mut self) -> String {
        "Painted shading".into()
    }
    fn cycle_bounces(&mut self) -> String {
        "Sky and ground lighting".into()
    }
}

fn radiance(light: &Lamp) -> [f32; 3] {
    light.tint.array().map(|t| t * t * light.intensity)
}

fn hud(out: &mut Vec<u8>, vertices: &[u8], [width, height]: [u32; 2]) -> Result<()> {
    let (chunks, tail) = vertices.as_chunks::<24>();
    ensure!(
        tail.is_empty() && chunks.len().is_multiple_of(3),
        "Invalid HUD triangles"
    );
    out.clear();
    out.reserve(chunks.len() * 40);
    for src in chunks {
        let read = |n: usize| f32::from_ne_bytes(src.as_chunks::<4>().0[n]);
        let x = (1. + read(0)) * 0.5 * width as f32;
        let y = (1. - read(1)) * 0.5 * height as f32;
        for v in [
            x,
            y,
            0.,
            0.,
            0.,
            1.,
            read(2).powi(2),
            read(3).powi(2),
            read(4).powi(2),
            read(5),
        ] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    Ok(())
}

fn light(look: Look, f: &Frame<'_>, bulb: Option<&Lamp>) -> Lighting {
    let l = f.lens;
    let row = |v: V, b: f32| [v.0, v.1, v.2, b - v.dot(l.eye)];
    let z = Lens::FAR / (Lens::FAR - Lens::NEAR);
    let clip = [
        row(l.right * (l.focal / l.aspect), 0.),
        row(l.up * l.focal, 0.),
        row(l.forward * z, -Lens::NEAR * z),
        row(l.forward, 0.),
    ];
    let sun = look.sun();
    let side = (-sun).cross(if sun.1 > 0.985 { Z } else { Y }).unit();
    let vertical = side.cross(-sun);
    let center = f.focus;
    let res = look.shadow() as f32;
    let span = 39.;
    let base = |axis: V| {
        let [x, y, z] = (axis * (2. / span)).array();
        let shift = (center.dot(axis) * res / span).round();
        [x, y, z, -2. * shift / res]
    };
    let depth = -sun * (1. / 256.);
    let shadow = [
        base(side),
        base(vertical),
        [depth.0, depth.1, depth.2, 0.5 - depth.dot(center)],
    ];
    let [sunlight, sky, ground, mist] = look.palette();
    let (lamp, lamp_radius, emission) = bulb.map_or(([0.; 3], 1., [0.; 3]), |l| {
        (l.at.array(), l.radius, radiance(l))
    });
    Lighting {
        clip,
        shadow,
        eye: l.eye.array(),
        seconds: f.seconds,
        toward_sun: sun.array(),
        normal_bias: span / res * 0.76,
        sunlight,
        depth_bias: 0.000024,
        sky,
        ground,
        mist,
        fog_density: 0.00089,
        lamp,
        lamp_radius,
        emission,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hud_maps_corners_and_rejects_partial_triangles() -> Result<()> {
        let mut out = Vec::new();
        let src = [
            [-1., 1., 1., 0., 0., 0.5],
            [1., -1., 0., 1., 0., 1.],
            [0., 0., 0., 0., 1., 0.],
        ]
        .map(|row| row.map(f32::to_ne_bytes));
        let bytes = src.as_flattened().as_flattened();
        hud(&mut out, bytes, [1920, 1080])?;
        let f: Vec<_> = out
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        assert_eq!(&f[..2], &[0., 0.]);
        assert_eq!(&f[9..12], &[0.5, 1920., 1080.]);
        assert_eq!(&f[20..22], &[960., 540.]);
        assert!(hud(&mut out, &bytes[1..], [1920, 1080]).is_err());
        assert!(hud(&mut out, &bytes[24..], [1920, 1080]).is_err());
        Ok(())
    }
}
