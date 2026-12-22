use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
const STABILITY_TEMPORAL_MODE: &str = "wind-v1";

#[derive(Clone, Deserialize, PartialEq)]
pub(super) struct ReportRenderer {
    #[serde(default)]
    pub(super) renderer: Value,
    adapter: Value,
    #[serde(default)]
    backend: Value,
    #[serde(default)]
    driver: Value,
    #[serde(default)]
    driver_info: Value,
}

struct Checked<'a> {
    name: &'a str,
    vendor: Option<u64>,
    device: Option<u64>,
    backend: Option<&'a str>,
    driver: Option<&'a str>,
    driver_info: Option<&'a str>,
    implementation: Option<&'a str>,
    target: &'a Value,
    scene_msaa: &'a Value,
    active_flags: &'a Value,
}

pub(super) struct Pair {
    pub conditions: Value,
    pub base: Value,
    pub other: Value,
}

impl ReportRenderer {
    pub(super) fn identifies_build(&self) -> bool {
        let compiler = &self.renderer["compiler"];
        let adapter = &self.renderer["adapter"];
        [
            &self.renderer["implementation"],
            &compiler["name"],
            &compiler["output"],
            &adapter["backend"],
            &adapter["name"],
        ]
        .into_iter()
        .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
            && adapter["vendor"].is_u64()
            && adapter["device"].is_u64()
    }

    fn check(&self, size: [u32; 2]) -> Result<Checked<'_>> {
        let renderer = &self.renderer;
        let reported = !renderer.is_null();
        let target = &renderer["target"];
        let scene_msaa = &renderer["scene_msaa"];
        if reported {
            ensure!(
                renderer.is_object() && target["kind"] == "offscreen",
                "Expected an offscreen renderer target"
            );
            let format = target["format"]
                .as_str()
                .context("Missing renderer target format")?;
            let srgb = match format {
                "Rgba8UnormSrgb" | "Bgra8UnormSrgb" => true,
                "Rgba8Unorm" | "Bgra8Unorm" => false,
                _ => anyhow::bail!("Unsupported renderer target format: {format}"),
            };
            ensure!(
                target["srgb"].as_bool() == Some(srgb) && target["sample_count"] == 1,
                "Inconsistent renderer target sRGB or sample count"
            );
            ensure!(
                scene_msaa
                    .as_u64()
                    .is_some_and(|n| matches!(n, 1 | 2 | 4 | 8 | 16)),
                "Missing or invalid scene MSAA"
            );
            if !target["size"].is_null() {
                ensure!(
                    target["size"] == json!(size),
                    "Renderer target size contradicts effective capture size"
                );
            }
            ensure!(
                renderer["compiler"].is_null() || renderer["compiler"].is_object(),
                "Expected compiler provenance as an object"
            );
        }
        let nested = &renderer["adapter"];
        ensure!(
            nested.is_null() || nested.is_object(),
            "Invalid renderer adapter record"
        );
        let adapter = &self.adapter;
        let legacy_name = if adapter.is_object() {
            &adapter["name"]
        } else {
            adapter
        };
        let name = compatible(string(legacy_name)?, string(&nested["name"])?, "name")?
            .context("Missing adapter name")?;
        let vendor = compatible(
            number(&adapter["vendor"])?,
            number(&nested["vendor"])?,
            "vendor",
        )?;
        let device = compatible(
            number(&adapter["device"])?,
            number(&nested["device"])?,
            "device",
        )?;
        let backend = compatible(
            compatible(
                backend(&self.backend)?,
                backend(&adapter["backend"])?,
                "backend",
            )?,
            compatible(
                backend(&renderer["backend"])?,
                backend(&nested["backend"])?,
                "backend",
            )?,
            "backend",
        )?;
        let driver = compatible(
            compatible(string(&self.driver)?, string(&adapter["driver"])?, "driver")?,
            string(&nested["driver"])?,
            "driver",
        )?;
        let driver_info = compatible(
            compatible(
                string(&self.driver_info)?,
                string(&adapter["driver_info"])?,
                "driver_info",
            )?,
            string(&nested["driver_info"])?,
            "driver_info",
        )?;
        let implementation = string(&renderer["implementation"])?;
        ensure!(
            !reported || implementation.is_some() && backend.is_some(),
            "Missing renderer implementation or selected backend"
        );
        Ok(Checked {
            name,
            vendor,
            device,
            backend,
            driver,
            driver_info,
            implementation,
            target,
            scene_msaa,
            active_flags: &renderer["instance_flags"],
        })
    }

    fn provenance(&self, checked: &Checked<'_>) -> Value {
        json!({
            "adapter":self.adapter,
            "adapter_name":checked.name,"adapter_vendor":checked.vendor,"adapter_device":checked.device,
            "backend":checked.backend, "driver":checked.driver,"driver_info":checked.driver_info,
            "renderer":self.renderer,"compiler":self.renderer["compiler"],
        })
    }
}

