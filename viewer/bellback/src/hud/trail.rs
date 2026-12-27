use super::{CREAM, Driver, GOLD, JADE, Panel, RED, TINT, bar, gem};
use taktvale_action::frontier::{Game, Kind, M, Stage, units};
use taktvale_bellback::mesh::Mesh;

fn goal(game: &Game, seat: usize) -> String {
    let state = game.state();
    match state.stage {
        Stage::Won => return "SEAL DELIVERED".into(),
        Stage::Frozen => {
            return state
                .team
                .iter()
                .position(|p| p.warmth == 0)
                .map_or_else(|| "PARTY FROZEN".into(), |i| format!("P{} FROZEN", i + 1));
        }
        _ if game.finished() => return "TIME LIMIT REACHED".into(),
        _ => {}
    }
    if let Some(site) = game
        .next_site(seat)
        .and_then(|i| game.mission().land.sites.get(i))
    {
        return format!("NEXT  {}", site.id.replace('-', " "));
    }
    let camp = state.camp;
    let costs = game.mission().costs;
    let enough = |[timber, stone]: [u8; 2]| camp.timber >= timber && camp.stone >= stone;
    if camp.seal {
        "DELIVER THE SEAL"
    } else if !camp.gear {
        if enough(costs.gear) {
            "FORGE GEAR"
        } else {
            "GATHER FOR GEAR"
        }
    } else if !camp.fire {
        if enough(costs.fire) {
            "LIGHT THE HEARTH"
        } else {
            "GATHER FOR THE HEARTH"
        }
    } else {
        "ASSEMBLE AT THE DEN"
    }
    .into()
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
        Stage::Won => ("COMPLETE", JADE),
        Stage::Frozen => ("FROZEN", RED),
        _ if game.finished() => ("UNFINISHED", GOLD),
        Stage::Return => ("RETURN", JADE),
        _ => ("APPROACH", GOLD),
    };

    p.plaque(22., 20., 428., 104.);
    p.text(40., 33., 11., "EXPEDITION", CREAM);
    p.text(183., 33., 11., phase, colour);
    p.text(40., 54., 14., &goal(game, seat), colour);
    p.text(
        40.,
        77.,
        11.,
        &format!(
            "TIMBER {}   STONE {}   BERRIES {}",
            camp.timber, camp.stone, camp.berries
        ),
        CREAM,
    );
    p.text(
        40.,
        99.,
        10.,
        if camp.gear {
            "GEAR READY"
        } else {
            "GEAR NEEDED"
        },
        if camp.gear { JADE } else { GOLD },
    );
    p.text(
        160.,
        99.,
        10.,
        if camp.fire {
            "HEARTH LIT"
        } else {
            "HEARTH UNLIT"
        },
        if camp.fire { JADE } else { GOLD },
    );
    if camp.seal || camp.delivered {
        p.text(
            297.,
            99.,
            10.,
            if camp.delivered {
                "SEAL DELIVERED"
            } else {
                "SEAL HELD"
            },
            JADE,
        );
    }

    p.plaque(22., h - 86., 304., 64.);
    gem(&mut p, 41., h - 69., 7., TINT[seat]);
    p.text(56., h - 75., 11., &format!("P{} VIEW", seat + 1), CREAM);
    p.text(162., h - 75., 11., "TEAM WARMTH", JADE);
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
        Driver::Party(link) if link.waiting => "PARTY LOBBY",
        Driver::Party(link) if link.ended => "PARTY ENDED",
        Driver::Party(link) if link.guide => "PARTY GUIDE",
        Driver::Party(_) => "PARTY LIVE",
        Driver::Solo { guide: true } if paused => "GUIDE PAUSED",
        Driver::Solo { .. } if paused => "SOLO PAUSED",
        Driver::Solo { guide: true } => "SOLO GUIDE",
        Driver::Solo { guide: false } => "SOLO LIVE",
        Driver::Replay if paused => "REPLAY PAUSED",
        Driver::Replay => "REPLAY",
    };
    let panel_x = w - 211.;
    let linked = if let Driver::Party(link) = driver {
        Some(link.players)
    } else {
        None
    };
    p.plaque(panel_x, 20., 189., if linked.is_some() { 76. } else { 54. });
    p.text(
        panel_x + 18.,
        32.,
        12.,
        mode,
        if paused { GOLD } else { JADE },
    );
    p.text(
        panel_x + 18.,
        52.,
        11.,
        &format!("TICK {}", state.tick),
        CREAM,
    );
    if let Some(linked) = linked {
        p.text(panel_x + 18., 72., 10., "LINKED", CREAM);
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
                hints.line(&mut p, [x + 15., h - 43.], 11., 400., hints.step(), CREAM);
            }
            Driver::Solo { .. } | Driver::Party(_) => {
                let x = w - 451.;
                p.plaque(x, h - 72., 429., 50.);
                let controls = format!("WASD MOVE  E USE  Q EAT  {}", driver.handoff());
                hints.line(&mut p, [x + 15., h - 61.], 10., 400., &controls, CREAM);
                let info = if matches!(driver, Driver::Solo { .. }) {
                    hints.keys.when_gamepad(
                        "TAB PAUSE   H HELP   ESC SAVE",
                        "TAB PAUSE  H HELP  F4 SETTINGS",
                    )
                } else {
                    hints
                        .keys
                        .when_gamepad("H HELP   ESC SAVE", "H HELP   F4 SETTINGS / EXIT")
                };
                hints.line(&mut p, [x + 15., h - 40.], 10., 400., info, JADE);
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

fn prompt(game: &Game, seat: usize) -> Option<&'static str> {
    let i = game.nearby(seat)?;
    let state = game.state();
    let next = game.next_site(seat) == Some(i);
    let site = &game.mission().land.sites[i];
    Some(match site.kind {
        Kind::Timber | Kind::Stone | Kind::Berries if state.renew[i] > game.wildlife().tick() => {
            if next {
                "REGROWING"
            } else {
                return None;
            }
        }
        Kind::Timber | Kind::Stone | Kind::Berries => "E  GATHER",
        Kind::Post if next => "E  RALLY",
        Kind::Forge if !state.camp.gear => "E  FORGE",
        Kind::Hearth if !state.camp.fire => "E  LIGHT FIRE",
        Kind::Den if state.stage == Stage::Explore => "E  ASSEMBLE",
        Kind::Beacon if state.camp.seal => "E  DELIVER",
        _ if next => "E  USE",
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
    if let Some(text) = prompt(game, seat) {
        p.plaque(x - 6., y + 59., 195., 32.);
        hints.line(p, [x + 8., y + 69.], 11., 173., text, JADE);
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
        std::array::from_fn(|i| (i64::from(target[i]) - i64::from(at[i])) as f32 / M as f32);
    let distance = delta[0].hypot(delta[1]);
    p.plaque(x, y, 189., 51.);
    p.text(x + 51., y + 10., 10., "WAYPOINT", CREAM);
    let cx = x + 27.;
    let cy = y + 25.;
    if distance <= 0.15 {
        gem(p, cx, cy, 6., JADE);
        p.text(x + 51., y + 29., 11., "HERE", JADE);
    } else {
        let [dx, dy] = bearing(delta, azimuth).map(|a| a / distance);
        let tip = [cx + 10. * dx, cy + 10. * dy];
        let [u, v] = [cx + 2.5 * dx, cy + 2.5 * dy];
        p.line([cx - 9. * dx, cy - 9. * dy], tip, 1.8, GOLD);
        p.line([u - 5. * dy, v + 5. * dx], tip, 1.8, GOLD);
        p.line([u + 5. * dy, v - 5. * dx], tip, 1.8, GOLD);
        let label = if distance < 10. {
            format!("{distance:.1} M")
        } else {
            format!("{distance:.0} M")
        };
        p.text(x + 51., y + 29., 11., &label, GOLD);
    }
}

#[cfg(test)]
mod tests {
    use super::bearing;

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
