//! Keep content identity, a change of state, and the first changed public event distinct.
use super::*;

pub(super) fn request(game: Game, source: &Value) -> Value {
    let observed = match game {
        Emberford => json!({"mission":source}),
        Alder => json!({"brief":source}),
    };
    json!({"version":1,"game":game.name(),"observed":observed})
}

impl Case<'_> {
    pub fn request(&self) -> Value {
        request(self.game, &self.inputs["source"])
    }

    fn replay(&self, doc: &Value, at: Option<u64>, different: bool) -> Result<Value> {
        self.checked_replay(doc, at, if different { &[3] } else { &[0] })
    }

    fn checked_replay(&self, doc: &Value, at: Option<u64>, codes: &[i32]) -> Result<Value> {
        let reader = match self.game {
            Emberford => "taktvale-expedition-check",
            Alder => "taktvale-settlement-check",
        };
        let args = match at {
            None => vec!["check".to_owned()],
            Some(n) => vec!["inspect".into(), n.to_string()],
        };
        let (code, bytes) = runner::run(
            self.tools
                .cmd("taktvale")
                .args(["--read-only", "project"])
                .args(&args),
            Some(doc),
            codes,
        )?;
        let reply: Value = serde_json::from_slice(&bytes)?;
        let status = match code {
            0 => "ok",
            3 => "failed",
            5 => "incomplete",
            _ => bail!("Unexpected result code {code}"),
        };
        ensure!(
            reply["api"] == 1
                && reply["version"] == 1
                && reply["game"] == self.game.name()
                && reply["operation"] == args[0]
                && reply["status"] == status
                && reply.get("error").is_none(),
            "Unexpected replay result at {at:?}"
        );
        let dedicated = call(self.tools.cmd(reader).args(&args), Some(doc), code)?;
        ensure!(
            dedicated == reply,
            "{reader} disagrees with project {} at {at:?}",
            args[0]
        );
        Ok(reply)
    }

    pub fn inspect(&self, at: u64) -> Result<Value> {
        let result = self.replay(&self.request(), Some(at), false)?;
        ensure!(
            result["observed"]["position"]["boundary"] == at,
            "Wrong inspection boundary"
        );
        Ok(result["observed"].clone())
    }

    pub fn check(&self, change: Change) -> Result<Value> {
        let result = self.replay(&self.request(), None, false)?;
        let obs = &result["observed"];
        // Both readers use the same rules. Anchor their agreement to the checked histories.
        let end = obs["position"]["boundary"]
            .as_u64()
            .context("Missing end boundary")?;
        let outcome = match self.game {
            Emberford => "won",
            Alder => "plan_replayed",
        };
        ensure!(
            end > 0
                && obs["position"]["at_end"] == true
                && obs["outcome"] == outcome
                && obs["work"]["inputs"] == end,
            "Incomplete replay"
        );
        if !matches!(change, Change::Edited { source: true, .. }) {
            let (boundary, trace) = match (self.game, change.source()) {
                (Emberford, false) => (
                    3518,
                    "886af01e9d3041c658ac0a953f2fd1eceff8546f69287eaae87d4ff2d7efd457",
                ),
                (Emberford, true) => (
                    3518,
                    "43b4ec3e4fe8f953ee6d40714ff41e4bf0aaab464291ac6ae7cf725966fa3445",
                ),
                (Alder, false) => (
                    83,
                    "9b84d74edb7041d34cc73f5c54224f9f2918f2f5d50060242f6a8688b0d61986",
                ),
                (Alder, true) => (
                    85,
                    "7c8297085fa5a21a00be6463840a04487c26fd4524328574fdb51ace58f019ea",
                ),
            };
            ensure!(
                boundary == end && obs["trace"] == trace,
                "Unexpected replay at {end} ({})",
                obs["trace"]
            );
        }
        for key in ["revision", "state", "trace", "content"] {
            digest(&obs[key])?;
        }
        Ok(result)
    }

    pub fn diagnose(
        &self,
        base: &Value,
        expected: &Value,
        end: &Value,
        change: Change,
    ) -> Result<Value> {
        let edited = change.source();
        let mut doc = self.request();
        doc["expected"] = base["observed"].clone();
        let result = if edited && self.project.is_some() {
            self.checked_replay(&doc, None, &[0, 3, 5])?
        } else {
            self.replay(&doc, None, edited)?
        };
        let diff = &result["comparison"];
        // The settlement content ID covers the map. Orders can change independently.
        let content_changed = match self.game {
            Emberford => edited,
            Alder => self.inputs["source"]["map"] != base["observed"]["brief"]["map"],
        };
        ensure!(
            result["expected"] == *expected
                && result["observed"] == *end
                && diff["revision_changed"] == edited
                && diff["content_changed"] == content_changed
                && (expected["content"] != end["content"]) == content_changed,
            "Unexpected source change"
        );
        let first = &diff["first_difference"];
        if !edited {
            ensure!(
                first == &Value::Null && result["expected"] == *end,
                "Common replay changed"
            );
            return Ok(Value::Null);
        }
        if let Some(project) = self.project {
            project.check_difference(diff)?;
            let controls = project.check_sources(&self.inputs, &result, |source| {
                let mut pair = self.request();
                pair["expected"] = request(self.game, source)["observed"].take();
                self.checked_replay(&pair, None, &[0, 3, 5])
            })?;
            self.verify_changes(&doc, &result)?;
            let mut diagnosis = diff.clone();
            diagnosis["controls"] = controls;
            diagnosis["unavailable"] = result["unavailable"].clone();
            return Ok(diagnosis);
        }
        let event = match self.game {
            Emberford => {
                ensure!(
                    first
                        == &json!({"boundary":1232,"input_index":1231,"kind":"events",
                    "path":"/combat/strikes/0/damage","expected":35,"observed":34}),
                    "Wrong first strike difference: {first}"
                );
                let before = self.replay(&doc, Some(1231), false)?;
                ensure!(
                    before["comparison"]["first_difference"].is_null()
                        && before["comparison"]["through"] == 1231,
                    "Earlier strike"
                );
                let hit = self.replay(&doc, Some(1232), true)?;
                ensure!(
                    hit["comparison"]["first_difference"] == *first
                        && hit["expected"]["transition"]["events"]["combat"]["strikes"][0]["damage"]
                            == 35
                        && hit["observed"]["transition"]["events"]["combat"]["strikes"][0]["damage"]
                            == 34,
                    "Strike report does not reproduce"
                );
                first.clone()
            }
            Alder => {
                ensure!(
                    first["boundary"] == 0
                        && first["kind"] == "state"
                        && first["path"] == "/map"
                        && first["expected"] == result["expected"]["content"]
                        && first["observed"] == end["content"],
                    "Wrong first settlement difference: {first}"
                );
                let before = self.replay(&doc, Some(70), true)?;
                let at = self.replay(&doc, Some(71), true)?;
                for field in ["first_input_difference", "first_event_difference"] {
                    ensure!(
                        before["comparison"].get(field) == Some(&Value::Null),
                        "Earlier {field}"
                    );
                    verify_named(field, &diff[field], &at, 71)?;
                }
                check_receipt(&at["expected"]["transition"], &at["observed"]["transition"])?;
                let mut event = diff["first_event_difference"].clone();
                ensure!(
                    event["kind"] == "events" && event["path"] == "/receipts/0/effect",
                    "Wrong receipt path"
                );
                event.as_object_mut().unwrap().remove("kind");
                event
            }
        };
        Ok(json!({"first_difference":first,"first_event":event}))
    }

    fn verify_changes(&self, doc: &Value, report: &Value) -> Result<()> {
        let diff = &report["comparison"];
        if diff["first_difference"].is_null() {
            // Appending inputs may preserve every transition in the common prefix.
            let through = diff["through"]
                .as_u64()
                .context("Missing common boundary")?;
            ensure!(
                report["status"] == "incomplete"
                    && report["unavailable"]["boundary"] == through + 1,
                "No replay difference"
            );
            self.replay(doc, Some(through), false)?;
            let next = self.checked_replay(doc, Some(through + 1), &[5])?;
            ensure!(
                next["unavailable"] == report["unavailable"],
                "Inconsistent prefix end"
            );
            return Ok(());
        }
        let mut inspections = BTreeMap::new();
        for key in [
            "first_difference",
            "first_input_difference",
            "first_event_difference",
            "first_state_difference",
        ] {
            let change = diff.get(key).context("Missing comparison field")?;
            if change.is_null() {
                continue;
            }
            let n = change["boundary"].as_u64().context("Missing boundary")?;
            for at in n.saturating_sub(1)..=n {
                if let std::collections::btree_map::Entry::Vacant(slot) = inspections.entry(at) {
                    slot.insert(
                        self.replay(
                            doc,
                            Some(at),
                            at >= diff["first_difference"]["boundary"]
                                .as_u64()
                                .context("Missing first boundary")?,
                        )?,
                    );
                }
            }
            if n > 0 {
                ensure!(
                    inspections[&(n - 1)]["comparison"].get(key) == Some(&Value::Null),
                    "Earlier {key}"
                );
            }
            verify_named(key, change, &inspections[&n], n)?;
        }
        Ok(())
    }
}

