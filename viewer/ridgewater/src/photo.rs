//! Render only confirmed poses. A change in camera district replaces the
//! static mesh. Consecutive shots in the same district share one stage.
use crate::{
    album::{image_name, notes},
    camera::{Frame, Script, vector},
    create, digest,
    terrain::Chart,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_action::wilds::network::record::Recording;
use taktvale_bellback::{
    math::{Lens, V, Y, Z},
    rig::Book,
};
use taktvale_d3d12::{
    Options, Validation,
    stage::{self, Lighting, Pose, SHADER_MANIFEST, Sampling, Settings, Shading, Stage, World},
};

fn light(script: &Script, image: &Frame, tick: u32) -> Lighting {
    let lens = image.lens;
    let row = |v: V, depth: f32| [v.0, v.1, v.2, depth - v.dot(lens.eye)];
    let z = Lens::FAR / (Lens::FAR - Lens::NEAR);
    let clip = [
        row(lens.right * (lens.focal / lens.aspect), 0.),
        row(lens.up * lens.focal, 0.),
        row(lens.forward * z, -Lens::NEAR * z),
        row(lens.forward, 0.),
    ];
    let l = script.lighting;
    let sun = vector(l.toward_sun).unit();
    let x = (-sun).cross(if sun.1 > 0.985 { Z } else { Y }).unit();
    let y = x.cross(-sun);
    let depth = -sun * (1. / 256.);
    let span = 38.;
    let res = script.shadow_size as f32;
    let axis = |a: V| {
        let [u, v, w] = (a * (2. / span)).array();
        let center = (image.focus.dot(a) * res / span).round();
        [u, v, w, -2. * center / res]
    };
    let shadow = [
        axis(x),
        axis(y),
        [depth.0, depth.1, depth.2, 0.5 - depth.dot(image.focus)],
    ];
    Lighting {
        clip,
        shadow,
        eye: lens.eye.array(),
        seconds: tick as f32 / 60.,
        toward_sun: sun.array(),
        normal_bias: span / res * 0.66,
        sunlight: l.sunlight,
        depth_bias: 0.000017,
        sky: l.sky,
        ground: l.ground,
        mist: l.mist,
        fog_density: l.density,
        lamp: [0.; 3],
        lamp_radius: 1.,
        emission: [0.; 3],
    }
}

pub(crate) fn save(file: &Path, size: [u32; 2], image: &[u8]) -> Result<String> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, size[0], size[1]);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut output = encoder.write_header()?;
        output.write_image_data(image)?;
        output.finish()?;
    }
    create(file, &bytes)?;
    Ok(digest(&bytes))
}

pub(crate) struct Ready {
    chart: Chart,
    ground: crate::mesh::Mesh,
    device: stage::DeviceRequest,
}

fn options(debug: bool) -> Options {
    Options {
        validation: if debug {
            Validation::Debug
        } else {
            Validation::Off
        },
        ..Options::default()
    }
}

pub(crate) fn prepare(
    film: &Recording,
    script: &Script,
    debug: bool,
    late: bool,
) -> Result<(Book, Option<Ready>)> {
    let ticket = crate::startup::begin(options(debug), late);
    let book = Book::new()?;
    let Some(ticket) = ticket else {
        return Ok((book, None));
    };
    let chart = script.cues[0].camera(film)?.0;
    let ground = chart.district()?;
    let device = ticket.finish()?;
    Ok((
        book,
        Some(Ready {
            chart,
            ground,
            device,
        }),
    ))
}

