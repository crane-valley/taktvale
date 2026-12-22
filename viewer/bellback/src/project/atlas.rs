//! Plot admitted valley positions. The four valley tracks stand still during the fight.
use super::Expedition;
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use taktvale_action::frontier::{Game, M, Mission, Save};
use taktvale_bellback::journey;

#[derive(Default)]
pub struct Track {
    keys: Vec<(u32, [i32; 2])>,
    velocity: Option<[i64; 2]>,
}

impl Track {
    fn step(&mut self, t: u32, at: [i32; 2]) {
        if let Some(&(_, last)) = self.keys.last() {
            let delta = std::array::from_fn(|i| i64::from(at[i]) - i64::from(last[i]));
            if self.velocity == Some(delta) {
                self.keys.pop();
            }
            self.velocity = Some(delta);
        }
        self.keys.push((t, at));
    }
}

pub fn tracks(save: &Save) -> Result<[Track; 4]> {
    let mut tracks: [Track; 4] = Default::default();
    let mut game = Game::new(save.mission.clone()).map_err(anyhow::Error::msg)?;
    let [lo, hi] = journey::extents(game.mission())?;
    for t in 0..=save.tick {
        if t > 0 {
            game.step(save.at(t - 1).map_err(anyhow::Error::msg)?)
                .map_err(anyhow::Error::msg)?;
        }
        for (i, traveler) in game.state().team.iter().enumerate() {
            ensure!(
                (0..2)
                    .all(|axis| ((lo[axis] - 16) * M..=(hi[axis] + 16) * M)
                        .contains(&traveler.at[axis])),
                "Traveler {i} left the camera terrain at boundary {t}"
            );
            tracks[i].step(t, traveler.at);
        }
    }
    ensure!(
        game.trace() == save.trace && game.digest() == save.state,
        "Trail replay diverged"
    );
    Ok(tracks)
}

fn terrain(mission: &Mission) -> Result<Value> {
    let [lo, hi] = journey::extents(mission)?;
    let [x, z] = lo.map(|n| n - 20);
    let [w, h] = [hi[0] + 21 - x, hi[1] + 21 - z];
    let mut rows = Vec::new();
    for j in z..z + h {
        let mut row = String::new();
        for i in x..x + w {
            let s = mission.land.surface([i, j]);
            row.push(if s.shore_cm <= 0 {
                '~'
            } else if s.shore_cm < 135 {
                '.'
            } else {
                char::from(b'a' + (s.height_cm.div_euclid(100) + 2).clamp(0, 18) as u8)
            });
        }
        rows.push(row);
    }
    Ok(json!({"x":x,"z":z,"w":w,"h":h,"rows":rows}))
}

pub fn page(project: &Expedition, tracks: [Track; 4], report: &Value) -> Result<String> {
    let mission = &project.take.local().mission;
    let data = json!({
        "report":report, "scale":M, "terrain":terrain(mission)?,
        "positions":tracks.map(|track| track.keys), "sites":mission.land.sites,
        "orders":mission.routes
    });
    let json = serde_json::to_string(&data)?.replace('<', "\\u003c");
    Ok(include_str!("index.html").replace("__ATLAS_DATA__", &json))
}
