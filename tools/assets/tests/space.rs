use anyhow::Result;
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
use taktvale_assets::{Description, Graph, Store};

const ID: &str = "11111111-1111-4111-8111-111111111111";
const SETTINGS: &str = include_str!("../examples/space-settings.json");
const RIG: &str = include_str!("../examples/space-rig.json");
static SERIAL: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    directory: PathBuf,
    store: Store,
}

impl Fixture {
    fn new() -> Result<Self> {
        let n = SERIAL.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(".space-{}-{n}", std::process::id()));
        fs::create_dir(&root)?;
        let directory = root.join("assets");
        fs::create_dir(&directory)?;
        fs::create_dir(root.join("store"))?;
        let store = Store::open(&root.join("store"))?;
        Ok(Self {
            root,
            directory,
            store,
        })
    }

    fn register(&self, bytes: &[u8]) -> Result<Value> {
        let path = self.root.join("input");
        fs::write(&path, bytes)?;
        let (source, _) = self.store.register(&path)?;
        Ok(json!({"version":2,"id":ID,"type":"mesh","dependencies":[],
            "settings":serde_json::from_str::<Value>(SETTINGS)?,"source":source}))
    }

    fn describe(&self, doc: &Value) -> Result<Graph> {
        fs::write(self.directory.join("arm.json"), doc.to_string())?;
        Graph::open(&self.directory)
    }

    fn probe(&self, doc: &Value, anchor: [i64; 3]) -> Result<Value> {
        self.describe(doc)?
            .inspect_space(ID, Some((&self.store, anchor)))
    }

    fn run(&self, anchor: [i64; 3]) -> Result<(bool, Value)> {
        let result = Command::new(env!("CARGO_BIN_EXE_taktvale-assets"))
            .arg("space-probe")
            .arg(self.store.root())
            .arg(&self.directory)
            .arg(ID)
            .args(anchor.map(|v| v.to_string()))
            .output()?;
        Ok((
            result.status.success(),
            serde_json::from_slice(&result.stdout)?,
        ))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for dir in [
            self.store.root(),
            self.directory.as_path(),
            self.root.as_path(),
        ] {
            if let Ok(entries) = fs::read_dir(dir) {
                for file in entries.flatten() {
                    let _ = fs::remove_file(file.path());
                }
            }
            let _ = fs::remove_dir(dir);
        }
    }
}

#[test]
fn the_payload_frame_is_applied_once_and_the_authoring_frame_is_preserved() -> Result<()> {
    let f = Fixture::new()?;
    let mut doc = f.register(RIG.as_bytes())?;
    let transformed = f.probe(&doc, [0; 3])?;
    let frames = &transformed["sample"]["frames"];
    let first = &frames[0];
    let last = &frames[1];
    assert_eq!(
        first["nodes"][2]["origin"]["world_units"],
        json!([512, 3072, 0])
    );
    assert_eq!(
        first["nodes"][4]["markers"][0]["world_units"],
        json!([0, 4096, 0])
    );
    assert_eq!(last["nodes"][0]["step_units"], json!([1024, 0, -512]));
    assert_eq!(
        last["nodes"][2]["origin"]["world_units"],
        json!([2048, 3072, 0])
    );
    assert_eq!(last["seconds"], 0.125);
    assert_eq!(
        first["triangles"][0]["positions"][1]["world_units"],
        json!([4096, 0, 0])
    );
    assert_eq!(
        last["triangles"][0]["positions"][0]["world_units"],
        json!([2048, 0, 512])
    );
    assert_eq!(
        transformed["sample"]["nodes"][1]["pivot_payload"],
        json!([0.125, 0.0, 0.0])
    );

    doc["settings"]["space"]["authored"]["metres_per_unit"] = json!([1, 100]);
    assert_eq!(f.probe(&doc, [0; 3])?["sample"], transformed["sample"]);
    doc["settings"]["space"]["payload"] = json!({
        "axes":["+x","+y","+z"],"front":"+z","metres_per_unit":[1,100],"seconds_per_unit":[1,1]
    });
    let changed = f.probe(&doc, [0; 3])?;
    assert_eq!(
        changed["payload"]["front_in_engine"],
        json!([0.0, 0.0, 1.0])
    );
    assert_eq!(changed["sample"]["frames"][1]["seconds"], 3.0);
    assert_eq!(
        changed["sample"]["frames"][0]["nodes"][2]["origin"]["world_units"],
        json!([5, 0, 31])
    );
    let info = f.describe(&doc)?.inspect_space(ID, None)?;
    assert_eq!(info["source_verified"], false);
    assert!(info.get("sample").is_none());
    assert_eq!(info["space"], doc["settings"]["space"]);
    Ok(())
}

