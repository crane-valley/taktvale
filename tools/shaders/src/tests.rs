use crate::*;
use std::path::Path;
use taktvale_gpu::{
    Attribute, Binding, Dimension, DrawData, Format, Sample, ShaderFeatures, Slot, Stages,
    VertexFormat,
};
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
        needs: ShaderFeatures::NONE,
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
            needs: ShaderFeatures::NONE,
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

#[test]
fn what_a_shader_needs_is_what_it_declares() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let compiler = compiler();
    let (waves, short, long) = (
        ShaderFeatures::SUBGROUPS,
        ShaderFeatures::SHORT,
        ShaderFeatures::LONG,
    );
    for form in [Form::Dxil, Form::Spirv] {
        let made = |entry, needs| {
            let source = Source {
                file: &folder.join("tests.hlsl"),
                entry,
                stage: Stages::COMPUTE,
                needs,
                defines: &[],
                folders: &[],
            };
            compiler.compile(&source, form).map(|c| c.interface)
        };
        for (entry, needs) in [("waves", waves), ("shorts", short), ("longs", long)] {
            let good = made(entry, needs).unwrap();
            assert_eq!(good.requires, [""; 0], "{entry}");
            let more = made(entry, needs | waves | long).unwrap_err();
            assert!(more.contains("and does not need it"), "{more}");
            if needs != short {
                let less = made(entry, ShaderFeatures::NONE).unwrap_err();
                assert!(less.contains("and does not declare it"), "{less}")
            }
        }
    }
}

#[test]
fn a_texture_that_a_shader_writes_is_compared() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let kit = Path::new(SHADERS);
    let compiler = compiler();
    for form in [Form::Dxil, Form::Spirv] {
        let made = |entry| {
            let source = Source {
                file: &folder.join("tests.hlsl"),
                entry,
                stage: Stages::COMPUTE,
                needs: ShaderFeatures::NONE,
                defines: &[],
                folders: &[kit],
            };
            compiler.compile(&source, form).map(|c| c.interface)
        };
        let wrong = |shader: &Interface, dimension, format, read| {
            let binding = Binding::TextureWrite {
                dimension,
                format,
                read,
            };
            let slots = [Wanted {
                name: "colors",
                group: 0,
                slot: Slot::new(0, Stages::COMPUTE, binding),
                layout: None,
            }];
            shader.compare(&Expected {
                stage: Stages::COMPUTE,
                slots: &slots,
                data: None,
                attributes: &[],
                targets: 0,
                group_size: None,
            })
        };
        let (flat, plain) = (Dimension::D2, Format::Rgba8Unorm);
        let write = made("write").unwrap();
        assert_eq!(wrong(&write, flat, plain, false), [""; 0]);
        assert_eq!(wrong(&write, flat, plain, true), [""; 0]);
        assert_eq!(wrong(&write, Dimension::D3, plain, false).len(), 1);
        assert_eq!(wrong(&write, flat, Format::Rgba8Uint, false).len(), 1);
        let other = wrong(&write, flat, Format::Rgba16Float, false);
        assert_eq!(other.len(), usize::from(form == Form::Spirv));
        let both = made("both").unwrap();
        assert_eq!(wrong(&both, flat, plain, false).len(), 1);
        assert_eq!(wrong(&both, flat, plain, true), [""; 0])
    }
    let source = Source {
        file: &folder.join("tests.hlsl"),
        entry: "count",
        stage: Stages::COMPUTE,
        needs: ShaderFeatures::NONE,
        defines: &[],
        folders: &[kit],
    };
    let why = compiler.compile(&source, Form::Spirv).err().unwrap();
    assert!(why.contains("an atomic operation on a texture"), "{why}")
}
