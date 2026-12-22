//! Compile a bounded list of team tasks into an ordinary, replayable crossing.
use super::*;
use orders::Schedule;
use path::{Goal, Route};
use serde_json::{Value, json};

mod orders;
mod path;
#[cfg(test)]
mod tests;

pub const MAX_BRIEF: usize = MAX_BYTES + (64 << 10);
pub const MAX_STAGES: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Brief {
    version: u16,
    crossing: plan::Plan,
    stages: Vec<Stage>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stage {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    start: Option<u32>,
    tasks: Vec<Task>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    seat: u8,
    job: Job,
    #[serde(skip_serializing_if = "Option::is_none")]
    xz: Option<[i64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius: Option<i64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Job {
    Move,
    Fell,
    Pickup,
    Deposit,
    Build,
    Warm,
    Tend,
}

pub fn example() -> io::Result<Value> {
    let mut crossing: Value = serde_json::from_str(CEDAR)?;
    crossing["orders"] = json!([]);
    let stages: Value = serde_json::from_str(include_str!("../../examples/cedar-tasks.json"))?;
    Ok(json!({"version":1,"crossing":crossing,"stages":stages}))
}

pub fn compile(input: &[u8]) -> io::Result<Value> {
    if input.len() > MAX_BRIEF {
        return Err(invalid("Crossing brief exceeds its byte limit"));
    }
    let brief: Brief = serde_json::from_slice(input)?;
    let mut raw: Value = serde_json::from_slice(input)?;
    if !raw.is_object()
        || brief.version != VERSION
        || !(1..=MAX_STAGES).contains(&brief.stages.len())
        || serde_json::to_value(&brief.stages)? != raw["stages"]
    {
        return Err(invalid(
            "Expected a version 1 brief with 1 to 64 named stages",
        ));
    }
    let base = raw["crossing"].take();
    if serde_json::to_vec(&base)?.len() > MAX_BYTES {
        return Err(invalid("Base crossing is too large"));
    }
    let replaced = base["orders"].as_array().map_or(0, Vec::len);
    let source = Mission::validate(brief.crossing, base)?;
    let mut stages = Vec::new();
    for stage in brief.stages {
        stages.push(Team::new(stage, &source)?);
    }
    let mut run = Run {
        game: Game::new(&source)?,
        schedule: Schedule::default(),
        expanded: 0,
    };
    let mut log = Vec::new();
    let mut problem = None;
    for (index, mut team) in stages.into_iter().enumerate() {
        while run.game.tick < team.start {
            run.game.step([Action::Wait; 4])?;
        }
        let begin = run.game.tick;
        problem = run.stage(&mut team)?;
        if let Some(issue) = &mut problem {
            issue["stage"] = json!(index + 1);
            issue["name"] = json!(team.name);
        }
        let mut stage = json!({"stage":index+1,"name":team.name,"start":begin,"end":run.game.tick,
            "tasks":team.workers.iter().map(|w| w.report(&run.game)).collect::<Vec<_>>(),
            "timber":run.game.supplies.timber});
        if let Some(stock) = run.game.hauling {
            stage["hauling"] = json!(stock);
        }
        log.push(stage);
        if problem.is_some() {
            break;
        }
    }
    let mut report = run.schedule.replay(&run.game)?;
    let achieved = report["success"] == true;
    report["composition"] = json!({"version":1,"stages":log,"problem":problem,
        "expanded":run.expanded,"search_limit":path::REQUEST_LIMIT,
        "guide_success":achieved,"replaced_orders":replaced});
    report["success"] = json!(achieved && problem.is_none());
    Ok(report)
}

struct Team {
    name: String,
    start: u32,
    workers: Vec<Worker>,
}

impl Team {
    fn new(mut stage: Stage, mission: &Mission) -> io::Result<Self> {
        let start = stage.start.unwrap_or_default();
        if stage.name.trim().is_empty()
            || stage.name.chars().count() > 64
            || stage.name.chars().any(char::is_control)
            || start >= mission.ticks()
            || !(1..=4).contains(&stage.tasks.len())
        {
            return Err(invalid(
                "Expected a short stage name, a start before the end and one to four tasks",
            ));
        }
        stage.tasks.sort_by_key(|task| task.seat);
        let mut workers = Vec::new();
        let mut last = 0;
        for task in stage.tasks {
            if !(1..=4).contains(&task.seat)
                || task.seat == last
                || (task.job != Job::Move && (task.xz.is_some() || task.radius.is_some()))
            {
                return Err(invalid(
                    "Use a different seat for each task and coordinates only for move",
                ));
            }
            last = task.seat;
            workers.push(Worker {
                task,
                goal: Goal::new(&task, mission)?,
                steps: vec![],
                finished: None,
            });
        }
        Ok(Self {
            name: stage.name,
            start,
            workers,
        })
    }
}

struct Worker {
    task: Task,
    goal: Goal,
    steps: Vec<Action>,
    finished: Option<(u32, &'static str)>,
}

impl Worker {
    fn index(&self) -> usize {
        usize::from(self.task.seat - 1)
    }

    fn report(&self, game: &Game<'_>) -> Value {
        let end = self.finished.map(|(tick, _)| tick);
        let status = self.finished.map_or("pending", |(_, why)| why);
        let seat = self.task.seat;
        let focus = match self.task.job {
            Job::Deposit => "depot".into(),
            Job::Warm | Job::Tend => "hearth".into(),
            Job::Build => "shelter".into(),
            Job::Fell => "tree".into(),
            _ => seat.to_string(),
        };
        json!({"seat":seat,"job":self.task.job,"result":status,"boundary":end,
            "feet":game.players[self.index()].feet().world(),"focus":focus})
    }

    fn problem(&self, game: &Game<'_>, reason: &str) -> Value {
        json!({"code":reason,"seat":self.task.seat,"job":self.task.job,
            "boundary":game.tick,"feet":game.players[self.index()].feet().world()})
    }
}

struct Run<'a> {
    game: Game<'a>,
    schedule: Schedule,
    expanded: u32,
}

enum Next {
    Done,
    Input(Action),
    Stop(&'static str),
}

impl Run<'_> {
    fn next(&mut self, worker: &mut Worker) -> io::Result<Next> {
        if worker.finished.is_some() {
            return Ok(Next::Done);
        }
        let i = worker.index();
        let body = self.game.players[i];
        let near = worker.goal.reached(body.feet().world());
        let job = worker.task.job;
        if near && matches!(job, Job::Move | Job::Warm) {
            worker.finished = Some((self.game.tick, "reached"));
            return Ok(Next::Done);
        }
        if self.game.tick == self.game.mission.ticks() {
            return Ok(Next::Stop("out_of_turns"));
        }
        // Both intents use the same button. A reversed pickup or delivery
        // must never become a successful action of the other kind.
        let loaded = self.game.hauling.is_some_and(|s| s.carried[i] > 0);
        if job == Job::Pickup && loaded {
            return Ok(Next::Stop("hands_full"));
        }
        if job == Job::Deposit && !loaded {
            return Ok(Next::Stop("empty_hands"));
        }
        if near {
            return Ok(Next::Input(match job {
                Job::Fell => Action::Fell,
                Job::Build => Action::Build,
                Job::Pickup | Job::Deposit => Action::Haul,
                Job::Tend if self.game.fire.is_some_and(|f| f.lit(self.game.tick)) => Action::Wait,
                Job::Tend => Action::Tend,
                Job::Move | Job::Warm => unreachable!("movement tasks at their goal are complete"),
            }));
        }
        if worker.steps.is_empty() {
            match path::walk(&self.game, body, &worker.goal, &mut self.expanded)? {
                Route::Steps(steps) => worker.steps = steps,
                Route::Blocked => return Ok(Next::Stop("no_route")),
                Route::Limit => return Ok(Next::Stop("search_limit")),
            }
        }
        let step = worker
            .steps
            .pop()
            .ok_or_else(|| invalid("Empty route outside task range"))?;
        Ok(Next::Input(step))
    }

    fn stage(&mut self, team: &mut Team) -> io::Result<Option<Value>> {
        loop {
            let mut row = [Action::Wait; 4];
            let mut pending = false;
            for worker in &mut team.workers {
                match self.next(worker)? {
                    Next::Done => continue,
                    Next::Stop(code) => return Ok(Some(worker.problem(&self.game, code))),
                    Next::Input(action) => {
                        pending = true;
                        row[worker.index()] = action;
                    }
                }
            }
            if !pending {
                return Ok(None);
            }
            if !self.schedule.add(self.game.tick, row) {
                return Ok(Some(
                    json!({"code":"order_limit","boundary":self.game.tick}),
                ));
            }
            let turn = self.game.step(row)?;
            let edited = turn
                .commands
                .iter()
                .any(|c| matches!(c.outcome, Outcome::Committed { .. }));
            let mut problem = None;
            for worker in &mut team.workers {
                if edited {
                    worker.steps.clear();
                }
                let i = worker.index();
                if worker.finished.is_some() {
                    continue;
                }
                if matches!(worker.task.job, Job::Warm | Job::Move)
                    && worker.goal.reached(self.game.players[i].feet().world())
                {
                    worker.finished = Some((self.game.tick, "reached"));
                }
                if !row[i].one_shot() {
                    continue;
                }
                let outcome = &turn
                    .commands
                    .iter()
                    .find(|c| c.seat == worker.task.seat)
                    .ok_or_else(|| invalid("Missing task outcome"))?
                    .outcome;
                let result = audit::label(outcome);
                worker.finished = Some((self.game.tick, result));
                if !matches!(
                    outcome,
                    Outcome::Committed { .. }
                        | Outcome::PickedUp { .. }
                        | Outcome::Deposited { .. }
                        | Outcome::Tended { .. }
                ) {
                    problem.get_or_insert_with(|| worker.problem(&self.game, result));
                }
            }
            if problem.is_some() {
                return Ok(problem);
            }
        }
    }
}
