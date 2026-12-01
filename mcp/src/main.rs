use compositor_mcp::{editor_call, tools, LIMIT};
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};
fn rpc(v: Value) -> Option<Value> {
    let id = v.get("id")?.clone();
    let error = |code: i32, message: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    if v["jsonrpc"] != "2.0" {
        return Some(error(-32600, "Invalid JSON-RPC request"));
    }
    let p = &v["params"];
    let result = match v["method"].as_str() {
        Some("initialize") => {
            let supported = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
            let version = p["protocolVersion"]
                .as_str()
                .filter(|v| supported.contains(v))
                .unwrap_or(supported[0]);
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"compositor","version":env!("CARGO_PKG_VERSION")}})
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools":tools()}),
        Some("tools/call") => match editor_call(
            p["name"].as_str().unwrap_or(""),
            p.get("arguments").unwrap_or(&json!({})),
        ) {
            Ok(data) => data,
            Err(message) => json!({"isError":true,"content":[{"type":"text","text":message}]}),
        },
        _ => return Some(error(-32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
fn main() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        if (&mut input)
            .take(LIMIT as u64 + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            break;
        }
        if line.len() > LIMIT {
            return Err(io::Error::other("Request exceeds 256 KiB"));
        }
        let response = match serde_json::from_slice(&line) {
            Ok(v) => rpc(v),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(v) = response {
            serde_json::to_writer(&mut output, &v)?;
            writeln!(output)?;
            output.flush()?;
        }
    }
    Ok(())
}
