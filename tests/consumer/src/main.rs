#[cfg(all(windows, target_arch = "x86_64"))]
mod desktop;
mod figures;
#[cfg(all(windows, target_arch = "x86_64"))]
mod frames;
mod glb;
#[cfg(all(windows, target_arch = "x86_64"))]
mod layout;
mod models;
#[cfg(all(windows, target_arch = "x86_64"))]
mod reference;
#[cfg(all(windows, target_arch = "x86_64"))]
mod render;
mod replay;

use anyhow::{Result, bail, ensure};
use std::{env, fs, io::Write};
#[cfg(all(windows, target_arch = "x86_64"))]
use taktvale_client::{gpu, kit};
use taktvale_history::History;
use taktvale_localization::{Argument, parse};
use taktvale_view::{
    math::V,
    mesh::{GLOW, Mesh},
};
use taktvale_windows::player::{
    Inactive, Language,
    pad::{Button, State},
};

type Run = History<u8, bool, bool>;

fn advance(run: &mut Run, inputs: &[bool]) -> Result<Vec<u32>> {
    let ticket = run.append(inputs)?;
    let (mut score, pending) = run.request(ticket)?;
    let trace = pending
        .iter()
        .map(|&pressed| {
            score += u8::from(pressed);
            (score, pressed)
        })
        .collect();
    run.commit(ticket, trace)?;
    let events = run.confirm(run.cursor())?;
    assert!(run.confirm(run.cursor())?.is_empty());
    Ok(events
        .into_iter()
        .filter_map(|(tick, hit)| hit.then_some(tick))
        .collect())
}

fn actor(score: u8) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.block(
        V(f32::from(score) - 1., 1., 0.),
        V(1., 2., 1.),
        0xff8020,
        GLOW,
    );
    mesh
}

fn restore(bytes: &[u8]) -> Result<Run> {
    let [1, tick @ .., score] = bytes else {
        bail!("invalid checkpoint")
    };
    let cursor = u32::from_le_bytes(
        tick.try_into()
            .map_err(|_| anyhow::anyhow!("invalid checkpoint"))?,
    );
    ensure!(u32::from(*score) <= cursor, "impossible score");
    Ok(Run::new(cursor, *score))
}

fn main() -> Result<std::process::ExitCode> {
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("check")) {
        return Ok(taktvale_replay::run_cli::<replay::Buttons>());
    }
    let x = State::xinput(0x1000, [0; 2], [0; 4]);
    let report = [1, 128, 128, 128, 128, 0x28, 0, 0, 0, 0];
    let dual = State::dualsense(&report).unwrap();
    assert!(State::dualsense(&report[..9]).is_none());
    assert_eq!(
        Button::ALL.map(|b| x.held(b)),
        Button::ALL.map(|b| dual.held(b))
    );
    assert_eq!([x.left, x.right], [dual.left, dual.right]);
    let idle = State::default().held(Button::South);
    let inputs = [x.held(Button::South), idle, dual.held(Button::South), idle];
    assert_eq!(inputs, [true, false, true, false]);
    assert!(!Inactive::Pause.activity(false, true, false, None).simulate);

    let mut reference = Run::new(0, 0);
    assert_eq!(advance(&mut reference, &inputs)?, [0, 2]);
    assert_eq!((reference.cursor(), reference.state()), (4, 2));
    let locale = Language::from_tag("en").unwrap();
    let text = parse(
        "{n, ordinal, one {#st} two {#nd} few {#rd} other {#th}}",
        Some(locale.tag()),
        false,
    )
    .map_err(anyhow::Error::msg)?
    .preview(
        locale.tag(),
        &[("n", Argument::Ordinal(reference.state().into()))].into(),
    )
    .map_err(anyhow::Error::msg)?;
    assert_eq!(text.text, "2nd");
    let mesh = actor(reference.state());
    assert!(!mesh.data.is_empty() && mesh.data != actor(0).data);

    match env::args().nth(1).as_deref() {
        Some("replay") => replay::check(inputs)?,
        Some("inspect") => models::inspect()?,
        Some("models") => models::check()?,
        Some("save") => {
            let mut run = Run::new(0, 0);
            assert_eq!(advance(&mut run, &inputs[..2])?, [0]);
            let mut save = fs::File::create_new("checkpoint.bin")?;
            save.write_all(&[1])?;
            save.write_all(&run.cursor().to_le_bytes())?;
            save.write_all(&[run.state()])?;
            println!("saved {} {}", run.cursor(), run.state());
        }
        Some("resume") => {
            let bytes = fs::read("checkpoint.bin")?;
            let mut run = restore(&bytes)?;
            assert_eq!((run.cursor(), run.state()), (2, 1));
            assert_eq!(advance(&mut run, &inputs[2..])?, [2]);
            assert_eq!(run.cursor(), reference.cursor());
            assert_eq!(run.state(), reference.state());
            println!("resumed {} {}", run.cursor(), run.state());
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        Some("frames") => frames::check(
            None,
            env::args_os().nth(2).as_deref().map(std::path::Path::new),
        )?,
        #[cfg(all(windows, target_arch = "x86_64"))]
        Some("gallery") => {
            let path = env::args_os()
                .nth(2)
                .ok_or_else(|| anyhow::anyhow!("expected a new directory"))?;
            frames::check(Some(std::path::Path::new(&path)), None)?;
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        Some("warp") => desktop::warp(&mesh)?,
        #[cfg(all(windows, target_arch = "x86_64"))]
        Some("window") => desktop::window(&mesh)?,
        #[cfg(all(windows, target_arch = "x86_64"))]
        Some("sound") => desktop::sound()?,
        _ => {
            bail!(
                "expected check, replay, inspect, models, save, resume, frames, gallery, warp, window or sound"
            )
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}
