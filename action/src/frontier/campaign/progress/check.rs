//! Preview every permitted continuation. A local mission sees just its
//! authored pack. Dispatch, travel time and depot totals affect admission
//! and settlement, never the commands chosen by the expedition.
use super::*;
use crate::frontier::Game;

struct Trial {
    end: Stage,
    ticks: u32,
    returned: Supplies,
    rewards: [u32; 4],
    description: Value,
}

impl Trial {
    fn run(book: &Book, index: usize, names: &[String]) -> Result<Self> {
        let c = &book.manifest.chapters[index];
        let mut game = Game::new(deployed(&book.templates[index], c, "0".repeat(64))?)?;
        let mut attacks = crate::hunt::AttackLog::default();
        if !names.is_empty() && names.len() != game.mission().boss.moves.len() {
            return Err("bad_attack_labels");
        }
        while !game.finished() {
            let step = game.step(game.scripted())?;
            if !names.is_empty()
                && let Some(combat) = &step.combat
            {
                attacks.observe(game.state().tick, game.hunt(), combat);
            }
        }
        let state = game.state();
        let report = game.report();
        let returned = Supplies::from_camp(state.camp);
        let rewards = game.hunt().state().members.map(|hero| hero.rewards);
        let mut description = json!({"id":c.id,"file":format!("mission-{}.json",c.id),
            "stage":state.stage,"ticks":state.tick,"progress":state.progress,"remaining":report["remaining"],
            "camp":state.camp,"hero_hp":game.hunt().state().members.map(|hero|hero.hp),
            "guardian_hp":report["hp"],"rewards":rewards,"state":report["state"],"trace":report["trace"]});
        if !names.is_empty() {
            let stats: Vec<_> = names
                .iter()
                .enumerate()
                .map(|(slot, id)| {
                    let mut row = json!(attacks.get(slot).unwrap());
                    row["id"] = json!(id);
                    row["slot"] = json!(slot);
                    row
                })
                .collect();
            description["attacks"] = json!(stats);
        }
        Ok(Self {
            end: state.stage,
            ticks: state.tick,
            returned,
            rewards,
            description,
        })
    }
}

#[derive(Copy, Clone)]
struct Balance {
    stock: Stock,
    tick: u64,
    rewards: [u32; 4],
}

struct Survey<'a> {
    book: &'a Book,
    labels: &'a [Vec<String>],
    trials: Vec<Option<Trial>>,
    routes: Vec<Value>,
    completed: usize,
}

impl<'a> Survey<'a> {
    fn stop(&mut self, path: &[&str], balance: Balance, issue: Option<Value>) {
        if issue.is_none() {
            self.completed += 1;
        }
        self.routes.push(json!({"path":path,"complete":issue.is_none(),"issue":issue,
            "world_tick":balance.tick.to_string(),"depot":balance.stock,"rewards":balance.rewards}));
    }

    fn walk(
        &mut self,
        path: &mut Vec<&'a str>,
        choices: &'a [String],
        balance: Balance,
    ) -> Result<()> {
        if choices.is_empty() {
            self.stop(path, balance, None);
        }
        for id in choices {
            path.push(id);
            let index = self.book.chapter(id)?;
            let c = &self.book.manifest.chapters[index];
            let cost = c.cost();
            if !balance.stock.covers(cost) {
                self.stop(path,balance,Some(json!({"code":"depot_shortage","chapter":id,"missing":balance.stock.missing(cost),
                    "file":"campaign.json","pointer":format!("/chapters/{index}")})));
            } else {
                if self.trials[index].is_none() {
                    self.trials[index] = Some(Trial::run(
                        self.book,
                        index,
                        self.labels.get(index).map_or(&[], Vec::as_slice),
                    )?);
                }
                let trial = self.trials[index].as_ref().unwrap();
                if trial.end == Stage::Won {
                    let next = Balance {
                        stock: balance
                            .stock
                            .withdraw(cost)?
                            .plus(trial.returned)
                            .plus(c.bounty),
                        tick: balance.tick + u64::from(c.travel_ticks) + u64::from(trial.ticks),
                        rewards: std::array::from_fn(|i| balance.rewards[i] + trial.rewards[i]),
                    };
                    self.walk(path, &c.next, next)?;
                } else {
                    self.stop(path,balance,Some(json!({"code":"delivery_required","chapter":id,
                        "stage":trial.end,"file":format!("mission-{id}.json"),"remaining":trial.description["remaining"]})));
                }
            }
            path.pop();
        }
        Ok(())
    }
}

impl Progress<'_> {
    pub fn check(&self) -> Result<Value> {
        self.check_named(&[])
    }

    pub(in crate::frontier::campaign) fn check_named(
        &self,
        labels: &[Vec<String>],
    ) -> Result<Value> {
        let mut survey = Survey {
            labels,
            book: self.book,
            trials: (0..self.book.templates.len()).map(|_| None).collect(),
            routes: vec![],
            completed: 0,
        };
        survey.walk(
            &mut vec![],
            self.available(),
            Balance {
                stock: self.depot,
                tick: self.tick,
                rewards: self.rewards,
            },
        )?;
        let trials: Vec<_> = survey
            .trials
            .into_iter()
            .flatten()
            .map(|t| t.description)
            .collect();
        Ok(
            json!({"ok":survey.completed==survey.routes.len(),"version":VERSION,"campaign":self.book.id,
            "head":self.history.head,"paths":survey.routes,"completed_paths":survey.completed,"trials":trials}),
        )
    }
}
