use crate::{
    Result,
    record::{Reader, cell, hash_bytes},
    terrain,
};
use taktvale_action::frontier::{
    Costs, Deployment, Input, MAX_SPANS, MAX_TASKS, Mission, Span, Supplies,
};
use taktvale_encounter as encounter;

fn small(out: &mut Vec<u8>, n: u32) -> Result<()> {
    out.extend(u16::try_from(n).map_err(|_| "mission_range")?.to_le_bytes());
    Ok(())
}

pub(crate) fn write(m: &Mission, out: &mut Vec<u8>) -> Result<()> {
    out.push(m.format);
    out.extend(m.costs.gear);
    out.extend(m.costs.fire);
    small(out, m.chill_ticks)?;
    if let Some(order) = &m.deployment {
        out.extend(hash_bytes(&order.dispatch)?);
        out.extend([
            order.supplies.timber,
            order.supplies.stone,
            order.supplies.berries,
        ]);
    }
    for at in m.spawn {
        cell(out, at);
    }
    terrain::write(&m.land, out)?;
    for path in &m.routes {
        out.push(u8::try_from(path.len()).map_err(|_| "route_length")?);
    }
    for target in m.routes.iter().flatten() {
        let id = m.land.index(target).ok_or("unknown_site")?;
        out.push(u8::try_from(id).map_err(|_| "site_count")?);
    }
    small(out, m.controls.len() as u32)?;
    for c in &m.controls {
        small(out, c.tick)?;
        small(out, c.ticks)?;
        out.extend([c.slot, c.input.code()?]);
    }
    let source = serde_json::to_vec(m.encounter()?.script()).map_err(|_| "encounter_source")?;
    let product = encounter::cook(&source)?;
    small(out, product.len() as u32)?;
    out.extend(product);
    Ok(())
}

pub(crate) fn read(r: &mut Reader<'_>) -> Result<Mission> {
    let format = r.byte()?;
    let costs = Costs {
        gear: r.array()?,
        fire: r.array()?,
    };
    let chill_ticks = u32::from(r.word()?);
    let deployment = match format {
        1 => None,
        2 => Some(Deployment {
            dispatch: r
                .array::<32>()?
                .into_iter()
                .fold(String::with_capacity(64), |mut s, v| {
                    use std::fmt::Write;
                    write!(s, "{v:02x}").unwrap();
                    s
                }),
            supplies: Supplies {
                timber: r.byte()?,
                stone: r.byte()?,
                berries: r.byte()?,
            },
        }),
        _ => return Err("mission_version"),
    };
    let spawn = [r.cell()?, r.cell()?, r.cell()?, r.cell()?];
    let land = terrain::read(r)?;
    let mut routes: [Vec<String>; 4] = std::array::from_fn(|_| Vec::new());
    for (route, n) in routes.iter_mut().zip(r.array::<4>()?) {
        if usize::from(n) > MAX_TASKS {
            return Err("route_length");
        }
        route.reserve_exact(usize::from(n));
        for &id in r.take(usize::from(n))? {
            let site = land.sites.get(usize::from(id)).ok_or("route_reference")?;
            route.push(site.id.clone());
        }
    }
    let n = usize::from(r.word()?);
    if n > MAX_SPANS {
        return Err("span_count");
    }
    let mut controls = Vec::with_capacity(n);
    let mut last = None;
    for _ in 0..n {
        let c = Span {
            tick: u32::from(r.word()?),
            ticks: u32::from(r.word()?),
            slot: r.byte()?,
            input: Input::unpack(r.byte()?)?,
        };
        let key = (c.tick, c.slot);
        if last.is_some_and(|old| old >= key) {
            return Err("span_order");
        }
        last = Some(key);
        controls.push(c);
    }
    let len = usize::from(r.word()?);
    if len > encounter::MAX_BINARY {
        return Err("encounter_length");
    }
    // The verified parent binds all bytes of this embedded encounter.
    let payload = r.take(len)?;
    let fight = encounter::open(payload, encounter::identity(payload)?)?;
    let plan = fight.script();
    if plan.repeat || !plan.overrides.is_empty() || !plan.offline.is_empty() {
        return Err("encounter_schedule");
    }
    Ok(Mission {
        format,
        rules: plan.rules,
        deployment,
        land,
        spawn,
        costs,
        chill_ticks,
        boss: plan.boss.clone(),
        weapons: plan.weapons.clone(),
        ticks: plan.ticks,
        routes,
        controls,
    })
}
