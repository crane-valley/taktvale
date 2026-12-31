use crate::{
    Blob, Clear, Fault, Graph, Image, PassId, Result,
    graph::{ColorUse, DepthUse, Kind, Origin, Parts, Pass, Use, Way},
    ledger::State,
    schedule::{Frame, Scratch},
};
use std::{cmp::Reverse, collections::BinaryHeap};
use taktvale_gpu::*;

pub(crate) struct Item {
    pub name: String,
    pub origin: Origin,
    pub shape: Shape,
    pub mips: u32,
    pub layers: u32,
    pub first: usize,
    pub shares: Vec<u32>,
}

impl Item {
    pub fn count(&self) -> usize {
        (self.mips * self.layers) as usize
    }
    pub fn part(&self, mip: u32, layer: u32) -> usize {
        self.first + (layer * self.mips + mip) as usize
    }
    pub fn parts(&self, parts: Parts) -> impl Iterator<Item = usize> + Clone {
        let (first, mips) = (self.first, self.mips);
        (parts.layers.0..parts.layers.0 + parts.layers.1).flat_map(move |l| {
            (parts.mips.0..parts.mips.0 + parts.mips.1)
                .map(move |m| first + (l * mips + m) as usize)
        })
    }
}

pub(crate) struct Node {
    pub name: String,
    pub section: u16,
    pub kind: Kind,
    pub optional: bool,
    pub uses: Vec<Use>,
    pub colors: Vec<ColorUse>,
    pub depth: Option<DepthUse>,
    pub bundle: usize,
    pub surface: Option<Surface>,
}

#[derive(Clone, Copy)]
pub(crate) struct Pair {
    pub states: [State; 2],
}

pub(crate) struct Wipe {
    pub part: usize,
    pub targets: [Target; 2],
    pub clear: Clear,
}

pub struct Plan {
    pub(crate) nodes: Vec<Node>,
    pub(crate) items: Vec<Item>,
    pub(crate) order: Vec<u32>,
    pub(crate) targets: Vec<Option<[Target; 2]>>,
    outputs: Vec<Outputs>,
    pub(crate) textures: Vec<Option<[Texture; 2]>>,
    pub(crate) pairs: Vec<Pair>,
    pub(crate) rest: Vec<State>,
    pub(crate) wipes: Vec<Wipe>,
    pub(crate) side: usize,
    pub(crate) joins: bool,
    pub(crate) times: bool,
    pub(crate) scratch: Scratch,
    sections: Vec<String>,
    owned: Vec<Texture>,
    owned_targets: Vec<Made>,
}

fn sort(graph: &Graph) -> Result<Vec<u32>> {
    let n = graph.passes.len();
    let mut after: Vec<Vec<u32>> = vec![vec![]; n];
    let mut waits = vec![0u32; n];
    let mut edge = |from: PassId, to: u32| {
        if from.0 != to {
            after[from.0 as usize].push(to);
            waits[to as usize] += 1
        }
    };
    for (i, pass) in graph.passes.iter().enumerate() {
        for u in &pass.uses {
            let version = &graph.resources[u.resource as usize].versions[u.version as usize];
            if let Some(writer) = version.writer {
                edge(writer, i as u32)
            }
            if let (Way::Read, Some(next)) = (u.way, version.successor) {
                edge(PassId(i as u32), next.0)
            }
        }
    }
    let mut ready: BinaryHeap<_> = (0..n as u32)
        .filter(|&i| waits[i as usize] == 0)
        .map(Reverse)
        .collect();
    let mut order = vec![];
    while let Some(Reverse(i)) = ready.pop() {
        order.push(i);
        for &next in &after[i as usize] {
            waits[next as usize] -= 1;
            if waits[next as usize] == 0 {
                ready.push(Reverse(next))
            }
        }
    }
    if order.len() < n {
        let stuck = (0..n)
            .filter(|&i| waits[i] > 0)
            .map(|i| graph.passes[i].name.clone())
            .collect();
        return Err(Fault::Cycle(stuck));
    }
    Ok(order)
}

