//! Backups (`Backup_*.y4backup`), loading one of them, and starting a budget over.
//!
//! Observed in YNAB 4 packages: a backup sits in the package folder, named
//! `Backup_<UTC time>_<short device ID>_<device GUID>.y4backup`, e.g.
//! `Backup_2026-11-27T14-18-16_A_090B4F0A-FEA0-0131-E617-1B772C50014B.y4backup`. It is a ZIP of
//! the whole budget, shaped like `Budget.yfull` and named by its knowledge
//! (`A-216,B-138,C-54,D-63.ynab4`), plus that device's `budgetSettings.ybsettings`.
//!
//! Also observed: when YNAB 4 moves a budget to a new data folder it creates `data2-XXXXXXXX`
//! beside `data1~XXXXXXXX`, points `Budget.ymeta` at it and leaves the old folder in place. The
//! device that moved it registers there as `A` with a `Budget.yfull` carrying the knowledge it
//! had. Its code names this a "catastrophic change" (`migrateInMemoryDataToNewDataFolder`,
//! `restoreFromBackup`, `freshStart`); other devices see the new folder and load it afresh.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use ob_model::{Date, VersionVector};

use serde_json::{Map, Value, json};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{DeviceIdentity, Error, open};

/// A backup's budget, shaped like `Budget.yfull`, and its `budgetSettings.ybsettings` if any.
pub type BackupContents = (Map<String, Value>, Option<Vec<u8>>);

/// One `Backup_*.y4backup` in a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    /// UTC, `YYYY-MM-DDTHH-MM-SS` as in the file name.
    pub time: String,
    pub short_device_id: String,
    pub device_guid: String,
}

impl Backup {
    /// Reads a backup's file name; `None` for other files.
    pub fn from_path(path: &Path) -> Option<Backup> {
        let name = path.file_name()?.to_str()?;
        let rest = name.strip_prefix("Backup_")?.strip_suffix(".y4backup")?;
        let mut parts = rest.splitn(3, '_');
        let time = parts.next()?;
        let short = parts.next()?;
        let guid = parts.next()?;
        if time.len() != 19 || short.is_empty() || guid.is_empty() {
            return None;
        }
        Some(Backup {
            path: path.to_owned(),
            time: time.to_owned(),
            short_device_id: short.to_owned(),
            device_guid: guid.to_owned(),
        })
    }

    /// The UTC time as seconds since 1970, for showing in local time.
    pub fn unix_time(&self) -> Option<i64> {
        let (date, clock) = self.time.split_once('T')?;
        let date: Date = date.parse().ok()?;
        let mut hms = clock.split('-').map(|p| p.parse::<i64>().ok());
        let (h, m, s) = (hms.next()??, hms.next()??, hms.next()??);
        Some(date.to_days() * 86_400 + h * 3600 + m * 60 + s)
    }

    /// The budget it holds, shaped like `Budget.yfull`, and its settings file if any.
    pub fn read(&self) -> Result<BackupContents, Error> {
        let bad = |why: &str| Error::InvalidEdit(format!("{}: {why}", self.path.display()));
        let file = File::open(&self.path).map_err(|e| Error::Io(self.path.clone(), e))?;
        let mut zip = ZipArchive::new(file).map_err(|_| bad("not a ZIP file"))?;
        let mut budget = None;
        let mut settings = None;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|_| bad("unreadable entry"))?;
            // The files a backup is made of have plain names, so one that can't be read is not ours.
            let Ok(name) = entry.name().map(|name| name.into_owned()) else {
                continue;
            };
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|e| Error::Io(self.path.clone(), e))?;
            if name.ends_with(".ynab4") && !name.contains('/') {
                let value: Value = serde_json::from_slice(&bytes)
                    .map_err(|e| Error::Json(self.path.join(&name), e))?;
                match value {
                    Value::Object(map) => budget = Some(map),
                    _ => return Err(Error::NotAnObject(self.path.join(name))),
                }
            } else if name == "budgetSettings.ybsettings" {
                settings = Some(bytes);
            }
        }
        let budget = budget.ok_or_else(|| bad("no budget inside"))?;
        Ok((budget, settings))
    }
}

