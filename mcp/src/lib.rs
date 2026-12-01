//! Transient per-user IPC. A session directory only accepts calls while its editor has enabled control.
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub const LIMIT: usize = 256 * 1024;
pub const RESPONSE_LIMIT: usize = 12 * 1024 * 1024;
pub const TIMEOUT: Duration = Duration::from_secs(30);
pub fn root() -> io::Result<PathBuf> {
    Ok(dirs::data_local_dir()
        .ok_or_else(|| io::Error::other("Local application data unavailable"))?
        .join("Compositor")
        .join("editor-control"))
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn read_json(path: &Path, limit: usize) -> io::Result<Value> {
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    if data.len() > limit {
        return Err(io::Error::other("Message too large"));
    }
    Ok(serde_json::from_slice(&data)?)
}
pub fn publish(path: &Path, value: &Value) -> io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        serde_json::to_writer(&mut file, value)?;
        file.flush()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
pub fn tools() -> Value {
    serde_json::from_str(include_str!("../tools.json")).expect("bundled tool schemas")
}
pub fn validate(v: &Value, s: &Value) -> bool {
    let matches = |kind: &str| match kind {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        "string" => v.is_string(),
        "integer" => v.as_f64().is_some_and(|n| n.fract() == 0.0),
        "number" => v.is_number(),
        _ => false,
    };
    if let Some(ty) = s.get("type") {
        if !ty.as_str().is_some_and(matches)
            && !ty
                .as_array()
                .is_some_and(|ts| ts.iter().filter_map(Value::as_str).any(matches))
        {
            return false;
        }
    }
    if s["enum"].as_array().is_some_and(|es| !es.contains(v)) {
        return false;
    }
    if let Some(obj) = v.as_object() {
        if s["required"].as_array().is_some_and(|ks| {
            ks.iter()
                .any(|k| !obj.contains_key(k.as_str().unwrap_or("")))
        }) {
            return false;
        }
        for (k, x) in obj {
            match s["properties"].get(k) {
                Some(schema) if !validate(x, schema) => return false,
                None if s["additionalProperties"] == false => return false,
                _ => {}
            }
        }
    }
    if let Some(a) = v.as_array() {
        if a.len() < s["minItems"].as_u64().unwrap_or(0) as usize
            || s["maxItems"].as_u64().is_some_and(|n| a.len() > n as usize)
        {
            return false;
        }
        if let Some(items) = s.get("items") {
            if !a.iter().all(|x| validate(x, items)) {
                return false;
            }
        }
    }
    if let Some(n) = v.as_f64() {
        if s["minimum"].as_f64().is_some_and(|m| n < m)
            || s["maximum"].as_f64().is_some_and(|m| n > m)
        {
            return false;
        }
    }
    if let Some(st) = v.as_str() {
        if st.len() < s["minLength"].as_u64().unwrap_or(0) as usize
            || (s["format"] == "uuid" && Uuid::parse_str(st).is_err())
        {
            return false;
        }
    }
    true
}

pub fn editor_call(name: &str, args: &Value) -> Result<Value, String> {
    let schemas = tools();
    let tool = schemas
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == name)
        .ok_or("Unknown tool")?;
    if !validate(args, &tool["inputSchema"]) {
        return Err(format!("Invalid arguments for {name}"));
    }
    let root = root().map_err(|e| e.to_string())?;
    let session = read_json(&root.join("active.json"), 100)
        .ok()
        .and_then(|v| Uuid::parse_str(v.as_str()?).ok())
        .ok_or("Open Compositor and enable AI editor control in File > Settings.")?;
    let dir = root.join(session.to_string());
    let id = Uuid::new_v4().to_string();
    let request = dir.join(format!("{id}.request"));
    let response = dir.join(format!("{id}.reply"));
    publish(
        &request,
        &json!({"name":name,"arguments":args,"expires":now()+TIMEOUT.as_secs()}),
    )
    .map_err(|_| "The editor is offline. Open Compositor and enable AI editor control.")?;
    let start = std::time::Instant::now();
    loop {
        match read_json(&response, RESPONSE_LIMIT) {
            Ok(data) => {
                let _ = fs::remove_file(&response);
                return Ok(data);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        if !dir.is_dir() {
            return Err("Editor control was disabled.".into());
        }
        if start.elapsed() >= TIMEOUT {
            let _ = fs::remove_file(request);
            return Err("The editor timed out. Check the project before repeating an edit.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests;
