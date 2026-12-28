use crate::{
    Clear, Fault, Ledger, PassId, Plan, Result,
    compile::Item,
    graph::{Kind, Origin, Use, Way},
    ledger::State,
};
use std::ops::Range;
use taktvale_gpu::*;

#[derive(Clone, Debug)]
pub struct Frame {
    pub(crate) off: Vec<bool>,
    pub(crate) areas: Vec<Option<Rect>>,
}

impl Frame {
    pub(crate) fn new(passes: usize) -> Self {
        Self {
            off: vec![false; passes],
            areas: vec![None; passes],
        }
    }
    pub fn enable(&mut self, pass: PassId, on: bool) {
        self.off[pass.0 as usize] = !on
    }
    pub fn area(&mut self, pass: PassId, area: Rect) {
        self.areas[pass.0 as usize] = Some(area)
    }
}

#[derive(Clone)]
pub(crate) enum Job {
    Wipe(usize),
    Passes(Range<usize>),
}

#[derive(Clone)]
pub(crate) struct Step {
    pub job: Job,
    pub barriers: Range<usize>,
    pub colors: Range<usize>,
    pub depth: Option<DepthOps>,
}

#[derive(Default)]
pub(crate) struct Scratch {
    pub live: Vec<usize>,
    pub steps: Vec<Step>,
    pub barriers: Vec<Barrier>,
    gathered: Vec<Barrier>,
    pub colors: Vec<ColorOps>,
    pub states: Vec<State>,
    /// Of every barrier, the first step it can stand before.
    earliest: Vec<usize>,
    /// Of every part, the step after its last use.
    free: Vec<usize>,
    begun: Vec<bool>,
    ahead: Vec<Access>,
    needed: Vec<bool>,
    wants: Vec<Vec<Access>>,
    stores: Vec<Vec<bool>>,
}

impl Scratch {
    fn wait(&mut self, barrier: Barrier, parts: impl Iterator<Item = usize>) {
        self.earliest
            .push(parts.map(|p| self.free[p]).max().unwrap_or(0));
        self.barriers.push(barrier)
    }
    /// Lets every barrier share the stop of another one where it can: when one
    /// has to stand somewhere, all others that may stand there join it.
    fn gather_barriers(&mut self) {
        let mut out = std::mem::take(&mut self.gathered);
        out.clear();
        for (i, step) in self.steps.iter_mut().enumerate() {
            let from = out.len();
            if self.earliest[step.barriers.clone()]
                .iter()
                .any(|&e| e != usize::MAX)
            {
                for b in step.barriers.start..self.barriers.len() {
                    if self.earliest[b] <= i {
                        self.earliest[b] = usize::MAX;
                        out.push(self.barriers[b])
                    }
                }
            }
            step.barriers = from..out.len()
        }
        self.gathered = std::mem::replace(&mut self.barriers, out)
    }
}

impl Plan {
    fn pair_side(&self, origin: Origin) -> Option<(usize, usize)> {
        match origin {
            Origin::Previous { pair } => Some((pair, 1 - self.side)),
            Origin::Next { pair } => Some((pair, self.side)),
            _ => None,
        }
    }

    fn open(&self, ledger: &Ledger, s: &mut Scratch) -> Result<()> {
        s.states.clear();
        s.states.extend_from_slice(&self.rest);
        s.free.clear();
        s.free.resize(s.states.len(), 0);
        s.earliest.clear();
        s.begun.clear();
        s.begun.resize(self.items.len(), false);
        for (r, item) in self.items.iter().enumerate() {
            let parts = item.first..item.first + item.count();
            match item.origin {
                Origin::Kept { texture, .. } => {
                    s.states[parts].copy_from_slice(ledger.texture(texture)?)
                }
                Origin::Buffer(buffer) => s.states[item.first] = ledger.buffer(buffer)?,
                Origin::Previous { .. } | Origin::Next { .. } => {
                    let (pair, side) = self.pair_side(item.origin).unwrap();
                    s.states[item.first] = self.pairs[pair].states[side]
                }
                Origin::Surface(_) => {
                    s.states[item.first] = State {
                        access: Access::COLOR,
                        ..State::NEW
                    }
                }
                Origin::Transient => {
                    s.states[item.first].defined = false;
                    continue;
                }
            }
            s.begun[r] = true
        }
        Ok(())
    }

