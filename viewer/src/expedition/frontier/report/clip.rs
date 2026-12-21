use super::*;

pub(super) fn recipes(dir: &Path) -> Result<()> {
    write(
        &dir.join("effects.json"),
        crate::particles::get().text().as_bytes(),
    )?;
    if let Some(asset) = crate::cover::boulder::get() {
        write(&dir.join("boulder.obj"), &asset.bytes)?;
    }
    write(
        &dir.join("cover.json"),
        crate::cover::get().text().as_bytes(),
    )?;
    write(
        &dir.join("trees.json"),
        crate::forest::trees::get().text().as_bytes(),
    )?;
    let air = serde_json::to_string_pretty(&lighting::get().wind)? + "\n";
    write(&dir.join("wind.json"), air.as_bytes())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    version: u8,
    slot: usize,
    start: u32,
    count: u32,
    step: u32,
    shot: Shot,
}
fn range(start: u32, count: u32, step: u32, end: u32) -> Result<()> {
    ensure!((1..=360).contains(&count), "Choose 1 through 360 frames");
    ensure!(
        (1..=6).contains(&step),
        "Choose a stride of 1 through 6 ticks"
    );
    ensure!(
        start <= end && (count - 1) * step <= end - start,
        "Clip runs past the recording"
    );
    Ok(())
}
fn plan(tape: &Save, slot: usize, n: [&str; 3], camera: &str) -> Result<Track> {
    let [start, count, step] = n;
    let (start, count, step) = (start.parse()?, count.parse()?, step.parse()?);
    range(start, count, step, tape.tick)?;
    let mut trip = Trip::new(&tape.mission, slot)?;
    trip.record = Some(tape);
    trip.seek(start)?;
    let anchor = |kind| {
        format!(
            "site-{}",
            tape.mission
                .land
                .sites
                .iter()
                .find(|s| s.kind == kind)
                .unwrap()
                .id
        )
    };
    let fixed = |name: &str, anchor: String, eye: [f32; 3], target: [f32; 3], fov_y: f32| Shot {
        name: name.into(),
        eye: Point {
            anchor: anchor.clone(),
            offset: eye,
        },
        target: Point {
            anchor,
            offset: target,
        },
        roll: 0.,
        fov_y,
    };
    let shot = match camera {
        "player" => trip.overview("player"),
        "hearth" => fixed(
            camera,
            anchor(Kind::Hearth),
            [-1.92, 1.27, 3.79],
            [0., 1.17, 0.],
            42.,
        ),
        "forge" => fixed(
            camera,
            anchor(Kind::Forge),
            [2.47, 1.87, 4.14],
            [0., 1.64, -1.2],
            42.,
        ),
        "contact" => fixed(
            camera,
            "crown".into(),
            [-4.81, 1.18, 6.12],
            [-0.16, -0.41, 0.24],
            46.,
        ),
        "duel" => fixed(
            camera,
            anchor(Kind::Den),
            [-10.9, 4.38, 9.08],
            [0., 1.73, 0.],
            49.,
        ),
        file => {
            let raw = bounded(Path::new(file), PLAN_BYTES)?;
            let value: Value = serde_json::from_slice(&raw)?;
            ensure!(
                value["eye"].is_object() && value["target"].is_object(),
                "Expected named camera fields"
            );
            serde_json::from_slice(&raw)?
        }
    };
    Ok(Track {
        version: 1,
        slot,
        start,
        count,
        step,
        shot,
    })
}
impl Track {
    fn walk(
        &self,
        record: &Save,
        mut see: impl FnMut(&Trip<'_>, Lens, Value) -> Result<()>,
    ) -> Result<()> {
        ensure!(self.version == 1, "Expected clip version 1");
        range(self.start, self.count, self.step, record.tick)?;
        let mut cue = Cue {
            boundary: self.start,
            shot: self.shot.clone(),
        };
        Story {
            version: 1,
            height: 720,
            hud: false,
            guides: false,
            views: vec![cue.clone()],
        }
        .check()?;
        let mut trip = Trip::new(&record.mission, self.slot)?;
        trip.pilot = Pilot::Replay;
        trip.record = Some(record);
        for i in 0..self.count {
            cue.boundary = self.start + i * self.step;
            trip.seek(cue.boundary)?;
            let lens = trip.resolve(&cue.shot)?;
            see(&trip, lens, describe(&trip, &cue, lens))?;
        }
        Ok(())
    }
}
fn frame(i: usize) -> String {
    format!("frame-{i:04}.png")
}

pub(super) fn shoot(
    tape: &Save,
    slot: usize,
    n: [&str; 3],
    camera: &str,
    dir: &Path,
) -> Result<()> {
    ensure!(!dir.try_exists()?, "Use a new clip directory");
    let track = plan(tape, slot, n, camera)?;
    let mut proof = Vec::new();
    track.walk(tape, |_, _, row| {
        proof.push(row);
        Ok(())
    })?;
    let gpu = pollster::block_on(Gpu::new(None, &land::horizon()))?;
    fs::create_dir(dir)?;
    recipes(dir)?;
    write(&dir.join("save.json"), &serde_json::to_vec(tape)?)?;
    write(
        &dir.join("shot.json"),
        &serde_json::to_vec_pretty(&track.shot)?,
    )?;
    let mut frames = vec![];
    let rate = 60 / track.step;
    let mut report = format!(
        "# Expedition clip\n\n{} frames at {rate} fps, starting at boundary {}.\n\n[Camera](shot.json) · [Particle settings](effects.json) · [Wind](wind.json) · [Ground cover](cover.json) · [Trees](trees.json) · [Recording](save.json)\n",
        track.count, track.start
    );
    track.walk(tape,|trip,lens,row|{
        let i=frames.len();
        ensure!(proof[i]==row,"Replay changed at frame {i}");
        let pixels=trip.frame(lens,false,false,|f|gpu.pixels(f))?;
        let file=frame(i);
        capture::png(&dir.join(&file),&pixels)?;
        let stats=gpu.page_stats();
        frames.push(json!({"evidence":row,"pixels":capture::digest(&pixels),"particles":stats["particles"]}));
        if i==0||i==proof.len()/2||i+1==proof.len(){
            report.push_str(&format!("\n## Boundary {}\n\n![Frame {i}]({file})\n",trip.at()));
        }
        Ok(())
    })?;
    let mut look = lighting::get().record();
    look["hud"] = json!(false);
    let manifest = json!({"track":track,"frames":frames,"fps":rate,"look":look,
        "adapter":gpu.info.name,"shader":capture::digest(gpu::SOURCE.as_bytes()),"models":crate::rig::identity()});
    write(&dir.join("REPORT.md"), report.as_bytes())?;
    write(&dir.join("clip.json"), &serde_json::to_vec(&manifest)?)?;
    println!(
        "{}",
        json!({"frames":frames.len(),"fps":rate,"start":track.start,"camera":track.shot.name,"recipe":look["effects"]})
    );
    Ok(())
}

pub(super) fn verify_recipes(dir: &Path, manifest: &Value) -> Result<()> {
    let recipe = crate::particles::Recipe::read(&bounded(&dir.join("effects.json"), 65536)?)?;
    let wind = crate::wind::Weather::read(
        dir.join("wind.json")
            .to_str()
            .context("Invalid clip path")?,
    )?;
    ensure!(
        manifest["look"]["effects"] == recipe.summary()
            && serde_json::from_value::<crate::wind::Weather>(manifest["look"]["wind"].clone())?
                == wind,
        "Changed effects or wind recipe"
    );
    let asset = dir.join("boulder.obj");
    if !manifest["look"]["boulder"].is_null() || asset.try_exists()? {
        let model =
            crate::cover::boulder::Boulder::read(bounded(&asset, crate::cover::boulder::MAX)?)?;
        ensure!(
            manifest["look"]["boulder"] == model.record(),
            "Changed boulder asset"
        );
    }
    crate::forest::trees::verify(dir, &manifest["look"])?;
    crate::cover::verify(dir, &manifest["look"])
}

pub(super) fn check(dir: &Path) -> Result<()> {
    let record = verified(&dir.join("save.json"))?.save();
    let manifest: Value = serde_json::from_slice(&bounded(&dir.join("clip.json"), 2 << 20)?)?;
    let track: Track = serde_json::from_value(manifest["track"].clone())?;
    range(track.start, track.count, track.step, record.tick)?;
    let shot: Shot = serde_json::from_slice(&bounded(&dir.join("shot.json"), PLAN_BYTES)?)?;
    ensure!(
        track.shot == shot && manifest["fps"] == 60 / track.step,
        "Camera or cadence changed"
    );
    verify_recipes(dir, &manifest)?;
    let frames = manifest["frames"]
        .as_array()
        .context("Missing clip frames")?;
    ensure!(
        frames.len() == track.count as usize,
        "Wrong number of frames"
    );
    let mut i = 0;
    track.walk(&record, |_, _, row| {
        let mut given = frames[i]["evidence"].clone();
        ensure!(
            capture::close(&given["lens"], &row["lens"]),
            "Changed lens at frame {i}"
        );
        given["lens"] = row["lens"].clone();
        ensure!(row == given, "Changed replay at frame {i}");
        capture::read_pixels(&dir.join(frame(i)), &frames[i]["pixels"], [gpu::W, gpu::H])?;
        i += 1;
        Ok(())
    })?;
    println!(
        "{}",
        json!({"verified":i,"fps":60/track.step,"start":track.start})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bound_clips_and_require_a_reachable_camera() -> Result<()> {
        for (s, n, d, end) in [
            (0, 0, 1, 2),
            (1, 361, 1, 400),
            (0, 2, 0, 1),
            (1, 2, 2, 2),
            (u32::MAX, 2, 1, u32::MAX),
        ] {
            assert!(range(s, n, d, end).is_err());
        }
        let tape = play(&mission(&[])?)?.save();
        let a = plan(&tape, 0, ["963", "2", "1"], "contact")?;
        let mut rows = Vec::new();
        a.walk(&tape, |_, _, row| {
            rows.push(row);
            Ok(())
        })?;
        assert_ne!(rows[0]["hp"], rows[1]["hp"]);
        let b = plan(&tape, 0, ["964", "1", "1"], "contact")?;
        b.walk(&tape, |_, _, row| {
            assert_eq!(row, rows[1]);
            Ok(())
        })?;
        let early = plan(&tape, 0, ["0", "1", "1"], "contact")?;
        assert!(early.walk(&tape, |_, _, _| Ok(())).is_err());
        Ok(())
    }
}
