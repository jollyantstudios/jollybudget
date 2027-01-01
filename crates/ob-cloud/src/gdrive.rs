//! Google Drive over its HTTP API, signed in with OAuth (loopback redirect and PKCE).
//!
//! Drive identifies files by ID and allows several files with one name, so the package's paths
//! are mapped to IDs from the last listing, and a name that matches more than one file is an
//! error rather than a guess. A file's revision is its MD5 checksum, which changes only when
//! its content does. Drive has no "create only" condition: a create is checked by listing
//! again, and a replace compares the checksum just before writing and sends the listing's
//! ETag as `If-Match`.

use crate::oauth::{self, Loopback, Pkce, SignInRequired};
use crate::{Provider, ProviderKind, RemoteBudget, WriteConflict};
use anyhow::{Context, Result, bail};
use ob_sync::{RemoteEntry, WriteMode};
use serde_json::{Value, json};
use sha2::Digest;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const NAME: &str = "Google Drive";
const FOLDER: &str = "application/vnd.google-apps.folder";
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const MAX_FILE: u64 = 64 << 20;

/// The OAuth client used for sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub secret: Option<String>,
}

/// A "Desktop app" OAuth client built into the app, as (client ID, client secret). Google
/// blocks loopback sign-in for iOS, Android and Chrome app clients, so only a Desktop app
/// client works here. Its secret is not confidential: Google documents that installed apps
/// can't keep one, and PKCE protects the sign-in.
const BUILT_IN: Option<(&str, &str)> = Some((
    "840965556818-smifin1qmlmke2cll14ps6vn3vjl0hu1.apps.googleusercontent.com",
    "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",
));

/// How to set up Google Drive sign-in when no Desktop app client is configured.
pub const SETUP_HELP: &str = "Google Drive sign-in needs an OAuth client of type \"Desktop app\". In Google Cloud Console, open APIs & Services › Credentials, create one, download its JSON and save it as google-client.json in Jolly Budget's settings folder. You can also set OB_GOOGLE_CLIENT_ID and OB_GOOGLE_CLIENT_SECRET.";

impl Client {
    /// From `OB_GOOGLE_CLIENT_ID` and `OB_GOOGLE_CLIENT_SECRET`, then `google-client.json` in
    /// the configuration folder (the JSON Google Cloud Console downloads for a Desktop app
    /// client), then the values the app was built with. None when there is no Desktop app
    /// client.
    pub fn configured(config_dir: &Path) -> Option<Client> {
        if let (Ok(id), Ok(secret)) = (
            std::env::var("OB_GOOGLE_CLIENT_ID"),
            std::env::var("OB_GOOGLE_CLIENT_SECRET"),
        ) {
            return Some(Client {
                id,
                secret: Some(secret),
            });
        }
        if let Some(client) = std::fs::read(config_dir.join("google-client.json"))
            .ok()
            .and_then(|bytes| Client::from_download(&bytes).ok())
        {
            return Some(client);
        }
        if let (Some(id), Some(secret)) = (
            option_env!("OB_GOOGLE_CLIENT_ID"),
            option_env!("OB_GOOGLE_CLIENT_SECRET"),
        ) {
            return Some(Client {
                id: id.to_owned(),
                secret: Some(secret.to_owned()),
            });
        }
        BUILT_IN.map(|(id, secret)| Client {
            id: id.to_owned(),
            secret: Some(secret.to_owned()),
        })
    }

    /// Reads Google's client JSON: `{"installed": {"client_id": …, "client_secret": …}}`.
    pub fn from_download(bytes: &[u8]) -> Result<Client> {
        let value: Value = serde_json::from_slice(bytes)?;
        let client = value
            .get("installed")
            .context("Not a Google OAuth client file for an installed app")?;
        // iOS and Android client files have no secret; Google blocks their loopback sign-in.
        let secret = client["client_secret"]
            .as_str()
            .context("This Google client is not a \"Desktop app\" client (it has no secret).")?;
        Ok(Client {
            id: client["client_id"]
                .as_str()
                .context("The Google client file has no client_id")?
                .to_owned(),
            secret: Some(secret.to_owned()),
        })
    }

    fn fields<'a>(&'a self, mut fields: Vec<(&'a str, &'a str)>) -> Vec<(&'a str, &'a str)> {
        fields.push(("client_id", &self.id));
        if let Some(secret) = &self.secret {
            fields.push(("client_secret", secret));
        }
        fields
    }
}

