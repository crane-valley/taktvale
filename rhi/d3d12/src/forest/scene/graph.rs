//! Validation and reporting for one observed direct-queue command list.
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeSet, ops::Range};

const MAX_RESOURCES: usize = 8192;
const MAX_PASSES: usize = 128;
const MAX_USES: usize = 65_536;
const MAX_SPANS: usize = 131_072;
const MAX_EDGES: usize = 262_144;
const MAX_VISITS: usize = 262_144;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Shape {
    Texture {
        width: u64,
        height: u32,
        depth: u16,
        mips: u16,
        layers: u16,
        samples: u32,
        format: i32,
    },
    Buffer {
        bytes: u64,
    },
}

impl Shape {
    fn units(self) -> u64 {
        match self {
            Self::Texture { mips, layers, .. } => u64::from(mips) * u64::from(layers),
            Self::Buffer { bytes } => bytes,
        }
    }

    fn json(self) -> Value {
        match self {
            Self::Texture {
                width,
                height,
                depth,
                mips,
                layers,
                samples,
                format,
            } => json!({
                "kind":"texture","width":width,"height":height,"depth":depth,"mips":mips,
                "layers":layers,"samples":samples,"dxgi_format":format
            }),
            Self::Buffer { bytes } => json!({"kind":"buffer","bytes":bytes}),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Layout {
    Common,
    Shader,
    Colour,
    DepthWrite,
    DepthReadSampled,
    CopySource,
    CopyDest,
    ResolveSource,
    ResolveDest,
    Uav,
    Input,
    Present,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Mode {
    Read,
    Initialize,
    Preserve,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Usage {
    scope: &'static str,
    access: &'static str,
    pub(super) layout: Layout,
    mode: Mode,
}

macro_rules! usages {
    ($($name:ident => ($scope:literal, $access:literal, $layout:ident, $mode:ident)),+ $(,)?) => {
        $(pub(super) const $name: Usage = Usage {
            scope: $scope, access: $access, layout: Layout::$layout, mode: Mode::$mode,
        };)+
    };
}

usages! {
    SHADER => ("vertex_or_pixel", "srv", Shader, Read),
    COMPUTE => ("compute", "srv", Shader, Read),
    RAW_UPLOAD => ("compute", "srv", Input, Read),
    VERTEX_SHADER => ("vertex", "srv", Shader, Read),
    CAMERA => ("shader", "constant", Input, Read),
    VERTEX => ("input_assembler", "vertex", Input, Read),
    INDEX => ("input_assembler", "index", Input, Read),
    CLEAR_COLOUR => ("output_merger", "colour", Colour, Initialize),
    BLEND_COLOUR => ("output_merger", "colour", Colour, Preserve),
    CLEAR_DEPTH => ("depth_test", "depth_write", DepthWrite, Initialize),
    DEPTH_TEST => ("depth_test", "depth_read", DepthReadSampled, Read),
    DEPTH_SAMPLE => ("pixel", "srv", DepthReadSampled, Read),
    COPY_FROM => ("copy", "copy_source", CopySource, Read),
    COPY_TO => ("copy", "copy_dest", CopyDest, Initialize),
    RESOLVE_FROM => ("resolve", "resolve_source", ResolveSource, Read),
    RESOLVE_TO => ("resolve", "resolve_dest", ResolveDest, Initialize),
    UAV_WRITE => ("compute", "uav_write", Uav, Initialize),
    PRESENT => ("present", "present", Present, Read),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Region {
    Whole,
    Texture {
        mip: u16,
        mips: u16,
        layer: u16,
        layers: u16,
    },
    Buffer {
        start: u64,
        end: u64,
    },
}

impl Region {
    pub fn layer(layer: u16) -> Self {
        Self::Texture {
            mip: 0,
            mips: 1,
            layer,
            layers: 1,
        }
    }

    fn spans(self, shape: Shape) -> Result<Vec<Range<u64>>> {
        let spans = match (self, shape) {
            (Self::Whole, _) => std::iter::once(0..shape.units()).collect(),
            (
                Self::Texture {
                    mip,
                    mips: mip_count,
                    layer,
                    layers: layer_count,
                },
                Shape::Texture { mips, layers, .. },
            ) => {
                ensure!(
                    mip < mips
                        && layer < layers
                        && (1..=mips - mip).contains(&mip_count)
                        && (1..=layers - layer).contains(&layer_count),
                    "texture subresource out of range"
                );
                let stride = u64::from(mips);
                if mip_count == mips {
                    std::iter::once(
                        u64::from(layer) * stride..u64::from(layer + layer_count) * stride,
                    )
                    .collect()
                } else {
                    (layer..layer + layer_count)
                        .map(|i| {
                            let start = u64::from(i) * stride + u64::from(mip);
                            start..start + u64::from(mip_count)
                        })
                        .collect()
                }
            }
            (Self::Buffer { start, end }, Shape::Buffer { bytes }) => {
                ensure!(start < end && end <= bytes, "buffer range out of bounds");
                std::iter::once(start..end).collect()
            }
            _ => anyhow::bail!("range kind does not match resource"),
        };
        Ok(spans)
    }

    fn json(self) -> Value {
        match self {
            Self::Whole => json!({"whole":true}),
            Self::Texture {
                mip,
                mips,
                layer,
                layers,
            } => json!({"first_mip":mip,"mip_count":mips,"first_layer":layer,"layer_count":layers}),
            Self::Buffer { start, end } => json!({"start":start,"end":end}),
        }
    }
}

pub(super) type Id = usize;

struct Resource {
    name: String,
    shape: Shape,
    import: Option<&'static str>,
    initial_layout: Option<Layout>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Use {
    resource: Id,
    region: Region,
    usage: Usage,
}

struct Pass {
    name: &'static str,
    uses: Vec<Use>,
    seen_reads: BTreeSet<Use>,
}

#[derive(Default)]
pub(super) struct Graph {
    resources: Vec<Resource>,
    passes: Vec<Pass>,
    use_count: usize,
}

#[derive(Clone)]
struct Atom {
    initialized: bool,
    layout: Option<Layout>,
    writer: Option<Id>,
    readers: Vec<Id>,
    first: Option<Id>,
    last: Option<Id>,
    last_usage: Option<Usage>,
}

impl Atom {
    fn new(resource: &Resource) -> Self {
        Self {
            initialized: resource.import.is_some(),
            layout: resource.initial_layout,
            writer: None,
            readers: Vec::new(),
            first: None,
            last: None,
            last_usage: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Hazard {
    Raw,
    War,
    Waw,
    Layout,
}

type Edge = (Id, Id, Id, u64, u64, Hazard);

struct Partition {
    cuts: Vec<u64>,
    atoms: Vec<Atom>,
}

impl Graph {
    pub fn resource(
        &mut self,
        name: String,
        shape: Shape,
        import: Option<&'static str>,
        initial_layout: Option<Layout>,
    ) -> Result<Id> {
        ensure!(
            self.resources.len() < MAX_RESOURCES,
            "resource report limit"
        );
        ensure!(
            shape.units() != 0 && shape.units() <= (1u64 << 36),
            "invalid resource extent"
        );
        ensure!(
            import.is_none() || initial_layout.is_some(),
            "import has no declared layout"
        );
        if let Shape::Texture {
            width,
            height,
            depth,
            mips,
            layers,
            samples,
            ..
        } = shape
        {
            ensure!(
                width != 0
                    && height != 0
                    && depth != 0
                    && mips <= 16
                    && layers <= 512
                    && matches!(samples, 1 | 2 | 4 | 8),
                "invalid texture description"
            );
        }
        let id = self.resources.len();
        self.resources.push(Resource {
            name,
            shape,
            import,
            initial_layout,
        });
        Ok(id)
    }

    pub fn pass(&mut self, name: &'static str) -> Result<()> {
        ensure!(self.passes.len() < MAX_PASSES, "pass report limit");
        self.passes.push(Pass {
            name,
            uses: Vec::new(),
            seen_reads: BTreeSet::new(),
        });
        Ok(())
    }

    pub fn access(&mut self, resource: Id, region: Region, usage: Usage) -> Result<()> {
        ensure!(
            resource < self.resources.len(),
            "unknown resource {resource}"
        );
        let pass = self
            .passes
            .last_mut()
            .ok_or_else(|| anyhow::anyhow!("access outside pass"))?;
        let access = Use {
            resource,
            region,
            usage,
        };
        if usage.mode == Mode::Read && !pass.seen_reads.insert(access) {
            return Ok(());
        }
        ensure!(self.use_count < MAX_USES, "access report limit");
        self.use_count += 1;
        pass.uses.push(access);
        Ok(())
    }

    pub fn pass_count(&self) -> usize {
        self.passes.len()
    }

    pub fn initial(&self, id: Id) -> Option<Layout> {
        self.resources.get(id)?.initial_layout
    }

    pub fn declarations(&self) -> impl Iterator<Item = (Id, Id, Region, Usage)> + '_ {
        self.passes.iter().enumerate().flat_map(|(p, pass)| {
            pass.uses
                .iter()
                .map(move |u| (p, u.resource, u.region, u.usage))
        })
    }

    pub fn labels(&self) -> Value {
        let labels = |id: Id, name: &str| json!({"id":id,"name":name});
        let passes: Vec<_> = self
            .passes
            .iter()
            .enumerate()
            .map(|(i, p)| labels(i, p.name))
            .collect();
        let resources: Vec<_> = self
            .resources
            .iter()
            .enumerate()
            .map(|(i, r)| labels(i, &r.name))
            .collect();
        json!({"version":1,"queue":"direct","passes":passes,"resources":resources})
    }

    pub fn report(&self) -> Result<Value> {
        let mut partitions = self.partition()?;
        let mut edges = BTreeSet::<Edge>::new();
        let mut visits = 0;
        let mut pass_report = Vec::with_capacity(self.passes.len());
        for (p, pass) in self.passes.iter().enumerate() {
            self.validate_resolve(pass)?;
            let mut accesses = Vec::with_capacity(pass.uses.len());
            for u in &pass.uses {
                let r = u.resource;
                let resource = &self.resources[r];
                match u.usage.layout {
                    Layout::Colour
                    | Layout::DepthWrite
                    | Layout::DepthReadSampled
                    | Layout::ResolveSource
                    | Layout::ResolveDest
                    | Layout::Present => ensure!(
                        matches!(resource.shape, Shape::Texture { .. }),
                        "attachment use on buffer"
                    ),
                    Layout::Input => ensure!(
                        matches!(resource.shape, Shape::Buffer { .. }),
                        "buffer input use on texture"
                    ),
                    _ => {}
                }
                for span in u.region.spans(resource.shape)? {
                    let Partition {
                        cuts: positions,
                        atoms,
                    } = &mut partitions[r];
                    let lo = positions
                        .binary_search(&span.start)
                        .expect("registered range start");
                    let hi = positions
                        .binary_search(&span.end)
                        .expect("registered range end");
                    visits += hi - lo;
                    ensure!(visits <= MAX_VISITS, "range validation work limit");
                    for cut in lo..hi {
                        let limits = positions[cut]..positions[cut + 1];
                        let atom = &mut atoms[cut];
                        if atom.last == Some(p) {
                            let previous = atom.last_usage.expect("previous use");
                            ensure!(
                                previous.mode == Mode::Read
                                    && u.usage.mode == Mode::Read
                                    && previous.layout == u.usage.layout,
                                "pass {} has incompatible overlapping accesses to {} at {:?}",
                                pass.name,
                                resource.name,
                                limits
                            );
                            continue;
                        }
                        let Usage { mode, layout, .. } = u.usage;
                        ensure!(
                            mode == Mode::Initialize || atom.initialized,
                            "pass {} reads uninitialized {} at {:?}",
                            pass.name,
                            resource.name,
                            limits
                        );
                        let mut edge = |from, hazard| {
                            edges.insert((from, p, r, limits.start, limits.end, hazard));
                        };
                        if let Some(writer) = atom.writer {
                            if mode != Mode::Initialize {
                                edge(writer, Hazard::Raw);
                            }
                            if mode != Mode::Read {
                                edge(writer, Hazard::Waw);
                            }
                        }
                        if mode != Mode::Read {
                            for &reader in &atom.readers {
                                edge(reader, Hazard::War);
                            }
                        }
                        if atom.layout.is_some_and(|last| last != layout) {
                            if let Some(last) = atom.last {
                                edge(last, Hazard::Layout);
                            }
                            for &reader in &atom.readers {
                                edge(reader, Hazard::Layout);
                            }
                        }
                        ensure!(edges.len() <= MAX_EDGES, "dependency report limit");
                        if mode == Mode::Read {
                            atom.readers.push(p);
                        } else {
                            atom.initialized = true;
                            atom.writer = Some(p);
                            atom.readers.clear();
                        }
                        atom.layout = Some(layout);
                        atom.first.get_or_insert(p);
                        atom.last = Some(p);
                        atom.last_usage = Some(u.usage);
                    }
                }
                accesses.push(json!({
                    "resource":r,"range":u.region.json(),"scope":u.usage.scope,"access":u.usage.access,
                    "layout":format!("{:?}",u.usage.layout),"mode":format!("{:?}",u.usage.mode)
                }));
            }
            pass_report.push(json!({"id":p,"name":pass.name,"accesses":accesses}));
        }
        let resources: Vec<_> = self.resources.iter().enumerate().map(|(r, resource)| {
            let mut ranges = Vec::new();
            let Partition { cuts, atoms } = &partitions[r];
            for (i, atom) in atoms.iter().enumerate() {
                if let Some(first) = atom.first {
                    ranges.push(json!({"start":cuts[i],"end":cuts[i+1],"first":first,"last":atom.last}));
                }
            }
            json!({"id":r,"name":resource.name,"shape":resource.shape.json(),
                "import":resource.import,"initial_layout":resource.initial_layout.map(|l| format!("{l:?}")),
                "lifetimes":ranges})
        }).collect();
        let dependencies: Vec<_> = edges.into_iter().map(|(from,to,resource,start,end,hazard)| {
            json!({"from":from,"to":to,"resource":resource,"start":start,"end":end,"kind":format!("{hazard:?}")})
        }).collect();
        Ok(
            json!({"version":1,"valid":true,"queue":"direct","passes":pass_report,
            "resources":resources,"dependencies":dependencies}),
        )
    }

    fn partition(&self) -> Result<Vec<Partition>> {
        let mut covers: Vec<_> = self
            .resources
            .iter()
            .map(|r| vec![0, r.shape.units()])
            .collect();
        let mut boundaries = 0;
        for pass in &self.passes {
            for u in &pass.uses {
                let spans = u.region.spans(self.resources[u.resource].shape)?;
                boundaries += spans.len();
                ensure!(boundaries <= MAX_SPANS, "range report limit");
                for span in spans {
                    covers[u.resource].extend([span.start, span.end]);
                }
            }
        }
        Ok(covers
            .into_iter()
            .zip(&self.resources)
            .map(|(mut cuts, r)| {
                cuts.sort_unstable();
                cuts.dedup();
                let atoms = vec![Atom::new(r); cuts.len() - 1];
                Partition { cuts, atoms }
            })
            .collect())
    }
    fn validate_resolve(&self, pass: &Pass) -> Result<()> {
        let sources: Vec<_> = pass
            .uses
            .iter()
            .filter(|u| u.usage == RESOLVE_FROM)
            .collect();
        let destinations: Vec<_> = pass.uses.iter().filter(|u| u.usage == RESOLVE_TO).collect();
        if sources.is_empty() && destinations.is_empty() {
            return Ok(());
        }
        ensure!(
            sources.len() == 1 && destinations.len() == 1,
            "resolve has no single pair"
        );
        let shape = |u: &Use| self.resources[u.resource].shape;
        let a = sources[0];
        let b = destinations[0];
        let valid = match (shape(a), shape(b)) {
            (
                Shape::Texture {
                    width,
                    height,
                    depth: 1,
                    mips: 1,
                    layers: 1,
                    samples,
                    format,
                },
                Shape::Texture {
                    width: dw,
                    height: dh,
                    depth: 1,
                    mips: 1,
                    layers: 1,
                    samples: 1,
                    format: df,
                },
            ) => width == dw && height == dh && samples > 1 && format == df,
            _ => false,
        };
        ensure!(
            valid && a.region == Region::Whole && b.region == Region::Whole,
            "incompatible resolve surfaces"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texture(mips: u16, layers: u16, samples: u32) -> Shape {
        Shape::Texture {
            width: 32,
            height: 32,
            depth: 1,
            mips,
            layers,
            samples,
            format: 10,
        }
    }

    fn buffer(graph: &mut Graph, name: &str) -> Id {
        graph
            .resource(name.to_owned(), Shape::Buffer { bytes: 256 }, None, None)
            .unwrap()
    }

    #[test]
    fn graph_reads_require_all_requested_layers_and_mips() -> Result<()> {
        let mut graph = Graph::default();
        let shadow = graph.resource("shadow".into(), texture(2, 2, 1), None, None)?;
        graph.pass("near")?;
        graph.access(shadow, Region::layer(0), CLEAR_DEPTH)?;
        graph.pass("sample")?;
        let exact = Region::Texture {
            mip: 0,
            mips: 1,
            layer: 0,
            layers: 1,
        };
        graph.access(shadow, exact, SHADER)?;
        let report = graph.report()?;
        assert_eq!(report["valid"], true);
        assert_eq!(report["dependencies"][0]["kind"], "Raw");
        assert_eq!(report["resources"][0]["lifetimes"][0]["last"], 1);
        graph.access(shadow, Region::Whole, SHADER)?;
        let error = graph.report().unwrap_err();
        assert!(error.to_string().contains("reads uninitialized shadow"));
        Ok(())
    }

    #[test]
    fn graph_detects_exact_buffer_hazards_and_partial_initialization() -> Result<()> {
        let mut graph = Graph::default();
        let sprites = buffer(&mut graph, "sprites");
        graph.pass("dispatch")?;
        let active = Region::Buffer { start: 0, end: 192 };
        graph.access(sprites, active, UAV_WRITE)?;
        graph.pass("draw")?;
        graph.access(sprites, active, VERTEX_SHADER)?;
        graph.pass("refill")?;
        graph.access(
            sprites,
            Region::Buffer {
                start: 128,
                end: 256,
            },
            UAV_WRITE,
        )?;
        let report = graph.report()?;
        let edges = report["dependencies"].as_array().unwrap();
        assert!(
            edges
                .iter()
                .any(|v| v["from"] == 0 && v["to"] == 1 && v["kind"] == "Raw")
        );
        for (prior, kind) in [(0, "Waw"), (1, "War")] {
            assert!(edges.iter().any(|v| v["from"] == prior
                && v["to"] == 2
                && v["kind"] == kind
                && v["start"] == 128
                && v["end"] == 192));
        }

        let mut gap = Graph::default();
        let sprites = buffer(&mut gap, "sprites");
        gap.pass("dispatch")?;
        gap.access(sprites, active, UAV_WRITE)?;
        gap.pass("draw")?;
        gap.access(
            sprites,
            Region::Buffer { start: 0, end: 193 },
            VERTEX_SHADER,
        )?;
        assert!(
            gap.report()
                .unwrap_err()
                .to_string()
                .contains("uninitialized sprites at 192..193")
        );
        Ok(())
    }

    #[test]
    fn graph_allows_readonly_dsv_and_srv_but_rejects_conflicting_writes() -> Result<()> {
        let mut graph = Graph::default();
        let depth = graph.resource("depth".into(), texture(1, 1, 4), None, None)?;
        graph.pass("main")?;
        graph.access(depth, Region::Whole, CLEAR_DEPTH)?;
        graph.pass("particles")?;
        graph.access(depth, Region::Whole, DEPTH_TEST)?;
        graph.access(depth, Region::Whole, DEPTH_SAMPLE)?;
        assert!(graph.report().is_ok());
        graph.access(depth, Region::Whole, CLEAR_DEPTH)?;
        assert!(
            graph
                .report()
                .unwrap_err()
                .to_string()
                .contains("overlapping accesses")
        );

        let mut graph = Graph::default();
        let depth = graph.resource("depth".into(), texture(1, 2, 1), None, None)?;
        graph.pass("shadow_owners")?;
        graph.access(depth, Region::layer(0), CLEAR_DEPTH)?;
        graph.access(depth, Region::layer(1), CLEAR_DEPTH)?;
        assert!(graph.report().is_ok());
        graph.access(depth, Region::layer(1), CLEAR_DEPTH)?;
        assert!(
            graph
                .report()
                .unwrap_err()
                .to_string()
                .contains("overlapping accesses")
        );
        Ok(())
    }

    #[test]
    fn graph_validates_resolve_and_late_color_load() -> Result<()> {
        let check = |samples, initialized| {
            let mut graph = Graph::default();
            let msaa = graph.resource("msaa".into(), texture(1, 1, samples), None, None)?;
            let hdr = graph.resource("hdr".into(), texture(1, 1, 1), None, None)?;
            if initialized {
                graph.pass("main")?;
                graph.access(msaa, Region::Whole, CLEAR_COLOUR)?;
            }
            graph.pass("particles")?;
            graph.access(msaa, Region::Whole, BLEND_COLOUR)?;
            graph.pass("resolve")?;
            graph.access(msaa, Region::Whole, RESOLVE_FROM)?;
            graph.access(hdr, Region::Whole, RESOLVE_TO)?;
            graph.report()
        };
        assert!(check(4, true).is_ok());
        assert!(
            check(4, false)
                .unwrap_err()
                .to_string()
                .contains("uninitialized msaa")
        );
        assert!(
            check(1, true)
                .unwrap_err()
                .to_string()
                .contains("incompatible resolve surfaces")
        );
        Ok(())
    }

    #[test]
    fn graph_rejects_missing_imports_wrong_range_kind_and_missing_layout() -> Result<()> {
        let mut graph = Graph::default();
        assert!(
            graph
                .resource(
                    "camera".into(),
                    Shape::Buffer { bytes: 512 },
                    Some("cpu"),
                    None
                )
                .is_err()
        );
        let assets = graph.resource(
            "assets".into(),
            texture(1, 1, 1),
            Some("upload"),
            Some(Layout::Shader),
        )?;
        graph.pass("samples")?;
        assert!(graph.access(500, Region::Whole, SHADER).is_err());
        graph.access(assets, Region::Buffer { start: 0, end: 1 }, SHADER)?;
        assert!(
            graph
                .report()
                .unwrap_err()
                .to_string()
                .contains("range kind")
        );
        Ok(())
    }
}
