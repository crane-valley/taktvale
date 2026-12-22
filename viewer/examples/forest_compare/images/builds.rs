//! Compare two builds against one spatial reference captured by the base build.
use super::*;

fn build_setup(record: &ReportRenderer) -> Result<ReportRenderer> {
    let mut setup = record.clone();
    let shader = &mut setup.renderer;
    if let Some(artifact) = shader.pointer("/compiler/artifact") {
        // A new DXIL blob changes the artifact digest even with the same DXC.
        // Keep the algorithm, SDK, compiler binaries and all other evidence fixed.
        ensure!(
            shader["implementation"] == "taktvale-d3d12"
                && shader["compiler"]["name"] == "offline-dxc"
                && shader["compiler"]["output"] == "DXIL"
                && artifact["algorithm"] == "BLAKE3-256"
                && artifact["digest"]
                    .as_str()
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())),
            "Invalid native shader artifact"
        );
        shader["compiler"]["artifact"]["digest"] = Value::Null;
    }
    Ok(setup)
}

fn conditions(a: &Capture, b: &Capture, reference: &Capture) -> Result<(Value, u32)> {
    let plan = stability_conditions(Subject::Renderer, a, reference)?;
    ensure!(
        a.size == b.size && a.plan == b.plan && a.frames.len() == b.frames.len(),
        "Build clips must share dimensions, schedule and frame count"
    );
    ensure!(
        a.scene_sha256 == b.scene_sha256
            && a.look == b.look
            && build_setup(&a.renderer)? == build_setup(&b.renderer)?,
        "Build clips require identical scene, look and renderer evidence"
    );
    Subject::Renderer.directories(&a.directory_sha256, &b.directory_sha256)?;
    let changed =
        |x: &Value, y: &Value| -> Result<bool> { Ok(!digest(x)?.eq_ignore_ascii_case(digest(y)?)) };
    ensure!(
        changed(&a.binary, &b.binary)? || changed(&a.shader, &b.shader)?,
        "Expected a different executable or shader"
    );
    matched_frames(a, b)?;
    matched_frames(b, reference)?;
    Ok(plan)
}

fn identity(clip: &Capture) -> Result<Value> {
    let mut hashes = String::with_capacity(clip.frames.len() * 64);
    for frame in &clip.frames {
        hashes.push_str(&digest(&frame.pixels)?.to_ascii_lowercase());
    }
    Ok(json!({"binary":clip.binary,"shader":clip.shader,
        "renderer":clip.renderer.renderer,
        "frame_hashes_sha256":sha256(hashes.as_bytes())}))
}

fn delta(a: &Value, b: &Value) -> Value {
    let change = |path: &str| {
        let number = |v: &Value| v.pointer(path)?.as_f64();
        Some(number(b)? - number(a)?)
    };
    json!({
        "mean_same_frame_luma_error":change("/same_frame_luma_error/mean"),
        "mean_signed_error_first_difference":change("/signed_error_first_difference/mean"),
        "mean_signed_error_second_difference":change("/signed_error_second_difference/mean"),
        "reference_edges":{
            "subject_to_reference_gradient_ratio":change("/reference_edges/subject_to_reference_gradient_ratio"),
            "retained_fraction":change("/reference_edges/retained_fraction"),
            "weak_fraction":change("/reference_edges/weak_fraction")
        }
    })
}