fn check(graph: &Graph, support: &Support) -> Result<()> {
    if graph
        .resources
        .iter()
        .filter(|r| matches!(r.origin, Origin::Surface(_)))
        .count()
        > 1
    {
        return Err(Fault::Misuse("a frame draws into one surface".into()));
    }
    for pass in &graph.passes {
        let resource = |u: &Use| &graph.resources[u.resource as usize];
        for (i, u) in pass.uses.iter().enumerate() {
            let r = resource(u);
            let reads = !matches!(u.way, Way::Write { keeps: false });
            let empty = matches!(
                r.origin,
                Origin::Transient | Origin::Next { .. } | Origin::Surface(_)
            );
            if reads && empty && u.version == 0 {
                return Err(Fault::UndefinedRead {
                    pass: pass.name.clone(),
                    resource: r.name.clone(),
                });
            }
            if let (Origin::Previous { .. }, Way::Write { .. }) = (r.origin, u.way) {
                return Err(Fault::Misuse(format!(
                    "{} writes {}, which belongs to the frame before",
                    pass.name, r.name
                )));
            }
            if matches!(r.origin, Origin::Surface(_)) && u.access != Access::COLOR {
                return Err(Fault::Misuse(format!(
                    "{}: a surface is only drawn into",
                    pass.name
                )));
            }
            for other in &pass.uses[..i] {
                if other.resource != u.resource || !other.parts.meets(u.parts) {
                    continue;
                }
                let both = other.access | u.access;
                let attached = both.contains(Access::DEPTH_READ) && both != Access::DEPTH_READ;
                let texture = !matches!(r.origin, Origin::Buffer(_));
                let clash = both.writes()
                    || !both.is_valid(texture)
                    || (attached && !support.caps.sampled_depth_attachment);
                if clash {
                    return Err(Fault::PassConflict {
                        pass: pass.name.clone(),
                        resource: r.name.clone(),
                    });
                }
            }
        }
        if pass.kind != Kind::Raster {
            continue;
        }
        if pass.colors.is_empty() && pass.depth.is_none() {
            return Err(Fault::Misuse(format!("{} draws into nothing", pass.name)));
        }
        let (size, samples) = extent(graph, pass);
        for u in pass
            .uses
            .iter()
            .filter(|u| u.attachment || u.access == Access::PIXEL_INPUT)
        {
            let r = resource(u);
            let single = u.access == Access::RESOLVE;
            let fits = if single {
                r.samples == 1 && samples > 1
            } else {
                r.samples == samples
            };
            if r.size != size || !fits {
                return Err(Fault::Extent {
                    pass: pass.name.clone(),
                    resource: r.name.clone(),
                });
            }
        }
        let surface = pass.colors.iter().any(|c| {
            matches!(
                graph.resources[c.resource as usize].origin,
                Origin::Surface(_)
            )
        });
        let lasting = |u: &Use| {
            u.access.writes()
                && !matches!(resource(u).origin, Origin::Surface(_) | Origin::Transient)
        };
        let leaves = |u: &Use| {
            let outside = |p: &Pass| {
                p.uses.iter().any(|o| o.resource == u.resource)
                    && !p
                        .uses
                        .iter()
                        .any(|o| matches!(resource(o).origin, Origin::Surface(_)))
            };
            u.access.writes()
                && resource(u).origin == Origin::Transient
                && graph.passes.iter().any(outside)
        };
        if surface && pass.uses.iter().any(|u| lasting(u) || leaves(u)) {
            return Err(Fault::Misuse(format!(
                "{} draws into a surface, which may be missing, and into something that lasts",
                pass.name
            )));
        }
    }
    Ok(())
}

fn check_optional(graph: &Graph) -> Result<()> {
    for (own, pass) in (0..).zip(&graph.passes).filter(|p| !p.1.optional) {
        for u in pass
            .uses
            .iter()
            .filter(|u| u.way != Way::Write { keeps: false })
        {
            let r = &graph.resources[u.resource as usize];
            if !matches!(r.origin, Origin::Transient | Origin::Next { .. }) {
                continue;
            }
            let certain = r.versions[1..=u.version as usize].iter().any(|v| {
                let writer = v.writer.unwrap().0;
                !graph.passes[writer as usize].optional && writer != own
            });
            if !certain {
                return Err(Fault::UndefinedRead {
                    pass: pass.name.clone(),
                    resource: r.name.clone(),
                });
            }
        }
    }
    Ok(())
}

fn extent(graph: &Graph, pass: &Pass) -> ([u32; 2], u32) {
    let first = pass
        .colors
        .first()
        .map(|c| c.resource)
        .or(pass.depth.map(|d| d.resource));
    first.map_or(([0, 0], 1), |r| {
        (
            graph.resources[r as usize].size,
            graph.resources[r as usize].samples,
        )
    })
}

