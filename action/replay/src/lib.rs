//! Bounded, read-only replay for a statically linked project adapter.
//! Use `evaluate` for an in-process request, or return `run_cli::<Adapter>()`
//! from a dedicated binary. The adapter owns source validation and game rules.
//! No file selection, store recovery, write grants or game dependencies.
#[path = "../../src/check.rs"]
mod check;
#[path = "../../src/mcp/message.rs"]
mod message;
#[path = "../../src/protocol.rs"]
mod protocol;
#[path = "../../src/scenario/project/replay.rs"]
mod replay;

pub use check::{evaluate, main as run_cli};
pub use protocol::{Fault, decode, digest};
pub use replay::{MAX_BYTES, Replay, diagnostic::read as read_source};

#[test]
fn a_copied_state_difference_keeps_the_adapters_float_value() {
    let observed = serde_json::json!(51.248178375505404_f64);
    let mut first = protocol::change(&serde_json::json!(0), &observed, &mut String::new());
    first["kind"] = serde_json::json!("state");
    first["boundary"] = serde_json::json!(0);
    first["input_index"] = serde_json::Value::Null;
    let doc = serde_json::json!({"version":1,"expect":{"first_difference":first}});
    let parsed = replay::request(doc.to_string().as_bytes(), &["expect"]).unwrap();
    assert_eq!(parsed["expect"]["first_difference"], first);
}
