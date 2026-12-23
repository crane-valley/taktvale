//! Compare actual offscreen pixels in three processes, without changing
//! the installed player's pipeline library or any machine settings.
#[cfg(all(windows, target_arch = "x86_64"))]
#[allow(dead_code)]
#[path = "../../src/expedition/capture/shared.rs"]
mod pixels;

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() {
    eprintln!("Pipeline replay requires Windows x64 and D3D12.");
    std::process::exit(2)
}
#[cfg(all(windows, target_arch = "x86_64"))]
fn main() -> anyhow::Result<std::process::ExitCode> {
    check::run()
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod check {
    use super::pixels;
    use anyhow::{Context, Result, ensure};
    use serde_json::{Value, json};
    use std::{
        env, fs,
        io::Write,
        path::{Path, PathBuf},
        process::{Command, ExitCode},
        thread,
        time::Duration,
    };

    const SIZE: [u32; 2] = [1280, 720];
    const COUNT: usize = 3;
    const USAGE: &str = "Use pipeline_replay PLAYER PACK NEW_FOLDER full|lean standard|split|history|history-split THREAD_LIMIT";

    struct Case {
        player: PathBuf,
        pack: PathBuf,
        root: PathBuf,
        full: bool,
        history: bool,
        split: bool,
        threads: usize,
    }
    impl Case {
        fn parse(args: &[String]) -> Result<Self> {
            let [player, pack, root, quality, mode, threads] = args else {
                anyhow::bail!(USAGE)
            };
            let threads = threads.parse::<usize>()?;
            ensure!(
                (1..=6).contains(&threads)
                    && matches!(quality.as_str(), "full" | "lean")
                    && matches!(
                        mode.as_str(),
                        "standard" | "split" | "history" | "history-split"
                    ),
                USAGE
            );
            let player = std::path::absolute(player)?;
            let pack = std::path::absolute(pack)?;
            ensure!(
                player.is_file() && pack.is_file(),
                "Expected a trusted player and a local forest pack"
            );
            Ok(Self {
                player,
                pack,
                root: std::path::absolute(root)?,
                full: quality == "full",
                history: mode.starts_with("history"),
                split: mode.ends_with("split"),
                threads,
            })
        }
        fn states(&self) -> usize {
            (if self.full { 22 } else { 20 }) + usize::from(self.split) + usize::from(self.history)
        }
        fn shoot(&self, stage: &str) -> Result<Run> {
            let dir = self.root.join(stage);
            let mut player = Command::new(&self.player);
            let assets = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
            player
                .env("LOCALAPPDATA", self.root.join("private"))
                .env("TAKTVALE_PIPELINE_THREADS", self.threads.to_string())
                .env_remove("TAKTVALE_PIPELINE_CACHE");
            if stage == "disabled" {
                player.env("TAKTVALE_PIPELINE_CACHE", "off");
            }
            let out = player
                .args([
                    "--quality",
                    if self.full { "full" } else { "lean" },
                    "--effects",
                ])
                .arg(assets.join("effects/fir-creek.json"))
                .args(["creek", "--backend", "native", "--scene"])
                .arg(assets.join("scenes/fir-creek.json"))
                .args([
                    "--size",
                    "hd",
                    "--temporal",
                    if self.history { "wind" } else { "off" },
                    "--particle-blend",
                    if self.split { "split" } else { "standard" },
                    "clip",
                ])
                .arg(&self.pack)
                .args(["crossing", "146", "3", "1"])
                .arg(&dir)
                .output()?;
            save(&self.root.join(format!("{stage}.log")), &out.stdout)?;
            if !out.stderr.is_empty() {
                save(&self.root.join(format!("{stage}.err")), &out.stderr)?;
            }
            ensure!(
                out.status.success(),
                "{stage} failed. {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let observed: Value = serde_json::from_slice(&out.stdout)?;
            let cache = observed["last_frame"]["pipeline_cache"].clone();
            let manifest: Value = serde_json::from_slice(&fs::read(dir.join("creek.json"))?)?;
            let adapter = &manifest["renderer"]["adapter"];
            ensure!(
                adapter["backend"] == "D3D12"
                    && adapter["validation"] == "Off"
                    && manifest["size"] == json!(SIZE)
                    && manifest["frames"]
                        .as_array()
                        .is_some_and(|v| v.len() == COUNT),
                "Expected three hardware D3D12 captures without validation"
            );
            ensure!(
                manifest["look"]["quality"] == if self.full { "full" } else { "lean" }
                    && manifest["renderer"].get("particle_blend")
                        == self.split.then(|| json!("split-4x-v1")).as_ref()
                    && manifest["renderer"].get("temporal")
                        == self.history.then(|| json!("wind-v1")).as_ref(),
                "Unexpected capture mode"
            );
            validate(&cache, stage, self.states(), self.threads)?;
            Ok(Run {
                dir,
                manifest,
                cache,
            })
        }
    }
    fn validate(cache: &Value, stage: &str, states: usize, cap: usize) -> Result<()> {
        let threads = cache["threads"].as_u64().context("Missing worker count")? as usize;
        ensure!(
            cache["source"] == stage
                && cache["pipelines"] == states
                && cache["hits"] == if stage == "hit" { states } else { 0 }
                && (1..=cap).contains(&threads)
                && (stage == "miss" || threads == 1),
            "Unexpected cache state for {stage}. {cache}"
        );
        Ok(())
    }

    struct Run {
        dir: PathBuf,
        manifest: Value,
        cache: Value,
    }
    impl Run {
        fn frame(&self, i: usize) -> Result<Vec<u8>> {
            let item = &self.manifest["frames"][i];
            let file = format!("frame-{i:04}.png");
            ensure!(
                item["file"] == file && item["camera"] == "crossing" && item["tick"] == 146 + i,
                "Unexpected frame schedule"
            );
            pixels::read_pixels(&self.dir.join(file), &item["pixels"], SIZE)
        }
    }
    fn save(path: &Path, bytes: &[u8]) -> Result<()> {
        let mut file = fs::File::create_new(path)?;
        file.write_all(bytes)?;
        Ok(())
    }

    fn compare(a: &[u8], b: &[u8]) -> Value {
        let mut different = 0;
        let mut peak = 0;
        for (x, y) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            if x != y {
                different += 1;
                for i in 0..4 {
                    peak = peak.max(x[i].abs_diff(y[i]));
                }
            }
        }
        json!({"different_pixels":different,"max_channel_delta":peak})
    }

    fn identity(manifest: &Value) -> Result<Value> {
        let mut record = manifest.clone();
        for frame in record["frames"].as_array_mut().context("Missing frames")? {
            ensure!(frame["pixels"].is_string(), "Missing pixel digest");
            frame["pixels"] = Value::Null;
        }
        Ok(record)
    }

    pub(super) fn run() -> Result<ExitCode> {
        let case = Case::parse(&env::args().skip(1).collect::<Vec<_>>())?;
        fs::create_dir(&case.root).context("Choose a new output folder")?;
        fs::create_dir(case.root.join("private"))?;
        let off = case.shoot("disabled")?;
        thread::sleep(Duration::from_millis(1100));
        let cold = case.shoot("miss")?;
        thread::sleep(Duration::from_millis(1100));
        let warm = case.shoot("hit")?;
        let key = identity(&off.manifest)?;
        ensure!(
            key == identity(&cold.manifest)? && key == identity(&warm.manifest)?,
            "Capture inputs, renderer or camera changed"
        );
        let mut identical = true;
        let mut frames = Vec::with_capacity(COUNT);
        for i in 0..COUNT {
            let a = off.frame(i)?;
            let b = cold.frame(i)?;
            let c = warm.frame(i)?;
            identical &= a == b && a == c;
            frames.push(json!({"tick":key["frames"][i]["tick"],
            "miss_vs_disabled":compare(&a,&b),"hit_vs_disabled":compare(&a,&c),"hit_vs_miss":compare(&b,&c)}));
        }
        let report = json!({"version":1,"identical":identical,"size":SIZE,
        "renderer":key["renderer"], "quality":key["look"]["quality"],
        "directory_sha256":key["directory_sha256"],"scene_sha256":key["scene_sha256"],
        "binary":key["binary"],"thread_limit":case.threads,
        "disabled":off.cache,"miss":cold.cache,"hit":warm.cache,"frames":frames});
        save(
            &case.root.join("report.json"),
            &serde_json::to_vec_pretty(&report)?,
        )?;
        println!("{report}");
        Ok(if identical {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_fallback_or_partial_load_is_not_a_hit() {
            let mut cache = json!({"source":"hit","threads":1,"hits":21,"pipelines":22});
            assert!(validate(&cache, "hit", 22, 2).is_err());
            cache["hits"] = json!(22);
            validate(&cache, "hit", 22, 2).unwrap();
            assert!(validate(&cache, "hit", 23, 2).is_err());
            assert!(validate(&cache, "miss", 22, 2).is_err());
            cache = json!({"source":"miss","threads":2,"hits":0,"pipelines":22});
            validate(&cache, "miss", 22, 2).unwrap();
            assert!(validate(&cache, "miss", 22, 1).is_err());
            cache["source"] = json!("unsupported");
            assert!(validate(&cache, "miss", 22, 2).is_err());
        }
        #[test]
        fn compare_does_not_ignore_a_one_code_value_change() {
            let mut a = [255u8; 12];
            let b = a;
            a[2] = 254;
            a[1] = 254;
            assert_eq!(
                compare(&a, &b),
                json!({"different_pixels":1,"max_channel_delta":1})
            );
            a[10] = 5;
            assert_eq!(
                compare(&a, &b),
                json!({"different_pixels":2,"max_channel_delta":250})
            );
        }
        #[test]
        fn match_everything_except_the_pixels_before_comparing() {
            let mut first = json!({"frames":[{"tick":146,"pixels":"a"}]});
            let id = identity(&first).unwrap();
            first["frames"][0]["pixels"] = json!("b");
            assert_eq!(id, identity(&first).unwrap());
            first["frames"][0]["tick"] = json!(147);
            assert_ne!(id, identity(&first).unwrap());
        }
    }
}
