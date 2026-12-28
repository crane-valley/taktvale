use crate::{
    Clear, Fault, Frame, Ledger, PassId, Plan, Result,
    graph::{Kind, Origin},
    schedule::{Job, Step},
};
use std::ops::Range;
use taktvale_gpu::*;

pub enum Scope<'a, C: Commands> {
    Raster(&'a mut C::Raster),
    Compute(&'a mut C::Compute),
    Copies(&'a mut C::Copies),
    /// With the timer for the native calls, and outside of every pass.
    External(&'a mut C, Option<u16>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Submitted {
    pub submission: Submission,
    pub surface: Option<Acquired>,
}

pub struct Run<'p, R: Recording> {
    plan: &'p mut Plan,
    ledger: &'p mut Ledger,
    frame: Frame,
    recording: R,
}

pub struct Part<'r, C: Commands> {
    plan: &'r Plan,
    frame: &'r Frame,
    commands: C,
    steps: Range<usize>,
}

pub struct Done<F> {
    steps: Range<usize>,
    surface: Option<Acquired>,
    finished: F,
}

impl Plan {
    pub fn start<'p, R: Recording>(
        &'p mut self,
        ledger: &'p mut Ledger,
        recording: R,
        frame: Frame,
    ) -> Result<Run<'p, R>> {
        self.schedule(ledger, &frame)?;
        Ok(Run {
            plan: self,
            ledger,
            frame,
            recording,
        })
    }

    fn timer(&self, node: usize) -> Option<u16> {
        self.times.then_some(self.nodes[node].section)
    }

    fn fill_part<C: Commands>(&self, commands: C, wipe: usize) -> C {
        let wipe = &self.wipes[wipe];
        let color;
        let mut desc = PassDesc {
            name: "first clear",
            target: wipe.targets[self.side],
            colors: &[],
            depth: None,
            area: None,
            timer: None,
        };
        match wipe.clear {
            Clear::Color(value) => {
                color = [ColorOps {
                    load: Load::Clear(value),
                    store: Store::Keep,
                }];
                desc.colors = &color
            }
            Clear::Depth(value) => {
                desc.depth = Some(DepthOps {
                    load: Load::Clear(value),
                    store: Store::Keep,
                    read_only: false,
                })
            }
        }
        commands.raster(&desc).end()
    }

    fn step_of(&self, pass: PassId) -> usize {
        let place = |n: usize| self.order.iter().position(|&i| i as usize == n);
        let s = &self.scratch;
        let before = |step: &Step| match &step.job {
            Job::Passes(run) => place(s.live[run.start]) < place(pass.0 as usize),
            Job::Wipe(_) => false,
        };
        s.steps.iter().rposition(before).map_or(0, |i| i + 1)
    }

    fn commit(&mut self, ledger: &mut Ledger) {
        for item in &self.items {
            let states = &self.scratch.states[item.first..item.first + item.count()];
            match item.origin {
                Origin::Kept { texture, .. } => ledger.set_texture(texture, states),
                Origin::Buffer(buffer) => ledger.set_buffer(buffer, states[0]),
                Origin::Previous { pair } => self.pairs[pair].states[1 - self.side] = states[0],
                Origin::Next { pair } => self.pairs[pair].states[self.side] = states[0],
                Origin::Transient => self.rest[item.first] = states[0],
                Origin::Surface(_) => {}
            }
        }
        self.side = 1 - self.side
    }
}

