use anyhow::{Context, Result, bail, ensure};
use naga::{AddressSpace, ImageClass, ShaderStage, StorageAccess, TypeInner, back::hlsl, valid};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

mod sdk;
pub use sdk::Dxc;

#[path = "../../../viewer/src/expedition/gpu/woodland_shader_sources.rs"]
mod forest;

// Match the language and strictness used by the pinned Naga/wgpu DX12 control.
const DXC_FLAGS: &[&str] = &["-HV", "2018", "-Ges", "-O3", "-Wno-parentheses-equality"];
const MODEL: &str = "6_0";
const NAGA: &str = "26.0.0";
const SAMPLER_INDEX_SPACE: u8 = 255;

struct Entry {
    name: String,
    hlsl_name: String,
    profile: String,
    resources: Vec<naga::ResourceBinding>,
}

struct Translation {
    hlsl: String,
    entries: Vec<Entry>,
    bindings: Vec<Value>,
}

fn register_class(module: &naga::Module, global: &naga::GlobalVariable) -> Result<&'static str> {
    match (&global.space, &module.types[global.ty].inner) {
        (AddressSpace::Uniform, _) => Ok("b"),
        (AddressSpace::Storage { access }, _) => Ok(if access.contains(StorageAccess::STORE) {
            "u"
        } else {
            "t"
        }),
        (AddressSpace::Handle, TypeInner::Sampler { .. }) => Ok("s"),
        (AddressSpace::Handle, TypeInner::Image { class, .. }) => match class {
            ImageClass::Storage { access, .. } if access.contains(StorageAccess::STORE) => Ok("u"),
            _ => Ok("t"),
        },
        _ => bail!("unsupported resource layout for {:?}", global.name),
    }
}

// Naga 26 emits scalar samplers through wgpu's heap and per-group index buffers.
// Replace only its generated declarations and reject any unhandled scaffolding.
fn direct_samplers(source: &str, bindings: &BTreeMap<(u32, u32), bool>) -> Result<String> {
    if bindings.is_empty() {
        return Ok(source.to_owned());
    }

    let mut names = BTreeMap::new();
    for line in source.lines() {
        if let Some((name, register)) = line
            .strip_prefix("StructuredBuffer<uint> ")
            .and_then(|line| line.split_once(" : register(t"))
            && let Some(group) = register.strip_suffix(", space255);")
            && name.starts_with("nagaGroup")
        {
            names.insert(name, group.parse::<u32>()?);
        }
    }

    let mut found = BTreeSet::new();
    let mut output = String::new();
    for line in source.lines() {
        let heap_decl = line.starts_with("SamplerState nagaSamplerHeap[")
            || line.starts_with("SamplerComparisonState nagaComparisonSamplerHeap[");
        let index_decl = line
            .strip_prefix("StructuredBuffer<uint> ")
            .and_then(|line| line.split_once(" : register(t"))
            .is_some_and(|(name, _)| names.contains_key(name));
        if heap_decl || index_decl {
            continue;
        }

        if let Some((declaration, access)) = line
            .strip_prefix("static const ")
            .and_then(|line| line.split_once(" = "))
            && let Some((heap, index)) = access.split_once('[')
            && matches!(heap, "nagaSamplerHeap" | "nagaComparisonSamplerHeap")
        {
            let (buffer, register) = index
                .strip_suffix("]];")
                .and_then(|index| index.split_once('['))
                .context("unexpected Naga sampler access")?;
            let group = *names
                .get(buffer)
                .context("missing Naga sampler index buffer")?;
            let register = register.parse::<u32>()?;
            let comparison = *bindings
                .get(&(group, register))
                .context("unexpected sampler binding")?;
            let kind = if comparison {
                "SamplerComparisonState "
            } else {
                "SamplerState "
            };
            ensure!(
                declaration.starts_with(kind)
                    && comparison == (heap == "nagaComparisonSamplerHeap"),
                "unexpected Naga sampler type for group {group} binding {register}"
            );
            ensure!(
                found.insert((group, register)),
                "duplicate sampler declaration"
            );
            use std::fmt::Write;
            writeln!(
                output,
                "{declaration} : register(s{register}, space{group});"
            )?;
            continue;
        }
        ensure!(
            !line.contains("nagaSamplerHeap") && !line.contains("nagaComparisonSamplerHeap"),
            "unsupported Naga sampler expression: {line}"
        );
        output.push_str(line);
        output.push('\n');
    }
    ensure!(
        found.len() == bindings.len(),
        "missing scalar sampler declarations"
    );
    Ok(output)
}

