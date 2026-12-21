//! Reuse the recorded plan, including the traveler, rather than resolving new cameras.
use super::*;
use crate::gpu;
pub(crate) struct Original {
    manifest: Value,
    files: Vec<String>,
    size: [u32; 2],
    name: &'static str,
}
impl Original {
    pub(crate) fn clip(manifest: Value, files: Vec<String>) -> Self {
        Self {
            manifest,
            files,
            size: [gpu::W, gpu::H],
            name: "clip.json",
        }
    }
    pub(crate) fn report(
        from: &Path,
        manifest: Value,
        size: [u32; 2],
        files: Vec<String>,
    ) -> Result<Self> {
        for (i, name) in files.iter().enumerate() {
            capture::read_pixels(&from.join(name), &manifest["frames"][i]["pixels"], size)?;
        }
        Ok(Self {
            manifest,
            files,
            size,
            name: "manifest.json",
        })
    }
    fn measure(self, source: &Path, out: &Path, before: Bundle) -> Result<()> {
        let raw = files::read(&out.join(self.name), 2 << 20)?;
        let rendered: Value = serde_json::from_slice(&raw)?;
        let after = Bundle::open(out)?;
        let key = if self.manifest.get("lighting").is_some() {
            "lighting"
        } else {
            "look"
        };
        before.check(&self.manifest[key])?;
        after.check(&rendered[key])?;
        for name in ["track", "story", "album", "slot", "world", "run"] {
            ensure!(
                self.manifest[name] == rendered[name],
                "Changed {name} during retake"
            );
        }
        ensure!(
            rendered["frames"]
                .as_array()
                .is_some_and(|v| v.len() == self.files.len()),
            "Changed frame count"
        );
        let mut frames = vec![];
        let mut changed = 0;
        for (i, name) in self.files.iter().enumerate() {
            let earlier = &self.manifest["frames"][i];
            let later = &rendered["frames"][i];
            if let Some(evidence) = earlier.get("evidence") {
                let mut same = evidence.clone();
                let lens = &later["evidence"]["lens"];
                ensure!(capture::close(&same["lens"], lens), "Moved camera {name}");
                same["lens"] = lens.clone();
                ensure!(same == later["evidence"], "Changed replay for {name}");
            } else {
                ensure!(
                    earlier["state"] == later["state"]
                        && earlier["tick"] == later["tick"]
                        && capture::close(&earlier["lens"], &later["lens"]),
                    "Moved camera or changed world for {name}"
                );
            }
            let a = capture::read_pixels(&source.join(name), &earlier["pixels"], self.size)?;
            let b = capture::read_pixels(&out.join(name), &later["pixels"], self.size)?;
            let (_, mean, over) = capture::errors(&a, &b, true);
            if a != b {
                changed += 1;
            }
            frames.push(
                json!({"file":name,"before":earlier["pixels"],"after":later["pixels"],
                "mean_absolute_rgb":mean,"fraction_over_24":over}),
            );
        }
        let delta = before.diff(&after)?;
        let mut report = json!({"version":1,"size":self.size,"changes":delta["changes"],
            "changed_frames":changed,"frames":frames});
        for name in ["adapter", "binary", "shader", "models"] {
            if self.manifest.get(name).is_some() || rendered.get(name).is_some() {
                report["environment"][name] =
                    json!({"before":self.manifest[name],"after":rendered[name]});
            }
        }
        File::create_new(out.join("retake.json"))?.write_all(pretty(&report).as_bytes())?;
        Ok(())
    }
}
pub(super) fn run(source: &Path, out: &Path) -> Result<()> {
    ensure!(!out.try_exists()?, "Use a new retake directory");
    let before = Bundle::open(source)?;
    let has = |name: &str| source.join(name).try_exists();
    let original = match (
        has("clip.json")?,
        has("manifest.json")?,
        has("story.json")?,
        has("album.json")?,
    ) {
        (true, false, false, false) => crate::frontier::retake(source, out, true)?,
        (false, true, true, false) => crate::frontier::retake(source, out, false)?,
        (false, true, false, true) => crate::wilds::retake(source, out)?,
        _ => bail!("Choose one recorded expedition clip, report or wildlife album"),
    };
    original.measure(source, out, before)
}
