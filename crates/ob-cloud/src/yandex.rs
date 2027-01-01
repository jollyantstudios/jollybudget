//! Yandex Disk REST storage and public-client OAuth with PKCE.
use crate::{BudgetExists, Provider, ProviderKind, RemoteBudget, WriteConflict, oauth};
use anyhow::{Context, Result, bail};
use ob_sync::{RemoteEntry, WriteMode};
use serde_json::Value;
use std::sync::atomic::AtomicBool;

pub const CLIENT_ID: &str = "e83f0a89fb514ef4a6070d0992870e30";
const NAME: &str = "Yandex Disk";
const ROOT: &str = "/jolly-budget";
const MAX_BYTES: u64 = 64 << 20;

/// HTTP response from Yandex Disk, without the response body or transfer URL.
#[derive(Debug)]
pub struct HttpFailure(pub u16);

impl std::fmt::Display for HttpFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Yandex Disk request failed (HTTP {}).", self.0)
    }
}

impl std::error::Error for HttpFailure {}

pub fn sign_in(cancel: &AtomicBool) -> Result<String> {
    let listener = oauth::Loopback::bind_at(53820, "/yandex/callback")?;
    let pkce = oauth::Pkce::new();
    let state = oauth::random_token();
    let query = oauth::query(&[
        ("client_id", CLIENT_ID),
        ("response_type", "code"),
        ("redirect_uri", &listener.redirect_uri),
        ("scope", "cloud_api:disk.read cloud_api:disk.write"),
        ("code_challenge", &pkce.challenge),
        ("code_challenge_method", "S256"),
        ("state", &state),
    ]);
    oauth::open_browser(&format!("https://oauth.yandex.com/authorize?{query}"))?;
    let code = listener.wait_for_code(&state, cancel)?;
    let reply = oauth::token_request(
        "https://oauth.yandex.com/token",
        &[
            ("client_id", CLIENT_ID),
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &pkce.verifier),
        ],
        NAME,
    )?;
    Ok(required(&reply, "access_token")?.to_owned())
}

fn required<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .context("Invalid response from Yandex Disk.")
}

pub struct Disk {
    token: String,
    agent: ureq::Agent,
}

impl Disk {
    pub fn new(token: &str) -> Self {
        Self {
            token: token.to_owned(),
            agent: oauth::agent(),
        }
    }

    fn endpoint(suffix: &str, query: &[(&str, &str)]) -> String {
        format!(
            "https://cloud-api.yandex.net/v1/disk/resources{suffix}?{}",
            oauth::query(query)
        )
    }

    fn get(&self, suffix: &str, query: &[(&str, &str)]) -> Result<Option<Value>> {
        let mut response = self
            .agent
            .get(Self::endpoint(suffix, query))
            .header("Authorization", format!("OAuth {}", self.token))
            .call()?;
        match response.status().as_u16() {
            200 => Ok(Some(serde_json::from_str(&oauth::text(
                &mut response,
                MAX_BYTES,
            )?)?)),
            404 => Ok(None),
            401 => Err(oauth::SignInRequired(NAME).into()),
            409 if suffix == "/upload" => Err(WriteConflict.into()),
            status => Err(HttpFailure(status).into()),
        }
    }

    fn mkdir(&self, path: &str) -> Result<bool> {
        let response = self
            .agent
            .put(Self::endpoint("", &[("path", path)]))
            .header("Authorization", format!("OAuth {}", self.token))
            .send_empty()?;
        match response.status().as_u16() {
            201 => Ok(true),
            409 => {
                if self
                    .get("", &[("path", path)])?
                    .is_some_and(|item| item["type"] == "dir")
                {
                    Ok(false)
                } else {
                    bail!("Could not create the Yandex Disk folder.")
                }
            }
            401 => Err(oauth::SignInRequired(NAME).into()),
            status => Err(HttpFailure(status).into()),
        }
    }

    fn children(&self, folder: &str) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        loop {
            let offset = items.len().to_string();
            let Some(page) = self.get(
                "",
                &[("path", folder), ("limit", "100"), ("offset", &offset)],
            )?
            else {
                if items.is_empty() && folder == ROOT {
                    return Ok(items);
                }
                bail!("The Yandex Disk folder is missing.");
            };
            let embedded = &page["_embedded"];
            let children = embedded["items"]
                .as_array()
                .context("Invalid response from Yandex Disk.")?;
            items.extend(children.iter().cloned());
            if children.is_empty()
                || embedded["total"]
                    .as_u64()
                    .is_some_and(|total| items.len() as u64 >= total)
            {
                return Ok(items);
            }
            if items.len() >= 100_000 {
                bail!("The Yandex Disk folder contains too many files.");
            }
        }
    }

    fn transfer_url(&self, suffix: &str, path: &str, overwrite: bool) -> Result<String> {
        let mut query = vec![("path", path)];
        if suffix == "/upload" {
            query.push(("overwrite", if overwrite { "true" } else { "false" }));
        }
        let reply = self.get(suffix, &query)?.ok_or(HttpFailure(404))?;
        let href = required(&reply, "href")?;
        if !href.starts_with("https://") {
            bail!("Invalid response from Yandex Disk.");
        }
        Ok(href.to_owned())
    }
}

