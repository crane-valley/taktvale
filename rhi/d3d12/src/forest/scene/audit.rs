//! Check the recorded legacy barriers at command use. No GPU work or barrier generation.
mod commands;
pub(super) use commands::Recording;

use super::{graph::*, tables::Source, trace::Key, *};
use std::collections::{BTreeMap, BTreeSet};
use windows::core::Interface;

type State = D3D12_RESOURCE_STATES;
pub(super) type Exit = BTreeMap<Key, State>;
type Access = (Id, Region, Usage);

struct Tracked {
    key: Key,
    entry: State,
    current: State,
    last_use: State,
    since_use: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Audit {
    prior: Option<Exit>,
    warm: bool,
    temporal: bool,
    tracked: BTreeMap<Id, Tracked>,
    resources: BTreeMap<usize, Id>,
    views: BTreeMap<usize, Access>,
    pass: Option<usize>,
    outputs: Vec<Access>,
    inputs: Vec<Access>,
    shader: Option<bool>,
    uses: BTreeSet<(Id, Id, Region, Usage)>,
    barriers: Vec<Value>,
    changes: Vec<Value>,
    commands: u64,
    checks: u64,
    draws: u64,
    dispatched: bool,
    wind_copy: Option<u64>,
    wind_upload: Option<u64>,
}

fn initial(key: Key) -> Result<State> {
    use Source::*;
    Ok(match key {
        Key::Srv(Sun | Local | Depth) | Key::ReflectionDepth => D3D12_RESOURCE_STATE_DEPTH_WRITE,
        Key::Srv(Wind | PreviousWind) => D3D12_RESOURCE_STATE_COPY_DEST,
        Key::Srv(Hdr) => D3D12_RESOURCE_STATE_RESOLVE_DEST,
        Key::Srv(Sprites) => D3D12_RESOURCE_STATE_COMMON,
        Key::BackBuffer => D3D12_RESOURCE_STATE_PRESENT,
        Key::Srv(Bounce(_) | Reflection | Motion | Glow | Film | HistoryColour(_))
        | Key::Msaa
        | Key::Offscreen => D3D12_RESOURCE_STATE_RENDER_TARGET,
        _ => anyhow::bail!("Unsupported mutable forest target {key:?}"),
    })
}

fn required(key: Key, layout: Layout) -> Result<State> {
    Ok(match layout {
        Layout::Common if key == Key::Srv(Source::Sprites) => D3D12_RESOURCE_STATE_COMMON,
        Layout::Present if key == Key::BackBuffer => D3D12_RESOURCE_STATE_PRESENT,
        Layout::Shader if key == Key::Srv(Source::Sprites) => {
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE
        }
        Layout::Shader => SAMPLED,
        Layout::Colour => D3D12_RESOURCE_STATE_RENDER_TARGET,
        Layout::DepthWrite => D3D12_RESOURCE_STATE_DEPTH_WRITE,
        Layout::DepthReadSampled => {
            D3D12_RESOURCE_STATE_DEPTH_READ | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE
        }
        Layout::CopySource => D3D12_RESOURCE_STATE_COPY_SOURCE,
        Layout::CopyDest => D3D12_RESOURCE_STATE_COPY_DEST,
        Layout::ResolveSource => D3D12_RESOURCE_STATE_RESOLVE_SOURCE,
        Layout::ResolveDest => D3D12_RESOURCE_STATE_RESOLVE_DEST,
        Layout::Uav => D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        _ => anyhow::bail!("Unsupported forest layout {layout:?} on {key:?}"),
    })
}

fn supported(key: Key, state: State) -> bool {
    use Layout::*;
    let allowed: &[Layout] = match key {
        Key::BackBuffer => &[Present, Colour],
        Key::Srv(Source::Sprites) => &[Common, Uav, Shader],
        Key::Srv(Source::Depth) => &[DepthWrite, DepthReadSampled],
        Key::Srv(Source::Sun | Source::Local) => &[DepthWrite, Shader],
        Key::ReflectionDepth => &[DepthWrite],
        Key::Srv(Source::Hdr) => &[ResolveDest, Shader],
        Key::Srv(Source::Wind | Source::PreviousWind) => &[CopySource, CopyDest, Shader],
        Key::Msaa => &[Colour, ResolveSource],
        Key::Offscreen => &[Colour, CopySource],
        _ => &[Colour, Shader],
    };
    allowed
        .iter()
        .any(|&layout| required(key, layout).is_ok_and(|s| s == state))
}

impl Audit {
    pub fn new(warm: bool, temporal: bool, prior: Option<Exit>) -> Self {
        Self {
            warm,
            temporal,
            prior,
            ..Default::default()
        }
    }

    pub fn track(&mut self, id: Id, key: Key, raw: &ID3D12Resource, entry: State) -> Result<()> {
        self.register(id, key, raw.as_raw() as usize, entry)
    }