// The pixel inputs of a run become one list, because a tile GPU wants to know all of them when
// it opens the target.
fn bundles(graph: &mut Graph, order: &[u32], joins: bool) -> Result<Vec<usize>> {
    let mut bundle: Vec<usize> = (0..graph.passes.len()).collect();
    if !joins {
        return Ok(bundle);
    }
    let places = |p: &Pass| {
        let colors: Vec<_> = p.colors.iter().map(|c| c.resource).collect();
        (colors, p.depth.map(|d| (d.resource, d.layer, d.read_only)))
    };
    let mut last: Option<u32> = None;
    let mut place = vec![0; graph.passes.len()];
    for (n, &i) in order.iter().enumerate() {
        place[i as usize] = n
    }
    for &i in order {
        let pass = &graph.passes[i as usize];
        if pass.kind != Kind::Raster {
            if !pass.optional {
                last = None
            }
            continue;
        }
        let keeps = pass.colors.iter().all(|c| c.load == Load::Keep)
            && pass.depth.is_none_or(|d| d.load == Load::Keep);
        let ready = |head: usize| {
            pass.uses
                .iter()
                .filter(|u| u.access == Access::PIXEL_INPUT)
                .all(|u| {
                    let writer =
                        graph.resources[u.resource as usize].versions[u.version as usize].writer;
                    writer.is_none_or(|w| place[w.0 as usize] < place[head])
                })
        };
        if let Some(l) = last
            && keeps
            && ready(bundle[l as usize])
            && places(&graph.passes[l as usize]) == places(pass)
        {
            bundle[i as usize] = bundle[l as usize]
        }
        if !pass.optional || bundle[i as usize] != i as usize {
            last = Some(i)
        }
        if pass.colors.iter().any(|c| c.into.is_some()) {
            last = None
        }
    }
    for head in 0..graph.passes.len() {
        let members: Vec<usize> = (0..graph.passes.len())
            .filter(|&i| bundle[i] == head)
            .collect();
        if members.len() < 2 {
            continue;
        }
        let mut all: Vec<Option<Use>> = vec![];
        for &m in &members {
            let pass = &graph.passes[m];
            for (n, resource) in pass.inputs.iter().enumerate() {
                let Some(resource) = resource else { continue };
                if all.len() <= n {
                    all.resize(n + 1, None)
                }
                let found = pass
                    .uses
                    .iter()
                    .find(|u| u.resource == *resource && u.access == Access::PIXEL_INPUT);
                match (&all[n], found) {
                    (Some(a), Some(b)) if (a.resource, a.version) != (b.resource, b.version) => {
                        return Err(Fault::Misuse(format!(
                            "{}: input {n} is another texture in a pass that shares its attachments",
                            pass.name
                        )));
                    }
                    _ => all[n] = found.copied(),
                }
            }
        }
        for &m in &members {
            let pass = &mut graph.passes[m];
            pass.inputs.resize(all.len(), None);
            for (n, u) in all.iter().enumerate() {
                if let (None, Some(u)) = (pass.inputs[n], u) {
                    pass.inputs[n] = Some(u.resource);
                    pass.uses.push(*u)
                }
            }
        }
    }
    Ok(bundle)
}

fn uses_of(graph: &Graph, resource: u32) -> TextureUse {
    let mut uses = graph.resources[resource as usize].handed;
    for u in graph
        .passes
        .iter()
        .flat_map(|p| &p.uses)
        .filter(|u| u.resource == resource)
    {
        for (access, needs) in [
            (Access::SAMPLED_VERTEX, TextureUse::SAMPLED),
            (Access::SAMPLED_FRAGMENT, TextureUse::SAMPLED),
            (Access::SAMPLED_COMPUTE, TextureUse::SAMPLED),
            (Access::RESOLVE, TextureUse::COLOR),
            (Access::PIXEL_INPUT, TextureUse::PIXEL_INPUT),
            (Access::COLOR, TextureUse::COLOR),
            (Access::DEPTH_WRITE, TextureUse::DEPTH),
            (Access::DEPTH_READ, TextureUse::DEPTH),
            (Access::COPY_SOURCE, TextureUse::COPY_SOURCE),
            (Access::COPY_TARGET, TextureUse::COPY_TARGET),
            (Access::STORAGE_WRITE, TextureUse::STORAGE_WRITE),
        ] {
            if u.access.contains(access) {
                uses |= needs
            }
        }
    }
    uses
}

#[derive(Default, PartialEq)]
struct Attached {
    colors: Vec<ColorView>,
    resolves: Vec<Option<ColorView>>,
    depth: Option<DepthView>,
    inputs: Vec<Option<Texture>>,
}

