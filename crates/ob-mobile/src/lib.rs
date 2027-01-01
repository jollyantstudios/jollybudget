//! Native entry points for the Flutter app and its Wi-Fi interoperability code.
//!
//! Dart owns screens, local budget slots, and cloud requests. The native calls
//! decode requests, open or edit packages, calculate balances using `ob-engine`,
//! and pass mirror operations to `ob-sync`. Archive calls work in staging
//! directories, while linked budgets use a persistent local package mirror.

mod sync;
#[cfg(feature = "wifi-client")]
mod wifi_client;
#[cfg(feature = "wifi-client")]
pub use wifi_client::send_to_phone;
pub use sync::install_wifi_entries;

use std::ffi::{c_char, CStr, CString};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

use anyhow::{bail, Context, Result};
use ob_format::{DeviceIdentity, Editor, PayeeRef, TransactionChanges};
use ob_model::{Date, Money, Month, OverspendingHandling};
use serde_json::{json, Value};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

fn read_archive(source: &Path, staging: &Path) -> Result<ob_format::LoadedBudget> {
    let root = ob_format::extract_budget_zip(source, staging)?;
    let loaded = ob_format::open(root)?;
    if loaded.report.snapshot.is_none() && loaded.report.diffs_applied.is_empty() {
        bail!("The archive contains no readable budget data.");
    }
    Ok(loaded)
}

fn write_budget_edit(source: &Path, staging: &Path, output: &Path, request: &Value) -> Result<()> {
    let guid = uuid::Uuid::parse_str(
        request["device"]
            .as_str()
            .context("Missing mobile device identity")?,
    )?
    .to_string()
    .to_uppercase();
    let root = ob_format::extract_budget_zip(source, staging)?;
    let mut editor = Editor::open(
        &root,
        DeviceIdentity {
            guid,
            friendly_name: "Jolly Budget Mobile".into(),
        },
    )?;
    // ZIPs may omit an empty device-registration directory.
    fs::create_dir_all(
        root.join(&editor.loaded().meta.relative_data_folder_name)
            .join("devices"),
    )?;
    apply_budget_edit(&mut editor, request)?;
    let written = editor.save()?.context("No budget change was written")?;
    let replacements = [written.diff_path, written.device_file];
    let names = replacements
        .iter()
        .map(|path| path.strip_prefix(staging))
        .collect::<Result<Vec<_>, _>>()?;

    let mut original = ZipArchive::new(File::open(source)?)?;
    let mut edited = ZipWriter::new(
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output)?,
    );
    for index in 0..original.len() {
        let entry = original.by_index_raw(index)?;
        if entry
            .enclosed_name()
            .is_some_and(|name| names.contains(&name.as_path()))
        {
            continue;
        }
        edited.raw_copy_file(entry)?;
    }
    for (path, name) in replacements.iter().zip(names) {
        let name = name.to_str().context("Invalid ZIP entry name")?;
        edited.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )?;
        io::copy(&mut File::open(path)?, &mut edited)?;
    }
    edited.finish()?;
    Ok(())
}

fn apply_budget_edit(editor: &mut Editor, request: &Value) -> Result<()> {
    if request["action"].as_str() == Some("transaction") {
        return apply_transaction_edit(editor, request);
    }
    if request["action"].as_str() == Some("enterScheduled") {
        let today: Date = request["today"]
            .as_str()
            .context("Missing schedule entry date")?
            .parse()?;
        let report = editor.enter_due_scheduled(today)?;
        if let Some((_, reason)) = report.skipped.first() {
            bail!("A due schedule could not be entered: {reason}.");
        }
        if report.entered.is_empty() {
            bail!("No new scheduled transactions are due.");
        }
        return Ok(());
    }
    let month: Month = request["month"]
        .as_str()
        .context("Missing budget month")?
        .parse()?;
    let category = request["category"].as_str().context("Missing category")?;
    match request["action"].as_str().unwrap_or("set") {
        "set" => {
            let milli = request["milli"]
                .as_i64()
                .context("Missing allocation amount")?;
            editor.set_budgeted(month, category, Money::from_milli(milli))?;
        }
        "move" => {
            let target = request["target"]
                .as_str()
                .context("Missing destination category")?;
            let amount = request["milli"]
                .as_i64()
                .context("Missing amount to move")?;
            editor.move_budgeted(month, category, target, Money::from_milli(amount))?;
        }
        "overspending" => {
            let handling = match request["handling"].as_str() {
                Some("confined") => Some(OverspendingHandling::Confined),
                Some("available") => Some(OverspendingHandling::AffectsBuffer),
                Some("inherit") => None,
                _ => bail!("Choose how to carry overspending."),
            };
            editor.set_overspending_handling(month, category, handling)?;
        }
        _ => bail!("Unknown budget edit."),
    }
    Ok(())
}

