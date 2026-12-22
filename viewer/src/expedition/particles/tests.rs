use super::batch::{JOBS, SLOTS, STRIDE, Span};
use super::*;
use crate::math::{X, Y};
#[test]
fn recipe_round_trip_and_one_line_tuning() -> Result<()> {
    let r = Recipe::read(recipe::SAMPLE)?;
    assert_eq!(
        r.text().trim_end(),
        std::str::from_utf8(recipe::SAMPLE)?.trim_end()
    );
    let changed = r.edit("cinders", "rate_hz", "18")?;
    let a = r.text();
    let b = changed.text();
    assert_eq!(a.lines().count(), b.lines().count());
    assert_eq!(a.lines().zip(b.lines()).filter(|(x, y)| x != y).count(), 1);
    assert_eq!(
        r.diff(&changed),
        json!({"changes":[{"emitter":"cinders","field":"rate_hz","before":27,"after":18}]})
    );
    assert_eq!(r, changed.edit("cinders", "rate_hz", "27")?);
    assert_eq!(Recipe::read(a.as_bytes())?, r);
    Ok(())
}

#[test]
fn invalid_effects_are_reported_before_gpu_work() -> Result<()> {
    let r = Recipe::read(recipe::SAMPLE)?;
    for (name, field, value) in [
        ("cinders", "rate_hz", "257"),
        ("smoke", "colours", r##"["#011000","blue"]"##),
        ("impact", "lifetime_ticks", "[1,36]"),
        ("impact", "rate_hz", "1"),
        ("hearth", "drag_per_s", "-1"),
        ("hearth", "size_m", "[0,32]"),
        ("smoke", "speed_mps", "[2,1]"),
        ("flash", "burst", "129"),
        ("hearth", "shape", r#""candle""#),
        ("none", "burst", "1"),
        ("impact", "unknown", "1"),
    ] {
        assert!(r.edit(name, field, value).is_err(), "{name} {field}");
    }
    for bad in [
        r.text().replace("flash", "cinders"),
        r.text().replace("flash", "../absolute"),
        r.text().replace("rate_hz", "rate_hz_typo"),
        r.text().replace("\"version\": 1", "\"version\": 3"),
    ] {
        assert!(Recipe::read(bad.as_bytes()).is_err());
    }
    assert!(Recipe::read(&[b' '; 65537]).is_err());
    assert!(Recipe::read(b"[1,42,{}]").is_err());
    let one = r.edit("smoke", "wind", "0.1")?;
    assert_eq!(r.diff(&one)["changes"][0]["after"], json!(0.1));
    Ok(())
}

#[test]
fn rate_lifetime_and_burst_have_exact_tick_boundaries() -> Result<()> {
    let r = Recipe::read(recipe::SAMPLE)?;
    let mut e = r.emitters["hearth"].clone();
    e.lifetime_ticks = [7; 2];
    e.burst = 9;
    for rate in [0, 1, 7, 59, 60, 106, 201, 256] {
        e.rate_hz = rate;
        let mut born = 0;
        for t in 0..120u32 {
            let n = Span::new(&e, t);
            let expected: u32 = (0..2 * rate)
                .filter(|j| {
                    let b = j * 60 / rate;
                    b <= t && t - b < 7
                })
                .count() as u32;
            assert_eq!(n.flow, expected);
            assert_eq!(n.burst, if t < 7 { 9 } else { 0 });
            let end = n.first + n.flow;
            assert!(end >= born);
            born = end;
        }
        assert_eq!(born, 2 * rate);
    }
    Ok(())
}

#[test]
fn bounded_replication_uses_stable_emitter_keys_and_event_sources() -> Result<()> {
    let r = Recipe::read(recipe::SAMPLE)?;
    let mut b = Batch::default();
    let fire = Source::fire(X, 1., Trigger::Hearth, 7, 120);
    let hit = Source::fire(Y, 1., Trigger::Shell, 61, 2);
    b.prepare(&r, &[fire, hit], None);
    let rows = b.bytes.clone();
    assert_eq!(rows.len(), 6 * STRIDE);
    b.prepare(&r, &[fire; 128], None);
    assert!(b.jobs() <= JOBS as u32 && b.slots == SLOTS);
    assert!(b.stats()["omitted"].as_u64().unwrap() > 0);
    b.prepare(&r, &[fire, hit], None);
    assert_eq!(b.bytes, rows);
    let revised = r.edit("cinders", "gain", "0.1")?;
    b.prepare(&revised, &[fire, hit], None);
    assert_eq!(
        rows.as_chunks::<STRIDE>()
            .0
            .iter()
            .zip(b.bytes.as_chunks::<STRIDE>().0)
            .filter(|(a, b)| a != b)
            .count(),
        1
    );
    let mut m = crate::mesh::Mesh::default();
    m.sources.push(hit);
    m.offset_actors(X);
    assert_eq!(m.sources[0].at, Y + X);
    b.prepare(&Recipe::load("off")?, &m.sources, None);
    assert_eq!(b.stats()["slots"], 0);
    Ok(())
}
