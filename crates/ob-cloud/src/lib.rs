//! Cloud budgets for the Rust desktop and command-line clients.
//!
//! Dropbox, Google Drive, and Yandex Disk use their web APIs after an OAuth sign-in, so
//! neither needs its desktop client installed. A linked budget is kept as a *mirror*: a local
//! `.ynab4` folder the app opens like any other budget. [`sync`] then moves files between the
//! mirror and the cloud with the same engine the phone uses (`ob-sync`): the computer is one
//! more YNAB device, which uploads only its own diffs and device file.
//!
//! iCloud Drive needs no API on a Mac: it is a folder the system keeps in sync, so
//! [`icloud::budget_directory`] only says where to look, and the app opens budgets there as it
//! does budgets in a local Dropbox folder.

pub mod accounts;
pub mod dropbox;
pub mod gdrive;
pub mod icloud;
pub mod oauth;
pub mod yandex;

use anyhow::{bail, Context, Result};
use ob_format::DeviceIdentity;
use ob_sync::{RemoteEntry, WriteMode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub use oauth::SignInRequired;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    Dropbox,
    GoogleDrive,
    YandexDisk,
}

impl ProviderKind {
    pub fn id(self) -> &'static str {
        match self {
            ProviderKind::Dropbox => "dropbox",
            ProviderKind::GoogleDrive => "google-drive",
            ProviderKind::YandexDisk => "yandex-disk",
        }
    }

    pub fn budget_root(self) -> &'static str {
        match self {
            _ => "/jolly-budget",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ProviderKind::Dropbox => "Dropbox",
            ProviderKind::GoogleDrive => "Google Drive",
            ProviderKind::YandexDisk => "Yandex Disk",
        }
    }
}

/// A budget package found in the cloud. `id` survives renames where the provider has IDs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBudget {
    pub id: String,
    /// The package folder's name, `My Budget~1A2B3C4D.ynab4`.
    pub name: String,
}

/// The provider refused an upload because its "create only" or "replace this revision"
/// condition failed.
#[derive(Debug)]
pub struct WriteConflict;

impl std::fmt::Display for WriteConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The cloud file changed or already exists.")
    }
}

impl std::error::Error for WriteConflict {}

/// File storage that holds YNAB 4 budget packages. `folder` is a package as returned by
/// [`Provider::find_budgets`]; `path` is relative to it, `/`-separated.
pub trait Provider: Send {
    fn kind(&self) -> ProviderKind;
    /// Budgets in the provider’s default folder at the top of the storage (created if missing), plus any a
    /// Dropbox `.ynabSettings.yroot` lists.
    fn find_budgets(&mut self) -> Result<Vec<RemoteBudget>>;

    /// Resolve a package to the copy this app may write to.
    fn writable_budget_id(&mut self, folder: &str) -> Result<String> {
        Ok(folder.to_owned())
    }
    fn list_files(&mut self, folder: &str) -> Result<Vec<RemoteEntry>>;
    /// The file's bytes and revision.
    fn download(&mut self, folder: &str, path: &str) -> Result<(Vec<u8>, String)>;
    /// Writes the file and returns its new revision, or fails with [`WriteConflict`].
    fn upload(
        &mut self,
        folder: &str,
        path: &str,
        bytes: &[u8],
        mode: &WriteMode,
    ) -> Result<String>;
    /// Creates an empty budget package folder named `name` in the provider’s budget folder. Fails with
    /// [`BudgetExists`] if one with that name (in any case) is already there.
    fn create_budget_folder(&mut self, name: &str) -> Result<RemoteBudget>;
    /// Fills a folder just made by [`Provider::create_budget_folder`]. Providers can skip the
    /// per-file checks an existing folder needs.
    fn upload_new_files(&mut self, folder: &str, files: &[(String, Vec<u8>)]) -> Result<()> {
        for (path, bytes) in files {
            self.upload(folder, path, bytes, &WriteMode::Add)?;
        }
        Ok(())
    }
}

/// A budget with this name is already in the cloud budget folder.
#[derive(Debug)]
pub struct BudgetExists(pub String);

impl std::fmt::Display for BudgetExists {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "A budget named {} is already in the cloud budget folder. Open it from the cloud instead.",
            self.0
        )
    }
}

impl std::error::Error for BudgetExists {}