struct Made {
    name: String,
    all: Attached,
    target: Target,
}
impl Attached {
    fn target<D: Device>(&self, device: &mut D, name: &str) -> Result<Target> {
        Ok(device.create_target(&TargetDesc {
            name,
            colors: &self.colors,
            resolves: &self.resolves,
            depth: self.depth,
            inputs: &self.inputs,
        })?)
    }
}

struct Maker<'a, D: Device> {
    device: &'a mut D,
    owned: Vec<Texture>,
    targets: Vec<Made>,
}

impl<D: Device> Maker<'_, D> {
    fn target(&mut self, name: &str, all: Attached) -> Result<Target> {
        if let Some(t) = self.targets.iter().find(|t| t.all == all) {
            return Ok(t.target);
        }
        let target = all.target(self.device, name)?;
        self.targets.push(Made {
            name: name.to_owned(),
            all,
            target,
        });
        Ok(target)
    }
    fn undo(self) {
        for t in self.targets {
            let _ = self.device.destroy_target(t.target);
        }
        for t in self.owned {
            let _ = self.device.destroy_texture(t);
        }
    }
}

impl Plan {
    pub fn compile<D: Device>(mut graph: Graph, device: &mut D) -> Result<Self> {
        if let Some(fault) = graph.fault.take() {
            return Err(fault);
        }
        let support = device.support().clone();
        check(&graph, &support)?;
        let order = sort(&graph)?;
        let bundle = bundles(&mut graph, &order, support.caps.tile_memory)?;
        check_optional(&graph)?;
        let mut maker = Maker {
            device,
            owned: vec![],
            targets: vec![],
        };
        match Self::make(graph, order, bundle, &support, &mut maker) {
            Ok(plan) => Ok(plan),
            Err(fault) => {
                maker.undo();
                Err(fault)
            }
        }
    }

