//! Opening a `.ynab4` package and merging its snapshot with pending diffs.

//! The loader produces both a typed budget for calculations and a merged JSON tree
//! for round-tripping legacy fields. The load report records conflicts and orphaned
//! children separately so callers can decide whether to accept the result.

use crate::Error;
use crate::store::{Conflict, Store};
use ob_model::{Budget, VersionVector};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};

// Serde skips unlisted payload fields without allocating a JSON tree.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotHeader {
    #[serde(default)]
    file_meta_data: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiffHeader {
    #[serde(default)]
    end_version: Value,
}

/// `Budget.ymeta`: points at the data folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format_version: Option<String>,
    pub relative_data_folder_name: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `devices/<id>.ydevice`: one per device that has opened the budget.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    #[serde(rename = "deviceGUID")]
    pub device_guid: String,
    pub short_device_id: String,
    #[serde(default)]
    pub friendly_name: Option<String>,
    #[serde(default)]
    pub device_type: Option<String>,
    #[serde(rename = "YNABVersion", default)]
    pub ynab_version: Option<String>,
    #[serde(default)]
    pub format_version: Option<String>,
    #[serde(default)]
    pub knowledge: Option<VersionVector>,
    #[serde(default)]
    pub knowledge_in_full_budget_file: Option<VersionVector>,
    #[serde(default)]
    pub has_full_knowledge: Option<bool>,
    #[serde(default)]
    pub last_data_version_fully_known: Option<String>,
    #[serde(default)]
    pub highest_data_version_imported: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `.ydiff` file's header (its items are applied separately).
#[derive(Debug, Clone)]
pub struct DiffInfo {
    pub path: PathBuf,
    pub device_guid: Option<String>,
    pub start_version: VersionVector,
    pub end_version: VersionVector,
    pub publish_time: Option<String>,
    pub item_count: usize,
}

/// What happened while loading, for diagnostics and tests.
#[derive(Debug, Clone, Default)]
pub struct LoadReport {
    /// The snapshot used as the starting point.
    pub snapshot: Option<PathBuf>,
    pub snapshot_knowledge: VersionVector,
    pub diffs_applied: Vec<DiffInfo>,
    pub diffs_already_known: usize,
    pub conflicts: Vec<Conflict>,
    /// Child entities whose parent could not be found.
    pub orphans: Vec<String>,
}

/// A budget read from disk: the merged model plus how it was put together.
#[derive(Debug, Clone)]
pub struct LoadedBudget {
    pub path: PathBuf,
    pub meta: YMeta,
    pub devices: Vec<Device>,
    /// Everything known after applying diffs.
    pub knowledge: VersionVector,
    /// The merged root object, shaped like `Budget.yfull`.
    pub raw: Map<String, Value>,
    pub budget: Budget,
    pub report: LoadReport,
    /// The package's files as they were just before this read. `None` when the budget was
    /// not read straight from disk, so it never matches.
    pub fingerprint: Option<Fingerprint>,
}

/// Each file in a package, with its size and modification time. Two equal fingerprints mean
/// nothing in the package changed in between, so a budget read before the first is still
/// current, and reading it again can be skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint(Vec<(PathBuf, u64, Option<std::time::SystemTime>)>);

/// The fingerprint of the package at `path`, or of the package that contains it.
pub fn fingerprint(path: impl AsRef<Path>) -> Result<Fingerprint, Error> {
    fn walk(
        root: &Path,
        dir: &Path,
        depth: usize,
        out: &mut Vec<(PathBuf, u64, Option<std::time::SystemTime>)>,
    ) -> Result<(), Error> {
        for entry in fs::read_dir(dir).map_err(|e| Error::Io(dir.to_owned(), e))? {
            let entry = entry.map_err(|e| Error::Io(dir.to_owned(), e))?;
            let path = entry.path();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                // Removed while listing: the next fingerprint differs anyway.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(Error::Io(path, e)),
            };
            if metadata.is_dir() {
                if depth > 0 {
                    walk(root, &path, depth - 1, out)?;
                }
            } else {
                let relative = path.strip_prefix(root).unwrap_or(&path).to_owned();
                out.push((relative, metadata.len(), metadata.modified().ok()));
            }
        }
        Ok(())
    }
    let root = find_package_root(path.as_ref())?;
    let mut files = Vec::new();
    // Budget.ymeta, data folder, device folder or devices, then their files.
    walk(&root, &root, 2, &mut files)?;
    files.sort();
    Ok(Fingerprint(files))
}

/// Whether the package may have changed since `loaded` was read from it.
pub fn changed_since(loaded: &LoadedBudget) -> bool {
    match (&loaded.fingerprint, fingerprint(&loaded.path)) {
        (Some(before), Ok(now)) => *before != now,
        _ => true,
    }
}

