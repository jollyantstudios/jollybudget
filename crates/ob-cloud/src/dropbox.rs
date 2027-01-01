//! Dropbox over its v2 HTTP API, signed in with OAuth instead of the Dropbox desktop app.
//!
//! Dropbox returns the browser authorization to a registered loopback callback.
//! The token exchange uses PKCE. Uploads use
//! `add` and `update` modes with `strict_conflict`, so a failed condition comes back as an
//! error instead of a renamed "conflicted copy".

use crate::oauth::{self, Pkce, SignInRequired};
use crate::{Provider, ProviderKind, RemoteBudget, WriteConflict};
use anyhow::{bail, Context, Result};
use ob_sync::{RemoteEntry, WriteMode};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const NAME: &str = "Dropbox";
const MAX_FILE: u64 = 64 << 20;

/// Jolly Budget's Dropbox app, the same one the phone app uses. App keys are public: the
/// sign-in uses PKCE, so no app secret is needed or shipped.
pub const DEFAULT_APP_KEY: &str = "e0lm9kguxkvgu86";

/// The app key: `OB_DROPBOX_APP_KEY` or `DROPBOX_APP_KEY` at run time, or the same variables
/// when the app was built, or [`DEFAULT_APP_KEY`].
pub fn app_key() -> Option<String> {
    ["OB_DROPBOX_APP_KEY", "DROPBOX_APP_KEY"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok())
        .or_else(|| option_env!("OB_DROPBOX_APP_KEY").map(str::to_owned))
        .or_else(|| option_env!("DROPBOX_APP_KEY").map(str::to_owned))
        .map(|key| key.trim().to_owned())
        .filter(|key| !key.is_empty())
        .or_else(|| Some(DEFAULT_APP_KEY.to_owned()))
}

/// Desktop callback that must be registered for the Dropbox app key.
pub const REDIRECT_PORT: u16 = 53819;
pub const REDIRECT_PATH: &str = "/dropbox/callback";
const SCOPES: &str = "files.content.read files.content.write files.metadata.read";

/// Signs in the way the phone app does: opens Dropbox in the browser and waits for it to
/// redirect to `http://127.0.0.1:53819/dropbox/callback`. Returns a refresh token. Fails with
/// an actionable error if the callback listener cannot start.
pub fn sign_in(app_key: &str, cancel: &std::sync::atomic::AtomicBool) -> Result<String> {
    let loopback = oauth::Loopback::bind_at(REDIRECT_PORT, REDIRECT_PATH)
        .with_context(|| format!(
            "Could not open Dropbox’s sign-in callback on port {REDIRECT_PORT}. Close any other Dropbox sign-in and try again."
        ))?;
    let pkce = Pkce::new();
    let state = oauth::random_token();
    let url = authorization_url(app_key, &loopback.redirect_uri, &state, &pkce.challenge);
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        bail!("Sign-in cancelled.");
    }
    oauth::open_browser(&url)?;
    let code = match loopback.wait_for_code(&state, cancel) {
        Err(error) if error.to_string() == "Sign-in timed out. Try again." => {
            return Err(error.context(format!(
                "Dropbox did not return to Jolly Budget. If Dropbox reports an invalid redirect URI, register {} in the Dropbox App Console.",
                loopback.redirect_uri
            )));
        }
        other => other?,
    };
    let reply = oauth::token_request(
        "https://api.dropboxapi.com/oauth2/token",
        &[
            ("code", &code),
            ("grant_type", "authorization_code"),
            ("client_id", app_key),
            ("redirect_uri", &loopback.redirect_uri),
            ("code_verifier", &pkce.verifier),
        ],
        NAME,
    )?;
    reply["refresh_token"]
        .as_str()
        .map(str::to_owned)
        .context("Dropbox did not return a refresh token.")
}

fn authorization_url(app_key: &str, redirect_uri: &str, state: &str, challenge: &str) -> String {
    format!(
        "https://www.dropbox.com/oauth2/authorize?{}",
        oauth::query(&[
            ("client_id", app_key),
            ("response_type", "code"),
            ("redirect_uri", redirect_uri),
            ("state", state),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
            ("scope", SCOPES),
            ("token_access_type", "offline"),
        ])
    )
}

