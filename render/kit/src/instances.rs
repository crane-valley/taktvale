use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub struct Halves {
    base: usize,
    capacity: usize,
    turn: usize,
}

impl Halves {
    pub fn new(base: usize, capacity: usize) -> Self {
        Self {
            base,
            capacity,
            turn: 0,
        }
    }
    pub fn flip(&mut self) {
        self.turn = 1 - self.turn
    }
    pub fn rows(&self) -> [usize; 2] {
        [
            self.base + self.turn * self.capacity,
            self.base + (1 - self.turn) * self.capacity,
        ]
    }
    pub fn end(&self) -> usize {
        self.base + 2 * self.capacity
    }
    pub fn capacity(&self) -> usize {
        self.capacity
    }
}

pub struct Moving {
    pub halves: Halves,
    before: HashMap<usize, Range<usize>>,
}

impl Moving {
    pub fn new(halves: Halves) -> Self {
        Self {
            halves,
            before: HashMap::new(),
        }
    }
    /// Starts a frame. `meshes` is sorted. The instances of a mesh keep their
    /// order between frames as long as their number stays the same. Otherwise,
    /// and when they are new, they count as standing still.
    pub fn follow(&mut self, meshes: &[usize]) -> Vec<u32> {
        self.halves.flip();
        let [now, then] = self.halves.rows();
        let mut spots = HashMap::new();
        let mut from = vec![];
        for run in meshes.chunk_by(|a, b| a == b) {
            let here = from.len()..from.len() + run.len();
            let old = self.before.get(&run[0]).filter(|o| o.len() == run.len());
            let first = old.map_or(now + here.start, |o| then + o.start);
            from.extend((first..first + run.len()).map(|r| r as u32));
            spots.insert(run[0], here);
        }
        self.before = spots;
        from
    }
}