impl LoadedBudget {
    /// The budget's display name: the package folder name without `~ID.ynab4`.
    pub fn name(&self) -> String {
        let file = self
            .path
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or_default();
        let stem = file.strip_suffix(".ynab4").unwrap_or(file);
        stem.rsplit_once('~')
            .map_or(stem, |(name, _)| name)
            .to_string()
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, Error> {
    let bytes = read_json_bytes(path)?;
    serde_json::from_slice(&bytes).map_err(|e| Error::Json(path.to_owned(), e))
}

fn read_json_bytes(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|error| Error::Io(path.to_owned(), error))
}

// Struct deserialization also accepts positional arrays. Headers only belong to JSON objects.
fn object_header<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

fn parse_vv(v: Option<&Value>) -> VersionVector {
    v.and_then(Value::as_str)
        .and_then(|s| s.parse().ok())
        .unwrap_or_default()
}

/// Parses `A-63_A-67.ydiff` into its start and end versions.
fn versions_from_file_name(path: &Path) -> Option<(VersionVector, VersionVector)> {
    let stem = path.file_stem()?.to_str()?;
    let (start, end) = stem.split_once('_')?;
    Some((start.parse().ok()?, end.parse().ok()?))
}

/// Finds the `.ynab4` folder for a path that may point at the package or a file inside it.
fn find_package_root(path: &Path) -> Result<PathBuf, Error> {
    let mut p = Some(path);
    while let Some(dir) = p {
        if dir.join("Budget.ymeta").is_file() {
            return Ok(dir.to_owned());
        }
        p = dir.parent();
    }
    Err(Error::NotABudget(path.to_owned()))
}

fn snapshot_version(base: &Map<String, Value>) -> VersionVector {
    parse_vv(
        base.get("fileMetaData")
            .and_then(|meta| meta.get("currentKnowledge")),
    )
}

/// Opens a `.ynab4` budget, merging the most complete snapshot with any newer diffs.
pub fn open(path: impl AsRef<Path>) -> Result<LoadedBudget, Error> {
    let root = find_package_root(path.as_ref())?;
    // Taken before anything is read, so a change made during the read shows as a difference.
    let fingerprint = fingerprint(&root).ok();
    let meta: YMeta = read_json(&root.join("Budget.ymeta"))?;
    let mut loaded = open_with_metadata(root, meta)?;
    loaded.fingerprint = fingerprint;
    Ok(loaded)
}

pub(crate) fn open_with_metadata(root: PathBuf, meta: YMeta) -> Result<LoadedBudget, Error> {
    let name = &meta.relative_data_folder_name;
    let mut components = Path::new(name).components();
    if !matches!(components.next(), Some(Component::Normal(_)))
        || components.next().is_some()
        || name.contains(['/', '\\'])
    {
        return Err(Error::InvalidDataFolderName(name.clone()));
    }
    let data = root.join(name);
    match fs::symlink_metadata(&data) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(metadata) if metadata.is_symlink() => return Err(Error::LinkedDataFolder(data)),
        Ok(_) => return Err(Error::MissingDataFolder(data)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::MissingDataFolder(data));
        }
        Err(e) => return Err(Error::Io(data, e)),
    }

    let mut devices = Vec::new();
    let mut device_dirs = Vec::new();
    for entry in fs::read_dir(&data).map_err(|e| Error::Io(data.clone(), e))? {
        let entry = entry.map_err(|e| Error::Io(data.clone(), e))?;
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        if p.file_name().is_some_and(|n| n == "devices") {
            for d in fs::read_dir(&p).map_err(|e| Error::Io(p.clone(), e))? {
                let d = d.map_err(|e| Error::Io(p.clone(), e))?.path();
                if d.extension().is_some_and(|x| x == "ydevice") {
                    devices.push(read_json::<Device>(&d)?);
                }
            }
        } else {
            device_dirs.push(p);
        }
    }
    devices.sort_by(|a, b| a.short_device_id.cmp(&b.short_device_id));
    device_dirs.sort();

    // Choose the snapshot whose knowledge dominates the others (ties: largest total).
    let mut snapshots: Vec<_> = device_dirs
        .iter()
        .map(|dir| dir.join("Budget.yfull"))
        .filter(|path| path.is_file())
        .map(|path| (path, VersionVector::new()))
        .collect();
    // A single snapshot is parsed only when it is selected. With several candidates,
    // compare their headers first to avoid building JSON trees for discarded snapshots.
    if snapshots.len() > 1 {
        for (path, knowledge) in &mut snapshots {
            let bytes = read_json_bytes(path)?;
            *knowledge = if let Some(header) = object_header::<SnapshotHeader>(&bytes) {
                parse_vv(header.file_meta_data.get("currentKnowledge"))
            } else {
                let value = serde_json::from_slice(&bytes)
                    .map_err(|error| Error::Json(path.clone(), error))?;
                let Value::Object(base) = value else {
                    return Err(Error::NotAnObject(path.clone()));
                };
                snapshot_version(&base)
            };
        }
        snapshots.sort_by_key(|(_, k)| std::cmp::Reverse(k.iter().map(|(_, c)| c).sum::<u64>()));
    }
    let best = snapshots
        .iter()
        .position(|(_, k)| snapshots.iter().all(|(_, o)| k.dominates(o)));
    let (snapshot_path, base, snapshot_knowledge) =
        match best.or_else(|| (!snapshots.is_empty()).then_some(0)) {
            Some(index) => {
                let (path, _) = snapshots.swap_remove(index);
                let Value::Object(base) = read_json(&path)? else {
                    return Err(Error::NotAnObject(path));
                };
                let knowledge = snapshot_version(&base);
                (Some(path), base, knowledge)
            }
            None => (None, Map::new(), VersionVector::new()),
        };

    // Collect diffs from every device folder.
    let mut diffs = Vec::new();
    let mut diffs_already_known = 0;
    for dir in &device_dirs {
        for entry in fs::read_dir(dir).map_err(|e| Error::Io(dir.clone(), e))? {
            let p = entry.map_err(|e| Error::Io(dir.clone(), e))?.path();
            if p.extension().is_some_and(|x| x == "ydiff") {
                let (fs, fe) = versions_from_file_name(&p).unwrap_or_default();
                let bytes = read_json_bytes(&p)?;
                // Diffs already covered by the snapshot need no entity decoding.
                // Some legacy files omit version fields, so the filename is a fallback.
                if let Some(header) = object_header::<DiffHeader>(&bytes) {
                    let end = parse_vv(Some(&header.end_version));
                    let end = if end.is_empty() { &fe } else { &end };
                    if snapshot_knowledge.dominates(end) {
                        diffs_already_known += 1;
                        continue;
                    }
                }
                let v: Value = serde_json::from_slice(&bytes)
                    .map_err(|error| Error::Json(p.clone(), error))?;
                let start = Some(parse_vv(v.get("startVersion")))
                    .filter(|x| !x.is_empty())
                    .unwrap_or(fs);
                let end = Some(parse_vv(v.get("endVersion")))
                    .filter(|x| !x.is_empty())
                    .unwrap_or(fe);
                diffs.push((p, start, end, v));
            }
        }
    }
    // A causal predecessor cannot have a larger total counter than its successor.
    // Equal totals can still describe concurrent edits. The path breaks sort ties
    // for reproducibility, while the store resolves edits to the same entity.
    diffs.sort_by(|a, b| {
        let key = |v: &VersionVector| v.iter().map(|(_, c)| c).sum::<u64>();
        (key(&a.1), key(&a.2), &a.0).cmp(&(key(&b.1), key(&b.2), &b.0))
    });

    let mut store = Store::from_snapshot(&base);
    store.set_base_knowledge(snapshot_knowledge.clone());
    let mut knowledge = snapshot_knowledge.clone();
    let mut report = LoadReport {
        snapshot: snapshot_path,
        snapshot_knowledge: snapshot_knowledge.clone(),
        diffs_already_known,
        ..Default::default()
    };
    for (path, start, end, mut v) in diffs {
        if snapshot_knowledge.dominates(&end) {
            report.diffs_already_known += 1;
            continue;
        }
        let items = match v.get_mut("items").map(Value::take) {
            Some(Value::Array(items)) => items,
            _ => Vec::new(),
        };
        let item_count = items.len();
        for item in items {
            store.apply_from_diff(item, &start);
        }
        knowledge.merge(&end);
        report.diffs_applied.push(DiffInfo {
            path,
            device_guid: v
                .get("deviceGUID")
                .and_then(Value::as_str)
                .map(str::to_owned),
            start_version: start,
            end_version: end,
            publish_time: v
                .get("publishTime")
                .and_then(Value::as_str)
                .map(str::to_owned),
            item_count,
        });
    }

    let (raw, orphans, conflicts) = store.assemble(&base, &knowledge);
    report.orphans = orphans;
    report.conflicts = conflicts;
    let value = Value::Object(raw);
    let budget = Budget::deserialize(&value).map_err(|e| Error::Model(root.clone(), e))?;
    let Value::Object(raw) = value else {
        unreachable!("assembled budget is an object");
    };

    Ok(LoadedBudget {
        path: root,
        meta,
        devices,
        knowledge,
        raw,
        budget,
        report,
        fingerprint: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_data_folder_must_be_a_single_relative_name() {
        for name in [
            "",
            ".",
            "..",
            "../outside",
            "nested/data",
            "nested\\data",
            "/data",
        ] {
            let meta = YMeta {
                format_version: None,
                relative_data_folder_name: name.into(),
                extra: Map::new(),
            };
            assert!(matches!(
                open_with_metadata(PathBuf::from("example.ynab4"), meta),
                Err(Error::InvalidDataFolderName(value)) if value == name
            ));
        }
    }

    #[test]
    fn diff_file_names() {
        let (s, e) = versions_from_file_name(Path::new("A-63_A-67.ydiff")).unwrap();
        assert_eq!((s.get("A"), e.get("A")), (63, 67));
    }
}
