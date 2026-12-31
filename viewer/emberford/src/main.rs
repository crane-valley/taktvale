#[cfg(all(windows, target_arch = "x86_64"))]
mod client;

#[cfg(all(windows, target_arch = "x86_64"))]
fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    client::run(&args)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() -> std::process::ExitCode {
    eprintln!("The player requires Windows x64");
    std::process::ExitCode::FAILURE
}
