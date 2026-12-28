use super::*;
use crate::{game_text::stroke_line, hud::Hud};

const GOLDEN: u32 = 0xffd585;
const TEXT: u32 = 0xfff7df;
const MINT: u32 = 0x9ae8c3;
const DIM: u32 = 0xb2c5cb;
const INK: u32 = 0x0c1921;
const NAMES: [M<'static>; 5] = [M::Timber, M::Stone, M::Fruit, M::Board, M::Axe];

/// Resolve the receipt when drawing so an active notice survives language changes.
#[derive(Clone, Copy)]
pub(super) enum Notice {
    Message(M<'static>),
    Effect(Effect),
    Joined(usize),
    Blocked,
    Choose,
}

impl From<M<'static>> for Notice {
    fn from(message: M<'static>) -> Self {
        Self::Message(message)
    }
}

#[derive(Clone, Copy)]
struct Words<'a> {
    game: &'a Village,
    #[cfg(alder_standalone)]
    scale: [f32; 2],
}

impl Words<'_> {
    fn key(self, token: &'static str) -> &'static str {
        #[cfg(alder_standalone)]
        return self.game.menu.legend().key(token);
        #[cfg(not(alder_standalone))]
        token
    }

    fn action(self, token: &'static str, action: &'static M<'static>) -> M<'static> {
        M::prompt(self.key(token), action)
    }

    fn on_pad(self) -> bool {
        #[cfg(alder_standalone)]
        return self.game.menu.legend().is_gamepad();
        #[cfg(not(alder_standalone))]
        false
    }

    fn put(self, hud: &mut Hud, bounds: [f32; 4], word: M<'_>, colour: u32) {
        self.row(hud, bounds, &[word], colour, false);
    }

    fn row(
        self,
        hud: &mut Hud,
        [x, y, w, h]: [f32; 4],
        row: &[M<'_>],
        colour: u32,
        centered: bool,
    ) {
        #[cfg(alder_standalone)]
        {
            let [dx, dy] = self.scale;
            let density = dx.min(dy);
            if let Some(ink) = self.game.menu.ink(row, w * dx / density, h * 1.35, density) {
                // Scene coordinates fill the target. Keep type square on wide windows.
                let left = x * dx / density
                    + if centered {
                        (w * dx / density - ink.width()) * 0.5
                    } else {
                        0.
                    };
                ink.paint([left, (y + h * 0.5) * dy / density], |[x, y, w, h], a| {
                    hud.rect(
                        x * density / dx,
                        y * density / dy,
                        w * density / dx,
                        h * density / dy,
                        colour,
                        a,
                    )
                });
                return;
            }
        }
        let label = stroke_line(row);
        let height = h.min(w / label.chars().count().max(1) as f32);
        let x = if centered {
            x + (w - label.chars().count() as f32 * height) * 0.5
        } else {
            x
        };
        hud.text(x, y + (h - height) * 0.5, height / 6., &label, colour);
    }

    fn notice(self, message: Notice, show: impl FnOnce(M<'_>)) {
        match message {
            Notice::Message(text) => show(text),
            Notice::Blocked => show(M::Blocked { key: self.key("U") }),
            Notice::Choose => show(M::ChooseTarget { key: self.key("Q") }),
            Notice::Joined(player) => show(M::Joined {
                player: &player.to_string(),
            }),
            Notice::Effect(effect) => match effect {
                Effect::Harvested { item, count, .. } => show(M::Harvest {
                    item: &NAMES[item as usize],
                    count: &count.to_string(),
                }),
                Effect::Transferred {
                    from,
                    to,
                    item,
                    count,
                } => show(M::Transfer {
                    source: &from.to_string(),
                    target: &to.to_string(),
                    item: &NAMES[item as usize],
                    count: &count.to_string(),
                }),
                Effect::Ate => show(M::Restored),
                Effect::Crafted(item) => show(M::Made {
                    item: &NAMES[item as usize],
                }),
                Effect::Built(id) => show(M::Built {
                    id: &id.to_string(),
                }),
                Effect::Refused(reason) => show(match reason {
                    Refusal::Bounds => M::Bounds,
                    Refusal::Range => M::Range,
                    Refusal::Occupied => M::Occupied,
                    Refusal::UnknownTarget => M::Unknown,
                    Refusal::Depleted => M::Depleted,
                    Refusal::Full => M::NoSpace,
                    Refusal::Missing => M::NeedSupplies,
                    Refusal::Invalid => M::Invalid,
                    Refusal::Limit => M::Limit,
                    Refusal::Rested => M::Rested,
                }),
                Effect::Moved => {}
            },
        }
    }

    fn tag(self, id: u32, show: impl FnOnce(M<'_>)) {
        let g = self.game;
        if let Some(n) = g.world.nodes().iter().find(|n| n.source.id == id) {
            show(M::Resource {
                item: &NAMES[n.source.item as usize],
                remaining: &n.remaining.to_string(),
                capacity: &n.source.capacity.to_string(),
            });
        } else if let Some(b) = g.world.buildings().iter().find(|b| b.id == id) {
            show(M::InStore {
                item: &NAMES[g.item],
                count: &b.stock[g.item].to_string(),
            });
        } else {
            show(M::GivePlayer {
                item: &NAMES[g.item],
                player: &id.to_string(),
            });
        }
    }
}

fn columns(race: bool) -> impl Iterator<Item = (usize, usize)> {
    (0..ITEMS.len())
        .filter(move |&i| !race || ITEMS[i] != Item::Fruit)
        .enumerate()
}

fn bag(ui: &mut Hud, words: Words<'_>) {
    let g = words.game;
    let p = g.player();
    let race = g.racing();
    for (slot, i) in columns(race) {
        let name = NAMES[i];
        let x = 32. + slot as f32 * 86.;
        let active = !race && g.item == i;
        let edge = if active { GOLDEN } else { 0x899dad };
        ui.rect(x, 624., 81., 65., INK, if active { 0.93 } else { 0.8 });
        ui.rect(x, 624., 81., if active { 3. } else { 1. }, edge, 0.93);
        words.put(
            ui,
            [x + 9., 667., 64., 10.],
            name,
            if active { GOLDEN } else { DIM },
        );
        ui.text(x + 42., 639., 2.49, &format!("{}", p.pack[i]), TEXT);
        let c = [0xe59d5a, 0xa6ceea, 0xf46c44, 0xf1be69, 0x98e0e6][i];
        let line = |ui: &mut Hud, a, b, w, colour| {
            ui.stroke([x + a, 640. + b], [x + a + 11., 640. + b - 5.], w, colour)
        };
        match i {
            0 => {
                line(ui, 13., 9., 6., c);
                line(ui, 14., 16., 6., c);
                ui.diamond(x + 13., 649., 3., GOLDEN);
            }
            1 => {
                ui.diamond(x + 20., 646., 9., c);
                ui.diamond(x + 26., 653., 6., 0x85aacc);
                ui.diamond(x + 12., 654., 4., 0xceeaf6);
            }
            2 => {
                ui.diamond(x + 21., 650., 10., c);
                line(ui, 21., 0., 4., MINT);
            }
            3 => {
                for n in 0..3 {
                    line(ui, 14., 5. + n as f32 * 6., 4., c);
                }
            }
            _ => {
                ui.stroke([x + 14., 658.], [x + 25., 637.], 3., 0xecab5d);
                ui.stroke([x + 15., 639.], [x + 30., 646.], 8., c);
            }
        }
    }
}
fn pointer(ui: &mut Hud, words: Words<'_>, l: Lens, p: V, text: M<'_>, color: u32) {
    let Some((x, y)) = l.project(p) else {
        return;
    };
    let (x, y) = (x * 1280., y * 720.);
    // A build marker is only useful on the visible side of the field guide.
    if !(115.0..1165.).contains(&x) || !(165.0..574.).contains(&y) || (words.game.help && x >= 721.)
    {
        return;
    }
    let w = if matches!(text, M::Build) { 124. } else { 200. };
    ui.diamond(x, y, 7., INK);
    ui.diamond(x, y, 4., color);
    let label = if (468.0..812.).contains(&x) && (264.0..502.).contains(&y) {
        if x < 640. || words.game.help {
            409.
        } else {
            871.
        }
    } else {
        x
    };
    let label = if words.game.help {
        label.min(718. - w * 0.5)
    } else {
        label
    };
    ui.stroke([x, y - 7.], [label, y - 32.], 1., color);
    ui.rect(label - w * 0.5, y - 58., w, 26., INK, 0.913);
    words.row(
        ui,
        [label - w * 0.5 + 10., y - 51., w - 20., 12.],
        &[text],
        color,
        true,
    );
}

fn recipes(ui: &mut Hud, words: Words<'_>) {
    let g = words.game;
    let p = g.player();
    let r = &g.world.map().recipes;
    ui.panel(732., 142., 512., 418., MINT);
    words.put(
        ui,
        [760., 167., 448., 15.],
        if g.racing() { M::RaceGuide } else { M::Guide },
        MINT,
    );
    words.put(ui, [760., 203., 156., 11.], M::Craft, DIM);
    let gap = if g.racing() { 72. } else { 58. };
    let x = |slot: usize| 930. + slot as f32 * gap;
    for (slot, i) in columns(g.racing()) {
        words.put(ui, [x(slot), 203., gap - 4., 10.], NAMES[i], DIM);
    }
    for (i, (label, cost)) in [
        (words.action("B", &M::Board), r.board),
        (words.action("X", &M::Axe), r.axe),
        (words.action("G", &M::Hearth), r.hearth),
        (words.action("V", &M::Store), r.storehouse),
        (words.action("N", &M::Cabin), r.cabin),
    ]
    .into_iter()
    .take(if g.racing() { 2 } else { 5 })
    .enumerate()
    {
        let y = 232. + i as f32 * 30.;
        let ready = cost.iter().zip(p.pack).all(|(&a, b)| a <= b);
        words.put(
            ui,
            [760., y, 156., 12.],
            label,
            if ready { GOLDEN } else { TEXT },
        );
        for (slot, k) in columns(g.racing()) {
            let (pay, have) = (cost[k], p.pack[k]);
            ui.text(
                x(slot),
                y,
                1.83,
                &pay.to_string(),
                if pay > have {
                    0xff815f
                } else if pay == 0 {
                    0x708788
                } else {
                    MINT
                },
            );
        }
    }
    if g.racing() {
        for (i, text) in [M::WinRule, M::Pairs, M::AxeTip].into_iter().enumerate() {
            words.put(
                ui,
                [760., 307. + 26. * i as f32, 464., 12.],
                text,
                if i == 0 { GOLDEN } else { TEXT },
            );
        }
    }
    let mut guide = |row: u8, labels: &[M<'_>]| {
        words.row(
            ui,
            [760., 396. + f32::from(row) * 29., 464., 12.],
            labels,
            TEXT,
            false,
        )
    };
    #[cfg(alder_standalone)]
    let (move_keys, camera) = {
        let keys = g.menu.legend();
        let zoom = keys.choose("", "LT+LB/RB", "L2+L1/R1");
        (
            keys.text("WASD"),
            if zoom.is_empty() {
                M::MouseView
            } else {
                M::PadView { zoom }
            },
        )
    };
    #[cfg(not(alder_standalone))]
    let (move_keys, camera) = (std::borrow::Cow::Borrowed("WASD"), M::MouseView);
    let movement = if g.watching() {
        words.action("1-4", &M::Follow)
    } else {
        M::prompt(move_keys.as_ref(), &M::Move)
    };
    guide(0, &[movement, camera]);
    let target = words.action("Q", &M::Target);
    let gather = words.action("E", &M::Gather);
    let item = words.action("TAB", &M::Item);
    let depth = words.action("F2", &M::Depth);
    if g.racing() {
        guide(1, &[target, gather, depth]);
        guide(
            2,
            &[words.action("B", &M::Board), words.action("X", &M::Axe)],
        );
    } else if g.watching() {
        guide(1, &[target, item, depth]);
        guide(2, &[M::HostOnly]);
    } else {
        guide(1, &[target, gather, words.action("F", &M::Eat), item]);
        let wait = if g.connected() {
            M::Literal("")
        } else {
            words.action("J", &M::Wait)
        };
        guide(
            2,
            &[
                words.action("T", &M::Give),
                words.action("R", &M::Take),
                wait,
                words.action("U", &M::Wake),
            ],
        );
    }
    let view = words.action("C", &M::View);
    let regions = words.action("F3", &M::Regions);
    if g.connected() {
        guide(3, &[view, words.action("P", &M::LocalPause), regions]);
    } else {
        guide(
            3,
            &[
                words.action("1-4", &M::Player),
                view,
                words.action("P", &M::Pause),
                regions,
            ],
        );
    }
    let mut controls = vec![
        M::Literal("F1 HUD"),
        words.action("F5", &M::Lighting),
        words.action("F6", &M::Fill),
    ];
    #[cfg(alder_standalone)]
    {
        if g.menu.legend().is_gamepad() {
            guide(4, &[words.action("F4", &M::SettingsAndExit)]);
            return;
        }
        controls.insert(1, words.action("F4", &M::Settings));
        controls.push(M::Literal("F11 FPS"));
    }
    controls.push(words.action("ESC", &M::Exit));
    guide(4, &controls);
}

fn contest(ui: &mut Hud, words: Words<'_>, race: store::session::Race) {
    let player;
    let heading = if let Some(winner) = race.winner {
        player = winner.to_string();
        M::RaceWon { player: &player }
    } else if race.running() {
        M::Racing
    } else {
        M::RaceWaiting
    };
    ui.rect(422., 26., 436., 79., INK, 0.85);
    ui.rect(422., 26., 436., 2., GOLDEN, 1.);
    words.put(ui, [448., 40., 385., 13.], heading, GOLDEN);
    for i in 0..2 {
        words.put(
            ui,
            [446. + i as f32 * 205., 74., 186., 11.],
            M::RaceScore {
                player: &(i + 1).to_string(),
                axes: &race.axes[i].to_string(),
                boards: &race.boards[i].to_string(),
            },
            if race.connected & (1 << i) != 0 {
                MINT
            } else {
                DIM
            },
        );
    }
}

fn prompts(ui: &mut Hud, words: Words<'_>, items: &[(&'static str, M<'_>)]) {
    let mut x = 1247.;
    let n = items.len() as f32;
    let left = if words.game.racing() { 420. } else { 555. };
    let gap = 14.;
    let width = (x - left - (n - 1.) * gap) / n;
    for &(token, name) in items.iter().rev() {
        let key = words.key(token);
        let cap = (key.chars().count() as f32 * 8. + 17.).min(width * 0.52);
        x -= width;
        ui.rect(x, 653., cap, 24., 0xfff7dc, 0.92);
        words.row(
            ui,
            [x + 5., 659., cap - 10., 12.],
            &[M::Literal(key)],
            INK,
            true,
        );
        words.put(ui, [x + cap + 7., 659., width - cap - 7., 12.], name, TEXT);
        x -= gap;
    }
}

pub fn draw(g: &Village, lens: Lens, _size: [u32; 2]) -> Hud {
    let words = Words {
        game: g,
        #[cfg(alder_standalone)]
        scale: [
            _size[0].max(1) as f32 / 1280.,
            _size[1].max(1) as f32 / 720.,
        ],
    };
    let mut ui = Hud::default();
    let p = g.player();
    let c = props::COLORS[g.seat];
    let locked = g.race().is_some_and(|race| !race.running());
    if let Some(race) = g.race() {
        contest(&mut ui, words, race);
    }
    ui.veil([0., 27., 289., 74.], 0.93, 0.72);
    ui.veil([289., 27., 127., 74.], 0.72, 0.);
    ui.sigil(55., 64., 22., GOLDEN);
    ui.text(92., 40., 2.66, "ALDER REACH", TEXT);
    words.put(
        &mut ui,
        [92., 72., 244., 10.],
        M::Energy {
            player: &p.id.to_string(),
            energy: &p.energy.to_string(),
        },
        MINT,
    );
    ui.rect(92., 89., 158., 3., INK, 0.82);
    ui.rect(92., 89., 1.58 * f32::from(p.energy), 3., MINT, 1.);
    ui.rect(72., 35., 3., 54., c, 1.);
    ui.veil([860., 27., 100., 72.], 0., 0.75);
    ui.veil([960., 27., 320., 72.], 0.75, 0.91);
    let state = if g.inspecting {
        M::Inspect
    } else if g.full {
        M::Full
    } else if g.connected() {
        if g.paused {
            M::Local
        } else if g.watching() {
            M::Watch
        } else if g.busy() {
            M::Sending
        } else {
            M::Online
        }
    } else if g.busy() {
        M::Saving
    } else if g.paused {
        M::Paused
    } else if g.script.is_some() {
        M::Replay
    } else if g.record.is_some() {
        M::Record
    } else if g.host.is_some() {
        M::Saved
    } else {
        M::Explore
    };
    words.put(&mut ui, [975., 42., 119., 13.], state, GOLDEN);
    words.put(
        &mut ui,
        [1104., 42., 94., 11.],
        M::Area {
            area: &(chunk(p.at) + 1).to_string(),
        },
        TEXT,
    );
    ui.text(
        995.,
        72.,
        1.58,
        &format!("{}   {}    T {}", p.at[0], p.at[1], g.world.tick()),
        DIM,
    );
    for i in 0..4 {
        let x = 1204. + (i % 2) as f32 * 23.;
        let y = 40. + (i / 2) as f32 * 23.;
        let tone = if i == chunk(p.at) {
            GOLDEN
        } else if g.world.regions()[i as usize].mode == taktvale_action::camp::Mode::Unloaded {
            0x314151
        } else {
            0x6a9687
        };
        ui.rect(x, y, 20., 20., tone, 0.83);
    }
    if g.help {
        recipes(&mut ui, words);
        if !g.racing()
            && let Some(site) = g.site()
        {
            pointer(
                &mut ui,
                words,
                lens,
                alder::position(site) + Y * 0.19,
                M::Build,
                MINT,
            );
        }
    } else if !locked && let Some((id, at)) = g.selected() {
        let h = if (100..FIRST_BUILDING).contains(&id) {
            0.798
        } else if id >= FIRST_BUILDING {
            0.646
        } else {
            1.05
        };
        words.tag(id, |text| {
            pointer(
                &mut ui,
                words,
                lens,
                alder::position(at) + Y * h,
                text,
                TEXT,
            )
        });
    }
    bag(&mut ui, words);
    if g.inspecting {
        ui.veil([823., 637., 457., 59.], 0., 0.84);
        words.put(
            &mut ui,
            [934., 657., 316., 13.],
            M::Progress {
                inputs: &g.count.to_string(),
                buildings: &g.world.buildings().len().to_string(),
            },
            TEXT,
        );
        return ui;
    }
    let start = if g.racing() { 409. } else { 544. };
    ui.veil([start - 40., 640., 40., 52.], 0., 0.75);
    ui.veil([start, 640., 1280. - start, 52.], 0.75, 0.89);
    let help = ("H", M::Guide);
    let view = ("C", M::View);
    let target = ("Q", M::Target);
    let gather = ("E", M::Gather);
    if g.watching() && !g.paused {
        prompts(
            &mut ui,
            words,
            &[("1-4", M::Follow), view, ("F1", M::Literal("HUD")), help],
        );
    } else if g.script.is_some() {
        prompts(
            &mut ui,
            words,
            &[
                ("P", M::Play),
                (".", M::Step),
                ("1-4", M::Player),
                view,
                help,
            ],
        );
    } else if g.paused {
        if g.full {
            prompts(&mut ui, words, &[("ESC", M::SaveReplay)]);
        } else {
            prompts(&mut ui, words, &[("P", M::Continue), help]);
        }
    } else if locked {
        if !words.on_pad() {
            prompts(
                &mut ui,
                words,
                &[view, help, ("F4", M::Settings), ("ESC", M::Exit)],
            );
        } else {
            prompts(&mut ui, words, &[view, help, ("F4", M::SettingsAndExit)]);
        }
    } else if g.racing() {
        prompts(
            &mut ui,
            words,
            &[target, gather, ("B", M::Board), ("X", M::Axe), help],
        );
    } else {
        prompts(&mut ui, words, &[target, gather, ("TAB", M::Item), help]);
    }
    let mut show = |text: M<'_>| {
        ui.rect(314., 566., 652., 36., INK, 0.88);
        words.row(&mut ui, [330., 576., 620., 16.], &[text], GOLDEN, true);
    };
    if g.full {
        show(M::ReplayFull);
    } else if !locked {
        if let Some(message) = g.message.filter(|_| g.ttl > 0) {
            words.notice(message, show);
        } else if g.paused && g.connected() {
            show(M::HostRunning);
        } else if g.watching() {
            show(M::Watching {
                player: &p.id.to_string(),
                inputs: &g.count.to_string(),
            });
        } else if g.world.pending(p.id).is_some_and(|v| !v.is_empty()) {
            show(M::Pending {
                key: words.key("U"),
            });
        } else if let Some(s) = &g.script {
            show(M::Plan {
                current: &g.count.to_string(),
                total: &s.inputs.len().to_string(),
            });
        } else if g.paused {
            show(M::Begin {
                key: words.key("P"),
            });
        }
    }
    ui
}