pub(crate) struct District {
    chart: Chart,
    pub(crate) stage: Stage,
    vertices: u32,
}
impl District {
    pub(crate) fn open(
        chart: Chart,
        script: &Script,
        art: &Book,
        debug: bool,
        window: Option<std::sync::Arc<winit::window::Window>>,
        ready: Option<Ready>,
    ) -> Result<(Self, stage::Preparation)> {
        let (ground, device) = match ready {
            Some(ready) => {
                ensure!(!debug && chart == ready.chart, "Prepared district mismatch");
                (ready.ground, ready.device)
            }
            None => (chart.district()?, options(debug).into()),
        };
        let settings = Settings {
            sampling: if script.samples == 4 {
                Sampling::Four
            } else {
                Sampling::Single
            },
            shading: Shading::Valley {
                origin_m: chart.origin,
            },
        };
        let world = World {
            vertices: &ground.data,
            shadow: script.shadow_size,
            lamp_shadow: 0,
            background: script.lighting.mist,
        };
        let (stage, preparation) = Stage::prepare_with_device(
            window.map(|w| Box::new(w) as _),
            script.size,
            world,
            device,
            settings,
            true,
        )?;
        let stage = stage.with_rig(&art.bytes, &art.spans().collect::<Vec<_>>())?;
        Ok((
            Self {
                stage,
                chart,
                vertices: ground.count(),
            },
            preparation,
        ))
    }
    pub(crate) fn relocate(&mut self, chart: Chart) -> Result<bool> {
        if chart == self.chart {
            return Ok(false);
        }
        let ground = chart.district()?;
        self.stage.replace_valley(&ground.data, chart.origin)?;
        self.chart = chart;
        self.vertices = ground.count();
        Ok(true)
    }
    pub(crate) fn draw<'a>(
        &mut self,
        script: &Script,
        image: &'a Frame,
        tick: u32,
        overlay: &'a [u8],
    ) -> Result<(stage::Frame<'a>, Pose<'a>, usize)> {
        ensure!(image.chart == self.chart, "Field camera origin mismatch");
        let view = stage::Frame {
            light: light(script, image, tick),
            actors: &image.models.data,
            overlay,
        };
        let pose = Pose {
            joints: &image.batch.poses,
            tiles: &image.batch.tiles,
        };
        let mut feet = image.models.feet.clone();
        feet.sort_by(|(a, _), (b, _)| {
            (*a - image.focus)
                .length()
                .total_cmp(&(*b - image.focus).length())
        });
        let contacts = feet
            .iter()
            .take(16)
            .map(|(p, r)| [p.0, p.1, p.2, r * 1.31])
            .collect::<Vec<_>>();
        self.stage.set_ground_contacts(&contacts)?;
        Ok((view, pose, contacts.len()))
    }
    pub(crate) fn finish(&mut self) -> Result<Value> {
        let warnings = self.stage.finish()?;
        ensure!(
            warnings == 0,
            "D3D12 validation reported {warnings} messages"
        );
        Ok(
            json!({"device":self.stage.info()?,"warnings":warnings,"origin_m":self.chart.origin,"world_vertices":self.vertices}),
        )
    }
}

pub(super) fn photograph(
    film: &Recording,
    data: &[u8],
    script: &Script,
    dir: &Path,
    debug: bool,
    assignment: Option<(&crate::Brief, &[u8])>,
) -> Result<Value> {
    ensure!(!dir.try_exists()?, "Choose a new directory");
    let (art, mut ready) = prepare(film, script, debug, false)?;
    let shader: Value = serde_json::from_str(SHADER_MANIFEST)?;
    let mut current: Option<District> = None;
    let mut passes = Vec::new();
    let mut rows = Vec::new();
    fs::create_dir(dir)?;
    create(&dir.join("route.rwv"), data)?;
    create(
        &dir.join("camera.json"),
        &serde_json::to_vec_pretty(script)?,
    )?;
    let summary = film.summary();
    for (i, cue) in script.cues.iter().enumerate() {
        let image = script.frame(film, cue, &art)?;
        let district = match &mut current {
            Some(district) => {
                if district.chart != image.chart {
                    passes.push(district.finish()?);
                    district.relocate(image.chart)?;
                }
                district
            }
            None => current
                .insert(District::open(image.chart, script, &art, debug, None, ready.take())?.0),
        };
        let (view, pose, contacts) = district.draw(script, &image, cue.tick, &[])?;
        let pixels = district.stage.capture_posed(&view, pose)?;
        let timing = district.stage.timings().unwrap();
        let name = image_name(i, cue.tick);
        let png = save(&dir.join(&name), script.size, &pixels)?;
        let mut row = image.report;
        row["png_sha256"] = png.into();
        row["rgba_sha256"] = digest(&pixels).into();
        row["file"] = name.into();
        row["ground_contacts"] = contacts.into();
        row["pass"] = passes.len().into();
        row["gpu_ns"] = json!({"pose":timing.pose_ns,"shadow":timing.shadow_ns,"scene":timing.scene_ns,"resolve":timing.resolve_ns});
        rows.push(row);
    }
    passes.push(current.unwrap().finish()?);
    create(
        &dir.join("REPORT.md"),
        notes::markdown(film, script, &rows)?.as_bytes(),
    )?;
    create(
        &dir.join("index.html"),
        notes::folio(film, script, &rows)?.as_bytes(),
    )?;
    let mut manifest = json!({"version":2,"record":summary,"sha256":digest(data),"camera":script,"frames":rows,
        "debug":debug,"shader":shader["artifact_identity"],"passes":passes,
        "executable_sha256":digest(&fs::read(std::env::current_exe()?)?)});
    if let Some((brief, source)) = assignment {
        manifest["assignment"] = brief.check(film, script, &rows)?;
        manifest["brief_sha256"] = digest(source).into();
        create(&dir.join("brief.json"), source)?;
    }
    create(
        &dir.join("manifest.json"),
        &serde_json::to_vec_pretty(&manifest)?,
    )?;
    Ok(
        json!({"ok":true,"record":summary,"passes":passes.len(),"frames":rows.len(),"report":"REPORT.md","album":"index.html"}),
    )
}