/// The package's backups, newest first.
pub fn backups(package: &Path) -> Result<Vec<Backup>, Error> {
    let mut found: Vec<Backup> = fs::read_dir(package)
        .map_err(|e| Error::Io(package.to_owned(), e))?
        .filter_map(|e| e.ok())
        .filter_map(|e| Backup::from_path(&e.path()))
        .collect();
    found.sort_by(|a, b| b.time.cmp(&a.time).then(a.path.cmp(&b.path)));
    Ok(found)
}

/// How many backups of its own a device keeps. YNAB 4's limit isn't known; this keeps a few
/// weeks of daily use without filling the package.
pub const BACKUPS_KEPT: usize = 20;

/// Writes a backup of the budget as it is now, from this device. Skips it when the newest
/// backup already holds the same knowledge, and keeps this device's newest [`BACKUPS_KEPT`].
pub fn write_backup(package: &Path, device: &DeviceIdentity) -> Result<Option<PathBuf>, Error> {
    let _lock = crate::package_lock();
    write_backup_unlocked(package, device, false)
}

/// Saves an explicit version even when the budget has not changed.
pub fn save_version(package: &Path, device: &DeviceIdentity) -> Result<(), Error> {
    let _lock = crate::package_lock();
    write_backup_unlocked(package, device, true)?;
    Ok(())
}

fn write_backup_unlocked(
    package: &Path,
    device: &DeviceIdentity,
    always: bool,
) -> Result<Option<PathBuf>, Error> {
    let loaded = open(package)?;
    let package = loaded.path.clone();
    let knowledge = loaded.knowledge.to_string();
    let existing = backups(&package)?;
    if !always {
        if let Some(newest) = existing.first() {
            if backup_knowledge(newest).as_deref() == Some(knowledge.as_str()) {
                return Ok(None);
            }
        }
    }
    let short = loaded
        .devices
        .iter()
        .find(|d| d.device_guid == device.guid)
        .map_or_else(|| "X".to_owned(), |d| d.short_device_id.clone());
    let mut name = format!("Backup_{}_{short}_{}.y4backup", utc_stamp(), device.guid);
    // Two in the same second: wait for the next one's name rather than overwrite.
    let mut attempt = 0;
    while package.join(&name).exists() {
        attempt += 1;
        name = format!(
            "Backup_{}_{short}_{}.y4backup",
            utc_stamp_offset(attempt),
            device.guid
        );
    }
    let path = package.join(&name);
    let settings = package
        .join(&loaded.meta.relative_data_folder_name)
        .join(&device.guid)
        .join("budgetSettings.ybsettings");
    let tmp = package.join(format!(".{name}.partial"));
    let result = (|| -> std::io::Result<()> {
        let mut zip = ZipWriter::new(File::create(&tmp)?);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file(format!("{knowledge}.ynab4"), options)?;
        zip.write_all(&serde_json::to_vec_pretty(&Value::Object(
            loaded.raw.clone(),
        ))?)?;
        if let Ok(bytes) = fs::read(&settings) {
            zip.start_file("budgetSettings.ybsettings", options)?;
            zip.write_all(&bytes)?;
        }
        zip.finish()?.sync_all()?;
        fs::rename(&tmp, &path)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(Error::Io(path, e));
    }
    // Prune this device's oldest backups; other devices' backups are theirs.
    let mine: Vec<Backup> = backups(&package)?
        .into_iter()
        .filter(|b| b.device_guid == device.guid)
        .collect();
    for old in mine.iter().skip(BACKUPS_KEPT) {
        let _ = fs::remove_file(&old.path);
    }
    Ok(Some(path))
}

/// The knowledge a backup holds, from the name of the budget inside it.
fn backup_knowledge(backup: &Backup) -> Option<String> {
    let file = File::open(&backup.path).ok()?;
    let zip = ZipArchive::new(file).ok()?;
    let name = zip
        .file_names()
        .filter_map(Result::ok)
        .find(|n| n.ends_with(".ynab4") && !n.contains('/'))?
        .to_owned();
    Some(name.strip_suffix(".ynab4")?.to_owned())
}

/// Loads a backup, as YNAB 4's File > Load Another Version does: the budget as it is now is
/// backed up first, then the backup becomes the budget in a new data folder. Returns the
/// backup of the budget as it was.
pub fn load_backup(
    package: &Path,
    backup: &Backup,
    device: &DeviceIdentity,
) -> Result<Option<PathBuf>, Error> {
    let _lock = crate::package_lock();
    let (budget, settings) = backup.read()?;
    let saved = write_backup_unlocked(package, device, false)?;
    start_new_data_folder_unlocked(package, budget, settings, device)?;
    Ok(saved)
}

/// What a fresh start erased.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreshStart {
    /// The copy of the budget as it was.
    pub copy: PathBuf,
    pub transactions: usize,
    pub months: usize,
}