pub(crate) fn build_stability(
    base: &Path,
    other: &Path,
    reference: &Path,
    roi: Option<&std::ffi::OsStr>,
) -> Result<Value> {
    let base = directory(base)?;
    let other = directory(other)?;
    let reference = directory(reference)?;
    let a = load(&base).context("Base capture")?;
    let b = load(&other).context("Other capture")?;
    let r = load(&reference).context("Spatial reference")?;
    let (temporal, stride) = conditions(&a, &b, &r)?;
    let roi = Roi::parse(roi, a.size)?;
    let mut left = Metrics::new(roi);
    let mut right = Metrics::new(roi);
    for ((af, bf), rf) in a.frames.iter().zip(&b.frames).zip(&r.frames) {
        let target = luminance(&read_frame(&reference, rf, r.size)?, r.size[0], roi, 2);
        for (dir, frame, metrics) in [(&base, af, &mut left), (&other, bf, &mut right)] {
            let image = luminance(&read_frame(dir, frame, a.size)?, a.size[0], roi, 1);
            metrics.frame(&image, &target);
        }
    }
    let left = left.report();
    let right = right.report();
    let mut comparison = stability_report(&a, &r, roi, temporal, stride);
    comparison["comparison"] = json!("build-stability");
    comparison["provenance"] =
        json!({"base":identity(&a)?,"other":identity(&b)?,"reference":identity(&r)?});
    comparison["metrics"] =
        json!({"base":left,"other":right,"other_minus_base":delta(&left,&right)});
    Ok(comparison)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images::tests::clip;
    fn inputs() -> (Capture, Capture, Capture) {
        let a = clip([1280, 720], "a");
        let mut b = clip([1280, 720], "a");
        b.binary = json!("9".repeat(64));
        (a, b, clip([2560, 1440], "a"))
    }

    #[test]
    fn only_the_second_build_can_change() {
        let (a, mut b, mut r) = inputs();
        conditions(&a, &b, &r).unwrap();
        b.binary = json!("D".repeat(64));
        assert!(conditions(&a, &b, &r).is_err());
        b.shader = json!("e".repeat(64));
        conditions(&a, &b, &r).unwrap();
        assert!(stability_conditions(Subject::Renderer, &b, &r).is_err());
        r.shader = b.shader.clone();
        assert!(conditions(&a, &b, &r).is_err());
    }

    #[test]
    fn control_changes_invalidate_a_build_comparison() {
        let invalid = |change: fn(&mut Capture)| {
            let (a, mut b, r) = inputs();
            change(&mut b);
            assert!(conditions(&a, &b, &r).is_err());
        };
        invalid(|b| b.scene_sha256 = json!("0".repeat(64)));
        invalid(|b| b.directory_sha256 = json!("b".repeat(64)));
        invalid(|b| b.look["cover_shader"] = json!("3".repeat(64)));
        invalid(|b| b.renderer.renderer["adapter"]["device"] = json!(4));
        invalid(|b| b.renderer.renderer["temporal"] = json!("wind-v1"));
        invalid(|b| b.frames[1].lens["fov"] = json!(75));
        invalid(|b| b.frames[1].tick += 1);
        invalid(|b| {
            b.frames.pop();
        });
        invalid(|b| b.size = [1920, 1080]);
    }

    #[test]
    fn dxil_may_change_but_the_toolchain_must_match() {
        let (mut a, mut b, mut r) = inputs();
        for clip in [&mut a, &mut b, &mut r] {
            clip.renderer.renderer["compiler"]["artifact"] =
                json!({"algorithm":"BLAKE3-256","digest":"a".repeat(64)});
        }
        let key = "/compiler/artifact/digest";
        *b.renderer.renderer.pointer_mut(key).unwrap() = json!("0".repeat(64));
        conditions(&a, &b, &r).unwrap();
        let mut bad = |change: fn(&mut Value)| {
            let saved = b.renderer.renderer.clone();
            change(&mut b.renderer.renderer["compiler"]);
            assert!(conditions(&a, &b, &r).is_err());
            b.renderer.renderer = saved;
        };
        bad(|compiler| compiler["artifact"]["algorithm"] = json!("SHA-256"));
        bad(|compiler| compiler["artifact"]["digest"] = json!("bad"));
        bad(|compiler| compiler["toolchain"] = json!({"sdk_version":"changed"}));
        bad(|compiler| compiler["artifact"] = Value::Null);
        *r.renderer.renderer.pointer_mut(key).unwrap() = json!("0".repeat(64));
        assert!(conditions(&a, &b, &r).is_err());
    }

    #[test]
    fn history_requires_two_identical_modes_and_a_spatial_reference() {
        let (mut a, mut b, mut r) = inputs();
        for clip in [&mut a, &mut b] {
            clip.renderer.renderer["temporal"] = json!("wind-v1");
        }
        let (mode, stride) = conditions(&a, &b, &r).unwrap();
        assert_eq!(mode, "wind-v1");
        assert_eq!(stride, 1);
        r.renderer.renderer["temporal"] = mode;
        assert!(conditions(&a, &b, &r).is_err());
    }

    #[test]
    fn frame_identity_depends_on_sequence_and_not_hex_case() -> Result<()> {
        let (mut a, _, _) = inputs();
        a.frames[0].pixels = json!("a".repeat(64));
        let first = identity(&a)?;
        a.frames[0].pixels = json!("A".repeat(64));
        assert_eq!(identity(&a)?, first);
        a.frames.reverse();
        assert_ne!(identity(&a)?, first);
        Ok(())
    }

    #[test]
    fn metrics_without_observations_have_no_delta() {
        let a = json!({"signed_error_second_difference":null,"same_frame_luma_error":{"mean":0.5},
            "reference_edges":{"retained_fraction":null,"weak_fraction":0.125}});
        let b = json!({"signed_error_second_difference":null,"same_frame_luma_error":{"mean":0.25},
            "reference_edges":{"retained_fraction":null,"weak_fraction":0.375}});
        let change = delta(&a, &b);
        assert_eq!(change["mean_same_frame_luma_error"], -0.25);
        assert_eq!(change["reference_edges"]["weak_fraction"], 0.25);
        assert!(change["mean_signed_error_second_difference"].is_null());
        assert!(change["reference_edges"]["retained_fraction"].is_null());
    }
}
