use anyhow::Result;

#[cfg(alder_display)]
pub mod client;
#[cfg(alder_display)]
use camp::places;
#[cfg(alder_display)]
pub(crate) use client::*;

pub mod capture;
pub mod director;
#[cfg(any(test, alder_display))]
pub mod game_text;
#[cfg(alder_display)]
mod online;
#[cfg(not(alder_display))]
#[path = "client/camp/places.rs"]
mod places;
mod project;
use taktvale_view::math;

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
    return {
        let (look, command) = look::Look::parse(&args, project::USAGE)?;
        camp::run(look, command)
    };
    #[cfg(not(alder_display))]
    anyhow::bail!("The player requires Windows x64. {}", project::USAGE)
}
