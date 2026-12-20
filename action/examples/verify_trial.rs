//! Recheck retained action evidence using trusted, explicitly selected executables.
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Trial {
    dir: PathBuf,
    binary: PathBuf,
}

impl Trial {
    fn read(&self, file: &str) -> Value {
        serde_json::from_slice(&fs::read(self.dir.join(file)).unwrap()).unwrap()
    }

    fn run(&self, args: &[&str], code: i32) -> Value {
        run(&self.dir, &self.binary, args, code)
    }

    fn repair(&self, planted: &Path) {
        let report = self.read("report.json");
        let id = report["id"].as_str().unwrap();
        assert_eq!(id.len(), 64);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(
            report["artifact"],
            self.read(&format!("taktvale-{id}.json"))
        );
        let signature = json!({"code":"duplicate_hit","tick":2,"hit":{
            "attacker":[2,1],"target":[1,1],"start":0,"window":0
        }});
        let artifact = &report["artifact"];
        assert_eq!(artifact["signature"], signature);
        assert_eq!(artifact["original"], self.run(&["sample"], 0)["sample"]);
        assert!(artifact["reduced"]["ticks"].as_u64().unwrap() < 6);
        assert_eq!(
            self.read("before.json"),
            run(&self.dir, planted, &["run", "--sample"], 3)
        );
        let recorded = self.read("replay.json");
        assert_eq!(recorded["case"], "reduced");
        assert_eq!(recorded["id"], id);
        assert_eq!(recorded["reproduced"], true);
        assert_eq!(recorded["observed"], signature);
        assert_eq!(recorded["recorded"], signature);
        assert_eq!(recorded["producer"], artifact["producer"]);
        for original in [false, true] {
            let mut args = vec!["replay", id];
            if original {
                args.push("--original");
            }
            let replay = run(&self.dir, planted, &args, 3);
            assert_eq!(replay["recorded"], signature);
            assert_eq!(replay["reproduced"], true);
            if !original {
                assert_eq!(replay["goals"], recorded["goals"]);
            }
            let corrected = self.run(&args, if original { 0 } else { 3 });
            assert_eq!(corrected["reproduced"], false);
            if original {
                assert!(corrected["observed"].is_null());
            } else {
                // The reduced horizon ends before the final intended player hit.
                assert_eq!(corrected["observed"]["code"], "hp_mismatch");
            }
        }
    }

    fn edit(&self) {
        let base = self.read("base.json");
        let initial = base["version"].as_str().unwrap();
        let edited = self.read("edit.json");
        let version = edited["version"].as_str().unwrap();
        let control = self.run(&["run", "--sample"], 0);
        let changed = self.run(&["windup", "run", version], 3);
        for file in ["control.json", "original.json", "restored.json"] {
            assert_eq!(self.read(file), control, "{file}");
        }
        for file in ["active.json", "retained.json"] {
            assert_eq!(self.read(file), changed, "{file}");
        }
        assert_eq!(self.run(&["windup", "run", initial], 0), control);
        assert_eq!(self.run(&["windup", "run"], 0), control);
        assert_eq!(
            changed["content"],
            json!({"version":2,"enemy":[2,1],"windup":2})
        );
        assert_eq!(changed["goals"][0]["observed"], 6);
        for (file, code) in [
            ("conflict.json", "revision_conflict"),
            ("stale.json", "stale_undo"),
        ] {
            assert_eq!(
                self.read(file),
                json!({"api":1,"status":"refused","error":{"code":code}})
            );
        }
        let preview = self.read("preview.json");
        let inverse = self.read("inverse.json");
        assert_eq!(preview, self.read("taktvale-windup-01.json"));
        assert_eq!(inverse, self.read("taktvale-windup-02.json"));
        assert_eq!(base["revision"], preview["change"]["base"]);
        assert_eq!(base["version"], preview["change"]["before"]);
        assert_eq!(edited["version"], preview["change"]["after"]);
        assert_eq!(preview["id"], edited["revision"]);
        assert_eq!(self.read("undo.json")["version"], base["version"]);
        assert_eq!(inverse["id"], self.read("undo.json")["revision"]);
        assert_eq!(inverse["change"]["operation"], "undo");
        assert_eq!(self.run(&["windup", "show"], 0)["revision"], inverse["id"]);
        for (trace, tick) in [(&control, 1), (&changed, 2)] {
            let frames = trace["frames"].as_array().unwrap();
            let contact = frames.iter().position(|f| {
                f["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["hit"]["attacker"] == json!([2, 1]))
            });
            assert_eq!(contact, Some(tick));
        }
        for t in 0..6 {
            let players = |v: &Value| {
                v["frames"][t]["commands"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|c| c["actor"][0] != 2)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            assert_eq!(players(&control), players(&changed));
        }
    }
}

fn run(dir: &Path, binary: &Path, args: &[&str], code: i32) -> Value {
    let output = Command::new(binary)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{args:?}");
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

fn main() {
    let mut paths = env::args_os().skip(1).map(|p| fs::canonicalize(p).unwrap());
    let trial = Trial {
        dir: paths.next().expect("trial directory"),
        binary: paths.next().expect("action binary"),
    };
    if let Some(planted) = paths.next() {
        trial.repair(&planted);
    } else {
        trial.edit();
    }
    assert!(paths.next().is_none(), "Unexpected arguments");
    println!("Evidence replay passed");
}
