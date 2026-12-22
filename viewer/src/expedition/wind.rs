//! One quantized wind field serves CPU posing and GPU vegetation in a rendered scene.
use crate::math::V;
#[cfg(any(test, not(fir_creek_standalone)))]
use crate::math::{X, Y};
use anyhow::{Result, bail, ensure};
#[cfg(not(fir_creek_standalone))]
use std::fs::File;

mod field;
pub use field::*;
#[cfg(not(fir_creek_standalone))]
pub mod gpu;
#[cfg(not(fir_creek_standalone))]
mod lab;
#[cfg(test)]
mod tests;

pub fn run(args: &[String]) -> Result<()> {
    let weather = crate::lighting::get().wind;
    match args {
        [op] if op == "profile" => println!("{}", serde_json::to_string_pretty(&weather)?),
        [op, t, x, y, z] if op == "probe" => {
            let tick = t.parse::<u32>()?;
            let at = V(x.parse()?, y.parse()?, z.parse()?);
            ensure!(
                tick <= 36_000_000 && at.array().into_iter().all(|v| v.abs() <= 1_000_000.),
                "Wind probe out of range"
            );
            let mut grid = Volume::default();
            grid.refresh_tick(weather, tick, at, &[]);
            let [x, y, z, ripple] = grid.sample(at);
            println!(
                "{}",
                serde_json::json!({"wind":weather,"tick":grid.tick(),"velocity_mps":[x,y,z],"ripple":ripple})
            );
        }
        [op, t, x, y, z] if op == "world-probe" => {
            let tick = t.parse::<u64>()?;
            let point = [x.parse()?, y.parse()?, z.parse()?];
            let focus = WorldFocus::new(point)?;
            let mut grid = Volume::default();
            grid.refresh_world(weather, tick, focus, &[]);
            let [x, y, z, ripple] = grid.sample(focus.offset());
            println!(
                "{}",
                serde_json::json!({
                    "version":1, "tick":tick.to_string(), "position_units":point,
                    "offset_m":focus.offset().array(), "volume":grid.record(),
                    "wind":weather,"velocity_mps":[x,y,z],"ripple":ripple,
                })
            );
        }
        #[cfg(not(fir_creek_standalone))]
        [op] if op == "check" => pollster::block_on(gpu::check(weather))?,
        #[cfg(not(fir_creek_standalone))]
        [op, dir] if op == "study" => lab::study(std::path::Path::new(dir), 0)?,
        #[cfg(not(fir_creek_standalone))]
        [op, n, dir] if op == "frames" => lab::study(std::path::Path::new(dir), {
            let samples = n.parse::<u32>()?;
            ensure!((1..=360).contains(&samples), "Choose 1 to 360 frames");
            samples
        })?,
        _ => {
            bail!(
                "Expected wind profile | probe TICK X Y Z | world-probe TICK X_UNITS Y_UNITS Z_UNITS{}",
                if cfg!(fir_creek_standalone) {
                    ""
                } else {
                    " | check | study DIR | frames COUNT DIR"
                }
            )
        }
    }
    Ok(())
}
