//! The action CLI and MCP discovery share this closed set of commands.
use crate::{Access, Fault, SCHEMA, compare, execute, playtest, scenario};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy)]
enum Field {
    Text(&'static str),
    Number(&'static str, u32, u32),
    Coordinate(&'static str),
    Original,
    Document(&'static str),
}
use Field::*;

impl Field {
    fn name(self) -> &'static str {
        match self {
            Document("store_request" | "inspect_request") => "request",
            Text(name) | Number(name, ..) | Coordinate(name) | Document(name) => name,
            Original => "original",
        }
    }

    fn schema(self, root: &mut Value) -> Value {
        match self {
            Text("route") => {
                json!({"type":"string","maxLength":199,"pattern":"^[a-z0-9-]{1,24}(,[a-z0-9-]{1,24}){0,7}$"})
            }
            Text("detail") => json!({"type":"string","enum":["project"]}),
            Text("game") => json!({"type":"string","enum":["emberford","alder-reach"]}),
            Text("variant") => json!({"type":"string","enum":["hearth","frostbank","cedar"]}),
            Text("first_tick") => {
                json!({"type":"string","pattern":"^(0|[1-9][0-9]{0,19})$","default":"0","description":"Unsigned 64-bit decimal first input tick. The final boundary must fit."})
            }
            Text(_) => json!({"type":"string"}),
            Coordinate(_) => scenario::room3::coordinate(),
            Number(_, min, max) => json!({"type":"integer","minimum":min,"maximum":max}),
            Original => json!({"type":"boolean","default":false}),
            Document(name @ ("scenario" | "pair")) => {
                let raw = if name == "scenario" {
                    SCHEMA
                } else {
                    compare::SCHEMA
                };
                let mut schema: Value = serde_json::from_str(raw).unwrap();
                // Local JSON pointers resolve against the tool schema root.
                root["$defs"] = schema.as_object_mut().unwrap().remove("$defs").unwrap();
                schema.as_object_mut().unwrap().remove("$schema");
                schema
            }
            Document(name @ ("script" | "capture")) => {
                let mut schema = if name == "script" {
                    scenario::session::schema()
                } else {
                    scenario::audit::schema()
                };
                root["$defs"] = schema.as_object_mut().unwrap().remove("$defs").unwrap();
                schema
            }
            Document("crossing") => scenario::crossing::schema(),
            Document("crossing_brief") => scenario::crossing::brief_schema(),
            Document("crossing_save") => scenario::crossing::save_schema(),
            Document("crossing_take") => scenario::crossing::take_schema(),
            Document("crossing_extension") => scenario::crossing::extension_schema(),
            Document("crossing_edit") => scenario::crossing::retake_schema(),
            Document("crossing_handoff") => scenario::crossing::handoff_schema(),
            Document("crossings") => {
                root["$defs"] = json!({"crossing":scenario::crossing::schema()});
                json!({"type":"object","additionalProperties":false,"required":["expected","observed"],
                 "properties":{"expected":{"$ref":"#/$defs/crossing"},"observed":{"$ref":"#/$defs/crossing"}}})
            }
            Document("campaign_outline") => taktvale_action::frontier::campaign::outline::schema(),
            Document("campaign_project") => scenario::frontier::campaign::schema(),
            Document("expedition") => scenario::frontier::save_schema(),
            Document("placement") => scenario::frontier::world::placement_schema(),
            Document("world_save") => scenario::frontier::world::world_save_schema(),
            Document("mission") => scenario::frontier::schema(),
            Document("expedition_brief") => scenario::frontier::brief_schema(),
            Document("missions") => {
                root["$defs"] = json!({"mission":scenario::frontier::schema()});
                json!({"type":"object","additionalProperties":false,"required":["expected","observed"],
                 "properties":{"expected":{"$ref":"#/$defs/mission"},"observed":{"$ref":"#/$defs/mission"}}})
            }
            Document("request") => scenario::project::request_schema(root, true),
            Document("inspect_request") => scenario::project::request_schema(root, false),
            Document("store_request") => scenario::project::store_schema(root),
            Document("world") => scenario::wilds::schema(),
            Document("query") => scenario::wilds::query_schema(),
            Document("camp_brief") => scenario::camp::brief_schema(),
            Document("plan") => scenario::camp::schema(),
            Document("encounter") => scenario::hunt::schema(),
            Document("scene") => scenario::room3::schema(),
            Document("scenes") => {
                root["$defs"] = json!({"scene":scenario::room3::schema()});
                json!({"type":"object","additionalProperties":false,"required":["expected","observed"],
                 "properties":{"expected":{"$ref":"#/$defs/scene"},"observed":{"$ref":"#/$defs/scene"}}})
            }
            Document(_) => json!({"type":"object"}),
        }
    }
}

pub struct Command {
    path: &'static str,
    description: &'static str,
    fields: &'static [Field],
    optional: &'static [&'static str],
}

const fn command(
    path: &'static str,
    description: &'static str,
    fields: &'static [Field],
    optional: &'static [&'static str],
) -> Command {
    Command {
        path,
        description,
        fields,
        optional,
    }
}

const COMMANDS: &[Command] = &[
    command("sample", "Get the scripted Crossfire scenario.", &[], &[]),
    command(
        "schema",
        "Discover action API schemas, examples, capabilities and limits.",
        &[],
        &[],
    ),
    command(
        "run",
        "Simulate a scenario. Omit scenario for scripted Crossfire.",
        &[Document("scenario")],
        &["scenario"],
    ),
    command(
        "inspect",
        "Inspect one zero-based tick. Omit scenario for Crossfire.",
        &[
            Number("tick", 0, scenario::MAX_TICKS - 1),
            Document("scenario"),
        ],
        &["scenario"],
    ),
    command(
        "checkpoint",
        "Return a portable save at a tick boundary before the next input. Omit scenario for Crossfire.",
        &[Number("tick", 0, scenario::MAX_TICKS), Document("scenario")],
        &["scenario"],
    ),
    command(
        "resume",
        "Validate a full checkpoint response and continue its run, returning the complete trace.",
        &[Document("save")],
        &[],
    ),
    command(
        "session",
        "Replay a bounded delivery schedule against the multiplayer authority. Omit script for the two-player example.",
        &[Document("script")],
        &["script"],
    ),
    command(
        "audit",
        "Find the first wrong confirmed effect in one client's completed session lab capture.",
        &[Document("capture")],
        &[],
    ),
    command(
        "crossing schema",
        "Read the four-seat recording format and navigation budgets.",
        &[],
        &[],
    ),
    command(
        "crossing sample",
        "Get the editable Timber Crossing plan. Choose hearth or frostbank for campfires, or cedar to carry timber before building.",
        &[Text("variant")],
        &["variant"],
    ),
    command(
        "crossing brief",
        "Get a Cedar Run brief with stages and assigned tasks for the crossing composer.",
        &[],
        &[],
    ),
    command(
        "crossing compose",
        "Compile tasks to a new crossing and audit the result. Check composition.problem and the returned audit before reusing the plan.",
        &[Document("crossing_brief")],
        &[],
    ),
    command(
        "crossing run",
        "Check felling, construction, creature arrival and optional survival goals. Omit crossing for Timber Crossing.",
        &[Document("crossing")],
        &["crossing"],
    ),
    command(
        "crossing audit",
        "Replay a guide and locate unmet goals, repeated actions, path issues and first exposure per seat. Omit crossing for the sample.",
        &[Document("crossing")],
        &["crossing"],
    ),
    command(
        "crossing audit take",
        "Verify and diagnose exactly the recorded prefix. The remaining guide is never played.",
        &[Document("crossing_take")],
        &[],
    ),
    command(
        "crossing survey",
        "Inspect positions, geometric reach, first losses and actual tracks through a boundary. Omit crossing for the sample.",
        &[
            Number("tick", 0, taktvale_action::crossing::MAX_TICKS),
            Document("crossing"),
        ],
        &["crossing"],
    ),
    command(
        "crossing survey take",
        "Survey a verified take through a recorded boundary. Return tracks and reach without playing the guide.",
        &[
            Number("tick", 0, taktvale_action::crossing::MAX_TICKS),
            Document("crossing_take"),
        ],
        &[],
    ),
    command(
        "crossing inspect",
        "Inspect a zero-based turn including claims, contacts and path decisions.",
        &[
            Number("tick", 0, taktvale_action::crossing::MAX_TICKS - 1),
            Document("crossing"),
        ],
        &["crossing"],
    ),
    command(
        "crossing checkpoint",
        "Capture the boundary before a turn as an inline save. The end boundary is valid.",
        &[
            Number("tick", 0, taktvale_action::crossing::MAX_TICKS),
            Document("crossing"),
        ],
        &["crossing"],
    ),
    command(
        "crossing resume",
        "Verify the inline save against its plan and finish the crossing.",
        &[Document("crossing_save")],
        &[],
    ),
    command(
        "crossing record",
        "Record all four seats up to a boundary. Omit crossing for the sample. Use zero to start empty.",
        &[
            Number("tick", 0, taktvale_action::crossing::MAX_TICKS),
            Document("crossing"),
        ],
        &["crossing"],
    ),
    command(
        "crossing extend",
        "Append up to 128 four-seat steps to a verified take. Use null to follow a seat's guide, wait to hold.",
        &[Document("crossing_extension")],
        &[],
    ),
    command(
        "crossing playback",
        "Verify a take. Inspect a boundary and the next recorded turn, if any.",
        &[
            Number("tick", 0, taktvale_action::crossing::MAX_TICKS),
            Document("crossing_take"),
        ],
        &[],
    ),
    command(
        "crossing retake",
        "Apply recorded inputs to an edited crossing. Return a new take and the first changed outcome.",
        &[Document("crossing_edit")],
        &[],
    ),
    command(
        "crossing handoff",
        "Locate cell transfers and compare all five owners and bundles before and after one input. Omit crossing_handoff for Cedar Run. At tick 0 check index.first_loaded.",
        &[
            Number("tick", 0, taktvale_action::crossing::MAX_TICKS - 1),
            Document("crossing_handoff"),
        ],
        &["crossing_handoff"],
    ),
    command(
        "crossing compare",
        "Compare two plans and find the first changed crossing turn.",
        &[Document("crossings")],
        &[],
    ),
    command(
        "frontier schema",
        "Read survival rules, inputs and route limits.",
        &[],
        &[],
    ),
    command(
        "frontier campaign outline",
        "Get branching campaigns, custom valleys and named attacks, the outline schema and the available presets.",
        &[],
        &[],
    ),
    command(
        "frontier campaign compose",
        "Test a campaign outline on every path. Set detail to project to include the complete editable project when all paths succeed.",
        &[Document("campaign_outline"), Text("detail")],
        &["detail"],
    ),
    command(
        "frontier campaign sample",
        "Get the branching Beacon Road project with editable chapter costs, placements and mission templates.",
        &[],
        &[],
    ),
    command(
        "frontier campaign schema",
        "Discover campaign project structure, limits and mission fields.",
        &[],
        &[],
    ),
    command(
        "frontier campaign check",
        "Check supplies and outcomes on all reachable paths. Give a comma-separated route to replay those chapters and return the final world save.",
        &[Document("campaign_project"), Text("route")],
        &["route"],
    ),
    command(
        "frontier sample",
        "Get the editable Emberford expedition.",
        &[],
        &[],
    ),
    command(
        "frontier brief",
        "Get a mission and editable four-seat controls relative to the encounter and return.",
        &[],
        &[],
    ),
    command(
        "frontier compose",
        "Resolve stage-relative cues by playing the expedition. Use save.mission as the new guide. A compiled guide may still lose.",
        &[Document("expedition_brief")],
        &[],
    ),
    command(
        "frontier run",
        "Play a survival expedition and check extraction. Omit mission for Emberford.",
        &[Document("mission")],
        &["mission"],
    ),
    command(
        "frontier inspect",
        "Inspect actions and events at a zero-based expedition tick.",
        &[
            Number("tick", 0, taktvale_action::frontier::MAX_TICKS - 1),
            Document("mission"),
        ],
        &["mission"],
    ),
    command(
        "frontier checkpoint",
        "Record an expedition prefix at a boundary before the next command.",
        &[
            Number("tick", 0, taktvale_action::frontier::MAX_TICKS),
            Document("mission"),
        ],
        &["mission"],
    ),
    command(
        "frontier explain",
        "Explain hit windows, damage and dodge attempts at a recorded expedition boundary.",
        &[
            Number("boundary", 1, taktvale_action::frontier::MAX_TICKS),
            Document("expedition"),
        ],
        &[],
    ),
    command(
        "frontier evade",
        "Try a dodge at each possible input for a recorded hit. Return the fewest verified button changes among these trials and a replay prefix through that attack for slot 0 to 3.",
        &[
            Number("boundary", 1, taktvale_action::frontier::MAX_TICKS),
            Number("slot", 0, 3),
            Document("expedition"),
        ],
        &[],
    ),
    command(
        "frontier profile",
        "Explain a recorded combat boundary with up to 17 measured inspection steps.",
        &[
            Number("boundary", 1, taktvale_action::frontier::MAX_TICKS),
            Document("expedition"),
        ],
        &[],
    ),
    command(
        "frontier resume",
        "Verify a complete expedition prefix and finish with scripted controls.",
        &[Document("expedition")],
        &[],
    ),
    command(
        "frontier world schema",
        "Discover anchored expedition placement and world checkpoint formats.",
        &[],
        &[],
    ),
    command(
        "frontier world checkpoint",
        "Anchor a verified expedition and record its clock spans. Omit placement for the sample.",
        &[Document("placement")],
        &["placement"],
    ),
    command(
        "frontier world handoff",
        "Verify regional ownership and a transfer receipt at a recorded boundary. Defaults to the end.",
        &[
            Document("world_save"),
            Number("boundary", 0, taktvale_action::frontier::MAX_TICKS),
        ],
        &["boundary"],
    ),
    command(
        "frontier world resume",
        "Verify a world save and advance to a local expedition boundary or finish the route.",
        &[
            Document("world_save"),
            Number("boundary", 0, taktvale_action::frontier::MAX_TICKS),
        ],
        &["boundary"],
    ),
    command(
        "frontier compare",
        "Locate first changed controls, events and state in two expeditions.",
        &[Document("missions")],
        &[],
    ),
    command(
        "wilds schema",
        "Discover wildlife, region query and reply limits.",
        &[],
        &[],
    ),
    command(
        "wilds sample",
        "Get a Ridgewater replay and a first active region request.",
        &[],
        &[],
    ),
    command(
        "wilds run",
        "Simulate nearby wildlife and verify the final world. Omit world for Ridgewater.",
        &[Document("world")],
        &["world"],
    ),
    command(
        "wilds query",
        "Read a single active region or changes from its prior revision.",
        &[Document("query")],
        &[],
    ),
    command(
        "camp schema",
        "Discover settlement operations, cell scale, stock order and retry limits.",
        &[],
        &[],
    ),
    command(
        "camp sample",
        "Read the editable four-chunk settlement and its operation sequence.",
        &[],
        &[],
    ),
    command(
        "camp brief",
        "Get a four-builder settlement brief and step schema. Omit map to use the crossing settlement.",
        &[],
        &[],
    ),
    command(
        "camp compose",
        "Make an ordinary replayable settlement plan from building goals. Inspect input spans or the first blocked step.",
        &[Document("camp_brief")],
        &[],
    ),
    command(
        "camp run",
        "Check material balances, replay all operations and inspect the final settlement.",
        &[Document("plan")],
        &["plan"],
    ),
    command(
        "camp inspect",
        "Inspect state, receipts and chunk activation around one zero-based input.",
        &[
            Number("index", 0, taktvale_action::camp::MAX_ACTIONS as u32 - 1),
            Document("plan"),
        ],
        &["plan"],
    ),
    command(
        "hunt schema",
        "Discover encounter bounds, attack paths and timing fields.",
        &[],
        &[],
    ),
    command(
        "hunt sample",
        "Read the editable Bellback encounter for four players.",
        &[],
        &[],
    ),
    command(
        "hunt run",
        "Replay a cooperative encounter. Omit encounter to fight Bellback.",
        &[Document("encounter")],
        &["encounter"],
    ),
    command(
        "hunt inspect",
        "Explain hits and misses at a zero-based tick, including attack samples and zones.",
        &[
            Number("tick", 0, taktvale_action::hunt::MAX_TICKS - 1),
            Document("encounter"),
        ],
        &["encounter"],
    ),
    command(
        "hunt profile",
        "Compare instrumented and ordinary traces. Return timing percentiles and up to 16 slowest ticks.",
        &[Document("encounter")],
        &["encounter"],
    ),
    command(
        "room3 schema",
        "Discover 3D scene fields, route limits and units.",
        &[],
        &[],
    ),
    command(
        "room3 sample",
        "Read the editable Lantern Tor 3D scene and route.",
        &[],
        &[],
    ),
    command(
        "room3 place",
        "Place a 3D room at an absolute spawn in 1/4096 m units. Check the full route and return the scene, clock and outcome.",
        &[
            Coordinate("x"),
            Coordinate("y"),
            Coordinate("z"),
            Text("first_tick"),
            Document("scene"),
        ],
        &["first_tick", "scene"],
    ),
    command(
        "room3 run",
        "Replay a 3D route and check that every beacon lights. Omit scene for Lantern Tor.",
        &[Document("scene")],
        &["scene"],
    ),
    command(
        "room3 inspect",
        "Inspect capsule motion, blocking geometry and events at a zero-based tick.",
        &[
            Number("tick", 0, taktvale_action::room3::MAX_TICKS as u32 - 1),
            Document("scene"),
        ],
        &["scene"],
    ),
    command(
        "room3 compare",
        "Compare layouts and locate the first different input, state and events in two 3D replays.",
        &[Document("scenes")],
        &[],
    ),
    command(
        "compare",
        "Compare two complete run results in pair.expected and pair.observed.",
        &[Document("pair")],
        &[],
    ),
    command(
        "reduce",
        "Shrink a failing scenario and return a report for review.",
        &[
            Number("limit", 1, scenario::reduce::MAX_ATTEMPTS),
            Document("scenario"),
        ],
        &["limit"],
    ),
    command(
        "save",
        "Save the full reduce report under its reviewed ID. Requires host approval.",
        &[Text("id"), Document("report")],
        &[],
    ),
    command(
        "replay",
        "Recheck a saved failure by ID. Set original to replay the full case.",
        &[Text("id"), Original],
        &["original"],
    ),
    command(
        "windup show",
        "Get the active enemy timing, version, revision and scenario.",
        &[],
        &[],
    ),
    command(
        "windup preview",
        "Preview an enemy timing change without publishing it.",
        &[
            Text("actor"),
            Number("ticks", 1, taktvale_action::MAX_WINDUP as u32),
        ],
        &[],
    ),
    command(
        "windup undo",
        "Preview undo of the given active edit revision.",
        &[Text("actor"), Text("revision")],
        &[],
    ),
    command(
        "windup apply",
        "Publish a full edit or undo preview by its reviewed ID. Requires host approval.",
        &[Text("id"), Document("preview")],
        &[],
    ),
    command(
        "windup run",
        "Run the active or a retained scenario version.",
        &[Text("version")],
        &["version"],
    ),
    command(
        "playtest",
        "Find a joint schedule. Omit scenario to search Crossfire from scratch.",
        &[
            Number("limit", 1, playtest::MAX_STEPS),
            Document("scenario"),
        ],
        &["limit", "scenario"],
    ),
];

const PROJECTS: &[Command] = &[
    command(
        "project check",
        "Replay a sample, brief, Emberford mission, save or world_save, or Alder Reach plan. Compare optional expected against observed. Inline data only. No writes.",
        &[Document("request")],
        &[],
    ),
    command(
        "project inspect",
        "Inspect a boundary after N inputs, including zero. Compare optional expected through that boundary. Alder Reach accepts up to 2048 inputs. No files or writes.",
        &[
            Number("boundary", 0, scenario::project::MAX_BOUNDARY),
            Document("inspect_request"),
        ],
        &[],
    ),
    command(
        "project source",
        "Get an editable Emberford mission or Alder Reach Hearthstead brief as a ready-to-check request. Keep observed as the baseline before editing a copy.",
        &[Text("game")],
        &[],
    ),
    command(
        "project schema",
        "Get per-game limits, check schema, comparison fields and exit codes. Omit expect for inspect. Use taktvale_page for large results.",
        &[],
        &[],
    ),
];

const STORE: &[Command] = &[
    command(
        "project recover",
        "Verify the selected prefix of the host's store. Compare [from, through) and preview an exact write. Never publishes or retries.",
        &[Document("store_request")],
        &[],
    ),
    command(
        "project write",
        "Publish the approved suffix to the host's store once. Requires --allow-project-write ID. Recover after interrupted or uncertain publication.",
        &[Document("store_request")],
        &[],
    ),
];

pub fn help() -> Value {
    let mut commands = COMMANDS
        .iter()
        .chain(PROJECTS)
        .chain(STORE)
        .map(|c| (c.path.to_owned(), json!(c.description)))
        .collect::<Map<_, _>>();
    commands.insert("project store-schema".into(),json!("Get the recovery and write contract. The host selects the directory and approves each exact write ID."));
    json!({
        "usage": "taktvale [--read-only] COMMAND [ARGS...]",
        "quickstart": "docs/game-editing.md",
        "paths_relative_to": "repository root",
        "commands":commands,
        "operations": operations(),
        "games": {
            "frontier": {
                "title": "Emberford", "project": "emberford",
                "source": "mission", "file": "action/examples/emberford.json",
                "sample_matches_file":true,"get":"taktvale --read-only project source emberford"
            },
            "camp": {
                "title": "Alder Reach", "project": "alder-reach",
                "source": "brief", "file": "action/examples/hearthstead.json",
                "sample_matches_file":false,"get":"taktvale --read-only project source alder-reach"
            },
            "crossing": {"title": "Timber Crossing"},
            "hunt": {"title": "Bellback"},
            "room3": {"title": "Lantern Tor"},
            "wilds": {"title": "Ridgewater"},
            "sample": {"title": "Crossfire"}
        },
        "project": {
            "schema": "taktvale --read-only project schema",
            "check": "taktvale --read-only project check",
            "inspect": "taktvale --read-only project inspect N",
            "store_schema":"taktvale --read-only project store-schema",
            "recover":"taktvale --read-only project recover DIR",
            "write":"taktvale project write DIR ID",
            "write_requires":"host_approval",
            "input": "Send one JSON request on stdin. N counts applied inputs, starting at zero.",
            "example": {"version": 1, "game": "emberford", "observed": {"sample": true}},
            "mcp": "taktvale mcp --projects"
        }
    })
}

pub fn operations() -> Vec<&'static str> {
    let mut names: Vec<_> = COMMANDS
        .iter()
        .map(|c| c.path.split(' ').next().unwrap())
        .collect();
    names.dedup();
    names.push("project");
    names
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Catalog {
    Standard,
    Projects,
    Store,
}

impl Catalog {
    fn commands(self) -> &'static [Command] {
        match self {
            Self::Standard => COMMANDS,
            Self::Projects => PROJECTS,
            Self::Store => STORE,
        }
    }

