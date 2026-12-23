use taktvale_action::{
    frontier::{
        self, Button, Commands, Deployment, Input, Journal, MAX_SPANS, MAX_TICKS, Mission, Span,
        Supplies,
        crew::{Placement, Recording},
    },
    space3::{Position, WorldAnchor, WorldTick},
};
use taktvale_expedition::{FORMAT, MAX_PRODUCT, cook, identity, open, replay};

fn map() -> Mission {
    Mission::read(frontier::SAMPLE.as_bytes()).unwrap()
}

fn record(m: Mission, n: u32, custom: bool, at: Option<Placement>) -> Recording {
    let mut trip = Journal::new(m).unwrap();
    for t in 0..n {
        let mut cmd = Commands::default();
        if custom {
            cmd[1].button = if t % 2 == 0 {
                Button::Jump
            } else {
                Button::Dodge
            };
        }
        trip.step(cmd).unwrap();
    }
    Recording::capture(trip, at).unwrap()
}

fn placed() -> Placement {
    Placement {
        anchor: WorldAnchor::new(Position::new([-4_096_000_001, 153, 8_192_000_007]).unwrap()),
        first_tick: WorldTick((1u64 << 32) - 3),
    }
}

#[test]
fn initial_boundary_and_both_encodings_preserve_submitted_commands() {
    for (ticks, custom, kind, size) in [
        (0, false, "dense", 0),
        (1, false, "dense", 3),
        (2, false, "runs", 5),
        (25, true, "dense", 75),
        (400, false, "runs", 5),
    ] {
        let original = record(map(), ticks, custom, None);
        let product = cook(&original).unwrap();
        assert_eq!(&product[..8], FORMAT.as_bytes());
        let (restored, seen) = replay(&product, &identity(&product), Vec::new(), |v, g, _| {
            v.push(g.state().tick)
        })
        .unwrap();
        assert_eq!(seen, (1..=ticks).collect::<Vec<_>>());
        assert_eq!(restored.input_encoding, kind);
        assert_eq!(restored.input_bytes, size);
        assert_eq!(restored.recording, original);
        assert_eq!(cook(&restored.recording).unwrap(), product);
        if custom {
            assert_ne!(
                original.local().at(0).unwrap(),
                Journal::new(map()).unwrap().game().scripted()
            );
        }
    }
}

#[test]
fn equal_cost_uses_dense_and_partial_runs_survive_the_switch() {
    for (turns, expected) in [(4, "dense"), (5, "dense"), (6, "runs")] {
        let mut trip = Journal::new(map()).unwrap();
        for t in 0..turns {
            let mut row = Commands::default();
            if (1..=2).contains(&t) {
                row[3].button = Button::Dodge;
            }
            trip.step(row).unwrap();
        }
        let original = Recording::Local(trip.save());
        let data = cook(&original).unwrap();
        let loaded = open(&data, &identity(&data)).unwrap();
        assert_eq!(loaded.input_encoding, expected);
        assert_eq!(loaded.recording, original);
    }
}

#[test]
fn dispatch_placement_and_two_clocks_survive_a_real_fight() {
    let mut mission = map();
    mission.deployment = Some(Deployment {
        dispatch: "56789abcdef01234".repeat(4),
        supplies: Supplies {
            timber: 3,
            stone: 1,
            berries: 2,
        },
    });
    mission.format = 2;
    let mut trip = Journal::new(mission).unwrap();
    while trip.game().hunt().state().tick < 92 {
        assert!(!trip.game().finished());
        trip.step(trip.game().scripted()).unwrap();
    }
    let old = Recording::capture(trip, Some(placed())).unwrap();
    let product = cook(&old).unwrap();
    let restored = open(&product, &identity(&product)).unwrap();
    assert_eq!(restored.placement, Some(placed()));
    assert_eq!(restored.recording, old);
    assert_eq!(
        restored.recording.scripted_end().unwrap(),
        old.scripted_end().unwrap()
    );
    let Recording::Placed(world) = restored.recording else {
        panic!()
    };
    let log = world.verify().unwrap();
    assert_eq!(log.intervals().unwrap().len(), 2);
    assert!(log.world_tick().0 > u64::from(u32::MAX));
}

#[test]
fn maximum_control_table_preserves_order_and_high_input_codes() {
    let mut m = map();
    m.ticks = MAX_TICKS;
    m.land.herd = 1;
    m.controls = (0..MAX_SPANS as u32)
        .map(|i| Span {
            slot: (i % 4) as u8,
            tick: MAX_TICKS - MAX_SPANS as u32 + i,
            ticks: 1,
            input: Input {
                x: 1,
                z: 1,
                button: Button::Jump,
            },
        })
        .collect();
    let old = record(m, 1, false, None);
    let bytes = cook(&old).unwrap();
    assert_eq!(open(&bytes, &identity(&bytes)).unwrap().recording, old);
}

fn reject(bytes: &[u8], reason: &str) {
    assert_eq!(open(bytes, &identity(bytes)).err(), Some(reason));
}

#[test]
fn wrong_id_and_truncation_never_reach_turn_processing() {
    let mut bytes = cook(&record(map(), 17, false, None)).unwrap();
    let id = identity(&bytes);
    for at in 0..bytes.len() {
        bytes[at] ^= 1;
        assert_eq!(open(&bytes, &id).err(), Some("product_digest"));
        bytes[at] ^= 1;
        assert!(
            open(&bytes[..at], &identity(&bytes[..at])).is_err(),
            "accepted {at}"
        );
    }
    assert_eq!(open(&bytes, &id.to_uppercase()).err(), Some("invalid_id"));
    assert_eq!(open(&bytes, "").err(), Some("invalid_id"));
    reject(&vec![0; MAX_PRODUCT + 1], "product_limit");
}

