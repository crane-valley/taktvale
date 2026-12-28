//! Interrupt a lock holder in a disposable world. The control uses the native CLI.
use super::*;
use runner::Client;
use std::{process::Stdio, thread, time::Duration};

pub(super) enum Barrier {
    Encounter(u64),
    Delivery { at: u64, key: Value },
}

struct Interval<'a> {
    case: &'a Case<'a>,
    doc: Value,
    expected: Value,
}

impl Case<'_> {
    fn create(&self, store: &str) -> Result<()> {
        match self.game {
            Emberford => {
                call(
                    self.tools
                        .cmd("taktvale-party")
                        .current_dir(&self.dir)
                        .args(["frontier", "create", store, "--mission", "source.json"]),
                    None,
                    0,
                )?;
            }
            Alder => {
                call(
                    self.tools
                        .cmd("taktvale-camp")
                        .current_dir(&self.dir)
                        .args(["create", store]),
                    Some(&self.inputs["source"]["map"]),
                    0,
                )?;
            }
        }
        Ok(())
    }

    // Selecting the old revision must never roll the edited store back.
    pub fn refuse_rewind(&self, rule: &Path, edited: &Value, end: &Value) -> Result<Value> {
        let mut request = self.request();
        request["from"] = json!(0);
        request["through"] = end["position"]["boundary"].clone();
        let world = rule.join("world");
        let files = inventory(&world)?;
        let refusal = call(
            self.tools
                .cmd("taktvale")
                .args(["--read-only", "project", "recover"])
                .arg(&world),
            Some(&request),
            4,
        )?;
        let at = edited["boundary"]
            .as_u64()
            .context("Missing stored boundary")?;
        let through = end["position"]["boundary"]
            .as_u64()
            .context("Missing end")?;
        let reason = match self.game {
            _ if at > through => "past_target",
            Emberford => "mission_mismatch",
            Alder if edited["native"]["map"] == end["content"] => "history_mismatch",
            Alder => "map_mismatch",
        };
        ensure!(
            refusal["reason"] == reason
                && refusal["status"] == "refused"
                && refusal["outcome"] == "refused"
                && refusal.get("approval").is_none()
                && inventory(&world)? == files
                && ["tip", "ordinal", "boundary", "state"]
                    .iter()
                    .all(|&k| refusal["selected"][k] == edited[k]),
            "Undo accepted an incompatible store or changed it"
        );
        Ok(
            json!({"reason":reason,"retained_tip":edited["tip"],"retained_boundary":edited["boundary"]}),
        )
    }

    fn interval(&self, from: u64, through: u64) -> Result<Interval<'_>> {
        let mut doc = self.request();
        doc["from"] = json!(from);
        doc["through"] = json!(through);
        let to = through.to_string();
        let control = match self.game {
            Emberford => call(
                self.tools
                    .cmd("taktvale-party")
                    .current_dir(&self.dir)
                    .args(["frontier", "advance", "control", &to]),
                None,
                0,
            )?,
            Alder => call(
                self.tools
                    .cmd("taktvale-camp")
                    .current_dir(&self.dir)
                    .args(["run", "control", &to]),
                Some(&load(&self.dir.join("common.json"))?),
                0,
            )?,
        };
        let replay = self.inspect(through)?;
        let mut step = Interval {
            case: self,
            doc,
            expected: Value::Null,
        };
        let selected = step.recover("control", "selected")?["selected"].clone();
        let native = match self.game {
            Emberford => &control["run"],
            Alder => &control["world"],
        };
        ensure!(
            selected["boundary"] == through
                && selected["phase"] == "input_boundary"
                && selected["state"] == replay["state"]
                && selected["trace"] == replay["trace"]
                && native["state"] == replay["state"]
                && selected["ordinal"].is_u64(),
            "Control and replay disagree at {through}"
        );
        digest(&selected["tip"])?;
        step.expected = selected;
        Ok(step)
    }

    pub fn recover(&self, end: &Value, barrier: Barrier) -> Result<Value> {
        let (before, after, key) = match barrier {
            Barrier::Encounter(entry) => (entry - 1, entry + 1, Value::Null),
            Barrier::Delivery { at, key } => (at, at + 1, key),
        };
        let finish_at = end["position"]["boundary"].as_u64().context("No end")?;
        ensure!(before > 0 && after < finish_at, "Missing recovery interval");
        self.create("control")?;
        self.create("world")?;
        let prefix = self.interval(0, before)?;
        let first = prefix.preview()?;
        prefix.commit(&first)?;
        let step = self.interval(before, after)?;
        let proposal = step.preview()?;
        ensure!(
            proposal["selected"] == prefix.expected,
            "Unexpected pre-interruption selection"
        );
        let ordinal = prefix.expected["ordinal"]
            .as_u64()
            .context("Missing prefix ordinal")?;
        if self.project.is_none() && matches!(self.game, Alder) {
            ensure!(ordinal == 55, "Wrong order prefix");
        }
        match self.game {
            Emberford => ensure!(
                prefix.expected["native"]["stage"] == "explore"
                    && step.expected["native"]["stage"] == "encounter"
                    && step.expected["native"]["wildlife_tick"] == before + 1
                    && step.expected["native"]["combat_tick"] == 1,
                "Wrong expedition clocks"
            ),
            Alder => check_delivery(&proposal, true, before, &key, ordinal)?,
        }
        step.interrupt(&proposal)?;
        let live = self.dir.join("world");
        let copy = self.dir.join("preserved");
        let interrupted = inventory(&live)?;
        fs::create_dir(&copy)?;
        for name in interrupted.keys() {
            ensure!(!name.contains('/'), "Unexpected nested world file");
            fs::copy(live.join(name), copy.join(name))?;
        }
        ensure!(inventory(&copy)? == interrupted, "Incomplete recovery copy");
        let outcome = match self.game {
            Emberford => "selected",
            Alder => "ready",
        };
        let stored = step.recover("preserved", outcome)?;
        let retry = step.write(&proposal, 4, "refused")?;
        let reason = match self.game {
            Emberford => "stale_position",
            Alder => "approval_mismatch",
        };
        ensure!(
            retry["reason"] == reason
                && retry["selected"] == stored["selected"]
                && inventory(&live)? == interrupted
                && inventory(&copy)? == interrupted,
            "Stale approval or recovery changed the store"
        );
        let selected = &stored["selected"];
        match self.game {
            Emberford => ensure!(*selected == step.expected, "Missing committed encounter"),
            Alder => {
                let ack = step.preview()?;
                check_delivery(&ack, false, before, &key, ordinal)?;
                ensure!(
                    ack["selected"] == *selected
                        && stored["target"] == step.expected
                        && stored["effects"] == ack["effects"]
                        && ack["approval"] != stored["approval"]
                        && ack["approval"] != proposal["approval"],
                    "Recovery approval is not specific to this store"
                );
                step.commit(&ack)?;
            }
        }
        let last = self.interval(after, finish_at)?;
        let finish = last.preview()?;
        ensure!(
            finish["selected"] == step.expected
                && last.expected["state"] == end["state"]
                && last.expected["trace"] == end["trace"],
            "Recovered branch differs from control"
        );
        last.commit(&finish)?;
        ensure!(
            inventory(&copy)? == interrupted,
            "Recovery copy was modified"
        );
        let final_files = inventory(&live)?;
        ensure!(
            final_files == inventory(&self.dir.join("control"))?,
            "Recovered store differs from uninterrupted play"
        );
        let file_set = revision(&json!(final_files))?;
        Ok(
            json!({"before":prefix.expected,"interrupted":selected,"after":step.expected,
            "store":{"files":final_files.len(),"inventory_sha256":file_set},
            "end":last.expected,"stale_refused":reason,"effects":proposal["effects"],
            "remaining":stored["effects"]}),
        )
    }
}

