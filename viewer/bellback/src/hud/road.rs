//! Supply camp. Positions are in the player's 1280 by 720 design space.
use super::*;
use serde_json::Value;
const PINE: u32 = 0x01070a;
const HAZE: u32 = 0x708e95;
const PEAR: u32 = 0xffb449;
const STOCK: [&str; 3] = ["timber", "stone", "berries"];

pub(crate) use crate::titles::title;

fn fit(p: &mut Panel, hints: Hints<'_>, bounds: [f32; 4], name: M<'_>, fallback: &str, c: u32) {
    if let M::Literal(original) = name {
        let clean: String = original
            .chars()
            .filter(|ch| !ch.is_control())
            .take(96)
            .collect();
        let name = if clean.trim().is_empty() {
            fallback
        } else {
            &clean
        };
        hints.line_or(
            p,
            bounds,
            &[M::Literal(name)],
            c,
            (!name.is_ascii()).then_some(fallback),
        );
    } else {
        hints.line(p, bounds, &[name], c);
    }
}

#[test]
fn unsupported_authored_title_keeps_a_readable_chapter_id() {
    let mut menu = Menu::silent(&[]);
    menu.hud_language(taktvale_windows::player::Language::English);
    let draw = |name| {
        let mut p = Panel {
            mesh: Mesh::default(),
            scale: 1.,
        };
        let hints = Hints {
            menu: Some(&menu),
            visible: true,
        };
        fit(
            &mut p,
            hints,
            [10., 20., 200., 24.],
            M::Literal(name),
            "ford",
            CREAM,
        );
        p.mesh.data
    };
    let first = draw("\u{1f525}");
    assert!(!first.is_empty());
    assert_eq!(first, draw("A\u{1f525}"));
}

fn seal(p: &mut Panel, x: f32, y: f32) {
    for i in 0..12 {
        let a = std::f32::consts::TAU * i as f32 / 12.;
        let (s, c) = a.sin_cos();
        let r = if i % 3 == 0 { 24. } else { 18. };
        p.line(
            [x + s * 13., y + c * 13.],
            [x + s * r, y + c * r],
            1.5,
            GOLD,
        );
    }
    gem(p, x, y, 10., GOLD);
}
fn stock(p: &mut Panel, hints: Hints<'_>, x: f32, i: usize) {
    let y = 226.;
    match i {
        0 => {
            for n in 0..3 {
                let x = x - 10. + n as f32 * 7.;
                p.line([x, y + 6.], [x + 6., y - 6.], 6., 0xbb6537);
                p.line([x, y + 6.], [x + 0.75, y + 4.5], 5., PEAR);
            }
        }
        1 => {
            p.quad(
                [
                    [x - 12., y + 4.],
                    [x - 6., y - 7.],
                    [x + 4., y - 10.],
                    [x + 6., y + 9.],
                ],
                0xbed1d8,
                1.,
            );
            p.face(
                [[x + 4., y - 10.], [x + 12., y + 4.], [x + 6., y + 9.]],
                0x6787ab,
                1.,
            );
            p.face(
                [[x - 12., y + 4.], [x + 1., y], [x + 6., y + 9.]],
                0x829cae,
                1.,
            );
        }
        _ => {
            p.face(
                [[x, y - 1.], [x + 4., y - 12.], [x + 15., y - 10.]],
                JADE,
                1.,
            );
            for (dx, dy) in [(-6., -3.), (3., 1.), (-4., 6.)] {
                gem(p, x + dx, y + dy, 6., RED);
            }
        }
    }
    let key = [M::Timber, M::Stone, M::Berries][i];
    let bounds = [x - 36., y + 17., 74., 12.];
    if let Some(ink) = hints.menu.and_then(|m| m.ink(&[key], 74., 16., p.scale)) {
        ink.paint([x - ink.width() * 0.5, y + 23.], |r, a| p.rect(r, HAZE, a));
    } else {
        hints.line(p, bounds, &[key], HAZE);
    }
}

fn row(p: &mut Panel, hints: Hints<'_>, y: f32, label: M<'_>, values: &Value, colour: u32) {
    hints.line(p, [63., y, 146., 15.], &[label], colour);
    for (i, k) in STOCK.iter().enumerate() {
        let n = values[k].as_u64().unwrap();
        let h = if n > 9999 { 13. } else { 17. };
        let s = n.to_string();
        let x = 261. + 91. * i as f32 - s.len() as f32 * h * 0.45;
        p.text(x, y - 1., h, &s, if n == 0 { 0x486466 } else { colour });
    }
}

