use super::{Pilot, Trip};
use crate::client::{
    fight::TINT,
    hud::{Hud, Words},
    math::*,
    text::Message as M,
};
use taktvale_expedition::frontier::{Effect, Kind, Stage};
use taktvale_expedition::hunt::{ADVERSARY, Hunt, Pattern};

const INK: u32 = 0x0c1b20;
const PAPER: u32 = 0xfff2d7;
const SAND: u32 = 0xffcb73;
const MINT: u32 = 0x88f4ca;
const WARM: u32 = 0xff9355;
const PALE: u32 = 0xafcbd0;
const TOLD: u32 = 77;

fn told(effect: Effect) -> M<'static> {
    match effect {
        Effect::Gathered => M::Added,
        Effect::Forged => M::GearReady,
        Effect::Built => M::CampLit,
        Effect::Reached => M::OnTrail,
        Effect::Ate => M::Restored,
        Effect::Entered => M::Entered,
        Effect::Delivered => M::SignalLit,
        Effect::Nothing => M::Closer,
        Effect::Regrowing => M::Regrowing,
        Effect::Full => M::PackFull,
        Effect::Shortage => M::NeedSupplies,
        Effect::NeedGear => M::ForgeGear,
        Effect::NeedFire => M::BuildHearth,
        Effect::NeedParty => M::NeedParty,
        Effect::NeedSeal => M::NeedSeal,
        Effect::AlreadyDone => M::Done,
        Effect::NoFood => M::NoBerries,
        Effect::Warm => M::AlreadyWarm,
    }
}

fn place(kind: Kind) -> M<'static> {
    match kind {
        Kind::Timber => M::Timber,
        Kind::Stone => M::Stone,
        Kind::Berries => M::Berries,
        Kind::Forge => M::Forge,
        Kind::Hearth => M::Hearth,
        Kind::Den => M::Den,
        Kind::Beacon => M::Beacon,
        Kind::Post => M::Post,
    }
}

fn meter(ui: &mut Hud, [x, y, w, h]: [f32; 4], part: f32, tint: u32) {
    ui.rect(x - 1., y - 1., w + 2., h + 2., INK, 0.91);
    ui.rect(x, y, w, h, PAPER, 0.19);
    ui.rect(x, y, w * part.clamp(0., 1.), h, tint, 0.97);
}

fn vital(words: Words, ui: &mut Hud, slot: usize, state: &M<'static>, value: u32) {
    let (player, value) = ((slot + 1).to_string(), value.to_string());
    let line = M::Vital {
        player: &player,
        state,
        value: &value,
    };
    words.put(ui, [29., 82., 220., 14.], line, TINT[slot])
}

fn title(g: &Trip, words: Words, ui: &mut Hud) {
    ui.veil([0., 0., 240., 128.], 0.88, 0.8);
    ui.veil([240., 0., 110., 128.], 0.8, 0.);
    ui.sigil(40., 42., 15., SAND);
    ui.text(68., 23., 2.83, "EMBERFORD", PAPER);
    let tick = g.at().to_string();
    let status = match g.pilot {
        _ if g.done() => M::Finished,
        _ if g.link.as_ref().is_some_and(|l| l.finished.is_some()) => M::Finished,
        _ if g.desk.paused => M::Paused,
        Pilot::Local => M::Play,
        Pilot::Demo => M::Demo,
        Pilot::Replay => M::Replay,
        Pilot::Guide => M::Guided,
    };
    let row = [status, M::Time { tick: &tick }];
    words.row(ui, [68., 53., 240., 12.], &row, SAND, false);
    if let Some(link) = &g.link {
        let count = link.players.count_ones().to_string();
        let role = if link.hosting { &M::Host } else { &M::Guest };
        ui.rect(21., 148., 212., 26., INK, 0.76);
        let party = M::Party {
            role,
            count: &count,
        };
        words.put(ui, [31., 155., 192., 12.], party, MINT)
    }
}

fn attack(hunt: &Hunt) -> Option<(M<'static>, u32, f32)> {
    let state = hunt.state();
    let cast = state.boss.cast.filter(|_| state.boss.hp > 0)?;
    let step = hunt.pattern(cast.index);
    let age = state.tick.saturating_sub(1).saturating_sub(cast.start);
    let start = u32::from(step.windup);
    let end = start + u32::from(step.active);
    let name = match step.kind {
        Pattern::Sweep => M::HornSweep,
        Pattern::Crash => M::FallingBell,
        Pattern::Ripple => M::GroundWave,
    };
    Some(if age < start {
        (name, SAND, age as f32 / start as f32)
    } else if age < end {
        (name, WARM, 1.)
    } else {
        let left = 1. - (age - end) as f32 / f32::from(step.recovery.max(1));
        (M::CrownOpen, MINT, left)
    })
}

