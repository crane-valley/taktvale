use std::io::Cursor;
use taktvale_action::hunt::{Button, Command, Offline, Override, PhasePlan, SAMPLE, Script, Shift};
use taktvale_encounter::{INDEX_BYTES, Index, Table, cook, identity, open, update};

fn sample() -> Script {
    Script::read(SAMPLE.as_bytes()).unwrap()
}

fn phased() -> Script {
    let mut script = sample();
    script.rules = 3;
    script.boss.phases = Some(PhasePlan {
        opening: vec![0, 1],
        shifts: vec![
            Shift {
                at_hp: 1800,
                cycle: vec![2, 0],
            },
            Shift {
                at_hp: 800,
                cycle: vec![1, 2, 1],
            },
        ],
    });
    for (i, button) in [
        Button::Wait,
        Button::Light,
        Button::Heavy,
        Button::Dodge,
        Button::Jump,
    ]
    .into_iter()
    .enumerate()
    {
        script.overrides.push(Override {
            slot: (i % 4) as u8,
            tick: i as u32 * 11,
            ticks: 5,
            command: Command {
                x: -1,
                z: 1,
                button,
            },
        });
    }
    script
}

fn bake(script: &Script) -> Vec<u8> {
    cook(&serde_json::to_vec(script).unwrap()).unwrap()
}
fn index(bytes: &[u8]) -> Index {
    Index::read(&bytes[..INDEX_BYTES], identity(bytes).unwrap()).unwrap()
}
fn reject(bytes: &[u8], reason: &str) {
    assert_eq!(open(bytes, identity(bytes).unwrap()).err(), Some(reason));
}

#[test]
fn all_rules_have_one_canonical_product() {
    let mut legacy = sample();
    legacy.rules = 1;
    for script in [legacy, sample(), phased()] {
        let product = bake(&script);
        let mut reordered = script.clone();
        reordered.overrides.reverse();
        assert_eq!(
            product,
            cook(&serde_json::to_vec_pretty(&reordered).unwrap()).unwrap()
        );
        let game = open(&product, identity(&product).unwrap()).unwrap();
        assert_eq!(game.script(), &script);
        assert_eq!(index(&product).ranges().len(), 7);
        assert_eq!(index(&product).size(), product.len());
    }
}

#[test]
fn reject_each_missing_suffix_and_each_single_byte_substitution() {
    let product = bake(&phased());
    let id = identity(&product).unwrap();
    for i in 0..product.len() {
        assert!(open(&product[..i], id).is_err(), "{i}");
        let mut damaged = product.clone();
        damaged[i] ^= 1;
        assert!(open(&damaged, id).is_err(), "{i}");
    }
    let mut longer = product;
    longer.push(0);
    assert_eq!(open(&longer, id).err(), Some("file_size"));
}