/// The files of a local budget package that belong in the cloud: `Budget.ymeta` and the data
/// folder. Backups (`*.y4backup`), hidden files and sync bookkeeping stay behind.
pub fn package_files(package: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let _lock = ob_format::package_lock();
    let loaded = ob_format::open(package)?;
    if !loaded.report.conflicts.is_empty() || !loaded.report.orphans.is_empty() {
        bail!("Resolve the budget's conflicts before uploading it.");
    }
    let data = loaded.meta.relative_data_folder_name.clone();
    ob_sync::check_relative_path(&data)?;
    let mut files = vec![(
        "Budget.ymeta".to_owned(),
        fs::read(package.join("Budget.ymeta"))?,
    )];
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) -> Result<()> {
        let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<std::io::Result<_>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                bail!("A file in the budget has a name that isn't valid text.");
            };
            if name.starts_with('.') {
                continue;
            }
            let path = format!("{prefix}/{name}");
            if entry.file_type()?.is_dir() {
                walk(&entry.path(), &path, out)?;
            } else {
                out.push((path, fs::read(entry.path())?));
            }
        }
        Ok(())
    }
    walk(&package.join(&data), &data, &mut files)?;
    Ok(files)
}

/// Uploads a budget to the cloud budget folder under its own folder name, then links it:
/// returns a mirror to open in its place. The budget uploaded is left as it was. It may be a
/// copy linked to another provider (moving a budget from Dropbox to Google Drive, say); this
/// computer keeps its device registration, which the upload carries along.
pub fn upload_budget(
    provider: &mut dyn Provider,
    package: &Path,
    cache: &Path,
    device: &DeviceIdentity,
) -> Result<(PathBuf, RemoteBudget)> {
    if let Some(link) = Link::read(package) {
        if link.provider == provider.kind() {
            bail!(
                "This budget is already synced with {}.",
                link.provider.name()
            );
        }
    }
    let name = package
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| n.to_lowercase().ends_with(".ynab4"))
        .context("The budget's folder name must end in .ynab4.")?
        .to_owned();
    let files = package_files(package)?;
    let budget = provider.create_budget_folder(&name)?;
    provider.upload_new_files(&budget.id, &files)?;
    let (mirror, _) = link(provider, &budget, cache, device)?;
    Ok((mirror, budget))
}

/// What a mirror is a copy of, kept in the mirror as `.ob-cloud.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub provider: ProviderKind,
    pub folder: String,
    pub name: String,
}

pub const LINK_FILE: &str = ".ob-cloud.json";

impl Link {
    pub fn read(mirror: &Path) -> Option<Link> {
        serde_json::from_slice(&fs::read(mirror.join(LINK_FILE)).ok()?).ok()
    }

    pub fn write(&self, mirror: &Path) -> Result<()> {
        fs::create_dir_all(mirror)?;
        let tmp = mirror.join(format!("{LINK_FILE}.partial"));
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, mirror.join(LINK_FILE))?;
        Ok(())
    }

    /// Where this budget's mirror lives under `cache`: one folder per provider and cloud
    /// folder, holding a package named like the cloud one.
    pub fn mirror(&self, cache: &Path) -> Result<PathBuf> {
        let name = &self.name;
        if name.is_empty()
            || name.starts_with('.')
            || name.contains(['/', '\\', '\0'])
            || !name.to_lowercase().ends_with(".ynab4")
        {
            bail!("{name:?} is not a budget folder name");
        }
        let digest = Sha256::digest(format!("{}\n{}", self.provider.id(), self.folder));
        let key: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
        Ok(cache.join(self.provider.id()).join(key).join(name))
    }
}

/// The outcome of one [`sync`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub downloaded: usize,
    pub uploaded: usize,
    /// Diffs that start after what this computer knows; they come on a later sync.
    pub waiting: usize,
    /// Why the budget is read-only here; nothing was uploaded.
    pub read_only: Option<String>,
}