fn guardian(g: &Trip, words: Words, ui: &mut Hud) {
    let hunt = g.game().hunt();
    let boss = hunt.state().boss;
    let name = if boss.hp == 0 {
        M::Recovered
    } else {
        M::Bellback
    };
    ui.rect(418., 16., 444., 62., INK, 0.79);
    ui.diamond(439., 36., 7., WARM);
    words.put(ui, [458., 28., 270., 17.], name, PAPER);
    let hp = boss.hp.to_string();
    words.put(ui, [785., 29., 62., 15.], M::Literal(&hp), SAND);
    let whole = g.game().mission().boss.health as f32;
    meter(ui, [435., 60., 410., 6.], boss.hp as f32 / whole, WARM);
    if let Some((name, tint, part)) = attack(hunt) {
        ui.rect(530., 84., 220., 31., INK, 0.78);
        words.row(ui, [540., 90., 200., 13.], &[name], tint, true);
        meter(ui, [545., 109., 190., 2.], part, tint)
    }
}

fn party(g: &Trip, words: Words, lens: Lens, ui: &mut Hud) {
    let state = g.game().hunt().state();
    let own = state.members[g.slot];
    vital(words, ui, g.slot, &M::Health, own.hp.into());
    meter(ui, [29., 105., 188., 6.], f32::from(own.hp) / 100., MINT);
    let stamina = f32::from(own.stamina) / 100.;
    meter(ui, [29., 118., 156., 4.], stamina, SAND);
    let others = (0..4).filter(|&i| i != g.slot);
    for (row, i) in others.enumerate() {
        let (m, y) = (&state.members[i], 188. + 21. * row as f32);
        let tint = if m.online { TINT[i] } else { PALE };
        ui.rect(21., y - 6., 212., 20., INK, 0.62);
        ui.text(31., y, 1.6, &format!("P{}", i + 1), tint);
        let line = [66., y - 1., 156., 11.];
        if !m.online {
            words.put(ui, line, M::Gone, PALE)
        } else if m.hp == 0 {
            let left = m.recover_at.saturating_sub(state.tick).div_ceil(60);
            let seconds = &left.to_string();
            words.put(ui, line, M::Down { seconds }, WARM)
        } else {
            meter(ui, [66., y + 2., 152., 4.5], f32::from(m.hp) / 100., tint)
        }
        let head = lens.project(g.feet(i) + Y * 2.16);
        if let Some((x, v)) = head
            && (0.02..0.98).contains(&x)
            && (0.23..0.81).contains(&v)
        {
            ui.diamond(x * 1280., v * 720., 6., INK);
            ui.diamond(x * 1280., v * 720., 4., tint)
        }
    }
}

fn damage(g: &Trip, lens: Lens, ui: &mut Hud) {
    let tick = g.game().hunt().state().tick.saturating_sub(1);
    let mut taken = Vec::<(f32, f32)>::new();
    for hit in g.battle.effects.iter().rev() {
        let age = tick.saturating_sub(hit.tick) as f32;
        let lift = if hit.target == ADVERSARY { 0.69 } else { 0.32 };
        let at = lens.project(g.den() + hit.at + Y * (lift + age * 0.042));
        let Some((x, v)) =
            at.filter(|(x, v)| (0.025..0.975).contains(x) && (0.03..0.83).contains(v))
        else {
            continue;
        };
        let spread = ((hit.tick * 17 + u32::from(hit.damage)) % 29) as f32 - 14.;
        let (x, mut y) = (x * 1280. + spread, (v * 720.).max(125.));
        let close = |y: f32| move |&(u, w): &(f32, f32)| (x - u).abs() < 58. && (y - w).abs() < 27.;
        while taken.iter().any(close(y)) {
            y += 28.
        }
        if y < 570. {
            taken.push((x, y));
            let label = hit.damage.to_string();
            let left = x - label.len() as f32 * 9.;
            ui.text(left + 2., y + 2., 3., &label, INK);
            ui.text(left, y, 3., &label, hit.colour)
        }
    }
}