#[test]
fn winding_tracks_geometry_while_the_tangent_also_tracks_the_uv_flip() -> Result<()> {
    let f = Fixture::new()?;
    let mut doc = f.register(RIG.as_bytes())?;
    for mirror in [false, true] {
        for flip in [false, true] {
            doc["settings"]["space"]["payload"]["axes"][0] =
                json!(if mirror { "-x" } else { "+x" });
            doc["settings"]["flip_v"] = json!(flip);
            let value = f.probe(&doc, [0; 3])?;
            let faces = &value["sample"]["frames"][0]["triangles"];
            for (i, face) in faces.as_array().unwrap().iter().enumerate() {
                let reverse = mirror ^ (i == 1);
                assert_eq!(
                    face["indices"],
                    if reverse {
                        json!([0, 2, 1])
                    } else {
                        json!([0, 1, 2])
                    }
                );
                assert_eq!(face["tangent"][3], if reverse ^ flip { -1.0 } else { 1.0 });
                assert_eq!(face["uv"][0][1], if flip { 1.0 } else { 0.0 });
                let expected = if i == 1 {
                    2.0 / 5f64.sqrt()
                } else {
                    1.0 / 2f64.sqrt()
                };
                assert!((face["normal"][1].as_f64().unwrap() - expected).abs() < 1e-12);
            }
        }
    }
    Ok(())
}

#[test]
fn offsets_round_before_adding_the_anchor_and_world_edges_never_clamp() -> Result<()> {
    let f = Fixture::new()?;
    let mut data: Value = serde_json::from_str(RIG)?;
    data["nodes"][0]["markers"] = json!([[1.0 / 8192.0, 0, 0], [-1.0 / 8192.0, 0, 0]]);
    let doc = f.register(data.to_string().as_bytes())?;
    let limit = 1_i64 << 49;
    let anchor = [-limit + 65536, limit - 65536, 4096 * 4096 + 1];
    let report = f.probe(&doc, anchor)?;
    let markers = &report["sample"]["frames"][0]["nodes"][0]["markers"];
    assert_eq!(markers[0]["world_units"][0], anchor[0] + 1);
    assert_eq!(markers[1]["world_units"][0], anchor[0] - 1);
    let near = f.probe(&doc, [0; 3])?;
    let origin = &near["sample"]["frames"][0]["nodes"][0]["markers"][1];
    assert_eq!(origin["region"][0], -1);
    assert_eq!(origin["local"][0], 262143);
    assert_eq!(
        near["sample"]["frames"][1]["nodes"][2]["step_units"],
        report["sample"]["frames"][1]["nodes"][2]["step_units"]
    );
    for x in [-limit - 1, -limit, limit - 1, limit, i64::MIN, i64::MAX] {
        let (ok, error) = f.run([x, 0, 0])?;
        assert!(!ok && error.get("sample").is_none());
        assert_eq!(error["ok"], false);
    }
    Ok(())
}

#[test]
fn require_verified_payload_bytes_even_for_a_well_formed_document() -> Result<()> {
    let f = Fixture::new()?;
    let doc = f.register(RIG.as_bytes())?;
    let _ = f.describe(&doc)?;
    let (ok, success) = f.run([0; 3])?;
    assert!(ok);
    assert_eq!(success["source_verified"], true);
    let path = f
        .store
        .root()
        .join(doc["source"]["digest"].as_str().unwrap());
    let changed = RIG.replace("mirror", "silver");
    assert_eq!(changed.len(), RIG.len());
    fs::write(path, changed)?;
    let (ok, denied) = f.run([0; 3])?;
    assert!(!ok && denied.get("sample").is_none());
    assert_eq!(denied["ok"], false);
    Ok(())
}

