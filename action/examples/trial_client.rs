//! Single-call stdio client for local agent trials. Run beside a trusted action binary.
#[path = "trial_client/paging.rs"]
mod paging;

use paging::{MAX_FRAME, Result, read};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Command, ExitCode, Stdio},
};

fn session(
    name: &str,
    arguments: Value,
    mut input: impl Write,
    mut reader: impl BufRead,
) -> Result<Value> {
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"trial-client","version":"1"}
    }});
    writeln!(input, "{init}")?;
    input.flush()?;
    if read(&mut reader, 1)?["protocolVersion"] != "2025-11-25" {
        return Err("Unexpected protocol".into());
    }
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )?;
    let mut id = 1;
    let mut request = |method: &str, params: Value| -> Result<Value> {
        id += 1;
        let frame = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string();
        if frame.len() >= MAX_FRAME {
            return Err("Request exceeds the server frame limit".into());
        }
        writeln!(input, "{frame}")?;
        input.flush()?;
        read(&mut reader, id)
    };
    if name == "tools/list" {
        return paging::discover(|params| request("tools/list", params));
    }
    let mut call = |tool: &str, arguments: Value| -> Result<Value> {
        let mut result = request("tools/call", json!({"name":tool,"arguments":arguments}))?;
        let data = result["structuredContent"].take();
        if data["api"] != 1 || result["isError"] != (data["status"] != "ok") {
            return Err("Inconsistent tool result".into());
        }
        Ok(data)
    };
    paging::assemble(call(name, arguments)?, |args| call("taktvale_page", args))
}

fn exit_code(status: &Value) -> Result<ExitCode> {
    Ok(ExitCode::from(match status.as_str() {
        Some("ok") => 0,
        Some("error") => 1,
        Some("invalid") => 2,
        Some("failed") => 3,
        Some("refused") => 4,
        Some("incomplete") => 5,
        _ => return Err("Unknown tool status".into()),
    }))
}

fn main() -> Result<ExitCode> {
    let mut args = env::args().skip(1);
    let name = args.next().ok_or("Expected tools/list or a tool name")?;
    let server = env::current_exe()?.with_file_name(format!("taktvale{}", env::consts::EXE_SUFFIX));
    let arguments = if name == "tools/list" {
        Value::Null
    } else {
        let mut bytes = Vec::new();
        io::stdin()
            .take(MAX_FRAME as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_FRAME {
            return Err("Argument document too large".into());
        }
        paging::decode(&bytes)?
    };
    let mut child = Command::new(server)
        .arg("mcp")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = session(
        &name,
        arguments,
        child.stdin.take().unwrap(),
        BufReader::new(child.stdout.take().unwrap()),
    );
    if !child.wait()?.success() {
        return Err("Server failed".into());
    }
    let result = result?;
    let exit = if name == "tools/list" {
        ExitCode::SUCCESS
    } else {
        exit_code(&result["status"])?
    };
    println!("{result}");
    Ok(exit)
}

#[test]
fn tool_results_follow_cli_exit_codes() {
    for (code, status) in ["ok", "error", "invalid", "failed", "refused", "incomplete"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            exit_code(&json!(status)).unwrap(),
            ExitCode::from(code as u8)
        );
    }
    assert!(exit_code(&json!("unexpected")).is_err());
}
