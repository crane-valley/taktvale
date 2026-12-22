//! Locate transfers without returning the entire movement history.
use super::*;

pub const PLACEMENT: &[u8] = include_bytes!("../../../examples/cedar-ownership.json");
pub const MAX_HANDOFF: usize = MAX_TAKE_BYTES + MAX_CONFIG + 4096;

#[derive(Debug, Serialize)]
pub struct Inventory {
    pub boundary: u32,
    pub world_tick: String,
    pub tip: String,
    pub residents: [Resident; 5],
    pub timber: Stock,
    pub carried: u32,
}

#[derive(Default, Debug, Serialize)]
pub struct LocationIndex {
    pub first: Option<u32>,
    pub first_loaded: Option<u32>,
    pub previous: Option<u32>,
    pub next: Option<u32>,
    pub transfers: u32,
    pub loaded_transfers: u32,
}

impl LocationIndex {
    fn record(&mut self, input: u32, focus: u32, loaded: bool) {
        self.first.get_or_insert(input);
        if loaded {
            self.first_loaded.get_or_insert(input);
            self.loaded_transfers += 1;
        }
        if input < focus {
            self.previous = Some(input);
        } else if input > focus {
            self.next.get_or_insert(input);
        }
        self.transfers += 1;
    }
}

#[derive(Debug, Serialize)]
pub struct Handoff {
    pub version: u16,
    pub source: String,
    pub anchor: Position,
    pub cell_metres: u8,
    pub input: u32,
    pub end: u32,
    pub actions: [Action; 4],
    pub commands: Vec<Intent>,
    pub before: Inventory,
    pub after: Inventory,
    pub moved: Vec<u8>,
    pub crossing_trace: String,
    pub index: LocationIndex,
}

impl Session<'_, '_> {
    fn inventory(&self) -> io::Result<Inventory> {
        let boundary = self.live.tick();
        let residents = *self.owners.members();
        let carried = residents
            .iter()
            .filter_map(|r| r.bundle)
            .map(|b| u32::from(b.count))
            .sum();
        Ok(Inventory {
            boundary,
            world_tick: self.trial.grid.tick(boundary)?,
            tip: hex(&self.digest),
            residents,
            timber: self.owners.stock(),
            carried,
        })
    }
}

impl Trial {
    /// The index covers just the supplied recording, including its verified suffix.
    pub fn handoff(&self, input: u32) -> io::Result<Handoff> {
        let actions = *self
            .inputs
            .get(input as usize)
            .ok_or_else(|| invalid("Input outside the recording"))?;
        let mut cache = Cache::new(self.grid, 0, Delivery::Direct)?;
        let mut session = Session::start(self, &mut cache)?;
        let end = session.end();
        let mut index = LocationIndex::default();
        let mut result = None;
        for tick in 0..end {
            let before = (tick == input).then(|| session.inventory()).transpose()?;
            let cells = session.owners.members().map(|r| r.cell);
            let turn = session.step()?;
            let mut moved = vec![];
            for (cell, r) in cells.iter().zip(session.owners.members()) {
                if *cell != r.cell {
                    index.record(tick, input, r.bundle.is_some());
                    if tick == input {
                        moved.push(r.entity);
                    }
                }
            }
            if let Some(before) = before {
                result = Some(Handoff {
                    version: FORMAT,
                    source: hex(&self.identity),
                    anchor: self.grid.anchor,
                    cell_metres: self.config.cell_metres,
                    input,
                    end,
                    actions,
                    commands: turn.frame.commands,
                    before,
                    after: session.inventory()?,
                    moved,
                    crossing_trace: hex(&turn.digest),
                    index: LocationIndex::default(),
                });
            }
        }
        let mut result = result.ok_or_else(|| invalid("Missing handoff input"))?;
        result.index = index;
        Ok(result)
    }

    pub fn read_handoff(bytes: &[u8]) -> io::Result<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Input<T> {
            placement: Config,
            recording: T,
        }
        if bytes.len() > MAX_HANDOFF {
            return Err(invalid("Handoff document too large"));
        }
        let mut raw: Value = serde_json::from_slice(bytes)?;
        let fields = raw
            .as_object_mut()
            .ok_or_else(|| invalid("Expected a handoff object"))?;
        let placement = fields
            .remove("placement")
            .ok_or_else(|| invalid("Missing placement"))?;
        let config = serde_json::to_vec(&placement)?;
        let recording = fields
            .remove("recording")
            .ok_or_else(|| invalid("Missing recording"))?;
        if recording.get("inputs").is_some() {
            let doc: Input<replay::take::Document> = serde_json::from_slice(bytes)?;
            if json!(doc.placement) != placement {
                return Err(invalid("Expected a named placement"));
            }
            Self::from_take(Take::validate(doc.recording, recording)?, &config)
        } else {
            let doc: Input<plan::Plan> = serde_json::from_slice(bytes)?;
            if json!(doc.placement) != placement
                || serde_json::to_vec(&recording)?.len() > MAX_BYTES
            {
                return Err(invalid("Invalid placement or plan size"));
            }
            Self::from_guide(Mission::validate(doc.recording, recording)?, &config)
        }
    }

    pub fn available(&self) -> u32 {
        self.inputs.len() as u32
    }
}
