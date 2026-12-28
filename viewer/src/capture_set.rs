//! A bounded list of local, independent offscreen captures in one process.
use anyhow::{Context, Result, ensure};

fn split(args: &[String], check: impl Fn(&[String]) -> Result<()>) -> Result<Vec<&[String]>> {
    let jobs: Vec<_> = args.split(|s| s == "--next").collect();
    ensure!(
        (2..=16).contains(&jobs.len()),
        "Use 2 to 16 captures separated by --next"
    );
    for (i, job) in jobs.iter().enumerate() {
        ensure!(!job.is_empty(), "Empty capture {}", i + 1);
        check(job).with_context(|| format!("Invalid capture {}", i + 1))?;
    }
    Ok(jobs)
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn run(
    args: &[String],
    check: impl Fn(&[String]) -> Result<()>,
    render: impl Fn(&[String]) -> Result<serde_json::Value>,
) -> Result<serde_json::Value> {
    use serde_json::json;
    use std::time::Instant;

    let jobs = split(args, check)?;
    let opening = Instant::now();
    let device = taktvale_d3d12::stage::DeviceRequest::from(taktvale_d3d12::Options::default());
    device.with_captures(|calls| {
        let open = opening.elapsed();
        let mut captures = Vec::with_capacity(jobs.len());
        for (i, args) in jobs.into_iter().enumerate() {
            let start = Instant::now();
            let report = render(args)
                .with_context(|| format!("Capture {} failed after {i} completed", i + 1))?;
            captures.push(json!({"elapsed_us":start.elapsed().as_micros(),"report":report}));
        }
        Ok(json!({
            "version":1,"ok":true,"mode":"captures",
            "open_us":open.as_micros(),"create_us":calls.create.as_micros(),
            "attempts":calls.attempts,"captures":captures,
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_never_reparsed_as_shell_text() {
        let args = [
            "shot",
            "view A",
            "new image.png",
            "--next",
            "shot",
            "2",
            "--next.png",
        ]
        .map(String::from);
        let jobs = split(&args, |_| Ok(())).unwrap();
        assert_eq!(jobs, [&args[..3], &args[4..]]);
    }

    #[test]
    fn preflight_checks_the_whole_set_and_rejects_empty_or_excess_jobs() {
        for args in [
            "shot",
            "--next shot",
            "shot --next",
            "shot --next --next shot",
            "shot --next play",
        ] {
            let args: Vec<_> = args.split_whitespace().map(String::from).collect();
            assert!(
                split(&args, |job| {
                    ensure!(job == ["shot"], "Expected shot");
                    Ok(())
                })
                .is_err()
            );
        }
        let args: Vec<_> = (0..33)
            .map(|i| String::from(if i % 2 == 0 { "shot" } else { "--next" }))
            .collect();
        assert_eq!(split(&args[..31], |_| Ok(())).unwrap().len(), 16);
        assert!(split(&args, |_| Ok(())).is_err());
    }
}
