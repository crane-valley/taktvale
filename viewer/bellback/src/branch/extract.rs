//! Recover one seat's actual commands before changing any of them.
use super::*;

fn plan(
    take: &Take,
    seat: usize,
    event: Event,
    shift: i32,
    ticks: u32,
) -> Result<(Value, Vec<u8>)> {
    ensure!(
        seat < 4 && (1..=3600).contains(&ticks) && shift.unsigned_abs() <= 3600,
        "Expected seat 0 to 3, an offset within one minute and 1 to 3600 inputs"
    );
    let mut script = Script {
        version: 1,
        seat,
        from: Anchor { event, shift },
        steps: Vec::new(),
        finish: Finish::Party,
    };
    let (anchor, start) = script.resolve(take)?;
    let end = start.checked_add(ticks).context("Invalid end")?;
    ensure!(
        end <= take.local().tick && take.marks.visible(start) && take.marks.visible(end - 1),
        "Requested inputs are outside this recorded stage"
    );
    for i in start..end {
        let input = take.local().at(i).map_err(anyhow::Error::msg)?[seat];
        if let Some(step) = script.steps.last_mut()
            && step.input == input
        {
            step.ticks += 1;
        } else {
            ensure!(
                script.steps.len() < 128,
                "More than 128 different runs. Choose a shorter span"
            );
            script.steps.push(Step { ticks: 1, input });
        }
    }
    let mut data = serde_json::to_vec_pretty(&script)?;
    data.push(b'\n');
    let actual = Orders::read(take, seat, &data)?;
    for t in start..end {
        ensure!(
            actual.input(t) == Some(take.local().at(t).map_err(anyhow::Error::msg)?[seat]),
            "Extracted input mismatch at {t}"
        );
    }
    let mut result = json!({"version":1,"source":take.local().source,"trace":take.local().trace,
        "seat":seat,"event":event,"anchor":anchor,"from":start,"until_exclusive":end,
        "steps":script.steps.len(),"plan_sha256":digest(&data)});
    take.describe_boundary(&mut result, anchor);
    crate::take::describe_world(&mut result, &take.recording);
    Ok((result, data))
}

pub fn extract(
    take: &Take,
    seat: usize,
    event: Event,
    shift: i32,
    ticks: u32,
    out: &Path,
) -> Result<Value> {
    let (report, data) = plan(take, seat, event, shift, ticks)?;
    write(&mut File::create_new(out)?, &data)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    #[test]
    fn recover_the_original_pickup_from_the_verifiable_inputs() -> Result<()> {
        let take = Take::expedition(&Source::Sample)?;
        let (report, bytes) = plan(&take, 0, Event::Gather, -1, 25)?;
        assert_eq!(report["from"], 136);
        assert_eq!(report["until_exclusive"], 161);
        assert_eq!(report["steps"], 3);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes)?,
            serde_json::from_slice::<Value>(include_bytes!("../../examples/gather.json"))?
        );
        let (out, _) = simulate(&take, Script::read(&bytes, true)?)?;
        assert_eq!(out["end"]["trace"], take.local().trace);
        assert!(plan(&take, 3, Event::End, -1, 1).is_ok());
        assert!(plan(&take, 3, Event::End, 0, 1).is_err());
        Ok(())
    }

    #[test]
    fn reject_missing_events_out_of_stage_rows_and_invalid_ranges() -> Result<()> {
        let take = Take::load(&Source::Sample)?;
        assert!(plan(&take, 3, Event::Hurt, -66, 73).is_ok());
        for (seat, event, shift, ticks) in [
            (4, Event::Entry, 0, 1),
            (0, Event::Entry, -1, 1),
            (0, Event::Gather, 0, 1),
            (0, Event::Last, 0, 2),
            (0, Event::Hurt, 0, 0),
            (0, Event::Hurt, 0, 3601),
            (0, Event::Hurt, i32::MIN, 1),
        ] {
            assert!(plan(&take, seat, event, shift, ticks).is_err());
        }
        Ok(())
    }
}
