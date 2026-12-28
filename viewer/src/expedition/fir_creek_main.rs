#[cfg(not(all(
    windows,
    target_arch = "x86_64",
    feature = "native-forest",
    feature = "fir-creek"
)))]
compile_error!("The standalone Fir Creek player requires Windows x64 and its default features.");

#[path = "capture/shared.rs"]
mod capture;
#[allow(
    dead_code,
    reason = "Shared bindings include the expedition jump action"
)]
mod controls;
#[allow(dead_code, reason = "Other biomes also consume the scatter helpers")]
mod cover;
mod creek;
#[allow(dead_code, reason = "Other scenes use the procedural canopy builder")]
mod forest;
#[path = "../forest_pack.rs"]
pub mod forest_pack;
#[path = "gpu/standalone.rs"]
mod gpu;
#[allow(dead_code, reason = "Other scenes use the procedural grove builder")]
mod grove;
#[allow(
    dead_code,
    reason = "Other scenes also encode general-purpose light lists"
)]
mod lighting;
mod look;
#[allow(dead_code, reason = "Other scenes use orbit and interception cameras")]
mod math;
#[cfg(test)]
use taktvale_action::space3;
#[allow(dead_code, reason = "The shared mesh schema covers additional scenes")]
mod mesh;
mod object;
mod particles;
mod shell;
#[path = "../vector.rs"]
mod vector;
#[allow(dead_code, reason = "Other scenes use the combat impulse helpers")]
mod wind;

use anyhow::{Result, bail};
use controls::Controls;

fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match lighting::configure(&args)? {
        [op, rest @ ..] if op == "creek" => creek::run(rest),
        [op, rest @ ..] if op == "look" => look::run(rest),
        [op, rest @ ..] if op == "trees" => forest::trees::run(rest),
        [op, rest @ ..] if op == "cover" => cover::run(rest),
        [op, rest @ ..] if op == "effects" => particles::run(rest),
        [op, rest @ ..] if op == "wind" => wind::run(rest),
        _ => bail!("Expected creek, look, trees, cover, effects or wind"),
    }
}