fn check_receipt(old: &Value, new: &Value) -> Result<()> {
    let receipt = |v: &Value| v["events"]["receipts"][0].clone();
    let (a, b) = (receipt(old), receipt(new));
    ensure!(
        a["request"]["id"] == json!([1, 1, 9])
            && b["request"]["id"] == a["request"]["id"]
            && old["input"]["issue"] == a["request"]
            && new["input"]["issue"] == b["request"]
            && a["effect"] == "moved"
            && b["effect"] == json!({"harvested":{"count":1,"item":"timber","source":120}}),
        "Wrong first changed receipt"
    );
    Ok(())
}

pub(super) fn verify_named(key: &str, first: &Value, at: &Value, boundary: u64) -> Result<()> {
    let path = string(&first["path"])?;
    let kind = string(&first["kind"])?;
    ensure!(
        at["comparison"]["through"] == boundary
            && first["boundary"] == boundary
            && first.get("input_index").is_some()
            && first.get("expected").is_some()
            && first.get("observed").is_some()
            && at["comparison"][key] == *first
            && first["input_index"] == json!(boundary.checked_sub(1))
            && first["expected"] != first["observed"],
        "Inconsistent difference at {boundary}"
    );
    for side in ["expected", "observed"] {
        let run = &at[side];
        let field = match kind {
            "input" | "events" => {
                ensure!(
                    boundary > 0 && run["transition"]["index"] == boundary - 1,
                    "Missing {side} transition at {boundary}"
                );
                &run["transition"][kind]
            }
            "state" if path.is_empty() && at["expected"]["view"] == at["observed"]["view"] => {
                &run["state"]
            }
            "state" => &run["view"],
            _ => bail!("Unexpected difference kind {kind}"),
        };
        // When one array ends first the comparison reports the missing element as null.
        ensure!(
            field.pointer(path).unwrap_or(&Value::Null) == &first[side],
            "{side} difference not reproduced at {boundary} ({kind} {path})"
        );
    }
    Ok(())
}