    /// Walks the frame from its end: which reads follow each read before the
    /// next write, and whether anything still needs what a pass wrote.
    fn look_ahead(&self, s: &mut Scratch) {
        let total = s.states.len();
        s.ahead.clear();
        s.ahead.resize(total, Access::NONE);
        s.needed.clear();
        s.needed.resize(total, false);
        for item in &self.items {
            if item.origin != Origin::Transient {
                s.needed[item.first..item.first + item.count()].fill(true)
            }
        }
        s.wants
            .resize_with(self.nodes.len().max(s.wants.len()), Vec::new);
        s.stores
            .resize_with(self.nodes.len().max(s.stores.len()), Vec::new);
        for &n in s.live.iter().rev() {
            let node = &self.nodes[n];
            let (wants, stores) = (&mut s.wants[n], &mut s.stores[n]);
            wants.clear();
            stores.clear();
            for u in &node.uses {
                let item = &self.items[u.resource as usize];
                let parts = item.parts(u.parts);
                stores.push(parts.clone().any(|p| s.needed[p]));
                let texture = !matches!(item.origin, Origin::Buffer(_));
                let join = |a: Access, b: Access| {
                    let both = a | b;
                    if both.is_valid(texture) { both } else { a }
                };
                let beside = |o: &&Use| o.resource == u.resource && o.parts.meets(u.parts);
                wants.push(match u.way {
                    Way::Write { .. } => u.access,
                    Way::Read => {
                        let now = node.uses.iter().filter(beside).map(|o| o.access);
                        parts
                            .map(|p| s.ahead[p])
                            .fold(now.fold(u.access, join), join)
                    }
                });
            }
            for (u, want) in node.uses.iter().zip(wants.iter()) {
                for p in self.items[u.resource as usize].parts(u.parts) {
                    match u.way {
                        Way::Read => {
                            s.ahead[p] = *want;
                            s.needed[p] = true
                        }
                        Way::Write { keeps } => {
                            s.ahead[p] = Access::NONE;
                            s.needed[p] = keeps
                        }
                    }
                }
            }
        }
    }

    fn undefined(&self, node: usize, item: &Item) -> Fault {
        Fault::UndefinedRead {
            pass: self.nodes[node].name.clone(),
            resource: item.name.clone(),
        }
    }

    fn wipe(&self, s: &mut Scratch, node: usize, item: &Item, part: usize) -> Result<()> {
        let wipe = self
            .wipes
            .iter()
            .position(|w| w.part == part)
            .ok_or_else(|| self.undefined(node, item))?;
        let at = (part - item.first) as u32;
        let access = match self.wipes[wipe].clear {
            Clear::Color(_) => Access::COLOR,
            Clear::Depth(_) => Access::DEPTH_WRITE,
        };
        let from = s.barriers.len();
        if s.states[part].access != access || s.states[part].written {
            let barrier = Barrier::Texture {
                texture: self.physical(item),
                mips: (at % item.mips, 1),
                layers: (at / item.mips, 1),
                before: s.states[part].access,
                after: access,
            };
            s.wait(barrier, part..part + 1)
        }
        s.states[part] = State {
            access,
            defined: true,
            written: true,
        };
        let end = s.barriers.len();
        s.steps.push(Step {
            job: Job::Wipe(wipe),
            barriers: from..end,
            colors: 0..0,
            depth: None,
        });
        s.free[part] = s.steps.len();
        Ok(())
    }

    fn physical(&self, item: &Item) -> Texture {
        let r = self
            .items
            .iter()
            .position(|i| i.first == item.first)
            .unwrap();
        self.textures[r].unwrap()[self.side]
    }