impl Provider for Disk {
    fn kind(&self) -> ProviderKind {
        ProviderKind::YandexDisk
    }

    fn find_budgets(&mut self) -> Result<Vec<RemoteBudget>> {
        self.mkdir(ROOT)?;
        let mut budgets = Vec::new();
        for item in self.children(ROOT)? {
            let name = required(&item, "name")?;
            if item["type"] == "dir" && name.to_ascii_lowercase().ends_with(".ynab4") {
                budgets.push(RemoteBudget {
                    id: format!("{ROOT}/{name}"),
                    name: name.to_owned(),
                });
            }
        }
        Ok(budgets)
    }

    fn create_budget_folder(&mut self, name: &str) -> Result<RemoteBudget> {
        ob_sync::check_relative_path(name)?;
        self.mkdir(ROOT)?;
        let id = format!("{ROOT}/{name}");
        if self.children(ROOT)?.iter().any(|item| {
            item["name"]
                .as_str()
                .is_some_and(|existing| existing.eq_ignore_ascii_case(name))
        }) || !self.mkdir(&id)?
        {
            return Err(BudgetExists(name.to_owned()).into());
        }
        Ok(RemoteBudget {
            id,
            name: name.to_owned(),
        })
    }

    fn list_files(&mut self, folder: &str) -> Result<Vec<RemoteEntry>> {
        let mut files = Vec::new();
        let mut pending = vec![(String::new(), 0)];
        while let Some((prefix, depth)) = pending.pop() {
            if depth > 32 {
                bail!("The Yandex Disk folder is nested too deeply.");
            }
            for item in self.children(&format!("{folder}{prefix}"))? {
                let name = required(&item, "name")?;
                let path = format!("{prefix}/{name}");
                if item["type"] == "dir" {
                    pending.push((path, depth + 1));
                } else {
                    files.push(RemoteEntry {
                        path: path.trim_start_matches('/').to_owned(),
                        rev: required(&item, "md5")?.to_owned(),
                        size: item["size"].as_u64().unwrap_or_default(),
                    });
                }
            }
        }
        Ok(files)
    }

    fn download(&mut self, folder: &str, path: &str) -> Result<(Vec<u8>, String)> {
        ob_sync::check_relative_path(path)?;
        let path = format!("{folder}/{path}");
        let href = self.transfer_url("/download", &path, false)?;
        let mut response = self
            .agent
            .get(href)
            .call()
            .map_err(|_| anyhow::anyhow!("Could not download the Yandex Disk file."))?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(anyhow::Error::new(HttpFailure(status))
                .context("Could not download the Yandex Disk file."));
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()?;
        let revision = crate::gdrive::md5_hex(&bytes);
        Ok((bytes, revision))
    }

    fn upload(
        &mut self,
        folder: &str,
        path: &str,
        bytes: &[u8],
        mode: &WriteMode,
    ) -> Result<String> {
        ob_sync::check_relative_path(path)?;
        let mut parent = folder.to_owned();
        if let Some((dirs, _)) = path.rsplit_once('/') {
            for dir in dirs.split('/') {
                parent.push('/');
                parent.push_str(dir);
                self.mkdir(&parent)?;
            }
        }
        let path = format!("{folder}/{path}");
        let overwrite = matches!(mode, WriteMode::Update { .. });
        let href = self.transfer_url("/upload", &path, overwrite)?;
        if let WriteMode::Update { rev } = mode {
            let item = self.get("", &[("path", &path)])?;
            if item.as_ref().and_then(|value| value["md5"].as_str()) != Some(rev.as_str()) {
                return Err(WriteConflict.into());
            }
        }
        let response = self
            .agent
            .put(href)
            .send(bytes)
            .map_err(|_| anyhow::anyhow!("Could not upload the Yandex Disk file."))?;
        match response.status().as_u16() {
            201 | 202 => Ok(crate::gdrive::md5_hex(bytes)),
            409 | 412 => Err(WriteConflict.into()),
            status => Err(anyhow::Error::new(HttpFailure(status))
                .context("Could not upload the Yandex Disk file.")),
        }
    }
}