pub(crate) fn draw(size: [u32; 2], s: &Value, menu: Option<&Menu>) -> Mesh {
    let hints = Hints {
        menu,
        visible: true,
    };
    let keys = hints.keys();
    let [w, h] = size.map(|i| i as f32);
    let scale = (w / 1280.).min(h / 720.);
    let (w, h) = (w / scale, h / scale);
    let mut p = Panel {
        mesh: Mesh::default(),
        scale,
    };
    let done = s["deliveries"].as_array().unwrap();
    let next = s["next"].as_array().unwrap();
    let board = &s["board"];
    let held = board["held_at"].as_u64();
    let selected = next.iter().position(|n| n["id"] == board["selected"]);
    let end = next.is_empty();
    let c = selected.map(|i| &next[i]);
    let ready = c.is_some_and(|c| c["ready"] == true);
    p.quad([[0., 0.], [550., 0.], [502., h], [0., h]], PINE, 0.983);
    p.quad(
        [[0., 0.], [550., 0.], [542., 111.], [0., 111.]],
        0x062126,
        0.63,
    );
    p.line([542., 0.], [494., h], 1., 0xbe7840);
    p.rect([39., 111., 458., 1.], 0x15463c, 1.);
    seal(&mut p, 72., 60.);
    fit(
        &mut p,
        hints,
        [115., 48., 383., 25.],
        title("", s["title"].as_str().unwrap()),
        "Supply camp",
        PEAR,
    );
    let resume;
    let (chapter, route, total);
    let caption = if let Some(t) = held {
        resume = t.to_string();
        M::ResumeAt { tick: &resume }
    } else if board["lost_last_attempt"] == true {
        M::NoSeal
    } else if let Some(i) = selected {
        chapter = format!("{:02}", done.len() + 1);
        route = (i + 1).to_string();
        total = next.len().to_string();
        M::Chapter {
            chapter: &chapter,
            route: &route,
            total: &total,
        }
    } else {
        M::AllSealed
    };
    hints.line(
        &mut p,
        [61., 133., 430., 13.],
        &[caption],
        if board["lost_last_attempt"] == true {
            RED
        } else {
            JADE
        },
    );
    let id = board["selected"].as_str().unwrap_or("Complete");
    let name = c.map_or(M::JourneyComplete, |c| {
        title(id, c["title"].as_str().unwrap())
    });
    fit(&mut p, hints, [60., 164., 442., 21.], name, id, CREAM);
    for i in 0..3 {
        stock(&mut p, hints, 261. + 91. * i as f32, i);
    }
    p.rect([40., 272., 454., 44.], 0x09313a, 0.82);
    row(&mut p, hints, 286., M::InStore, &s["depot"], CREAM);
    if let Some(c) = c {
        row(&mut p, hints, 337., M::Fare, &c["fare"], HAZE);
        row(&mut p, hints, 380., M::Pack, &c["pack"], CREAM);
        row(&mut p, hints, 423., M::Bounty, &c["bounty"], JADE);
        p.rect([59., 461., 415., 1.], 0x496972, 1.);
        if ready {
            let mut left = serde_json::json!({});
            for k in STOCK {
                left[k] = Value::from(
                    s["depot"][k].as_u64().unwrap()
                        - c["fare"][k].as_u64().unwrap()
                        - c["pack"][k].as_u64().unwrap(),
                );
            }
            row(&mut p, hints, 483., M::LeftHere, &left, PEAR);
        } else {
            row(&mut p, hints, 483., M::Missing, &c["missing"], RED);
        }
    } else {
        hints.line(&mut p, [61., 347., 420., 14.], &[M::Rewards], JADE);
        for (i, n) in s["rewards"].as_array().unwrap().iter().enumerate() {
            let x = 64. + i as f32 * 106.;
            gem(
                &mut p,
                x + 6.,
                396.,
                10.,
                [RED, 0x7fdcff, JADE, 0xc89afe][i],
            );
            p.text(x + 23., 389., 13., &format!("P{}", i + 1), HAZE);
            p.text(x, 425., 21., &n.to_string(), CREAM);
        }
    }
    let change = next.len() > 1 && held.is_none();
    let help = if change {
        M::prompt(
            if keys.is_gamepad() {
                "D-PAD"
            } else {
                "← / →"
            },
            &M::ChangeRoute,
        )
    } else if end {
        M::HeroesHome
    } else if !ready {
        M::CheckStock
    } else {
        M::BringHome
    };
    hints.line(&mut p, [61., h - 167., 415., 13.], &[help], HAZE);
    if ready {
        p.rect([57., h - 128., 215., 50.], PEAR, 1.);
        let action = if held.is_some() {
            &M::Continue
        } else {
            &M::Depart
        };
        hints.line(
            &mut p,
            [79., h - 110., 177., 14.],
            &[M::prompt(keys.choose("ENTER", "A", "Cross"), action)],
            PINE,
        );
        p.rect([283., h - 128., 190., 50.], 0x08443b, 1.);
        hints.line(
            &mut p,
            [301., h - 110., 154., 14.],
            &[M::prompt(keys.choose("G", "Y", "Triangle"), &M::Guide)],
            CREAM,
        );
    } else if !end {
        hints.line(&mut p, [61., h - 112., 415., 16.], &[M::Shortage], RED);
    }
    let exit = if !keys.is_gamepad() {
        M::prompt("ESC", &M::SaveExit)
    } else {
        M::prompt(keys.key("F4"), &M::SettingsExit)
    };
    hints.line(&mut p, [61., h - 52., 415., 14.], &[exit], CREAM);
    if let Some(receipt) = done.last() {
        let x = w - 412.;
        p.rect([x, 34., 377., 81.], PINE, 0.94);
        p.rect([x, 34., 3., 81.], PEAR, 1.);
        gem(&mut p, x + 26., 59., 10., JADE);
        hints.line(
            &mut p,
            [x + 47., 53., 305., 12.],
            &[M::DeliveredCount {
                count: &done.len().to_string(),
            }],
            JADE,
        );
        let id = receipt["chapter"].as_str().unwrap();
        fit(
            &mut p,
            hints,
            [x + 23., 80., 337., 14.],
            title(id, receipt["title"].as_str().unwrap()),
            id,
            CREAM,
        );
    }
    p.mesh
}
