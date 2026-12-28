use super::*;
use crate::wilds::SAMPLE;

fn plan() -> Plan {
    Plan::read(SAMPLE.as_bytes()).unwrap()
}

#[test]
fn the_observer_and_suite_keep_the_published_reference() -> io::Result<()> {
    let bytes = reference(plan(), 0, 0, 205)?;
    let film = Recording::read(&bytes)?;
    film.verify()?;
    assert_eq!(film.views().len(), 36);
    assert_eq!(
        film.summary()["history_sha256"],
        "5706b130e4f482bdd39a0c0b5e766db1b1b3602df882904db7f0ed867a1b969b"
    );
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        "2296e8b80c8c430f68cc9dc8f4b0fc746031edca941a336df65419693b202e73"
    );
    Ok(())
}

#[test]
fn retain_only_sampled_boundaries_and_the_exact_end() -> io::Result<()> {
    let file = reference(plan(), 0, 205, 322)?;
    let film = Recording::read(&file)?;
    let info = film.summary();
    assert_eq!(info["source"], "reference");
    assert!(info["publication"].is_null());
    assert_eq!(info["full"], 2);
    assert_eq!(film.views().len(), 21);
    for t in [205, 211, 265, 319, 322] {
        assert_eq!(film.at(t).unwrap().tick(), t);
    }
    for t in [0, 204, 206, 320, 321, 323] {
        assert!(film.at(t).is_none());
    }
    assert_eq!(file, reference(plan(), 0, 205, 322)?);
    film.verify()?;
    Ok(())
}

fn reseal(raw: &[u8]) -> Vec<u8> {
    let mut output = raw.to_vec();
    output.extend_from_slice(&Sha256::digest(raw));
    output
}

#[test]
fn reject_malformed_headers_cadence_payloads_and_trailing_records() -> io::Result<()> {
    assert!(reference(plan(), 1, 10, 10).is_err());
    assert!(reference(plan(), 1, 5, 4).is_err());
    assert!(reference(plan(), 4, 0, 1).is_err());
    assert!(reference(plan(), 1, 0, 1025).is_err());
    let mut file = reference(plan(), 2, 6, 18)?;
    let n = file.len();
    for length in [0, 3, 8, 40, n - 1] {
        assert!(Recording::read(&file[..length]).is_err());
    }
    file[n - 1] ^= 1;
    assert!(Recording::read(&file).is_err());
    let mut raw = file[..n - 32].to_vec();
    let start = 8 + u32::from_le_bytes(raw[4..8].try_into().unwrap()) as usize;
    let mut header: Header = serde_json::from_slice(&raw[8..start])?;
    let stream = &raw[start..];
    header.start -= 1;
    assert!(Recording::read(&seal(header, stream)?).is_err());
    let step = usize::from(u16::from_le_bytes(stream[..2].try_into().unwrap())) + 2;
    for cut in [
        8,
        start - 1,
        start,
        start + 1,
        start + step,
        start + step + 2,
        raw.len() - 1,
    ] {
        assert!(Recording::read(&reseal(&raw[..cut])).is_err());
    }
    for at in [0, 4, 8, start, start + 2, start + step + 2, raw.len() - 1] {
        raw[at] ^= 0x80;
        assert!(Recording::read(&reseal(&raw)).is_err());
        raw[at] ^= 0x80;
    }
    raw.push(0);
    assert!(Recording::read(&reseal(&raw)).is_err());
    Ok(())
}

#[test]
fn verify_from_the_beginning_and_report_the_first_different_boundary() -> io::Result<()> {
    let mut film = Recording::read(&reference(plan(), 1, 9, 47)?)?;
    film.verify()?;
    film.views.remove(1);
    film.views.insert(
        1,
        Recording::read(&reference(plan(), 0, 15, 17)?)?
            .views
            .remove(0),
    );
    assert!(film.verify().unwrap_err().to_string().ends_with("tick 15"));
    Ok(())
}

#[test]
fn keep_the_last_short_step_in_the_longest_stream() -> io::Result<()> {
    let mut full = plan();
    full.paths.truncate(1);
    full.ticks = 3601;
    full.herd = 1;
    full.paths[0].legs = vec![crate::wilds::Leg {
        ticks: 3601,
        step: [0, 0],
    }];
    assert!(reference(full.clone(), 0, 0, 3601).is_err());
    let file = reference(full.clone(), 0, 1, 3601)?;
    let film = Recording::read(&file)?;
    assert_eq!(film.views().len(), MAX_VIEWS);
    assert_eq!(film.summary()["full"], 61);
    film.verify()?;
    let almost = Recording::read(&reference(full, 0, 1, 3600)?)?;
    assert_eq!(almost.views().len(), MAX_VIEWS);
    assert_eq!(almost.at(3600).unwrap().tick(), 3600);
    Ok(())
}
