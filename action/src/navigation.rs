//! A bounded, deterministic ground navigation prototype for the portable server.
pub mod jobs;
mod search;

pub use search::{
    Budget, Checkpoint, Endpoint, EndpointIssue, Failure, MAX_EXPANSIONS_PER_TICK,
    MAX_SEARCH_NODES, Path, Request, RequestId, RestoreError, Search, SearchStatus, StartError,
    TickError,
};

use std::collections::BTreeMap;

use crate::space3::{HEIGHT, LIMIT, MAX_BOXES, METRE, Point, RADIUS, REGION, Solid};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const FORMAT_VERSION: u16 = 1;
pub const CELLS_PER_TILE: i64 = 8;
pub const TILE_SIZE: i64 = METRE * CELLS_PER_TILE;
pub const MAX_TILES: usize = 256;
pub const MAX_SOLIDS: usize = MAX_BOXES;
pub const MAX_TILE_SOLIDS: usize = 64;
pub const MAX_EDITS: usize = 16;
pub const MAX_DIRTY_TILES: usize = 64;

const TILE_LIMIT: i64 = LIMIT / TILE_SIZE;
const _: () = assert!(REGION % TILE_SIZE == 0 && LIMIT % TILE_SIZE == 0);
const _: () = assert!(RADIUS > 0 && HEIGHT >= 2 * RADIUS);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    /// The authority assigns a world or branch identity.
    pub world: u64,
    pub revision: u64,
}

/// Equal revision numbers on different save branches need not identify equal geometry.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    pub scope: Revision,
    geometry: [u8; 32],
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileId {
    pub x: i64,
    pub z: i64,
}

impl TileId {
    fn in_world(self) -> bool {
        (-TILE_LIMIT..TILE_LIMIT).contains(&self.x) && (-TILE_LIMIT..TILE_LIMIT).contains(&self.z)
    }

    fn footprint(self) -> [[i64; 2]; 2] {
        [self.x, self.z].map(|i| {
            let low = i * TILE_SIZE;
            // The owner of a positive border edge also samples the adjacent centre.
            [low, low + TILE_SIZE + METRE / 2]
        })
    }
}

/// Bit k is the cell with local x = k % 8 and z = k / 8.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileSeed {
    pub id: TileId,
    /// The entire cell is supported at the selected feet height.
    pub cells: u64,
    /// Certified support across the positive-X boundary of each cell.
    pub east: u64,
    /// Certified support across the positive-Z boundary of each cell.
    pub south: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Upsert(Solid),
    Remove(u32),
}

