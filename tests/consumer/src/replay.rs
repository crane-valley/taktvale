//! Replay this consumer's own history without importing either game.
use super::{Run, advance};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use taktvale_replay::{Fault, Replay, digest, evaluate, read_source};

pub(super) struct Buttons {
    run: Run,
    inputs: Vec<bool>,
}

impl Replay for Buttons {
    type Input = bool;
    type Events = Vec<u32>;
    const GAME: &'static str = "buttons";
    const SUCCESS: &'static str = "scored";
    const POSITION: &'static str = "press";
    const MAX: u32 = 4;
    const SAMPLE: (&'static str, &'static str) =
        ("recording", r#"{"inputs":[true,false,true,false]}"#);

    fn open(kind: &str, source: &Value) -> Result<Self, Fault> {
        if kind != "recording"
            || source
                .as_object()
                .is_none_or(|m| m.len() != 1 || !m.contains_key("inputs"))
        {
            return Err(Fault::new("invalid_recording"));
        }
        let mut fields: BTreeMap<String, Vec<bool>> = read_source(source, |bytes| {
            serde_json::from_slice(bytes).map_err(|_| "invalid_recording")
        })?;
        let inputs = fields
            .remove("inputs")
            .ok_or(Fault::at("invalid_recording", "inputs"))?;
        if inputs.len() > Self::MAX as usize {
            return Err(Fault::at("too_many_inputs", "inputs"));
        }
        Ok(Self {
            run: Run::new(0, 0),
            inputs,
        })
    }

    fn rules(&self) -> u16 {
        1
    }
    fn content(&self) -> String {
        digest(b"buttons-v1")
    }
    fn finished(&self) -> bool {
        self.run.cursor() as usize == self.inputs.len()
    }
    fn advance(&mut self) -> Result<(bool, Vec<u32>), &'static str> {
        let pressed = self.inputs[self.run.cursor() as usize];
        let hits = advance(&mut self.run, &[pressed]).map_err(|_| "history_failed")?;
        Ok((pressed, hits))
    }
    fn state(&self) -> String {
        digest(&[self.run.cursor() as u8, self.run.state()])
    }
    fn trace(&self) -> String {
        digest(&serde_json::to_vec(&self.inputs[..self.run.cursor() as usize]).unwrap())
    }
    fn view(&self) -> Value {
        json!({"score":self.run.state()})
    }
    fn same_state(&self, other: &Self) -> bool {
        self.run.state() == other.run.state()
    }
    fn outcome(&self) -> (&'static str, u8) {
        (Self::SUCCESS, 0)
    }
}

pub fn check(mut inputs: [bool; 4]) -> Result<()> {
    let (code, usage) = evaluate::<Buttons>(&[], &[][..]);
    ensure!(code == 2 && usage["usage"] == "check | inspect BOUNDARY");
    inputs[1] = true;
    let mut request = json!({"game":"buttons","version":1,"expected":{"sample":true},
        "observed":{"recording":{"inputs":inputs}}});
    let inspect = |n: u32| {
        evaluate::<Buttons>(
            &["inspect".into(), n.to_string()],
            request.to_string().as_bytes(),
        )
    };
    let (code, before) = inspect(1);
    ensure!(
        code == 0
            && before["comparison"]["first_difference"].is_null()
            && before["observed"]["outcome"] == "prefix"
            && before["observed"]["position"]["at_end"] == false
    );
    let (code, hit) = inspect(2);
    let first = json!({"kind":"input","path":"","boundary":2,"input_index":1,"expected":false,"observed":true});
    ensure!(
        code == 3
            && hit["comparison"]["first_difference"] == first
            && hit["comparison"]["first_event_difference"]["path"] == "/0"
            && hit["comparison"]["first_state_difference"]["path"] == "/score"
            && hit["observed"]["transition"]["events"] == json!([1])
    );
    let end = json!({"outcome":"scored","boundary":4});
    request["expect"] = json!({"first_difference":first,"expected":end,"observed":end});
    let run = |doc: &Value| evaluate::<Buttons>(&["check".into()], doc.to_string().as_bytes());
    let (code, result) = run(&request);
    ensure!(
        code == 0
            && result["comparison"]["expectation_matched"] == true
            && result["expected"]["view"]["score"] == 2
            && result["observed"]["view"]["score"] == 3
    );
    request["expect"]["first_difference"]["observed"] = json!(0);
    ensure!(run(&request).0 == 3);
    request["expect"]["first_difference"] = first;
    request["observed"]["recording"]["inputs"] = json!([true, true]);
    request["expect"]["observed"]["boundary"] = json!(2);
    ensure!(run(&request).0 == 0);
    request["expect"]["observed"]["boundary"] = json!(5);
    ensure!(run(&request).0 == 2);
    request.as_object_mut().unwrap().remove("expect");
    request["observed"]["recording"]["inputs"] = json!([true]);
    ensure!(run(&request).0 == 5);
    request["observed"]["recording"]["inputs"] = json!([true, "invalid"]);
    let (code, invalid) = run(&request);
    ensure!(code == 2 && invalid["error"]["field"] == "observed/recording/inputs/1");
    println!("changed 2 scored 3");
    Ok(())
}