pub struct Dropbox {
    app_key: String,
    refresh_token: String,
    access: Option<(String, Instant)>,
    agent: ureq::Agent,
    /// The listed folder's current path, by folder ID.
    paths: std::collections::HashMap<String, String>,
}

impl Dropbox {
    pub fn new(app_key: &str, refresh_token: &str) -> Self {
        Dropbox {
            app_key: app_key.to_owned(),
            refresh_token: refresh_token.to_owned(),
            access: None,
            agent: oauth::agent(),
            paths: Default::default(),
        }
    }

    fn token(&mut self) -> Result<String> {
        if let Some((token, expires)) = &self.access {
            if Instant::now() < *expires {
                return Ok(token.clone());
            }
        }
        let reply = oauth::token_request(
            "https://api.dropboxapi.com/oauth2/token",
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &self.refresh_token),
                ("client_id", &self.app_key),
            ],
            NAME,
        )?;
        let token = reply["access_token"]
            .as_str()
            .context("Dropbox did not return an access token.")?
            .to_owned();
        let seconds = reply["expires_in"].as_u64().unwrap_or(3600);
        self.access = Some((
            token.clone(),
            Instant::now() + Duration::from_secs(seconds.saturating_sub(60)),
        ));
        Ok(token)
    }

    /// Calls an RPC route. Returns Ok(None) when Dropbox says the path is not found.
    fn rpc(&mut self, route: &str, body: Value) -> Result<Option<Value>> {
        let token = self.token()?;
        let mut response = self
            .agent
            .post(&format!("https://api.dropboxapi.com/2/files/{route}"))
            .header("Authorization", &format!("Bearer {token}"))
            .content_type("application/json")
            .send(body.to_string())
            .context("Could not reach Dropbox")?;
        let status = response.status().as_u16();
        let text = oauth::text(&mut response, 32 << 20)?;
        match status {
            200 => Ok(Some(serde_json::from_str(&text)?)),
            401 => Err(SignInRequired(NAME).into()),
            409 if not_found(&text) => Ok(None),
            _ => bail!("Dropbox could not complete {route} (HTTP {status})."),
        }
    }

    fn list(&mut self, path: &str, recursive: bool) -> Result<Option<Vec<Value>>> {
        let Some(mut page) = self.rpc(
            "list_folder",
            json!({"path": path, "recursive": recursive, "include_deleted": false}),
        )?
        else {
            return Ok(None);
        };
        let mut entries = Vec::new();
        loop {
            entries.extend(page["entries"].as_array().cloned().unwrap_or_default());
            if page["has_more"] != true {
                return Ok(Some(entries));
            }
            let cursor = page["cursor"].clone();
            page = self
                .rpc("list_folder/continue", json!({"cursor": cursor}))?
                .context("The Dropbox folder disappeared while it was listed.")?;
        }
    }

    /// The folder's current display path, from a path or a folder ID.
    fn folder_path(&mut self, folder: &str) -> Result<String> {
        let metadata = self
            .rpc("get_metadata", json!({"path": folder}))?
            .context("The Dropbox budget folder is missing.")?;
        if metadata[".tag"] != "folder" {
            bail!("The Dropbox budget folder is missing.");
        }
        let path = metadata["path_display"]
            .as_str()
            .context("Dropbox did not give the folder's path.")?
            .to_owned();
        self.paths.insert(folder.to_owned(), path.clone());
        Ok(path)
    }

    fn ensure_budget_root(&mut self) -> Result<()> {
        let root = self.kind().budget_root();
        let args = json!({"path": root});
        if self.rpc("get_metadata", args.clone())?.is_none() {
            let created = self.rpc(
                "create_folder_v2",
                json!({"path": root, "autorename": false}),
            );
            if created.is_err() && self.rpc("get_metadata", args)?.is_none() {
                created?;
            }
        }
        Ok(())
    }

    fn cached_path(&mut self, folder: &str) -> Result<String> {
        match self.paths.get(folder) {
            Some(path) => Ok(path.clone()),
            None => self.folder_path(folder),
        }
    }

    fn content(
        &mut self,
        route: &str,
        argument: Value,
        body: Option<&[u8]>,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let token = self.token()?;
        let request = self
            .agent
            .post(&format!("https://content.dropboxapi.com/2/files/{route}"))
            .header("Authorization", &format!("Bearer {token}"))
            .header("Dropbox-API-Arg", &api_argument(&argument));
        let response = match body {
            Some(bytes) => request.content_type("application/octet-stream").send(bytes),
            None => request.send_empty(),
        }
        .context("Could not reach Dropbox")?;
        if response.status().as_u16() == 401 {
            return Err(SignInRequired(NAME).into());
        }
        Ok(response)
    }
}

