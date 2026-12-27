use super::*;
use crate::hud::Hud;

const GOLDEN: u32 = 0xffd585;
const TEXT: u32 = 0xfff7df;
const MINT: u32 = 0x9ae8c3;
const DIM: u32 = 0xb2c5cb;
const INK: u32 = 0x0c1921;
const NAMES: [&str; 5] = ["TIMBER", "STONE", "FRUIT", "BOARD", "AXE"];
fn item(v: Item) -> &'static str {
    NAMES[v as usize]
}
pub fn describe(r: &Receipt) -> String {
    match r.effect {
        Effect::Harvested { item: i, count, .. } => format!("GATHERED  {}  {}", count, item(i)),
        Effect::Transferred {
            from,
            to,
            item: i,
            count,
        } => format!("{}  {}  FROM {} TO {}", count, item(i), from, to),
        Effect::Ate => "ENERGY RESTORED".to_owned(),
        Effect::Crafted(i) => format!("CRAFTED  {}", item(i)),
        Effect::Built(id) => format!("BUILT  {id}"),
        Effect::Refused(Refusal::Missing) => "MISSING SUPPLIES".to_owned(),
        Effect::Refused(reason) => format!("{reason:?}").to_ascii_uppercase(),
        _ => String::new(),
    }
}
fn tag(g: &Village, id: u32) -> String {
    if let Some(n) = g.world.nodes().iter().find(|n| n.source.id == id) {
        format!(
            "{}  {} / {}",
            item(n.source.item),
            n.remaining,
            n.source.capacity
        )
    } else if let Some(b) = g.world.buildings().iter().find(|b| b.id == id) {
        format!("STORE  {}  {}", NAMES[g.item], b.stock[g.item])
    } else {
        format!("GIVE  {} TO P{}", NAMES[g.item], id)
    }
}

fn columns(race: bool) -> impl Iterator<Item = (usize, usize)> {
    (0..ITEMS.len())
        .filter(move |&i| !race || ITEMS[i] != Item::Fruit)
        .enumerate()
}

