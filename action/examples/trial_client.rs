//! Single-call stdio client for local agent trials. Run beside a trusted action binary.
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let name = args.next().ok_or("Expected tools/list or a tool name")?;
    let server = env::current_exe()?.with_file_name(format!("taktvale{}", env::consts::EXE_SUFFIX));
    let params = if name == "tools/list" {
        json!({})
    } else {
        let mut bytes = Vec::new();
        io::stdin().take(1_048_577).read_to_end(&mut bytes)?;
        if bytes.len() > 1_048_576 {
            return Err("Argument document too large".into());
        }
        let arguments: Value = serde_json::from_slice(&bytes)?;
        json!({"name":name,"arguments":arguments})
    };
    let mut child = Command::new(server)
        .arg("mcp")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let read = |reader: &mut BufReader<_>, id: u32| -> Result<Value, Box<dyn std::error::Error>> {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let mut reply: Value = serde_json::from_str(&line)?;
        if reply["jsonrpc"] != "2.0" || reply["id"] != id || !reply["result"].is_object() {
            return Err(format!("Unexpected response: {reply}").into());
        }
        Ok(reply["result"].take())
    };
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"trial-client","version":"1"}
    }});
    writeln!(input, "{init}")?;
    if read(&mut reader, 1)?["protocolVersion"] != "2025-11-25" {
        return Err("Unexpected protocol".into());
    }
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )?;
    let method = if name == "tools/list" {
        "tools/list"
    } else {
        "tools/call"
    };
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","id":2,"method":method,"params":params})
    )?;
    drop(input);
    let response = read(&mut reader, 2)?;
    if !child.wait()?.success() {
        return Err("Server failed".into());
    }
    let data = if method == "tools/list" {
        &response
    } else {
        &response["structuredContent"]
    };
    if !data.is_object() || data.get("page").is_some() {
        return Err("Expected one complete result".into());
    }
    println!("{data}");
    Ok(())
}
