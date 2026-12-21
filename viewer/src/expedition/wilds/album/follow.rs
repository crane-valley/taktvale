use super::*;
use crate::director::Point;
use std::f32::consts::TAU;

pub(super) fn follow(world: Plan, slot: u8, id: u64, samples: &str) -> Result<Album> {
    let mut ticks = vec![];
    for s in samples.split(',') {
        ensure!(ticks.len() < 8, "Track at most eight samples");
        let t = s.parse::<u32>()?;
        ensure!(
            ticks.last().is_none_or(|&old| t > old),
            "Use increasing ticks"
        );
        ticks.push(t);
    }
    world
        .budget(*ticks.last().context("Choose at least one tick")?)
        .map_err(|e| anyhow!(e))?;
    let mut w = World::new(world.clone()).map_err(|e| anyhow!(e))?;
    let chart = Chart::new(w.position(slot).context("Unknown traveler")?, world.seed);
    let mut survey = land::Survey::default();
    let mut cues = vec![];
    let mut last: Option<V> = None;
    for t in ticks {
        w.advance_to(t).map_err(|e| anyhow!(e))?;
        let at = w.position(slot).unwrap();
        let view = Snapshot::sample(&w, slot).map_err(|e| anyhow!(e))?;
        let a = view
            .actors()
            .iter()
            .find(|a| a.body.id == id)
            .with_context(|| format!("Actor {id} absent at tick {t}"))?;
        let kind = a.body.kind;
        let [x, z] = a.body.heading;
        let facing = V(x as f32, 0., z as f32).unit();
        let (distance, centre) = match kind {
            Kind::Traveller => (5.3, 1.04),
            Kind::Hart => (6.1, 1.34),
            Kind::Boar => (3.84, 0.64),
            Kind::Hare => (1.94, 0.386),
        };
        let aim = chart.feet(a.at) + Y * centre;
        ensure!(
            (aim - chart.feet(at)).length() < 37.,
            "Move closer to actor {id} at tick {t}"
        );
        survey.gather(chart, aim);
        let mut best = None;
        let mut score = f32::INFINITY;
        let neighbours = view
            .actors()
            .iter()
            .filter(|other| other.body.id != id)
            .map(|b| {
                (
                    chart.feet(b.at) + Y * height(b.body.kind),
                    match b.body.kind {
                        Kind::Hare => 0.28,
                        Kind::Boar => 0.59,
                        _ => 0.78,
                    },
                )
            })
            .filter(|(p, _)| (*p - aim).length() < distance + 1.5)
            .collect::<Vec<_>>();
        for elevation in [0.104, 0.347, 0.71] {
            for i in 0..12 {
                let toward = Z.offset(TAU * i as f32 / 12.);
                let offset = (toward + Y * elevation).unit() * distance;
                let eye = aim + offset;
                if eye.1 < chart.ground(eye.0, eye.2).max(0.) + 0.12 {
                    continue;
                }
                let line = aim - eye;
                let side = toward.cross(Y);
                let probes = [
                    aim,
                    aim + Y * (centre * 0.72),
                    aim - Y * (centre * 0.74),
                    aim + side * centre * 0.45,
                    aim - side * centre * 0.45,
                ];
                let mut cost = (toward.dot(facing) - 0.45).abs() + elevation * 1.64;
                if let Some(old) = last {
                    cost += (1. - old.dot(toward)) * 0.71;
                }
                for (p, r) in &neighbours {
                    let d = (*p - eye).dot(line) / line.dot(line);
                    if (0.0..=0.99).contains(&d) && (*p - (eye + line * d)).length() < *r {
                        cost += 19.;
                    }
                }
                if cost >= score {
                    continue;
                }
                for target in probes {
                    if survey.blocked(eye, target) {
                        cost += 52.;
                    }
                }
                if cost < score {
                    score = cost;
                    best = Some((offset, toward));
                }
            }
        }
        let (offset, side) = best.context("No camera above the terrain")?;
        last = Some(side);
        let point = |v: V| Point {
            anchor: format!("id-{id}"),
            offset: (v + Y * (centre - height(kind))).array(),
        };
        let shot = Shot {
            name: format!("follow-{t:05}"),
            eye: point(offset),
            target: point(V::default()),
            fov_y: 36.,
            roll: 0.,
        };
        let cue = Cue { tick: t, shot };
        resolve(&cue, chart, at, view.actors())?;
        cues.push(cue);
    }
    let result = Album {
        version: 1,
        height: 720,
        cues,
    };
    result.validate()?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follow_uses_the_same_animal_at_every_sample() -> Result<()> {
        let p = plan(&[])?;
        let shots = follow(p.clone(), 0, 2148008960, "0,38,111,138,205")?;
        assert!(
            shots
                .cues
                .iter()
                .all(|q| q.shot.target.anchor == "id-2148008960")
        );
        assert!(follow(p.clone(), 0, 0, "0").is_err());
        assert!(follow(p.clone(), 0, 1, "1,0").is_err());
        assert!(follow(p.clone(), 0, 1, "0,1,2,3,4,5,6,7,8").is_err());
        assert!(follow(p, 0, 1, "1025").is_err());
        Ok(())
    }
}