/// Opens Google's sign-in page and waits for the browser to come back. Returns a refresh
/// token. Set `cancel` to stop waiting.
pub fn sign_in(client: &Client, cancel: &AtomicBool) -> Result<String> {
    let loopback = Loopback::bind()?;
    let pkce = Pkce::new();
    let state = oauth::random_token();
    let url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?{}",
        oauth::query(&[
            ("client_id", &client.id),
            ("redirect_uri", &loopback.redirect_uri),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("code_challenge", &pkce.challenge),
            ("code_challenge_method", "S256"),
            ("access_type", "offline"),
            ("prompt", "consent"),
            ("state", &state),
        ])
    );
    oauth::open_browser(&url)?;
    let code = loopback.wait_for_code(&state, cancel)?;
    let reply = oauth::token_request(
        "https://oauth2.googleapis.com/token",
        &client.fields(vec![
            ("code", &code),
            ("code_verifier", &pkce.verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", &loopback.redirect_uri),
        ]),
        NAME,
    )?;
    reply["refresh_token"]
        .as_str()
        .map(str::to_owned)
        .context("Google did not return a refresh token.")
}

#[derive(Debug, Clone)]
struct Item {
    id: String,
    name: String,
    folder: bool,
    etag: String,
    md5: Option<String>,
    size: u64,
}

impl Item {
    fn rev(&self) -> String {
        self.md5
            .clone()
            .unwrap_or_else(|| format!("etag:{}", self.etag))
    }
}

pub struct GoogleDrive {
    client: Client,
    refresh_token: String,
    access: Option<(String, Instant)>,
    agent: ureq::Agent,
    /// Files from the last listing, by package folder ID and relative path.
    files: HashMap<(String, String), Item>,
}

impl GoogleDrive {
    pub fn new(client: Client, refresh_token: &str) -> Self {
        GoogleDrive {
            client,
            refresh_token: refresh_token.to_owned(),
            access: None,
            agent: oauth::agent(),
            files: HashMap::new(),
        }
    }

    fn token(&mut self) -> Result<String> {
        if let Some((token, expires)) = &self.access {
            if Instant::now() < *expires {
                return Ok(token.clone());
            }
        }
        let reply = oauth::token_request(
            "https://oauth2.googleapis.com/token",
            &self.client.fields(vec![
                ("grant_type", "refresh_token"),
                ("refresh_token", &self.refresh_token),
            ]),
            NAME,
        )?;
        let token = reply["access_token"]
            .as_str()
            .context("Google did not return an access token.")?
            .to_owned();
        let seconds = reply["expires_in"].as_u64().unwrap_or(3600);
        self.access = Some((
            token.clone(),
            Instant::now() + Duration::from_secs(seconds.saturating_sub(60)),
        ));
        Ok(token)
    }

