use super::Playback;
use taktvale_action::{frontier::Stage, hunt::Pattern};
use taktvale_bellback::{
    battle::models::TINT,
    math::{V, Y},
    mesh::Mesh,
};
#[path = "../../src/expedition/shell/panel.rs"]
mod panel;
use panel::Panel;
pub(crate) mod road;
mod trail;

const INK: u32 = 0x131c2b;
const GOLD: u32 = 0xffc757;
const CREAM: u32 = 0xfff4d2;
const JADE: u32 = 0x7edac2;
const RED: u32 = 0xfa7154;

fn bar(p: &mut Panel, r: [f32; 4], amount: f32, colour: u32) {
    p.rect(r, 0x627382, 0.55);
    let [x, y, w, h] = r;
    if amount > 0. {
        p.rect([x, y, w * amount.min(1.), h], colour, 1.);
    }
}

fn gem(p: &mut Panel, x: f32, y: f32, r: f32, c: u32) {
    p.quad(
        [[x, y - r], [x + r * 0.72, y], [x, y + r], [x - r * 0.72, y]],
        c,
        1.,
    );
    p.face(
        [[x, y - r + 2.], [x, y + 2.], [x - r * 0.52, y]],
        CREAM,
        0.86,
    );
}

#[derive(Clone, Copy)]
pub struct Party {
    pub players: u8,
    pub guide: bool,
    pub waiting: bool,
    pub ended: bool,
}

#[derive(Clone, Copy)]
pub enum Driver {
    Replay,
    Solo { guide: bool },
    Party(Party),
}

impl Driver {
    fn handoff(self) -> &'static str {
        let guide = match self {
            Self::Solo { guide } => guide,
            Self::Party(party) => party.guide,
            Self::Replay => return "",
        };
        if guide { "G TAKE CONTROL" } else { "G GUIDE" }
    }
}

struct SettingsPanel {
    panel: Panel,
    left: f32,
    top: f32,
}

impl SettingsPanel {
    fn new([width, height]: [u32; 2]) -> Self {
        let scale = (width as f32 / 1280.)
            .min(height as f32 / 720.)
            .max(f32::EPSILON);
        Self {
            panel: Panel {
                mesh: Mesh::default(),
                scale,
            },
            left: (width as f32 / scale - 1280.) * 0.5,
            top: (height as f32 / scale - 720.) * 0.5,
        }
    }
}

impl crate::player_services::Canvas for SettingsPanel {
    fn fill(&mut self, [x, y, w, h]: [f32; 4], colour: u32, alpha: f32) {
        self.panel
            .rect([x + self.left, y + self.top, w, h], colour, alpha)
    }
    fn label(&mut self, x: f32, y: f32, h: f32, text: &str, colour: u32) {
        self.panel
            .text(x + self.left, y + self.top, h, text, colour)
    }
}

pub(crate) fn settings(menu: &crate::player_services::Menu, size: [u32; 2]) -> Mesh {
    let mut overlay = SettingsPanel::new(size);
    menu.draw(&mut overlay);
    overlay.panel.mesh
}

#[test]
fn settings_stay_centred_without_stretching() {
    for [w, h] in [[3440, 1440], [720, 1280], [1280, 720]] {
        let view = SettingsPanel::new([w, h]);
        assert!(((view.left + 640.) * view.panel.scale - w as f32 / 2.).abs() < 0.01);
        assert!(((view.top + 360.) * view.panel.scale - h as f32 / 2.).abs() < 0.01);
        assert!(view.left >= 0. && view.top >= 0.);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Hints<'a> {
    pub visible: bool,
    pub keys: crate::player_services::Legend<'a>,
}

impl Hints<'_> {
    fn line(
        self,
        panel: &mut Panel,
        [x, y]: [f32; 2],
        height: f32,
        width: f32,
        text: &str,
        colour: u32,
    ) {
        let label = self.keys.text(text);
        panel.text(
            x,
            y,
            height.min(width / label.len().max(1) as f32),
            &label,
            colour,
        );
    }
}

pub fn draw(
    play: &Playback,
    seat: usize,
    size: [u32; 2],
    paused: bool,
    hints: bool,
    status: (Driver, f32),
) -> Mesh {
    draw_bound(
        play,
        seat,
        size,
        paused,
        Hints {
            visible: hints,
            keys: Default::default(),
        },
        status,
    )
}

