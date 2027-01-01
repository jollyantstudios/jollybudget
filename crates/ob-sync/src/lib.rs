//! Cloud sync for YNAB 4 budget packages, independent of the storage provider.
//!
//! A phone keeps a *mirror*: a local folder shaped like the `.ynab4` package that holds only
//! the files it needs. This crate decides which remote files to fetch, applies YNAB's safety
//! rules, and lists the files to upload after an edit. The caller does the network work
//! through its storage adapter, so
//! a provider only has to list a folder tree, download a file, and upload one with
//! "create only" or "replace this revision" semantics.
//!
//! The rules, which keep budgets compatible with YNAB 4 and YNAB Classic:
//!
//! * Each budget is `Budget.ymeta` plus a data folder named in it. Devices register a
//!   `devices/<short id>.ydevice` file and write only into their own `<device GUID>/` folder.
//! * A new phone starts from the `Budget.yfull` of a device whose file advertises it, then
//!   "catches up" by importing diffs. A diff is imported once local knowledge dominates its
//!   start version; one that starts later waits for the diffs before it.
//! * Dropbox "conflicted copy" files are skipped.
//! * If the format is newer than supported, if this device's file was changed by another
//!   device, or if its slot now belongs to another GUID, the budget turns read-only until the
//!   device registers again.
//! * Changes that can no longer be uploaded (the budget moved to a new data folder) are kept
//!   in `lost+found/` rather than dropped.

use anyhow::{bail, Context, Result};
use ob_format::{DeviceIdentity, Editor, SaveReport};
use ob_model::VersionVector;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Sync bookkeeping inside the mirror. The package loader ignores files at the package root.
pub const STATE_FILE: &str = ".ob-sync.json";

/// The newest `Budget.ymeta` format major version this reader handles. YNAB 4.3.857 writes
/// "2" (Test 52); older budgets say "1.2".
pub const SUPPORTED_FORMAT_MAJOR: u32 = 2;

/// Where YNAB Classic keeps changes it could not upload.
pub const LOST_AND_FOUND: &str = "lost+found";

/// A file in the remote package, with a path relative to the package folder
/// (`data1~DB3EA1D2/devices/A.ydevice`) and the provider's opaque revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteEntry {
    pub path: String,
    pub rev: String,
    #[serde(default)]
    pub size: u64,
}

/// How a file must be written remotely.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum WriteMode {
    /// Fail if a file already exists at the path.
    Add,
    /// Fail unless the remote file is still at this revision.
    Update { rev: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    pub path: String,
    #[serde(flatten)]
    pub mode: WriteMode,
}

/// Why the budget is read-only on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "camelCase")]
pub enum ReadOnly {
    /// `Budget.ymeta` names a newer format.
    NewerFormat { version: String },
    /// Another device now owns this device's short ID.
    DeviceTaken { short_id: String },
    /// This device's file was changed by someone else (for example a restored copy of the
    /// phone using the same identity).
    DeviceChanged { short_id: String },
    /// This device's file disappeared from the cloud.
    DeviceRemoved { short_id: String },
    /// A file this device writes already exists remotely with other content.
    UploadConflict { path: String },
    /// The merged budget has edits that could not be placed.
    Conflicts,
}

impl ReadOnly {
    pub fn message(&self) -> String {
        match self {
            ReadOnly::NewerFormat { version } => format!(
                "This budget was saved in format {version}, which is newer than this app reads. It stays read-only."
            ),
            ReadOnly::DeviceTaken { .. } | ReadOnly::DeviceChanged { .. } | ReadOnly::DeviceRemoved { .. } => {
                "Another device has changed this phone's registration. Register this phone again to keep editing.".into()
            }
            ReadOnly::UploadConflict { .. } => {
                "A change from this phone already exists in the cloud with different contents. Register this phone again to keep editing.".into()
            }
            ReadOnly::Conflicts => {
                "This budget has changes that could not be merged. Open it in YNAB 4 on a computer first.".into()
            }
        }
    }

    /// True if registering again (with a fresh device GUID) clears the problem.
    pub fn needs_reregistration(&self) -> bool {
        !matches!(self, ReadOnly::NewerFormat { .. } | ReadOnly::Conflicts)
    }
}