#[test]
fn malformed_index_is_rejected_even_with_a_matching_id() {
    let product = bake(&phased());
    for (at, reason) in [
        (7, "index_version"),
        (8, "index_size"),
        (12, "index_version"),
        (14, "index_version"),
        (16, "index_layout"),
        (18, "index_layout"),
        (20, "index_layout"),
        (24, "index_layout"),
        (28, "index_layout"),
        (16 + 48, "index_layout"),
        (16 + 48 * 6 + 8, "index_layout"),
    ] {
        let mut broken = product.clone();
        broken[at] ^= 0x40;
        reject(&broken, reason);
    }
    for field in [20, 24, 28] {
        let mut broken = product.clone();
        broken[field..field + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        reject(&broken, "index_layout");
    }
}

fn change_range(product: &[u8], table: Table, mutate: impl FnOnce(&mut [u8])) -> Vec<u8> {
    let directory = index(product);
    let (i, row) = directory
        .ranges()
        .iter()
        .enumerate()
        .find(|(_, r)| r.table == table)
        .unwrap();
    let mut bytes = product.to_vec();
    let payload = &mut bytes[row.offset..row.end()];
    mutate(payload);
    let hash = blake3::hash(payload);
    let at = 16 + 48 * i + 16;
    bytes[at..at + 32].copy_from_slice(hash.as_bytes());
    bytes
}

#[test]
fn authenticated_records_still_need_structural_and_rule_checks() {
    let product = bake(&phased());
    for (table, at, byte, reason) in [
        (Table::Encounter, 3, 2, "repeat_flag"),
        (Table::Encounter, 0, 9, "hunt_version"),
        (Table::Moves, 0, 6, "pattern_tag"),
        (Table::Moves, 14, 1, "reserved_bytes"),
        (Table::Phases, 0, 1, "reserved_bytes"),
        (Table::Phases, 4, 17, "cycle_length"),
        (Table::Phases, 23, 1, "reserved_bytes"),
        (Table::Phases, 8, 255, "invalid_move_cycle"),
        (Table::Weapons, 10, 1, "weapon_path"),
        (Table::Weapons, 12, 255, "weapon_path"),
        (Table::Weapons, 16 + 10, 0, "weapon_path"),
        (Table::Weapons, 16 + 12, 1, "weapon_path"),
        (Table::Path, 0, 25, "invalid_weapon"),
        (Table::Overrides, 11, 5, "button_tag"),
        (Table::Overrides, 9, 4, "invalid_schedule"),
        (Table::Offline, 8, 5, "invalid_schedule"),
        (Table::Offline, 9, 3, "reserved_bytes"),
    ] {
        let changed = change_range(&product, table, |r| r[at] = byte);
        taktvale_encounter_index::tables(&changed, identity(&changed).unwrap()).unwrap();
        reject(&changed, reason);
    }
    reject(
        &change_range(&product, Table::Overrides, |r| r[..24].rotate_left(12)),
        "schedule_order",
    );
    reject(
        &change_range(&product, Table::Overrides, |r| r[4..8].fill(255)),
        "invalid_schedule",
    );
}

#[test]
fn update_can_move_and_reuse_a_table_without_reading_its_new_copy() {
    let before = sample();
    let mut after = phased();
    after.overrides.clear();
    let a = bake(&before);
    let b = bake(&after);
    let expected = identity(&b).unwrap();
    let table = |product: &[u8]| index(product).ranges()[4].offset;
    assert_ne!(table(&a), table(&b));
    let mut sparse = b.clone();
    sparse[table(&b)] ^= 1;
    assert!(open(&sparse, expected).is_err());
    let result = update(
        &mut Cursor::new(&a),
        identity(&a).unwrap(),
        &mut Cursor::new(&sparse),
        expected,
    )
    .unwrap();
    assert_eq!(result.bytes, b);
    assert_eq!(result.fetched, [Table::Encounter, Table::Phases]);
    assert!(result.reused.contains(&Table::Path));
    assert_eq!(result.new_read, INDEX_BYTES + 16 + 3 * 24);
    assert_eq!(result.old_read + result.new_read, INDEX_BYTES + b.len());
}

#[test]
fn change_only_one_sample_and_refuse_damage_in_either_selected_input() {
    let original = phased();
    let mut changed = original.clone();
    changed.weapons.heavy.path[3][1] += 1;
    let a = bake(&original);
    let b = bake(&changed);
    let derive = |x: &[u8], y: &[u8]| {
        update(
            &mut Cursor::new(x),
            identity(&a).unwrap(),
            &mut Cursor::new(y),
            identity(&b).unwrap(),
        )
    };
    let result = derive(&a, &b).unwrap();
    assert_eq!(result.fetched, [Table::Path]);
    assert_eq!(result.bytes, b);
    let mut broken = a.clone();
    broken[INDEX_BYTES] ^= 1;
    assert_eq!(derive(&broken, &b).err(), Some("range_digest"));
    let mut broken = b.clone();
    broken[index(&b).ranges()[4].offset] ^= 1;
    assert_eq!(derive(&a, &broken).err(), Some("range_digest"));
    assert_eq!(derive(&a, &b[..b.len() - 1]).err(), Some("file_size"));
}

#[test]
fn schedules_have_canonical_order_and_a_fixed_limit() {
    let mut data = phased();
    data.offline = (0..256)
        .map(|tick| Offline {
            tick,
            ticks: 1,
            slot: 0,
        })
        .collect();
    data.overrides = (0..256)
        .map(|tick| Override {
            tick,
            ticks: 1,
            slot: 1,
            command: Command::default(),
        })
        .collect();
    let bytes = bake(&data);
    assert_eq!(
        open(&bytes, identity(&bytes).unwrap()).unwrap().script(),
        &data
    );
    data.offline.push(Offline {
        tick: 256,
        ticks: 1,
        slot: 0,
    });
    assert_eq!(
        cook(&serde_json::to_vec(&data).unwrap()).unwrap_err(),
        "invalid_schedule"
    );
}

#[test]
fn recook_is_identical_to_a_full_build_for_every_table() {
    let start = phased();
    let base = bake(&start);
    let id = identity(&base).unwrap();
    let check = |edit: fn(&mut Script), want: &[Table]| {
        let mut revision = start.clone();
        edit(&mut revision);
        let output =
            taktvale_encounter::recook(&serde_json::to_vec_pretty(&revision).unwrap(), &base, id)
                .unwrap();
        assert_eq!(output.bytes, bake(&revision));
        assert_eq!(output.encoded, want);
        assert_eq!(output.reused.len() + want.len(), 7);
    };
    check(|s| s.overrides.reverse(), &[]);
    check(|s| s.boss.health += 1, &[Table::Encounter]);
    check(|s| s.boss.moves[0].windup += 1, &[Table::Moves]);
    check(
        |s| s.boss.phases.as_mut().unwrap().opening.reverse(),
        &[Table::Phases],
    );
    check(|s| s.weapons.heavy.windup += 1, &[Table::Weapons]);
    check(|s| s.weapons.heavy.path[3][1] += 1, &[Table::Path]);
    check(
        |s| s.weapons.light.path.insert(0, s.weapons.light.path[0]),
        &[Table::Weapons, Table::Path],
    );
    check(
        |s| {
            s.overrides.remove(0);
        },
        &[Table::Overrides],
    );
    check(|s| s.offline.clear(), &[Table::Offline]);
    let mut wrong = base;
    wrong[INDEX_BYTES] ^= 1;
    assert_eq!(
        taktvale_encounter::recook(SAMPLE.as_bytes(), &wrong, id).err(),
        Some("range_digest")
    );
}