    pub fn find(self, name: &str) -> Option<&'static Command> {
        self.commands().iter().find(|c| c.name() == name)
    }

    pub fn tools(self) -> Vec<Value> {
        self.commands().iter().map(Command::tool).collect()
    }
}

// Each tool is a separate JSON Schema document. A mission can also
// appear under an existing local definition, for example in a comparison.
pub(crate) fn share_weapons(schema: &mut Value) {
    fn visit(node: &mut Value, definition: &mut Option<Value>) {
        if let Some(pair) = node.pointer_mut("/properties/weapons/properties")
            && let Some(light) = pair.get("light")
            && light.is_object()
            && pair.get("heavy") == Some(light)
            && definition.as_ref().is_none_or(|prior| prior == light)
        {
            definition.get_or_insert_with(|| light.clone());
            for name in ["light", "heavy"] {
                pair[name] = json!({"$ref":"#/$defs/weapon"});
            }
        }
        if let Value::Object(fields) = node {
            for child in fields.values_mut() {
                visit(child, definition);
            }
        } else if let Value::Array(items) = node {
            for child in items {
                visit(child, definition);
            }
        }
    }
    if schema.pointer("/$defs/weapon").is_none() {
        let mut definition = None;
        visit(schema, &mut definition);
        if let Some(weapon) = definition {
            schema["$defs"]["weapon"] = weapon;
        }
    }
}