/// This device's registration in the current data folder.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registration {
    pub guid: String,
    pub short_id: String,
    /// The knowledge in the device file as this device last wrote it.
    pub knowledge: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    /// Local files and the remote revision they match.
    pub revs: BTreeMap<String, String>,
    pub data_folder: Option<String>,
    pub device: Option<Registration>,
    /// Files waiting to be uploaded, oldest first.
    pub pending: Vec<String>,
    pub problem: Option<ReadOnly>,
}

impl SyncState {
    pub fn load(mirror: &Path) -> Result<Self> {
        let path = mirror.join(STATE_FILE);
        if !path.exists() {
            return Ok(SyncState::default());
        }
        let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_slice(&bytes).context("The sync state is damaged")
    }

    pub fn save(&self, mirror: &Path) -> Result<()> {
        fs::create_dir_all(mirror)?;
        let tmp = mirror.join(format!(".{STATE_FILE}.partial"));
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&tmp, mirror.join(STATE_FILE))?;
        Ok(())
    }

    fn add_pending(&mut self, path: String) {
        if !self.pending.contains(&path) {
            self.pending.push(path);
        }
    }
}

/// The next step of a pull. Call [`plan_pull`] again after storing the downloads; it is
/// finished when `downloads` is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullPlan {
    pub downloads: Vec<String>,
    /// Diffs that start after what this device knows (another device may still be uploading
    /// the ones before them). They are fetched on a later pull.
    pub deferred: Vec<String>,
    /// The budget moved to a new data folder and the mirror started over.
    pub reset: bool,
}

/// What a remote path is, by its place in the package.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind<'a> {
    Meta,
    Device {
        data: &'a str,
        short_id: &'a str,
    },
    Snapshot {
        data: &'a str,
        guid: &'a str,
    },
    Diff {
        data: &'a str,
        guid: &'a str,
        stem: &'a str,
    },
    LostAndFound,
    Other,
}

fn kind(path: &str) -> Kind<'_> {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["Budget.ymeta"] => Kind::Meta,
        [LOST_AND_FOUND, _] => Kind::LostAndFound,
        [data, "devices", file] => match file.strip_suffix(".ydevice") {
            Some(short_id) if !short_id.is_empty() => Kind::Device { data, short_id },
            _ => Kind::Other,
        },
        [data, guid, "Budget.yfull"] => Kind::Snapshot { data, guid },
        [data, guid, file] => match file.strip_suffix(".ydiff") {
            Some(stem) => Kind::Diff { data, guid, stem },
            None => Kind::Other,
        },
        _ => Kind::Other,
    }
}

/// Dropbox renames clashing uploads "... (Alex's conflicted copy 2026-11-29).ydiff"; YNAB
/// skips them.
pub fn is_conflicted_copy(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|name| name.to_lowercase().contains("conflicted"))
}

/// Accepts only plain relative paths: no root, `..`, backslashes or control characters.
pub fn check_relative_path(path: &str) -> Result<()> {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
        || !Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        bail!("Unsafe path in the cloud budget: {path:?}");
    }
    Ok(())
}

/// `A-88,B-122_B-123` as start and end versions.
fn diff_versions(stem: &str) -> Option<(VersionVector, VersionVector)> {
    let (start, end) = stem.split_once('_')?;
    Some((start.parse().ok()?, end.parse().ok()?))
}

fn sum(v: &VersionVector) -> u64 {
    v.iter().map(|(_, c)| c).sum()
}

fn read_json(path: &Path) -> Result<serde_json::Value> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
}

fn local_meta(mirror: &Path) -> Result<ob_format::YMeta> {
    serde_json::from_value(read_json(&mirror.join("Budget.ymeta"))?)
        .context("Budget.ymeta does not name a data folder")
}

fn local_devices(mirror: &Path, data: &str) -> Result<Vec<ob_format::Device>> {
    let dir = mirror.join(data).join("devices");
    let mut devices = Vec::new();
    if dir.is_dir() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|x| x == "ydevice") {
                devices.push(serde_json::from_value(read_json(&path)?)?);
            }
        }
    }
    devices.sort_by(|a: &ob_format::Device, b| a.short_device_id.cmp(&b.short_device_id));
    Ok(devices)
}

