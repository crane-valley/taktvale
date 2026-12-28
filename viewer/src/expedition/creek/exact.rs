//! A split retake cannot change the blending used to record its reference.
use anyhow::{Result, ensure};
use serde_json::Value;

pub(crate) fn require_split(renderer: &Value) -> Result<()> {
    ensure!(
        renderer["implementation"] == "taktvale-d3d12"
            && renderer["adapter"]["backend"] == "D3D12"
            && renderer["scene_msaa"] == 4
            && renderer["particle_blend"] == "split-4x-v1",
        "Exact checks need native 4x split blending. Recapture both sides with creek --exact"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_checks_require_explicit_native_split_evidence() {
        let renderer = json!({
            "implementation":"taktvale-d3d12",
            "adapter":{"backend":"D3D12"},
            "scene_msaa":4,
            "particle_blend":"split-4x-v1",
        });
        require_split(&renderer).unwrap();
        for (field, wrong) in [
            ("/implementation", json!("wgpu")),
            ("/adapter/backend", json!("Vulkan")),
            ("/scene_msaa", json!(1)),
            ("/particle_blend", json!("split-4x-v2")),
            ("/particle_blend", Value::Null),
        ] {
            let mut item = renderer.clone();
            *item.pointer_mut(field).unwrap() = wrong;
            assert!(require_split(&item).is_err(), "{field}");
        }
        let mut standard = renderer;
        standard.as_object_mut().unwrap().remove("particle_blend");
        assert!(require_split(&standard).is_err());
        assert!(require_split(&Value::Null).is_err());
    }
}
