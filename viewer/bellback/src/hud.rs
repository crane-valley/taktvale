use super::Playback;
use crate::{
    game_text::{Message as M, stroke_line},
    player_services::{Legend, Menu},
};
use taktvale_action::{frontier::Stage, hunt::Pattern};
use taktvale_bellback::{
    battle::models::TINT,
    math::{V, Y},
    mesh::Mesh,
};
#[path = "../../src/expedition/shell/panel.rs"]
mod panel;
use panel::Panel;
pub(crate) use panel::strokes;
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
    fn handoff(self) -> &'static M<'static> {
        match self {
            Self::Solo { guide: true } | Self::Party(Party { guide: true, .. }) => &M::Control,
            _ => &M::Guide,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Hints<'a> {
    pub visible: bool,
    pub menu: Option<&'a Menu>,
}

impl<'a> Hints<'a> {
    fn keys(self) -> Legend<'a> {
        self.menu.map(Menu::legend).unwrap_or_default()
    }

    fn step(self) -> [M<'static>; 2] {
        let keys = self.keys();
        [
            M::prompt(keys.key("TAB"), &M::PlayPause),
            M::prompt(keys.choose("← / →", "LT+LS / RS", "L2+L3 / R3"), &M::Step),
        ]
    }

    fn exit(self) -> M<'static> {
        let key = self.keys().key("F4");
        if !self.keys().is_gamepad() {
            M::prompt("ESC", &M::Save)
        } else {
            M::prompt(key, &M::SettingsExit)
        }
    }

    fn line(self, panel: &mut Panel, bounds: [f32; 4], row: &[M<'_>], colour: u32) {
        self.line_or(panel, bounds, row, colour, None);
    }

    fn line_or(
        self,
        panel: &mut Panel,
        [x, y, width, height]: [f32; 4],
        row: &[M<'_>],
        colour: u32,
        fallback: Option<&str>,
    ) {
        if let Some(ink) = self
            .menu
            .and_then(|menu| menu.ink(row, width, height * 1.32, panel.scale))
        {
            ink.paint([x, y + height * 0.5], |rect, alpha| {
                panel.rect(rect, colour, alpha)
            });
        } else {
            let label = match fallback {
                Some(id) => stroke_line(&[M::Literal(id)]),
                None => stroke_line(row),
            };
            let h = height.min(width / label.chars().count().max(1) as f32);
            panel.text(x, y + (height - h) * 0.5, h, &label, colour);
        }
    }
}

pub(crate) fn summary(play: &Playback, tag: &str) -> String {
    let game = play.trip.game();
    let camp = game.state().camp;
    match game.state().stage {
        Stage::Won => M::Delivered.render(tag),
        Stage::Frozen => M::PartyFrozen.render(tag),
        Stage::Encounter => {
            return M::Guardian {
                hp: &game.hunt().state().boss.hp.to_string(),
            }
            .render(tag)
            .into_owned();
        }
        Stage::Return => M::BringSeal.render(tag),
        Stage::Explore if camp.fire => M::Lit.render(tag),
        Stage::Explore if camp.gear => M::Equipped.render(tag),
        Stage::Explore => {
            return M::Supplies {
                wood: &camp.timber.to_string(),
                stone: &camp.stone.to_string(),
                berries: &camp.berries.to_string(),
            }
            .render(tag)
            .into_owned();
        }
    }
    .into_owned()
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
            menu: None,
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
    hints.line(&mut p, [x + 45., 34., 180., 16.], &[M::Boss], CREAM);
    let hp = fight.boss.hp.to_string();
    hints.line(
        &mut p,
        [x + 245., 35., 112., 15.],
        &[M::Health { hp: &hp }],
        GOLD,
    );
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
            hints.line(
                &mut p,
                [x + 9., 97., 69., 10.],
                &[M::Phase {
                    phase: &phase.to_string(),
                }],
                GOLD,
            );
        }
    }
    if fight.boss.hp == 0 {
        p.plaque(x + 97., 86., 182., 32.);
        hints.line(&mut p, [x + 111., 96., 154., 12.], &[M::Secured], GOLD);
    } else if let Some(cast) = fight.boss.cast {
        let attack = hunt.pattern(cast.index);
        let elapsed = fight.tick.saturating_sub(1).saturating_sub(cast.start);
        let name = match attack.kind {
            Pattern::Sweep => M::Sweep,
            Pattern::Crash => M::Crash,
            Pattern::Ripple => M::Ripple,
        };
        if elapsed < u32::from(attack.windup) + u32::from(attack.active) {
            let active = elapsed >= u32::from(attack.windup);
            let c = if active { RED } else { GOLD };
            p.plaque(x + 93., 86., 190., 32.);
            hints.line(&mut p, [x + 108., 96., 78., 12.], &[name], c);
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
    hints.line(
        &mut p,
        [62., h - 80., 145., 14.],
        &[M::Vitals {
            player: &(seat + 1).to_string(),
            hp: &hero.hp.to_string(),
        }],
        CREAM,
    );
    let label = if hero.hp == 0 {
        M::Down
    } else if fight.tick < hero.dodge_until {
        M::Dodge
    } else if let Some(s) = hero.swing {
        if s.heavy { M::Heavy } else { M::Light }
    } else {
        M::Ready
    };
    hints.line(&mut p, [212., h - 79., 89., 12.], &[label], GOLD);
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
        Driver::Party(s) if s.ended || game.finished() => M::End,
        Driver::Party(s) if s.waiting => M::Lobby,
        Driver::Party(s) if s.guide => M::Guide,
        Driver::Party(_) => M::Live,
        _ if game.finished() => M::End,
        _ if paused => M::Paused,
        Driver::Solo { guide: true } => M::Guide,
        Driver::Solo { guide: false } => M::Play,
        Driver::Replay => M::Replay,
    };
    p.plaque(w - 210., 20., 188., 40.);
    hints.line(
        &mut p,
        [w - 194., 34., 76., 12.],
        &[state],
        if paused { GOLD } else { JADE },
    );
    hints.line(
        &mut p,
        [w - 114., 34., 78., 12.],
        &[M::Literal(&format!("T{}", play.boundary()))],
        CREAM,
    );
    if let Driver::Party(s) = driver {
        p.plaque(w - 210., 68., 188., 32.);
        let count = s.players.count_ones().to_string();
        let msg = if s.waiting {
            M::Waiting
        } else if s.ended {
            M::Ended
        } else {
            M::LinkedCount { count: &count }
        };
        hints.line(&mut p, [w - 194., 80., 156., 10.], &[msg], GOLD);
    }
    if hints.visible {
        let x = w - 474.;
        let keys = hints.keys();
        match driver {
            Driver::Replay => {
                p.plaque(x, h - 54., 452., 32.);
                hints.line(&mut p, [x + 21., h - 42., 410., 11.], &hints.step(), CREAM);
            }
            Driver::Solo { .. } | Driver::Party(_) => {
                p.plaque(x, h - 95., 452., 72.);
                hints.line(
                    &mut p,
                    [x + 21., h - 80., 410., 12.],
                    &[
                        M::prompt(&keys.text("WASD"), &M::Move),
                        M::prompt(keys.key("J"), &M::Light),
                        M::prompt(keys.key("K"), &M::Heavy),
                    ],
                    CREAM,
                );
                let movement = [
                    M::prompt(keys.key("SHIFT"), &M::Dodge),
                    M::prompt(keys.key("SPACE"), &M::Jump),
                    M::prompt(keys.key("TAB"), &M::Pause),
                ];
                let n = if matches!(driver, Driver::Solo { .. }) {
                    3
                } else {
                    2
                };
                hints.line(&mut p, [x + 21., h - 60., 410., 12.], &movement[..n], GOLD);
                hints.line(
                    &mut p,
                    [x + 21., h - 40., 410., 10.],
                    &[
                        M::prompt(keys.key("G"), driver.handoff()),
                        M::prompt(keys.key("H"), &M::Help),
                        hints.exit(),
                    ],
                    JADE,
                );
            }
        }
    }
    p.mesh
}