    fn transition(&self, s: &mut Scratch, node: usize, u: &Use, want: Access) -> Result<()> {
        let r = u.resource as usize;
        let item = &self.items[r];
        if let Origin::Surface(_) = item.origin {
            return Ok(());
        }
        let reads = u.way == Way::Read;
        let fits = |have: State| {
            let enough = if reads {
                have.access.contains(u.access)
            } else {
                have.access == u.access
            };
            enough && !have.written
        };
        if let Origin::Buffer(buffer) = item.origin {
            let state = s.states[item.first];
            if reads && !state.defined {
                return Err(self.undefined(node, item));
            }
            if !fits(state) {
                s.wait(
                    Barrier::Buffer {
                        buffer,
                        before: state.access,
                        after: want,
                    },
                    item.first..item.first + 1,
                );
                s.states[item.first] = State {
                    access: want,
                    written: false,
                    ..state
                }
            }
            return Ok(());
        }
        let texture = self.textures[r].unwrap()[self.side];
        if !s.begun[r] {
            if reads || u.way == (Way::Write { keeps: true }) {
                return Err(self.undefined(node, item));
            }
            s.begun[r] = true;
            let before = s.states[item.first].access;
            let others = item.shares.iter().fold(Access::NONE, |a, &o| {
                a | s.states[self.items[o as usize].first].access
            });
            let sharing = item.shares.iter().map(|&o| self.items[o as usize].first);
            s.wait(
                Barrier::Begin {
                    texture,
                    before,
                    others,
                    after: want,
                },
                sharing,
            );
            s.states[item.first] = State {
                access: want,
                ..State::NEW
            };
            return Ok(());
        }
        let first = s.states[item.part(u.parts.mips.0, u.parts.layers.0)];
        let alike =
            |p: usize| (s.states[p].access, s.states[p].written) == (first.access, first.written);
        if item.parts(u.parts).all(alike) {
            if !fits(first) {
                let (mips, layers) = (u.parts.mips, u.parts.layers);
                let barrier = Barrier::Texture {
                    texture,
                    mips,
                    layers,
                    before: first.access,
                    after: want,
                };
                s.wait(barrier, item.parts(u.parts));
                for p in item.parts(u.parts) {
                    s.states[p] = State {
                        access: want,
                        written: false,
                        ..s.states[p]
                    }
                }
            }
            return Ok(());
        }
        for p in item.parts(u.parts) {
            let have = s.states[p];
            if fits(have) {
                continue;
            }
            let at = (p - item.first) as u32;
            let (mips, layers) = ((at % item.mips, 1), (at / item.mips, 1));
            s.wait(
                Barrier::Texture {
                    texture,
                    mips,
                    layers,
                    before: have.access,
                    after: want,
                },
                p..p + 1,
            );
            s.states[p] = State {
                access: want,
                written: false,
                ..have
            }
        }
        Ok(())
    }

    fn run_length(&self, s: &Scratch, from: usize, areas: &[Option<Rect>]) -> usize {
        let head = &self.nodes[s.live[from]];
        if !self.joins || head.kind != Kind::Raster || areas[s.live[from]].is_some() {
            return 1;
        }
        let drawn = |u: &Use| {
            head.uses
                .iter()
                .any(|h| h.attachment && h.resource == u.resource && h.parts.meets(u.parts))
        };
        let resolved = |i: usize| {
            let targets = self.nodes[s.live[i]]
                .uses
                .iter()
                .filter(|u| u.access == Access::RESOLVE);
            let used = |r: u32| {
                s.live[from..i]
                    .iter()
                    .any(|&n| self.nodes[n].uses.iter().any(|u| u.resource == r))
            };
            targets.map(|u| u.resource).any(used)
        };
        let follows = |i: &usize| {
            let node = &self.nodes[s.live[*i]];
            node.bundle == head.bundle
                && areas[s.live[*i]].is_none()
                && !node.uses.iter().any(|u| !u.attachment && drawn(u))
                && !resolved(*i)
        };
        1 + (from + 1..s.live.len()).take_while(follows).count()
    }