fn translate(source: &str) -> Result<Translation> {
    let module = naga::front::wgsl::parse_str(source)
        .map_err(|error| anyhow::anyhow!(error.emit_to_string(source)))?;
    let info = valid::Validator::new(
        valid::ValidationFlags::all(),
        valid::Capabilities::default(),
    )
    .validate(&module)
    .map_err(|error| anyhow::anyhow!(error.emit_to_string(source)))?;
    ensure!(
        !module.entry_points.is_empty(),
        "shader has no entry points"
    );

    let is_workgroup_count = |binding: Option<&naga::Binding>| {
        matches!(
            binding,
            Some(naga::Binding::BuiltIn(naga::BuiltIn::NumWorkGroups))
        )
    };
    ensure!(
        !module.entry_points.iter().any(|entry| {
            entry.function.arguments.iter().any(|arg| {
                is_workgroup_count(arg.binding.as_ref())
                    || matches!(&module.types[arg.ty].inner, TypeInner::Struct { members, .. }
                    if members.iter().any(|member| is_workgroup_count(member.binding.as_ref())))
            })
        }),
        "num_workgroups requires dispatch constants outside the bridge layout"
    );

    let mut options = hlsl::Options {
        shader_model: hlsl::ShaderModel::V6_0,
        fake_missing_bindings: false,
        ..Default::default()
    };
    let mut bindings = Vec::new();
    let mut samplers = BTreeMap::new();
    for (_, global) in module.global_variables.iter() {
        if global.space == AddressSpace::PushConstant {
            bail!("push constants are outside the bridge layout");
        }
        let Some(binding) = global.binding else {
            continue;
        };
        let space =
            u8::try_from(binding.group).context("WGSL group exceeds Naga register space")?;
        options.binding_map.insert(
            binding,
            hlsl::BindTarget {
                space,
                register: binding.binding,
                restrict_indexing: true,
                ..Default::default()
            },
        );
        if let TypeInner::Sampler { comparison } = module.types[global.ty].inner {
            samplers.insert((binding.group, binding.binding), comparison);
            options.sampler_buffer_binding_map.insert(
                hlsl::SamplerIndexBufferKey {
                    group: binding.group,
                },
                hlsl::BindTarget {
                    space: SAMPLER_INDEX_SPACE,
                    register: binding.group,
                    ..Default::default()
                },
            );
        }
        bindings.push(json!({
            "name": global.name,
            "group": binding.group,
            "binding": binding.binding,
            "space": space,
            "register": binding.binding,
            "class": register_class(&module, global)?,
        }));
    }

    let mut hlsl = String::new();
    let reflection = hlsl::Writer::new(&mut hlsl, &options, &hlsl::PipelineOptions::default())
        .write(&module, &info, None)
        .context("translate WGSL to HLSL")?;
    let hlsl = direct_samplers(&hlsl, &samplers)?;

    let mut names = BTreeSet::new();
    let mut entries = Vec::new();
    for (index, (entry, hlsl_name)) in module
        .entry_points
        .iter()
        .zip(reflection.entry_point_names)
        .enumerate()
    {
        let lower = entry.name.to_ascii_lowercase();
        let reserved = matches!(lower.as_str(), "con" | "prn" | "aux" | "nul")
            || (1..=9)
                .any(|index| lower == format!("com{index}") || lower == format!("lpt{index}"));
        ensure!(
            !reserved
                && entry
                    .name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                && names.insert(lower),
            "entry cannot be used as a unique file name: {}",
            entry.name
        );
        let stage = match entry.stage {
            ShaderStage::Vertex => "vs",
            ShaderStage::Fragment => "ps",
            ShaderStage::Compute => "cs",
            _ => bail!("unsupported stage {:?}", entry.stage),
        };
        let resources = module
            .global_variables
            .iter()
            .filter_map(|(handle, global)| {
                if info.get_entry_point(index)[handle].is_empty() {
                    None
                } else {
                    global.binding
                }
            })
            .collect();
        entries.push(Entry {
            name: entry.name.clone(),
            hlsl_name: hlsl_name?,
            profile: format!("{stage}_{MODEL}"),
            resources,
        });
    }
    ensure!(
        entries.len() == module.entry_points.len(),
        "incomplete entry point reflection"
    );
    Ok(Translation {
        hlsl,
        entries,
        bindings,
    })
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn content_identity(bytes: &[u8]) -> Value {
    json!({ "algorithm": "BLAKE3-256", "digest": blake3::hash(bytes).to_hex().to_string() })
}

fn identity(name: &str, bytes: &[u8]) -> Value {
    json!({ "name": name, "bytes": bytes.len(), "sha256": sha256(bytes) })
}

fn derived(name: &str, bytes: &[u8]) -> Value {
    let mut result = identity(name, bytes);
    result["content_identity"] = content_identity(bytes);
    result
}

pub struct Artifacts {
    pub entries: Vec<String>,
    pub digest: String,
}

pub fn forest_input_paths() -> impl Iterator<Item = PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let bundle = root.join("viewer/src/expedition/gpu/woodland_shader_sources.rs");
    std::iter::once(bundle).chain(forest::PARTS.iter().map(move |(name, _)| root.join(name)))
}

