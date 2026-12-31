#[cfg(windows)]
use taktvale_shaders::{gpu as api, kit};

#[cfg(windows)]
#[allow(dead_code)]
#[path = "src/gpu/layout.rs"]
mod layout;

fn main() -> Result<(), String> {
    taktvale_localization::build(&["src/menu/phrases.tsv"]);
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        println!("cargo:rerun-if-changed=src/gpu/layout.rs");
        #[cfg(windows)]
        shaders()?
    }
    Ok(())
}

#[cfg(windows)]
fn shaders() -> Result<(), String> {
    use api::{ShaderFeatures, Stages};
    use layout::*;
    use std::path::Path;
    use taktvale_shaders::{Expected, Form, Job, Source, Wanted, build};

    fn job<'a>(
        name: &'a str,
        file: &'a str,
        after: Option<&'a str>,
        expected: Expected<'a>,
    ) -> Job<'a> {
        Job {
            name,
            source: Source {
                file: Path::new(file),
                entry: name,
                stage: expected.stage,
                needs: ShaderFeatures::NONE,
                defines: &[],
                folders: &[],
            },
            expected,
            after,
        }
    }
    let wanted = |group, slots: &[Named]| -> Vec<Wanted<'static>> {
        let one = |&(name, slot): &Named| Wanted {
            name,
            group,
            slot,
            layout: (name == "globals").then_some(Globals::LAYOUT),
        };
        slots.iter().map(one).collect()
    };
    let (globals, rig, scene) = (wanted(0, &GLOBALS), wanted(0, &RIG), wanted(0, &SCENE));
    let both = [&globals[..], &wanted(1, &SHADOWS)].concat();
    let casting = [&CASTING[..], &PLACING].concat();
    let drawing = [&DRAWN[..], &PLACED].concat();
    let vertex = Expected {
        stage: Stages::VERTEX,
        slots: &[],
        data: None,
        attributes: &[],
        targets: 0,
        group_size: None,
    };
    let caster = Expected {
        data: Some((Caster::LAYOUT, CASTER)),
        attributes: &casting,
        ..vertex
    };
    let sun = Expected {
        slots: &globals,
        ..caster
    };
    let drawn = Expected {
        slots: &globals,
        attributes: &drawing,
        ..vertex
    };
    let billboard = Expected {
        attributes: &DRAWN,
        ..drawn
    };
    let marked = Expected {
        data: Some((Extent::LAYOUT, EXTENT)),
        attributes: &MARKED,
        ..vertex
    };
    let fragment = Expected {
        stage: Stages::FRAGMENT,
        targets: 1,
        ..vertex
    };
    let painted = Expected {
        slots: &both,
        ..fragment
    };
    let mist = Expected {
        slots: &globals,
        ..fragment
    };
    let shown = Expected {
        slots: &scene,
        ..fragment
    };
    let compute = Expected {
        stage: Stages::COMPUTE,
        slots: &rig,
        group_size: Some(TILE),
        ..vertex
    };
    const WORLD: &str = "shaders/world.hlsl";
    const OVERLAY: &str = "shaders/overlay.hlsl";
    let folders = [Path::new(kit::SHADERS)];
    let mut jobs = [
        job("sun_vertex", WORLD, None, sun),
        job("lamp_vertex", WORLD, None, caster),
        job("world_vertex", WORLD, None, drawn),
        job("world_fragment", WORLD, Some("world_vertex"), painted),
        job("puff_vertex", WORLD, None, billboard),
        job("puff_fragment", WORLD, Some("puff_vertex"), mist),
        job("overlay_vertex", OVERLAY, None, marked),
        job(
            "overlay_fragment",
            OVERLAY,
            Some("overlay_vertex"),
            fragment,
        ),
        job("shown_vertex", OVERLAY, None, vertex),
        job("shown_fragment", OVERLAY, Some("shown_vertex"), shown),
        job("articulate", "shaders/rig.hlsl", None, compute),
    ];
    jobs.iter_mut().for_each(|j| j.source.folders = &folders);
    build(&jobs, &[Form::Dxil])
}
