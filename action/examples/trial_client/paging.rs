//! Listing tools and fetching the fragments of one result use different protocols.
#[path = "../../src/mcp/limits.rs"]
mod limits;
#[path = "../../src/mcp/message.rs"]
mod message;

pub use limits::MAX_FRAME;
use limits::{MAX_DOCUMENT, PAGE_BYTES};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{BufRead, Read},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAX_CATALOG_PAGES: usize = 32;

pub fn decode(bytes: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice::<message::Unique>(bytes)?.0)
}

pub fn read(reader: &mut impl BufRead, id: u32) -> Result<Value> {
    let mut line = Vec::new();
    reader
        .take(MAX_FRAME as u64 + 1)
        .read_until(b'\n', &mut line)?;
    if line.len() > MAX_FRAME || !line.ends_with(b"\n") {
        return Err("Oversized or truncated response".into());
    }
    let mut reply = decode(&line)?;
    if reply["jsonrpc"] != "2.0" || reply["id"] != id {
        return Err("Unexpected JSON-RPC response".into());
    }
    if let Some(error) = reply.get("error") {
        if reply.get("result").is_none()
            && let (Some(code), Some(message)) = (error["code"].as_i64(), error["message"].as_str())
        {
            let message: String = message.chars().take(256).collect();
            return Err(format!("JSON-RPC {code} {message:?}").into());
        }
        return Err("Malformed JSON-RPC error".into());
    }
    if !reply["result"].is_object() {
        return Err("Missing JSON-RPC result".into());
    }
    Ok(reply["result"].take())
}

pub fn discover(mut list: impl FnMut(Value) -> Result<Value>) -> Result<Value> {
    let mut tools = Vec::new();
    let mut names = BTreeSet::new();
    let mut cursors = BTreeSet::new();
    let mut remaining = MAX_FRAME;
    let mut params = json!({});
    for _ in 0..MAX_CATALOG_PAGES {
        let mut page = list(params)?;
        remaining = remaining
            .checked_sub(serde_json::to_vec(&page)?.len())
            .ok_or("Catalog too large")?;
        let batch = page
            .get_mut("tools")
            .and_then(Value::as_array_mut)
            .ok_or("Missing tools")?;
        for tool in batch.drain(..) {
            let name = tool["name"].as_str().ok_or("Missing tool name")?;
            if name.is_empty() || !names.insert(name.to_owned()) {
                return Err("Empty or duplicate tool name".into());
            }
            if tool["inputSchema"]["type"] != "object" {
                return Err("Missing tool schema".into());
            }
            tools.push(tool);
        }
        let Some(next) = page.get("nextCursor") else {
            return Ok(json!({"tools":tools}));
        };
        let cursor = next.as_str().ok_or("Invalid discovery cursor")?;
        if cursor.len() > 1024 || !cursors.insert(cursor.to_owned()) {
            return Err("Oversized or repeated discovery cursor".into());
        }
        params = json!({"cursor":cursor});
    }
    Err("Too many catalog pages".into())
}

pub fn assemble(mut result: Value, mut fetch: impl FnMut(Value) -> Result<Value>) -> Result<Value> {
    let mut text = String::new();
    let status = result["status"]
        .as_str()
        .ok_or("Missing status")?
        .to_owned();
    if result["api"] != 1 {
        return Err("Unexpected API version".into());
    }
    if result.get("page").is_none() {
        return Ok(result);
    }
    let revision = result["page"]["revision"]
        .as_str()
        .ok_or("Missing revision")?
        .to_owned();
    let total = result["page"]["total_bytes"]
        .as_u64()
        .filter(|n| *n <= MAX_DOCUMENT as u64)
        .ok_or("Invalid document size")?;
    for _ in 0..=MAX_DOCUMENT / PAGE_BYTES {
        let page = &result["page"];
        let bytes = page["json"].as_str().ok_or("Missing fragment")?;
        if result["api"] != 1
            || result["status"] != status
            || page["revision"] != revision
            || page["total_bytes"] != total
            || page["offset"] != text.len()
            || bytes.is_empty()
            || bytes.len() > PAGE_BYTES
            || text.len() + bytes.len() > total as usize
        {
            return Err("Inconsistent result page".into());
        }
        text.push_str(bytes);
        if page["truncated"] == false {
            if page.get("next_offset") != Some(&Value::Null)
                || text.len() as u64 != total
                || format!("{:x}", Sha256::digest(text.as_bytes())) != revision
            {
                return Err("Incomplete or corrupt result".into());
            }
            let data = decode(text.as_bytes())?;
            if data["api"] != 1 || data["status"] != status {
                return Err("Unexpected assembled result".into());
            }
            return Ok(data);
        }
        if page["truncated"] != true
            || page["next_offset"] != text.len()
            || text.len() as u64 >= total
        {
            return Err("Invalid result offset".into());
        }
        result = fetch(json!({"revision":revision,"offset":text.len()}))?;
    }
    Err("Too many result pages".into())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
