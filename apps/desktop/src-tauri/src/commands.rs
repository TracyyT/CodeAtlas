use codeatlas_core::{RepoPath, without_verbatim_prefix};
use codeatlas_index::CancelToken;
use codeatlas_service::protocol::Request;
use codeatlas_service::{Service, ServiceError};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager, Url};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

type Active = Mutex<HashMap<u64, CancelToken>>;

pub struct State {
    service: Arc<Service>,
    active: Active,
}

impl State {
    pub fn new(service: Service) -> Self {
        Self {
            service: Arc::new(service),
            active: Active::default(),
        }
    }

    fn active(&self) -> MutexGuard<'_, HashMap<u64, CancelToken>> {
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug, Serialize)]
pub struct Failure {
    code: &'static str,
    message: String,
}

impl Failure {
    fn new(code: &'static str, message: impl ToString) -> Self {
        Self {
            code,
            message: message.to_string(),
        }
    }
}

impl From<ServiceError> for Failure {
    fn from(error: ServiceError) -> Self {
        Self::new(error.code(), &error)
    }
}

/// Runs one service request off the main thread. The message is checked
/// against the protocol types before anything happens.
#[tauri::command]
pub async fn request(
    state: tauri::State<'_, State>,
    id: u64,
    message: Value,
) -> Result<Value, Failure> {
    let request: Request =
        serde_json::from_value(message).map_err(|e| Failure::new("invalid_request", e))?;
    let token = CancelToken::default();
    state.active().insert(id, token.clone());
    let service = state.service.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || service.handle(request, &token)).await;
    state.active().remove(&id);
    Ok(result.map_err(|_| Failure::new("internal", "the request failed"))??)
}

#[tauri::command]
pub fn cancel(state: tauri::State<'_, State>, id: u64) {
    if let Some(token) = state.active().get(&id) {
        token.cancel();
    }
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Option<String> {
    let dialog = app.dialog().file().set_title("Open repository");
    let folder = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_folder())
        .await
        .ok()??;
    Some(folder.into_path().ok()?.display().to_string())
}

/// The bundled example, analyzed like any other repository.
#[tauri::command]
pub fn sample_path(app: AppHandle) -> Option<String> {
    let path = app
        .path()
        .resolve("sample", BaseDirectory::Resource)
        .ok()
        .filter(|p| p.is_dir())?;
    Some(path.display().to_string())
}

/// Selects a file in the system's file manager. Files are never opened with
/// their default application, because for scripts that can mean running them.
#[tauri::command]
pub fn reveal(
    app: AppHandle,
    state: tauri::State<'_, State>,
    file: RepoPath,
) -> Result<(), Failure> {
    let path = state.service.file_path(&file)?;
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|e| Failure::new("open", e))
}

#[tauri::command]
pub fn open_in_editor(
    app: AppHandle,
    state: tauri::State<'_, State>,
    file: RepoPath,
    line: u32,
) -> Result<(), Failure> {
    let path = state.service.file_path(&file)?;
    let url = editor_url(&path, line).ok_or_else(|| Failure::new("open", "unsupported path"))?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| Failure::new("open", e))
}

/// `vscode://file/<path>:<line>` with the path escaped.
fn editor_url(path: &Path, line: u32) -> Option<String> {
    // Editors do not accept the prefix of canonical Windows paths.
    let path = without_verbatim_prefix(path).to_str()?.replace('\\', "/");
    let mut url = Url::parse("vscode://file/").ok()?;
    url.set_path(&path);
    Some(format!("{url}:{line}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_urls_are_escaped() {
        let url = |p: &str| editor_url(Path::new(p), 3);
        assert_eq!(
            url("/a b/c#d?.ts").unwrap(),
            "vscode://file/a%20b/c%23d%3F.ts:3"
        );
        assert_eq!(url(r"\\?\C:\x\y.ts").unwrap(), "vscode://file/C:/x/y.ts:3");
        assert_eq!(
            url(r"\\?\UNC\server\share\y.ts").unwrap(),
            "vscode://file//server/share/y.ts:3"
        );
    }
}