    fn make<D: Device>(
        graph: Graph,
        order: Vec<u32>,
        bundle: Vec<usize>,
        support: &Support,
        maker: &mut Maker<D>,
    ) -> Result<Self> {
        let mut items = vec![];
        let mut first = 0;
        for r in &graph.resources {
            items.push(Item {
                name: r.name.clone(),
                origin: r.origin,
                shape: r.shape,
                mips: r.mips,
                layers: r.layers,
                first,
                shares: vec![],
            });
            first += (r.mips * r.layers) as usize
        }
        let mut textures = vec![None; items.len()];
        Self::make_transients(&graph, &order, maker, &mut items, &mut textures)?;

        let mut pairs = vec![];
        for (n, info) in graph.pairs.iter().enumerate() {
            let ends = |r: &usize| matches!(items[*r].origin, Origin::Previous { pair } | Origin::Next { pair } if pair == n);
            let ends: Vec<usize> = (0..items.len()).filter(ends).collect();
            let uses = ends
                .iter()
                .fold(TextureUse::COLOR, |a, &r| a | uses_of(&graph, r as u32));
            let mut made = vec![];
            for side in ["even", "odd"] {
                let name = format!("{} {side}", items[ends[0]].name);
                let desc = TextureDesc {
                    samples: info.samples,
                    ..TextureDesc::flat(&name, info.format, info.size, uses)
                };
                made.push(maker.device.create_texture(&desc)?);
                maker.owned.push(made[made.len() - 1])
            }
            let both = [made[0], made[1]];
            pairs.push(Pair {
                states: [State::NEW; 2],
            });
            for r in ends {
                let next = matches!(items[r].origin, Origin::Next { .. });
                textures[r] = Some(if next { both } else { [both[1], both[0]] })
            }
        }
        for (r, item) in items.iter().enumerate() {
            if let Origin::Kept { texture, .. } = item.origin {
                textures[r] = Some([texture; 2])
            }
        }

        let texture = |r: u32, side: usize| textures[r as usize].unwrap()[side];
        let (mut targets, mut outputs) = (vec![], vec![]);
        for pass in &graph.passes {
            let format = |r: u32| graph.resources[r as usize].format;
            outputs.push(Outputs {
                colors: pass.colors.iter().map(|c| format(c.resource)).collect(),
                depth: pass.depth.map(|d| format(d.resource)),
                samples: extent(&graph, pass).1,
                inputs: pass.inputs.iter().map(|i| i.map(format)).collect(),
            });
            if pass.kind != Kind::Raster {
                targets.push(None);
                continue;
            }
            let mut both = vec![];
            for side in 0..2 {
                let view = |r: u32| match graph.resources[r as usize].origin {
                    Origin::Surface(surface) => ColorView::Surface(surface),
                    _ => ColorView::Texture {
                        texture: texture(r, side),
                        mip: 0,
                        layer: 0,
                    },
                };
                let resolved = pass.colors.iter().any(|c| c.into.is_some());
                let resolves = pass
                    .colors
                    .iter()
                    .filter(|_| resolved)
                    .map(|c| c.into.map(view))
                    .collect();
                let all = Attached {
                    colors: pass.colors.iter().map(|c| view(c.resource)).collect(),
                    resolves,
                    depth: pass.depth.map(|d| DepthView {
                        texture: texture(d.resource, side),
                        layer: d.layer,
                    }),
                    inputs: pass
                        .inputs
                        .iter()
                        .map(|i| i.map(|r| texture(r, side)))
                        .collect(),
                };
                both.push(maker.target(&pass.name, all)?)
            }
            targets.push(Some([both[0], both[1]]))
        }

        let mut wipes = vec![];
        for (r, item) in items.iter().enumerate() {
            let clear = match item.origin {
                Origin::Kept {
                    first: Some(clear), ..
                } => clear,
                Origin::Previous { .. } => Clear::Color([0.; 4]),
                _ => continue,
            };
            let mips = match clear {
                Clear::Color(_) => item.mips,
                Clear::Depth(_) => 1,
            };
            let parts = (0..item.layers).flat_map(|l| (0..mips).map(move |m| (m, l)));
            for (mip, layer) in parts {
                let mut both = vec![];
                for side in 0..2 {
                    let texture = texture(r as u32, side);
                    let mut all = Attached::default();
                    match clear {
                        Clear::Color(_) => all.colors.push(ColorView::Texture {
                            texture,
                            mip,
                            layer,
                        }),
                        Clear::Depth(_) => all.depth = Some(DepthView { texture, layer }),
                    }
                    both.push(maker.target(&item.name, all)?)
                }
                wipes.push(Wipe {
                    part: item.part(mip, layer),
                    targets: [both[0], both[1]],
                    clear,
                })
            }
        }

        let surface = |p: &Pass| {
            p.colors
                .iter()
                .find_map(|c| match graph.resources[c.resource as usize].origin {
                    Origin::Surface(s) => Some(s),
                    _ => None,
                })
        };
        let surfaces: Vec<Option<Surface>> = graph.passes.iter().map(surface).collect();
        let nodes =
            graph
                .passes
                .into_iter()
                .zip(bundle)
                .zip(surfaces)
                .map(|((p, bundle), surface)| Node {
                    name: p.name,
                    section: p.section as u16,
                    kind: p.kind,
                    optional: p.optional,
                    uses: p.uses,
                    colors: p.colors,
                    depth: p.depth,
                    bundle,
                    surface,
                });
        Ok(Self {
            nodes: nodes.collect(),
            order,
            targets,
            outputs,
            textures,
            pairs,
            rest: vec![State::NEW; first],
            wipes,
            side: 0,
            joins: support.caps.tile_memory,
            times: support.caps.timing,
            scratch: Scratch::default(),
            sections: graph.sections,
            owned: std::mem::take(&mut maker.owned),
            owned_targets: std::mem::take(&mut maker.targets),
            items,
        })
    }

    fn make_transients<D: Device>(
        graph: &Graph,
        order: &[u32],
        maker: &mut Maker<D>,
        items: &mut [Item],
        textures: &mut [Option<[Texture; 2]>],
    ) -> Result<()> {
        let mut places = vec![];
        let mut descs = vec![];
        for (r, resource) in graph.resources.iter().enumerate() {
            if resource.origin != Origin::Transient {
                continue;
            }
            let touches = |&step: &usize| {
                let pass = &graph.passes[order[step] as usize];
                pass.uses.iter().any(|u| u.resource == r as u32)
            };
            let steps: Vec<usize> = (0..order.len()).filter(touches).collect();
            let (Some(&from), Some(&to)) = (steps.first(), steps.last()) else {
                return Err(Fault::Misuse(format!("no pass uses {}", resource.name)));
            };
            let pass = &graph.passes[order[from] as usize];
            let drawn = |u: &Use| {
                u.attachment && u.way == Way::Write { keeps: false } && u.access != Access::RESOLVE
            };
            let inside = |u: &Use| u.resource != r as u32 || drawn(u);
            places.push(r);
            descs.push(TransientDesc {
                texture: TextureDesc {
                    samples: resource.samples,
                    ..TextureDesc::flat(
                        &resource.name,
                        resource.format,
                        resource.size,
                        uses_of(graph, r as u32),
                    )
                },
                span: (from as u32, to as u32),
                on_tile: from == to && pass.uses.iter().all(inside),
            })
        }
        if descs.is_empty() {
            return Ok(());
        }
        let made = maker.device.create_transients(&descs)?;
        for (&r, t) in places.iter().zip(&made) {
            maker.owned.push(t.texture);
            textures[r] = Some([t.texture; 2]);
            items[r].shares = t.shares.iter().map(|&s| places[s] as u32).collect()
        }
        Ok(())
    }

