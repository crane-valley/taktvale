use super::M;
use super::{CREAM, Driver, GOLD, JADE, Panel, RED, TINT, bar, gem};
use taktvale_action::frontier::{Game, Kind, M as METRE, Stage, units};
use taktvale_bellback::mesh::Mesh;

use crate::{game_text::Decimal, titles::site_name};

fn objective(game: &Game) -> M<'static> {
    let state = game.state();
    let camp = state.camp;
    let costs = game.mission().costs;
    let enough = |[timber, stone]: [u8; 2]| camp.timber >= timber && camp.stone >= stone;
    if camp.seal {
        M::BringSeal
    } else if !camp.gear {
        if enough(costs.gear) {
            M::ForgeGear
        } else {
            M::GatherGear
        }
    } else if !camp.fire {
        if enough(costs.fire) {
            M::LightHearth
        } else {
            M::GatherHearth
        }
    } else {
        M::AssembleDen
    }
}

pub(super) fn draw(
    mut p: Panel,
    game: &Game,
    seat: usize,
    [w, h]: [f32; 2],
    paused: bool,
    hints: super::Hints<'_>,
    status: (Driver, f32),
) -> Mesh {
    let (driver, azimuth) = status;
    let state = game.state();
    let camp = state.camp;
    let (phase, colour) = match state.stage {
        Stage::Won => (M::Complete, JADE),
        Stage::Frozen => (M::Frozen, RED),
        _ if game.finished() => (M::Unfinished, GOLD),
        Stage::Return => (M::Return, JADE),
        _ => (M::Approach, GOLD),
    };

    p.plaque(22., 20., 428., 104.);
    hints.line(&mut p, [40., 33., 135., 11.], &[M::Expedition], CREAM);
    hints.line(&mut p, [183., 33., 242., 11.], &[phase], colour);
    let site;
    let player;
    let goal = match state.stage {
        Stage::Won => M::Delivered,
        Stage::Frozen => match state.team.iter().position(|p| p.warmth == 0) {
            None => M::PartyFrozen,
            Some(i) => {
                player = (i + 1).to_string();
                M::FrozenPlayer { player: &player }
            }
        },
        _ if game.finished() => M::TimeUp,
        _ => {
            if let Some(next) = game
                .next_site(seat)
                .and_then(|i| game.mission().land.sites.get(i))
            {
                site = site_name(&next.id);
                M::Next { site: &site }
            } else {
                objective(game)
            }
        }
    };
    hints.line(&mut p, [40., 54., 390., 14.], &[goal], colour);
    hints.line(
        &mut p,
        [40., 77., 390., 11.],
        &[M::Supplies {
            wood: &camp.timber.to_string(),
            stone: &camp.stone.to_string(),
            berries: &camp.berries.to_string(),
        }],
        CREAM,
    );
    hints.line(
        &mut p,
        [40., 99., 112., 10.],
        &[if camp.gear {
            M::Equipped
        } else {
            M::Unequipped
        }],
        if camp.gear { JADE } else { GOLD },
    );
    hints.line(
        &mut p,
        [160., 99., 129., 10.],
        &[if camp.fire { M::Lit } else { M::Unlit }],
        if camp.fire { JADE } else { GOLD },
    );
    if camp.seal || camp.delivered {
        hints.line(
            &mut p,
            [297., 99., 136., 10.],
            &[if camp.delivered {
                M::Delivered
            } else {
                M::SealHeld
            }],
            JADE,
        );
    }

    p.plaque(22., h - 86., 304., 64.);
    gem(&mut p, 41., h - 69., 7., TINT[seat]);
    hints.line(
        &mut p,
        [56., h - 75., 100., 11.],
        &[M::Perspective {
            player: &(seat + 1).to_string(),
        }],
        CREAM,
    );
    hints.line(&mut p, [162., h - 75., 148., 11.], &[M::Warmth], JADE);
    for (slot, traveler) in state.team.iter().enumerate() {
        let x = 38. + slot as f32 * 69.;
        let label = format!("P{} {:>3}", slot + 1, traveler.warmth);
        let hue = match traveler.warmth {
            0..=25 => RED,
            26..=55 => GOLD,
            _ => TINT[slot],
        };
        p.text(x, h - 54., 10., &label, hue);
        bar(
            &mut p,
            [x, h - 36., 59., 4.],
            f32::from(traveler.warmth) / 100.,
            hue,
        );
    }

    let mode = match driver {
        Driver::Party(link) if link.waiting => M::LobbyParty,
        Driver::Party(link) if link.ended => M::EndParty,
        Driver::Party(link) if link.guide => M::GuideParty,
        Driver::Party(_) => M::LiveParty,
        Driver::Solo { guide: true } if paused => M::GuidePaused,
        Driver::Solo { .. } if paused => M::SoloPaused,
        Driver::Solo { guide: true } => M::SoloGuide,
        Driver::Solo { guide: false } => M::SoloLive,
        Driver::Replay if paused => M::ReplayPaused,
        Driver::Replay => M::Replay,
    };
    let panel_x = w - 211.;
    let linked = if let Driver::Party(link) = driver {
        Some(link.players)
    } else {
        None
    };
    p.plaque(panel_x, 20., 189., if linked.is_some() { 76. } else { 54. });
    hints.line(
        &mut p,
        [panel_x + 18., 32., 156., 12.],
        &[mode],
        if paused { GOLD } else { JADE },
    );
    hints.line(
        &mut p,
        [panel_x + 18., 52., 156., 11.],
        &[M::Time {
            tick: &state.tick.to_string(),
        }],
        CREAM,
    );
    if let Some(linked) = linked {
        hints.line(&mut p, [panel_x + 18., 72., 68., 10.], &[M::Linked], CREAM);
        for (i, tint) in TINT.into_iter().enumerate() {
            let x = panel_x + 93. + i as f32 * 19.;
            let color = if linked & (1 << i) != 0 {
                tint
            } else {
                0x627382
            };
            p.text(x, 72., 10., &format!("{}", i + 1), color);
        }
    }
    let navigation = match driver {
        Driver::Replay => false,
        Driver::Solo { .. } => true,
        Driver::Party(link) => !link.waiting && !link.ended,
    };
    if navigation && !game.finished() {
        waypoint(
            &mut p,
            game,
            seat,
            azimuth,
            hints,
            panel_x,
            if linked.is_some() { 104. } else { 82. },
        );
    }
    if hints.visible {
        match driver {
            Driver::Replay => {
                let x = w - 451.;
                p.plaque(x, h - 54., 429., 32.);
                hints.line(&mut p, [x + 15., h - 43., 400., 11.], &hints.step(), CREAM);
            }
            Driver::Solo { .. } | Driver::Party(_) => {
                let x = w - 451.;
                p.plaque(x, h - 72., 429., 50.);
                let keys = hints.keys();
                hints.line(
                    &mut p,
                    [x + 15., h - 61., 400., 10.],
                    &[
                        M::prompt(&keys.text("WASD"), &M::Move),
                        M::prompt(keys.key("E"), &M::Use),
                        M::prompt(keys.key("Q"), &M::Eat),
                        M::prompt(keys.key("G"), driver.handoff()),
                    ],
                    CREAM,
                );
                let info = [
                    M::prompt(keys.key("TAB"), &M::Pause),
                    M::prompt(keys.key("H"), &M::Help),
                    hints.exit(),
                ];
                let start = usize::from(matches!(driver, Driver::Party(_)));
                hints.line(&mut p, [x + 15., h - 40., 400., 10.], &info[start..], JADE);
            }
        }
    }
    p.mesh
}

