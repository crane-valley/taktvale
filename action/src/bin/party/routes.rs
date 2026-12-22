//! A group inherits the plan's terrain, stage and path budget.
use super::*;
use taktvale_action::navigation::jobs::{self, Delivery};

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Participant {
    entity: u32,
    start: Point,
    goal: Point,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Group {
    version: u32,
    participants: Vec<Participant>,
}

pub(super) fn run(nav: &Nav, base: Request, path: &str, count: u8, mode: &str) -> Result<Value> {
    let bytes = document(path, 16 * 1024)?;
    let input: Group = serde_json::from_slice(&bytes)?;
    if serde_json::from_slice::<Value>(&bytes)? != json!(input) {
        return Err("Expected named route participants".into());
    }
    if input.version != 1 {
        return Err("Expected route group version 1".into());
    }
    let delivery = match mode {
        "direct" => Delivery::Direct,
        "reverse" => Delivery::Reverse,
        "late" => Delivery::Late,
        _ => return Err("Use direct, reverse or late".into()),
    };
    let requests = input
        .participants
        .into_iter()
        .map(|p| Request {
            id: RequestId {
                entity: u64::from(p.entity),
                ..base.id
            },
            start: p.start,
            goal: p.goal,
            ..base
        })
        .collect::<Vec<_>>();
    let (finished, work) = jobs::group(nav, &requests, count, delivery)?;
    let mut routes = Vec::with_capacity(finished.len());
    for route in finished {
        let mut row = json!({"id":route.id,"ticks":route.slices,"expanded":route.expanded});
        describe(&mut row, &route.status)?;
        routes.push(row);
    }
    Ok(json!({
        "version":1,"ok":true,"stamp":nav.stamp(),"budget":base.budget,"routes":routes,
        "workers":count,"delivery":delivery,"navigation":work
    }))
}
