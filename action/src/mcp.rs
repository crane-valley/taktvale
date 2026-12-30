//! Local, sequential MCP over newline-delimited JSON-RPC. No client-selected paths.
mod limits;
use crate::{Access, Fault, artifact, commands::Catalog, message, response};
pub use limits::{MAX_DOCUMENT, MAX_FRAME, PAGE_BYTES};
use serde_json::{Map, Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    process::ExitCode,
};

pub const VERSION: &str = "2025-11-25";

#[derive(Default)]
struct Document(Vec<u8>);

impl Write for Document {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_DOCUMENT - self.0.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Snapshot {
    revision: String,
    status: Value,
    document: String,
}

impl Snapshot {
    fn publish(slot: &mut Option<Self>, data: Value) -> Value {
        let mut document = Document::default();
        if serde_json::to_writer(&mut document, &data).is_err() {
            *slot = None;
            // The command may have published a write before the transport limit was reached.
            return json!({"api":1,"status":"error","error":{"code":"result_limit","max_bytes":MAX_DOCUMENT},
                "command_status":data["status"],"automatic_retry":false});
        }
        if document.0.len() <= PAGE_BYTES {
            return data;
        }
        slot.insert(Self {
            revision: artifact::digest(&document.0),
            status: data["status"].clone(),
            document: String::from_utf8(document.0).expect("serialized JSON"),
        })
        .page(0)
    }

    fn page(&self, offset: usize) -> Value {
        let mut end = (offset + PAGE_BYTES).min(self.document.len());
        while !self.document.is_char_boundary(end) {
            end -= 1;
        }
        let next = (end < self.document.len()).then_some(end);
        json!({"api":1,"status":self.status,"page":{
            "revision":self.revision,"offset":offset,"total_bytes":self.document.len(),
            "next_offset":next,"truncated":next.is_some(),"json":&self.document[offset..end]
        }})
    }
}

enum Phase {
    New,
    Initializing,
    Ready,
}

struct Session {
    phase: Phase,
    catalog: Catalog,
    access: Access,
    snapshot: Option<Snapshot>,
}

type RpcError = (i32, &'static str);
const PARAMS: RpcError = (-32602, "Invalid params");

fn tools(catalog: Catalog, params: &Map<String, Value>) -> Result<Value, RpcError> {
    let mut items = catalog.tools();
    let page = json!({
        "name":"taktvale_page","description":"Fetch the next JSON fragment of the last large result by revision and next_offset. Concatenate page.json in order before parsing.",
        "inputSchema":{"type":"object","properties":{"revision":{"type":"string"},"offset":{"type":"integer","minimum":0}},
            "required":["revision","offset"],"additionalProperties":false},
        "annotations":{"readOnlyHint":true,"openWorldHint":false}
    });
    if catalog == Catalog::Standard {
        items.push(page);
        return if params.is_empty() {
            Ok(json!({"tools":items}))
        } else {
            Err(PARAMS)
        };
    }
    // Bind the continuation to this ordered catalog. Result pages have their own revision.
    items.insert(0, page);
    let cursor = artifact::digest(&serde_json::to_vec(&items).unwrap());
    let rest = items.split_off(2);
    if params.is_empty() {
        Ok(json!({"tools":items,"nextCursor":cursor}))
    } else if params.len() == 1
        && params.get("cursor").and_then(Value::as_str) == Some(cursor.as_str())
    {
        Ok(json!({"tools":rest}))
    } else {
        Err(PARAMS)
    }
}

impl Session {
    fn page(&self, args: &Map<String, Value>) -> Result<Value, Fault> {
        let (Some(revision), Some(offset)) = (
            args.get("revision").and_then(Value::as_str),
            args.get("offset")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok()),
        ) else {
            return Err(Fault::new("invalid_page"));
        };
        if args.len() != 2 {
            return Err(Fault::new("unknown_argument"));
        }
        let snapshot = self
            .snapshot
            .as_ref()
            .filter(|s| s.revision == revision)
            .ok_or_else(|| Fault::new("stale_page"))?;
        if offset >= snapshot.document.len() || !snapshot.document.is_char_boundary(offset) {
            return Err(Fault::new("invalid_page"));
        }
        Ok(snapshot.page(offset))
    }

    fn call(&mut self, mut params: Map<String, Value>) -> Result<Value, RpcError> {
        let Some(Value::String(name)) = params.remove("name") else {
            return Err(PARAMS);
        };
        let args = match params.remove("arguments") {
            None => Map::new(),
            Some(Value::Object(map)) => map,
            _ => return Err(PARAMS),
        };
        if !params.is_empty() {
            return Err(PARAMS);
        }
        let payload = if name == "taktvale_page" {
            self.page(&args)
                .unwrap_or_else(|fault| response(Err(fault)).1)
        } else {
            let command = self.catalog.find(&name).ok_or((-32602, "Unknown tool"))?;
            let (_, data) = response(command.call(args, &self.access));
            Snapshot::publish(&mut self.snapshot, data)
        };
        Ok(
            json!({"content":[{"type":"text","text":payload.to_string()}],
            "structuredContent":payload,"isError":payload["status"]!="ok"}),
        )
    }

    fn request(&mut self, method: &str, mut params: Map<String, Value>) -> Result<Value, RpcError> {
        if params.remove("_meta").is_some_and(|m| !m.is_object()) {
            return Err(PARAMS);
        }
        if method == "ping" {
            return Ok(json!({}));
        }
        if method == "initialize" {
            if !matches!(self.phase, Phase::New) {
                return Err((-32600, "Already initialized"));
            }
            if !params.get("protocolVersion").is_some_and(Value::is_string)
                || !params.get("capabilities").is_some_and(Value::is_object)
                || !params
                    .get("clientInfo")
                    .is_some_and(|info| info["name"].is_string() && info["version"].is_string())
            {
                return Err(PARAMS);
            }
            self.phase = Phase::Initializing;
            return Ok(json!({
                "protocolVersion":VERSION,"capabilities":{"tools":{}},
                "serverInfo":{"name":"taktvale","version":env!("CARGO_PKG_VERSION")},
                "instructions":match self.catalog {
                    Catalog::Standard => "Use taktvale_schema for limits. Read large results with taktvale_page before another large call. Writes require host approval of the exact ID at startup.",
                    Catalog::Projects => "Follow tools/list nextCursor for project tools. Start with taktvale_project_source or taktvale_project_schema. Use inline sources only. Read large results with taktvale_page.",
                    Catalog::Store => "Follow tools/list nextCursor. Recover the host-selected store without writing. One write attempt requires exact host approval at startup. After interruption recover before requesting a new approval. Never retry automatically.",
                }
            }));
        }
        if !matches!(self.phase, Phase::Ready) {
            return Err((-32002, "Not initialized"));
        }
        match method {
            "tools/list" => tools(self.catalog, &params),
            "tools/call" => self.call(params),
            _ => Err((-32601, "Method not found")),
        }
    }

    fn handle(&mut self, mut message: Value) -> Option<Value> {
        let invalid = || Some(error(Value::Null, (-32600, "Invalid request")));
        if message["jsonrpc"] != "2.0" || !message["method"].is_string() {
            return invalid();
        }
        let method = message["method"].as_str().unwrap().to_owned();
        let fields = message.as_object_mut().unwrap();
        if fields
            .keys()
            .any(|key| !matches!(key.as_str(), "jsonrpc" | "id" | "method" | "params"))
        {
            return invalid();
        }
        let params = fields.remove("params").unwrap_or_else(|| json!({}));
        let Some(id) = fields.remove("id") else {
            // Never execute a tool sent as a notification.
            if method == "notifications/initialized"
                && params.is_object()
                && matches!(self.phase, Phase::Initializing)
            {
                self.phase = Phase::Ready;
            }
            return None;
        };
        if !(id.is_i64() || id.is_u64() || id.as_str().is_some_and(|s| s.len() <= 1024)) {
            return invalid();
        }
        let Value::Object(params) = params else {
            return Some(error(id, PARAMS));
        };
        Some(match self.request(&method, params) {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err(fault) => error(id, fault),
        })
    }

    fn run(&mut self, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let n = input
                .by_ref()
                .take(MAX_FRAME as u64 + 1)
                .read_until(b'\n', &mut bytes)?;
            if n == 0 {
                return Ok(());
            }
            let reply = if n > MAX_FRAME {
                if !bytes.ends_with(b"\n") {
                    input.skip_until(b'\n')?;
                }
                Some(error(Value::Null, (-32600, "Frame too large")))
            } else if !bytes.ends_with(b"\n") {
                Some(error(Value::Null, (-32700, "Incomplete frame")))
            } else {
                match serde_json::from_slice(&bytes) {
                    Ok(message::Unique(message)) => self.handle(message),
                    Err(_) => Some(error(Value::Null, (-32700, "Parse error"))),
                }
            };
            if let Some(value) = reply {
                writeln!(output, "{value}")?;
                output.flush()?;
            }
        }
    }
}