/// YNAB 4's Make a Fresh Start: "Your accounts, scheduled transactions and budget categories will
/// be saved and all transactions and budget data will be deleted… A copy of your current budget
/// will be saved in case you need it later." With `before`, only transactions dated and months
/// starting before it go. The copy is named `<name> Before Fresh Start on <date>`.
pub fn fresh_start(
    package: &Path,
    before: Option<Date>,
    today: Date,
    device: &DeviceIdentity,
) -> Result<FreshStart, Error> {
    let _lock = crate::package_lock();
    let loaded = open(package)?;
    let package = loaded.path.clone();
    let parent = package
        .parent()
        .ok_or_else(|| Error::InvalidEdit("the budget has no parent folder".into()))?;
    let copy = parent.join(format!(
        "{} Before Fresh Start on {today}~{}.ynab4",
        loaded.name(),
        &DeviceIdentity::generate("").guid[..8]
    ));
    copy_dir(&package, &copy).map_err(|e| Error::Io(copy.clone(), e))?;

    let mut root = loaded.raw.clone();
    let erase = |entity: &Value, key: &str| -> bool {
        match before {
            None => true,
            Some(cutoff) => entity
                .get(key)
                .and_then(Value::as_str)
                .and_then(|d| d.get(..10))
                .and_then(|d| d.parse::<Date>().ok())
                .is_some_and(|d| d < cutoff),
        }
    };
    let mut transactions = 0;
    if let Some(Value::Array(list)) = root.get_mut("transactions") {
        list.retain(|t| {
            let gone = erase(t, "date");
            if gone && !is_tombstone(t) {
                transactions += 1;
            }
            !gone && !is_tombstone(t)
        });
    }
    let mut months = 0;
    if let Some(Value::Array(list)) = root.get_mut("monthlyBudgets") {
        list.retain(|m| {
            let gone = erase(m, "month");
            if gone {
                months += 1;
            }
            !gone
        });
    }
    let settings = fs::read(
        package
            .join(&loaded.meta.relative_data_folder_name)
            .join(&device.guid)
            .join("budgetSettings.ybsettings"),
    )
    .ok();
    if let Err(e) = start_new_data_folder_unlocked(&package, root, settings, device) {
        let _ = fs::remove_dir_all(&copy);
        return Err(e);
    }
    Ok(FreshStart {
        copy,
        transactions,
        months,
    })
}

fn is_tombstone(entity: &Value) -> bool {
    entity.get("isTombstone").and_then(Value::as_bool) == Some(true)
}

