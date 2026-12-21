#![forbid(unsafe_code)]

#[allow(dead_code)]
#[path = "../../src/expedition/gpu/backend.rs"]
mod backend;
mod depth;
#[allow(dead_code)]
#[path = "../../src/forest_pack.rs"]
mod forest_pack;
mod reference;
#[allow(dead_code)]
#[path = "../../src/expedition/gpu/woodland_shader_sources.rs"]
mod shader_sources;
mod workload;

// The shared backend module uses the expedition crate's capture digest.
#[cfg(all(
    target_os = "windows",
    target_arch = "x86_64",
    feature = "dx12-reference"
))]
mod capture {
    pub(crate) use super::hash as digest;
}

use anyhow::{Context, Result, bail, ensure};
use depth::Depth;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use workload::{Detail, Input, Wind, Workload};

const DIM: u32 = 1024;
const DEPTH_BYTES: usize = (DIM * DIM * 4) as usize;
const USAGE: &str = "Usage: forest_shadow PACK.tvf [--backend all|vulkan|dx12|native] [--dxc ABSOLUTE_SDK_DLL] [--debug] [--output NEW_DIR] [--describe]";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Backend {
    Vulkan,
    Dx12,
    Native,
}

impl Backend {
    fn name(self) -> &'static str {
        match self {
            Self::Vulkan => "vulkan",
            Self::Dx12 => "dx12",
            Self::Native => "native",
        }
    }
}

struct Args {
    pack: PathBuf,
    backends: Vec<Backend>,
    dxc: Option<String>,
    debug: bool,
    output: Option<PathBuf>,
    describe: bool,
}

impl Args {
    fn parse() -> Result<Self> {
        let mut args = env::args_os().skip(1);
        let pack = PathBuf::from(args.next().context(USAGE)?);
        ensure!(
            !pack.as_os_str().to_string_lossy().starts_with("--"),
            "{USAGE}"
        );
        let mut backend = None;
        let mut dxc = None;
        let mut debug = false;
        let mut output = None;
        let mut describe = false;
        while let Some(option) = args.next() {
            let mut value = || -> Result<OsString> {
                args.next()
                    .with_context(|| format!("Missing value for {}", option.to_string_lossy()))
            };
            match option.to_str() {
                Some("--backend") if backend.is_none() => {
                    backend = Some(match value()?.to_str() {
                        Some("all") => vec![Backend::Vulkan, Backend::Dx12, Backend::Native],
                        Some("vulkan") => vec![Backend::Vulkan],
                        Some("dx12") => vec![Backend::Dx12],
                        Some("native") => vec![Backend::Native],
                        _ => bail!("{USAGE}"),
                    })
                }
                Some("--dxc") if dxc.is_none() => {
                    dxc = Some(
                        value()?
                            .into_string()
                            .map_err(|_| anyhow::anyhow!("Invalid SDK DLL path"))?,
                    )
                }
                Some("--output") if output.is_none() => output = Some(PathBuf::from(value()?)),
                Some("--debug") if !debug => debug = true,
                Some("--describe") if !describe => describe = true,
                _ => bail!("{USAGE}"),
            }
        }
        let backends =
            backend.unwrap_or_else(|| vec![Backend::Vulkan, Backend::Dx12, Backend::Native]);
        ensure!(
            dxc.is_none() || backends.contains(&Backend::Dx12),
            "--dxc applies only to wgpu DX12"
        );
        ensure!(
            !describe || (output.is_none() && !debug),
            "--describe does not render or write depth files"
        );
        Ok(Self {
            pack,
            backends,
            dxc,
            debug,
            output,
            describe,
        })
    }
}

struct ResultFrame {
    depth: Vec<u8>,
    gpu_ns: u64,
    warnings: Option<u64>,
}

struct Sample {
    label: String,
    raw: Vec<u8>,
    depth: Depth,
    gpu_ns: u64,
    warnings: Option<u64>,
}

struct Run {
    backend: Backend,
    metadata: Value,
    samples: Vec<Sample>,
}

