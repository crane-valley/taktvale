//! Standalone Fir Creek forest, with no world or renderer changes to the other samples.
mod bench;
mod cooked;
mod display;
mod exact;
mod renderer;
pub(crate) use renderer::Client;
use renderer::Selection;
pub(crate) mod ground;
mod moss;
mod player;
pub(crate) mod scene;
pub(crate) mod shelter;
pub(crate) mod site;
mod trail;
mod views;

use crate::{
    capture,
    forest_pack::Pack,
    gpu::{Frame, Mode},
    math::{Lens, V, Y},
    mesh::Mesh,
    particles::{Source, Trigger},
};
use anyhow::{Result, bail, ensure};
use scene::Scene;
use serde_json::json;
pub(crate) use site::Site;
use std::{fs, path::Path, sync::Arc};

mod report;
#[cfg(test)]
mod tests;

use report::{Plan, render};

pub fn run(mut args: &[String]) -> Result<()> {
    let opened = std::time::Instant::now();
    let mut baked = None;
    let (mut file, mut size, mut tick) = (None, None, None);
    let mut window = None;
    let mut profile = None;
    let mut timestamps = true;
    let mut fullscreen = false;
    let mut omit = None;
    let mut backend = None;
    let mut validation = None;
    let mut temporal = None;
    let mut indirect = None;
    let mut split_particles = None;
    let mut exact = false;
    let mut dxc = None;
    while let [k, v, rest @ ..] = args {
        match k.as_str() {
            "--exact" if !exact => {
                exact = true;
                args = &args[1..];
                continue;
            }
            "--temporal" if temporal.is_none() => {
                temporal = Some(match v.as_str() {
                    "wind" => true,
                    "off" => false,
                    _ => bail!("Choose --temporal wind or off"),
                })
            }
            "--particle-blend" if split_particles.is_none() => {
                split_particles = Some(match v.as_str() {
                    "standard" => false,
                    "split" => true,
                    _ => bail!("Choose --particle-blend standard or split"),
                });
            }
            "--draws" if indirect.is_none() => {
                indirect = Some(match v.as_str() {
                    "direct" => false,
                    "indirect" => true,
                    _ => bail!("Choose --draws direct or indirect"),
                });
            }
            "--backend" if backend.is_none() => backend = Some(v.as_str()),
            "--validation" if validation.is_none() => validation = Some(v.as_str()),
            "--dxc" if dxc.is_none() => dxc = Some(v.as_str()),
            "--omit" if omit.is_none() => omit = Some(crate::gpu::timing::Omit::parse(v)?),
            "--profile" if profile.is_none() => profile = Some(v.parse::<u32>()?),
            "--fullscreen" if !fullscreen => {
                fullscreen = true;
                args = &args[1..];
                continue;
            }
            "--no-timestamps" if timestamps => {
                timestamps = false;
                args = &args[1..];
                continue;
            }
            "--fps" if window.is_none() => window = Some(display::Display::value(v)?),
            "--display" if window.is_none() => window = Some(display::Display::read(v)?),
            "--cooked" if baked.is_none() => {
                let Some((hash, tail)) = rest.split_first() else {
                    bail!("Provide a site manifest hash")
                };
                baked = Some((Path::new(v), hash.as_str()));
                args = tail;
                continue;
            }
            "--scene" if file.is_none() => file = Some(Path::new(v)),
            "--size" if size.is_none() => {
                size = Some(match v.as_str() {
                    "hd" => [1280, 720],
                    "1080" => [1920, 1080],
                    "1440" => [2560, 1440],
                    "2160" => [3840, 2160],
                    _ => bail!("Choose hd, 1080, 1440 or 2160"),
                })
            }
            "--tick" if tick.is_none() => tick = Some(v.parse::<u32>()?),
            _ => break,
        }
        args = rest;
    }
    let op = args.first().map(String::as_str).unwrap_or_default();
    ensure!(
        !args.iter().any(|arg| arg == "--exact"),
        "Place --exact once before the capture command"
    );
    if exact {
        ensure!(
            matches!(op, "shot" | "album" | "clip" | "retake"),
            "Use --exact only with shot, album, clip or retake"
        );
        ensure!(
            split_particles != Some(false),
            "Remove --particle-blend standard for an exact capture"
        );
        split_particles = Some(true);
    }
    if baked.is_some() {
        ensure!(
            file.is_none() && !crate::particles::Recipe::selected(),
            "Cooked sites replace --scene, --effects and --look"
        );
        ensure!(
            matches!(
                op,
                "inspect"
                    | "play"
                    | "tour"
                    | "smoke"
                    | "startup"
                    | "bench"
                    | "trace"
                    | "workload"
                    | "graph"
                    | "shot"
                    | "album"
                    | "clip"
                    | "views"
            ) || (op == "validate" && args.len() == 2),
            "Use a cooked site with a pack for inspection, validation or rendering"
        );
    } else if !crate::particles::Recipe::selected() {
        crate::particles::fallback(crate::particles::Recipe::read(include_bytes!(
            "../../effects/fir-creek.json"
        ))?);
    }
    let paired = cfg!(fir_creek_standalone) && op == "views";
    ensure!(
        backend.is_none() && dxc.is_none() && validation.is_none()
            || paired
            || matches!(
                op,
                "play"
                    | "tour"
                    | "smoke"
                    | "startup"
                    | "bench"
                    | "trace"
                    | "workload"
                    | "graph"
                    | "shot"
                    | "album"
                    | "clip"
                    | "retake"
            ),
        "Use --backend, --dxc and --validation only with a rendering command"
    );
    ensure!(
        temporal.is_none()
            || paired
            || matches!(
                op,
                "play" | "tour" | "trace" | "workload" | "graph" | "clip" | "retake"
            ),
        "Use --temporal with play, tour, trace, workload, graph, clip, retake or dedicated views"
    );
    ensure!(
        (indirect.is_none() && split_particles.is_none())
            || paired
            || matches!(
                op,
                "play"
                    | "tour"
                    | "smoke"
                    | "trace"
                    | "startup"
                    | "bench"
                    | "shot"
                    | "album"
                    | "clip"
                    | "retake"
                    | "graph"
                    | "workload"
            ),
        "Use --draws and --particle-blend only with a rendering command"
    );
    ensure!(
        indirect != Some(true) || !matches!(op, "workload" | "graph"),
        "Use direct draws for workload and graph"
    );
    let mut backend = Selection::parse(backend, dxc, validation)?
        .with_history(temporal)?
        .with_draws(indirect)?
        .with_particle_blend(split_particles)?;
    ensure!(
        omit.is_none() || matches!(op, "trace" | "graph"),
        "Use --omit with trace or graph"
    );
    let fixed = matches!(op, "shot" | "album" | "workload" | "graph");
    let live = matches!(op, "play" | "tour");
    ensure!(
        window.is_none() || live,
        "Use --fps or --display with play or tour"
    );
    let mut window = window.unwrap_or_default();
    window.size = size;
    ensure!(
        !fullscreen || live && size.is_none(),
        "Use --fullscreen with play or tour and omit --size"
    );
    window.fullscreen = fullscreen;
    ensure!(profile.is_none() || live, "Use --profile with play or tour");
    ensure!(
        timestamps || profile.is_some() || op == "trace",
        "Use --no-timestamps with trace or --profile"
    );
    window.profile = profile
        .map(|n| crate::gpu::timing::Request::new(n, timestamps))
        .transpose()?;
    ensure!(
        tick.is_none() || fixed,
        "Use --tick with workload, graph, shot or album"
    );
    ensure!(
        size.is_none()
            || fixed
            || live
            || paired
            || matches!(op, "clip" | "startup" | "bench" | "trace"),
        "Use --size with play, tour, shot, album, clip, startup, bench, workload, graph, trace or dedicated views"
    );
    let size = size.unwrap_or([1280, 720]);
    let tick = tick.unwrap_or(146);
    if let [op, pack, from, dir] = args
        && op == "retake"
    {
        return report::retake(pack, Path::new(from), Path::new(dir), file, backend, exact);
    }
    if let [op, dir] = args
        && op == "check"
    {
        ensure!(file.is_none(), "Check uses the stored scene");
        return report::check(Path::new(dir));
    }
    if let [op, dir] = args
        && op == "verify-views"
    {
        ensure!(file.is_none(), "Verify the stored scene");
        return views::verify(Path::new(dir));
    }
    if let [op, source, target] = args
        && op == "reindex"
    {
        ensure!(file.is_none(), "Reindex uses only a pack");
        println!(
            "{}",
            Pack::open(Path::new(source))?.reindex(Path::new(target))?
        );
        return Ok(());
    }
    if let [op, source, target, site, hash, pairs] = args
        && op == "compare-load"
    {
        return cooked::compare(file, source, target, site, hash, pairs.parse()?);
    }
    let input = match baked {
        Some((path, hash)) => cooked::Input::open(path, hash)?,
        None => Scene::read(file)?.into(),
    };
    let scene = &input.scene;
    match args {
        [op] if op == "view-plan" => views::example(scene)?,
        [op, file] if op == "view-check" => views::inspect(scene, Path::new(file))?,
        #[cfg(fir_creek_standalone)]
        [op, pack, file, dir] if op == "views" => {
            views::capture_pair(input, pack, Path::new(file), Path::new(dir), size, backend)?
        }
        #[cfg(not(fir_creek_standalone))]
        [op, ..] if op == "views" => {
            bail!("Use the dedicated Windows Fir Creek player for paired captures")
        }
        [op] if op == "profile" => print!("{}", scene.text()?),
        [op] if op == "validate" => println!("{}", scene.summary()?),
        [op, x, z] if op == "probe" => {
            println!("{}", trail::probe(scene, x.parse()?, z.parse()?)?)
        }
        [op, pack, dest] if op == "cook" => {
            let site = load(input, pack, None)?;
            println!(
                "{}",
                cooked::write(Path::new(dest), &site, crate::particles::get())?
            );
        }
        [op, pack] if op == "inspect" => println!("{}", load(input, pack, None)?.inspect()?),
        [op, key, value] if op == "set" => print!("{}", scene.edit(key, value)?.text()?),
        [op, key, value, out] if op == "set" => {
            let next = scene.edit(key, value)?;
            report::save(Path::new(out), &next.text()?)?;
            println!(
                "{}",
                json!({"scene":next.summary()?,"changes":scene.changes(&next)?})
            );
        }
        [op, other] if op == "diff" => println!(
            "{}",
            json!({"changes":scene.changes(&Scene::read(Some(Path::new(other)))?)?})
        ),
        [op, pack] if op == "validate" => {
            let site = load(input, pack, None)?;
            site.pack.verify()?;
            if let Some(data) = &site.cooked {
                data.verify()?;
            }
            println!(
                "{}",
                json!({"scene":site.scene.summary()?,"placements":site.count(),"pack":site.pack.summary()})
            );
        }
        [op, pack] if matches!(op.as_str(), "play" | "tour" | "smoke") => player::run(
            load(input, pack, Some(&mut backend))?,
            op != "play",
            op == "smoke",
            window,
            backend,
        )?,
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        [op, pack, camera] if op == "workload" => bench::inspect(
            input,
            pack,
            size,
            tick,
            camera,
            backend,
            bench::Inspection::Workload,
        )?,
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        [op, pack, camera, state, tail @ ..] if op == "graph" && tail.len() <= 1 => {
            let png = tail.first().map(Path::new);
            if let Some(path) = png {
                ensure!(!path.try_exists()?, "Choose a new graph photograph");
            }
            let warm = match state.as_str() {
                "cold" => false,
                "warm" => true,
                _ => bail!("Choose cold or warm for graph"),
            };
            bench::inspect(
                input,
                pack,
                size,
                tick,
                camera,
                backend,
                bench::Inspection::Graph { warm, omit, png },
            )?
        }
        #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-forest")))]
        [op, _, _, _, ..] if op == "graph" => {
            bail!("Command graphs require native D3D12 on Windows x64")
        }
        #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-forest")))]
        [op, _, _] if op == "workload" => {
            bail!("Draw statistics require native D3D12 on Windows x64")
        }
        [op, pack, mode, count, camera] if op == "trace" => bench::trace(
            input,
            pack,
            size,
            mode,
            crate::gpu::timing::Request::new(count.parse()?, timestamps)?.omitting(omit),
            camera,
            backend,
        )?,
        [op, tail @ ..] if op == "startup" => {
            let (pack, late_device) = match tail {
                [pack] if pack != "--late-device" => (pack, false),
                [flag, pack] if flag == "--late-device" => (pack, true),
                _ => bail!("Expected startup [--late-device] PACK"),
            };
            bench::measure(
                input,
                pack,
                size,
                bench::Run::First {
                    opened,
                    late_device,
                },
                backend,
            )?
        }
        [op, pack, count] if op == "bench" => bench::measure(
            input,
            pack,
            size,
            bench::Run::Route(count.parse()?),
            backend,
        )?,
        [op, pack, name, dir] if op == "shot" => render(
            load(input, pack, Some(&mut backend))?,
            Plan::Shot {
                camera: name.clone(),
                tick,
            },
            size,
            Path::new(dir),
            None,
            backend,
            exact,
        )?,
        [op, pack, dir] if op == "album" => render(
            load(input, pack, Some(&mut backend))?,
            Plan::Album { tick },
            size,
            Path::new(dir),
            None,
            backend,
            exact,
        )?,
        [op, pack, name, first, count, stride, dir] if op == "clip" => {
            let plan = Plan::Clip {
                camera: name.clone(),
                first: first.parse()?,
                count: count.parse()?,
                stride: stride.parse()?,
            };
            render(
                load(input, pack, Some(&mut backend))?,
                plan,
                size,
                Path::new(dir),
                None,
                backend,
                exact,
            )?
        }
        _ => bail!(
            "Expected creek {} [--validation debug|gpu] [--temporal off|wind] [--draws direct|indirect] [--particle-blend standard|split] [--exact] [--fps N|unlimited | --display FILE] [--fullscreen] [--profile FRAMES] [--no-timestamps] [--omit DIAGNOSTIC] [--scene FILE | --cooked SITE HASH] [--size hd|1080|1440|2160] [--tick N] profile | view-plan | view-check PLAN | views PACK PLAN NEW_DIR (dedicated player) | verify-views DIR | validate [PACK] | reindex PACK NEW_PACK | cook PACK NEW_SITE | compare-load SOURCE_PACK COOKED_PACK SITE HASH PAIRS | inspect PACK | probe X Z | set FIELD JSON [NEW_FILE] | diff OTHER | play PACK | tour PACK | smoke PACK | startup [--late-device] PACK | bench PACK FRAMES | trace PACK serial|queued FRAMES CAMERA | workload PACK CAMERA | graph PACK CAMERA cold|warm [NEW_PNG] | shot PACK CAMERA NEW_DIR | album PACK NEW_DIR | clip PACK CAMERA FIRST COUNT STRIDE NEW_DIR | check DIR | retake PACK DIR NEW_DIR",
            if cfg!(fir_creek_standalone) {
                "[--backend native]"
            } else {
                "[--backend vulkan|dx12|native] [--dxc ABSOLUTE_SDK_DLL]"
            }
        ),
    }
    Ok(())
}
fn load(
    input: impl Into<cooked::Input>,
    pack: &str,
    renderer: Option<&mut Selection>,
) -> Result<Arc<Site>> {
    load_archive(input, Pack::open(Path::new(pack))?, renderer)
}