    /// For a surface whose images are new and as large as before. Everything
    /// else stays, history too. After an error it can be called again.
    pub fn renew_surface<D: Device>(&mut self, device: &mut D) -> Result<()> {
        let surface = |c: &ColorView| matches!(c, ColorView::Surface(_));
        let mut done = Ok(());
        for made in &mut self.owned_targets {
            if !made.all.colors.iter().any(surface) {
                continue;
            }
            let new = made.all.target(device, &made.name)?;
            let old = std::mem::replace(&mut made.target, new);
            let known = self.targets.iter_mut().flatten().flatten();
            known.filter(|t| **t == old).for_each(|t| *t = new);
            done = done.and(device.destroy_target(old))
        }
        Ok(done?)
    }

    /// For a buffer that was made anew, such as a larger one. Everything else
    /// stays, history too. The ledger has to know the new one, and the groups
    /// that name the old one are the caller's.
    pub fn replace_buffer(&mut self, blob: Blob, new: Buffer) -> Result<()> {
        let item = self.items.get_mut(blob.resource as usize);
        let Some(Origin::Buffer(buffer)) = item.map(|i| &mut i.origin) else {
            return Err(Fault::Misuse("the plan has no such buffer".into()));
        };
        *buffer = new;
        Ok(())
    }

    /// Goes on after an error, so that nothing is left, and gives the first.
    pub fn destroy<D: Device>(self, device: &mut D) -> Result<()> {
        let mut done = Ok(());
        for t in self.owned_targets {
            done = done.and(device.destroy_target(t.target))
        }
        for t in self.owned {
            done = done.and(device.destroy_texture(t))
        }
        Ok(done?)
    }

    /// The texture behind an image. History pairs swap with every submitted
    /// frame, so a group that names one is made for each `side`.
    pub fn texture(&self, image: Image, side: usize) -> Result<Texture> {
        let both = self
            .textures
            .get(image.resource as usize)
            .copied()
            .flatten();
        both.map(|t| t[side])
            .ok_or_else(|| Fault::Misuse("a surface has no texture to read".into()))
    }
    pub fn view(&self, image: Image, side: usize) -> Result<TextureView> {
        let texture = self.texture(image, side)?;
        let item = &self.items[image.resource as usize];
        let flat = TextureDesc::flat("", Format::R8Unorm, [1, 1], TextureUse::NONE);
        Ok(TextureView::full(
            texture,
            &TextureDesc {
                shape: item.shape,
                mips: item.mips,
                layers: item.layers,
                ..flat
            },
        ))
    }
    pub fn side(&self) -> usize {
        self.side
    }
    pub fn outputs(&self, pass: PassId) -> &Outputs {
        &self.outputs[pass.0 as usize]
    }
    pub fn name(&self, pass: PassId) -> &str {
        &self.nodes[pass.0 as usize].name
    }
    pub fn order(&self) -> impl Iterator<Item = PassId> {
        self.order.iter().map(|&i| PassId(i))
    }
    pub fn reset_history(&mut self) {
        for pair in &mut self.pairs {
            for s in &mut pair.states {
                s.defined = false
            }
        }
    }
    pub fn has_history(&self) -> bool {
        self.pairs.iter().all(|p| p.states[1 - self.side].defined)
    }
    pub fn sections(&self) -> &[String] {
        &self.sections
    }
    pub fn frame(&self) -> Frame {
        Frame::new(self.nodes.len())
    }
    pub fn sum(&self, timings: &Timings) -> Vec<(&str, f32)> {
        let mut out: Vec<(&str, f32)> = self.sections.iter().map(|s| (&s[..], 0.)).collect();
        for (timer, ms) in &timings.spans {
            if let Some(s) = out.get_mut(*timer as usize) {
                s.1 += ms
            }
        }
        out
    }
}