    fn check(response: &mut ureq::http::Response<ureq::Body>, what: &str) -> Result<()> {
        match response.status().as_u16() {
            200..=299 => Ok(()),
            401 => Err(SignInRequired(NAME).into()),
            403 => {
                // Google also uses HTTP 403 for quota and request limits. Keep the
                // known machine-readable reason, without displaying the response body.
                let body = oauth::text(response, 1 << 20).unwrap_or_default();
                let value: Value = serde_json::from_str(&body).unwrap_or_default();
                let reason = value["error"]["errors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry["reason"].as_str())
                    .find(|reason| {
                        matches!(
                            *reason,
                            "storageQuotaExceeded" | "rateLimitExceeded" | "userRateLimitExceeded"
                        )
                    });
                match reason {
                    Some(reason) => bail!("Google Drive could not {what} (HTTP 403, {reason})."),
                    None => bail!("Google Drive could not {what} (HTTP 403)."),
                }
            }
            404 => bail!("{what} is missing from Google Drive."),
            412 => Err(WriteConflict.into()),
            status => bail!("Google Drive could not {what} (HTTP {status})."),
        }
    }

    fn json(response: &mut ureq::http::Response<ureq::Body>) -> Result<Value> {
        Ok(serde_json::from_str(&oauth::text(response, 32 << 20)?)?)
    }

    fn children(&mut self, parent: &str) -> Result<Vec<Item>> {
        let escaped = parent.replace('\\', "\\\\").replace('\'', "\\'");
        let mut items = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let token = self.token()?;
            let mut request = self
                .agent
                .get("https://www.googleapis.com/drive/v2/files")
                .header("Authorization", &format!("Bearer {token}"))
                .query("q", format!("'{escaped}' in parents and trashed = false"))
                .query(
                    "fields",
                    "nextPageToken,items(id,title,mimeType,etag,fileSize,md5Checksum)",
                )
                .query("maxResults", "1000");
            if let Some(page) = &page {
                request = request.query("pageToken", page);
            }
            let mut response = request.call().context("Could not reach Google Drive")?;
            Self::check(&mut response, "list the folder")?;
            let data = Self::json(&mut response)?;
            for item in data["items"].as_array().cloned().unwrap_or_default() {
                let mime = item["mimeType"].as_str().unwrap_or_default();
                let folder = mime == FOLDER;
                // Google Docs and other native files can't be part of a budget package.
                if !folder && mime.starts_with("application/vnd.google-apps.") {
                    continue;
                }
                items.push(Item {
                    id: item["id"]
                        .as_str()
                        .context("A Drive file has no ID")?
                        .to_owned(),
                    name: item["title"].as_str().unwrap_or_default().to_owned(),
                    folder,
                    etag: item["etag"].as_str().unwrap_or_default().to_owned(),
                    md5: item["md5Checksum"].as_str().map(str::to_owned),
                    size: item["fileSize"]
                        .as_str()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0),
                });
            }
            page = data["nextPageToken"].as_str().map(str::to_owned);
            if page.is_none() {
                return Ok(items);
            }
        }
    }

    /// The one child named `name` (any case), or None. Several is an error.
    fn child(&mut self, parent: &str, name: &str) -> Result<Option<Item>> {
        let matches: Vec<Item> = self
            .children(parent)?
            .into_iter()
            .filter(|item| item.name.to_lowercase() == name.to_lowercase())
            .collect();
        match matches.len() {
            0 => Ok(None),
            1 => Ok(matches.into_iter().next()),
            _ => bail!("Google Drive has more than one {name:?} in the same folder."),
        }
    }

    fn create(&mut self, parent: &str, name: &str, bytes: Option<&[u8]>) -> Result<Item> {
        let token = self.token()?;
        let metadata = json!({
            "title": name,
            "parents": [{"id": parent}],
            "mimeType": if bytes.is_some() { "application/octet-stream" } else { FOLDER },
        });
        let mut response = match bytes {
            None => self
                .agent
                .post("https://www.googleapis.com/drive/v2/files")
                .header("Authorization", &format!("Bearer {token}"))
                .content_type("application/json")
                .send(metadata.to_string()),
            Some(bytes) => {
                let boundary = format!("jolly-budget-{}", uuid::Uuid::new_v4());
                let mut body = format!(
                    "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .into_bytes();
                body.extend_from_slice(bytes);
                body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
                self.agent
                    .post("https://www.googleapis.com/upload/drive/v2/files")
                    .query("uploadType", "multipart")
                    .header("Authorization", &format!("Bearer {token}"))
                    .content_type(&format!("multipart/related; boundary={boundary}"))
                    .send(&body[..])
            }
        }
        .context("Could not reach Google Drive")?;
        Self::check(&mut response, &format!("create {name}"))?;
        let item = Self::json(&mut response)?;
        Ok(Item {
            id: item["id"]
                .as_str()
                .context("Drive did not return an ID")?
                .to_owned(),
            name: name.to_owned(),
            folder: bytes.is_none(),
            etag: item["etag"].as_str().unwrap_or_default().to_owned(),
            md5: item["md5Checksum"].as_str().map(str::to_owned),
            size: bytes.map_or(0, |b| b.len() as u64),
        })
    }

    /// `jolly-budget` in My Drive, created when missing.
    fn budget_root(&mut self) -> Result<Item> {
        let found: Vec<Item> = self
            .children("root")?
            .into_iter()
            .filter(|item| item.folder && item.name.to_lowercase() == "jolly-budget")
            .collect();
        match found.len() {
            0 => self.create("root", "jolly-budget", None),
            1 => Ok(found.into_iter().next().expect("one")),
            _ => bail!("My Drive has more than one jolly-budget folder. Keep one and try again."),
        }
    }

    /// The parent folder ID for `path` in the package, creating folders when `create`.
    fn parent(&mut self, folder: &str, path: &str, create: bool) -> Result<Option<String>> {
        let mut parent = folder.to_owned();
        let parts: Vec<&str> = path.split('/').collect();
        for name in &parts[..parts.len().saturating_sub(1)] {
            parent = match self.child(&parent, name)? {
                Some(item) if item.folder => item.id,
                Some(_) => bail!("{name} in Google Drive is a file, not a folder."),
                None if create => self.create(&parent, name, None)?.id,
                None => return Ok(None),
            };
        }
        Ok(Some(parent))
    }
}