fn apply_transaction_edit(editor: &mut Editor, request: &Value) -> Result<()> {
    let id = request["transaction"]
        .as_str()
        .context("Missing transaction identifier")?;
    let change = request["change"]
        .as_str()
        .context("Missing transaction action")?;
    let row = editor.entity(id).context("Transaction no longer exists")?;
    let reconciled = row["cleared"].as_str() == Some("Reconciled");
    match change {
        "approve" => editor.approve_transaction(id)?,
        "clear" | "unclear" => {
            if reconciled {
                bail!("A reconciled transaction cannot change cleared status.");
            }
            editor.edit_transaction(
                id,
                TransactionChanges {
                    cleared: Some(change == "clear"),
                    ..TransactionChanges::default()
                },
            )?;
        }
        "memo" => {
            let text = request["memo"].as_str().context("Missing memo")?.trim();
            editor.edit_transaction(
                id,
                TransactionChanges {
                    memo: Some((!text.is_empty()).then(|| text.to_owned())),
                    ..TransactionChanges::default()
                },
            )?;
        }
        "details" => {
            let field = |key| -> Result<Option<Option<String>>> {
                Ok(match request.get(key) {
                    None => None,
                    Some(Value::Null) => Some(None),
                    Some(Value::String(value)) => {
                        let text = value.trim();
                        Some((!text.is_empty()).then(|| text.to_owned()))
                    }
                    Some(_) => bail!("Invalid transaction detail: {key}."),
                })
            };
            let category_id = field("category")?;
            let date = request
                .get("date")
                .map(|value| -> Result<Date> {
                    Ok(value
                        .as_str()
                        .context("Invalid transaction date.")?
                        .parse()?)
                })
                .transpose()?;
            let amount = request
                .get("milli")
                .map(|value| -> Result<Money> {
                    let milli = value.as_i64().context("Invalid transaction amount.")?;
                    let original = Money::from_f64(
                        row["amount"].as_f64().context("Missing original amount.")?,
                    )
                    .milli();
                    if milli == 0
                        || milli.unsigned_abs() >= 1_000_000_000_000_000
                        || milli.signum() != original.signum()
                    {
                        bail!("Enter a nonzero amount in the original transaction direction.");
                    }
                    Ok(Money::from_milli(milli))
                })
                .transpose()?;
            let payee = request
                .get("payee")
                .map(|value| -> Result<PayeeRef> {
                    if value.is_null() {
                        return Ok(PayeeRef::None);
                    }
                    match (value["id"].as_str(), value["name"].as_str()) {
                        (Some(id), None) => {
                            let existing = editor.entity(id).context("Payee no longer exists.")?;
                            if existing["targetAccountId"].is_string() {
                                bail!("A transfer payee cannot be assigned here.");
                            }
                            Ok(PayeeRef::Id(id.to_owned()))
                        }
                        (None, Some(name)) if !name.trim().is_empty() => {
                            Ok(PayeeRef::Name(name.trim().to_owned()))
                        }
                        _ => bail!("Invalid payee selection."),
                    }
                })
                .transpose()?;
            if amount.is_some() && reconciled {
                bail!("A reconciled transaction's amount is locked.");
            }
            if date.is_some() && reconciled {
                bail!("A reconciled transaction's date is locked.");
            }
            if category_id.is_some() || date.is_some() || amount.is_some() || payee.is_some() {
                let transfer_payee = row["payeeId"]
                    .as_str()
                    .and_then(|id| editor.entity(id))
                    .is_some_and(|payee| payee["targetAccountId"].is_string());
                let split = row["categoryId"] == ob_model::ids::SPLIT
                    || row["subTransactions"].as_array().is_some_and(|lines| {
                        lines
                            .iter()
                            .any(|line| line["isTombstone"] != true && line["isDeleted"] != true)
                    });
                if split
                    || transfer_payee
                    || row["transferTransactionId"].is_string()
                    || row["targetAccountId"].is_string()
                {
                    bail!("Split and transfer transactions cannot change date, amount, category, or payee here.");
                }
            }
            if category_id.is_some()
                && !row["accountId"]
                    .as_str()
                    .and_then(|id| editor.entity(id))
                    .is_some_and(|account| account["onBudget"] == true)
            {
                bail!("Only on-budget transactions can be recategorized here.");
            }
            let changes = TransactionChanges {
                memo: field("memo")?,
                flag: field("flag")?,
                check_number: field("checkNumber")?,
                category_id,
                date,
                amount,
                payee,
                ..TransactionChanges::default()
            };
            if changes == TransactionChanges::default() {
                bail!("No transaction details were changed.");
            }
            editor.edit_transaction(id, changes)?;
        }
        "delete" => {
            let other = row["transferTransactionId"]
                .as_str()
                .and_then(|id| editor.entity(id));
            if reconciled || other.is_some_and(|row| row["cleared"] == "Reconciled") {
                bail!("A reconciled transaction or transfer must be handled in YNAB 4.");
            }
            editor.delete_transaction(id)?;
        }
        _ => bail!("Unknown transaction action."),
    }
    Ok(())
}