fn run_backend(
    backend: Backend,
    metadata: Value,
    workload: &Workload,
    mut draw: impl FnMut(&Input<'_>) -> Result<ResultFrame>,
) -> Result<Run> {
    let mut samples = Vec::new();
    for detail in [Detail::Full, Detail::Lean] {
        for wind in [Wind::Calm, Wind::Gust] {
            let label = format!("{}-{}", detail.name(), wind.name());
            let frame = draw(&workload.input(detail, wind))
                .with_context(|| format!("{} {label}", backend.name()))?;
            let depth =
                Depth::read(&frame.depth).with_context(|| format!("{} {label}", backend.name()))?;
            ensure!(
                frame.gpu_ns > 0,
                "{} {label} did not record GPU time",
                backend.name()
            );
            samples.push(Sample {
                label,
                raw: frame.depth,
                depth,
                gpu_ns: frame.gpu_ns,
                warnings: frame.warnings,
            });
        }
        let pair = &samples[samples.len() - 2..];
        ensure!(
            pair[0].depth.delta(&pair[1].depth).changed(),
            "{} {} shadow did not react to wind",
            backend.name(),
            detail.name()
        );
    }
    Ok(Run {
        backend,
        metadata,
        samples,
    })
}

fn main() -> Result<()> {
    if env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!("{USAGE}");
        return Ok(());
    }
    let args = Args::parse()?;
    let workload = Workload::open(&args.pack)?;
    let source_hash = hash(shader_sources::SOURCE.as_bytes());
    let common = json!({
        "version":1,"workload":workload.identity,"wgsl_sha256":source_hash,
        "raster":{"size":[DIM,DIM],"format":"Depth32Float","clip_depth":[0,1],"clear":1,
            "front_face":"ccw","cull":"none","bias_constant":2,"bias_slope":1.7,
            "depth_compare":"less_equal","alpha_cutoff":0.48,
            "tile_anisotropy":{"full":8,"lean":2}},
    });
    if args.describe {
        #[cfg(all(
            target_os = "windows",
            target_arch = "x86_64",
            feature = "native-forest"
        ))]
        {
            let native_shader = taktvale_d3d12::forest::shader_identity()?;
            ensure!(
                native_shader["combined_source"]["sha256"] == source_hash,
                "Native shader source differs from the reference WGSL"
            );
        }
        println!("{}", serde_json::to_string_pretty(&common)?);
        return Ok(());
    }
    ensure!(
        !args.backends.contains(&Backend::Dx12) || args.dxc.is_some(),
        "wgpu DX12 requires --dxc ABSOLUTE_SDK_DLL"
    );
    let mut runs = render(&args, &workload, &source_hash)?;
    let execution_order: Vec<_> = runs.iter().map(|run| run.backend.name()).collect();
    runs.sort_by_key(|run| {
        args.backends
            .iter()
            .position(|&backend| backend == run.backend)
            .unwrap()
    });
    let mut comparisons = Vec::new();
    for (i, base) in runs.iter().enumerate() {
        for other in &runs[i + 1..] {
            let a = &base.metadata["adapter"];
            let b = &other.metadata["adapter"];
            ensure!(
                !a["vendor"].is_null()
                    && !a["device"].is_null()
                    && a["vendor"] == b["vendor"]
                    && a["device"] == b["device"]
                    && a["name"] == b["name"],
                "Adapter identity differs between {} and {}",
                base.backend.name(),
                other.backend.name()
            );
            for (base_sample, other_sample) in base.samples.iter().zip(&other.samples) {
                comparisons.push(json!({
                    "base":base.backend.name(),"other":other.backend.name(),"case":base_sample.label,
                    "depth":base_sample.depth.delta(&other_sample.depth),
                }));
            }
        }
    }
    let mut report = common;
    report["runs"] = json!(runs.iter().map(|run| json!({
        "backend":run.backend.name(),"metadata":run.metadata,
        "samples":run.samples.iter().map(|s| json!({"case":s.label,"depth":s.depth.summary,"gpu_ns":s.gpu_ns,"warnings":s.warnings})).collect::<Vec<_>>(),
        "wind":{"full":run.samples[0].depth.delta(&run.samples[1].depth),"lean":run.samples[2].depth.delta(&run.samples[3].depth)},
    })).collect::<Vec<_>>());
    report["comparisons"] = json!(comparisons);
    report["execution_order"] = json!(execution_order);
    if let Some(output) = &args.output {
        let directory = output_directory(output)?;
        for run in &runs {
            for sample in &run.samples {
                fs::File::create_new(directory.join(format!(
                    "{}-{}.d32",
                    run.backend.name(),
                    sample.label
                )))?
                .write_all(&sample.raw)?;
            }
        }
        let mut file = fs::File::create_new(directory.join("report.json"))?;
        serde_json::to_writer_pretty(&mut file, &report)?;
        writeln!(file)?;
        file.flush()?;
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn render(args: &Args, workload: &Workload, source_hash: &str) -> Result<Vec<Run>> {
    let wants_native = args.backends.contains(&Backend::Native);
    let wants_debug_layer = args.debug && (wants_native || args.backends.contains(&Backend::Dx12));
    let mut runs = Vec::new();
    #[cfg(all(
        target_os = "windows",
        target_arch = "x86_64",
        feature = "native-forest"
    ))]
    let native_debug_enabled = {
        if wants_native || wants_debug_layer {
            use taktvale_d3d12::{Options, Runtime, Validation, forest};
            let validation = if args.debug {
                Validation::Debug
            } else {
                Validation::Off
            };
            let mut runtime = Runtime::open(Options {
                validation,
                ..Default::default()
            })
            .context("Opening native D3D12 device and requested debug layer")?;
            if wants_native {
                let shader = forest::shader_identity()?;
                ensure!(
                    shader["combined_source"]["sha256"] == source_hash,
                    "Native shader source differs from the reference WGSL"
                );
                let mut metadata = runtime.info()?;
                metadata["implementation"] = json!("taktvale");
                metadata["shader"] = shader;
                runs.push(run_backend(Backend::Native, metadata, workload, |input| {
                    let input = forest::ShadowInput {
                        vertices: input.vertices,
                        indices: input.indices,
                        instances: input.instances,
                        first_instance: workload::FIRST_INSTANCE,
                        camera: input.camera,
                        wind: input.wind,
                        colour: input.colour,
                        side: input.side,
                        mips: input.mips,
                        anisotropy: input.anisotropy,
                    };
                    let result = runtime.forest_shadow(&input)?;
                    ensure!(
                        result.warnings == 0,
                        "D3D12 reported {} validation warnings",
                        result.warnings
                    );
                    Ok(ResultFrame {
                        depth: result.depth,
                        gpu_ns: result.gpu_ns,
                        warnings: Some(result.warnings),
                    })
                })?);
            }
            args.debug
        } else {
            false
        }
    };
    #[cfg(not(all(
        target_os = "windows",
        target_arch = "x86_64",
        feature = "native-forest"
    )))]
    let native_debug_enabled = {
        let _ = source_hash;
        ensure!(
            !(wants_native || wants_debug_layer),
            "Native D3D12 and DX12 debug require Windows x64 and --features native-forest"
        );
        false
    };
    for backend in args
        .backends
        .iter()
        .copied()
        .filter(|&b| b != Backend::Native)
    {
        let dxc = if backend == Backend::Dx12 {
            args.dxc.as_deref()
        } else {
            None
        };
        let reference =
            reference::Reference::open(backend.name(), dxc, args.debug, native_debug_enabled)
                .with_context(|| format!("Opening {}", backend.name()))?;
        runs.push(run_backend(
            backend,
            reference.metadata.clone(),
            workload,
            |input| reference.draw(input),
        )?);
    }
    Ok(runs)
}

fn output_directory(output: &Path) -> Result<PathBuf> {
    let abs = std::path::absolute(output)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("Missing repository root")?
        .canonicalize()?;
    let parent = abs
        .parent()
        .context("Missing output parent")?
        .canonicalize()?;
    ensure!(
        !parent.starts_with(&root),
        "Write diagnostic output outside the checkout"
    );
    let directory = parent.join(abs.file_name().context("Missing output directory name")?);
    fs::create_dir(&directory)
        .with_context(|| format!("Creating fresh output directory {}", directory.display()))?;
    Ok(directory)
}

pub(crate) fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