fn bearing([x, z]: [f32; 2], azimuth: f32) -> [f32; 2] {
    let (sin, cos) = azimuth.to_radians().sin_cos();
    // With azimuth 0 the camera looks toward -Z; at -90 it looks toward +X.
    [x * cos - z * sin, x * sin + z * cos]
}

fn prompt(game: &Game, seat: usize, key: &'static str) -> Option<M<'static>> {
    let i = game.nearby(seat)?;
    let state = game.state();
    let next = game.next_site(seat) == Some(i);
    let site = &game.mission().land.sites[i];
    Some(match site.kind {
        Kind::Timber | Kind::Stone | Kind::Berries if state.renew[i] > game.wildlife().tick() => {
            if next {
                M::Regrowing
            } else {
                return None;
            }
        }
        Kind::Timber | Kind::Stone | Kind::Berries => M::prompt(key, &M::Gather),
        Kind::Post if next => M::prompt(key, &M::Rally),
        Kind::Forge if !state.camp.gear => M::prompt(key, &M::Forge),
        Kind::Hearth if !state.camp.fire => M::prompt(key, &M::Ignite),
        Kind::Den if state.stage == Stage::Explore => M::prompt(key, &M::Assemble),
        Kind::Beacon if state.camp.seal => M::prompt(key, &M::Deliver),
        _ if next => M::prompt(key, &M::Use),
        _ => return None,
    })
}

fn waypoint(
    p: &mut Panel,
    game: &Game,
    seat: usize,
    azimuth: f32,
    hints: super::Hints<'_>,
    x: f32,
    y: f32,
) {
    if let Some(text) = prompt(game, seat, hints.keys().key("E")) {
        p.plaque(x - 6., y + 59., 195., 32.);
        hints.line(p, [x + 8., y + 69., 173., 11.], &[text], JADE);
    }
    let target = game.next_point(seat).or_else(|| {
        game.next_site(seat)
            .and_then(|i| game.mission().land.sites.get(i))
            .map(|site| units(site.at))
    });
    let Some(target) = target.filter(|_| azimuth.is_finite()) else {
        return;
    };
    let at = game.state().team[seat].at;
    let delta: [f32; 2] =
        std::array::from_fn(|i| (i64::from(target[i]) - i64::from(at[i])) as f32 / METRE as f32);
    let distance = delta[0].hypot(delta[1]);
    p.plaque(x, y, 189., 51.);
    hints.line(p, [x + 51., y + 10., 126., 10.], &[M::Waypoint], CREAM);
    let cx = x + 27.;
    let cy = y + 25.;
    if distance <= 0.15 {
        gem(p, cx, cy, 6., JADE);
        hints.line(p, [x + 51., y + 29., 126., 11.], &[M::Here], JADE);
    } else {
        let [dx, dy] = bearing(delta, azimuth).map(|a| a / distance);
        let tip = [cx + 10. * dx, cy + 10. * dy];
        let [u, v] = [cx + 2.5 * dx, cy + 2.5 * dy];
        p.line([cx - 9. * dx, cy - 9. * dy], tip, 1.8, GOLD);
        p.line([u - 5. * dy, v + 5. * dx], tip, 1.8, GOLD);
        p.line([u + 5. * dy, v - 5. * dx], tip, 1.8, GOLD);
        hints.line(
            p,
            [x + 51., y + 29., 126., 11.],
            &[M::Metres {
                distance: waypoint_distance(distance),
            }],
            GOLD,
        );
    }
}

fn waypoint_distance(distance: f32) -> Decimal {
    // Widen before scaling so a second rounding cannot change a half-way case.
    let (units, places) = if distance < 10. {
        (f64::from(distance) * 10., 1)
    } else {
        (f64::from(distance), 0)
    };
    Decimal::from_scaled(units.round_ties_even() as i64, places).unwrap()
}

#[cfg(test)]
mod tests {
    use super::{M, bearing, waypoint_distance};

    #[test]
    fn waypoint_agreement_follows_the_displayed_precision() {
        for value in [
            0.16_f32, 0.95, 1., 1.05, 1.25, 1.75, 9.98, 10., 10.5, 11.5, 21.,
        ] {
            let digits = if value < 10. { 1 } else { 0 };
            let formatted = format!("{value:.digits$}");
            assert_eq!(waypoint_distance(value), formatted.parse().unwrap());
        }
        let label = |d| M::Metres {
            distance: waypoint_distance(d),
        };
        assert_eq!(label(1.).render("en"), "1.0 metres");
        assert_eq!(label(1.5).render("fr"), "1,5 mètre");
        assert_eq!(label(1.5).render("es-ES"), "1,5 metros");
        assert_eq!(label(21.).render("ru"), "21 метр");
    }

    #[test]
    fn waypoint_bearing_agrees_with_camera_axes() {
        for (delta, azimuth, want) in [
            ([0., -1.], 0., [0., -1.]),
            ([1., 0.], -90., [0., -1.]),
            ([0., 1.], -90., [1., 0.]),
            ([-1., 0.], 90., [0., -1.]),
        ] {
            let [x, y] = bearing(delta, azimuth);
            assert!((x - want[0]).abs() < 1e-5 && (y - want[1]).abs() < 1e-5);
        }
    }
}