    fn register(&mut self, id: Id, key: Key, address: usize, entry: State) -> Result<()> {
        ensure!(
            supported(key, entry),
            "Unsupported entry state {} for {key:?}",
            entry.0
        );
        if !self.warm || matches!(key, Key::Srv(Source::Sprites) | Key::BackBuffer) {
            ensure!(
                entry == initial(key)?,
                "Incorrect initial state for {key:?}"
            );
        } else if let Some(prior) = &self.prior {
            ensure!(
                prior.get(&key) == Some(&entry),
                "Prior submission disagrees for {key:?}"
            );
        }
        ensure!(
            self.resources.insert(address, id).is_none(),
            "Aliased forest target {key:?}"
        );
        let tracked = Tracked {
            key,
            entry,
            current: entry,
            last_use: entry,
            since_use: Vec::new(),
        };
        ensure!(
            self.tracked.insert(id, tracked).is_none(),
            "Duplicate forest target {key:?}"
        );
        Ok(())
    }

    pub fn view(&mut self, handle: D3D12_CPU_DESCRIPTOR_HANDLE, access: Access) -> Result<()> {
        ensure!(self.tracked.contains_key(&access.0), "Unknown target view");
        ensure!(
            self.views.insert(handle.ptr, access).is_none(),
            "Duplicate target descriptor"
        );
        Ok(())
    }

    fn lookup(&self, raw: &ID3D12Resource) -> Result<Id> {
        self.resources
            .get(&(raw.as_raw() as usize))
            .copied()
            .context("Unregistered target resource")
    }

    fn barrier(&mut self, id: Id, subresource: u32, before: State, after: State) -> Result<()> {
        ensure!(self.barriers.len() < 4096, "Forest barrier limit");
        ensure!(
            subresource == D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
            "Partial forest barrier"
        );
        let t = self
            .tracked
            .get_mut(&id)
            .context("Unknown target barrier")?;
        ensure!(
            t.current == before,
            "Barrier {} on {:?} starts at {}, expected {}",
            self.barriers.len(),
            t.key,
            before.0,
            t.current.0
        );
        ensure!(
            before != after && supported(t.key, after),
            "Unsupported transition on {:?} to {}",
            t.key,
            after.0
        );
        let event = self.barriers.len();
        t.current = after;
        t.since_use.push(event);
        self.barriers.push(json!({"id":event,"resource":id,"after_commands":self.commands,"before":before.0,"after":after.0}));
        Ok(())
    }

    #[cfg(test)]
    pub fn barrier_count(&self) -> usize {
        self.barriers.len()
    }

    pub fn pass(&mut self, id: usize) {
        self.pass = Some(id);
        self.invalidate_shader();
    }

    pub fn invalidate_shader(&mut self) {
        self.shader = None;
        self.inputs.clear();
    }

    pub fn bind(&mut self, compute: bool) {
        self.inputs.clear();
        self.shader = Some(compute);
    }

    pub fn shader_read(&mut self, access: Access) -> Result<()> {
        ensure!(
            self.tracked.contains_key(&access.0),
            "Unknown frame shader input"
        );
        self.inputs.push(access);
        Ok(())
    }

    fn check(&mut self, (id, range, usage): Access) -> Result<()> {
        let pass = self.pass.context("Forest command outside a pass")?;
        let t = self.tracked.get_mut(&id).context("Unknown target use")?;
        let expected = required(t.key, usage.layout)?;
        ensure!(
            t.current == expected,
            "Pass {pass} command {} on {:?} requires {:?} ({}), recorded state {}",
            self.commands,
            t.key,
            usage.layout,
            expected.0,
            t.current.0
        );
        self.checks += 1;
        if !t.since_use.is_empty() {
            self.changes
                .push(json!({"resource":id,"pass":pass,"command":self.commands,
                "from":t.last_use.0,"to":expected.0,"via":std::mem::take(&mut t.since_use)}));
        }
        t.last_use = expected;
        self.uses.insert((pass, id, range, usage));
        ensure!(self.uses.len() <= 65_536, "Forest command usage limit");
        Ok(())
    }

    fn issue(&mut self, uses: &[Access]) -> Result<()> {
        self.commands += 1;
        for &access in uses {
            self.check(access)?;
        }
        Ok(())
    }

    fn shader_command(&mut self, compute: bool) -> Result<()> {
        ensure!(
            self.shader == Some(compute),
            "Missing current forest shader inputs"
        );
        self.commands += 1;
        for i in 0..self.inputs.len() {
            self.check(self.inputs[i])?;
        }
        Ok(())
    }

