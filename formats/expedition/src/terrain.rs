use crate::{
    Result,
    record::{Reader, cell},
};
use taktvale_action::frontier::{
    Hill, Kind, Land, MAX_HILLS, MAX_PROPS, MAX_SITES, Prop, PropKind, Site, named,
};

const PROPS: [PropKind; 4] = [
    PropKind::Pine,
    PropKind::Maple,
    PropKind::Boulder,
    PropKind::Lantern,
];
const SITES: [Kind; 8] = [
    Kind::Timber,
    Kind::Stone,
    Kind::Berries,
    Kind::Forge,
    Kind::Hearth,
    Kind::Den,
    Kind::Beacon,
    Kind::Post,
];

fn tag<T: Eq>(values: &[T], v: &T) -> Result<u8> {
    values
        .iter()
        .position(|t| t == v)
        .and_then(|i| i.try_into().ok())
        .ok_or("invalid_tag")
}

pub(crate) fn write(land: &Land, out: &mut Vec<u8>) -> Result<()> {
    out.extend([
        land.herd,
        land.half_width,
        land.hills.len() as u8,
        land.props.len() as u8,
        land.sites.len() as u8,
    ]);
    out.extend(land.seed.to_le_bytes());
    out.extend(land.radius.to_le_bytes());
    out.extend(land.river_z.to_le_bytes());
    for h in &land.hills {
        cell(out, h.at);
        out.push(h.radius);
        out.extend(
            i16::try_from(h.rise_cm)
                .map_err(|_| "hill_range")?
                .to_le_bytes(),
        );
    }
    for prop in &land.props {
        cell(out, prop.at);
        out.push(tag(&PROPS, &prop.kind)?);
    }
    for site in &land.sites {
        cell(out, site.at);
        out.push(tag(&SITES, &site.kind)?);
        out.push(site.id.len() as u8);
    }
    for site in &land.sites {
        out.extend_from_slice(site.id.as_bytes());
    }
    Ok(())
}

pub(crate) fn read(r: &mut Reader<'_>) -> Result<Land> {
    let [herd, half_width, hills, props, sites] = r.array()?;
    let (h, p, s) = (hills as usize, props as usize, sites as usize);
    if h > MAX_HILLS || p > MAX_PROPS || s > MAX_SITES {
        return Err("land_count");
    }
    let mut land = Land {
        herd,
        half_width,
        seed: r.number()?,
        radius: r.signed()?,
        river_z: r.signed()?,
        hills: Vec::with_capacity(h),
        props: Vec::with_capacity(p),
        sites: Vec::with_capacity(s),
    };
    for _ in 0..h {
        land.hills.push(Hill {
            at: r.cell()?,
            radius: r.byte()?,
            rise_cm: i32::from(i16::from_le_bytes(r.array()?)),
        });
    }
    for _ in 0..p {
        land.props.push(Prop {
            at: r.cell()?,
            kind: *PROPS.get(usize::from(r.byte()?)).ok_or("prop_tag")?,
        });
    }
    let mut fields = Reader(r.take(s * 10)?);
    for _ in 0..s {
        let at = fields.cell()?;
        let kind = *SITES.get(usize::from(fields.byte()?)).ok_or("site_tag")?;
        let id =
            std::str::from_utf8(r.take(usize::from(fields.byte()?))?).map_err(|_| "site_id")?;
        if !named(id) {
            return Err("site_id");
        }
        land.sites.push(Site {
            at,
            kind,
            id: id.into(),
        });
    }
    land.check()?;
    Ok(land)
}