#[test]
fn oversized_results_invalidate_the_snapshot_without_inviting_a_retry() {
    let mut slot = None;
    let mut data = json!({"api":1,"status":"ok","result":""});
    let capacity = MAX_DOCUMENT - data.to_string().len();
    data["result"] = json!("x".repeat(capacity));
    let first = Snapshot::publish(&mut slot, data.clone());
    assert_eq!(first["page"]["total_bytes"], MAX_DOCUMENT);
    assert!(slot.is_some());
    data["result"] = json!("x".repeat(capacity + 1));
    let response = Snapshot::publish(&mut slot, data);
    assert_eq!(response["error"]["code"], "result_limit");
    assert_eq!(response["command_status"], "ok");
    assert_eq!(response["automatic_retry"], false);
    assert!(slot.is_none());
}

fn error(id: Value, (code, message): RpcError) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn usage() -> ExitCode {
    eprintln!(
        "Usage: taktvale mcp [--projects | --project-store DIR [--allow-project-write ID] | --allow-save ID | --allow-apply ID]"
    );
    ExitCode::from(2)
}

pub fn serve(args: &[String]) -> ExitCode {
    let (catalog, access) = match args {
        [] => (Catalog::Standard, Access::ReadOnly),
        [flag] if flag == "--projects" => (Catalog::Projects, Access::ReadOnly),
        [flag, root, options @ ..] if flag == "--project-store" && !root.is_empty() => {
            let grant = match options {
                [] => None,
                [allow, id] if allow == "--allow-project-write" && artifact::valid_id(id) => {
                    Some(id.clone())
                }
                _ => return usage(),
            };
            (
                Catalog::Store,
                Access::Store {
                    root: root.clone(),
                    grant: grant.into(),
                },
            )
        }
        [flag, id]
            if artifact::valid_id(id)
                && matches!(flag.as_str(), "--allow-save" | "--allow-apply") =>
        {
            (
                Catalog::Standard,
                Access::Approved {
                    operation: if flag == "--allow-save" {
                        "save"
                    } else {
                        "apply"
                    },
                    id: id.clone(),
                },
            )
        }
        _ => return usage(),
    };
    let mut server = Session {
        phase: Phase::New,
        catalog,
        access,
        snapshot: None,
    };
    match server.run(io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