impl Provider for GoogleDrive {
    fn kind(&self) -> ProviderKind {
        ProviderKind::GoogleDrive
    }

    fn find_budgets(&mut self) -> Result<Vec<RemoteBudget>> {
        let root = self.budget_root()?;
        let mut budgets: Vec<RemoteBudget> = self
            .children(&root.id)?
            .into_iter()
            .filter(|item| item.folder && item.name.to_lowercase().ends_with(".ynab4"))
            .map(|item| RemoteBudget {
                id: item.id,
                name: item.name,
            })
            .collect();
        budgets.sort_by_key(|b| b.name.to_lowercase());
        Ok(budgets)
    }

    fn create_budget_folder(&mut self, name: &str) -> Result<RemoteBudget> {
        let root = self.budget_root()?;
        if self.child(&root.id, name)?.is_some() {
            return Err(crate::BudgetExists(name.to_owned()).into());
        }
        let created = self.create(&root.id, name, None)?;
        match self.child(&root.id, name)? {
            Some(found) if found.id == created.id => {}
            _ => return Err(crate::BudgetExists(name.to_owned()).into()),
        }
        Ok(RemoteBudget {
            id: created.id,
            name: name.to_owned(),
        })
    }

    /// One request per file and folder: the package folder is new and empty, so there is
    /// nothing to check names against.
    fn upload_new_files(&mut self, folder: &str, files: &[(String, Vec<u8>)]) -> Result<()> {
        let mut folders: HashMap<String, String> = HashMap::new();
        folders.insert(String::new(), folder.to_owned());
        for (path, bytes) in files {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
            let mut parent = folder.to_owned();
            let mut walked = String::new();
            for part in dir.split('/').filter(|p| !p.is_empty()) {
                walked = if walked.is_empty() {
                    part.to_owned()
                } else {
                    format!("{walked}/{part}")
                };
                parent = match folders.get(&walked) {
                    Some(id) => id.clone(),
                    None => {
                        let id = self.create(&parent, part, None)?.id;
                        folders.insert(walked.clone(), id.clone());
                        id
                    }
                };
            }
            self.create(&parent, name, Some(bytes))?;
        }
        Ok(())
    }

    fn list_files(&mut self, folder: &str) -> Result<Vec<RemoteEntry>> {
        self.files.retain(|(f, _), _| f != folder);
        let mut entries = Vec::new();
        let mut stack = vec![(folder.to_owned(), String::new(), 0)];
        while let Some((parent, prefix, depth)) = stack.pop() {
            if depth > 24 {
                bail!("The Google Drive budget is nested too deeply.");
            }
            let mut names = std::collections::HashSet::new();
            for item in self.children(&parent)? {
                if item.name.is_empty()
                    || item.name == "."
                    || item.name == ".."
                    || item.name.contains(['/', '\\'])
                    || !names.insert(item.name.to_lowercase())
                {
                    bail!("The Google Drive budget has files with clashing names in one folder.");
                }
                let path = format!("{prefix}{}", item.name);
                if item.folder {
                    stack.push((item.id.clone(), format!("{path}/"), depth + 1));
                } else {
                    entries.push(RemoteEntry {
                        path: path.clone(),
                        rev: item.rev(),
                        size: item.size,
                    });
                    self.files.insert((folder.to_owned(), path), item);
                }
            }
        }
        Ok(entries)
    }

