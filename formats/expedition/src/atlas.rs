//! A self-contained field guide derived from a verified campaign replay.
use super::{Result, Value, json, trip};
use std::collections::BTreeSet;
use taktvale_action::frontier::{
    Effect, Events, Game, Kind, Land, M, Stage,
    campaign::{Book, Leg, Progress},
};

pub(super) const MAX_PAGE: usize = 8 * 1024 * 1024;
const SAMPLES: u32 = 720;
const GRID: i32 = 192;

#[derive(Default)]
struct Extent {
    low: [i32; 2],
    high: [i32; 2],
}

impl Extent {
    fn include(&mut self, point: [i32; 2]) {
        for (i, v) in point.into_iter().enumerate() {
            self.low[i] = self.low[i].min(v);
            self.high[i] = self.high[i].max(v);
        }
    }
}

#[derive(Default)]
struct Track {
    extent: Extent,
    boundary: u32,
    step: u32,
    end: u32,
    frames: Vec<Value>,
    marks: Vec<Value>,
    sites: BTreeSet<usize>,
    phases: BTreeSet<u8>,
    first_strike: bool,
    first_wound: bool,
    first_down: bool,
}

impl Track {
    fn note(&mut self, kind: &str, seat: Option<u8>, site: Option<usize>) {
        self.marks
            .push(json!({"frame":self.frames.len(),"boundary":self.boundary,"kind":kind,"seat":seat,"site":site}));
    }

    fn observe(&mut self, game: &Game, events: &Events) {
        let s = game.state();
        let fight = game.hunt().state();
        let boss = fight.boss;
        if s.stage != Stage::Encounter {
            for p in s.team {
                self.extent.include(p.at.map(|v| v.div_euclid(M)));
            }
        }
        self.boundary = s.tick;
        let before = self.marks.len();
        if s.tick == 0 {
            self.note("departure", None, None)
        }
        for action in &events.actions {
            let label = match action.effect {
                Effect::Gathered => "gather",
                Effect::Forged => "gear",
                Effect::Built => "hearth",
                Effect::Entered => "enter",
                Effect::Delivered => "delivery",
                _ => continue,
            };
            if let Some(i) = action.site
                && self.sites.insert(i)
            {
                self.note(label, Some(action.slot), Some(i));
            }
        }
        if let Some(slot) = events.frozen {
            self.note("frozen", Some(slot), None);
        }
        if let Some(combat) = &events.combat {
            if let Some(rotation) = boss.rotation
                && rotation.phase > 0
                && self.phases.insert(rotation.phase)
            {
                self.note("shift", None, None);
            }
            for hit in &combat.strikes {
                if hit.attacker < 4 && !self.first_strike {
                    self.note("strike", Some(hit.attacker), None);
                    self.first_strike = true;
                }
                if hit.target < 4 && !self.first_wound {
                    self.note("wound", Some(hit.target), None);
                    self.first_wound = true;
                }
            }
            if let Some(&slot) = combat.down.first()
                && !self.first_down
            {
                self.note("down", Some(slot), None);
                self.first_down = true;
            }
            if combat.defeat {
                self.note("victory", None, None)
            }
        }
        if events.returned {
            self.note("return", None, None)
        }
        if s.tick == self.end && !matches!(s.stage, Stage::Won | Stage::Frozen) {
            self.note("budget", None, None);
        }
        if self.marks.len() == before && s.tick != self.end && !s.tick.is_multiple_of(self.step) {
            return;
        }
        // Keep arena coordinates separate from valley positions, which pause during a hunt.
        let arena = s.stage == Stage::Encounter;
        let team: [_; 4] = std::array::from_fn(|i| {
            let actor = s.team[i];
            let member = fight.members[i];
            let [x, _, z] = member.body.feet().world();
            let loc = if arena {
                [x, z]
            } else {
                actor.at.map(i64::from)
            };
            [
                loc[0],
                loc[1],
                i64::from(actor.warmth),
                i64::from(member.hp),
            ]
        });
        self.frames
            .push(json!({"t":s.tick,"stage":s.stage,"party":team,
            "camp":s.camp,
            "boss":arena.then(||json!({"at":[boss.at[0],boss.at[2]],"hp":boss.hp,
                "phase":boss.rotation.map_or(0,|r|r.phase)}))}));
    }
}