const FOREST_ENTRIES: &[&str] = &[
    "fullscreen",
    "sky_vertex",
    "sky_colour",
    "model",
    "occlude",
    "shade",
    "shade_ground",
    "shade_prop",
    "shade_plant",
    "bounce_source",
    "gather",
    "return_light",
    "scatter",
    "develop",
    "focus_lens",
    "accumulate",
    "moving_model",
    "moving_prop",
    "moving_ground",
    "moving_plant",
    "simulate_effects",
    "sprite_vertex",
    "sprite_colour",
    "embers",
];

pub fn compile_forest(dxc: &Dxc, out: &Path, cargo_lock: &[u8]) -> Result<Artifacts> {
    compile(
        dxc,
        out,
        forest::SOURCE,
        forest::PARTS,
        cargo_lock,
        FOREST_ENTRIES,
    )
}

pub fn compile_file(dxc: &Dxc, out: &Path, input: &Path, cargo_lock: &[u8]) -> Result<Artifacts> {
    let name = input
        .file_name()
        .and_then(|name| name.to_str())
        .context("invalid WGSL file name")?;
    let source = fs::read_to_string(input).with_context(|| format!("read {}", input.display()))?;
    compile(dxc, out, &source, &[(name, &source)], cargo_lock, &[])
}

pub fn build_forest(dxc: &Dxc, out: &Path, cargo_lock: &[u8]) -> Result<()> {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let directory = format!("forest-dxil-{}-{nonce}", std::process::id());
    let shaders = out.join(&directory);
    let compiled = compile_forest(dxc, &shaders, cargo_lock)?;
    let mut include = String::from("fn shader(name: &str) -> &'static [u8] {\n    match name {\n");
    use std::fmt::Write;
    for name in compiled.entries {
        writeln!(
            include,
            "        {name:?} => include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{directory}/{name}.dxil\")),"
        )?;
    }
    include.push_str("        _ => panic!(\"unknown forest shader {name}\"),\n    }\n}\n");
    writeln!(
        include,
        "const SHADER_MANIFEST: &str = include_str!(concat!(env!(\"OUT_DIR\"), \"/{directory}/manifest.json\"));"
    )?;

    // Publish the include only after all the files it names have been written.
    let staged = shaders.join("forest_dxil.rs");
    fs::write(&staged, include)?;
    fs::rename(staged, out.join("forest_dxil.rs"))
        .context("publish the complete forest shader include")
}

