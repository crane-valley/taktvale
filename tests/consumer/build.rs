#[cfg(windows)]
use taktvale_shaders::{gpu, kit};

#[cfg(windows)]
#[allow(dead_code)]
#[path = "src/layout.rs"]
mod layout;

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> Result<(), String> {
    use gpu::{Attribute, ShaderFeatures, Stages};
    use layout::{ALBEDO, LOOK, Look, MARKED, SOLID, TEXTURED};
    use std::path::Path;
    use taktvale_shaders::{Expected, Form, Job, Source, Wanted, build};

    fn job<'a>(name: &'a str, expected: Expected<'a>, after: Option<&'a str>) -> Job<'a> {
        Job {
            name,
            source: Source {
                file: Path::new("shaders/scene.hlsl"),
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
    let albedo = ALBEDO.map(|(name, slot)| Wanted {
        name,
        group: 0,
        slot,
        layout: None,
    });
    let data = Some((Look::LAYOUT, LOOK));
    let vertex = |attributes: &'static [Attribute]| Expected {
        stage: Stages::VERTEX,
        slots: &[],
        data,
        attributes,
        targets: 0,
        group_size: None,
    };
    let fragment = Expected {
        stage: Stages::FRAGMENT,
        targets: 1,
        ..vertex(&[])
    };
    let textured = Expected {
        slots: &albedo,
        ..fragment
    };
    let marked = Expected {
        data: None,
        ..fragment
    };
    let folders = [Path::new(kit::SHADERS)];
    let mut jobs = [
        job("solid_vertex", vertex(&SOLID), None),
        job("solid_fragment", fragment, Some("solid_vertex")),
        job("textured_vertex", vertex(&TEXTURED), None),
        job("textured_fragment", textured, Some("textured_vertex")),
        job("overlay_vertex", vertex(&MARKED), None),
        job("overlay_fragment", marked, Some("overlay_vertex")),
    ];
    jobs.iter_mut().for_each(|j| j.source.folders = &folders);
    build(&jobs, &[Form::Dxil])
}