#[test]
fn only_explicit_unambiguous_spaces_are_accepted() -> Result<()> {
    let f = Fixture::new()?;
    let valid = f.register(RIG.as_bytes())?;
    let bytes = valid.to_string();
    let parsed = Description::parse(bytes.as_bytes())?;
    assert_eq!(serde_json::to_value(parsed)?, valid);
    for (path, value) in [
        ("/version", json!(1)),
        ("/version", json!(3)),
        ("/type", json!("texture")),
        ("/settings/space", json!(null)),
        ("/settings/space/authored", json!([])),
        ("/settings/space/producer", json!("unsafe path")),
        ("/settings/space/exporter", json!("")),
        ("/settings/space/payload/axes", json!(["+x", "-y", "-x"])),
        ("/settings/space/payload/axes/0", json!({"+x":null})),
        ("/settings/space/payload/front", json!("-z")),
        ("/settings/space/authored/metres_per_unit", json!([1, 0])),
        ("/settings/space/payload/seconds_per_unit", json!([2, 48])),
        ("/settings/space/payload/metres_per_unit", json!([0, 1])),
    ] {
        let mut bad = valid.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(
            Description::parse(bad.to_string().as_bytes()).is_err(),
            "{path}"
        );
    }
    let mut bad = valid.clone();
    bad["settings"]["scale"] = json!(1);
    assert!(f.describe(&bad).is_err());
    bad["settings"] = json!({});
    assert!(f.describe(&bad).is_err());
    bad["version"] = json!(1);
    assert!(f.describe(&bad)?.inspect_space(ID, None).is_err());
    bad["settings"]["space"] = Value::Null;
    assert!(f.describe(&bad).is_err());
    Ok(())
}

#[test]
fn malformed_rigs_are_refused_as_a_whole() -> Result<()> {
    let f = Fixture::new()?;
    for (path, value) in [
        ("/nodes/0/parent", json!(0)),
        ("/nodes/1/id", json!("root")),
        ("/nodes/1/bind/0/1", json!(0.5)),
        ("/nodes/3/bind/0/0", json!(0)),
        ("/nodes/4/pivot/0", json!(1e30)),
        ("/nodes/4/rotation_order", json!("bad")),
        ("/poses/0/local", json!([])),
        ("/poses/0/time", json!(0)),
        ("/triangles/0/skin/inverse_bind/3/0", json!(1)),
        ("/triangles/0/skin/joint", json!(6)),
        ("/triangles/1/node", json!(8)),
        ("/triangles/1/normal", json!([0, 1, -1])),
        ("/triangles/1/tangent", json!([0, -1, 1, 1])),
        ("/triangles/1/tangent/3", json!(0)),
        ("/triangles/1/points/1", json!([0, 0, 0])),
        ("/triangles/1/uv/0/0", json!(1e20)),
        ("/poses/0", json!([1, []])),
    ] {
        let mut sample: Value = serde_json::from_str(RIG)?;
        *sample.pointer_mut(path).unwrap() = value;
        let doc = f.register(sample.to_string().as_bytes())?;
        assert!(f.probe(&doc, [0; 3]).is_err(), "{path}");
    }
    Ok(())
}

