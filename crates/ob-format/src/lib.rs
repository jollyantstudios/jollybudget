//! Reading YNAB 4 budget packages.
//!
//! A package is a folder `Name~ID.ynab4/` holding `Budget.ymeta`, which names a data
//! folder `data1~XXXXXXXX/`. That folder has `devices/*.ydevice` and one folder per
//! device (named by its GUID) with a full snapshot `Budget.yfull` and deltas named
//! `<start>_<end>.ydiff`, e.g. `A-63_A-67.ydiff`. All files are JSON.
//!
//! [`open`] picks the most complete snapshot and applies every diff it doesn't
//! already know, entity by entity, using version stamps to decide which edit wins.

mod archive;
mod edit;
mod package;
mod store;
mod versions;

pub use archive::{extract_budget_zip, write_budget_zip};
pub use edit::{
    rule_matches, AccountChange, DeviceIdentity, DiffPreview, Editor, EnterReport, ImportOptions,
    ImportReport, MoveReport, NewAccount, NewScheduled, NewScheduledTransfer, NewSplit,
    NewTransaction, NewTransfer, PayeeRef, PayeeRule, ReconcileReport, SaveReport,
    ScheduledChanges, TransactionChanges, RULE_OPERATORS,
};
pub use package::{
    changed_since, fingerprint, open, Device, DiffInfo, Fingerprint, LoadReport, LoadedBudget,
    YMeta,
};
pub use store::Conflict;
pub use versions::{
    backups, fresh_start, load_backup, save_version, write_backup, Backup, FreshStart, BACKUPS_KEPT,
};

static PACKAGE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Serialises changes to budget packages within this process. The desktop app holds it while an
/// editor opens, edits and saves, and cloud sync holds it while it changes a mirror, so a
/// download never lands between an editor reading the budget and writing its diff. Network work
/// happens outside it.
pub fn package_lock() -> std::sync::MutexGuard<'static, ()> {
    PACKAGE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} is not a YNAB 4 budget (no Budget.ymeta found in it or above it)")]
    NotABudget(PathBuf),
    #[error("data folder named in Budget.ymeta is missing: {0}")]
    MissingDataFolder(PathBuf),
    #[error("invalid active data folder name in Budget.ymeta: {0:?}")]
    InvalidDataFolderName(String),
    #[error("active data folder must not be a symbolic link: {0}")]
    LinkedDataFolder(PathBuf),
    #[error("reading {0}: {1}")]
    Io(PathBuf, #[source] std::io::Error),
    #[error("parsing {0}: {1}")]
    Json(PathBuf, #[source] serde_json::Error),
    #[error("{0} does not contain a JSON object")]
    NotAnObject(PathBuf),
    #[error("budget in {0} does not match the expected shape: {1}")]
    Model(PathBuf, #[source] serde_json::Error),
    #[error("no entity with ID {0}")]
    EntityNotFound(String),
    #[error("{0}")]
    InvalidEdit(String),
    #[error("the budget changed on disk since it was opened (knowledge {opened}, now {now}); open it again and redo the edit")]
    Stale { opened: String, now: String },
    #[error("saved, but the check after saving failed: {0}")]
    Verify(String),
}
