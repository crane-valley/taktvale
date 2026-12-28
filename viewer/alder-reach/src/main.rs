//! Alder Reach. Planning is available without a window or a graphics device.
use anyhow::Result;

#[cfg(alder_display)]
pub mod client;
#[cfg(alder_display)]
use camp::places;
#[cfg(alder_display)]
pub(crate) use client::*;

pub mod capture;
#[path = "../../src/expedition/director.rs"]
pub mod director;
#[cfg(any(test, alder_display))]
#[path = "../../src/game_text.rs"]
pub mod game_text;
#[path = "../../src/expedition/math.rs"]
#[allow(dead_code, reason = "Shared camera code also supports traversal views")]
pub mod math;
use taktvale_action::space3;
#[cfg(not(alder_display))]
#[path = "../../src/expedition/mode.rs"]
mod mode;
#[cfg(alder_display)]
mod online;
#[cfg(not(alder_display))]
#[path = "../../src/expedition/camp/places.rs"]
mod places;
#[cfg(alder_display)]
#[path = "../../src/player_services.rs"]
mod player_services;
mod project;
#[cfg(alder_display)]
#[path = "../../src/stage_startup.rs"]
mod startup;
#[path = "../../src/vector.rs"]
mod vector;
#[cfg(not(alder_display))]
mod gpu {
    pub use crate::mode::Mode;
    pub const W: u32 = 1280;
    pub const H: u32 = 720;
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() || matches!(args.as_slice(), [s] if s == "--help" || s == "help") {
        println!("{}", project::USAGE);
        return Ok(());
    }
    if let Some(report) = project::run(&args)? {
        println!("{report}");
        return Ok(());
    }
    #[cfg(alder_display)]
    return camp::run(lighting::configure(&args)?);
    #[cfg(not(alder_display))]
    anyhow::bail!("The player requires Windows x64. {}", project::USAGE)
}
