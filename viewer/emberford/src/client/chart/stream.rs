use super::{Chart, PATCH, Page, flora};
use crate::client::math::V;
use std::{collections::BTreeMap, sync::Arc};
use taktvale_expedition::wilds::Coord;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    flora: bool,
    at: Coord,
}

impl Key {
    fn page(self, chart: &Chart, lean: bool) -> Arc<Page> {
        Arc::new(if self.flora {
            flora::field(chart, self.at, lean)
        } else {
            chart.ground_page(self.at)
        })
    }
}

pub struct Trail {
    lean: bool,
    centre: Option<Coord>,
    pool: BTreeMap<Key, Arc<Page>>,
    shown: Vec<Arc<Page>>,
}

impl Trail {
    pub fn new(lean: bool) -> Self {
        Self {
            lean,
            centre: None,
            pool: BTreeMap::new(),
            shown: vec![],
        }
    }

    pub fn pages(&self) -> &[Arc<Page>] {
        &self.shown
    }

    fn around(&self, centre: Coord, beyond: i32) -> Vec<Key> {
        let far = if self.lean { 1 } else { 2 } + beyond;
        let layer = |flora, [x, z]: Coord, reach: i32| {
            (-reach..=reach).flat_map(move |i| {
                (-reach..=reach).map(move |j| Key {
                    flora,
                    at: [x + i, z + j],
                })
            })
        };
        let ground = layer(false, centre.map(|v| v.div_euclid(2)), far + 1);
        ground.chain(layer(true, centre, far)).collect()
    }

    pub fn follow(&mut self, chart: &Chart, focus: V) {
        let centre = [focus.0, focus.2].map(|v| (v / PATCH as f32).floor() as i32);
        let next = self.around(centre, 1);
        if self.centre != Some(centre) {
            self.centre = Some(centre);
            self.pool.retain(|key, _| next.contains(key));
            let wanted = self.around(centre, 0);
            let lean = self.lean;
            let page = |key: Key| {
                let held = self.pool.entry(key);
                held.or_insert_with(|| key.page(chart, lean)).clone()
            };
            self.shown = wanted.into_iter().map(page).collect()
        } else if let Some(key) = next.into_iter().find(|k| !self.pool.contains_key(k)) {
            self.pool.insert(key, key.page(chart, self.lean));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_expedition::frontier::{Mission, SAMPLE, units};

    fn sample() -> Chart {
        let m = Mission::read(SAMPLE.as_bytes()).unwrap();
        Chart::new(units(m.spawn[0]), m.land.clone())
    }

    #[test]
    fn a_step_over_an_edge_keeps_every_page_still_in_sight() {
        let chart = sample();
        let mut trail = Trail::new(true);
        let start = V(4., 0., 4.);
        trail.follow(&chart, start);
        let before = trail.pages().to_vec();
        assert_eq!(before.len(), 25 + 9);
        trail.follow(&chart, start + V(0.5, 0., 0.));
        assert!(
            before
                .iter()
                .zip(trail.pages())
                .all(|(a, b)| Arc::ptr_eq(a, b))
        );
        trail.follow(&chart, start + V(16., 0., 0.));
        let held = |page: &&Arc<Page>| before.iter().any(|old| Arc::ptr_eq(old, page));
        assert_eq!(trail.pages().iter().filter(held).count(), 25 + 6);
    }

    #[test]
    fn standing_still_prepares_the_pages_ahead_one_at_a_time() {
        let chart = sample();
        let mut trail = Trail::new(true);
        let mut sizes = vec![];
        for _ in 0..60 {
            trail.follow(&chart, V(4., 0., 4.));
            sizes.push(trail.pool.len());
        }
        assert!(sizes.windows(2).all(|w| w[1] - w[0] <= 1));
        assert_eq!(sizes.last(), Some(&(49 + 25)));
    }

    #[test]
    fn a_page_stays_inside_its_sphere() {
        let chart = sample();
        for flora in [false, true] {
            for at in [[0, 0], [1, 0], [-1, -1], [2, 1]] {
                let page = Key { flora, at }.page(&chart, false);
                let outside = |p: V| (p - page.centre).length() > page.radius;
                for v in page.data.as_chunks::<40>().0 {
                    let [x, y, z] =
                        [0, 4, 8].map(|i| f32::from_ne_bytes([v[i], v[i + 1], v[i + 2], v[i + 3]]));
                    assert!(!outside(V(x, y, z)), "{flora} {at:?}");
                }
                let tall = |h: f32| if flora { h * 1.3 } else { h * 8.6 };
                for plant in page.plants.iter().flatten() {
                    let top = plant.at + V(0., tall(plant.height), 0.);
                    assert!(!outside(plant.at) && !outside(top), "{flora} {at:?}");
                }
            }
        }
    }
}