pub(crate) fn draw_bound(
    play: &Playback,
    seat: usize,
    size: [u32; 2],
    paused: bool,
    hints: Hints<'_>,
    status: (Driver, f32),
) -> Mesh {
    let (driver, _) = status;
    let game = play.trip.game();
    let [width, height] = size.map(|i| i as f32);
    let scale = (width / 1280.).min(height / 720.);
    let (w, h) = (width / scale, height / scale);
    let mut p = Panel {
        mesh: Mesh::default(),
        scale,
    };

    if game.state().stage != Stage::Encounter {
        return trail::draw(p, game, seat, [w, h], paused, hints, status);
    }
    let hunt = game.hunt();
    let fight = hunt.state();

    let x = w * 0.5 - 188.;
    p.plaque(x, 20., 376., 60.);
    gem(&mut p, x + 23., 43., 12., GOLD);
    p.text(x + 45., 34., 16., "BELLBACK", CREAM);
    let hp = format!("{} HP", fight.boss.hp);
    p.text(x + 355. - hp.len() as f32 * 14.7, 35., 15., &hp, GOLD);
    bar(
        &mut p,
        [x + 19., 60., 338., 6.],
        fight.boss.hp as f32 / game.mission().boss.health as f32,
        RED,
    );
    if let Some(plan) = &game.mission().boss.phases {
        let phase = fight.boss.rotation.map_or(0, |r| r.phase);
        for (i, shift) in plan.shifts.iter().enumerate() {
            let ratio = shift.at_hp as f32 / game.mission().boss.health as f32;
            let colour = if i < usize::from(phase) { GOLD } else { CREAM };
            p.rect([x + 18. + 338. * ratio, 58., 2., 10.], colour, 1.);
        }
        if phase > 0 && fight.boss.hp > 0 {
            p.plaque(x, 86., 87., 32.);
            p.text(x + 9., 97., 10., &format!("PHASE {phase}"), GOLD);
        }
    }
    if fight.boss.hp == 0 {
        p.plaque(x + 97., 86., 182., 32.);
        p.text(x + 121., 96., 12., "SEAL SECURED", GOLD);
    } else if let Some(cast) = fight.boss.cast {
        let attack = hunt.pattern(cast.index);
        let elapsed = fight.tick.saturating_sub(1).saturating_sub(cast.start);
        let name = match attack.kind {
            Pattern::Sweep => "SWEEP",
            Pattern::Crash => "CRASH",
            Pattern::Ripple => "RIPPLE",
        };
        if elapsed < u32::from(attack.windup) + u32::from(attack.active) {
            let active = elapsed >= u32::from(attack.windup);
            let c = if active { RED } else { GOLD };
            p.plaque(x + 93., 86., 190., 32.);
            p.text(x + 108., 96., 12., name, c);
            bar(
                &mut p,
                [x + 190., 99., 75., 6.],
                elapsed as f32 / attack.windup as f32,
                c,
            );
        }
    }
    p.plaque(22., 20., 159., 100.);
    for (slot, member) in fight.members.iter().enumerate() {
        let row = 37. + slot as f32 * 20.;
        if matches!(driver, Driver::Party(s) if s.players & (1 << slot) != 0) {
            p.rect([72., row, 4., 5.], JADE, 1.);
        }
        if seat == slot {
            gem(&mut p, 37., row + 3., 6., GOLD)
        }
        p.text(50., row - 3., 11., &format!("P{}", slot + 1), TINT[slot]);
        bar(
            &mut p,
            [82., row, 83., 5.],
            member.hp as f32 / 100.,
            TINT[slot],
        );
    }
    let hero = &fight.members[seat];
    p.plaque(22., h - 95., 294., 72.);
    gem(&mut p, 44., h - 73., 10., TINT[seat]);
    p.text(
        62.,
        h - 80.,
        14.,
        &format!("P{}    {} HP", seat + 1, hero.hp),
        CREAM,
    );
    let label = if hero.hp == 0 {
        "DOWN"
    } else if fight.tick < hero.dodge_until {
        "DODGE"
    } else if let Some(s) = hero.swing {
        if s.heavy { "HEAVY" } else { "LIGHT" }
    } else {
        "READY"
    };
    p.text(242., h - 79., 12., label, GOLD);
    bar(
        &mut p,
        [39., h - 54., 260., 7.],
        hero.hp as f32 / 100.,
        JADE,
    );
    bar(
        &mut p,
        [39., h - 42., 260., 5.],
        hero.stamina as f32 / 100.,
        GOLD,
    );

    let state = match driver {
        Driver::Party(s) if s.ended || game.finished() => "END",
        Driver::Party(s) if s.waiting => "LOBBY",
        Driver::Party(s) if s.guide => "GUIDE",
        Driver::Party(_) => "LIVE",
        _ if game.finished() => "END",
        _ if paused => "PAUSE",
        Driver::Solo { guide: true } => "GUIDE",
        Driver::Solo { guide: false } => "PLAY",
        Driver::Replay => "REPLAY",
    };
    p.plaque(w - 210., 20., 188., 40.);
    p.text(w - 194., 34., 12., state, if paused { GOLD } else { JADE });
    p.text(w - 117., 34., 12., &format!("T{}", play.boundary()), CREAM);
    if let Driver::Party(s) = driver {
        p.plaque(w - 210., 68., 188., 32.);
        let msg = if s.waiting {
            "WAITING FOR PARTY".to_owned()
        } else if s.ended {
            "SESSION ENDED".to_owned()
        } else {
            format!("{} LINKED", s.players.count_ones())
        };
        p.text(w - 194., 80., 10., &msg, GOLD);
    }
    if hints.visible {
        let x = w - 474.;
        match driver {
            Driver::Replay => {
                p.plaque(x, h - 54., 452., 32.);
                hints.line(
                    &mut p,
                    [x + 21., h - 42.],
                    11.,
                    410.,
                    "TAB PLAY / PAUSE   LEFT / RIGHT STEP",
                    CREAM,
                );
            }
            Driver::Solo { .. } | Driver::Party(_) => {
                p.plaque(x, h - 95., 452., 72.);
                hints.line(
                    &mut p,
                    [x + 21., h - 80.],
                    12.,
                    410.,
                    "WASD MOVE   J LIGHT   K HEAVY",
                    CREAM,
                );
                let movement = if matches!(driver, Driver::Solo { .. }) {
                    "SHIFT DODGE  SPACE JUMP  TAB PAUSE"
                } else {
                    "SHIFT DODGE   SPACE JUMP"
                };
                hints.line(&mut p, [x + 21., h - 60.], 12., 410., movement, GOLD);
                let keys = format!("{}   H HELP   ESC SAVE", driver.handoff());
                hints.line(&mut p, [x + 21., h - 40.], 10., 410., &keys, JADE);
            }
        }
    }
    p.mesh
}
