use anyhow::{Context, Result};
use serde_json::{Value, json};
use taktvale_d3d12::{Options, Validation, compat_probe};
use taktvale_forest_compat::{
    Probe,
    archive::Pack,
    coverage::Masks,
    fetch::Draw,
    gradient, run as probe_pack,
    texture::{Format, Readback, Texture},
};

pub fn run(pack: &Pack, debug: bool) -> Result<Value> {
    Ok(capture(pack, debug)?.0)
}

pub(super) fn capture(pack: &Pack, debug: bool) -> Result<(Value, Masks, gradient::Samples)> {
    let mut probe = Native(
        compat_probe::Device::open(Options {
            validation: if debug {
                Validation::Debug
            } else {
                Validation::Off
            },
            ..Default::default()
        })?,
        None,
    );
    let mut report = probe_pack(pack, Some(&mut probe))?;
    let samples = gradient::Samples::decode(&probe.0.gradients(&gradient::chain())?)?;
    let masks = probe.1.context("Missing Full sprays coverage")?;
    report["gradients"] = samples.summary();
    report["coverage_4x"] = masks.summary().clone();
    let details = probe.0.report()?;
    report["adapter"] = details["adapter"].clone();
    report["adapter"]["backend"] = json!("D3D12");
    report["adapter"]["implementation"] = json!("taktvale");
    report["validation"] = json!({ "debug": debug, "warnings": details["warnings"] });
    let shaders = &details["compiler"];
    let mut probes = serde_json::Map::new();
    for name in ["fetch", "sample", "gradient", "coverage"] {
        let digest = shaders[name]["combined_source"]["sha256"]
            .as_str()
            .with_context(|| format!("Missing native {name} WGSL identity"))?;
        probes.insert(name.to_owned(), json!(digest));
    }
    report["probes_sha256"] = Value::Object(probes);
    report["compiler"] = shaders.clone();
    Ok((report, masks, samples))
}

struct Native(compat_probe::Device, Option<Masks>);

impl Probe for Native {
    fn draw(&mut self, input: &Draw<'_>) -> Result<Vec<u8>> {
        self.0.draw(&compat_probe::Draw {
            page: input.page,
            vertices: input.vertices.clone(),
            indices: input.indices.clone(),
            instances: &input.instances,
            height: input.height,
        })
    }

    fn texture(&mut self, input: &Texture<'_>) -> Result<Readback> {
        let result = self.0.texture(&compat_probe::Image {
            format: match input.format {
                Format::Bc3Srgb => compat_probe::Format::Bc3Srgb,
                Format::Bc5 => compat_probe::Format::Bc5,
                Format::Bc3 => compat_probe::Format::Bc3,
                Format::Rgb9e5 => compat_probe::Format::Rgb9e5,
            },
            width: input.width,
            height: input.height,
            mips: input.mips,
            layers: &input.layers,
        })?;
        if input.name == "sprays/full" && input.format == Format::Bc3Srgb {
            let masks = self.0.coverage(
                [input.width, input.height],
                input.mips.try_into()?,
                input.layers[0],
            )?;
            self.1 = Some(Masks::from_readback(&masks)?);
        }
        Ok(Readback {
            bytes: result.bytes,
            samples: result.samples,
        })
    }
}