impl Command {
    fn name(&self) -> String {
        format!("taktvale_{}", self.path.replace(' ', "_"))
    }

    fn tool(&self) -> Value {
        let mut schema =
            json!({"type":"object","properties":{},"required":[],"additionalProperties":false});
        for &field in self.fields {
            let name = field.name();
            let property = field.schema(&mut schema);
            schema["properties"][name] = property;
            if !self.optional.contains(&name) {
                schema["required"].as_array_mut().unwrap().push(json!(name));
            }
        }
        if self.path == "project inspect" {
            schema["if"] =
                json!({"properties":{"request":{"properties":{"game":{"const":"alder-reach"}}}}});
            schema["then"] =
                json!({"properties":{"boundary":{"maximum":taktvale_action::camp::MAX_ACTIONS}}});
        }
        share_weapons(&mut schema);
        json!({"name":self.name(),"description":self.description,"inputSchema":schema,
            "annotations":{"readOnlyHint":!matches!(self.path,"save"|"windup apply"|"project write"),"openWorldHint":false}})
    }

    pub fn call(
        &self,
        mut arguments: Map<String, Value>,
        access: &Access,
    ) -> Result<(u8, Value), Fault> {
        let mut args: Vec<_> = self.path.split(' ').map(String::from).collect();
        let mut input = Vec::new();
        for &field in self.fields {
            let name = field.name();
            let Some(value) = arguments.remove(name) else {
                if !self.optional.contains(&name) {
                    return Err(Fault::at("missing_argument", name));
                }
                if matches!(
                    name,
                    "scenario"
                        | "script"
                        | "scene"
                        | "encounter"
                        | "plan"
                        | "world"
                        | "mission"
                        | "placement"
                        | "crossing_handoff"
                        | "crossing"
                ) {
                    args.push("--sample".into());
                }
                continue;
            };
            match (field, value) {
                (Text("first_tick"), Value::String(s)) => {
                    scenario::room3::first_tick(&s)?;
                    args.push(s);
                }
                (Text(_), Value::String(s)) => args.push(s),
                (Coordinate(_), Value::Number(n)) if n.is_i64() => args.push(n.to_string()),
                (Number(..), Value::Number(n)) if n.is_u64() => args.push(n.to_string()),
                (Original, Value::Bool(true)) => args.push("--original".into()),
                (Original, Value::Bool(false)) => (),
                (Document(_), doc) => input = serde_json::to_vec(&doc).unwrap(),
                _ => return Err(Fault::at("invalid_argument", name)),
            }
        }
        if !arguments.is_empty() {
            return Err(Fault::new("unknown_argument"));
        }
        execute(args, &input[..], access)
    }
}