pub(super) fn compare(
    base: &ReportRenderer,
    other: &ReportRenderer,
    size: [u32; 2],
    timing: bool,
) -> Result<Pair> {
    let a = base.check(size).context("Base renderer metadata")?;
    let b = other.check(size).context("Other renderer metadata")?;
    ensure!(
        base.renderer.get("temporal") == other.renderer.get("temporal"),
        "Temporal rendering modes differ"
    );
    if let Some(mode) = base.renderer.get("temporal") {
        ensure!(
            mode == STABILITY_TEMPORAL_MODE
                && a.implementation == Some("taktvale-d3d12")
                && b.implementation == a.implementation,
            "Invalid temporal renderer"
        );
    }
    let recorded_both = !a.target.is_null() && !b.target.is_null();
    if recorded_both {
        for key in ["kind", "format", "srgb", "sample_count"] {
            ensure!(
                a.target[key] == b.target[key],
                "Renderer target {key} differs"
            );
        }
        ensure!(a.scene_msaa == b.scene_msaa, "Renderer scene MSAA differs");
    }
    let model_differs =
        a.name != b.name || different(a.vendor, b.vendor) || different(a.device, b.device);
    let pci_known =
        a.vendor.is_some() && b.vendor.is_some() && a.device.is_some() && b.device.is_some();
    let backend_known = a.backend.is_some() && b.backend.is_some();
    let same_backend = backend_known && a.backend == b.backend;
    let same_implementation = a.implementation == b.implementation;
    if timing {
        ensure!(
            !model_differs && pci_known && backend_known,
            "GPU adapter identity differs or is incomplete"
        );
        if same_backend && same_implementation {
            ensure!(
                !different(a.driver, b.driver) && !different(a.driver_info, b.driver_info),
                "GPU driver differs for the same backend and implementation"
            );
        }
        if same_implementation && !a.active_flags.is_null() && !b.active_flags.is_null() {
            ensure!(
                a.active_flags == b.active_flags,
                "Renderer instance flags differ"
            );
        }
    }
    let driver_evidence = match (a.driver, a.driver_info, b.driver, b.driver_info) {
        (None, None, _, _) | (_, _, None, None) => "unavailable",
        _ if !backend_known => "backend_identity_unavailable",
        _ if !same_backend => "driver_identity_not_verified_across_backends",
        _ if a.driver == b.driver && a.driver_info == b.driver_info => "matched_reported_fields",
        _ if different(a.driver, b.driver) || different(a.driver_info, b.driver_info) => {
            "different_reported_fields"
        }
        _ => "fields_incomplete",
    };
    Ok(Pair {
        conditions: json!({
            "render_configuration":if recorded_both {"matched"} else {"metadata_unavailable_on_at_least_one_side"},
            "target_format":if recorded_both {&a.target["format"]} else {&Value::Null},
            "target_srgb":if recorded_both {&a.target["srgb"]} else {&Value::Null},
            "temporal":base.renderer["temporal"],
            "scene_msaa":if recorded_both {a.scene_msaa} else {&Value::Null},
            "adapter_model":if model_differs {"different"} else if pci_known {"matched_name_and_pci_ids"} else {"matched_name_only"},
            "driver_fields":driver_evidence,
        }),
        base: base.provenance(&a),
        other: other.provenance(&b),
    })
}

