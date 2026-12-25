use super::{
    Result, Table,
    wire::{number, word},
};
use taktvale_action::hunt::{
    Button, Command, Creature, Move, Offline, Override, Pattern, PhasePlan, Script, Shift, Weapon,
    Weapons,
};
use taktvale_encounter_index::TABLES;

fn button(value: Button) -> u8 {
    match value {
        Button::Wait => 0,
        Button::Light => 1,
        Button::Heavy => 2,
        Button::Dodge => 3,
        Button::Jump => 4,
    }
}

fn put(table: &mut Vec<u8>, values: &[u16]) {
    for field in values {
        table.extend_from_slice(&field.to_le_bytes());
    }
}

fn phase(out: &mut Vec<u8>, hp: u32, cycle: &[u8]) -> Result<()> {
    if !(1..=16).contains(&cycle.len()) {
        return Err("cycle_length");
    }
    out.extend_from_slice(&hp.to_le_bytes());
    out.extend_from_slice(&[cycle.len() as u8, 0, 0, 0]);
    out.extend_from_slice(cycle);
    out.resize(out.len() + 16 - cycle.len(), 0);
    Ok(())
}

fn bounded(n: i64) -> Result<u16> {
    u16::try_from(n).map_err(|_| "field_range")
}

pub(crate) fn unchanged(table: Table, a: &Script, b: &Script) -> bool {
    let encounter = |s: &Script| {
        (
            s.format,
            s.rules,
            s.content,
            s.repeat,
            s.ticks,
            s.boss.health,
            s.boss.pace,
            s.boss.approach,
        )
    };
    let weapon = |w: &Weapon| {
        (
            w.windup,
            w.recovery,
            w.cost,
            w.damage,
            w.radius,
            w.path.len(),
        )
    };
    match table {
        Table::Encounter => encounter(a) == encounter(b),
        Table::Moves => a.boss.moves == b.boss.moves,
        Table::Phases => a.boss.phases == b.boss.phases,
        Table::Weapons => {
            weapon(&a.weapons.light) == weapon(&b.weapons.light)
                && weapon(&a.weapons.heavy) == weapon(&b.weapons.heavy)
        }
        Table::Path => {
            a.weapons.light.path == b.weapons.light.path
                && a.weapons.heavy.path == b.weapons.heavy.path
        }
        Table::Overrides => a.overrides == b.overrides,
        Table::Offline => a.offline == b.offline,
    }
}

pub(crate) fn encode(script: &Script, table: Table, out: &mut Vec<u8>) -> Result<()> {
    let boss = &script.boss;
    match table {
        Table::Encounter => {
            out.extend_from_slice(&[
                script.format,
                script.rules,
                script.content,
                u8::from(script.repeat),
            ]);
            out.extend_from_slice(&script.ticks.to_le_bytes());
            out.extend_from_slice(&boss.health.to_le_bytes());
            put(out, &[bounded(boss.pace)?, boss.approach]);
        }
        Table::Moves => {
            for m in &boss.moves {
                let tag = match m.kind {
                    Pattern::Sweep => 0,
                    Pattern::Crash => 1,
                    Pattern::Ripple => 2,
                };
                put(
                    out,
                    &[
                        tag,
                        m.windup,
                        m.active,
                        m.recovery,
                        bounded(m.reach)?,
                        bounded(m.radius)?,
                        m.damage,
                        0,
                    ],
                );
            }
        }
        Table::Phases => {
            if let Some(plan) = &boss.phases {
                phase(out, 0, &plan.opening)?;
                for shift in &plan.shifts {
                    phase(out, shift.at_hp, &shift.cycle)?;
                }
            }
        }
        Table::Weapons => {
            let mut first = 0u16;
            for w in [&script.weapons.light, &script.weapons.heavy] {
                let count = u16::try_from(w.path.len()).map_err(|_| "path_limit")?;
                put(
                    out,
                    &[
                        w.windup,
                        w.recovery,
                        w.cost,
                        w.damage,
                        bounded(w.radius)?,
                        first,
                        count,
                        0,
                    ],
                );
                first = first.checked_add(count).ok_or("path_limit")?;
            }
        }
        Table::Path => {
            for w in [&script.weapons.light, &script.weapons.heavy] {
                for sample in &w.path {
                    for axis in sample {
                        let value = i16::try_from(*axis).map_err(|_| "field_range")?;
                        out.extend_from_slice(&value.to_le_bytes());
                    }
                }
            }
        }
        Table::Overrides => {
            for edit in &script.overrides {
                let command = edit.command;
                out.extend_from_slice(&edit.tick.to_le_bytes());
                out.extend_from_slice(&edit.ticks.to_le_bytes());
                out.extend_from_slice(&[
                    edit.slot,
                    command.x as u8,
                    command.z as u8,
                    button(command.button),
                ]);
            }
        }
        Table::Offline => {
            for pause in &script.offline {
                out.extend_from_slice(&pause.tick.to_le_bytes());
                out.extend_from_slice(&pause.ticks.to_le_bytes());
                out.extend_from_slice(&[pause.slot, 0, 0, 0]);
            }
        }
    }
    Ok(())
}

