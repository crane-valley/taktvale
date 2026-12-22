use crate::{
    mesh::Mesh,
    scene::Scene,
    session::Session,
    vector::{V, Y},
};
#[path = "../../src/expedition/strokes.rs"]
mod strokes;
use strokes::{grid, outline};

const INK: u32 = 0x102929;
const CREAM: u32 = 0xfff3d3;
const GOLD: u32 = 0xf8c773;
const MINT: u32 = 0xa4e6bf;

struct Panel {
    mesh: Mesh,
    scale: f32,
}

impl Panel {
    fn face(&mut self, points: [[f32; 2]; 3], colour: u32, alpha: f32) {
        let c = V::rgb(colour);
        for [x, y] in points {
            self.mesh
                .vertex(V(x * self.scale, y * self.scale, 0.), Y, c, alpha);
        }
    }
    fn quad(&mut self, [a, b, c, d]: [[f32; 2]; 4], colour: u32, alpha: f32) {
        self.face([a, b, c], colour, alpha);
        self.face([a, c, d], colour, alpha);
    }
    fn rect(&mut self, [x, y, w, h]: [f32; 4], c: u32, a: f32) {
        self.quad([[x, y], [x + w, y], [x + w, y + h], [x, y + h]], c, a);
    }
    fn plaque(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.rect([x + 7., y, w - 14., h], INK, 0.90);
        for (p, d) in [(x + 7., -7.), (x + w - 7., 7.)] {
            self.quad(
                [[p, y], [p + d, y + 7.], [p + d, y + h - 7.], [p, y + h]],
                INK,
                0.90,
            );
        }
    }
    fn line(&mut self, [x, y]: [f32; 2], [u, v]: [f32; 2], width: f32, c: u32) {
        let (dx, dy) = (u - x, v - y);
        let t = width * 0.5 / dx.hypot(dy).max(0.0001);
        let (a, b) = (dx * t, dy * t);
        let (x, y, u, v) = (x - a * 0.64, y - b * 0.64, u + a * 0.64, v + b * 0.64);
        self.quad(
            [
                [x - b, y + a],
                [x + b, y - a],
                [u + b, v - a],
                [u - b, v + a],
            ],
            c,
            1.,
        );
    }
    fn text(&mut self, x: f32, y: f32, h: f32, label: &str, c: u32) {
        let unit = h / 12.;
        for (i, ch) in label.chars().enumerate() {
            for path in outline(ch.to_ascii_uppercase()).split_ascii_whitespace() {
                let mut last = None;
                for pair in path.as_bytes().as_chunks::<2>().0 {
                    let point = [
                        x + (i as f32 * 11.7 + grid(pair[0])) * unit,
                        y + grid(pair[1]) * unit,
                    ];
                    if let Some(p) = last {
                        self.line(p, point, (h * 0.126).max(1.3), c);
                    }
                    last = Some(point)
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct PartyBadge {
    pub port: u16,
    pub host: bool,
    pub waiting: bool,
    pub guide: bool,
}

pub fn draw(game: &Session<'_>, scene: &Scene, seat: Option<u8>, paused: bool) -> Mesh {
    with_party(game, scene, seat, paused, None)
}

pub fn with_party(
    game: &Session<'_>,
    scene: &Scene,
    seat: Option<u8>,
    paused: bool,
    party: Option<PartyBadge>,
) -> Mesh {
    if !scene.overlay {
        return Mesh::default();
    }
    let [width, height] = scene.size.map(|v| v as f32);
    let scale = (width / 1280.).min(height / 720.);
    let mut p = Panel {
        mesh: Mesh::default(),
        scale,
    };
    let (w, h) = (width / scale, height / scale);
    let state = &game.world.state;
    let built = state.supplies.built_by.is_some();
    let felled = state.supplies.felled_by.is_some();
    let success = game.mission_complete() && state.goals_met();
    let lost = state
        .fire
        .is_some_and(|f| f.exposed_at.iter().any(Option::is_some));
    p.plaque(24., 24., 320., 78.);
    let (x, y) = (63., 63.);
    p.quad(
        [[x, y - 26.], [x + 22., y], [x, y + 26.], [x - 22., y]],
        GOLD,
        1.,
    );
    for i in 0..3 {
        let r = 6. + i as f32 * 2.7;
        let top = y - 17. + i as f32 * 6.5;
        p.face([[x, top], [x - r, top + 12.], [x + r, top + 12.]], INK, 1.);
    }
    p.rect([x - 1.5, y + 5., 3., 9.], INK, 1.);
    p.text(101., 42., 14., scene.title.as_str(), CREAM);
    let status = if game.done() && !game.mission_complete() {
        "TAKE END"
    } else if game.done() {
        if success { "COMPLETE" } else { "STOPPED" }
    } else if let Some(badge) = party {
        if badge.waiting {
            "LOBBY"
        } else if badge.guide {
            "ASSIST"
        } else {
            "LIVE"
        }
    } else if paused {
        "PAUSED"
    } else if seat.is_some() {
        "PLAY"
    } else {
        "GUIDE"
    };
    p.text(
        101.,
        72.,
        11.,
        &format!("{status} / {}-{}", game.tick(), game.end),
        GOLD,
    );
    p.rect(
        [
            32.,
            99.,
            304. * game.tick() as f32 / game.end.max(1) as f32,
            3.,
        ],
        MINT,
        1.,
    );
    p.plaque(w - 318., 24., 294., 78.);
    let delivery = state.hauling.and_then(|stock| {
        if let Some(n) = seat
            && stock.carried[usize::from(n - 1)] > 0
        {
            Some("UNLOAD AT DEPOT")
        } else if stock.at_log > 0 {
            Some("LOAD AT THE LOG")
        } else if stock.carried.iter().any(|&count| count > 0) {
            Some("UNLOAD AT DEPOT")
        } else {
            None
        }
    });
    let next = if game.done() && success && state.fire.is_some() {
        "CAMP IS SAFE"
    } else if !felled {
        "FELL THE FIR"
    } else if !built && state.hauling.is_some() && state.supplies.timber < game.world.price {
        delivery.unwrap_or("NOT ENOUGH WOOD")
    } else if !built {
        "BUILD A SHELTER"
    } else if lost {
        "COLD EXPOSURE"
    } else if state.fire.is_some_and(|f| !f.lit(state.tick)) {
        if state.supplies.timber > 0 {
            "TEND THE FIRE"
        } else {
            delivery.unwrap_or("OUT OF WOOD")
        }
    } else if !state.arrived {
        "GUIDE THE FOX"
    } else {
        "FOX AT HOME"
    };
    p.text(w - 296., 42., 13., next, CREAM);
    let price = if built && state.fire.is_some() {
        format!("WOOD {}  /  TEND 1", state.supplies.timber)
    } else {
        format!(
            "WOOD {}  /  COST {}",
            state.supplies.timber, game.world.price
        )
    };
    p.text(w - 296., 72., 11., &price, if built { MINT } else { GOLD });
    if let (Some(rule), Some(fire)) = (game.world.survival, state.fire) {
        let x = w - 318.;
        p.plaque(x, 112., 294., 102.);
        let left = fire.burn_until.saturating_sub(state.tick);
        let note = if game.mission_complete() {
            if lost {
                String::from("EXPOSED")
            } else {
                String::from("FINAL WARMTH")
            }
        } else if state.tick < rule.cold_from {
            format!("COLD IN {}", rule.cold_from - state.tick)
        } else if left > 0 {
            format!("FIRE {left} TICKS")
        } else {
            String::from("FIRE OUT")
        };
        p.text(
            x + 22.,
            128.,
            11.,
            &note,
            if lost { 0xff9566 } else { GOLD },
        );
        if !game.done() {
            p.text(x + 201., 128., 10., "WARMTH", MINT);
        }
        for i in 0..4 {
            let px = x + 22. + i as f32 * 65.;
            let amount = f32::from(fire.warmth[i]) / f32::from(rule.warmth_max);
            let color = if fire.exposed_at[i].is_some() {
                0xff9566
            } else if amount <= 0.5 {
                GOLD
            } else {
                MINT
            };
            p.text(px, 156., 11., &format!("P{}", i + 1), color);
            p.rect([px, 180., 48., 7.], 0x496566, 1.);
            if amount > 0. {
                p.rect([px, 180., 48. * amount, 7.], color, 1.);
            }
        }
    }
    if let Some(stock) = state.hauling {
        let x = 24.;
        p.plaque(x, 112., 320., 84.);
        p.text(
            x + 20.,
            128.,
            11.,
            &format!("LOG {}  /  DEPOT {}", stock.at_log, state.supplies.timber),
            CREAM,
        );
        for (i, carried) in stock.carried.iter().enumerate() {
            let n = i as u8 + 1;
            let colour = if seat == Some(n) { GOLD } else { MINT };
            p.text(
                x + 20. + i as f32 * 72.,
                160.,
                11.,
                &format!("P{n} {carried}"),
                colour,
            );
        }
    }
    let y = h - 64.;
    p.plaque(24., y, 276., 40.);
    if let Some(message) = seat.and_then(|n| game.notice(n)) {
        let width = message.len() as f32 * 12. + 36.;
        let x = (w - width) * 0.5;
        p.plaque(x, y - 54., width, 38.);
        p.text(x + 18., y - 41., 12., message, GOLD);
    }
    let slot = seat
        .map(|s| format!("SEAT {s}"))
        .unwrap_or_else(|| "GUIDED".into());
    let label = if let Some(badge) = party {
        let role = if badge.host { "HOST" } else { "GUEST" };
        format!("{slot} / {role} {}", badge.port)
    } else {
        format!("{slot} / 1-4 SELECT")
    };
    p.text(44., y + 14., 11., &label, CREAM);
    let help = if let Some(badge) = party {
        if badge.waiting {
            "WAITING FOR PARTY    ESC LEAVE"
        } else if game.done() {
            "V VIEW    P ROUTE    ESC EXIT"
        } else if game.world.survival.is_some() {
            "WASD MOVE   F FELL   B BUILD   T TEND   SPACE ASSIST"
        } else {
            "WASD MOVE   F FELL   B BUILD   SPACE ASSIST"
        }
    } else if game.done() {
        "R RESTART    ESC EXIT"
    } else if seat.is_some() && game.world.survival.is_some() {
        if paused {
            "WASD STEP   F FELL   B BUILD   T TEND   SPACE PLAY"
        } else {
            "WASD MOVE   F FELL   B BUILD   T TEND   SPACE PAUSE"
        }
    } else if seat.is_some() {
        if paused {
            "WASD STEP    F FELL    B BUILD    SPACE PLAY"
        } else {
            "WASD MOVE    F FELL    B BUILD    SPACE PAUSE"
        }
    } else {
        if paused {
            "SPACE PLAY    N STEP    V VIEW    P ROUTE    H HUD"
        } else {
            "SPACE PAUSE    N STEP    V VIEW    P ROUTE    H HUD"
        }
    };
    let active_seat = party.map_or(seat.is_some(), |p| !p.waiting);
    let help = if state.hauling.is_some() && !game.done() && active_seat {
        let move_key = if paused && party.is_none() {
            "STEP"
        } else {
            "MOVE"
        };
        let fire = if state.fire.is_some() {
            "   T TEND"
        } else {
            ""
        };
        let space = if party.is_some() {
            "ASSIST"
        } else if paused {
            "PLAY"
        } else {
            "PAUSE"
        };
        std::borrow::Cow::Owned(format!(
            "WASD {move_key}   F FELL   G HAUL   B BUILD{fire}   SPACE {space}"
        ))
    } else {
        std::borrow::Cow::Borrowed(help)
    };
    let span = help.len() as f32 * 11. + 29.;
    p.plaque(w - span - 24., y, span, 40.);
    p.text(w - span - 7., y + 14., 11., &help, MINT);
    p.mesh
}