fn trail(g: &Trip, words: Words, lens: Lens, ui: &mut Hud) {
    let game = g.game();
    let (own, camp) = (game.state().team[g.slot], game.state().camp);
    let heat = if game.sheltered(g.slot) {
        &M::Sheltered
    } else if game.mission().land.elevation(own.at) < 0 {
        &M::Wading
    } else {
        &M::Warmth
    };
    vital(words, ui, g.slot, heat, own.warmth.into());
    let tint = if own.warmth < 35 { WARM } else { MINT };
    meter(ui, [29., 105., 188., 6.], own.warmth as f32 / 100., tint);

    ui.veil([804., 0., 90., 118.], 0., 0.78);
    ui.veil([894., 0., 386., 118.], 0.78, 0.86);
    let goal = if camp.delivered {
        M::SignalLit
    } else if camp.seal {
        M::LightSignal
    } else if !camp.gear {
        M::ForgeGear
    } else if !camp.fire {
        M::BuildHearth
    } else {
        M::EnterDen
    };
    words.put(ui, [910., 27., 340., 18.], goal, PAPER);
    let held = [camp.timber, camp.stone, camp.berries].map(|n| n.to_string());
    let items = [&M::Timber, &M::Stone, &M::Berries];
    let stock = [0, 1, 2].map(|i| M::Stock {
        item: items[i],
        count: &held[i],
    });
    words.row(ui, [910., 59., 340., 12.], &stock, SAND, false);
    let next = game.next_site(g.slot).zip(game.next_point(g.slot));
    let Some((site, point)) = next.filter(|_| !g.done()) else {
        return;
    };
    let site = &game.mission().land.sites[site];
    let feet = g.feet(g.slot);
    let away = (g.chart.cell(site.at) - feet).length();
    let metres = format!("{away:.0}");
    let there = M::Distance {
        place: &place(site.kind),
        metres: &metres,
    };
    words.put(ui, [910., 86., 340., 13.], there, MINT);
    let mark = g.chart.feet(point) + Y * 2.73;
    let seen = lens.project(mark);
    let inside = |(x, y)| (0.05..=0.95).contains(&x) && (0.06..=0.93).contains(&y);
    if away > 2. && !seen.is_some_and(inside) {
        let side = (mark - feet).dot(lens.right).signum();
        let x = 640. + 599. * side;
        for t in [-1., 1.] {
            ui.stroke([x, 345.], [x - side * 14., 345. + t * 11.], 4., SAND)
        }
    }
}

fn prompts(g: &Trip, words: Words, ui: &mut Hud) {
    let mut items = vec![];
    if matches!(g.pilot, Pilot::Demo | Pilot::Replay) {
        items.push(("1-4", M::Player));
        if g.desk.paused && !g.done() {
            items.push((".", M::Step))
        }
    } else if g.pilot == Pilot::Local && g.fighting() {
        items.extend([
            ("J", M::Light),
            ("K", M::Heavy),
            ("SHIFT", M::Dodge),
            ("SPACE", M::Jump),
        ])
    } else if g.pilot == Pilot::Local {
        items.extend([("E", M::Use), ("Q", M::Eat)])
    }
    match g.pilot {
        Pilot::Local => items.push(("G", M::Guide)),
        Pilot::Guide => items.push(("G", M::TakeOver)),
        _ => {}
    }
    if g.link.is_none() && !g.done() {
        let word = if g.desk.paused { M::Continue } else { M::Pause };
        items.push(("P", word))
    }
    items.extend([("C", M::View), ("F4", M::Settings)]);
    let left = 1261. - 126. * items.len() as f32;
    ui.veil([left - 90., 640., 90., 52.], 0., 0.75);
    ui.veil([left, 640., 1280. - left, 52.], 0.75, 0.89);
    words.prompts(ui, left, &items)
}

fn message<'a>(g: &Trip, words: Words<'a>) -> Option<M<'a>> {
    let link = g.link.as_ref();
    if link.is_some_and(|l| l.failure.is_some()) {
        return Some(M::Lost);
    }
    if link.is_some_and(|l| !l.joined) {
        return Some(M::Joining);
    }
    if link.is_some_and(|l| l.finished.is_some()) && !g.done() {
        return Some(M::Closed);
    }
    if g.done() {
        return Some(match g.game().state().stage {
            Stage::Won => M::Complete,
            Stage::Frozen => M::Frozen,
            _ if g.game().finished() => M::TimeUp,
            _ => M::RecordEnd,
        });
    }
    let fresh = g.feedback.filter(|f| g.at().saturating_sub(f.1) < TOLD);
    if let Some((effect, _)) = fresh {
        return Some(told(effect));
    }
    let near = g.pilot == Pilot::Local && !g.fighting() && g.game().nearby(g.slot).is_some();
    near.then(|| M::Prompt {
        key: words.key("E"),
        action: &M::Use,
    })
}

pub fn draw(g: &Trip, lens: Lens, size: [u32; 2]) -> Hud {
    let words = Words::new(&g.desk.menu, size);
    let mut ui = Hud::default();
    title(g, words, &mut ui);
    if g.fighting() {
        guardian(g, words, &mut ui);
        party(g, words, lens, &mut ui);
        damage(g, lens, &mut ui)
    } else {
        trail(g, words, lens, &mut ui)
    }
    prompts(g, words, &mut ui);
    if let Some(text) = message(g, words) {
        ui.rect(420., 580., 440., 38., INK, 0.82);
        words.row(&mut ui, [440., 591., 400., 16.], &[text], PAPER, true)
    }
    ui
}
