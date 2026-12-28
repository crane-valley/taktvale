use crate::*;
use std::path::Path;
use taktvale_gpu::{Attribute, Binding, DrawData, Sample, Slot, Stages, VertexFormat};
use taktvale_kit::{
    SHADERS, layout,
    mips::{DATA, GROUP_SIZE, SMOOTH, SOURCE, Step, TEXELS},
};

fn compiler() -> Compiler {
    let dxc =
        std::env::var_os("TAKTVALE_SHADERS_DXC").expect("TAKTVALE_SHADERS_DXC names no dxc.exe");
    Compiler::beside(Path::new(&dxc)).unwrap()
}

#[test]
fn a_shader_that_disagrees_with_the_program_is_refused() {
    let folder = Path::new(SHADERS);
    let source = Source {
        file: &folder.join("mips.hlsl"),
        entry: "compute",
        stage: Stages::COMPUTE,
        defines: &[],
        folders: &[folder],
    };
    let compiler = compiler();
    for form in [Form::Dxil, Form::Spirv] {
        refuses(form, &compiler.compile(&source, form).unwrap().interface)
    }
}

fn refuses(form: Form, shader: &Interface) {
    let slot = |name, slot| Wanted {
        name,
        group: 0,
        slot,
        layout: None,
    };
    let slots = [
        slot("source", SOURCE),
        slot("texels", TEXELS),
        slot("smooth", SMOOTH),
    ];
    let good = Expected {
        stage: Stages::COMPUTE,
        slots: &slots,
        data: Some((Step::LAYOUT, DATA)),
        attributes: &[],
        targets: 0,
        group_size: Some(GROUP_SIZE),
    };
    assert_eq!(shader.compare(&good), [""; 0]);

    let mut mistakes = vec![];
    let mut change = |n: usize, f: &dyn Fn(&mut Wanted)| {
        let mut slots = slots;
        f(&mut slots[n]);
        mistakes.push(shader.compare(&Expected {
            slots: &slots,
            ..good
        }))
    };
    change(0, &|w| w.name = "picture");
    change(0, &|w| w.slot.register = 1);
    change(0, &|w| w.group = 1);
    change(0, &|w| w.slot.stages = Stages::FRAGMENT);
    change(0, &|w| {
        w.slot.binding = Binding::Sampled {
            dimension: taktvale_gpu::Dimension::D2Array,
            sample: Sample::Uint,
        }
    });
    change(1, &|w| w.slot.binding = Binding::StorageWrite { stride: 8 });
    static OTHER: [layout::Field; 2] = layout::fields([("size", 1), ("gaps", 1)]);
    let other = layout::Layout {
        fields: &OTHER,
        bytes: 32,
    };
    let data = Some((other, DATA));
    mistakes.push(shader.compare(&Expected { data, ..good }));
    let hidden = DrawData::Inline {
        bytes: 32,
        stages: Stages::VERTEX,
    };
    let data = Some((Step::LAYOUT, hidden));
    mistakes.push(shader.compare(&Expected { data, ..good }));
    if form == Form::Spirv {
        let ranged = DrawData::Range {
            bytes: 32,
            stages: Stages::COMPUTE,
        };
        let data = Some((Step::LAYOUT, ranged));
        mistakes.push(shader.compare(&Expected { data, ..good }))
    }
    let group_size = Some([8, 4, 1]);
    mistakes.push(shader.compare(&Expected { group_size, ..good }));
    for (i, found) in mistakes.iter().enumerate() {
        assert_eq!(found.len(), 1, "{form:?}, mistake {i}: {found:?}")
    }
}

#[test]
fn what_only_spirv_can_get_wrong_is_refused() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let compiler = compiler();
    let made = |entry, stage| {
        let source = Source {
            file: &folder.join("tests.hlsl"),
            entry,
            stage,
            defines: &[],
            folders: &[],
        };
        Ok::<_, String>(compiler.compile(&source, Form::Spirv)?.interface)
    };
    assert!(made("gap", Stages::VERTEX).is_err());
    let made = |entry, stage| made(entry, stage).unwrap();
    let vertex = made("vertex", Stages::VERTEX);
    let fragment = made("fragment", Stages::FRAGMENT);
    assert_eq!(vertex.feeds(&fragment), [""; 0]);
    assert_eq!(
        vertex.feeds(&made("swapped", Stages::FRAGMENT)).len(),
        2,
        "stages that meet by name but not by number"
    );
    assert_eq!(vertex.feeds(&made("less", Stages::FRAGMENT)).len(), 1);

    let at = |location| Attribute {
        location,
        offset: 0,
        format: VertexFormat::F32x2,
    };
    let wrong = |shader: &Interface, stage, input, location, targets| {
        let binding = Binding::PixelInput {
            input,
            sample: Sample::Depth,
        };
        shader.compare(&Expected {
            stage,
            slots: &[Wanted {
                name: "depth",
                group: 1,
                slot: Slot::new(3, Stages::FRAGMENT, binding),
                layout: None,
            }],
            data: None,
            attributes: &[at(location)][..usize::from(stage == Stages::VERTEX)],
            targets,
            group_size: None,
        })
    };
    assert_eq!(wrong(&vertex, Stages::VERTEX, 2, 0, 0), [""; 0]);
    assert_eq!(wrong(&vertex, Stages::VERTEX, 2, 1, 0).len(), 2);
    assert_eq!(wrong(&fragment, Stages::FRAGMENT, 2, 0, 1), [""; 0]);
    assert_eq!(wrong(&fragment, Stages::FRAGMENT, 1, 0, 1).len(), 1);

    let waves = made("waves", Stages::COMPUTE);
    assert!(!waves.requires.is_empty(), "{waves:?}");
}

#[test]
fn every_allowed_capability_is_promised_by_the_profile() {
    let dxc =
        std::env::var_os("TAKTVALE_SHADERS_DXC").expect("TAKTVALE_SHADERS_DXC names no dxc.exe");
    let sdk = Path::new(&dxc).parent().unwrap().parent().unwrap();
    let file = "Config/VK_LAYER_KHRONOS_profiles/VP_ANDROID_vulkan_profile_2022.json";
    let profile = std::fs::read_to_string(sdk.join(file)).unwrap();
    for (capability, feature) in spirv::CAPABILITIES {
        if let Some(feature) = feature {
            let promise = format!("\"{feature}\": true");
            assert!(profile.contains(&promise), "{capability}: {feature}")
        }
    }
}
