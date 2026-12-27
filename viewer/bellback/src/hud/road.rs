//! Supply camp. Positions are in the player's 1280 by 720 design space.
use super::*;
use serde_json::Value;
const PINE: u32 = 0x01070a;
const HAZE: u32 = 0x708e95;
const PEAR: u32 = 0xffb449;
const STOCK: [&str; 3] = ["timber", "stone", "berries"];

fn fit(p: &mut Panel, [x, y, width, height]: [f32; 4], title: &str, fallback: &str, c: u32) {
    let s = if title.chars().any(|a| a.is_ascii_alphanumeric()) {
        title
    } else {
        fallback
    };
    let mut s: String = s
        .chars()
        .take(29)
        .map(|a| {
            if a.is_ascii_alphanumeric() || "/-+. ".contains(a) {
                a
            } else {
                ' '
            }
        })
        .collect();
    if title.chars().count() > 29 {
        s.push_str("..")
    }
    let h = height.min(width / s.len() as f32);
    p.text(x, y + (height - h) * 0.5, h, &s, c);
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
fn stock(p: &mut Panel, x: f32, i: usize) {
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
    let key = STOCK[i];
    p.text(x - key.len() as f32 * 5.8, y + 17., 12., key, HAZE);
}

fn row(p: &mut Panel, y: f32, label: &str, values: &Value, colour: u32) {
    p.text(63., y, 15., label, colour);
    for (i, k) in STOCK.iter().enumerate() {
        let n = values[k].as_u64().unwrap();
        let h = if n > 9999 { 13. } else { 17. };
        let s = n.to_string();
        let x = 261. + 91. * i as f32 - s.len() as f32 * h * 0.45;
        p.text(x, y - 1., h, &s, if n == 0 { 0x486466 } else { colour });
    }
}

pub(crate) fn draw(size: [u32; 2], s: &Value, keys: crate::player_services::Legend<'_>) -> Mesh {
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
        [115., 48., 383., 25.],
        s["title"].as_str().unwrap(),
        "Supply camp",
        PEAR,
    );
    let caption = if let Some(t) = held {
        format!("RESUME AT {t}")
    } else if board["lost_last_attempt"] == true {
        "RETURNED WITHOUT A SEAL".into()
    } else if let Some(i) = selected {
        format!(
            "CHAPTER {:02}   /   ROUTE {} OF {}",
            done.len() + 1,
            i + 1,
            next.len()
        )
    } else {
        "ALL DELIVERIES SEALED".into()
    };
    p.text(
        61.,
        133.,
        13.,
        &caption,
        if board["lost_last_attempt"] == true {
            RED
        } else {
            JADE
        },
    );
    let title = c.map_or("The journey is complete", |c| c["title"].as_str().unwrap());
    let id = board["selected"].as_str().unwrap_or("Complete");
    fit(&mut p, [60., 164., 442., 21.], title, id, CREAM);
    for i in 0..3 {
        stock(&mut p, 261. + 91. * i as f32, i);
    }
    p.rect([40., 272., 454., 44.], 0x09313a, 0.82);
    row(&mut p, 286., "In store", &s["depot"], CREAM);
    if let Some(c) = c {
        row(&mut p, 337., "Fare", &c["fare"], HAZE);
        row(&mut p, 380., "Pack", &c["pack"], CREAM);
        row(&mut p, 423., "Bounty", &c["bounty"], JADE);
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
            row(&mut p, 483., "Left here", &left, PEAR);
        } else {
            row(&mut p, 483., "Missing", &c["missing"], RED);
        }
    } else {
        p.text(61., 347., 14., "PARTY REWARDS", JADE);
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
        keys.when_gamepad("LEFT / RIGHT    CHANGE ROUTE", "D-PAD    CHANGE ROUTE")
    } else if end {
        "EVERY HERO HAS RETURNED"
    } else if !ready {
        "CHECK SUPPLIES IN CAMPAIGN"
    } else {
        "BRING THE SEAL BACK TO CAMP"
    };
    p.text(61., h - 167., 13., help, HAZE);
    if ready {
        p.rect([57., h - 128., 215., 50.], PEAR, 1.);
        p.text(
            79.,
            h - 110.,
            14.,
            if held.is_some() {
                keys.choose("ENTER  RESUME", "A  RESUME", "CROSS  RESUME")
            } else {
                keys.choose("ENTER  DEPART", "A  DEPART", "CROSS  DEPART")
            },
            PINE,
        );
        p.rect([283., h - 128., 190., 50.], 0x08443b, 1.);
        let guide = keys.choose("G  GUIDE", "Y  GUIDE", "TRIANGLE GUIDE");
        let size = 14_f32.min(154. / guide.len() as f32);
        p.text(
            if guide.len() > 9 { 301. } else { 323. },
            h - 110.,
            size,
            guide,
            CREAM,
        );
    } else if !end {
        p.text(61., h - 112., 16., "NOT ENOUGH SUPPLIES", RED);
    }
    let exit = keys.choose(
        "ESC   SAVE AND EXIT",
        "MENU   SETTINGS AND EXIT",
        "OPTIONS   SETTINGS AND EXIT",
    );
    p.text(61., h - 52., 14., exit, CREAM);
    if let Some(receipt) = done.last() {
        let x = w - 412.;
        p.rect([x, 34., 377., 81.], PINE, 0.94);
        p.rect([x, 34., 3., 81.], PEAR, 1.);
        gem(&mut p, x + 26., 59., 10., JADE);
        p.text(
            x + 47.,
            53.,
            12.,
            &format!("{} DELIVERED", done.len()),
            JADE,
        );
        fit(
            &mut p,
            [x + 23., 80., 337., 14.],
            receipt["title"].as_str().unwrap(),
            receipt["chapter"].as_str().unwrap(),
            CREAM,
        );
    }
    p.mesh
}
