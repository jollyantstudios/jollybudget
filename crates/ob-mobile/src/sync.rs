//! Cloud sync calls for the app: one JSON request per call, dispatched on `op`. The app
//! does the provider's network work; everything that decides what to fetch, what to write
//! and when to stop is in `ob-sync`.

use anyhow::{bail, Context, Result};
use ob_format::{
    DeviceIdentity, Editor, NewSplit, NewTransaction, NewTransfer, PayeeRef, TransactionChanges,
};
use ob_model::{Date, Money};
use ob_sync::RemoteEntry;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn text<'a>(request: &'a Value, key: &str) -> Result<&'a str> {
    request[key]
        .as_str()
        .with_context(|| format!("Missing {key} in the sync request"))
}

fn mirror(request: &Value) -> Result<PathBuf> {
    let path = PathBuf::from(text(request, "mirror")?);
    if !path.is_absolute() {
        bail!("The sync folder must be an absolute path");
    }
    Ok(path)
}

fn device(request: &Value) -> Result<DeviceIdentity> {
    let guid = uuid::Uuid::parse_str(text(request, "device")?)?
        .to_string()
        .to_uppercase();
    let name = request["deviceName"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Jolly Budget Mobile");
    Ok(DeviceIdentity {
        guid,
        friendly_name: name.chars().take(64).collect(),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueuedEntry {
    id: String,
    account: String,
    date: Date,
    amount: i64,
    #[serde(default)]
    payee: String,
    #[serde(default)]
    memo: String,
    #[serde(default)]
    cleared: bool,
    category: Option<String>,
    target_account: Option<String>,
    flag: Option<String>,
    #[serde(default)]
    check_number: String,
    #[serde(default)]
    splits: Vec<QueuedSplit>,
}

#[derive(Deserialize)]
struct QueuedSplit {
    amount: i64,
    category: Option<String>,
    #[serde(default)]
    memo: String,
}

fn optional(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Enters a transaction from the phone's queue: the same entries the Wi-Fi exchange sends.
fn enter_queued(editor: &mut Editor, entry: QueuedEntry) -> Result<bool> {
    let queued_id = |prefix: &str| -> Result<String> {
        Ok(uuid::Uuid::parse_str(&format!("{prefix}{}", entry.id))?
            .hyphenated()
            .to_string()
            .to_uppercase())
    };
    let primary = queued_id("0b000001")?;
    let counterpart = queued_id("0b000002")?;
    if editor.entity(&primary).is_some() {
        return Ok(false);
    }
    let amount = Money::from_milli(entry.amount);
    let id = if let Some(target) = entry.target_account {
        if !entry.splits.is_empty() {
            bail!("A split transfer cannot be entered from the phone.");
        }
        let (from, to) = if entry.amount < 0 {
            (entry.account, target)
        } else {
            (target, entry.account)
        };
        let (id, _) = editor.add_transfer_with_ids(
            NewTransfer {
                from_account_id: from,
                to_account_id: to,
                date: entry.date,
                amount: Money::from_milli(
                    entry
                        .amount
                        .checked_abs()
                        .context("Invalid transfer amount")?,
                ),
                category_id: entry.category,
                memo: optional(&entry.memo),
                cleared: entry.cleared,
            },
            primary,
            counterpart,
        )?;
        id
    } else {
        editor.add_transaction_with_id(
            NewTransaction {
                account_id: entry.account,
                date: entry.date,
                amount,
                payee: optional(&entry.payee).map_or(PayeeRef::None, PayeeRef::Name),
                category_id: if entry.splits.is_empty() {
                    entry.category
                } else {
                    None
                },
                memo: optional(&entry.memo),
                cleared: entry.cleared,
                splits: entry
                    .splits
                    .into_iter()
                    .map(|s| NewSplit {
                        amount: Money::from_milli(s.amount),
                        category_id: s.category,
                        memo: optional(&s.memo),
                    })
                    .collect(),
            },
            primary,
        )?
    };
    let flag = entry.flag.as_deref().and_then(optional);
    let check = optional(&entry.check_number);
    if flag.is_some() || check.is_some() {
        editor.edit_transaction(
            &id,
            TransactionChanges {
                flag: flag.map(Some),
                check_number: check.map(Some),
                ..TransactionChanges::default()
            },
        )?;
    }
    Ok(true)
}

/// Apply a phone queue to a desktop package using stable transaction IDs.
pub fn install_wifi_entries(
    package: &Path,
    device: DeviceIdentity,
    request: &Value,
) -> Result<Value> {
    let accounts: Vec<String> = serde_json::from_value(request["accounts"].clone())?;
    let entries: Vec<QueuedEntry> = serde_json::from_value(request["entries"].clone())?;
    if entries.len() > 10_000 || accounts.len() > 10_000 {
        bail!("The phone sent too many entries.");
    }
    let loaded = ob_format::open(package)?;
    if loaded.report.snapshot.is_none()
        || !loaded.report.conflicts.is_empty()
        || !loaded.report.orphans.is_empty()
    {
        bail!("Open a complete, conflict-free desktop budget.");
    }
    let desktop_accounts = loaded
        .raw
        .get("accounts")
        .and_then(Value::as_array)
        .context("The desktop budget has no account list.")?;
    if !accounts.is_empty()
        && !desktop_accounts.iter().any(|row| {
            row["entityId"]
                .as_str()
                .is_some_and(|id| accounts.iter().any(|known| known == id))
        })
    {
        bail!("The phone has a different budget open.");
    }
    let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
    if !entries.is_empty() {
        if accounts.is_empty() {
            bail!("Open the matching budget on the phone first.");
        }
        let mut editor = Editor::open(package, device)?;
        let mut changed = false;
        for entry in entries {
            changed |= enter_queued(&mut editor, entry)?;
        }
        if changed {
            editor.save()?;
        }
    }
    let snapshot = ob_format::open(package)?;
    if !snapshot.report.conflicts.is_empty() || !snapshot.report.orphans.is_empty() {
        bail!("The desktop budget changed during sync.");
    }
    Ok(json!({"version": 1, "budget": snapshot.raw, "accepted": ids}))
}

fn save(mirror: &Path, editor: Editor) -> Result<Value> {
    let report = ob_sync::save(mirror, editor)?.context("No budget change was written")?;
    Ok(json!({
        "knowledge": report.end.to_string(),
        "uploads": ob_sync::plan_push(mirror)?,
    }))
}

pub fn dispatch(request: &Value) -> Result<Value> {
    match text(request, "op")? {
        "yroot" => {
            let (known, folder) = ob_sync::parse_yroot(text(request, "text")?)?;
            Ok(json!({"knownBudgets": known, "defaultFolder": folder}))
        }
        "planPull" => {
            let listing: Vec<RemoteEntry> = serde_json::from_value(request["listing"].clone())?;
            Ok(serde_json::to_value(ob_sync::plan_pull(
                &mirror(request)?,
                &listing,
            )?)?)
        }
        "store" => {
            ob_sync::store_download(
                &mirror(request)?,
                text(request, "path")?,
                text(request, "rev")?,
                Path::new(text(request, "source")?),
            )?;
            Ok(json!({"ok": true}))
        }
        "status" => {
            let device = device(request)?;
            Ok(serde_json::to_value(ob_sync::status(
                &mirror(request)?,
                &device.guid,
            )?)?)
        }
        "read" => {
            let loaded = ob_format::open(mirror(request)?)?;
            Ok(json!({
                "budget": loaded.raw,
                "knowledge": loaded.knowledge.iter().collect::<std::collections::BTreeMap<_, _>>(),
                "hasConflicts": !loaded.report.conflicts.is_empty() || !loaded.report.orphans.is_empty(),
            }))
        }
        "register" => {
            let mirror = mirror(request)?;
            let short_id = ob_sync::register(&mirror, device(request)?)?;
            Ok(json!({"shortId": short_id, "uploads": ob_sync::plan_push(&mirror)?}))
        }
        "advertise" => {
            let mirror = mirror(request)?;
            ob_sync::advertise(&mirror, device(request)?)?;
            Ok(json!({"uploads": ob_sync::plan_push(&mirror)?}))
        }
        "edit" => {
            let mirror = mirror(request)?;
            let mut editor = ob_sync::open_editor(&mirror, device(request)?)?;
            crate::apply_budget_edit(&mut editor, &request["edit"])?;
            save(&mirror, editor)
        }
        "enterQueued" => {
            let mirror = mirror(request)?;
            let entries: Vec<QueuedEntry> = serde_json::from_value(request["entries"].clone())?;
            if entries.is_empty() {
                bail!("There are no queued transactions to send.");
            }
            let mut editor = ob_sync::open_editor(&mirror, device(request)?)?;
            let mut changed = false;
            for entry in entries {
                changed |= enter_queued(&mut editor, entry)?;
            }
            if changed {
                save(&mirror, editor)
            } else {
                Ok(json!({"uploads": ob_sync::plan_push(&mirror)?}))
            }
        }
        "planPush" => Ok(json!({"uploads": ob_sync::plan_push(&mirror(request)?)?})),
        "uploaded" => {
            ob_sync::record_upload(
                &mirror(request)?,
                text(request, "path")?,
                text(request, "rev")?,
            )?;
            Ok(json!({"ok": true}))
        }
        "conflict" => {
            let mirror = mirror(request)?;
            let problem = ob_sync::record_conflict(&mirror, text(request, "path")?)?;
            // A lost race for a short ID clears the registration instead of locking the
            // budget: pull again and register as the next free ID.
            let retry = ob_sync::SyncState::load(&mirror)?.problem.is_none();
            Ok(json!({"readOnly": problem, "message": problem.message(), "retry": retry}))
        }
        "resetRegistration" => {
            ob_sync::reset_registration(&mirror(request)?)?;
            Ok(json!({"ok": true}))
        }
        other => bail!("Unknown sync operation {other:?}"),
    }
}