fn terrain(land: &Land, mut extent: Extent) -> Value {
    for site in &land.sites {
        extent.include(site.at);
    }
    let Extent { mut low, mut high } = extent;
    let focus = [low, high];
    let radius = 64 * land.radius;
    let pad = (high[0] - low[0])
        .max(high[1] - low[1])
        .div_euclid(2)
        .max(34);
    let mut dims = [0; 2];
    let mut stride = 1;
    for i in 0..2 {
        low[i] = (low[i] - pad).max(-radius);
        high[i] = (high[i] + pad).min(radius + 63);
        stride = stride.max((high[i] - low[i] + GRID - 1) / GRID);
    }
    for i in 0..2 {
        dims[i] = (high[i] - low[i]) / stride + 1;
    }
    let [cols, rows] = dims;
    let mut elevation = Vec::with_capacity((cols * rows) as usize);
    for z in 0..rows {
        for x in 0..cols {
            elevation.push(
                land.surface([low[0] + stride * x, low[1] + stride * z])
                    .height_cm,
            );
        }
    }
    json!({"focus":focus,"low":low,"high":high,"cols":cols,"rows":rows,"stride":stride,
           "cm":elevation,"sites":land.sites,"props":land.props,"den":land.landmark(Kind::Den)})
}

fn map(leg: &Leg, book: &Book) -> Result<Value> {
    let chapter = book
        .definition()
        .chapters
        .iter()
        .find(|c| c.id == leg.chapter)
        .ok_or("unknown_chapter")?;
    let save = leg.save.expedition();
    let origin = save.mission.spawn[0];
    let mut track = Track {
        extent: Extent {
            low: origin,
            high: origin,
        },
        step: save.tick.div_ceil(SAMPLES).max(1),
        end: save.tick,
        ..Track::default()
    };
    track.observe(leg.start.verify()?.game(), &Events::default());
    let (end, track) = leg.save.verify_with(track, Track::observe)?;
    let m = end.game().mission();
    let grid = terrain(&m.land, track.extent);
    Ok(
        json!({"chapter":chapter,"map":grid,"frames":track.frames,"marks":track.marks,
            "step":track.step,"ticks":save.tick,"guardian_hp":m.boss.health,
            "trace":save.trace,"state":save.state,"world":leg.save.summary(),
            "stage":end.game().state().stage,"remaining":end.game().report()["remaining"]}),
    )
}

pub(super) fn render(
    book: &Book,
    id: &str,
    route: &str,
    portable: bool,
) -> Result<(Vec<u8>, Value)> {
    if route.len() > taktvale_action::frontier::campaign::MAX_CHAPTERS * 25 {
        return Err("expected_route");
    }
    let run = Progress::new(book).rehearse(route)?;
    // A failed leg can leave a requested suffix unplayed. Only confirmed
    // chapter IDs may appear in the suggested player commands.
    let mut played = Vec::with_capacity(run.legs.len());
    let mut visits = Vec::with_capacity(run.legs.len());
    let mut index = Vec::with_capacity(run.legs.len());
    for leg in &run.legs {
        played.push(leg.chapter.as_str());
        let mut data = map(leg, book)?;
        data["route"] = json!(played.join(","));
        let frames = data["frames"].as_array().unwrap();
        let marks = data["marks"].as_array().unwrap();
        index.push(
            json!({"id":leg.chapter,"stage":data["stage"],"boundary":data["ticks"],
            "route":data["route"], "moments":marks,
            "frames":frames.len(),"events":marks.len(),
            "state":data["state"],"trace":data["trace"]}),
        );
        visits.push(data);
    }
    let payload = json!({"version":1,"metre":M,"file_blake3_256":id,"route":played.join(","),
        "visits":visits,"outcome":run.report})
    .to_string();
    // Keep titles and IDs as inert JSON even when they contain HTML end tags.
    let escaped = payload
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    let (kind, product, scene) = if portable {
        ("Game", "--game game.tvg", "")
    } else {
        ("Book", "--book campaign.tvb", " --scene trail.json")
    };
    let player = include_str!("atlas/player.js")
        .replacen("__PRODUCT_SELECT__", product, 1)
        .replacen("__SCENE_SELECT__", scene, 1)
        .replacen("__FILE_KIND__", kind, 1);
    let page = include_str!("atlas.html")
        .replacen("__STYLE__", include_str!("atlas/style.css"), 1)
        .replacen("__CHART__", include_str!("atlas/chart.js"), 1)
        .replacen("__PLAYER__", &player, 1)
        .replace("\r\n", "\n")
        .replacen("__TRIP_DATA__", &escaped, 1)
        .into_bytes();
    if page.len() > MAX_PAGE {
        return Err("atlas_limit");
    }
    let summary = json!({"version":1,"campaign":book.id(),"file_blake3_256":id,
        "ok":run.report["ok"],"complete":run.report["complete"],"head":run.report["head"],
        "visits":index,"html_blake3_256":trip::identity(&page),"bytes":page.len()});
    Ok((page, summary))
}