// Keep unwinding on the Rust side of the C ABI and put errors in the same JSON
// envelope as successful calls. Dart copies the returned UTF-8 and releases the
// Rust allocation with ob_mobile_free.
fn response(call: impl FnOnce() -> Result<Value> + std::panic::UnwindSafe) -> *mut c_char {
    let result = std::panic::catch_unwind(call)
        .unwrap_or_else(|_| Err(anyhow::anyhow!("Could not process the budget archive.")));
    let value = match result {
        Ok(value) => value,
        Err(error) => json!({"error": error.to_string()}),
    };
    CString::new(value.to_string())
        .expect("JSON escapes nul characters")
        .into_raw()
}

/// Returns an owned UTF-8 JSON response containing the merged budget or an error.
///
/// # Safety
/// Both pointers must address valid nul-terminated strings for the duration of
/// the call. The caller owns an empty, private staging directory.
#[no_mangle]
pub unsafe extern "C" fn ob_mobile_read_archive(
    source: *const c_char,
    staging: *const c_char,
) -> *mut c_char {
    response(|| {
        let source = unsafe { CStr::from_ptr(source) }.to_str()?;
        let staging = unsafe { CStr::from_ptr(staging) }.to_str()?;
        let loaded = read_archive(Path::new(source), Path::new(staging))?;
        Ok(json!({
            "budget": loaded.raw,
            "knowledge": loaded.knowledge.iter().collect::<std::collections::BTreeMap<_, _>>(),
            "hasConflicts": !loaded.report.conflicts.is_empty() || !loaded.report.orphans.is_empty(),
        }))
    })
}

fn decode_calculation_budget(input: &[u8]) -> Result<ob_model::Budget> {
    let mut budget: ob_model::Budget = serde_json::from_slice(input)?;
    // Some mobile snapshots use isDeleted instead of the package's isTombstone.
    let deleted = |extra: &serde_json::Map<String, Value>| {
        extra.get("isDeleted").and_then(Value::as_bool) == Some(true)
    };
    for account in &mut budget.accounts {
        account.header.is_tombstone |= deleted(&account.extra);
    }
    for payee in &mut budget.payees {
        payee.header.is_tombstone |= deleted(&payee.extra);
    }
    for transaction in &mut budget.transactions {
        transaction.header.is_tombstone |= deleted(&transaction.extra);
        for line in transaction.sub_transactions.iter_mut().flatten() {
            line.header.is_tombstone |= deleted(&line.extra);
        }
    }
    for month in &mut budget.monthly_budgets {
        month.header.is_tombstone |= deleted(&month.extra);
        for category in month.monthly_sub_category_budgets.iter_mut().flatten() {
            category.header.is_tombstone |= deleted(&category.extra);
        }
    }
    Ok(budget)
}

