#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use taktvale_d3d12::{Adapter, Options, Runtime, Validation};
    let mut options = Options::default();
    let mut run = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--warp" => options.adapter = Adapter::Warp,
            "--debug" => options.validation = Validation::Debug,
            "--gpu-validation" => options.validation = Validation::Gpu,
            "--test" => run = true,
            _ => anyhow::bail!("Expected [--warp] [--debug|--gpu-validation] [--test]"),
        }
    }
    let mut runtime = Runtime::open(options)?;
    let mut report = runtime.info()?;
    if run {
        report["transfers"] = runtime.validate()?;
        #[cfg(feature = "forest")]
        {
            report["forest"] = runtime.forest_pipelines()?;
        }
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

#[cfg(not(windows))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("D3D12 probe requires Windows")
}