impl Interval<'_> {
    // Never block on a pipe while the writer is waiting for us to terminate it.
    fn probe(&self, cmd: &mut Command) -> Result<Value> {
        let request = self.case.dir.join("busy-request.json");
        let reply = self.case.dir.join("busy-reply.json");
        save(&request, &self.doc)?;
        let mut probe = Client(
            cmd.stdin(fs::File::open(request)?)
                .stdout(fs::File::create_new(&reply)?)
                .spawn()?,
        );
        let status = probe.wait_bounded(Duration::from_secs(15), "Writer lock probe")?;
        ensure!(
            status.code() == Some(5),
            "Expected a busy store, got {status}"
        );
        load(&reply)
    }

    fn command(&self, dir: &str, grant: Option<&str>, code: i32, outcome: &str) -> Result<Value> {
        let mut cmd = self.case.tools.cmd("taktvale");
        cmd.current_dir(&self.case.dir);
        if let Some(id) = grant {
            cmd.args(["project", "write", dir, id]);
        } else {
            cmd.args(["--read-only", "project", "recover", dir]);
        }
        let answer = if outcome == "unavailable" {
            self.probe(&mut cmd)?
        } else {
            call(&mut cmd, Some(&self.doc), code)?
        };
        ensure!(
            answer["api"] == 1
                && answer["status"]
                    == match code {
                        0 => "ok",
                        4 => "refused",
                        5 => "incomplete",
                        _ => bail!("Unexpected code"),
                    }
                && answer["outcome"] == outcome
                && (answer.get("approval").is_some() == (outcome == "ready"))
                && answer["requester"] == "unknown"
                && answer["game"] == self.doc["game"]
                && answer["version"] == 1
                && answer["from"] == self.doc["from"]
                && answer["through"] == self.doc["through"]
                && answer["operation"] == if grant.is_some() { "write" } else { "recover" }
                && (outcome == "unavailable" || answer["pending_repairs"] == json!([])),
            "{dir} expected {outcome}, got {} ({})",
            answer["outcome"],
            answer["reason"]
        );
        Ok(answer)
    }

    fn recover(&self, dir: &str, outcome: &str) -> Result<Value> {
        self.command(dir, None, 0, outcome)
    }

    fn preview(&self) -> Result<Value> {
        let offer = self.recover("world", "ready")?;
        ensure!(
            offer["target"] == self.expected && offer["selected"]["boundary"] == self.doc["from"],
            "Target differs from uninterrupted play"
        );
        digest(&offer["approval"])?;
        digest(&offer["revision"])?;
        let effects = &offer["effects"];
        let count = self.doc["through"].as_u64().unwrap() - self.doc["from"].as_u64().unwrap();
        match self.case.game {
            Emberford => ensure!(effects["turns"] == count, "Wrong expedition count"),
            Alder => {
                let statuses = effects["statuses"]
                    .as_array()
                    .context("Missing status list")?;
                ensure!(
                    statuses.len() as u64 == count
                        && statuses.iter().all(|s| matches!(
                            s.as_str(),
                            Some("committed" | "acknowledged" | "updated")
                        ))
                        && effects["checkpoint_repairs"] == json!([]),
                    "Unexpected settlement effect"
                );
            }
        }
        Ok(offer)
    }

    fn write(&self, offer: &Value, code: i32, outcome: &str) -> Result<Value> {
        self.command("world", Some(digest(&offer["approval"])?), code, outcome)
    }

    fn commit(&self, offer: &Value) -> Result<()> {
        let applied = self.write(offer, 0, "applied")?;
        ensure!(
            applied["selected"] == self.expected
                && applied["effects"] == offer["effects"]
                && self.recover("world", "selected")?["selected"] == self.expected,
            "Publication did not survive reopen"
        );
        Ok(())
    }

    fn interrupt(&self, offer: &Value) -> Result<()> {
        let mut child = Client::start(
            self.case
                .tools
                .cmd("writer-test")
                .current_dir(&self.case.dir)
                .args(["--exact", "project::tests::paused_write", "--nocapture"])
                .env("TAKTVALE_PROJECT_WORKFLOW", "1"),
            Stdio::null(),
        )?;
        child.send(offer)?;
        let signal = self.case.dir.join("paused");
        let start = Instant::now();
        while !signal.try_exists()? {
            ensure!(
                child.0.try_wait()?.is_none(),
                "Writer exited before publication barrier"
            );
            ensure!(
                start.elapsed() < Duration::from_secs(30),
                "Publication barrier timeout"
            );
            thread::sleep(Duration::from_millis(5));
        }
        let busy = self.command("world", None, 5, "unavailable")?;
        ensure!(
            busy["reason"] == "store_busy" && fs::read(signal)? == b"paused",
            "Writer lock not held"
        );
        child.0.kill()?;
        ensure!(
            !child.0.wait()?.success(),
            "Unexpected acknowledgement from writer"
        );
        Ok(())
    }
}

