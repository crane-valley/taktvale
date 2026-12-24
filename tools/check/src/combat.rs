use super::{Result, digest, io};
use anyhow::{Context, bail, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const WIDTH: usize = 20;

fn compare(input: &[u8], rust: &[u8], checked: &[u8]) -> Result<(usize, usize)> {
    ensure!(rust.len() == checked.len(), "Combat output length differs");
    let mut remaining = input;
    let mut cases = 0;
    let mut frames = 0;
    while let Some((&ticks, rest)) = remaining.split_first() {
        if ticks == 0 {
            ensure!(
                rest.is_empty() && cases > 0 && frames * WIDTH == rust.len(),
                "Invalid combat batch length"
            );
            return Ok((cases, frames));
        }
        let n = usize::from(ticks);
        ensure!(n <= 64 && rest.len() >= 4 + n * 2, "Invalid combat request");
        let (case, tail) = rest.split_at(4 + n * 2);
        for tick in 0..n {
            let at = frames * WIDTH;
            let actual = rust.get(at..at + WIDTH).context("Missing combat frame")?;
            let expected = &checked[at..at + WIDTH];
            if let Some(lane) = actual.iter().zip(expected).position(|(a, b)| a != b) {
                bail!(
                    "Combat case {cases}, tick {tick}, lane {lane}: Rust {actual:?}, Rattle {expected:?}, header and requests {case:?}"
                );
            }
            frames += 1;
        }
        cases += 1;
        remaining = tail;
    }
    bail!("Missing combat terminator")
}

pub fn check(dir: &Path) -> Result<Value> {
    let binary = dir.join("duel");
    let target = dir.join("action-target");
    fs::create_dir(&target)?;
    let status = Command::new("cargo")
        .current_dir(dir.join("workspace/action"))
        .env("CARGO_TARGET_DIR", target)
        .env("TAKTVALE_COMBAT_EVIDENCE", dir)
        .args([
            "test",
            "--locked",
            "--lib",
            "tests::combat::reference",
            "--",
            "--exact",
        ])
        .status()?;
    let input = fs::read(dir.join("combat.in"))?;
    let rust = fs::read(dir.join("rust.out"))?;
    let checked = io::exchange(&binary, &input, 0, rust.len())?;
    fs::write(dir.join("rattle.out"), &checked)?;
    let (cases, frames) = compare(&input, &rust, &checked)?;
    ensure!(status.success(), "Native combat regression failed");
    ensure!((cases, frames) == (7848, 102544), "Combat coverage changed");
    io::expect(&binary, &[0], 0, &[])?;
    io::expect(&binary, &[1, 1, 2, 3, 4, 0], 1, &[])?;
    for input in [
        &[65, 1, 2, 3, 4][..],
        &[1, 0, 2, 3, 4],
        &[1, 9, 2, 3, 4],
        &[1, 1, 0, 3, 4],
        &[1, 1, 2, 3, 4, 3, 0],
    ] {
        io::expect(&binary, input, 2, &[])?;
    }
    Ok(json!({"cases":cases,"ticks":frames,"bytes":checked.len(),
        "input_sha256":digest(&input),"rust_sha256":digest(&rust),"rattle_sha256":digest(&checked)}))
}

#[test]
fn rejects_missing_extra_or_wrong_frames() {
    let input = [1, 1, 3, 3, 3, 1, 1, 0];
    let row = [0; WIDTH];
    assert_eq!(compare(&input, &row, &row).unwrap(), (1, 1));
    assert!(compare(&input, &row, &[]).is_err());
    assert!(compare(&input, &[], &[]).is_err());
    assert!(compare(&input[..7], &row, &row).is_err());
    assert!(compare(&input, &[0; 40], &[0; 40]).is_err());
    let mut other = row;
    other[13] = 1;
    let err = compare(&input, &row, &other).unwrap_err();
    assert!(err.to_string().contains("case 0, tick 0, lane 13"));
}
