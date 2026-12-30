#[cfg(windows)]
use taktvale_shaders::{gpu as api, kit};

#[cfg(windows)]
#[allow(dead_code)]
#[path = "src/client/gpu/layout.rs"]
mod layout;

fn main() -> Result<(), String> {
    taktvale_localization::build(&[
        "src/player_services/common.tsv",
        "src/client/camp/strings.tsv",
        "src/client/camp/dialogue.tsv",
    ]);
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        println!("cargo:rustc-cfg=alder_display");
        println!("cargo:rerun-if-changed=src/client/gpu/layout.rs");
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
    let village = [&globals[..], &wanted(1, &SHADOWS)].concat();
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
        attributes: &CASTING,
        ..vertex
    };
    let sun = Expected {
        slots: &globals,
        ..caster
    };
    let drawn = Expected {
        slots: &globals,
        attributes: &DRAWN,
        ..vertex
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
        slots: &village,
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
    const VILLAGE: &str = "shaders/village.hlsl";
    const OVERLAY: &str = "shaders/overlay.hlsl";
    let folders = [Path::new(kit::SHADERS)];
    let mut jobs = [
        job("sun_vertex", VILLAGE, None, sun),
        job("lamp_vertex", VILLAGE, None, caster),
        job("village_vertex", VILLAGE, None, drawn),
        job("village_fragment", VILLAGE, Some("village_vertex"), painted),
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