/// Makes `budget` the whole budget, in a new data folder registered to this device as `A`, and
/// points `Budget.ymeta` at it. The old folder stays, as YNAB 4 leaves it. Returns its name.
///
/// Restoring old content needs a new sync generation. Reusing the archived
/// knowledge could make peers consider it already applied. Budget.ymeta becomes
/// the pointer to the new generation only after the loader validates it.
fn start_new_data_folder_unlocked(
    package: &Path,
    mut budget: Map<String, Value>,
    settings: Option<Vec<u8>>,
    device: &DeviceIdentity,
) -> Result<String, Error> {
    let loaded = open(package)?;
    let package = loaded.path.clone();
    // New versions must be newer than anything any device has seen, here or in the old folder.
    let mut knowledge: VersionVector = budget
        .get("fileMetaData")
        .and_then(|m| m.get("currentKnowledge"))
        .and_then(Value::as_str)
        .and_then(|k| k.parse().ok())
        .unwrap_or_default();
    knowledge.merge(&loaded.knowledge);
    for d in &loaded.devices {
        if let Some(k) = &d.knowledge {
            knowledge.merge(k);
        }
    }
    // One step on for this device, A in the new folder, so the moved budget's knowledge differs
    // from every earlier state's even when its contents came from one of them.
    let next = knowledge.get("A") + 1;
    knowledge.observe(&ob_model::VersionStamp {
        device: "A".into(),
        counter: next,
    });
    let data_version = budget
        .get("fileMetaData")
        .and_then(|m| m.get("budgetDataVersion"))
        .and_then(Value::as_str)
        .unwrap_or("4.2")
        .to_owned();
    let meta = budget
        .entry("fileMetaData")
        .or_insert_with(|| json!({"entityType": "fileMetaData"}));
    if let Value::Object(meta) = meta {
        meta.insert("currentKnowledge".into(), json!(knowledge.to_string()));
        meta.insert("budgetDataVersion".into(), json!(data_version));
    }

    let number = next_data_number(&package)?;
    let name = format!("data{number}-{}", &DeviceIdentity::generate("").guid[..8]);
    let data = package.join(&name);
    let result = (|| -> Result<(), Error> {
        let mine = data.join(&device.guid);
        fs::create_dir_all(&mine).map_err(|e| Error::Io(mine.clone(), e))?;
        let devices = data.join("devices");
        fs::create_dir_all(&devices).map_err(|e| Error::Io(devices.clone(), e))?;
        write_json(&mine.join("Budget.yfull"), &Value::Object(budget))?;
        if let Some(bytes) = settings {
            let path = mine.join("budgetSettings.ybsettings");
            fs::write(&path, bytes).map_err(|e| Error::Io(path, e))?;
        }
        write_json(
            &devices.join("A.ydevice"),
            &json!({
                "friendlyName": device.friendly_name,
                "shortDeviceId": "A",
                "deviceType": format!("Jolly Budget (Rust), OS:{}", std::env::consts::OS),
                "lastDataVersionFullyKnown": data_version,
                "hasFullKnowledge": true,
                "YNABVersion": format!("jolly-budget {}", env!("CARGO_PKG_VERSION")),
                "formatVersion": "1.2",
                "highestDataVersionImported": Value::Null,
                "deviceGUID": device.guid,
                "knowledgeInFullBudgetFile": knowledge.to_string(),
                "knowledge": knowledge.to_string(),
            }),
        )?;
        // Validate the staged generation through the normal loader before committing the pointer.
        let mut meta = loaded.meta.clone();
        meta.relative_data_folder_name = name.clone();
        let check = crate::package::open_with_metadata(package.clone(), meta.clone())?;
        if check.report.snapshot.is_none()
            || !check.report.conflicts.is_empty()
            || !check.report.orphans.is_empty()
        {
            return Err(Error::Verify(
                "the new data folder did not open cleanly".into(),
            ));
        }
        let value = serde_json::to_value(&meta).expect("metadata serializes");
        write_json(&package.join("Budget.ymeta"), &value)
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&data);
        return Err(e);
    }
    Ok(name)
}

/// One more than the highest `dataN` folder in the package.
fn next_data_number(package: &Path) -> Result<u32, Error> {
    let mut highest = 0;
    for entry in fs::read_dir(package).map_err(|e| Error::Io(package.to_owned(), e))? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix("data") {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(n) = digits.parse::<u32>() {
                highest = highest.max(n);
            }
        }
    }
    Ok(highest + 1)
}

fn write_json(path: &Path, value: &Value) -> Result<(), Error> {
    let tmp = path.with_file_name(format!(
        ".{}.partial",
        path.file_name().unwrap_or_default().to_string_lossy()
    ));
    let bytes = serde_json::to_vec_pretty(value).expect("JSON serializes");
    fs::write(&tmp, bytes).map_err(|e| Error::Io(tmp.clone(), e))?;
    fs::rename(&tmp, path).map_err(|e| Error::Io(path.to_owned(), e))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir(to)?;
    let result = (|| {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy_dir(&entry.path(), &target)?;
            } else {
                fs::copy(entry.path(), &target)?;
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(to);
    }
    result
}

fn utc_stamp() -> String {
    utc_stamp_offset(0)
}

fn utc_stamp_offset(extra_seconds: i64) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
        + extra_seconds;
    let date = Date::from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{date}T{:02}-{:02}-{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}