/// Brings the mirror and the cloud up to date: queues diffs the app wrote, pulls other
/// devices' changes, registers this computer if needed, and uploads its own files.
pub fn sync(
    provider: &mut dyn Provider,
    folder: &str,
    mirror: &Path,
    device: &DeviceIdentity,
) -> Result<SyncReport> {
    // Keep using the original mirror (and its pending writes) after retargeting Dropbox.
    let existing_link = Link::read(mirror)
        .filter(|link| link.provider == ProviderKind::Dropbox && provider.kind() == link.provider);
    let current = existing_link
        .as_ref()
        .map_or(folder, |link| link.folder.as_str());
    let destination = provider.writable_budget_id(current)?;
    let folder = destination.as_str();
    let mut migrated_link = existing_link.filter(|link| link.folder != destination);
    fs::create_dir_all(mirror)?;
    ob_sync::collect_local_changes(mirror)?;
    let mut report = SyncReport::default();
    for attempt in 0..2 {
        pull(provider, folder, mirror, &mut report)?;
        if let Some(mut link) = migrated_link.take() {
            link.folder = destination.clone();
            link.write(mirror)?;
        }
        let status = ob_sync::status(mirror, &device.guid)?;
        if status.read_only.is_some() {
            report.read_only = status.message;
            return Ok(report);
        }
        if !status.registered {
            ob_sync::register(mirror, device.clone())?;
        }
        ob_sync::advertise(mirror, device.clone())?;
        match push(provider, folder, mirror, &mut report)? {
            Pushed::Done => return Ok(report),
            // Another device registered the same short ID first; pull its file and take the
            // next free one.
            Pushed::Retry if attempt == 0 => continue,
            Pushed::Retry => bail!("Could not register this computer with the cloud budget."),
            Pushed::ReadOnly(message) => {
                report.read_only = Some(message);
                return Ok(report);
            }
        }
    }
    Ok(report)
}

fn pull(
    provider: &mut dyn Provider,
    folder: &str,
    mirror: &Path,
    report: &mut SyncReport,
) -> Result<()> {
    let staging = mirror
        .parent()
        .context("The budget mirror has no parent folder")?
        .join(".downloads");
    fs::create_dir_all(&staging)?;
    for _ in 0..12 {
        let listing = provider.list_files(folder)?;
        let plan = ob_sync::plan_pull(mirror, &listing)?;
        report.waiting = plan.deferred.len();
        if plan.downloads.is_empty() {
            return Ok(());
        }
        for path in plan.downloads {
            let (bytes, rev) = provider.download(folder, &path)?;
            let temporary = staging.join(uuid::Uuid::new_v4().to_string());
            fs::write(&temporary, &bytes)?;
            let stored = ob_sync::store_download(mirror, &path, &rev, &temporary);
            let _ = fs::remove_file(&temporary);
            stored?;
            report.downloaded += 1;
        }
    }
    bail!("The cloud budget kept changing while it downloaded. Try again.")
}

enum Pushed {
    Done,
    Retry,
    ReadOnly(String),
}

fn push(
    provider: &mut dyn Provider,
    folder: &str,
    mirror: &Path,
    report: &mut SyncReport,
) -> Result<Pushed> {
    for upload in ob_sync::plan_push(mirror)? {
        let bytes = fs::read(mirror.join(&upload.path))
            .with_context(|| format!("reading {}", upload.path))?;
        match provider.upload(folder, &upload.path, &bytes, &upload.mode) {
            Ok(rev) => {
                ob_sync::record_upload(mirror, &upload.path, &rev)?;
                report.uploaded += 1;
            }
            Err(error) if error.is::<WriteConflict>() => {
                let problem = ob_sync::record_conflict(mirror, &upload.path)?;
                let state = ob_sync::SyncState::load(mirror)?;
                return Ok(if state.problem.is_none() {
                    Pushed::Retry
                } else {
                    Pushed::ReadOnly(problem.message())
                });
            }
            Err(error) => return Err(error),
        }
    }
    Ok(Pushed::Done)
}

/// Pulls a budget into a fresh mirror under `cache`, registers this computer and records the
/// link. Returns the mirror to open.
pub fn link(
    provider: &mut dyn Provider,
    budget: &RemoteBudget,
    cache: &Path,
    device: &DeviceIdentity,
) -> Result<(PathBuf, SyncReport)> {
    let link = Link {
        provider: provider.kind(),
        folder: provider.writable_budget_id(&budget.id)?,
        name: budget.name.clone(),
    };
    let mirror = link.mirror(cache)?;
    let report = sync(provider, &link.folder, &mirror, device)?;
    link.write(&mirror)?;
    Ok((mirror, report))
}

#[cfg(test)]
mod tests;