fn not_found(body: &str) -> bool {
    let value: Value = serde_json::from_str(body).unwrap_or_default();
    value["error"][".tag"] == "path" && value["error"]["path"][".tag"] == "not_found"
}

fn write_conflict(body: &str) -> bool {
    let value: Value = serde_json::from_str(body).unwrap_or_default();
    value["error"][".tag"] == "path" && value["error"]["path"]["reason"][".tag"] == "conflict"
}

fn folder_exists(body: &str) -> bool {
    let value: Value = serde_json::from_str(body).unwrap_or_default();
    value["error"][".tag"] == "path" && value["error"]["path"][".tag"] == "conflict"
}

/// Dropbox-API-Arg must be ASCII: escape the rest as JSON `\u` escapes.
fn api_argument(value: &Value) -> String {
    let mut out = String::new();
    for unit in value.to_string().encode_utf16() {
        if unit < 0x80 {
            out.push(unit as u8 as char);
        } else {
            out.push_str(&format!("\\u{unit:04x}"));
        }
    }
    out
}

impl Provider for Dropbox {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Dropbox
    }

    fn find_budgets(&mut self) -> Result<Vec<RemoteBudget>> {
        let root = self.kind().budget_root();
        self.ensure_budget_root()?;
        let mut folders = vec![root.to_owned(), "/YNAB".to_owned(), "/YNAB4".to_owned()];
        let mut known = Vec::new();
        let settings = self.content("download", json!({"path": "/.ynabSettings.yroot"}), None)?;
        let mut settings = settings;
        if settings.status().as_u16() == 200 {
            let text = oauth::text(&mut settings, 1 << 20)?;
            if let Ok((budgets, default)) = ob_sync::parse_yroot(&text) {
                known = budgets;
                if let Some(default) = default {
                    folders.insert(0, format!("/{default}"));
                }
            }
        }
        let mut found = std::collections::BTreeMap::new();
        for folder in folders {
            for entry in self.list(&folder, false)?.unwrap_or_default() {
                if let (Some("folder"), Some(name), Some(id)) = (
                    entry[".tag"].as_str(),
                    entry["name"].as_str(),
                    entry["id"].as_str(),
                ) {
                    if name.to_lowercase().ends_with(".ynab4") {
                        found.insert(id.to_owned(), name.to_owned());
                    }
                }
            }
        }
        for path in known {
            if let Some(metadata) = self.rpc("get_metadata", json!({"path": format!("/{path}")}))? {
                if let (Some("folder"), Some(name), Some(id)) = (
                    metadata[".tag"].as_str(),
                    metadata["name"].as_str(),
                    metadata["id"].as_str(),
                ) {
                    found.insert(id.to_owned(), name.to_owned());
                }
            }
        }
        let mut budgets: Vec<RemoteBudget> = found
            .into_iter()
            .map(|(id, name)| RemoteBudget { id, name })
            .collect();
        budgets.sort_by_key(|b| b.name.to_lowercase());
        Ok(budgets)
    }

    fn writable_budget_id(&mut self, folder: &str) -> Result<String> {
        let source = self.folder_path(folder)?;
        let root = self.kind().budget_root();
        if source.get(..root.len() + 1).is_some_and(|prefix| {
            prefix.trim_end_matches('/').eq_ignore_ascii_case(root) && prefix.ends_with('/')
        }) {
            return Ok(folder.to_owned());
        }
        let name = source
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .context("The Dropbox budget folder has no name.")?;
        self.ensure_budget_root()?;
        let target = format!("{root}/{name}");
        let existing = match self.rpc("get_metadata", json!({"path": &target}))? {
            Some(value) => value,
            None => match self.rpc(
                "copy_v2",
                json!({
                    "from_path": &source, "to_path": &target, "autorename": false
                }),
            ) {
                Ok(Some(value)) => value["metadata"].clone(),
                result => match self.rpc("get_metadata", json!({"path": &target}))? {
                    Some(value) => value,
                    None => {
                        result?;
                        bail!("Dropbox did not copy the budget.");
                    }
                },
            },
        };
        let read_meta = |this: &mut Self, folder: &str| -> Result<ob_format::YMeta> {
            let mut response = this.content(
                "download",
                json!({
                    "path": format!("{folder}/Budget.ymeta")
                }),
                None,
            )?;
            if response.status().as_u16() != 200 {
                bail!("Dropbox could not verify the budget copy.");
            }
            Ok(serde_json::from_str(&oauth::text(&mut response, 1 << 20)?)?)
        };
        let source_data = read_meta(self, &source)?.relative_data_folder_name;
        ob_sync::check_relative_path(&source_data)?;
        let target_data = read_meta(self, &target)?.relative_data_folder_name;
        // Restoring a version changes Budget.ymeta, but retains the prior generation.
        if source_data != target_data
            && !self
                .rpc(
                    "get_metadata",
                    json!({"path": format!("{target}/{source_data}")}),
                )?
                .is_some_and(|metadata| metadata[".tag"] == "folder")
        {
            bail!("A different budget with the same name already exists in /jolly-budget.");
        }
        existing["id"]
            .as_str()
            .map(str::to_owned)
            .context("Dropbox did not return the copied budget folder’s ID.")
    }

    fn create_budget_folder(&mut self, name: &str) -> Result<RemoteBudget> {
        self.ensure_budget_root()?;
        let token = self.token()?;
        let mut response = self
            .agent
            .post("https://api.dropboxapi.com/2/files/create_folder_v2")
            .header("Authorization", &format!("Bearer {token}"))
            .content_type("application/json")
            .send(json!({"path": format!("{}/{name}", self.kind().budget_root()), "autorename": false}).to_string())
            .context("Could not reach Dropbox")?;
        let status = response.status().as_u16();
        let body = oauth::text(&mut response, 1 << 20)?;
        match status {
            200 => {}
            401 => return Err(SignInRequired(NAME).into()),
            409 if folder_exists(&body) => return Err(crate::BudgetExists(name.to_owned()).into()),
            _ => bail!("Dropbox could not create the budget folder (HTTP {status})."),
        }
        let value: Value = serde_json::from_str(&body)?;
        Ok(RemoteBudget {
            id: value["metadata"]["id"]
                .as_str()
                .context("Dropbox did not return the folder's ID.")?
                .to_owned(),
            name: name.to_owned(),
        })
    }

    fn list_files(&mut self, folder: &str) -> Result<Vec<RemoteEntry>> {
        let root = self.folder_path(folder)?;
        let prefix = format!("{}/", root.to_lowercase());
        let entries = self
            .list(&root, true)?
            .context("The Dropbox budget folder is missing.")?;
        Ok(entries
            .iter()
            .filter(|e| e[".tag"] == "file")
            .filter_map(|e| {
                let display = e["path_display"].as_str()?;
                let lower = e["path_lower"].as_str()?;
                if !lower.starts_with(&prefix) || display.len() != lower.len() {
                    return None;
                }
                Some(RemoteEntry {
                    path: display.get(prefix.len()..)?.to_owned(),
                    rev: e["rev"].as_str()?.to_owned(),
                    size: e["size"].as_u64().unwrap_or(0),
                })
            })
            .collect())
    }

    fn download(&mut self, folder: &str, path: &str) -> Result<(Vec<u8>, String)> {
        let root = self.cached_path(folder)?;
        let mut response =
            self.content("download", json!({"path": format!("{root}/{path}")}), None)?;
        let status = response.status().as_u16();
        if status != 200 {
            let body = oauth::text(&mut response, 1 << 20).unwrap_or_default();
            if status == 409 && not_found(&body) {
                bail!("{path} is missing from Dropbox.");
            }
            bail!("Could not download {path} from Dropbox (HTTP {status}).");
        }
        let result: Value = serde_json::from_str(
            response
                .headers()
                .get("Dropbox-API-Result")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("{}"),
        )?;
        let rev = result["rev"]
            .as_str()
            .context("Dropbox did not return a file revision.")?
            .to_owned();
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_FILE)
            .read_to_vec()?;
        Ok((bytes, rev))
    }

    fn upload(
        &mut self,
        folder: &str,
        path: &str,
        bytes: &[u8],
        mode: &WriteMode,
    ) -> Result<String> {
        let root = self.cached_path(folder)?;
        let mode = match mode {
            WriteMode::Add => json!({".tag": "add"}),
            WriteMode::Update { rev } => json!({".tag": "update", "update": rev}),
        };
        let mut response = self.content(
            "upload",
            json!({
                "path": format!("{root}/{path}"),
                "mode": mode,
                "autorename": false,
                "mute": true,
                "strict_conflict": true,
            }),
            Some(bytes),
        )?;
        let status = response.status().as_u16();
        let body = oauth::text(&mut response, 1 << 20)?;
        if status == 409 && write_conflict(&body) {
            return Err(WriteConflict.into());
        }
        if status == 409 {
            let value: Value = serde_json::from_str(&body).unwrap_or_default();
            if value["error"]["reason"][".tag"] == "insufficient_space" {
                bail!("Dropbox could not upload the file (insufficient_space).");
            }
        }
        if status != 200 {
            bail!("Could not upload {path} to Dropbox (HTTP {status}).");
        }
        let value: Value = serde_json::from_str(&body)?;
        value["rev"]
            .as_str()
            .map(str::to_owned)
            .context("Dropbox did not return a file revision.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_app_key_is_used_by_default() {
        if std::env::var_os("OB_DROPBOX_APP_KEY").is_none()
            && std::env::var_os("DROPBOX_APP_KEY").is_none()
            && option_env!("OB_DROPBOX_APP_KEY").is_none()
            && option_env!("DROPBOX_APP_KEY").is_none()
        {
            assert_eq!(app_key().as_deref(), Some("e0lm9kguxkvgu86"));
        }
    }

    #[test]
    fn sign_in_uses_the_registered_callback() {
        let callback = format!("http://127.0.0.1:{REDIRECT_PORT}{REDIRECT_PATH}");
        assert_eq!(callback, "http://127.0.0.1:53819/dropbox/callback");
        let url = authorization_url("test-key", &callback, "test-state", "test-challenge");
        let (_, query) = url.split_once('?').unwrap();
        assert_eq!(
            oauth::query_value(query, "redirect_uri").as_deref(),
            Some(callback.as_str())
        );
        assert_eq!(
            oauth::query_value(query, "state").as_deref(),
            Some("test-state")
        );
        assert_eq!(
            oauth::query_value(query, "code_challenge_method").as_deref(),
            Some("S256")
        );
        assert_eq!(
            oauth::query_value(query, "token_access_type").as_deref(),
            Some("offline")
        );
    }

    #[test]
    fn errors_and_arguments() {
        assert!(not_found(
            r#"{"error":{".tag":"path","path":{".tag":"not_found"}}}"#
        ));
        assert!(write_conflict(
            r#"{"error":{".tag":"path","path":{"reason":{".tag":"conflict","conflict":{".tag":"file"}}}}}"#
        ));
        assert!(folder_exists(
            r#"{"error_summary":"path/conflict/folder/","error":{".tag":"path","path":{".tag":"conflict","conflict":{".tag":"folder"}}}}"#
        ));
        assert!(!write_conflict(
            r#"{"error":{".tag":"path","path":{"reason":{".tag":"insufficient_space"}}}}"#
        ));
        let escaped = api_argument(&json!({"path": "/YNAB/Caf\u{e9}"}));
        assert!(escaped.is_ascii());
        assert_eq!(escaped, format!("{{\"path\":\"/YNAB/Caf{}u00e9\"}}", '\\'));
    }
}
