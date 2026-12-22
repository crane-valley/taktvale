//! Hold the renderer fixed when measuring a different cooked pack.
use crate::{digest, scenario::ReportRenderer};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Subject {
    Renderer,
    Pack,
}

pub(crate) struct Inputs<'a> {
    pub directory: &'a Value,
    pub binary: &'a Value,
    pub shader: &'a Value,
    pub look: &'a Value,
    pub renderer: &'a ReportRenderer,
}

impl Subject {
    pub fn directories(self, a: &Value, b: &Value) -> Result<()> {
        let same = digest(a)?.eq_ignore_ascii_case(digest(b)?);
        match self {
            Self::Renderer => ensure!(same, "Pack directories differ"),
            Self::Pack => ensure!(
                !same,
                "A pack comparison needs two different pack directories"
            ),
        }
        Ok(())
    }

    pub fn check(self, a: Inputs<'_>, b: Inputs<'_>) -> Result<()> {
        self.directories(a.directory, b.directory)?;
        if self == Self::Pack {
            ensure!(
                a.binary == b.binary && a.shader == b.shader && a.look == b.look,
                "Pack comparisons require the same binary, shaders and look settings"
            );
            for item in [a.binary, a.shader, &a.look["cover_shader"]] {
                digest(item)?;
            }
            ensure!(
                a.renderer == b.renderer && a.renderer.identifies_build(),
                "Pack comparisons require matching renderer and compiler details"
            );
        }
        Ok(())
    }

    pub fn label(self, kind: &str, a: &Value, b: &Value, result: &mut Value) {
        if self == Self::Pack {
            result["comparison"] = json!(format!("pack-{kind}"));
            result["conditions"]
                .as_object_mut()
                .unwrap()
                .remove("directory_sha256");
            result["provenance"]["base"]["directory_sha256"] = a.clone();
            result["provenance"]["other"]["directory_sha256"] = b.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence() -> Value {
        json!({
            "directory": "a".repeat(64), "binary": "b".repeat(64), "shader": "c".repeat(64),
            "look": {"cover_shader": "d".repeat(64), "wind":"gale"},
            "adapter": "Device",
            "renderer": {
                "implementation": "taktvale-d3d12",
                "adapter": {"name":"Device", "backend":"D3D12", "vendor":1,"device":2},
                "compiler": {"name":"offline-dxc", "output":"DXIL"},
                "scene_msaa":4,
            }
        })
    }

    fn check(subject: Subject, a: &Value, b: &Value) -> Result<()> {
        fn read<'a>(v: &'a Value, renderer: &'a ReportRenderer) -> Inputs<'a> {
            Inputs {
                directory: &v["directory"],
                binary: &v["binary"],
                shader: &v["shader"],
                look: &v["look"],
                renderer,
            }
        }
        let ra = serde_json::from_value(a.clone())?;
        let rb = serde_json::from_value(b.clone())?;
        subject.check(read(a, &ra), read(b, &rb))
    }

    #[test]
    fn each_mode_changes_only_its_subject() {
        let a = evidence();
        let mut b = a.clone();
        b["directory"] = json!("A".repeat(64));
        check(Subject::Renderer, &a, &b).unwrap();
        assert!(check(Subject::Pack, &a, &b).is_err());
        b["directory"] = json!("e".repeat(64));
        check(Subject::Pack, &a, &b).unwrap();
        assert!(check(Subject::Renderer, &a, &b).is_err());
        for path in [
            "/binary",
            "/shader",
            "/look/cover_shader",
            "/look/wind",
            "/renderer/implementation",
            "/renderer/adapter/name",
            "/renderer/adapter/backend",
            "/renderer/compiler/name",
            "/renderer/scene_msaa",
            "/adapter",
        ] {
            let mut variant = b.clone();
            *variant.pointer_mut(path).unwrap() = json!("f".repeat(64));
            assert!(check(Subject::Pack, &a, &variant).is_err(), "{path}");
        }
    }

    #[test]
    fn two_missing_identities_cannot_prove_the_same_setup() {
        for path in [
            "/binary",
            "/shader",
            "/look/cover_shader",
            "/renderer",
            "/renderer/adapter/backend",
            "/renderer/adapter/vendor",
            "/renderer/compiler/name",
            "/renderer/compiler/output",
        ] {
            let mut a = evidence();
            *a.pointer_mut(path).unwrap() = Value::Null;
            let mut b = a.clone();
            b["directory"] = json!("e".repeat(64));
            assert!(check(Subject::Pack, &a, &b).is_err(), "{path}");
        }
    }

    #[test]
    fn separate_identities_replace_the_common_directory_in_pack_reports() {
        let a = json!("a".repeat(64));
        let b = json!("b".repeat(64));
        for kind in ["images", "timing", "stability"] {
            let mut report = json!({
                "conditions": {"directory_sha256":a,"size":[1,1]},
                "comparison":kind, "provenance":{"base":{"key":1},"other":{"key":2}}
            });
            let original = report.clone();
            Subject::Renderer.label(kind, &a, &a, &mut report);
            assert_eq!(report, original);
            Subject::Pack.label(kind, &a, &b, &mut report);
            assert_eq!(report["comparison"], format!("pack-{kind}"));
            assert_eq!(report["conditions"], json!({"size":[1,1]}));
            assert_eq!(
                report["provenance"]["base"],
                json!({"directory_sha256":a,"key":1})
            );
            assert_eq!(
                report["provenance"]["other"],
                json!({"directory_sha256":b,"key":2})
            );
        }
    }
}