pub(super) fn stability(
    subject: &ReportRenderer,
    reference: &ReportRenderer,
    a_size: [u32; 2],
    b_size: [u32; 2],
) -> Result<Value> {
    let a = subject.check(a_size).context("Subject renderer metadata")?;
    let b = reference
        .check(b_size)
        .context("Reference renderer metadata")?;
    ensure!(
        subject.identifies_build() && reference.identifies_build(),
        "Stability requires renderer, adapter and compiler identities"
    );
    ensure!(
        a.target["srgb"] == true && b.target["srgb"] == true,
        "Stability requires sRGB render targets"
    );
    ensure!(
        reference.renderer.get("temporal").is_none(),
        "Reference must have no temporal mode"
    );
    let temporal = subject.renderer.get("temporal");
    if let Some(mode) = temporal {
        ensure!(
            mode == STABILITY_TEMPORAL_MODE && a.implementation == Some("taktvale-d3d12"),
            "Unsupported subject temporal mode"
        );
    }
    let normalize = |renderer: &Value| -> Result<Value> {
        let mut renderer = renderer.clone();
        let fields = renderer
            .as_object_mut()
            .context("Missing renderer record")?;
        fields.remove("temporal");
        let target = fields
            .get_mut("target")
            .and_then(Value::as_object_mut)
            .context("Missing renderer target")?;
        if let Some(size) = target.get_mut("size") {
            ensure!(!size.is_null(), "Invalid explicit renderer target size");
            // check() has already compared this size with its own clip.
            *size = json!("validated_capture_size");
        }
        Ok(renderer)
    };
    ensure!(
        subject.adapter == reference.adapter
            && subject.backend == reference.backend
            && subject.driver == reference.driver
            && subject.driver_info == reference.driver_info
            && normalize(&subject.renderer)? == normalize(&reference.renderer)?,
        "Renderer, target, compiler or adapter evidence differs"
    );
    Ok(temporal.cloned().unwrap_or(Value::Null))
}

fn compatible<T: PartialEq>(a: Option<T>, b: Option<T>, key: &str) -> Result<Option<T>> {
    ensure!(
        !different(a.as_ref(), b.as_ref()),
        "Adapter {key} contradicts renderer metadata"
    );
    Ok(a.or(b))
}

fn different<T: PartialEq>(a: Option<T>, b: Option<T>) -> bool {
    a.zip(b).is_some_and(|(a, b)| a != b)
}

fn number(value: &Value) -> Result<Option<u64>> {
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(
        value
            .as_u64()
            .filter(|&n| n <= u64::from(u32::MAX))
            .context("Invalid adapter identifier")?,
    ))
}

fn string(value: &Value) -> Result<Option<&str>> {
    if value.is_null() {
        return Ok(None);
    }
    let value = value
        .as_str()
        .context("Invalid renderer text field")?
        .trim();
    Ok((!value.is_empty()).then_some(value))
}

fn backend(value: &Value) -> Result<Option<&str>> {
    Ok(string(value)?.map(|name| match name {
        "Dx12" | "D3D12" => "D3D12",
        _ => name,
    }))
}

#[cfg(test)]
mod stability_tests {
    use super::*;

    fn render(size: [u32; 2]) -> Value {
        json!({
            "adapter":"device",
            "renderer":{
                "implementation":"taktvale-d3d12","compiler":{"name":"offline-dxc","output":"DXIL"},
                "adapter":{"backend":"D3D12","name":"device","vendor":1,"device":2,"driver_info":"v1"},
                "scene_msaa":4,"target":{"kind":"offscreen","format":"Rgba8UnormSrgb","srgb":true,
                    "sample_count":1,"size":size}
            }
        })
    }

    fn compare(a: &Value, b: &Value) -> Result<Value> {
        stability(
            &serde_json::from_value(a.clone())?,
            &serde_json::from_value(b.clone())?,
            [1920, 1080],
            [3840, 2160],
        )
    }

    #[test]
    fn accepts_spatial_reference_and_current_wind_mode_only_on_subject() {
        let mut a = render([1920, 1080]);
        let mut b = render([3840, 2160]);
        assert!(compare(&a, &b).unwrap().is_null());
        a["renderer"]["temporal"] = json!("wind-v1");
        assert_eq!(compare(&a, &b).unwrap(), "wind-v1");
        b["renderer"]["temporal"] = json!("wind-v1");
        assert!(compare(&a, &b).is_err());
        b["renderer"].as_object_mut().unwrap().remove("temporal");
        a["renderer"]["temporal"] = json!("unknown");
        assert!(compare(&a, &b).is_err());
    }

    #[test]
    fn rejects_changed_compiler_adapter_target_or_driver() {
        let a = render([1920, 1080]);
        let b = render([3840, 2160]);
        for difference in [
            "/renderer/compiler/output",
            "/renderer/adapter/device",
            "/renderer/adapter/driver_info",
            "/renderer/target/srgb",
            "/renderer/target/size",
            "/renderer/scene_msaa",
        ] {
            let mut other = b.clone();
            *other.pointer_mut(difference).unwrap() = json!("different");
            assert!(compare(&a, &other).is_err(), "{difference}");
        }
    }
}