    pub fn draw(&mut self) -> Result<()> {
        self.shader_command(false)?;
        ensure!(!self.outputs.is_empty(), "Missing draw outputs");
        self.draws += 1;
        let blend = self.outputs.iter().any(|a| a.2 == DEPTH_TEST);
        for i in 0..self.outputs.len() {
            let (id, region, mut usage) = self.outputs[i];
            if blend && usage == CLEAR_COLOUR {
                usage = BLEND_COLOUR;
            }
            if matches!(usage, CLEAR_COLOUR | CLEAR_DEPTH)
                && self.tracked[&id].key != Key::BackBuffer
            {
                let pass = self.pass.context("Draw outside pass")?;
                ensure!(
                    self.uses.contains(&(pass, id, region, usage)),
                    "Pass {pass} draw before clearing target {id}"
                );
            }
            self.check((id, region, usage))?;
        }
        Ok(())
    }

    pub fn dispatch(&mut self, sprites: &ID3D12Resource, bytes: u64) -> Result<()> {
        ensure!(
            !self.dispatched,
            "Repeated sprite UAV dispatch needs a separate ordering audit"
        );
        self.dispatched = true;
        self.shader_command(true)?;
        let id = self.lookup(sprites)?;
        self.check((
            id,
            Region::Buffer {
                start: 0,
                end: bytes,
            },
            UAV_WRITE,
        ))
    }

    fn wind_order(&self) -> Result<()> {
        ensure!(
            self.temporal == self.wind_copy.is_some(),
            "Unexpected wind history copy count"
        );
        ensure!(
            self.warm || self.wind_upload.is_some(),
            "Missing initial wind upload"
        );
        if let (Some(copy), Some(upload)) = (self.wind_copy, self.wind_upload) {
            ensure!(
                if self.warm {
                    copy < upload
                } else {
                    upload < copy
                },
                "Wind history copy is on the wrong side of the upload"
            );
        }
        Ok(())
    }

    pub fn partial(&self) -> Value {
        let states:Vec<_>=self.tracked.iter().map(|(&id,t)|json!({
            "resource":id, "entry":t.entry.0, "current":t.current.0, "name":format!("{:?}",t.key)
        })).collect();
        json!({"version":1,"scope":"mutable_forest_targets","partial":true,"pass":self.pass,
            "commands":self.commands,"draws":self.draws,"checks":self.checks,
            "states":states,"recorded":self.barriers,"intervals":self.changes})
    }

    pub fn finish(&self, graph: &Graph) -> Result<(Value, Exit)> {
        ensure!(
            self.commands > 0 && self.draws > 0,
            "Empty forest command audit"
        );
        self.wind_order()?;
        let declarations: BTreeSet<_> = graph
            .declarations()
            .filter(|(_, id, _, _)| self.tracked.contains_key(id))
            .collect();
        if let Some(missing) = declarations.difference(&self.uses).next() {
            anyhow::bail!("Unobserved target declaration {missing:?}");
        }
        if let Some(extra) = self.uses.difference(&declarations).next() {
            anyhow::bail!("Undeclared target command {extra:?}");
        }
        let mut states = Vec::new();
        let mut exit = Exit::new();
        for (&id, t) in &self.tracked {
            let layout = graph.initial(id).context("Missing target entry layout")?;
            ensure!(
                required(t.key, layout)? == t.entry,
                "Graph entry disagrees for {:?}",
                t.key
            );
            let next = match t.key {
                Key::BackBuffer => {
                    ensure!(
                        t.current == D3D12_RESOURCE_STATE_PRESENT,
                        "Missing return to PRESENT"
                    );
                    None
                }
                Key::Srv(Source::Sprites) => {
                    let expected = if self.dispatched {
                        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE
                    } else {
                        D3D12_RESOURCE_STATE_COMMON
                    };
                    ensure!(t.current == expected, "Missing sprite transition");
                    Some(D3D12_RESOURCE_STATE_COMMON)
                }
                _ => Some(t.current),
            };
            states.push(json!({"resource":id,"entry":t.entry.0,"exit":t.current.0,"next":next.map(|s|s.0),"trailing":t.since_use}));
            if let Some(state) = next {
                ensure!(exit.insert(t.key, state).is_none(), "Duplicate target exit");
            }
        }
        if let Some(prior) = &self.prior {
            ensure!(prior.keys().eq(exit.keys()), "Tracked target set changed");
        }
        let seed = if !self.warm {
            "creation"
        } else if self.prior.is_some() {
            "previous_submission"
        } else {
            "unverified_entry"
        };
        Ok((
            json!({"version":1,"scope":"mutable_forest_targets","seed":seed,
            "commands":self.commands,"draws":self.draws,"checks":self.checks,
            "covered":self.uses.len(),"states":states,"recorded":self.barriers,"intervals":self.changes}),
            exit,
        ))
    }
}

#[cfg(test)]
mod tests;