impl Edit {
    fn id(self) -> u32 {
        match self {
            Self::Upsert(solid) => solid.id,
            Self::Remove(id) => id,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Update {
    pub stamp: Stamp,
    pub rebuilt: Vec<TileId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum WorldError {
    InvalidWorld,
    PlaneOutsideWorld,
    InvalidTile(TileId),
    DuplicateTile(TileId),
    InvalidSolid(u32),
    DuplicateSolid(u32),
    DuplicateEdit(u32),
    MissingSolid(u32),
    TooManyTiles,
    TooManySolids,
    TooManyTileSolids(TileId),
    TooManyEdits,
    TooManyDirtyTiles,
    RevisionExhausted,
}

#[derive(Clone)]
pub struct Nav {
    stamp: Stamp,
    plane: i64,
    layout: BTreeMap<TileId, TileSeed>,
    tiles: BTreeMap<TileId, Tile>,
    solids: BTreeMap<u32, Solid>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Tile {
    open: u64,
    east: u64,
    south: u64,
    solids: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Node {
    tile: TileId,
    slot: u8,
}

impl Node {
    fn at(point: Point) -> Self {
        Self::from_grid(point[0].div_euclid(METRE), point[2].div_euclid(METRE))
    }

    fn from_grid(x: i64, z: i64) -> Self {
        let tile = TileId {
            x: x.div_euclid(CELLS_PER_TILE),
            z: z.div_euclid(CELLS_PER_TILE),
        };
        let slot = z.rem_euclid(CELLS_PER_TILE) * CELLS_PER_TILE + x.rem_euclid(CELLS_PER_TILE);
        Self {
            tile,
            slot: slot as u8,
        }
    }

    fn grid(self) -> [i64; 2] {
        let slot = i64::from(self.slot);
        [
            self.tile.x * CELLS_PER_TILE + slot % CELLS_PER_TILE,
            self.tile.z * CELLS_PER_TILE + slot / CELLS_PER_TILE,
        ]
    }

    fn point(self, plane: i64) -> Point {
        let [x, z] = self.grid();
        [x * METRE + METRE / 2, plane, z * METRE + METRE / 2]
    }

    fn offset(self, dx: i64, dz: i64) -> Self {
        let [x, z] = self.grid();
        Self::from_grid(x + dx, z + dz)
    }

    fn flag(self) -> u64 {
        1 << self.slot
    }
}

impl Nav {
    /// Rebuild derived tiles from the committed layout, shapes and save stamp.
    pub fn new(
        scope: Revision,
        plane: i64,
        layout: &[TileSeed],
        solids: &[Solid],
    ) -> Result<Self, WorldError> {
        if scope.world == 0 {
            return Err(WorldError::InvalidWorld);
        }
        if !(-LIMIT..LIMIT - HEIGHT).contains(&plane) {
            return Err(WorldError::PlaneOutsideWorld);
        }
        if layout.len() > MAX_TILES {
            return Err(WorldError::TooManyTiles);
        }
        if solids.len() > MAX_SOLIDS {
            return Err(WorldError::TooManySolids);
        }
        let mut nav = Self {
            stamp: Stamp {
                scope,
                geometry: [0; 32],
            },
            plane,
            layout: BTreeMap::new(),
            tiles: BTreeMap::new(),
            solids: BTreeMap::new(),
        };
        for &seed in layout {
            if !seed.id.in_world() || (seed.east | seed.south) & !seed.cells != 0 {
                return Err(WorldError::InvalidTile(seed.id));
            }
            if nav.layout.insert(seed.id, seed).is_some() {
                return Err(WorldError::DuplicateTile(seed.id));
            }
        }
        for &solid in solids {
            validate(solid)?;
            if nav.solids.insert(solid.id, solid).is_some() {
                return Err(WorldError::DuplicateSolid(solid.id));
            }
        }
        for &id in nav.layout.keys() {
            nav.tiles
                .insert(id, bake(&nav.layout, &nav.solids, nav.plane, id)?);
        }
        nav.refresh_stamp();
        Ok(nav)
    }

    pub fn stamp(&self) -> Stamp {
        self.stamp
    }

    pub fn solids(&self) -> impl ExactSizeIterator<Item = Solid> + '_ {
        self.solids.values().copied()
    }

    /// Publish all affected edge owners and the updated solid set under one revision.
    pub fn commit(&mut self, edits: &[Edit]) -> Result<Update, WorldError> {
        if edits.len() > MAX_EDITS {
            return Err(WorldError::TooManyEdits);
        }
        let mut by_id = BTreeMap::new();
        for &edit in edits {
            match edit {
                Edit::Upsert(solid) => validate(solid)?,
                Edit::Remove(0) => return Err(WorldError::InvalidSolid(0)),
                Edit::Remove(_) => {}
            }
            if by_id.insert(edit.id(), edit).is_some() {
                return Err(WorldError::DuplicateEdit(edit.id()));
            }
        }
        if by_id.is_empty() {
            return Ok(Update {
                stamp: self.stamp,
                rebuilt: Vec::new(),
            });
        }
        let mut proposed = self.solids.clone();
        for &edit in by_id.values() {
            match edit {
                Edit::Upsert(solid) => {
                    proposed.insert(solid.id, solid);
                }
                Edit::Remove(id) => {
                    if proposed.remove(&id).is_none() {
                        return Err(WorldError::MissingSolid(id));
                    }
                }
            }
        }
        if proposed.len() > MAX_SOLIDS {
            return Err(WorldError::TooManySolids);
        }
        let mut changed = Vec::new();
        for &id in by_id.keys() {
            let before = self.solids.get(&id);
            let after = proposed.get(&id);
            if before != after {
                changed.extend(before.into_iter().chain(after));
            }
        }
        if changed.is_empty() {
            return Ok(Update {
                stamp: self.stamp,
                rebuilt: Vec::new(),
            });
        }
        let revision = self
            .stamp
            .scope
            .revision
            .checked_add(1)
            .ok_or(WorldError::RevisionExhausted)?;
        let dirty: Vec<_> = self
            .layout
            .keys()
            .filter(|&&id| changed.iter().any(|&&solid| affects(id, self.plane, solid)))
            .copied()
            .collect();
        if dirty.len() > MAX_DIRTY_TILES {
            return Err(WorldError::TooManyDirtyTiles);
        }
        let tiles: Vec<_> = dirty
            .iter()
            .map(|&id| Ok((id, bake(&self.layout, &proposed, self.plane, id)?)))
            .collect::<Result<_, WorldError>>()?;
        self.tiles.extend(tiles);
        self.solids = proposed;
        self.stamp.scope.revision = revision;
        self.refresh_stamp();
        Ok(Update {
            stamp: self.stamp,
            rebuilt: dirty,
        })
    }

    // This is an authority replay fingerprint, independent of the asset store.
    fn refresh_stamp(&mut self) {
        let mut h = Sha256::new();
        h.update(b"Taktvale navigation state\0");
        h.update(FORMAT_VERSION.to_le_bytes());
        for field in [self.plane, METRE, CELLS_PER_TILE, RADIUS, HEIGHT] {
            h.update(field.to_le_bytes());
        }
        h.update((self.layout.len() as u32).to_le_bytes());
        for seed in self.layout.values() {
            h.update(seed.id.x.to_le_bytes());
            h.update(seed.id.z.to_le_bytes());
            for field in [seed.cells, seed.east, seed.south] {
                h.update(field.to_le_bytes());
            }
        }
        h.update((self.solids.len() as u32).to_le_bytes());
        for s in self.solids.values() {
            h.update(s.id.to_le_bytes());
            for field in s.min.into_iter().chain(s.max) {
                h.update(field.to_le_bytes());
            }
        }
        self.stamp.geometry = h.finalize().into();
    }

    pub fn is_current(&self, stamp: Stamp) -> bool {
        self.stamp == stamp
    }

    fn snap(&self, point: Point, start: bool) -> Result<Node, EndpointIssue> {
        if !inside(point) {
            return Err(EndpointIssue::OutsideWorld);
        }
        if point[1] != self.plane {
            return Err(EndpointIssue::WrongPlane);
        }
        let node = Node::at(point);
        let Some(tile) = self.tiles.get(&node.tile) else {
            return Err(EndpointIssue::Unloaded);
        };
        if self.layout[&node.tile].cells & node.flag() == 0 {
            return Err(EndpointIssue::Unsupported);
        }
        if tile.open & node.flag() == 0 {
            return Err(EndpointIssue::Obstructed);
        }
        let centre = node.point(self.plane);
        let (from, to) = if start {
            (point, centre)
        } else {
            (centre, point)
        };
        let bend = [to[0], self.plane, from[2]];
        let blocked = tile.solids.iter().any(|id| {
            let solid = self.solids[id];
            intersects(from, bend, solid) || intersects(bend, to, solid)
        });
        if blocked {
            return Err(EndpointIssue::Obstructed);
        }
        Ok(node)
    }

    fn neighbors(&self, node: Node) -> impl Iterator<Item = Node> {
        let tile = &self.tiles[&node.tile];
        let left = node.offset(-1, 0);
        let up = node.offset(0, -1);
        let mut eligible = [
            self.tiles
                .get(&left.tile)
                .filter(|t| t.east & left.flag() != 0)
                .map(|_| left),
            self.tiles
                .get(&up.tile)
                .filter(|t| t.south & up.flag() != 0)
                .map(|_| up),
            (tile.east & node.flag() != 0).then(|| node.offset(1, 0)),
            (tile.south & node.flag() != 0).then(|| node.offset(0, 1)),
        ];
        eligible.sort_unstable();
        eligible.into_iter().flatten()
    }
}

fn inside(point: Point) -> bool {
    point
        .into_iter()
        .all(|value| (-LIMIT..LIMIT).contains(&value))
}

fn validate(solid: Solid) -> Result<(), WorldError> {
    if solid.id == 0
        || !inside(solid.min)
        || !inside(solid.max)
        || (0..3).any(|axis| solid.min[axis] >= solid.max[axis])
    {
        return Err(WorldError::InvalidSolid(solid.id));
    }
    Ok(())
}

fn interval_gap(low: i64, high: i64, min: i64, max: i64) -> i64 {
    (low - max).max(min - high).max(0)
}

fn intersects(a: Point, b: Point, solid: Solid) -> bool {
    // On a horizontal axis-aligned edge the swept capsule spine is a rectangle.
    let x = interval_gap(a[0].min(b[0]), a[0].max(b[0]), solid.min[0], solid.max[0]);
    let y = interval_gap(
        a[1] + RADIUS,
        a[1] + HEIGHT - RADIUS,
        solid.min[1],
        solid.max[1],
    );
    let z = interval_gap(a[2].min(b[2]), a[2].max(b[2]), solid.min[2], solid.max[2]);
    if x >= RADIUS || y >= RADIUS || z >= RADIUS {
        return false;
    }
    x * x + y * y + z * z < RADIUS * RADIUS
}

fn affects(id: TileId, plane: i64, solid: Solid) -> bool {
    let [[min_x, max_x], [min_z, max_z]] = id.footprint();
    interval_gap(min_x, max_x, solid.min[0], solid.max[0]) < RADIUS
        && interval_gap(min_z, max_z, solid.min[2], solid.max[2]) < RADIUS
        && interval_gap(
            plane + RADIUS,
            plane + HEIGHT - RADIUS,
            solid.min[1],
            solid.max[1],
        ) < RADIUS
}

fn bake(
    layout: &BTreeMap<TileId, TileSeed>,
    solids: &BTreeMap<u32, Solid>,
    plane: i64,
    id: TileId,
) -> Result<Tile, WorldError> {
    let local: Vec<_> = solids
        .values()
        .filter(|&&solid| affects(id, plane, solid))
        .take(MAX_TILE_SOLIDS + 1)
        .collect();
    if local.len() > MAX_TILE_SOLIDS {
        return Err(WorldError::TooManyTileSolids(id));
    }
    let seed = layout[&id];
    let mut out = Tile {
        open: 0,
        east: 0,
        south: 0,
        solids: local.iter().map(|s| s.id).collect(),
    };
    let clear = |a, b| local.iter().all(|&&solid| !intersects(a, b, solid));
    for slot in 0..64 {
        let node = Node { tile: id, slot };
        let flag = node.flag();
        if seed.cells & flag == 0 {
            continue;
        }
        let here = node.point(plane);
        if !clear(here, here) {
            continue;
        }
        out.open |= flag;
        for (dx, dz, edges, mask) in [
            (1, 0, seed.east, &mut out.east),
            (0, 1, seed.south, &mut out.south),
        ] {
            if edges & flag == 0 {
                continue;
            }
            let next = node.offset(dx, dz);
            if layout
                .get(&next.tile)
                .is_some_and(|tile| tile.cells & next.flag() != 0)
                && clear(here, next.point(plane))
            {
                *mask |= flag;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_rebuild_matches_reconstructing_every_tile() {
        let layout: Vec<_> = (-2..=2)
            .map(|x| {
                let id = TileId { x, z: 0 };
                TileSeed {
                    id,
                    cells: u64::MAX,
                    east: u64::MAX,
                    south: u64::MAX,
                }
            })
            .collect();
        let mut nav = Nav::new(
            Revision {
                world: 2,
                revision: 0,
            },
            0,
            &layout,
            &[],
        )
        .unwrap();
        let mut solid = Solid {
            id: 1,
            min: [-30, 0, METRE],
            max: [15, METRE, 4 * METRE],
        };
        for (axis, movement) in [(0, 0), (2, METRE), (0, 2 * TILE_SIZE + METRE / 2)] {
            solid.min[axis] += movement;
            solid.max[axis] += movement;
            let edited = nav.commit(&[Edit::Upsert(solid)]).unwrap();
            let rebuilt = Nav::new(edited.stamp.scope, 0, &layout, &[solid]).unwrap();
            assert_eq!(nav.tiles, rebuilt.tiles);
        }
        nav.commit(&[Edit::Remove(solid.id)]).unwrap();
        assert_eq!(
            nav.tiles,
            Nav::new(nav.stamp().scope, 0, &layout, &[]).unwrap().tiles
        );
    }

    #[test]
    fn swept_edges_match_integer_unit_steps_and_open_contact() {
        for axis in [0, 2] {
            let cross = 2 - axis;
            for offset in [0, RADIUS - 1, RADIUS, RADIUS + 1] {
                for y in [-64, 0, HEIGHT - 1, HEIGHT] {
                    let start = [0, 0, 0];
                    let mut end = start;
                    end[axis] = METRE;
                    let mut min = [0, y, 0];
                    min[axis] = METRE / 3;
                    min[cross] = offset;
                    let mut max = min;
                    max[axis] += 12;
                    max[cross] += 12;
                    max[1] += 64;
                    let solid = Solid { id: 1, min, max };
                    let space = crate::space3::Space::new(vec![solid]).unwrap();
                    let blocked = (0..=METRE).any(|t| {
                        let mut p = start;
                        p[axis] = t;
                        space.spawn(p).is_err()
                    });
                    assert_eq!(
                        intersects(start, end, solid),
                        blocked,
                        "{axis} {offset} {y}"
                    );
                    assert_eq!(intersects(end, start, solid), blocked);
                }
            }
        }
    }

    #[test]
    fn extreme_grid_spacing_uses_euclidean_division() {
        let left = Node::at([-LIMIT, 0, -1]);
        assert_eq!(
            left.tile,
            TileId {
                x: -TILE_LIMIT,
                z: -1
            }
        );
        assert_eq!(left.slot, 56);
        let right = Node::at([LIMIT - 1, 0, LIMIT - 1]);
        assert_eq!(
            right.tile,
            TileId {
                x: TILE_LIMIT - 1,
                z: TILE_LIMIT - 1
            }
        );
        assert_eq!(right.slot, 63);
    }
}