    pub(crate) fn schedule(&mut self, ledger: &Ledger, frame: &Frame) -> Result<()> {
        let mut s = std::mem::take(&mut self.scratch);
        let done = self.fill(ledger, frame, &mut s);
        self.scratch = s;
        done
    }

    fn fill(&self, ledger: &Ledger, frame: &Frame, s: &mut Scratch) -> Result<()> {
        if frame.off.len() != self.nodes.len() {
            return Err(Fault::Misuse("the frame was made for another plan".into()));
        }
        if let Some(n) = (0..self.nodes.len()).find(|&n| frame.off[n] && !self.nodes[n].optional) {
            return Err(Fault::Misuse(format!(
                "{} is not optional",
                self.nodes[n].name
            )));
        }
        s.live.clear();
        s.live.extend(
            self.order
                .iter()
                .map(|&n| n as usize)
                .filter(|&n| !frame.off[n]),
        );
        s.steps.clear();
        s.barriers.clear();
        s.colors.clear();
        self.open(ledger, s)?;
        self.look_ahead(s);
        let mut from = 0;
        while from < s.live.len() {
            let to = from + self.run_length(s, from, &frame.areas);
            for i in from..to {
                let node = s.live[i];
                for u in &self.nodes[node].uses {
                    let item = &self.items[u.resource as usize];
                    let keeps = u.way != Way::Write { keeps: false };
                    if !keeps
                        || matches!(item.origin, Origin::Buffer(_) | Origin::Transient)
                        || i > from && u.attachment
                    {
                        continue;
                    }
                    for p in item.parts(u.parts) {
                        if !s.states[p].defined {
                            self.wipe(s, node, item, p)?
                        }
                    }
                }
            }
            let first = s.barriers.len();
            for i in from..to {
                let node = s.live[i];
                for (k, u) in self.nodes[node].uses.iter().enumerate() {
                    if i == from || !u.attachment || u.access == Access::RESOLVE {
                        let item = &self.items[u.resource as usize];
                        let want = s.wants[node][k];
                        self.transition(s, node, u, want)?;
                        let reads = u.way != Way::Write { keeps: false };
                        if reads
                            && item.origin == Origin::Transient
                            && !s.states[item.first].defined
                        {
                            return Err(self.undefined(node, item));
                        }
                    }
                }
            }
            let step = self.step(s, from..to, first);
            s.steps.push(step);
            for u in s.live[from..to].iter().flat_map(|&n| &self.nodes[n].uses) {
                for p in self.items[u.resource as usize].parts(u.parts) {
                    s.free[p] = s.steps.len()
                }
            }
            from = to
        }
        s.gather_barriers();
        Ok(())
    }

    fn step(&self, s: &mut Scratch, run: Range<usize>, first: usize) -> Step {
        let (head, tail) = (s.live[run.start], s.live[run.end - 1]);
        let node = &self.nodes[head];
        let colors = s.colors.len();
        let mut depth = None;
        for (k, u) in self.nodes[tail].uses.iter().enumerate() {
            let Way::Write { .. } = u.way else { continue };
            let keep = !u.attachment || u.access == Access::RESOLVE || s.stores[tail][k];
            for p in self.items[u.resource as usize].parts(u.parts) {
                s.states[p] = State {
                    defined: keep,
                    written: true,
                    ..s.states[p]
                }
            }
        }
        let store = |s: &Scratch, resource: u32, layer: u32| {
            let kept = s.states[self.items[resource as usize].part(0, layer)].defined;
            if kept { Store::Keep } else { Store::Discard }
        };
        for c in &node.colors {
            let ops = ColorOps {
                load: c.load,
                store: store(s, c.resource, 0),
            };
            s.colors.push(ops)
        }
        if let Some(d) = node.depth {
            depth = Some(DepthOps {
                load: d.load,
                store: store(s, d.resource, d.layer),
                read_only: d.read_only,
            })
        }
        Step {
            job: Job::Passes(run),
            barriers: first..s.barriers.len(),
            colors: colors..s.colors.len(),
            depth,
        }
    }
}
