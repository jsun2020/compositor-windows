use compositor_mcp::{now, publish, read_json, root, LIMIT, RESPONSE_LIMIT};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

struct Session {
    directory: PathBuf,
    _watcher: RecommendedWatcher,
}
impl Drop for Session {
    fn drop(&mut self) {
        // The active pointer may already belong to a second open instance. The disposable
        // directory belongs only to this window and removing it immediately revokes access.
        let _ = fs::remove_dir_all(&self.directory);
    }
}
#[derive(Default)]
pub struct EditorControl(Mutex<Option<Session>>);
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
#[tauri::command]
pub fn control_helper_path() -> Result<String, String> {
    Ok(std::env::current_exe()
        .map_err(error)?
        .with_file_name("CompositorMcp.exe")
        .to_string_lossy()
        .into_owned())
}
#[tauri::command]
pub fn control_enable(
    app: AppHandle,
    state: State<EditorControl>,
    enabled: bool,
) -> Result<(), String> {
    let mut active = state.0.lock().map_err(error)?;
    if !enabled {
        active.take();
        return Ok(());
    }
    if active.is_some() {
        return Ok(());
    }
    let base = root().map_err(error)?;
    fs::create_dir_all(&base).map_err(error)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).map_err(error)?;
    }
    let id = Uuid::new_v4().to_string();
    let directory = base.join(&id);
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event {
            for p in event.paths {
                if p.extension().and_then(|s| s.to_str()) == Some("request") {
                    if let Some(ticket) = p
                        .file_stem()
                        .and_then(|v| v.to_str())
                        .and_then(|s| Uuid::parse_str(s).ok())
                    {
                        let _ = app.emit("editor-control-request", ticket.to_string());
                    }
                }
            }
        }
    })
    .map_err(error)?;
    fs::create_dir(&directory).map_err(error)?;
    let mut session = Session {
        directory,
        _watcher: watcher,
    };
    session
        ._watcher
        .watch(&session.directory, RecursiveMode::NonRecursive)
        .map_err(error)?;
    publish(&base.join("active.json"), &json!(id)).map_err(error)?;
    *active = Some(session);
    Ok(())
}
#[tauri::command]
pub fn control_claim(state: State<EditorControl>, ticket: String) -> Result<Option<Value>, String> {
    let id = Uuid::parse_str(&ticket).map_err(error)?;
    let active = state.0.lock().map_err(error)?;
    let Some(s) = active.as_ref() else {
        return Ok(None);
    };
    let request = s.directory.join(format!("{id}.request"));
    let claim = request.with_extension("claimed");
    match fs::rename(&request, &claim) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(error(e)),
    }
    let v = read_json(&claim, LIMIT).map_err(error)?;
    let expires = v["expires"].as_u64().unwrap_or(0);
    if expires < now() || expires > now() + 31 {
        let _ = fs::remove_file(claim);
        return Ok(None);
    }
    Ok(Some(v))
}
#[tauri::command]
pub fn control_reply(
    state: State<EditorControl>,
    ticket: String,
    result: Value,
) -> Result<(), String> {
    let id = Uuid::parse_str(&ticket).map_err(error)?;
    let active = state.0.lock().map_err(error)?;
    let Some(s) = active.as_ref() else {
        return Ok(());
    };
    let claim = s.directory.join(format!("{id}.claimed"));
    let expires = read_json(&claim, LIMIT).map_err(error)?["expires"]
        .as_u64()
        .unwrap_or(0);
    let answer = if serde_json::to_vec(&result).map_err(error)?.len() > RESPONSE_LIMIT {
        json!({"isError":true,"content":[{"type":"text","text":"Response exceeds the editor control limit."}]})
    } else {
        result
    };
    if expires >= now() {
        publish(&claim.with_extension("reply"), &answer).map_err(error)?;
    }
    fs::remove_file(claim).map_err(error)
}