fn load_archive(
    input: impl Into<cooked::Input>,
    archive: Pack,
    renderer: Option<&mut Selection>,
) -> Result<Arc<Site>> {
    let input = input.into();
    if let Some(selection) = renderer {
        selection.start_device(input.generates_layout());
    }
    let (site, recipe) = input.assemble(archive)?;
    if let Some(recipe) = recipe {
        recipe.install_cooked()?;
    }
    Ok(Arc::new(site))
}
fn geometry(site: &Arc<Site>, backend: Selection, _streaming: bool, _initial: scene::Shot) -> Mesh {
    Mesh {
        creek: Some(Arc::clone(site)),
        #[cfg(not(fir_creek_standalone))]
        creek_backend: backend.reference,
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        creek_native: backend.native,
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        creek_device: backend.device,
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        creek_temporal: backend.temporal.unwrap_or(false),
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        creek_streaming: _streaming,
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        creek_initial_eye: scene::vec3(_initial.eye),
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        creek_indirect: backend.indirect.unwrap_or(false),
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        creek_split_particles: backend.split_particles.unwrap_or(false),
        ..Default::default()
    }
}
fn animate(site: &Site, tick: u32, focus: [f32; 2]) -> Mesh {
    let mut moving = Mesh {
        creek_focus: focus,
        ..Default::default()
    };
    let flame = site.scene.camp.flame;
    if flame > 0. {
        moving.sources.push(Source::fire(
            site.fire + Y * 0.054,
            0.74 * flame.sqrt(),
            Trigger::Hearth,
            1234,
            tick + 300,
        ));
    }
    moving
}
fn frame(moving: &Mesh, lens: Lens, tick: u32) -> Frame<'_> {
    Frame {
        lens,
        focus: V(lens.eye.0, 0., lens.eye.2),
        seconds: tick as f32 / 60.,
        mode: Mode::Colour,
        moving,
        overlay: &[],
    }
}