fn bag(ui: &mut Hud, g: &Village) {
    let p = g.player();
    let race = g.racing();
    for (slot, i) in columns(race) {
        let name = NAMES[i];
        let x = 32. + slot as f32 * 86.;
        let active = !race && g.item == i;
        let edge = if active { GOLDEN } else { 0x899dad };
        ui.rect(x, 624., 81., 65., INK, if active { 0.93 } else { 0.8 });
        ui.rect(x, 624., 81., if active { 3. } else { 1. }, edge, 0.93);
        ui.text(x + 9., 667., 1.59, name, if active { GOLDEN } else { DIM });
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
fn pointer(ui: &mut Hud, l: Lens, p: V, text: &str, color: u32) {
    let Some((x, y)) = l.project(p) else {
        return;
    };
    let (x, y) = (x * 1280., y * 720.);
    if !(115.0..1165.).contains(&x) || !(158.0..574.).contains(&y) {
        return;
    }
    let w = 19. + text.len() as f32 * 9.78;
    ui.diamond(x, y, 7., INK);
    ui.diamond(x, y, 4., color);
    let label = if (468.0..812.).contains(&x) && (264.0..502.).contains(&y) {
        if x < 640. { 409. } else { 871. }
    } else {
        x
    };
    ui.stroke([x, y - 7.], [label, y - 32.], 1., color);
    ui.rect(label - w * 0.5, y - 58., w, 26., INK, 0.913);
    ui.text(label - w * 0.5 + 10., y - 50., 1.63, text, color);
}

fn recipes(ui: &mut Hud, g: &Village) {
    let p = g.player();
    let r = &g.world.map().recipes;
    ui.panel(732., 142., 512., 418., MINT);
    ui.text(
        760.,
        167.,
        2.26,
        if g.racing() {
            "RACE GUIDE"
        } else {
            "FIELD GUIDE"
        },
        MINT,
    );
    ui.text(760., 203., 1.6, "CRAFT", DIM);
    let x = |slot: usize| 930. + slot as f32 * if g.racing() { 72. } else { 56. };
    for (slot, i) in columns(g.racing()) {
        ui.text(x(slot), 203., 1.4, NAMES[i], DIM);
    }
    for (i, (name, cost)) in [
        ("B   BOARD", r.board),
        ("X   AXE", r.axe),
        ("G   HEARTH", r.hearth),
        ("V   STORE", r.storehouse),
        ("N   CABIN", r.cabin),
    ]
    .into_iter()
    .take(if g.racing() { 2 } else { 5 })
    .enumerate()
    {
        let y = 232. + i as f32 * 30.;
        let ready = cost.iter().zip(p.pack).all(|(&a, b)| a <= b);
        #[cfg(alder_standalone)]
        let label = g.menu.legend().text(name);
        #[cfg(alder_standalone)]
        let name = label.as_ref();
        ui.text(
            760.,
            y,
            1.83_f32.min(156. / (6. * name.len() as f32)),
            name,
            if ready { MINT } else { TEXT },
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
        for (i, text) in [
            "FIRST TO HOLD AN AXE AND TWO BOARDS WINS",
            "GATHER TIMBER IN PAIRS BEFORE MAKING AN AXE",
            "AN AXE DOUBLES TIMBER WHILE ENERGY LASTS",
        ]
        .into_iter()
        .enumerate()
        {
            ui.text(
                760.,
                307. + 26. * i as f32,
                1.62,
                text,
                if i == 0 { GOLDEN } else { TEXT },
            );
        }
    }
    for (i, line) in [
        if g.watching() {
            "1-4 FOLLOW   RIGHT DRAG ORBIT   WHEEL ZOOM"
        } else {
            "WASD MOVE    RIGHT DRAG ORBIT   WHEEL ZOOM"
        },
        if g.racing() {
            "Q TARGET    E GATHER    F2 DEPTH"
        } else if g.watching() {
            "Q TARGET    TAB ITEM    F2 DEPTH"
        } else {
            "Q TARGET    E GATHER    F EAT    TAB ITEM"
        },
        if g.racing() {
            "B BOARD    X AXE"
        } else if g.watching() {
            "WATCH ONLY   HOST CONTROLS TIME"
        } else if g.connected() {
            "T GIVE    R TAKE    U WAKE REGION"
        } else {
            "T GIVE    R TAKE    J WAIT    U WAKE REGION"
        },
        if g.connected() {
            "C VIEW    P LOCAL PAUSE    F3 REGIONS"
        } else {
            "1-4 PLAYER   C VIEW    P PAUSE    F3 REGIONS"
        },
        #[cfg(not(alder_standalone))]
        "F1 HUD    F5 LIGHT    F6 BOUNCE    ESC EXIT",
        #[cfg(alder_standalone)]
        "F1 HUD  F4 SETTINGS  F5 LIGHT  F6 FILL  F11 FPS  ESC EXIT",
    ]
    .into_iter()
    .enumerate()
    {
        #[cfg(alder_standalone)]
        let label = {
            let keys = g.menu.legend();
            let line = match i {
                0 if g.watching() => keys.choose(
                    line,
                    "1-4 FOLLOW    RIGHT STICK LOOK    LT+LB/RB ZOOM",
                    "1-4 FOLLOW    RIGHT STICK LOOK    L2+L1/R1 ZOOM",
                ),
                0 => keys.choose(
                    line,
                    "WASD MOVE    RIGHT STICK LOOK    LT+LB/RB ZOOM",
                    "WASD MOVE    RIGHT STICK LOOK    L2+L1/R1 ZOOM",
                ),
                4 => keys.when_gamepad(line, "F4 SETTINGS AND EXIT"),
                _ => line,
            };
            keys.text(line)
        };
        #[cfg(alder_standalone)]
        let line = label.as_ref();
        let scale = 1.65_f32.min(464. / (6. * line.len() as f32));
        ui.text(760., 396. + i as f32 * 29., scale, line, TEXT);
    }
}
fn contest(ui: &mut Hud, race: store::session::Race) {
    let heading = if let Some(winner) = race.winner {
        format!("P{winner} WINS   AXE AND TWO BOARDS")
    } else if race.running() {
        "RACE   MAKE AN AXE AND TWO BOARDS".to_owned()
    } else {
        "RACE   WAITING FOR BOTH BUILDERS".to_owned()
    };
    ui.rect(422., 26., 436., 79., INK, 0.85);
    ui.rect(422., 26., 436., 2., GOLDEN, 1.);
    ui.text(448., 40., 1.90, &heading, GOLDEN);
    for i in 0..2 {
        let status = format!("P{}  AXE {}  BOARD {}", i + 1, race.axes[i], race.boards[i]);
        ui.text(
            446. + i as f32 * 205.,
            74.,
            1.62,
            &status,
            if race.connected & (1 << i) != 0 {
                MINT
            } else {
                DIM
            },
        );
    }
}

pub fn draw(g: &Village, lens: Lens) -> Hud {
    let mut ui = Hud::default();
    let p = g.player();
    let c = props::COLORS[g.seat];
    let locked = g.race().is_some_and(|race| !race.running());
    if let Some(race) = g.race() {
        contest(&mut ui, race);
    }
    ui.veil([0., 27., 416., 74.], 0.9, 0.);
    ui.sigil(55., 64., 22., GOLDEN);
    ui.text(92., 40., 2.66, "ALDER REACH", TEXT);
    ui.text(
        92.,
        72.,
        1.64,
        &format!("P{}   ENERGY  {}", p.id, p.energy),
        MINT,
    );
    ui.rect(92., 89., 158., 3., INK, 0.82);
    ui.rect(92., 89., 1.58 * f32::from(p.energy), 3., MINT, 1.);
    ui.rect(72., 35., 3., 54., c, 1.);
    ui.veil([860., 27., 420., 72.], 0., 0.91);
    let state = if g.inspecting {
        "INSPECT"
    } else if g.full {
        "FULL"
    } else if g.connected() {
        if g.paused {
            "LOCAL"
        } else if g.watching() {
            "WATCH"
        } else if g.busy() {
            "SENDING"
        } else {
            "ONLINE"
        }
    } else if g.busy() {
        "SAVING"
    } else if g.paused {
        "PAUSED"
    } else if g.script.is_some() {
        "REPLAY"
    } else if g.record.is_some() {
        "RECORD"
    } else if g.host.is_some() {
        "SAVED"
    } else {
        "EXPLORE"
    };
    ui.text(995., 42., 2., state, GOLDEN);
    ui.text(
        1104.,
        42.,
        1.75,
        &format!("AREA  {}", chunk(p.at) + 1),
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
        recipes(&mut ui, g);
        if !g.racing()
            && let Some(site) = g.site()
        {
            pointer(
                &mut ui,
                lens,
                alder::position(site) + Y * 0.19,
                "BUILD",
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
        pointer(
            &mut ui,
            lens,
            alder::position(at) + Y * h,
            &tag(g, id),
            TEXT,
        );
    }
    bag(&mut ui, g);
    if g.inspecting {
        ui.veil([823., 637., 457., 59.], 0., 0.84);
        ui.text(
            976.,
            657.,
            1.97,
            &format!("INPUT  {}   BUILT  {}", g.count, g.world.buildings().len()),
            TEXT,
        );
        return ui;
    }
    if g.racing() {
        ui.veil([409., 640., 871., 52.], 0.5, 0.89);
    } else {
        ui.veil([544., 640., 736., 52.], 0., 0.89);
    }
    #[cfg(alder_standalone)]
    let key = |k: &'static str| g.menu.legend().key(k);
    #[cfg(not(alder_standalone))]
    let key = |k: &'static str| k;
    if g.watching() && !g.paused {
        ui.prompt(
            1247.,
            654.,
            &[
                (key("1-4"), "FOLLOW"),
                (key("C"), "VIEW"),
                ("F1", "HUD"),
                (key("H"), "GUIDE"),
            ],
        );
    } else if g.script.is_some() {
        ui.prompt(
            1247.,
            654.,
            &[
                (key("P"), "PLAY"),
                (key("."), "STEP"),
                (key("1-4"), "PLAYER"),
                (key("C"), "VIEW"),
                (key("H"), "GUIDE"),
            ],
        );
    } else if g.paused {
        let paused = [(key("P"), "CONTINUE"), (key("H"), "GUIDE")];
        ui.prompt(
            1247.,
            654.,
            if g.full {
                &[("ESC", "SAVE RECORDING")]
            } else {
                &paused
            },
        );
    } else if locked {
        ui.prompt(
            1247.,
            654.,
            &[
                (key("C"), "VIEW"),
                (key("H"), "GUIDE"),
                (key("F4"), "SETTINGS"),
                ("ESC", "EXIT"),
            ],
        );
    } else if g.racing() {
        ui.prompt(
            1247.,
            654.,
            &[
                (key("Q"), "TARGET"),
                (key("E"), "GATHER"),
                (key("B"), "BOARD"),
                (key("X"), "AXE"),
                (key("H"), "GUIDE"),
            ],
        );
    } else {
        ui.prompt(
            1247.,
            654.,
            &[
                (key("Q"), "TARGET"),
                (key("E"), "GATHER"),
                (key("TAB"), "ITEM"),
                (key("H"), "GUIDE"),
            ],
        );
    }
    let summary = if g.full {
        "RECORDING FULL".to_owned()
    } else if locked {
        String::new()
    } else if g.ttl > 0 {
        g.message.clone()
    } else if g.paused && g.connected() {
        "LOCAL PAUSE   HOST STILL RUNNING".to_owned()
    } else if g.watching() {
        format!("FOLLOW P{}   INPUT {}", p.id, g.count)
    } else if g.world.pending(p.id).is_some_and(|v| !v.is_empty()) {
        "WAITING   U TO LOAD".to_owned()
    } else if let Some(s) = &g.script {
        format!("PLAN  {} / {}", g.count, s.inputs.len())
    } else if g.paused {
        "P TO BEGIN".to_owned()
    } else {
        String::new()
    };
    #[cfg(alder_standalone)]
    let summary = match summary.as_str() {
        "BLOCKED   U TO LOAD REGION" | "WAITING   U TO LOAD" | "P TO BEGIN" => {
            g.menu.legend().text(&summary)
        }
        "Q TO SELECT A TARGET" => format!("{} TO SELECT A TARGET", g.menu.legend().key("Q")).into(),
        _ => std::borrow::Cow::Borrowed(summary.as_str()),
    };
    if !summary.is_empty() {
        let x = 640. - summary.len() as f32 * 5.33;
        ui.rect(x - 15., 566., 2. * (655. - x), 36., INK, 0.88);
        ui.text(x, 578., 1.77, &summary, GOLDEN);
    }
    ui
}
