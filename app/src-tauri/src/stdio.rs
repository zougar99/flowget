//! Private line-delimited JSON bridge for the WinUI shell.
//!
//! This is stdio, not a listening localhost server: the C# desktop process
//! starts `flowget-backend.exe` as its child and sends one JSON request per
//! line. This keeps the existing Rust rules/engine as the source of truth and
//! avoids exposing a network port to other local applications.
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{commands_api, App};
use flowget_rules::model::{Download, Settings, Source};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: Value,
    pub command: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Serialize)]
pub struct Response {
    pub id: Value,
    pub result: Option<Value>,
    pub error: Option<String>,
}

impl Response {
    pub fn success(id: Value, result: Value) -> Self {
        Self { id, result: Some(result), error: None }
    }

    pub fn failure(id: Value, message: impl Into<String>) -> Self {
        Self { id, result: None, error: Some(message.into()) }
    }
}

fn required<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T, String> {
    args.get(key)
        .cloned()
        .ok_or_else(|| format!("missing argument: {key}"))
        .and_then(|value| serde_json::from_value(value).map_err(|e| format!("invalid {key}: {e}")))
}

fn optional<T: DeserializeOwned>(args: &Value, key: &str) -> Result<Option<T>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|e| format!("invalid {key}: {e}")),
    }
}

fn json<T: Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| format!("could not encode backend response: {e}"))
}

fn source(value: Option<String>) -> Source {
    match value.as_deref() {
        Some("chrome") => Source::Chrome,
        Some("firefox") => Source::Firefox,
        Some("watchFolder") => Source::WatchFolder,
        Some("scheduler") => Source::Scheduler,
        Some("cli") => Source::Cli,
        Some("api") => Source::Api,
        Some("recovery") => Source::Recovery,
        _ => Source::Manual,
    }
}

/// Dispatch one C# request to the same command bodies used by the Tauri shell.
pub fn dispatch(app: &App, command: &str, args: Value) -> Result<Value, String> {
    let ids: Vec<String> = match command {
        "start_items" | "pause_items" | "resume_items" | "cancel_items" | "retry_items"
        | "delete_items" | "approve_items" | "reject_items" => required(&args, "ids")?,
        _ => Vec::new(),
    };

    match command {
        "bootstrap" => json(commands_api::bootstrap(app)),
        "get_downloads" => json(commands_api::get_downloads(app)),
        "start_items" => { commands_api::start(app, &ids)?; Ok(Value::Null) }
        "pause_items" => { commands_api::pause(app, &ids)?; Ok(Value::Null) }
        "resume_items" => { commands_api::resume(app, &ids)?; Ok(Value::Null) }
        "cancel_items" => { commands_api::cancel(app, &ids)?; Ok(Value::Null) }
        "retry_items" => { commands_api::retry(app, &ids)?; Ok(Value::Null) }
        "approve_items" => { commands_api::approve(app, &ids)?; Ok(Value::Null) }
        "reject_items" => { commands_api::reject(app, &ids)?; Ok(Value::Null) }
        "delete_items" => {
            commands_api::delete(app, &ids, optional(&args, "deleteFile")?)?;
            Ok(Value::Null)
        }
        "update_settings" => {
            let patch: Settings = required(&args, "patch")?;
            json(commands_api::update_settings(app, patch)?)
        }
        "reveal_path" => {
            let path: String = required(&args, "path")?;
            commands_api::reveal_path(app, path)?;
            Ok(Value::Null)
        }
        "add_download" => {
            let url: String = required(&args, "url")?;
            let source = source(optional(&args, "source")?);
            let name: Option<String> = optional(&args, "name")?;
            let download: Download = commands_api::add_download(app, &url, source, name)?;
            json(download)
        }
        _ => Err(format!("unknown command: {command}")),
    }
}

pub fn handle_line(app: &App, line: &str) -> String {
    let parsed = serde_json::from_str::<Request>(line);
    let response = match parsed {
        Ok(request) => match dispatch(app, &request.command, request.args) {
            Ok(result) => Response::success(request.id, result),
            Err(error) => Response::failure(request.id, error),
        },
        Err(error) => Response::failure(Value::Null, format!("invalid request JSON: {error}")),
    };
    serde_json::to_string(&response).unwrap_or_else(|error| {
        // This fallback is static and cannot leak a request payload or secret.
        eprintln!("flowget bridge: response serialization failed: {error}");
        r#"{"id":null,"result":null,"error":"response serialization failed"}"#.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn app() -> App {
        let dir = std::env::temp_dir().join(format!("flowget-stdio-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        App::for_test(PathBuf::from(dir))
    }

    #[test]
    fn json_line_bridge_uses_the_real_bootstrap_contract() {
        let app = app();
        let response: Value = serde_json::from_str(&handle_line(
            &app,
            r#"{"id":7,"command":"bootstrap","args":{}}"#,
        )).unwrap();
        assert_eq!(response["id"], 7);
        assert!(response["error"].is_null());
        assert!(response["result"]["settings"]["saveDir"].is_string());
        assert!(response["result"]["downloads"].is_array());
    }

    #[test]
    fn unsupported_commands_fail_without_panicking() {
        let app = app();
        let response: Value = serde_json::from_str(&handle_line(
            &app,
            r#"{"id":"x","command":"run_shell","args":{}}"#,
        )).unwrap();
        assert_eq!(response["id"], "x");
        assert!(response["error"].as_str().unwrap().contains("unknown command"));
    }

    #[test]
    fn manual_add_uses_the_application_download_rules() {
        let app = app();
        let response: Value = serde_json::from_str(&handle_line(
            &app,
            r#"{"id":1,"command":"add_download","args":{"url":"https://example.org/file.zip","source":"manual"}}"#,
        )).unwrap();
        assert_eq!(response["result"]["status"], "queued");
        assert_eq!(response["result"]["name"], "file.zip");
    }
}