fn run_dxc(command: &mut Command) -> Result<Output> {
    let output = command.output().context("launch DXC")?;
    ensure!(
        output.status.success(),
        "DXC failed with {}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output)
}

fn compile(
    dxc: &Dxc,
    out: &Path,
    source: &str,
    parts: &[(&str, &str)],
    cargo_lock: &[u8],
    required_entries: &[&str],
) -> Result<Artifacts> {
    let translated = translate(source)?;
    for name in required_entries {
        ensure!(
            translated.entries.iter().any(|entry| entry.name == *name),
            "Missing required forest entry {name}"
        );
    }
    let toolchain = dxc.identities()?;
    let version = run_dxc(dxc.command().arg("--version")).context("query DXC version")?;
    let version = String::from_utf8(version.stdout)?;
    ensure!(!version.trim().is_empty(), "DXC reported an empty version");

    let out = env::current_dir()?.join(out);
    fs::create_dir(&out)
        .with_context(|| format!("create fresh output directory {}", out.display()))?;
    let hlsl = out.join("source.hlsl");
    fs::write(&hlsl, &translated.hlsl)?;

    let mut entries = Vec::new();
    let mut names = Vec::new();
    for entry in translated.entries {
        let file = format!("{}.dxil", entry.name);
        let output = run_dxc(
            dxc.command()
                .args(DXC_FLAGS)
                .args(["-T", &entry.profile, "-E", &entry.hlsl_name, "-Fo"])
                .arg(out.join(&file))
                .arg(&hlsl),
        )
        .with_context(|| format!("compile {} as {}", entry.name, entry.profile))?;
        if !output.stderr.is_empty() {
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
        }
        let bytes = fs::read(out.join(&file))?;
        ensure!(
            bytes.starts_with(b"DXBC"),
            "DXC produced an invalid container for {}",
            entry.name
        );
        entries.push(json!({
            "name": entry.name,
            "hlsl_entry": entry.hlsl_name,
            "profile": entry.profile,
            "dxil": derived(&file, &bytes),
            "wgsl_resources": entry.resources.iter().map(|binding| {
                json!([binding.group, binding.binding])
            }).collect::<Vec<_>>(),
        }));
        names.push(entry.name);
    }
    ensure!(
        dxc.identities()? == toolchain,
        "DXC changed during shader compilation"
    );
    let mut manifest = json!({
        "version": 2,
        "naga": NAGA,
        "dxc_version": version.trim(),
        "dxc_flags": DXC_FLAGS,
        "dxc_arguments": ["-T", "{profile}", "-E", "{hlsl_entry}", "-Fo", "{dxil.name}", "source.hlsl"],
        "toolchain": toolchain,
        "build_dependencies": {
            "standalone_cargo_lock": identity("Cargo.lock", cargo_lock),
            "viewer_cargo_lock": identity("viewer/Cargo.lock", include_bytes!("../../../viewer/Cargo.lock")),
            "fir_creek_cargo_lock": identity("viewer/fir-creek/Cargo.lock", include_bytes!("../../../viewer/fir-creek/Cargo.lock")),
            "bridge": [
                identity("lib.rs", include_bytes!("lib.rs")),
                identity("sdk.rs", include_bytes!("sdk.rs")),
            ],
        },
        "source_parts": parts.iter().map(|(name, text)| identity(name, text.as_bytes())).collect::<Vec<_>>(),
        "combined_source": identity("WGSL", source.as_bytes()),
        "hlsl": derived("source.hlsl", translated.hlsl.as_bytes()),
        "entries": entries,
        "bindings": translated.bindings,
        "layout": {
            "group_is_space": true,
            "binding_is_register": true,
            "sampler_index_buffers": false,
            "special_constants": false,
            "dynamic_storage_offsets": false,
            "draw_start_for_builtin_indices": 0,
        },
    });
    let artifact = content_identity(&serde_json::to_vec(&manifest)?);
    let digest = artifact["digest"]
        .as_str()
        .expect("identity has a digest")
        .to_owned();
    manifest["artifact_identity"] = artifact;
    let mut manifest = serde_json::to_string_pretty(&manifest)?;
    manifest.push('\n');
    fs::write(out.join("manifest.json"), manifest)?;
    Ok(Artifacts {
        entries: names,
        digest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_forest_and_particle_compute() -> Result<()> {
        assert_eq!(
            forest::SOURCE,
            forest::PARTS
                .iter()
                .map(|(_, source)| *source)
                .collect::<Vec<_>>()
                .join("\n")
        );
        let result = translate(forest::SOURCE)?;
        for &name in FOREST_ENTRIES {
            assert!(
                result.entries.iter().any(|entry| entry.name == name),
                "{name}"
            );
        }
        assert!(result.hlsl.contains("register(s4, space0)"));
        assert!(result.hlsl.contains("register(s26, space0)"));
        assert!(!result.hlsl.contains("SamplerIndexArray"));
        Ok(())
    }

    #[test]
    fn sampler_registers_follow_groups_and_bindings() -> Result<()> {
        let source = "
            @group(2) @binding(11) var words: texture_2d<f32>;
            @group(3) @binding(11) var paint: sampler;
            @group(2) @binding(12) var second: sampler;
            @fragment fn color(@location(0) uv: vec2f) -> @location(0) vec4f {
                return textureSample(words, paint, uv) + textureSample(words, second, uv);
            }";
        let result = translate(source)?;
        assert!(result.hlsl.contains("register(s11, space3)"));
        assert!(result.hlsl.contains("register(s12, space2)"));
        assert!(!result.hlsl.contains("SamplerIndexArray"));
        assert!(!result.hlsl.contains("nagaSamplerHeap"));
        Ok(())
    }
}