pub(super) fn delivery(plan: &Value) -> Result<Barrier> {
    let inputs = plan["inputs"].as_array().context("Missing plan inputs")?;
    // An acknowledgement with both a prefix and a suffix exercises a real retry.
    inputs
        .iter()
        .enumerate()
        .filter(|(i, _)| *i > 0 && i + 1 < inputs.len())
        .filter_map(|(i, input)| Some((i, input.get("ack")?)))
        .min_by_key(|(i, _)| i.abs_diff(inputs.len() / 2))
        .map(|(i, key)| Barrier::Delivery {
            at: i as u64,
            key: key.clone(),
        })
        .context("No intermediate delivery in the plan")
}

pub(super) fn check_ack(offer: &Value, publish: bool) -> Result<()> {
    check_delivery(offer, publish, 37, &json!([2, 1, 12]), 55)
}

fn check_delivery(offer: &Value, publish: bool, at: u64, key: &Value, ordinal: u64) -> Result<()> {
    let selected = &offer["selected"];
    let target = &offer["target"];
    ensure!(
        offer["effects"]["acknowledgements"]
            == json!([{"index":at,"key":key,"publish_delivery":publish}])
            && offer["effects"]["statuses"] == json!(["acknowledged"])
            && target["ordinal"] == ordinal + 2,
        "Wrong acknowledgement or extra delivery"
    );
    if publish {
        ensure!(
            selected["ordinal"] == ordinal && selected["phase"] == "input_boundary",
            "Wrong order prefix"
        );
    } else {
        ensure!(
            selected["phase"] == "delivered_pending_ack"
                && selected["ordinal"] == ordinal + 1
                && selected["native"]["delivered_pending_ack"][0]["request"]["id"] == *key
                && selected["native"]["receivers"].is_array()
                && selected["native"]["receivers"] == target["native"]["receivers"],
            "Receiver was not preserved after interruption"
        );
    }
    Ok(())
}
