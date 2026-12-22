//! Headless queries against a selected prefix of ordered terrain edits.
#[path = "routes.rs"]
mod routes;
use super::{Result, write_new};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path};
use taktvale_action::{
    navigation::{
        Budget, Checkpoint, Edit, Nav, Request, RequestId, Revision, SearchStatus, TileId, TileSeed,
    },
    space3::{Point, Solid},
};

const MAX_STAGES: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Floor {
    id: TileId,
    rows: [String; 8],
}

impl Floor {
    fn seed(self) -> Result<TileSeed> {
        let mut cells = 0u64;
        for (z, row) in self.rows.iter().enumerate() {
            if row.len() != 8 {
                return Err("Expected eight columns per row".into());
            }
            for (x, cell) in row.bytes().enumerate() {
                match cell {
                    b'.' => cells |= 1u64 << (z * 8 + x),
                    b'#' => {}
                    _ => return Err("Expected . for ground or # for a gap".into()),
                }
            }
        }
        Ok(TileSeed {
            id: self.id,
            cells,
            east: cells,
            south: cells,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u32,
    world: u64,
    plane: i64,
    tiles: Vec<Floor>,
    solids: Vec<Solid>,
    edits: Vec<Vec<Edit>>,
    start: Point,
    goal: Point,
    budget: Budget,
}

fn read<T: DeserializeOwned>(file: &str, limit: u64) -> Result<T> {
    Ok(serde_json::from_slice(&document(file, limit)?)?)
}

fn document(file: &str, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(file)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err("Navigation document too large".into());
    }
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err("Expected a navigation JSON object".into());
    }
    Ok(bytes)
}

pub(super) fn run(args: &[String]) -> Result<Value> {
    let [file, stage, mode @ ..] = args else {
        return Err("Expected route PLAN STAGE [save SLICES NEW_FILE | resume FILE | group FILE WORKERS MODE]".into());
    };
    let stage: usize = stage.parse()?;
    let plan: Plan = read(file, 128 * 1024)?;
    if plan.version != 1 || plan.edits.len() > MAX_STAGES || stage > plan.edits.len() {
        return Err("Invalid route plan version or stage".into());
    }
    let layout = plan
        .tiles
        .into_iter()
        .map(Floor::seed)
        .collect::<Result<Vec<_>>>()?;
    let mut nav = Nav::new(
        Revision {
            world: plan.world,
            revision: 0,
        },
        plan.plane,
        &layout,
        &plan.solids,
    )
    .map_err(|e| format!("Navigation inputs: {e:?}"))?;
    let mut updates = vec![];
    for (i, edits) in plan.edits.iter().take(stage).enumerate() {
        let change = nav
            .commit(edits)
            .map_err(|e| format!("Edit {}: {e:?}", i + 1))?;
        updates.push(json!({"revision":change.stamp.scope.revision,"tiles":change.rebuilt}));
    }
    let request = Request {
        id: RequestId {
            entity: 1,
            generation: 1,
            sequence: stage as u64 + 1,
        },
        stamp: nav.stamp(),
        start: plan.start,
        goal: plan.goal,
        eligible_tick: 0,
        budget: plan.budget,
    };
    if let [op, path, count, delivery] = mode
        && op == "group"
    {
        let mut result = routes::run(&nav, request, path, count.parse()?, delivery)?;
        result["stage"] = json!(stage);
        result["updates"] = json!(updates);
        return Ok(result);
    }
    let mut save = None;
    let mut search = match mode {
        [op, path] if op == "resume" => {
            let checkpoint: Checkpoint = read(path, 4096)?;
            if checkpoint.request != request {
                return Err("Checkpoint differs from the selected route or terrain".into());
            }
            nav.restore(checkpoint)
                .map_err(|e| format!("Restore: {e:?}"))?
        }
        [] => nav.begin(request).map_err(|e| format!("Begin: {e:?}"))?,
        [op, n, path] if op == "save" => {
            let slices = n.parse::<u32>()?;
            if slices == 0 || slices >= plan.budget.expansions {
                return Err("Expected an in-progress slice count".into());
            }
            save = Some((u64::from(slices), path));
            nav.begin(request).map_err(|e| format!("Begin: {e:?}"))?
        }
        _ => return Err(
            "Expected save SLICES NEW_FILE, resume FILE or group FILE WORKERS direct|reverse|late"
                .into(),
        ),
    };
    let mut ticks = search.next_tick().ok_or("Expected a pending route")?;
    while let Some(tick) = search.next_tick() {
        if let Some((stop, path)) = save
            && tick == stop
        {
            let checkpoint = search.checkpoint().ok_or("Missing pending route")?;
            write_new(Path::new(path), &serde_json::to_value(checkpoint)?)?;
            break;
        }
        search
            .advance(&nav, tick)
            .map_err(|e| format!("Advance: {e:?}"))?;
        ticks = tick + 1;
    }
    if save.is_some() && !matches!(search.status(), SearchStatus::Pending) {
        return Err("Route ended before requested checkpoint".into());
    }
    let mut result = json!({
        "version":1,"ok":true,"stage":stage,"request":request,"updates":updates,"ticks":ticks,
        "expanded":search.expanded()
    });
    describe(&mut result, search.status())?;
    Ok(result)
}

fn describe(result: &mut Value, status: &SearchStatus) -> Result<()> {
    match status {
        SearchStatus::Found(path) => {
            result["status"] = json!("found");
            result["steps"] = json!(path.steps);
            result["waypoints"] = json!(path.waypoints);
        }
        SearchStatus::Pending => result["status"] = json!("pending"),
        SearchStatus::Unreachable => result["status"] = json!("unreachable"),
        SearchStatus::Limited(reason) => {
            result["status"] = json!("limited");
            result["reason"] = json!(reason);
        }
        SearchStatus::Invalidated { .. } => {
            return Err("The navigation version changed during the query".into());
        }
    }
    Ok(())
}