impl<R: Recording> Run<'_, R> {
    /// A cut inside passes that run as one, or between those that draw into the
    /// surface, moves behind them. Gives one part more than there are cuts, some
    /// perhaps empty.
    pub fn parts(&self, cuts: &[PassId]) -> Result<Vec<Part<'_, R::Commands<'_>>>> {
        let s = &self.plan.scratch;
        let shown = |step: &Step| match &step.job {
            Job::Passes(run) => self.plan.nodes[s.live[run.start]].surface.is_some(),
            Job::Wipe(_) => false,
        };
        let first = s.steps.iter().position(shown).unwrap_or(0);
        let after = s.steps.iter().rposition(shown).map_or(0, |i| i + 1);
        let whole = |end| if first < end { end.max(after) } else { end };
        let mut ends: Vec<usize> = cuts.iter().map(|&p| whole(self.plan.step_of(p))).collect();
        ends.sort_unstable();
        ends.push(s.steps.len());
        let mut from = 0;
        let part = |to| {
            let steps = std::mem::replace(&mut from, to)..to;
            let commands = self.recording.commands()?;
            Ok(Part {
                plan: self.plan,
                frame: &self.frame,
                commands,
                steps,
            })
        };
        ends.into_iter().map(part).collect()
    }

    /// Takes all parts in any order.
    pub fn submit(self, parts: impl IntoIterator<Item = Done<R::Finished>>) -> Result<Submitted> {
        let mut parts: Vec<_> = parts.into_iter().collect();
        parts.sort_by_key(|p| (p.steps.start, p.steps.end));
        let end = parts
            .iter()
            .try_fold(0, |at, p| (p.steps.start == at).then_some(p.steps.end));
        if end != Some(self.plan.scratch.steps.len()) {
            return Err(Fault::Misuse(
                "a frame is submitted with all of its parts".into(),
            ));
        }
        let surface = parts.iter().find_map(|p| p.surface);
        let submission = self
            .recording
            .submit(parts.into_iter().map(|p| p.finished))?;
        self.plan.commit(self.ledger);
        Ok(Submitted {
            submission,
            surface,
        })
    }
}

impl<C: Commands> Part<'_, C> {
    pub fn record(
        self,
        mut draw: impl FnMut(PassId, Scope<'_, C>) -> Result<()>,
    ) -> Result<Done<C::Finished>> {
        let Self {
            plan,
            frame,
            mut commands,
            steps,
        } = self;
        let s = &plan.scratch;
        let mut surface = None;
        for step in &s.steps[steps.clone()] {
            let barriers = &s.barriers[step.barriers.clone()];
            if !barriers.is_empty() {
                commands.barriers(barriers)
            }
            let passes = match &step.job {
                Job::Wipe(wipe) => {
                    commands = plan.fill_part(commands, *wipe);
                    continue;
                }
                Job::Passes(run) => &s.live[run.clone()],
            };
            let (head, tail) = (passes[0], passes[passes.len() - 1]);
            let node = &plan.nodes[head];
            let id = PassId(head as u32);
            if let Some(image) = node.surface {
                let answer = match surface {
                    Some(answer) => answer,
                    None => *surface.insert(commands.acquire(image)?),
                };
                if answer != Acquired::Ready {
                    continue;
                }
            }
            commands = match node.kind {
                Kind::External => {
                    draw(id, Scope::External(&mut commands, plan.timer(head)))?;
                    commands
                }
                Kind::Copies => {
                    let mut copies = commands.copies(&node.name, plan.timer(head));
                    draw(id, Scope::Copies(&mut copies))?;
                    copies.end()
                }
                Kind::Compute => {
                    let mut compute = commands.compute(&node.name, plan.timer(head));
                    draw(id, Scope::Compute(&mut compute))?;
                    compute.end()
                }
                Kind::Raster => {
                    let mut raster = commands.raster(&PassDesc {
                        name: &node.name,
                        target: plan.targets[tail].unwrap()[plan.side],
                        colors: &s.colors[step.colors.clone()],
                        depth: step.depth,
                        area: frame.areas[head],
                        timer: plan.timer(head),
                    });
                    for &pass in passes {
                        draw(PassId(pass as u32), Scope::Raster(&mut raster))?
                    }
                    raster.end()
                }
            }
        }
        Ok(Done {
            steps,
            surface,
            finished: commands.finish(),
        })
    }
}