fn zeros(bytes: &[u8]) -> Result<()> {
    if bytes.iter().any(|&b| b != 0) {
        return Err("reserved_bytes");
    }
    Ok(())
}

fn read_move(bytes: &[u8; 16]) -> Result<Move> {
    zeros(&bytes[14..])?;
    Ok(Move {
        kind: match word(bytes, 0) {
            0 => Pattern::Sweep,
            1 => Pattern::Crash,
            2 => Pattern::Ripple,
            _ => return Err("pattern_tag"),
        },
        windup: word(bytes, 2),
        active: word(bytes, 4),
        recovery: word(bytes, 6),
        reach: i64::from(word(bytes, 8)),
        radius: i64::from(word(bytes, 10)),
        damage: word(bytes, 12),
    })
}

fn phases(bytes: &[u8]) -> Result<Option<PhasePlan>> {
    let cycle = |record: &[u8]| -> Result<Vec<u8>> {
        let count = usize::from(record[4]);
        if !(1..=16).contains(&count) {
            return Err("cycle_length");
        }
        zeros(&record[5..8])?;
        zeros(&record[8 + count..])?;
        Ok(record[8..8 + count].to_vec())
    };
    let mut rows = bytes.as_chunks::<24>().0.iter();
    let Some(opening) = rows.next() else {
        return Ok(None);
    };
    zeros(&opening[..4])?;
    let opening = cycle(opening)?;
    let mut shifts = Vec::with_capacity(rows.len());
    for row in rows {
        shifts.push(Shift {
            at_hp: number(row, 0),
            cycle: cycle(row)?,
        });
    }
    Ok(Some(PhasePlan { opening, shifts }))
}

fn weapons(bytes: &[u8], samples: &[u8]) -> Result<Weapons> {
    let mut cursor = 0;
    let mut read = |record: &[u8]| -> Result<Weapon> {
        zeros(&record[14..])?;
        let first = usize::from(word(record, 10)) * 8;
        let end = first + usize::from(word(record, 12)) * 8;
        if first != cursor || end > samples.len() {
            return Err("weapon_path");
        }
        cursor = end;
        let path = samples[first..end]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|row| {
                std::array::from_fn(|i| i64::from(i16::from_le_bytes([row[i * 2], row[i * 2 + 1]])))
            })
            .collect();
        Ok(Weapon {
            windup: word(record, 0),
            recovery: word(record, 2),
            cost: word(record, 4),
            damage: word(record, 6),
            radius: i64::from(word(record, 8)),
            path,
        })
    };
    let weapons = Weapons {
        light: read(&bytes[..16])?,
        heavy: read(&bytes[16..])?,
    };
    if cursor != samples.len() {
        return Err("weapon_path");
    }
    Ok(weapons)
}

fn schedule(bytes: &[u8]) -> Result<()> {
    let mut last = None;
    for row in bytes.as_chunks::<12>().0 {
        let key = (number(row, 0), row[8]);
        if last.is_some_and(|prior| prior >= key) {
            return Err("schedule_order");
        }
        last = Some(key);
    }
    Ok(())
}

// Only called after checking exact counts and strides in the index.
pub(crate) fn decode(tables: [&[u8]; TABLES]) -> Result<Script> {
    let [config, patterns, cycles, loadout, path, orders, absences] = tables;
    let repeat = match config[3] {
        0 => false,
        1 => true,
        _ => return Err("repeat_flag"),
    };
    let mut moves = Vec::with_capacity(patterns.len() / 16);
    for entry in patterns.as_chunks::<16>().0 {
        moves.push(read_move(entry)?);
    }
    let boss = Creature {
        health: number(config, 8),
        pace: i64::from(word(config, 12)),
        approach: word(config, 14),
        moves,
        phases: phases(cycles)?,
    };
    let weapons = weapons(loadout, path)?;
    schedule(orders)?;
    schedule(absences)?;
    let mut overrides = Vec::with_capacity(orders.len() / 12);
    for row in orders.as_chunks::<12>().0 {
        let button = match row[11] {
            0 => Button::Wait,
            1 => Button::Light,
            2 => Button::Heavy,
            3 => Button::Dodge,
            4 => Button::Jump,
            _ => return Err("button_tag"),
        };
        overrides.push(Override {
            tick: number(row, 0),
            ticks: number(row, 4),
            slot: row[8],
            command: Command {
                x: row[9] as i8,
                z: row[10] as i8,
                button,
            },
        });
    }
    let mut offline = Vec::with_capacity(absences.len() / 12);
    for row in absences.as_chunks::<12>().0 {
        zeros(&row[9..])?;
        offline.push(Offline {
            tick: number(row, 0),
            ticks: number(row, 4),
            slot: row[8],
        });
    }
    Ok(Script {
        format: config[0],
        rules: config[1],
        content: config[2],
        repeat,
        ticks: number(config, 4),
        boss,
        weapons,
        overrides,
        offline,
    })
}
