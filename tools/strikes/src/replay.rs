use crate::path::{Attack, Row};
use anyhow::{Context, Error, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use taktvale_action::{
    frontier::{Commands, Journal, Mission, Save},
    hunt::{self, Check, Hit, PLAYERS},
};

#[derive(Default, Serialize, Clone)]
struct Count {
    checks: u32,
    hits: u32,
    hp_removed: u32,
}

#[derive(Serialize)]
struct Evidence {
    input: u32,
    slot: u8,
    sample: u16,
    window: u8,
    zone: hunt::Zone,
    hp_removed: u32,
}

#[derive(Serialize)]
struct Stats {
    by_slot: [Count; PLAYERS],
    by_sample: Vec<Count>,
    first_hits: Vec<Evidence>,
}

struct Side {
    log: Journal,
    stats: Stats,
    attack: Attack,
}

#[derive(Serialize)]
struct Observation {
    checks: Vec<Check>,
    strikes: Vec<Hit>,
}

impl Side {
    fn new(mut mission: Mission, attack: Attack) -> Result<Self> {
        let count = attack.weapon(&mut mission.weapons).path.len();
        Ok(Self {
            log: Journal::new(mission).map_err(Error::msg)?,
            stats: Stats {
                by_slot: Default::default(),
                by_sample: vec![Count::default(); count],
                first_hits: Vec::new(),
            },
            attack,
        })
    }

    fn observe(&mut self, input: u32, orders: Commands) -> Result<Observation> {
        // Read the swing before resolution. A knockout may clear it on this input.
        let previous = *self.log.game().hunt().state();
        let (events, checks) = self.log.inspect(orders).map_err(Error::msg)?;
        let strikes = events.combat.map(|e| e.strikes).unwrap_or_default();
        let mut available = previous.boss.hp;
        for check in &checks {
            let hit = check.candidate;
            if hit.target != hunt::ADVERSARY {
                continue;
            }
            // Account for all earlier hits, including those by the other weapon.
            let landed = check.result == hunt::Decision::Hit;
            let damage = if landed {
                available.min(u32::from(hit.damage))
            } else {
                0
            };
            available -= damage;
            let slot = usize::from(hit.attacker);
            let swing = previous.members[slot]
                .swing
                .context("Missing active swing")?;
            ensure!(swing.start == hit.start, "Swing origin mismatch");
            if swing.heavy != (self.attack == Attack::Heavy) {
                continue;
            }
            let sample = self
                .stats
                .by_sample
                .get_mut(usize::from(hit.sample))
                .context("Unknown blade sample")?;
            for c in [sample, &mut self.stats.by_slot[slot]] {
                c.checks += 1;
                c.hits += u32::from(landed);
                c.hp_removed += damage;
            }
            if landed && self.stats.first_hits.len() < 64 {
                self.stats.first_hits.push(Evidence {
                    input,
                    slot: hit.attacker,
                    sample: hit.sample,
                    window: hit.window,
                    zone: hit.zone,
                    hp_removed: damage,
                });
            }
        }
        Ok(Observation { checks, strikes })
    }

    fn summary(&self) -> Value {
        let game = self.log.game();
        let state = game.state();
        json!({"boundary":state.tick,"stage":state.stage,"progress":state.progress,"finished":game.finished(),
            "guardian_hp":game.hunt().state().boss.hp,"selected_attack":self.stats})
    }
}

pub struct Comparison {
    pub after: Journal,
    pub report: Value,
}

pub fn compare(source: &Save, attack: Attack, path: Vec<Row>) -> Result<Comparison> {
    let mut variant = source.mission.clone();
    attack.weapon(&mut variant.weapons).path = path;
    let mut original = Side::new(source.mission.clone(), attack)?;
    let mut edited = Side::new(variant, attack)?;
    let mut changed = None;
    let mut hits = None;
    let mut check_inputs = 0_u32;
    let mut hit_inputs = 0_u32;
    for input in 0..source.tick {
        if edited.log.game().finished() {
            break;
        }
        let commands = source.at(input).map_err(Error::msg)?;
        let before = original.observe(input, commands)?;
        let after = edited.observe(input, commands)?;
        if before.checks != after.checks {
            check_inputs += 1;
            changed.get_or_insert_with(||json!({"input":input,"boundary":input+1,"before":before.checks,"after":after.checks}));
        }
        if before.strikes != after.strikes {
            hit_inputs += 1;
            hits.get_or_insert_with(
                || json!({"input":input,"boundary":input+1,"before":before,"after":after}),
            );
        }
    }
    let before_summary = original.summary();
    let after = edited.log.save();
    // Validate the entire source even if the edited mission ended early.
    for input in after.tick..source.tick {
        original
            .log
            .step(source.at(input).map_err(Error::msg)?)
            .map_err(Error::msg)?;
    }
    ensure!(&original.log.save() == source, "Source replay diverged");
    ensure!(
        source
            .lanes
            .iter()
            .zip(&after.lanes)
            .all(|(a, b)| a.starts_with(b)),
        "Input prefix changed"
    );
    let verified = after.verify().map_err(Error::msg)?;
    let report = json!({"source_inputs":source.tick,"common_inputs":after.tick,
        "changed_check_inputs":check_inputs,"changed_hit_inputs":hit_inputs,
        "first_changed_checks":changed,"first_changed_hits":hits,
        "before":before_summary,"after":edited.summary()});
    Ok(Comparison {
        after: verified,
        report,
    })
}
