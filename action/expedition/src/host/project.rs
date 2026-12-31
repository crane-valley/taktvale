use super::*;
use serde_json::{Value, json};
use taktvale_host::project::{Failure, Proposal, View};

impl Proposal for Recording {
    type World = Timeline;
    const GAME: &'static str = "emberford";

    fn journal(&self) -> Result<Log, Failure> {
        self.restore()
            .map_err(|_| Failure::Source("invalid_recording"))
    }

    fn view(log: &Log) -> View {
        let placement = log.world().placed().map(|world| {
            let origin = world.anchor().origin();
            json!({
                "anchor":{"region":origin.region(),"local":origin.local()},
                "first_tick":world.first_tick().0.to_string(),
                "world_tick":world.world_tick().0.to_string()
            })
        });
        let game = log.world().game();
        View {
            state: game.digest(),
            trace: Some(game.trace()),
            native: json!({
                "kind":"tick", "mission":game.mission().digest(), "rules":game.mission().rules,
                "placement":placement, "stage":game.state().stage,
                "wildlife_tick":game.wildlife().tick(), "combat_tick":game.hunt().state().tick
            }),
        }
    }

    fn effects(stored: &Log, proposed: &Log) -> Result<Value, &'static str> {
        Ok(json!({"turns":proposed.position().at - stored.position().at}))
    }
}