/// Returns cleared and uncleared account totals in milliunits.
///
/// # Safety
/// The input must point to a valid nul-terminated JSON string during the call.
#[no_mangle]
pub unsafe extern "C" fn ob_mobile_account_totals(input: *const c_char) -> *mut c_char {
    response(|| {
        let budget = decode_calculation_budget(unsafe { CStr::from_ptr(input) }.to_bytes())?;
        let totals: serde_json::Map<String, Value> = ob_engine::account_balances(&budget)
            .into_iter()
            .map(|account| {
                (
                    account.account_id,
                    json!({
                        "cleared": account.cleared.milli(),
                        "uncleared": account.uncleared.milli(),
                    }),
                )
            })
            .collect();
        Ok(Value::Object(totals))
    })
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueuedTransaction {
    id: String,
    account: String,
    date: Date,
    amount: i64,
    category: Option<String>,
    target_account: Option<String>,
    #[serde(default)]
    splits: Vec<QueuedSplit>,
}

#[derive(serde::Deserialize)]
struct QueuedSplit {
    amount: i64,
    category: Option<String>,
}

fn project_queue(budget: &mut ob_model::Budget, queue: Vec<QueuedTransaction>) -> Result<()> {
    let on_budget: std::collections::HashSet<_> = budget
        .live_accounts()
        .filter(|account| account.on_budget)
        .map(|account| account.header.entity_id.clone())
        .collect();
    for entry in queue {
        let source_on_budget = on_budget.contains(&entry.account);
        let is_transfer = entry.target_account.is_some();
        let (account, amount) = if let Some(target) = entry.target_account {
            match (source_on_budget, on_budget.contains(&target)) {
                (true, false) => (entry.account, entry.amount),
                (false, true) => (
                    target,
                    entry
                        .amount
                        .checked_neg()
                        .context("Invalid transfer amount")?,
                ),
                _ => continue,
            }
        } else if source_on_budget {
            (entry.account, entry.amount)
        } else {
            continue;
        };
        let splits: Vec<_> = entry
            .splits
            .iter()
            .filter(|_| !is_transfer)
            .enumerate()
            .map(|(index, split)| {
                json!({
                    "entityId": format!("phone-{}-{index}", entry.id),
                    "entityType": "subTransaction",
                    "amount": Money::from_milli(split.amount),
                    "categoryId": split.category,
                })
            })
            .collect();
        let category = if splits.is_empty() {
            entry.category.as_deref()
        } else {
            Some(ob_model::ids::SPLIT)
        };
        budget.transactions.push(serde_json::from_value(json!({
            "entityId": format!("phone-{}", entry.id),
            "entityType": "transaction",
            "accountId": account,
            "date": entry.date,
            "amount": Money::from_milli(amount),
            "categoryId": category,
            "subTransactions": splits,
        }))?);
    }
    Ok(())
}

/// Returns Available to Budget and category totals for a month in milliunits.
///
/// # Safety
/// All inputs must point to valid nul-terminated strings during the call.
#[no_mangle]
pub unsafe extern "C" fn ob_mobile_month_summary_with_queue(
    input: *const c_char,
    month: *const c_char,
    queue: *const c_char,
) -> *mut c_char {
    response(|| {
        let mut budget = decode_calculation_budget(unsafe { CStr::from_ptr(input) }.to_bytes())?;
        let queue = serde_json::from_slice(unsafe { CStr::from_ptr(queue) }.to_bytes())?;
        project_queue(&mut budget, queue)?;
        let month: Month = unsafe { CStr::from_ptr(month) }.to_str()?.parse()?;
        let summaries = ob_engine::compute_months(&budget, month);
        let Some(summary) = summaries.last() else {
            return Ok(json!({"available": 0, "categories": {}}));
        };
        let categories: serde_json::Map<String, Value> = summary
            .categories
            .iter()
            .map(|row| {
                (
                    row.category_id.clone(),
                    json!({
                        "budgeted": row.budgeted.milli(),
                        "activity": row.activity.milli(),
                        "balance": row.balance.milli(),
                        "carriesOverspending": row.balance.is_negative()
                            && row.overspending == OverspendingHandling::Confined,
                    }),
                )
            })
            .collect();
        Ok(json!({"available": summary.available.milli(), "categories": categories}))
    })
}

/// Writes a budget edit to a new ZIP and returns an owned JSON result.
///
/// # Safety
/// All pointers must address valid nul-terminated strings during the call.
/// The caller owns an empty private staging directory and an unused output path.
#[no_mangle]
pub unsafe extern "C" fn ob_mobile_write_budget_edit(
    source: *const c_char,
    staging: *const c_char,
    output: *const c_char,
    request: *const c_char,
) -> *mut c_char {
    response(|| {
        let source = unsafe { CStr::from_ptr(source) }.to_str()?;
        let staging = unsafe { CStr::from_ptr(staging) }.to_str()?;
        let output = unsafe { CStr::from_ptr(output) }.to_str()?;
        let request = serde_json::from_slice(unsafe { CStr::from_ptr(request) }.to_bytes())?;
        write_budget_edit(
            Path::new(source),
            Path::new(staging),
            Path::new(output),
            &request,
        )?;
        Ok(json!({"ok": true}))
    })
}

/// Runs one cloud sync step (see `sync.rs`) and returns an owned JSON result.
///
/// # Safety
/// The request must point to a valid nul-terminated JSON string during the call.
#[no_mangle]
pub unsafe extern "C" fn ob_mobile_sync(request: *const c_char) -> *mut c_char {
    response(|| {
        let request: Value = serde_json::from_slice(unsafe { CStr::from_ptr(request) }.to_bytes())?;
        sync::dispatch(&request)
    })
}

/// # Safety
/// The pointer must be a live response from this library and
/// must be freed exactly once.
#[no_mangle]
pub unsafe extern "C" fn ob_mobile_free(response: *mut c_char) {
    if !response.is_null() {
        drop(unsafe { CString::from_raw(response) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn account_totals_ffi_matches_the_shared_budget_fixture() -> Result<()> {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../test-fixtures/budget-parity.json"))?;
        let input = CString::new(fixture["budget"].to_string())?;
        let pointer = unsafe { ob_mobile_account_totals(input.as_ptr()) };
        let totals: Value =
            serde_json::from_slice(unsafe { CString::from_raw(pointer) }.as_bytes())?;
        let expected = fixture["cases"][0]["accountTotals"].as_object().unwrap();
        for (id, amounts) in expected {
            assert_eq!(totals[id]["cleared"], amounts[0]);
            assert_eq!(totals[id]["uncleared"], amounts[1]);
        }
        Ok(())
    }
    use std::io::Write;

    #[test]
    fn month_summary_ffi_matches_the_shared_budget_fixture() -> Result<()> {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../test-fixtures/budget-parity.json"))?;
        let input = CString::new(fixture["budget"].to_string())?;
        for case in fixture["cases"].as_array().unwrap() {
            let month = CString::new(case["month"].as_str().unwrap())?;
            let queue = CString::new(if case["includePending"] == true {
                fixture["pending"].to_string()
            } else {
                "[]".to_owned()
            })?;
            let pointer = unsafe {
                ob_mobile_month_summary_with_queue(input.as_ptr(), month.as_ptr(), queue.as_ptr())
            };
            let summary: Value =
                serde_json::from_slice(unsafe { CString::from_raw(pointer) }.as_bytes())?;
            assert_eq!(summary["available"], case["available"]);
            for (id, balance) in case["categoryBalances"].as_object().unwrap() {
                assert_eq!(
                    summary["categories"][id]["balance"].as_i64().unwrap_or(0),
                    balance.as_i64().unwrap()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn calculation_snapshot_normalizes_legacy_deletions() -> Result<()> {
        let input = json!({
            "accounts": [{"entityId":"deleted", "entityType":"account", "accountType":"Checking", "isDeleted":true}],
            "payees": [{"entityId":"deleted", "entityType":"payee", "isDeleted":true}],
            "transactions": [
                {"entityId":"tx", "entityType":"transaction", "accountId":"checking", "date":"2026-11-01",
                 "isDeleted":true, "isTombstone":false,
                 "subTransactions":[{"entityId":"split", "entityType":"subTransaction", "isDeleted":true}]}
            ],
            "monthlyBudgets": [
                {"entityId":"month", "entityType":"monthlyBudget", "month":"2026-11-01", "isDeleted":true,
                 "monthlySubCategoryBudgets":[{"entityId":"allocation", "entityType":"monthlySubCategoryBudget",
                    "categoryId":"food", "isDeleted":true}]}
            ]
        });
        let budget = decode_calculation_budget(input.to_string().as_bytes())?;
        assert_eq!(budget.live_accounts().count(), 0);
        assert_eq!(budget.live_transactions().count(), 0);
        assert!(budget.payees[0].header.is_tombstone);
        assert!(budget.transactions[0].splits()[0].header.is_tombstone);
        assert!(budget.monthly_budgets[0].header.is_tombstone);
        assert!(
            budget.monthly_budgets[0].category_budgets()[0]
                .header
                .is_tombstone
        );
        Ok(())
    }

    #[test]
    fn reads_and_exports_a_zipped_package_with_versioned_edits() {
        let root = std::env::temp_dir().join(format!("ob-mobile-zip-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let result = (|| -> Result<Value> {
            let archive = root.join("budget.zip");
            let mut zip = ZipWriter::new(File::create(&archive)?);
            for (path, content) in [
                (
                    "Demo.ynab4/Budget.ymeta",
                    json!({"relativeDataFolderName":"data"}),
                ),
                (
                    "Demo.ynab4/data/device/Budget.yfull",
                    json!({
                        "fileMetaData": {"currentKnowledge":"A-1", "budgetDataVersion":"4.2"},
                        "masterCategories": [{
                          "entityId":"MasterCategory/1", "entityType":"masterCategory", "entityVersion":"A-1", "name":"Everyday",
                          "subCategories":[{"entityId":"Category/1","entityType":"category",
                            "entityVersion":"A-1","masterCategoryId":"MasterCategory/1","name":"Food"},
                            {"entityId":"Category/2","entityType":"category",
                            "entityVersion":"A-1","masterCategoryId":"MasterCategory/1","name":"Travel"}]
                        }],
                        "accounts": [{"entityId":"account","entityType":"account",
                            "entityVersion":"A-1","accountName":"Checking","accountType":"Checking","onBudget":true}],
                        "scheduledTransactions": [{
                            "entityId":"ScheduledTransaction/1","entityType":"scheduledTransaction",
                            "entityVersion":"A-1","accountId":"account","date":"2026-11-09",
                            "amount":-7,"frequency":"Monthly"
                        }],
                        "transactions": [
                            {"entityId":"Transaction/1","entityType":"transaction","entityVersion":"A-1",
                             "accountId":"account","date":"2026-11-01","amount":-10,"cleared":"Uncleared","accepted":false},
                            {"entityId":"Transaction/2","entityType":"transaction","entityVersion":"A-1",
                             "accountId":"account","date":"2026-11-02","amount":-5,"cleared":"Uncleared","accepted":true}
                        ]
                    }),
                ),
                (
                    "Demo.ynab4/data/device/A-1_A-2.ydiff",
                    json!({
                        "startVersion":"A-1", "endVersion":"A-2",
                        "items":[{"entityId":"account","entityType":"account",
                            "entityVersion":"A-2","accountName":"Updated","accountType":"Checking","onBudget":true}]
                    }),
                ),
            ] {
                zip.start_file(path, SimpleFileOptions::default())?;
                zip.write_all(content.to_string().as_bytes())?;
            }
            zip.start_file("notes.txt", SimpleFileOptions::default())?;
            zip.write_all(b"keep this")?;
            zip.finish()?;
            let staged = root.join("staged");
            fs::create_dir(&staged)?;
            let initial = Value::Object(read_archive(&archive, &staged)?.raw);
            assert_eq!(initial["accounts"][0]["accountName"], "Updated");
            let original = fs::read(&archive)?;
            let first_stage = root.join("first-stage");
            let second_stage = root.join("second-stage");
            let third_stage = root.join("third-stage");
            let final_stage = root.join("final-stage");
            for stage in [&first_stage, &second_stage, &third_stage, &final_stage] {
                fs::create_dir(stage)?;
            }
            let mut request = json!({
                "month":"2026-11", "category":"Category/1", "milli":12500,
                "device":"37f99475-2668-4b91-833b-59ab6d37a104"
            });
            let first_zip = root.join("first.zip");
            let final_zip = root.join("final.zip");
            write_budget_edit(&archive, &first_stage, &first_zip, &request)?;
            request["action"] = json!("move");
            request["target"] = json!("Category/2");
            request["milli"] = json!(3750);
            let moved_zip = root.join("moved.zip");
            write_budget_edit(&first_zip, &second_stage, &moved_zip, &request)?;
            request["action"] = json!("overspending");
            request["handling"] = json!("confined");
            write_budget_edit(&moved_zip, &third_stage, &final_zip, &request)?;
            let mut latest = final_zip;
            for (change, id) in [
                ("approve", "Transaction/1"),
                ("clear", "Transaction/1"),
                ("memo", "Transaction/1"),
                ("details", "Transaction/1"),
                ("delete", "Transaction/2"),
            ] {
                let stage = root.join(format!("{change}-stage"));
                fs::create_dir(&stage)?;
                let output = root.join(format!("{change}.zip"));
                write_budget_edit(
                    &latest,
                    &stage,
                    &output,
                    &json!({
                        "action":"transaction","change":change,"transaction":id,"memo":"Added on mobile",
                        "flag":"Purple","checkNumber":"0042","category":"Category/2","date":"2026-12-02","milli":-13525,"payee":{"name":"Corner shop"},
                        "device":"37f99475-2668-4b91-833b-59ab6d37a104"
                    }),
                )?;
                latest = output;
            }
            let scheduled_stage = root.join("scheduled-stage");
            fs::create_dir(&scheduled_stage)?;
            let scheduled_zip = root.join("scheduled.zip");
            request["action"] = json!("enterScheduled");
            request["today"] = json!("2026-11-15");
            write_budget_edit(&latest, &scheduled_stage, &scheduled_zip, &request)?;
            let retry_stage = root.join("retry-stage");
            fs::create_dir(&retry_stage)?;
            let retry_zip = root.join("retry.zip");
            let error =
                write_budget_edit(&scheduled_zip, &retry_stage, &retry_zip, &request).unwrap_err();
            assert_eq!(error.to_string(), "No new scheduled transactions are due.");
            assert!(!retry_zip.exists());
            let latest = scheduled_zip;
            assert_eq!(fs::read(&archive)?, original);
            let mut result = ZipArchive::new(File::open(&latest)?)?;
            let mut notes = String::new();
            result.by_name("notes.txt")?.read_to_string(&mut notes)?;
            assert_eq!(notes, "keep this");
            let loaded = ob_format::open(ob_format::extract_budget_zip(&latest, &final_stage)?)?;
            assert_eq!(loaded.devices.len(), 1);
            Ok(Value::Object(loaded.raw))
        })();
        fs::remove_dir_all(root).unwrap();
        let budget = result.unwrap();
        let entered = budget["transactions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["entityId"] == "ScheduledTransaction/1_2026-11-09_0")
            .unwrap();
        assert_eq!(entered["dateEnteredFromSchedule"], "2026-11-15");
        assert_eq!(entered["accepted"], false);
        assert_eq!(budget["scheduledTransactions"][0]["date"], "2026-12-09");
        assert_eq!(budget["accounts"][0]["accountName"], "Updated");
        let allocations = budget["monthlyBudgets"][0]["monthlySubCategoryBudgets"]
            .as_array()
            .unwrap();
        let food = allocations
            .iter()
            .find(|row| row["categoryId"] == "Category/1")
            .unwrap();
        let travel = allocations
            .iter()
            .find(|row| row["categoryId"] == "Category/2")
            .unwrap();
        assert_eq!(food["budgeted"], 8.75);
        assert_eq!(travel["budgeted"], 3.75);
        assert_eq!(food["overspendingHandling"], "Confined");
        let transactions = budget["transactions"].as_array().unwrap();
        let first = transactions
            .iter()
            .find(|row| row["entityId"] == "Transaction/1")
            .unwrap();
        assert_eq!(first["accepted"], true);
        assert_eq!(first["cleared"], "Cleared");
        assert_eq!(first["memo"], "Added on mobile");
        assert_eq!(first["flag"], "Purple");
        assert_eq!(first["checkNumber"], "0042");
        assert_eq!(first["categoryId"], "Category/2");
        assert_eq!(first["date"], "2026-12-02");
        assert_eq!(first["amount"], -13.525);
        let payee = budget["payees"]
            .as_array()
            .unwrap()
            .iter()
            .find(|payee| payee["entityId"] == first["payeeId"])
            .unwrap();
        assert_eq!(payee["name"], "Corner shop");
        assert!(!transactions
            .iter()
            .any(|row| row["entityId"] == "Transaction/2" && row["isTombstone"] != true));
    }
}
