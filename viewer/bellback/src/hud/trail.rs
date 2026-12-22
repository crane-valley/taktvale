use super::{CREAM, GOLD, JADE, Panel, Party, RED, TINT, bar, gem};
use taktvale_action::frontier::{Game, Stage};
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
    hints: bool,
    party: Option<Party>,
) -> Mesh {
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

    let mode = match party {
        Some(link) if link.waiting => "PARTY LOBBY",
        Some(link) if link.ended => "PARTY ENDED",
        Some(link) if link.guide => "PARTY GUIDE",
        Some(_) => "PARTY LIVE",
        None if paused => "REPLAY PAUSED",
        None => "REPLAY",
    };
    p.plaque(w - 211., 20., 189., 54.);
    p.text(w - 193., 32., 12., mode, if paused { GOLD } else { JADE });
    p.text(w - 193., 52., 11., &format!("TICK {}", state.tick), CREAM);
    if hints && party.is_none() {
        let x = w - 451.;
        p.plaque(x, h - 54., 429., 32.);
        p.text(
            x + 15.,
            h - 43.,
            11.,
            "TAB PLAY / PAUSE   LEFT / RIGHT STEP",
            CREAM,
        );
    }
    p.mesh
}