fn has_snapshot(mirror: &Path, data: &str) -> Result<bool> {
    let dir = mirror.join(data);
    if !dir.is_dir() {
        return Ok(false);
    }
    for entry in fs::read_dir(&dir)? {
        if entry?.path().join("Budget.yfull").is_file() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn device_path(data: &str, short_id: &str) -> String {
    format!("{data}/devices/{short_id}.ydevice")
}

/// Moves pending diffs out of an abandoned data folder into `lost+found/` and removes the
/// rest of the old mirror data.
fn reset_data_folder(mirror: &Path, state: &mut SyncState, data: &str) -> Result<()> {
    if let Some(old) = state.data_folder.clone() {
        let prefix = format!("{old}/");
        let mut pending = Vec::new();
        for path in std::mem::take(&mut state.pending) {
            match kind(&path) {
                Kind::Diff { .. } if path.starts_with(&prefix) => {
                    let name = path.rsplit('/').next().unwrap_or_default();
                    let kept = format!("{LOST_AND_FOUND}/{old}-{name}");
                    fs::create_dir_all(mirror.join(LOST_AND_FOUND))?;
                    fs::rename(mirror.join(&path), mirror.join(&kept))?;
                    pending.push(kept);
                }
                Kind::LostAndFound => pending.push(path),
                _ => {}
            }
        }
        state.pending = pending;
        state.revs.retain(|path, _| !path.starts_with(&prefix));
        let old_dir = mirror.join(&old);
        if old_dir.is_dir() {
            fs::remove_dir_all(&old_dir)?;
        }
    }
    state.data_folder = Some(data.to_owned());
    state.device = None;
    state.problem = None;
    Ok(())
}

/// Picks the snapshot to start from: the advertised `Budget.yfull` with the most knowledge.
fn choose_snapshot(
    listing: &BTreeMap<&str, &RemoteEntry>,
    devices: &[ob_format::Device],
    data: &str,
) -> Option<String> {
    let mut best: Option<(String, VersionVector)> = None;
    for device in devices {
        let Some(k) = device.knowledge_in_full_budget_file.clone() else {
            continue;
        };
        let path = format!("{data}/{}/Budget.yfull", device.device_guid);
        if !listing.contains_key(path.as_str()) {
            continue;
        }
        let better = match &best {
            None => true,
            Some((_, b)) => k.strictly_dominates(b) || (!b.dominates(&k) && sum(&k) > sum(b)),
        };
        if better {
            best = Some((path, k));
        }
    }
    best.map(|(p, _)| p).or_else(|| {
        // No device advertises its snapshot: take the largest one there is.
        listing
            .values()
            .filter(|e| matches!(kind(&e.path), Kind::Snapshot { data: d, .. } if d == data))
            .max_by_key(|e| e.size)
            .map(|e| e.path.clone())
    })
}

/// Decides the next files to download. `listing` is every file under the remote package.
pub fn plan_pull(mirror: &Path, listing: &[RemoteEntry]) -> Result<PullPlan> {
    let _lock = ob_format::package_lock();
    plan_pull_unlocked(mirror, listing)
}

// Callers relist and replan after installing each batch. Metadata selects
// the active generation, and device files describe the snapshot and knowledge
// that later stages need. A single listing can include several generations.
fn plan_pull_unlocked(mirror: &Path, listing: &[RemoteEntry]) -> Result<PullPlan> {
    let mut state = SyncState::load(mirror)?;
    let remote: BTreeMap<&str, &RemoteEntry> = listing
        .iter()
        .filter(|e| check_relative_path(&e.path).is_ok() && !is_conflicted_copy(&e.path))
        .map(|e| (e.path.as_str(), e))
        .collect();
    let stale = |state: &SyncState, path: &str, rev: &str| {
        state.revs.get(path).map(String::as_str) != Some(rev) || !mirror.join(path).is_file()
    };

    // 1. Budget.ymeta, which names the data folder.
    let meta = remote
        .get("Budget.ymeta")
        .context("The cloud folder is not a YNAB 4 budget (Budget.ymeta is missing).")?;
    if stale(&state, &meta.path, &meta.rev) {
        return Ok(PullPlan {
            downloads: vec![meta.path.clone()],
            ..PullPlan::default()
        });
    }
    let data = local_meta(mirror)?.relative_data_folder_name;
    check_relative_path(&data)?;
    if data.contains('/') {
        bail!("Budget.ymeta names a nested data folder: {data:?}");
    }
    let mut plan = PullPlan::default();
    if state.data_folder.as_deref() != Some(data.as_str()) {
        plan.reset = state.data_folder.is_some();
        reset_data_folder(mirror, &mut state, &data)?;
        fs::create_dir_all(mirror.join(&data).join("devices"))?;
        state.save(mirror)?;
    }

    // 2. Every device file that changed.
    let devices: Vec<&RemoteEntry> = remote
        .values()
        .copied()
        .filter(|e| matches!(kind(&e.path), Kind::Device { data: d, .. } if d == data))
        .collect();
    let own = state
        .device
        .as_ref()
        .map(|r| device_path(&data, &r.short_id));
    plan.downloads = devices
        .iter()
        .filter(|e| stale(&state, &e.path, &e.rev))
        // Don't overwrite this device's own file while an upload of it is waiting; the
        // upload's revision check reports the clash instead.
        .filter(|e| !(Some(&e.path) == own.as_ref() && state.pending.contains(&e.path)))
        .map(|e| e.path.clone())
        .collect();
    if let (Some(reg), Some(own)) = (&state.device, &own) {
        // Another device rewrote this device's file while a change to it waits here: stop
        // before the waiting diffs go up stamped with a short ID someone else is using.
        let changed = state.pending.contains(own)
            && remote
                .get(own.as_str())
                .zip(state.revs.get(own))
                .is_some_and(|(entry, rev)| entry.rev != *rev);
        if changed && state.problem.is_none() {
            state.problem = Some(ReadOnly::DeviceChanged {
                short_id: reg.short_id.clone(),
            });
            state.save(mirror)?;
        }
        let uploaded = state.revs.contains_key(own);
        if uploaded && !remote.contains_key(own.as_str()) && state.problem.is_none() {
            state.problem = Some(ReadOnly::DeviceRemoved {
                short_id: reg.short_id.clone(),
            });
            state.save(mirror)?;
        }
    }
    if !plan.downloads.is_empty() {
        return Ok(plan);
    }

    // 3. A snapshot to start from.
    if !has_snapshot(mirror, &data)? {
        let snapshot = choose_snapshot(&remote, &local_devices(mirror, &data)?, &data)
            .context("The cloud budget has no full budget file to start from.")?;
        plan.downloads.push(snapshot);
        return Ok(plan);
    }

    // 4. Diffs this device doesn't know yet, in an order it can apply.
    let mut knowledge = ob_format::open(mirror)?.knowledge;
    let mut candidates: Vec<(&RemoteEntry, VersionVector, VersionVector)> = remote
        .values()
        .filter_map(|e| match kind(&e.path) {
            Kind::Diff { data: d, stem, .. } if d == data => {
                let (start, end) = diff_versions(stem)?;
                Some((*e, start, end))
            }
            _ => None,
        })
        .filter(|(e, _, end)| stale(&state, &e.path, &e.rev) && !knowledge.dominates(end))
        .collect();
    candidates.sort_by_key(|(e, start, end)| (sum(start), sum(end), e.path.clone()));
    loop {
        let before = plan.downloads.len();
        candidates.retain(|(e, start, end)| {
            if knowledge.dominates(start) {
                knowledge.merge(end);
                plan.downloads.push(e.path.clone());
                false
            } else {
                true
            }
        });
        if plan.downloads.len() == before {
            break;
        }
    }
    plan.deferred = candidates
        .into_iter()
        .map(|(e, _, _)| e.path.clone())
        .collect();
    Ok(plan)
}

/// Puts a downloaded file into the mirror and records its revision. `source` is moved.
pub fn store_download(mirror: &Path, path: &str, rev: &str, source: &Path) -> Result<()> {
    let _lock = ob_format::package_lock();
    store_download_unlocked(mirror, path, rev, source)
}

fn store_download_unlocked(mirror: &Path, path: &str, rev: &str, source: &Path) -> Result<()> {
    check_relative_path(path)?;
    let mut state = SyncState::load(mirror)?;
    match kind(path) {
        Kind::Meta => {}
        Kind::Device { data, .. } | Kind::Snapshot { data, .. } | Kind::Diff { data, .. }
            if state.data_folder.as_deref() == Some(data) => {}
        _ => bail!("{path} is not a file this budget downloads"),
    }
    if state.pending.iter().any(|p| p == path) {
        bail!("{path} has changes waiting to upload");
    }
    let value = read_json(source)?;
    if !value.is_object() {
        bail!("{path} is not a JSON object");
    }
    let target = mirror.join(path);
    fs::create_dir_all(target.parent().expect("relative path has a parent"))?;
    if fs::rename(source, &target).is_err() {
        fs::copy(source, &target)?;
        fs::remove_file(source)?;
    }
    state.revs.insert(path.to_owned(), rev.to_owned());
    state.save(mirror)
}

/// The budget's sync state after a pull, adopting an existing registration for `guid`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub registered: bool,
    pub short_id: Option<String>,
    pub knowledge: String,
    pub pending: usize,
    pub read_only: Option<ReadOnly>,
    pub message: Option<String>,
}

pub fn status(mirror: &Path, guid: &str) -> Result<Status> {
    let _lock = ob_format::package_lock();
    status_unlocked(mirror, guid)
}

fn status_unlocked(mirror: &Path, guid: &str) -> Result<Status> {
    let mut state = SyncState::load(mirror)?;
    let meta = local_meta(mirror)?;
    let data = meta.relative_data_folder_name.clone();
    let loaded = ob_format::open(mirror)?;
    let devices = local_devices(mirror, &data)?;

    if state.device.is_none() && state.problem.is_none() {
        // The device GUID outlives the app, so a reinstalled
        // phone finds its old slot again.
        if let Some(d) = devices
            .iter()
            .find(|d| d.device_guid.eq_ignore_ascii_case(guid))
        {
            state.device = Some(Registration {
                guid: d.device_guid.clone(),
                short_id: d.short_device_id.clone(),
                knowledge: d.knowledge.clone().unwrap_or_default().to_string(),
            });
        }
    }
    if let (Some(reg), None) = (state.device.clone(), &state.problem) {
        let own = device_path(&data, &reg.short_id);
        let waiting = state.pending.contains(&own);
        match devices.iter().find(|d| d.short_device_id == reg.short_id) {
            Some(d) if !d.device_guid.eq_ignore_ascii_case(&reg.guid) => {
                state.problem = Some(ReadOnly::DeviceTaken {
                    short_id: reg.short_id.clone(),
                });
            }
            Some(d)
                if !waiting
                    && d.knowledge.clone().unwrap_or_default().to_string() != reg.knowledge =>
            {
                state.problem = Some(ReadOnly::DeviceChanged {
                    short_id: reg.short_id.clone(),
                });
            }
            _ => {}
        }
    }
    state.save(mirror)?;

    let format = meta.format_version.clone().unwrap_or_else(|| "1.2".into());
    let major: u32 = format
        .split('.')
        .next()
        .and_then(|m| m.trim().parse().ok())
        .unwrap_or(u32::MAX);
    let read_only = if major > SUPPORTED_FORMAT_MAJOR {
        Some(ReadOnly::NewerFormat { version: format })
    } else if let Some(problem) = state.problem.clone() {
        Some(problem)
    } else if !loaded.report.conflicts.is_empty() || !loaded.report.orphans.is_empty() {
        Some(ReadOnly::Conflicts)
    } else {
        None
    };
    Ok(Status {
        registered: state.device.is_some(),
        short_id: state.device.as_ref().map(|r| r.short_id.clone()),
        knowledge: loaded.knowledge.to_string(),
        pending: state.pending.len(),
        message: read_only.as_ref().map(ReadOnly::message),
        read_only,
    })
}

fn relative(mirror: &Path, path: &Path) -> Result<String> {
    let rel = path
        .strip_prefix(mirror)
        .context("The editor wrote outside the mirror")?;
    let text = rel
        .components()
        .map(|c| c.as_os_str().to_str().context("Non-UTF-8 path"))
        .collect::<Result<Vec<_>>>()?
        .join("/");
    check_relative_path(&text)?;
    Ok(text)
}

fn writable(mirror: &Path, guid: &str) -> Result<SyncState> {
    let status = status_unlocked(mirror, guid)?;
    if let Some(problem) = status.read_only {
        bail!("{}", problem.message());
    }
    SyncState::load(mirror)
}

/// Registers this device in the cloud budget. Upload the returned files with [`plan_push`].
pub fn register(mirror: &Path, device: DeviceIdentity) -> Result<String> {
    let _lock = ob_format::package_lock();
    register_unlocked(mirror, device)
}

fn register_unlocked(mirror: &Path, device: DeviceIdentity) -> Result<String> {
    let mut state = writable(mirror, &device.guid)?;
    if let Some(reg) = &state.device {
        return Ok(reg.short_id.clone());
    }
    let editor = Editor::open(mirror, device.clone())?;
    let file = editor.register_device()?;
    let short_id = editor.short_device_id().to_owned();
    state.device = Some(Registration {
        guid: device.guid,
        short_id: short_id.clone(),
        knowledge: editor.loaded().knowledge.to_string(),
    });
    state.add_pending(relative(mirror, &file)?);
    state.save(mirror)?;
    Ok(short_id)
}

/// Opens the mirror for editing as `device`. Refuses while the budget is read-only, and
/// until this device's registration has reached the cloud: a diff stamped with a short ID
/// another device also claimed would mix two devices' versions.
pub fn open_editor(mirror: &Path, device: DeviceIdentity) -> Result<Editor> {
    let _lock = ob_format::package_lock();
    let state = writable(mirror, &device.guid)?;
    let data = state
        .data_folder
        .as_deref()
        .context("Pull the budget first")?;
    match &state.device {
        Some(reg)
            if reg.guid.eq_ignore_ascii_case(&device.guid)
                && state.revs.contains_key(&device_path(data, &reg.short_id)) => {}
        _ => bail!("Register this device with the cloud budget before editing."),
    }
    Ok(Editor::open(mirror, device)?)
}

/// Saves an editor opened with [`open_editor`] and queues its files for upload.
pub fn save(mirror: &Path, editor: Editor) -> Result<Option<SaveReport>> {
    let guid = editor.device().guid.clone();
    let mut state = SyncState::load(mirror)?;
    let Some(report) = editor.save()? else {
        return Ok(None);
    };
    state.add_pending(relative(mirror, &report.diff_path)?);
    state.add_pending(relative(mirror, &report.device_file)?);
    state.device = Some(Registration {
        guid,
        short_id: report.short_device_id.clone(),
        knowledge: report.end.to_string(),
    });
    state.save(mirror)?;
    Ok(Some(report))
}

/// After a pull, updates this device's file to advertise everything it now knows.
pub fn advertise(mirror: &Path, device: DeviceIdentity) -> Result<bool> {
    let _lock = ob_format::package_lock();
    advertise_unlocked(mirror, device)
}

fn advertise_unlocked(mirror: &Path, device: DeviceIdentity) -> Result<bool> {
    let Ok(mut state) = writable(mirror, &device.guid) else {
        return Ok(false);
    };
    if state.device.is_none() {
        return Ok(false);
    }
    let editor = Editor::open(mirror, device)?;
    let Some(file) = editor.advertise_knowledge()? else {
        return Ok(false);
    };
    if let Some(reg) = &mut state.device {
        reg.knowledge = editor.loaded().knowledge.to_string();
    }
    state.add_pending(relative(mirror, &file)?);
    state.save(mirror)?;
    Ok(true)
}

/// Queues diffs this device's own editor wrote straight into the mirror, as the desktop app's
/// editor does, plus the device file that now advertises them. Returns how many diffs were
/// found. Diffs are found only in this registered device's folder.
pub fn collect_local_changes(mirror: &Path) -> Result<usize> {
    let _lock = ob_format::package_lock();
    let mut state = SyncState::load(mirror)?;
    let (Some(data), Some(reg)) = (state.data_folder.clone(), state.device.clone()) else {
        return Ok(0);
    };
    let folder = mirror.join(&data).join(&reg.guid);
    let mut found = Vec::new();
    if folder.is_dir() {
        for entry in fs::read_dir(&folder)? {
            let name = entry?.file_name();
            let Some(name) = name.to_str() else { continue };
            if !name.ends_with(".ydiff") {
                continue;
            }
            let path = format!("{data}/{}/{name}", reg.guid);
            if !state.revs.contains_key(&path) && !state.pending.contains(&path) {
                found.push(path);
            }
        }
    }
    if found.is_empty() {
        return Ok(0);
    }
    found.sort_by_key(|path| {
        diff_versions(
            path.rsplit('/')
                .next()
                .unwrap_or_default()
                .trim_end_matches(".ydiff"),
        )
        .map(|(start, _)| sum(&start))
        .unwrap_or(u64::MAX)
    });
    let count = found.len();
    for path in found {
        state.add_pending(path);
    }
    let device = device_path(&data, &reg.short_id);
    if mirror.join(&device).is_file() {
        let value = read_json(&mirror.join(&device))?;
        if let (Some(knowledge), Some(reg)) = (value["knowledge"].as_str(), &mut state.device) {
            reg.knowledge = knowledge.to_owned();
        }
        state.add_pending(device);
    }
    state.save(mirror)?;
    Ok(count)
}

/// Files to upload, diffs before the device file that advertises them.
pub fn plan_push(mirror: &Path) -> Result<Vec<Upload>> {
    let _lock = ob_format::package_lock();
    plan_push_unlocked(mirror)
}

fn plan_push_unlocked(mirror: &Path) -> Result<Vec<Upload>> {
    let state = SyncState::load(mirror)?;
    let mut uploads: Vec<Upload> = state
        .pending
        .iter()
        .map(|path| Upload {
            path: path.clone(),
            mode: match (kind(path), state.revs.get(path)) {
                (Kind::Device { .. }, Some(rev)) => WriteMode::Update { rev: rev.clone() },
                _ => WriteMode::Add,
            },
        })
        .collect();
    // A registration (a device file not yet in the cloud) goes first: it claims the short
    // ID. An update goes last, after the diffs it advertises.
    uploads.sort_by_key(|u| match (kind(&u.path), &u.mode) {
        (Kind::Device { .. }, WriteMode::Add) => 0,
        (Kind::Device { .. }, WriteMode::Update { .. }) => 2,
        _ => 1,
    });
    Ok(uploads)
}

/// Records a finished upload and the revision the provider gave it.
pub fn record_upload(mirror: &Path, path: &str, rev: &str) -> Result<()> {
    let _lock = ob_format::package_lock();
    record_upload_unlocked(mirror, path, rev)
}

fn record_upload_unlocked(mirror: &Path, path: &str, rev: &str) -> Result<()> {
    let mut state = SyncState::load(mirror)?;
    if !state.pending.iter().any(|p| p == path) {
        bail!("{path} was not waiting to upload");
    }
    state.pending.retain(|p| p != path);
    state.revs.insert(path.to_owned(), rev.to_owned());
    state.save(mirror)
}

/// Records that the provider refused an upload because the remote file exists or changed.
pub fn record_conflict(mirror: &Path, path: &str) -> Result<ReadOnly> {
    let _lock = ob_format::package_lock();
    record_conflict_unlocked(mirror, path)
}

fn record_conflict_unlocked(mirror: &Path, path: &str) -> Result<ReadOnly> {
    let mut state = SyncState::load(mirror)?;
    let problem = match (kind(path), &state.device) {
        (Kind::Device { short_id, .. }, Some(_)) if !state.revs.contains_key(path) => {
            // Another device registered the same short ID first: forget this registration
            // and pull again; the next registration takes the next free ID.
            let short_id = short_id.to_owned();
            state.pending.retain(|p| p != path);
            keep_unsent(mirror, &mut state)?;
            state.device = None;
            fs::remove_file(mirror.join(path)).ok();
            state.save(mirror)?;
            return Ok(ReadOnly::DeviceTaken { short_id });
        }
        (Kind::Device { short_id, .. }, _) => ReadOnly::DeviceChanged {
            short_id: short_id.to_owned(),
        },
        _ => ReadOnly::UploadConflict {
            path: path.to_owned(),
        },
    };
    state.problem = Some(problem.clone());
    state.save(mirror)?;
    Ok(problem)
}

/// Starts over with a new device identity after the budget turned read-only because of
/// this device's registration. Unsent changes move to `lost+found/`.
pub fn reset_registration(mirror: &Path) -> Result<()> {
    let _lock = ob_format::package_lock();
    reset_registration_unlocked(mirror)
}

fn reset_registration_unlocked(mirror: &Path) -> Result<()> {
    let mut state = SyncState::load(mirror)?;
    if state
        .problem
        .as_ref()
        .is_some_and(|p| !p.needs_reregistration())
    {
        bail!("Registering again does not fix this problem.");
    }
    keep_unsent(mirror, &mut state)?;
    state.device = None;
    state.problem = None;
    state.save(mirror)
}

/// Moves this device's unsent diffs to `lost+found/` (still queued for upload there) and
/// drops unsent device-file changes, so the cloud's version comes back on the next pull.
fn keep_unsent(mirror: &Path, state: &mut SyncState) -> Result<()> {
    let data = state.data_folder.clone().context("No data folder yet")?;
    let mut pending = Vec::new();
    for path in std::mem::take(&mut state.pending) {
        match kind(&path) {
            Kind::Diff { .. } => {
                let name = path.rsplit('/').next().unwrap_or_default();
                let kept = format!("{LOST_AND_FOUND}/{data}-{name}");
                fs::create_dir_all(mirror.join(LOST_AND_FOUND))?;
                fs::rename(mirror.join(&path), mirror.join(&kept))?;
                pending.push(kept);
            }
            Kind::LostAndFound => pending.push(path),
            Kind::Device { .. } => {
                state.revs.remove(&path);
            }
            _ => {}
        }
    }
    state.pending = pending;
    Ok(())
}

/// Budgets listed in Dropbox's `/.ynabSettings.yroot`, as paths from the Dropbox root.
pub fn parse_yroot(text: &str) -> Result<(Vec<String>, Option<String>)> {
    let value: serde_json::Value =
        serde_json::from_str(text).context("The YNAB settings file is not JSON")?;
    let known = value["relativeKnownBudgets"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str())
                .map(|p| p.trim_matches('/').to_owned())
                .filter(|p| p.to_lowercase().ends_with(".ynab4"))
                .filter(|p| check_relative_path(p).is_ok())
                .collect()
        })
        .unwrap_or_default();
    let folder = value["relativeDefaultBudgetsFolder"]
        .as_str()
        .map(|p| p.trim_matches('/').to_owned())
        .filter(|p| check_relative_path(p).is_ok());
    Ok((known, folder))
}

