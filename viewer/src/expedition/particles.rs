//! Render-only sources reconstructed from logical time and accepted contacts.
mod batch;
#[cfg(not(fir_creek_standalone))]
pub mod gpu;
mod recipe;
mod source;
#[cfg(test)]
mod tests;

use crate::{capture, math::V};
use anyhow::{Result, bail, ensure};
pub(crate) use batch::Batch;
pub(crate) use recipe::{Recipe, fallback};
pub use recipe::{get, select};
use serde_json::json;
pub use source::{CONTACT_TICKS, Source, Trigger};

pub fn run(args: &[String]) -> Result<()> {
    let r = get();
    match args {
        [op] if op == "profile" => print!("{}", r.text()),
        [op] if op == "validate" => {
            println!("{}", json!({"recipe":r.summary(),"limits":batch::limits()}))
        }
        [op, name, field, value] if op == "set" => print!("{}", r.edit(name, field, value)?.text()),
        [op, file] if op == "diff" => println!("{}", r.diff(&Recipe::load(file)?)),
        [op, kind, t] if op == "sample" => {
            let t = t.parse::<u32>()?;
            let event = serde_json::from_value::<Trigger>(json!(kind))?;
            ensure!(t <= 1_000_000, "Choose a source age up to 1000000 ticks");
            let source = Source::fire(V::default(), 1., event, 1, t);
            let mut jobs = Batch::default();
            jobs.prepare(r, &[source], None);
            println!(
                "{}",
                json!({"event":event,"age_ticks":t,"recipe":r.summary(),
                "schedule":jobs.stats(),"schedule_sha256":capture::digest(&jobs.bytes)})
            );
        }
        #[cfg(not(fir_creek_standalone))]
        [op] if op == "check" => pollster::block_on(gpu::check(r))?,
        _ => bail!(
            "Expected effects profile | validate | set NAME FIELD JSON | diff OTHER | sample EVENT AGE{}",
            if cfg!(fir_creek_standalone) {
                ""
            } else {
                " | check"
            }
        ),
    }
    Ok(())
}