    fn download(&mut self, folder: &str, path: &str) -> Result<(Vec<u8>, String)> {
        let item = match self.files.get(&(folder.to_owned(), path.to_owned())) {
            Some(item) => item.clone(),
            None => {
                let parent = self
                    .parent(folder, path, false)?
                    .with_context(|| format!("{path} is missing from Google Drive."))?;
                let name = path.rsplit('/').next().unwrap_or(path);
                self.child(&parent, name)?
                    .filter(|item| !item.folder)
                    .with_context(|| format!("{path} is missing from Google Drive."))?
            }
        };
        let token = self.token()?;
        let mut response = self
            .agent
            .get(&format!(
                "https://www.googleapis.com/drive/v2/files/{}",
                item.id
            ))
            .query("alt", "media")
            .header("Authorization", &format!("Bearer {token}"))
            .call()
            .context("Could not reach Google Drive")?;
        Self::check(&mut response, &format!("download {path}"))?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_FILE)
            .read_to_vec()?;
        // The content's checksum is the revision, whatever happened since the listing.
        let md5 = md5_hex(&bytes);
        Ok((bytes, if item.md5.is_some() { md5 } else { item.rev() }))
    }

    fn upload(
        &mut self,
        folder: &str,
        path: &str,
        bytes: &[u8],
        mode: &WriteMode,
    ) -> Result<String> {
        let create = matches!(mode, WriteMode::Add);
        let Some(parent) = self.parent(folder, path, create)? else {
            return Err(WriteConflict.into());
        };
        let name = path.rsplit('/').next().unwrap_or(path).to_owned();
        let existing = self.child(&parent, &name)?;
        let checksum = md5_hex(bytes);
        let item = match (mode, existing) {
            (WriteMode::Add, Some(item)) => {
                // A retry of an upload that reached Drive: same content, same file.
                if !item.folder && item.md5.as_deref() == Some(&checksum) {
                    return Ok(item.rev());
                }
                return Err(WriteConflict.into());
            }
            (WriteMode::Add, None) => {
                let created = self.create(&parent, &name, Some(bytes))?;
                // Drive allows two files with one name; refuse if a competing create made
                // the path ambiguous.
                match self.child(&parent, &name)? {
                    Some(found) if found.id == created.id => {}
                    _ => return Err(WriteConflict.into()),
                }
                created
            }
            (WriteMode::Update { rev }, Some(item)) if !item.folder => {
                if item.md5.as_deref() == Some(&checksum) {
                    return Ok(item.rev());
                }
                if item.rev() != *rev {
                    return Err(WriteConflict.into());
                }
                let token = self.token()?;
                let mut response = self
                    .agent
                    .put(&format!(
                        "https://www.googleapis.com/upload/drive/v2/files/{}",
                        item.id
                    ))
                    .query("uploadType", "media")
                    .header("Authorization", &format!("Bearer {token}"))
                    .header("If-Match", &item.etag)
                    .content_type("application/octet-stream")
                    .send(bytes)
                    .context("Could not reach Google Drive")?;
                if response.status().as_u16() == 404 {
                    return Err(WriteConflict.into());
                }
                Self::check(&mut response, &format!("replace {path}"))?;
                let value = Self::json(&mut response)?;
                Item {
                    md5: value["md5Checksum"].as_str().map(str::to_owned),
                    etag: value["etag"].as_str().unwrap_or_default().to_owned(),
                    ..item
                }
            }
            (WriteMode::Update { .. }, _) => return Err(WriteConflict.into()),
        };
        Ok(item.md5.clone().unwrap_or(checksum))
    }
}

/// MD5 of the bytes, as Drive reports `md5Checksum`.
pub(crate) fn md5_hex(bytes: &[u8]) -> String {
    md5::Md5::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_matches_known_values() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(
            md5_hex(b"The quick brown fox jumps over the lazy dog"),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
        let long = vec![b'a'; 1000];
        assert_eq!(md5_hex(&long), "cabe45dcc9ae5b66ba86600cca6b8ba8");
    }

    #[test]
    fn the_built_in_desktop_client_is_used_by_default() {
        if std::env::var_os("OB_GOOGLE_CLIENT_ID").is_none()
            && option_env!("OB_GOOGLE_CLIENT_ID").is_none()
        {
            let empty = std::env::temp_dir().join("ob-cloud-no-google-client");
            let client = Client::configured(&empty).expect("built-in client");
            assert!(
                client
                    .id
                    .starts_with("840965556818-smifin1qmlmke2cll14ps6vn3vjl0hu1.")
            );
            assert!(client.secret.is_some());
        }
    }

    #[test]
    fn client_file_from_google_console() {
        let client = Client::from_download(
            br#"{"installed":{"client_id":"abc.apps.googleusercontent.com","client_secret":"s3","project_id":"p"}}"#,
        )
        .unwrap();
        assert_eq!(client.id, "abc.apps.googleusercontent.com");
        assert_eq!(client.secret.as_deref(), Some("s3"));
        // The project's iOS client: Google blocks its loopback sign-in.
        assert!(
            Client::from_download(
                br#"{"installed":{"client_id":"144015750590-x.apps.googleusercontent.com"}}"#,
            )
            .is_err()
        );
        assert!(Client::from_download(b"{}").is_err());
    }
}