#[test]
fn all_signed_bases_preserve_a_joint_in_motion() -> Result<()> {
    let f = Fixture::new()?;
    let mut doc = f.register(RIG.as_bytes())?;
    // End of the blade in payload coordinates after the parent translation
    // and the joint's quarter turn. Compare integer units independently.
    let point = [2048_i64, 3584, 0];
    let pivot = [1024, 0, 2048];
    let mut count = 0;
    for (map, odd) in [
        ([0, 1, 2], false),
        ([1, 2, 0], false),
        ([2, 0, 1], false),
        ([1, 0, 2], true),
        ([0, 2, 1], true),
        ([2, 1, 0], true),
    ] {
        for mask in 0u32..8 {
            let axis = |i: usize| {
                format!(
                    "{}{}",
                    if mask & (1 << i) == 0 { "+" } else { "-" },
                    ["x", "y", "z"][map[i]]
                )
            };
            let select = |v: [i64; 3]| -> [i64; 3] {
                std::array::from_fn(|i| {
                    if mask & (1 << i) == 0 {
                        v[map[i]]
                    } else {
                        -v[map[i]]
                    }
                })
            };
            let frame = &mut doc["settings"]["space"]["payload"];
            frame["axes"] = json!([axis(0), axis(1), axis(2)]);
            frame["front"] = json!(axis(2));
            let output = f.probe(&doc, [0; 3])?;
            assert_eq!(
                output["payload"]["reflected"],
                odd ^ (mask.count_ones() % 2 == 1)
            );
            let sample = &output["sample"];
            assert_eq!(
                sample["nodes"][1]["bind"][3],
                json!(select(pivot).map(|v| v as f64 / 4096.0))
            );
            assert_eq!(
                sample["frames"][1]["triangles"][0]["positions"][1]["world_units"],
                json!(select(point))
            );
            count += 1;
        }
    }
    assert_eq!(count, 48);
    Ok(())
}

#[test]
fn inherited_nonuniform_scale_preserves_the_evaluated_surface() -> Result<()> {
    let f = Fixture::new()?;
    let mut rig: Value = serde_json::from_str(RIG)?;
    rig["nodes"].as_array_mut().unwrap().truncate(2);
    rig["nodes"][0]["bind"] = json!([[2, 0, 0], [0, 1, 0], [0, 0, 0.5], [0, 0, 0]]);
    rig["nodes"][1]["bind"] = json!([[0.6, 0.8, 0], [-0.8, 0.6, 0], [0, 0, 1], [0, 0, 0]]);
    rig["poses"] = json!([]);
    rig["triangles"].as_array_mut().unwrap().truncate(1);
    rig["triangles"][0]["node"] = json!(1);
    rig["triangles"][0]["skin"] = Value::Null;
    let doc = f.register(rig.to_string().as_bytes())?;
    let report = f.probe(&doc, [0; 3])?;
    let face = &report["sample"]["frames"][0]["triangles"][0];
    // These two edges are no longer perpendicular. Their cross product
    // gives an independent normal in the converted space.
    let edge = [1.2_f64, 0.0, -0.8];
    let other = [-1.6, 0.5, -0.6];
    let normal = [0.4_f64, 2.0, 0.6];
    let length = |v: [f64; 3]| v.into_iter().map(|x| x * x).sum::<f64>().sqrt();
    for axis in 0_usize..3 {
        let near = |v: &Value, expected: f64| {
            assert!((v[axis].as_f64().unwrap() - expected).abs() < 1e-12)
        };
        near(&face["positions"][1]["metres"], edge[axis]);
        near(&face["positions"][2]["metres"], other[axis]);
        near(&face["normal"], normal[axis] / length(normal));
        near(&face["tangent"], edge[axis] / length(edge));
    }
    Ok(())
}

#[test]
fn sub_grid_root_motion_uses_accumulated_positions_on_a_fractional_clock() -> Result<()> {
    let f = Fixture::new()?;
    let mut rig: Value = serde_json::from_str(RIG)?;
    rig["nodes"].as_array_mut().unwrap().truncate(1);
    rig["triangles"] = json!([]);
    rig["poses"] = (1..=8)
        .map(|i| {
            let mut m = rig["nodes"][0]["bind"].clone();
            m[3][0] = json!(f64::from(i) / 16384.0);
            json!({"time":i, "local":[m]})
        })
        .collect::<Value>();
    let mut doc = f.register(rig.to_string().as_bytes())?;
    doc["settings"]["space"]["payload"]["seconds_per_unit"] = json!([1001, 30000]);
    let report = f.probe(&doc, [-(1_i64 << 49), 0, 0])?;
    let frames = &report["sample"]["frames"];
    for (i, step) in [0, 1, 0, 0, 0, 1, 0, 0].into_iter().enumerate() {
        assert_eq!(frames[i + 1]["nodes"][0]["step_units"], json!([step, 0, 0]));
    }
    assert_eq!(frames[8]["seconds"], 8008.0 / 30000.0);
    assert_eq!(frames[8]["nodes"][0]["origin"]["local"], json!([2, 0, 0]));
    Ok(())
}