/// The mirror folder for a budget, under a provider-specific cache folder.
pub fn mirror_path(cache: &Path, provider: &str, budget_id: &str) -> Result<PathBuf> {
    for part in [provider, budget_id] {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            bail!("Invalid sync folder name {part:?}");
        }
    }
    Ok(cache.join(provider).join(budget_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_package_paths() {
        assert_eq!(kind("Budget.ymeta"), Kind::Meta);
        assert_eq!(
            kind("data1~X/devices/B.ydevice"),
            Kind::Device {
                data: "data1~X",
                short_id: "B"
            }
        );
        assert_eq!(
            kind("data1~X/G/A-1_B-2.ydiff"),
            Kind::Diff {
                data: "data1~X",
                guid: "G",
                stem: "A-1_B-2"
            }
        );
        assert_eq!(kind("Backup_x.y4backup"), Kind::Other);
        assert!(is_conflicted_copy(
            "d/G/A-1_A-2 (Alex's conflicted copy 2026-11-29).ydiff"
        ));
        assert!(check_relative_path("../x").is_err());
        assert!(check_relative_path("a//b").is_err());
        assert!(check_relative_path("/a").is_err());
    }

    #[test]
    fn reads_yroot() {
        let (known, folder) = parse_yroot(
            r#"{"relativeKnownBudgets":["YNAB/My Budget~1.ynab4","/x/../y.ynab4","notes"],"relativeDefaultBudgetsFolder":"YNAB"}"#,
        )
        .unwrap();
        assert_eq!(known, ["YNAB/My Budget~1.ynab4"]);
        assert_eq!(folder.as_deref(), Some("YNAB"));
    }
}
