use super::percent_decode;
use std::fs;
use std::path::PathBuf;
use tauri::ipc::{InvokeBody, Request, Response};

const MAX_FILE: u64 = 512 * 1024 * 1024;

#[tauri::command]
pub fn read_file(path: String) -> Result<Response, String> {
    let p = PathBuf::from(&path);
    let meta = fs::metadata(&p).map_err(|e| format!("Cannot read {}: {e}", p.display()))?;
    if !meta.is_file() || meta.len() > MAX_FILE { return Err(format!("{} is not a readable file under 512 MiB.", p.display())); }
    Ok(Response::new(fs::read(&p).map_err(|e| format!("Cannot read {}: {e}", p.display()))?))
}

/// Header `path` (percent-encoded), raw body. Writes to a sibling temp file then renames over the target.
#[tauri::command]
pub fn write_file(request: Request<'_>) -> Result<(), String> {
    let path = request.headers().get("path").and_then(|v| v.to_str().ok()).ok_or("missing header path")?;
    let path = PathBuf::from(percent_decode(path));
    let bytes = match request.body() { InvokeBody::Raw(b) => b, _ => return Err("expected raw body".into()) };
    if request.headers().get("exclusive").is_some_and(|value|value=="true") {
        use std::io::Write;
        let mut out=fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e|e.to_string())?;
        if let Err(e)=out.write_all(bytes){drop(out);let _=fs::remove_file(&path);return Err(e.to_string());}
        return Ok(());
    }
    let tmp = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    fs::write(&tmp, bytes).map_err(|e| format!("Cannot write {}: {e}", tmp.display()))?;
    if let Err(e) = fs::rename(&tmp, &path) { let _ = fs::remove_file(&tmp); return Err(format!("Cannot replace {}: {e}", path.display())); }
    Ok(())
}

#[tauri::command]
pub fn existing_files(paths: Vec<String>) -> Result<Vec<String>, String> {
    let mut existing = Vec::new();
    for path in paths {
        if std::path::Path::new(&path).try_exists().map_err(|e| format!("Cannot check {path}: {e}"))? {
            existing.push(path);
        }
    }
    Ok(existing)
}

#[derive(serde::Serialize)]
pub struct ImportPaths { paths:Vec<String>, errors:Vec<String> }
#[tauri::command]
pub fn expand_import_paths(paths:Vec<String>)->Result<ImportPaths,String>{
 if paths.len()>10_000{return Err("Import at most 10,000 files at once.".into());}
 let mut result=ImportPaths{paths:Vec::new(),errors:Vec::new()};
 for path in paths {
  if std::path::Path::new(&path).is_dir(){match crate::image_folder::images(std::path::Path::new(&path)){Ok(files)=>result.paths.extend(files),Err(error)=>result.errors.push(error)}}else{result.paths.push(path);}
  if result.paths.len()>10_000{return Err("Import at most 10,000 files at once.".into());}
 }
 Ok(result)
}

/// Permit WebView2 range requests for this movie only. No video data goes into the project.
#[tauri::command]
pub fn allow_movie(app: tauri::AppHandle, path: String) -> Result<String,String> {
    use tauri::Manager;
    use std::io::Read;
    let candidate=std::path::Path::new(&path);
    if !candidate.is_absolute() || !candidate.extension().and_then(|p|p.to_str()).is_some_and(|ext|ext.eq_ignore_ascii_case("mov")||ext.eq_ignore_ascii_case("mp4")) {
        return Err("Choose a local MOV or MP4 file".into());
    }
    #[cfg(windows)]
    if !matches!(candidate.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_))) {
        return Err("Choose a movie on a local drive.".into());
    }
    let resolved=candidate.canonicalize().map_err(|_|"The linked movie is unavailable. Locate the original file.")?;
    let mut header=[0u8;8];
    let mut file=std::fs::File::open(&resolved).map_err(|e|e.to_string())?;
    if !file.metadata().map_err(|e|e.to_string())?.is_file() {return Err("Expected a movie file".into());}
    file.read_exact(&mut header).map_err(|_|"Empty or incomplete movie")?;
    if !matches!(&header[4..8], b"ftyp"|b"wide"|b"moov"|b"mdat"|b"skip"|b"free"|b"pnot") {
        return Err("Unrecognized MP4 or QuickTime header".into());
    }
    app.asset_protocol_scope().allow_file(&resolved).map_err(|e|e.to_string())?;
    Ok(path)
}
