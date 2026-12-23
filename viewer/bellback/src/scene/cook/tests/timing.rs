//! Compare resident bytes in one process. Keep the crossover order and
//! measure the actual pinned loader, including the file identity.
use super::*;
use std::{hint::black_box, time::Instant};

fn paired(label: &str, batch: u32, work: impl Fn(bool) -> Result<()>) -> Result<()> {
    const PAIRS: usize = 32;
    let mut samples = [Vec::with_capacity(PAIRS), Vec::with_capacity(PAIRS)];
    for is_view in [false, true] {
        for _ in 0..4 {
            work(is_view)?;
        }
    }
    for n in 0..PAIRS {
        for is_view in [n % 2 == 0, n % 2 == 1] {
            let start = Instant::now();
            for _ in 0..batch {
                work(is_view)?;
            }
            let average = start.elapsed().as_nanos() / u128::from(batch);
            samples[usize::from(is_view)].push(average);
        }
    }
    let wins = (0..PAIRS)
        .filter(|&i| samples[1][i] < samples[0][i])
        .count();
    let [json_ns, view_ns] = samples.map(|mut values| {
        values.sort_unstable();
        json!({
            "median": (values[PAIRS/2-1]+values[PAIRS/2])/2,
            "p95": values[(PAIRS*95).div_ceil(100)-1]
        })
    });
    println!(
        "{}",
        json!({
            "scope":label, "pairs":PAIRS, "batch":batch, "json_ns":json_ns, "view_ns":view_ns,
            "view_faster_pairs":wins
        })
    );
    Ok(())
}

#[test]
#[ignore = "local release timing with one test thread"]
fn compare_view_loading() -> Result<()> {
    let sample = Take::load(&Source::Sample)?;
    let trip = taktvale_expedition::cook(&sample.recording).map_err(anyhow::Error::msg)?;
    let trip_id = identity(&trip);
    for (name, text) in [
        ("dusk", DUSK),
        ("fighters", FIGHTERS),
        ("guardian", GUARDIAN),
        ("trail", TRAIL),
        ("low-tide", MILL),
    ] {
        let data = cook(text)?;
        let id = identity(&data);
        let read = |is_view| {
            if is_view {
                open(black_box(&data), black_box(&id))
            } else {
                Scene::read(black_box(text))
            }
        };
        paired(name, 128, |is_view| {
            black_box(read(is_view)?);
            Ok(())
        })?;
        if matches!(name, "dusk" | "trail") {
            paired(&format!("{name}-with-trip"), 1, |is_view| {
                let scene = read(is_view)?;
                let take =
                    Take::from_product(black_box(&trip), black_box(&trip_id), scene.expedition)?;
                Landmark::check_map(&scene.landmarks, &take.local().mission)?;
                for shot in &scene.shots {
                    black_box((shot.resolve(&take.marks), shot.view(&take.marks)));
                }
                black_box((scene, take));
                Ok(())
            })?;
        }
    }
    Ok(())
}
