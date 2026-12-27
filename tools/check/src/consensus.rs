use super::{Result, digest, io};
use anyhow::{bail, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const PAIRS: usize = 19 * 19;
const WIDTH: usize = 3;

fn compare(rust: &[u8], checked: &[u8]) -> Result<()> {
    ensure!(
        rust.len() == PAIRS * WIDTH && checked.len() == rust.len(),
        "Missing or extra ballot outputs"
    );
    compare_pairs(rust, checked)
}

fn compare_pairs(rust: &[u8], checked: &[u8]) -> Result<()> {
    if let Some(i) = rust.iter().zip(checked).position(|(x, y)| x != y) {
        let field = ["promise", "accept", "adoption"][i % WIDTH];
        bail!(
            "Ballot pair {}, {field}: Rust {}, Rattle {}",
            i / WIDTH,
            rust[i],
            checked[i]
        );
    }
    Ok(())
}

const SIZES: usize = 528 + 255 + 256;
const TICKETS: usize = 31 * 31 * 8;

fn compare_pool(rust: &[u8], checked: &[u8]) -> Result<()> {
    ensure!(
        rust.len() == SIZES + TICKETS * WIDTH && checked.len() == rust.len(),
        "Missing or extra membership outputs"
    );
    if let Some(i) = rust[..SIZES].iter().zip(checked).position(|(x, y)| x != y) {
        bail!(
            "Membership threshold {i}: Rust {}, Rattle {}",
            rust[i],
            checked[i]
        );
    }
    compare_pairs(&rust[SIZES..], &checked[SIZES..])
}

fn pool(dir: &Path, binary: &Path) -> Result<Value> {
    let input = fs::read(dir.join("pool.in"))?;
    ensure!(
        digest(&input) == "3c2fc3a0f6a0d2168c521d0c7c12e17fe70b80f3cc8a6fd4144073c865e66bef",
        "Membership corpus changed"
    );
    let rust = fs::read(dir.join("pool.rust"))?;
    let checked = io::exchange(binary, &input, 0, SIZES + TICKETS * WIDTH)?;
    fs::write(dir.join("pool.rattle"), &checked)?;
    compare_pool(&rust, &checked)?;
    io::expect(binary, &[3, 4], 1, &[])?;
    io::expect(binary, &[3, 3, 4], 2, &[])?;
    io::expect(binary, &[4, 1, 2], 1, &[])?;
    for (id, round) in [(0, 1), (32, 1), (1, 0)] {
        let mut bad = [0; 19];
        bad[..4].copy_from_slice(&[4, id, 1, round]);
        bad[11] = 1;
        io::expect(binary, &bad, 2, &[])?;
    }
    Ok(
        json!({"thresholds":SIZES,"pairs":TICKETS,"bytes":checked.len(),
        "input_sha256":digest(&input),"rust_sha256":digest(&rust),"rattle_sha256":digest(&checked)}),
    )
}

pub fn check(dir: &Path) -> Result<Value> {
    let binary = dir.join("ballots");
    let target = dir.join("action-target");
    fs::create_dir_all(&target)?;
    let status = Command::new("cargo")
        .current_dir(dir.join("workspace/action"))
        .env("CARGO_TARGET_DIR", target)
        .env("TAKTVALE_CONSENSUS_EVIDENCE", dir)
        .args([
            "test",
            "--locked",
            "--lib",
            "frontier::world::handoff::quorum::replica::schedules::ballot_reference",
            "--",
            "--exact",
        ])
        .status()?;
    ensure!(status.success(), "Native ballot regression failed");
    let input = fs::read(dir.join("ballots.in"))?;
    ensure!(
        digest(&input) == "2663515e6a2045ea81747e6a7a4db5ae5bd3a26481fe09232a9957cdb001ba8e",
        "Ballot corpus changed"
    );
    let rust = fs::read(dir.join("ballots.rust"))?;
    let checked = io::exchange(&binary, &input, 0, PAIRS * WIDTH)?;
    fs::write(dir.join("ballots.rattle"), &checked)?;
    compare(&rust, &checked)?;
    io::expect(&binary, &[0], 0, &[])?;
    io::expect(&binary, &[1, 0, 1], 1, &[])?;
    io::expect(&binary, &[2], 2, &[])?;
    for members in [[3, 0], [0, 3], [1, 0], [0, 2]] {
        let mut invalid = [0; 19];
        invalid[0] = 1;
        invalid[1..3].copy_from_slice(&members);
        if members.contains(&3) {
            invalid[3] = 1;
            invalid[11] = 1;
        }
        io::expect(&binary, &invalid, 2, &[])?;
    }
    let membership = pool(dir, &binary)?;
    Ok(
        json!({"membership":membership,"pairs":PAIRS,"bytes":checked.len(),
        "input_sha256":digest(&input),"rust_sha256":digest(&rust),"rattle_sha256":digest(&checked)}),
    )
}

#[test]
fn checks_each_ballot_answer_and_exact_count() {
    let input = [0; PAIRS * WIDTH];
    compare(&input, &input).unwrap();
    assert!(compare(&input[1..], &input[1..]).is_err());
    assert!(compare(&input, &input[1..]).is_err());
    assert!(compare(&input[1..], &input).is_err());
    let mut other = input;
    other[17] = 1;
    assert!(
        compare(&input, &other)
            .unwrap_err()
            .to_string()
            .contains("pair 5, adoption")
    );
}

#[test]
fn membership_reports_missing_votes_and_the_first_divergent_field() {
    let expected = vec![0; SIZES + TICKETS * WIDTH];
    compare_pool(&expected, &expected).unwrap();
    assert!(compare_pool(&expected[1..], &expected).is_err());
    assert!(compare_pool(&expected, &expected[1..]).is_err());
    let mut actual = expected.clone();
    actual[SIZES + 1] = 1;
    assert!(
        compare_pool(&expected, &actual)
            .unwrap_err()
            .to_string()
            .contains("pair 0, accept")
    );
    actual[SIZES - 2] = 1;
    assert!(
        compare_pool(&expected, &actual)
            .unwrap_err()
            .to_string()
            .contains("threshold")
    );
}