#[test]
fn rehashed_malformed_metadata_cannot_redirect_routes_or_replace_the_mission() {
    let old = record(map(), 0, false, None);
    let bytes = cook(&old).unwrap();
    let m = &old.local().mission;
    let land = 112 + 7 + 32;
    let props = land + 17 + m.land.hills.len() * 11;
    let sites = props + m.land.props.len() * 9;
    let names = sites + m.land.sites.len() * 10;
    let lengths = names + m.land.sites.iter().map(|site| site.id.len()).sum::<usize>();
    let targets = lengths + 4;
    let spans = targets + m.routes.iter().map(Vec::len).sum::<usize>();
    let fight = spans + 4;
    assert_eq!(&bytes[fight..fight + 8], b"TVENCT01");
    for (at, value, why) in [
        (0, 0, "product_version"),
        (12, 2, "product_flags"),
        (13, 2, "turn_encoding"),
        (14, 1, "product_flags"),
        (15, 1, "product_flags"),
        (112, 0, "mission_version"),
        (land + 2, 255, "land_count"),
        (props + 8, 250, "prop_tag"),
        (sites + 8, 250, "site_tag"),
        (names, 0, "site_id"),
        (lengths, 33, "route_length"),
        (targets, 48, "route_reference"),
        (spans + 1, 255, "span_count"),
        (fight - 1, 255, "encounter_length"),
        (fight, 0, "index_version"),
    ] {
        let mut bad = bytes.clone();
        bad[at] = value;
        reject(&bad, why);
    }
    for (at, why) in [
        (16, "mission_changed"),
        (48, "replay_diverged"),
        (80, "replay_diverged"),
        (fight + taktvale_encounter::INDEX_BYTES, "range_digest"),
    ] {
        let mut bad = bytes.clone();
        bad[at] ^= 1;
        reject(&bad, why);
    }
}

#[test]
fn reject_split_runs_unused_bits_bad_clocks_and_unverifiable_prefixes() {
    let good = cook(&record(map(), 32, false, Some(placed()))).unwrap();
    let n = good.len();
    let mut bad = good.clone();
    bad[112..120].copy_from_slice(&i64::MIN.to_le_bytes());
    reject(&bad, "invalid_anchor");
    bad.clone_from(&good);
    bad[136..144].copy_from_slice(&u64::MAX.to_le_bytes());
    reject(&bad, "world_tick_overflow");
    bad.clone_from(&good);
    bad[n - 2..].copy_from_slice(&0u16.to_le_bytes());
    reject(&bad, "empty_run");
    bad[n - 2..].copy_from_slice(&16u16.to_le_bytes());
    reject(&bad, "turn_count");
    bad.extend_from_within(n - 5..n);
    reject(&bad, "split_run");
    bad.clone_from(&good);
    bad[n - 5] |= 63;
    reject(&bad, "invalid_turn");
    bad.clone_from(&good);
    bad[13] = 0;
    bad.truncate(n - 5);
    for _ in 0..32 {
        bad.extend_from_slice(&good[n - 5..n - 2]);
    }
    reject(&bad, "turn_encoding");
    let mut dense = cook(&record(map(), 1, true, None)).unwrap();
    let last = dense.len() - 1;
    dense[last] |= 252;
    reject(&dense, "invalid_turn");
    let mut old = record(map(), 31, true, None).local().clone();
    old.lanes[0].replace_range(0..1, "!");
    assert!(cook(&Recording::Local(old)).is_err());
}

#[test]
fn json_and_cooked_indexes_observe_the_same_post_step_events() {
    use taktvale_action::frontier::{Events, Game, Stage};
    type Row = (u32, Stage, Events);
    fn observe(rows: &mut Vec<Row>, g: &Game, e: &Events) {
        rows.push((g.state().tick, g.state().stage, e.clone()));
    }
    let mut log = Journal::new(map()).unwrap();
    while log.game().hunt().state().tick < 72 {
        assert!(!log.game().finished());
        log.step(log.game().scripted()).unwrap();
    }
    let original = Recording::capture(log, Some(placed())).unwrap();
    let Recording::Placed(ref world) = original else {
        panic!()
    };
    let (placed, first) = world.verify_with(vec![], observe).unwrap();
    let (local, second) = original.local().verify_with(vec![], observe).unwrap();
    let binary = cook(&original).unwrap();
    let (loaded, third) = replay(&binary, &identity(&binary), vec![], observe).unwrap();
    assert_eq!(first.len(), original.local().tick as usize);
    assert_eq!(first, second);
    assert_eq!(first, third);
    assert_eq!(placed.save().unwrap(), *world);
    assert_eq!(local.save(), *original.local());
    assert_eq!(loaded.recording, original);

    let mut corrupt = original.local().clone();
    corrupt.trace = "f".repeat(64);
    assert_eq!(
        corrupt.verify_with(vec![], observe).err(),
        Some("replay_diverged")
    );
    let mut wrong = binary;
    wrong[48] ^= 1;
    assert_eq!(
        replay(&wrong, &identity(&wrong), vec![], observe).err(),
        Some("replay_diverged")
    );
}
