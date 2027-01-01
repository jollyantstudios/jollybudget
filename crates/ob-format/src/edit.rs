//! Writing changes to a budget.
//!
//! The app joins the budget as one more device, the same way a second YNAB 4
//! install does. It never rewrites another device's files. Each save writes:
//!
//! - `data1~X/<device GUID>/<start>_<D>-<n>.ydiff`: the changed entities, each stamped
//!   with this device's next version (`D-1`, `D-2`, ...). `<start>` is the full version
//!   vector before the edits, e.g. `A-88,B-122,C-0_C-3.ydiff`, matching YNAB's naming.
//! - `data1~X/devices/<D>.ydevice`: this device's knowledge after the save.
//!
//! YNAB 4 merges the diff the next time it opens the budget.

use crate::package::{open, LoadedBudget};
use crate::store::{Store, CHILD_SPECS};
use crate::Error;
use indexmap::IndexMap;
use ob_model::{
    ids, AccountType, Budget, Date, Frequency, Money, Month, OverspendingHandling, VersionStamp,
    VersionVector,
};
use serde_json::{json, Map, Value};

mod bulk;
mod import;
mod manage;
mod order;
pub use bulk::{rule_matches, MoveReport, PayeeRule, RULE_OPERATORS};
pub use import::{ImportOptions, ImportReport};
pub use manage::AccountChange;
use std::fs;
use std::path::{Path, PathBuf};

/// Who is writing: one GUID per installation, kept by the caller between runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub guid: String,
    pub friendly_name: String,
}

impl DeviceIdentity {
    /// A new identity with a random GUID in YNAB's uppercase form.
    pub fn generate(friendly_name: impl Into<String>) -> Self {
        DeviceIdentity {
            guid: uuid::Uuid::new_v4().to_string().to_uppercase(),
            friendly_name: friendly_name.into(),
        }
    }
}

/// Who receives a new transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PayeeRef {
    None,
    /// An existing payee's entity ID.
    Id(String),
    /// Matched case-insensitively to an existing payee, or created.
    Name(String),
}

/// One line of a split transaction.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSplit {
    pub amount: Money,
    pub category_id: Option<String>,
    pub memo: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewAccount {
    pub name: String,
    pub account_type: AccountType,
    pub on_budget: bool,
    /// Recorded as a cleared "Starting Balance" transaction on `date`.
    pub balance: Money,
    pub date: Date,
}

/// Money moved between two of the budget's accounts.
#[derive(Debug, Clone, PartialEq)]
pub struct NewTransfer {
    pub from_account_id: String,
    pub to_account_id: String,
    pub date: Date,
    /// Positive: the amount leaving `from` and arriving in `to`.
    pub amount: Money,
    /// Required only when one account is on budget and the other is not: the category for
    /// the on-budget side. Must be empty otherwise.
    pub category_id: Option<String>,
    pub memo: Option<String>,
    pub cleared: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewTransaction {
    pub account_id: String,
    pub date: Date,
    /// Negative for money leaving the account.
    pub amount: Money,
    pub payee: PayeeRef,
    /// A category ID, `Category/__ImmediateIncome__`, `Category/__DeferredIncome__`, or none.
    pub category_id: Option<String>,
    pub memo: Option<String>,
    pub cleared: bool,
    /// Two or more lines adding up to `amount` make it a split; `category_id` must then be empty.
    pub splits: Vec<NewSplit>,
}

/// Changes to an existing transaction; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransactionChanges {
    pub date: Option<Date>,
    pub amount: Option<Money>,
    pub payee: Option<PayeeRef>,
    /// `Some(None)` removes the category.
    pub category_id: Option<Option<String>>,
    /// `Some(None)` removes the memo.
    pub memo: Option<Option<String>>,
    pub cleared: Option<bool>,
    pub flag: Option<Option<String>>,
    pub check_number: Option<Option<String>>,
    /// Replaces the split lines (two or more, adding up to the amount).
    pub splits: Option<Vec<NewSplit>>,
    /// Existing split lines explicitly removed before matching the replacement lines.
    pub removed_split_ids: Vec<String>,
}

/// A new scheduled transaction (not a transfer).
#[derive(Debug, Clone, PartialEq)]
pub struct NewScheduled {
    pub account_id: String,
    /// The first (next) due date.
    pub date: Date,
    pub amount: Money,
    pub payee: PayeeRef,
    pub category_id: Option<String>,
    pub memo: Option<String>,
    pub frequency: Frequency,
    /// Split lines; leave `category_id` empty when given.
    pub splits: Vec<NewSplit>,
}

/// A new scheduled transfer between two accounts.
#[derive(Debug, Clone, PartialEq)]
pub struct NewScheduledTransfer {
    pub from_account_id: String,
    pub to_account_id: String,
    /// The first (next) due date.
    pub date: Date,
    /// How much moves from `from` to `to` (positive).
    pub amount: Money,
    /// Needed when the money leaves the budget (on-budget `from`, off-budget `to`).
    pub category_id: Option<String>,
    pub memo: Option<String>,
    pub frequency: Frequency,
}

/// Changes to a scheduled transaction; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScheduledChanges {
    /// The next due date.
    pub date: Option<Date>,
    pub amount: Option<Money>,
    pub payee: Option<PayeeRef>,
    /// `Some(None)` removes the category (and un-splits a split).
    pub category_id: Option<Option<String>>,
    /// `Some(None)` removes the memo.
    pub memo: Option<Option<String>>,
    pub frequency: Option<Frequency>,
    /// Replaces the split lines (two or more, adding up to the amount).
    pub splits: Option<Vec<NewSplit>>,
}

/// What entering due scheduled transactions did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EnterReport {
    /// Transactions entered: (transaction ID, scheduled transaction ID, due date).
    pub entered: Vec<(String, String, Date)>,
    /// Scheduled transactions left alone, with the reason.
    pub skipped: Vec<(String, String)>,
}

/// What a reconciliation changed.
#[derive(Debug, Clone, PartialEq)]
pub struct ReconcileReport {
    /// Cleared transactions now marked reconciled.
    pub reconciled: usize,
    /// The cleared balance on the statement date before reconciling.
    pub cleared_balance: Money,
    /// The adjustment transaction entered, if the statement differed: (ID, amount).
    pub adjustment: Option<(String, Money)>,
}

/// What a save wrote.
#[derive(Debug, Clone)]
pub struct SaveReport {
    pub diff_path: PathBuf,
    pub device_file: PathBuf,
    pub short_device_id: String,
    pub new_device: bool,
    pub start: VersionVector,
    pub end: VersionVector,
    pub items: usize,
}

/// A diff ready to write.
#[derive(Debug, Clone)]
pub struct DiffPreview {
    pub file_name: String,
    pub start: VersionVector,
    pub end: VersionVector,
    pub json: Value,
}

/// An open budget plus edits not yet saved.
pub struct Editor {
    loaded: LoadedBudget,
    base: Store,
    device: DeviceIdentity,
    short_id: String,
    new_device: bool,
    /// This device's counter when the budget was opened.
    start_counter: u64,
    /// The last counter handed out.
    counter: u64,
    pending: IndexMap<String, Value>,
}

const DATA_VERSION_FALLBACK: &str = "4.2";

/// The first short ID (A..Z, then AA..ZZ) no device or knowledge entry uses; YNAB 4 allows
/// 702 devices per budget.
fn next_short_id(loaded: &LoadedBudget) -> Option<String> {
    let used: std::collections::HashSet<String> = loaded
        .devices
        .iter()
        .map(|d| d.short_device_id.clone())
        .chain(loaded.knowledge.iter().map(|(d, _)| d.to_string()))
        .collect();
    let letters: Vec<String> = ('A'..='Z').map(String::from).collect();
    let pairs = letters
        .iter()
        .flat_map(|a| letters.iter().map(move |b| format!("{a}{b}")));
    letters
        .iter()
        .cloned()
        .chain(pairs)
        .find(|id| !used.contains(id))
}

/// Sets the nested child lists of an entity to null, as YNAB does in diff items.
/// Removes nested child lists from an entity before it is written to a diff. YNAB 4 never puts
/// them in diff items (children are items of their own), except a transaction's
/// `subTransactions`, which it writes (null when there are none). A master category written with
/// `"subCategories": null` makes YNAB 4 drop its categories and then fail to load the budget
/// ("Can't find parentEntityId").
fn null_children(v: &mut Value) {
    let ty = v
        .get("entityType")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if let Some(obj) = v.as_object_mut() {
        for (parent_ty, key, _, _) in CHILD_SPECS {
            if *parent_ty != ty {
                continue;
            }
            if *key == "subTransactions" {
                obj.insert(key.to_string(), Value::Null);
            } else {
                obj.remove(*key);
            }
        }
    }
}

fn money(m: Money) -> Value {
    serde_json::to_value(m).expect("money serializes")
}

/// The keys YNAB 4 writes for each entity type in its diffs, besides the sync header. Snapshots
/// drop null values, so an entity read from one is given its missing keys back before saving.
const YNAB_KEYS: &[(&str, &[&str])] = &[
    (
        "account",
        &[
            "accountName",
            "accountType",
            "hidden",
            "lastEnteredCheckNumber",
            "lastReconciledBalance",
            "lastReconciledDate",
            "note",
            "onBudget",
            "sortableIndex",
        ],
    ),
    (
        "category",
        &[
            "cachedBalance",
            "masterCategoryId",
            "name",
            "note",
            "sortableIndex",
            "type",
        ],
    ),
    (
        "masterCategory",
        &[
            "deleteable",
            "expanded",
            "name",
            "note",
            "sortableIndex",
            "type",
        ],
    ),
    ("monthlyBudget", &["month", "note"]),
    (
        "budgetMetaData",
        &[
            "budgetType",
            "currencyISOSymbol",
            "currencyLocale",
            "dateLocale",
            "strictBudget",
        ],
    ),
    (
        "payeeStringCondition",
        &["operand", "operator", "parentPayeeId"],
    ),
    (
        "monthlyCategoryBudget",
        &[
            "budgeted",
            "categoryId",
            "note",
            "overspendingHandling",
            "parentMonthlyBudgetId",
        ],
    ),
    (
        "payee",
        &[
            "autoFillAmount",
            "autoFillCategoryId",
            "autoFillMemo",
            "enabled",
            "name",
            "targetAccountId",
        ],
    ),
    (
        "transaction",
        &[
            "FITID",
            "YNABID",
            "accepted",
            "accountId",
            "amount",
            "categoryId",
            "checkNumber",
            "cleared",
            "date",
            "dateEnteredFromSchedule",
            "flag",
            "importedPayee",
            "matchedTransactions",
            "memo",
            "parentTransactionIdIfMatched",
            "payeeId",
            "source",
            "subTransactions",
            "targetAccountId",
            "transferTransactionId",
        ],
    ),
    (
        "scheduledTransaction",
        &[
            "FITID",
            "YNABID",
            "accepted",
            "accountId",
            "amount",
            "categoryId",
            "checkNumber",
            "cleared",
            "date",
            "dateEnteredFromSchedule",
            "flag",
            "frequency",
            "importedPayee",
            "matchedTransactions",
            "memo",
            "parentTransactionIdIfMatched",
            "payeeId",
            "source",
            "subTransactions",
            "targetAccountId",
            "transferTransactionId",
            "twiceAMonthStartDay",
        ],
    ),
    (
        "subTransaction",
        &[
            "amount",
            "categoryId",
            "checkNumber",
            "memo",
            "parentTransactionId",
            "targetAccountId",
            "transferTransactionId",
        ],
    ),
];

fn fill_ynab_keys(obj: &mut Map<String, Value>, ty: &str) {
    if let Some((_, keys)) = YNAB_KEYS.iter().find(|(t, _)| *t == ty) {
        for k in *keys {
            obj.entry(k.to_string()).or_insert(Value::Null);
        }
    }
}

fn new_guid() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

impl Editor {
    /// Opens a budget for editing as `device`. A device not yet in the budget gets the
    /// next free short ID; it is registered when the first change is saved.
    pub fn open(path: impl AsRef<Path>, device: DeviceIdentity) -> Result<Self, Error> {
        Self::from_loaded(open(path)?, device)
    }

    /// Starts editing a budget already read from disk, without reading it again. Saving still
    /// checks that the package has not changed since `loaded` was read.
    pub fn from_loaded(loaded: LoadedBudget, device: DeviceIdentity) -> Result<Self, Error> {
        let base = Store::from_snapshot(&loaded.raw);
        let existing = loaded
            .devices
            .iter()
            .find(|d| d.device_guid.eq_ignore_ascii_case(&device.guid));
        let (short_id, new_device) = match existing {
            Some(d) => (d.short_device_id.clone(), false),
            None => (
                next_short_id(&loaded).ok_or_else(|| {
                    Error::InvalidEdit(
                        "this budget already has 702 devices, the most YNAB 4 allows".into(),
                    )
                })?,
                true,
            ),
        };
        let start_counter = loaded.knowledge.get(&short_id);
        Ok(Editor {
            loaded,
            base,
            device,
            short_id,
            new_device,
            start_counter,
            counter: start_counter,
            pending: IndexMap::new(),
        })
    }

    /// The budget as it was read from disk, without unsaved edits.
    pub fn loaded(&self) -> &LoadedBudget {
        &self.loaded
    }

    /// The identity this editor writes as.
    pub fn device(&self) -> &DeviceIdentity {
        &self.device
    }

    pub fn short_device_id(&self) -> &str {
        &self.short_id
    }

    /// True if this device has not written to the budget before.
    pub fn is_new_device(&self) -> bool {
        self.new_device
    }

    pub fn has_changes(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Changed entities, in the order they will be written.
    pub fn pending(&self) -> impl Iterator<Item = &Value> {
        self.pending.values()
    }

    /// Knowledge including unsaved edits.
    pub fn knowledge(&self) -> VersionVector {
        let mut k = self.loaded.knowledge.clone();
        k.observe(&VersionStamp {
            device: self.short_id.clone(),
            counter: self.counter,
        });
        k
    }

    /// An entity as currently edited, flat (nested child lists set to null).
    pub fn entity(&self, id: &str) -> Option<Value> {
        let mut v = self
            .pending
            .get(id)
            .or_else(|| self.base.get(id))
            .cloned()?;
        null_children(&mut v);
        Some(v)
    }

    fn live_entity_of_type(&self, id: &str, ty: &str) -> Result<Value, Error> {
        let v = self
            .entity(id)
            .ok_or_else(|| Error::EntityNotFound(id.to_owned()))?;
        if v.get("entityType").and_then(Value::as_str) != Some(ty) {
            return Err(Error::InvalidEdit(format!("{id} is not a {ty}")));
        }
        if v.get("isTombstone").and_then(Value::as_bool) == Some(true) {
            return Err(Error::InvalidEdit(format!("{ty} {id} is deleted")));
        }
        Ok(v)
    }

    /// The budget including unsaved edits.
    pub fn budget(&self) -> Result<Budget, Error> {
        let mut store = self.base.clone();
        for v in self.pending.values() {
            store.put(v.clone());
        }
        let (raw, _, _) = store.assemble(&self.loaded.raw, &self.knowledge());
        serde_json::from_value(Value::Object(raw))
            .map_err(|e| Error::Model(self.loaded.path.clone(), e))
    }

    /// Records a changed or new entity, stamping it with this device's next version.
    pub fn put(&mut self, mut entity: Value) -> Result<(), Error> {
        let obj = entity
            .as_object_mut()
            .ok_or_else(|| Error::InvalidEdit("an entity must be a JSON object".into()))?;
        let id = obj
            .get("entityId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let ty = obj
            .get("entityType")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let (Some(id), Some(_)) = (id, ty) else {
            return Err(Error::InvalidEdit(
                "an entity needs entityId and entityType".into(),
            ));
        };
        let ty = obj
            .get("entityType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        // Sub-transactions are published inside their transaction (YNAB's SubTransactionVO is
        // not publishable without its parent), so they stay nested and get versions too.
        let subs = match obj.get_mut("subTransactions") {
            Some(Value::Array(a)) if ty == "transaction" || ty == "scheduledTransaction" => {
                Some(std::mem::take(a))
            }
            _ => None,
        };
        fill_ynab_keys(obj, &ty);
        self.stamp(obj);
        null_children(&mut entity);
        if let Some(mut subs) = subs {
            for sub in subs.iter_mut() {
                let o = sub.as_object_mut().ok_or_else(|| {
                    Error::InvalidEdit("a sub-transaction must be an object".into())
                })?;
                o.insert("entityType".into(), json!("subTransaction"));
                o.insert("parentTransactionId".into(), json!(id));
                if o.get("entityId").and_then(Value::as_str).is_none() {
                    o.insert("entityId".into(), json!(new_guid()));
                }
                fill_ynab_keys(o, "subTransaction");
                self.stamp(o);
            }
            entity["subTransactions"] = Value::Array(subs);
        }
        self.pending.shift_remove(&id);
        self.pending.insert(id, entity);
        Ok(())
    }

    fn stamp(&mut self, obj: &mut Map<String, Value>) {
        self.counter += 1;
        obj.insert(
            "entityVersion".into(),
            Value::String(format!("{}-{}", self.short_id, self.counter)),
        );
        obj.insert("madeWithKnowledge".into(), Value::Null);
        obj.insert("isResolvedConflict".into(), Value::Bool(false));
        obj.entry("isTombstone").or_insert(Value::Bool(false));
    }

    /// A transaction with its current sub-transactions nested, ready to publish again.
    fn transaction_aggregate(&self, id: &str) -> Result<Value, Error> {
        self.aggregate_of_type(id, "transaction")
    }

    /// A transaction or scheduled transaction with its split lines nested inside it.
    fn aggregate_of_type(&self, id: &str, ty: &str) -> Result<Value, Error> {
        let mut tx = self.live_entity_of_type(id, ty)?;
        let subs = match self.pending.get(id).and_then(|v| v.get("subTransactions")) {
            Some(Value::Array(a)) => a.clone(),
            _ => self
                .base
                .children(id, "subTransaction", "parentTransactionId"),
        };
        if !subs.is_empty() {
            tx["subTransactions"] = Value::Array(subs);
        }
        Ok(tx)
    }

    fn ensure_monthly_budget(&mut self, month: Month) -> Result<String, Error> {
        let id = ids::monthly_budget(month);
        let live = self
            .entity(&id)
            .is_some_and(|v| v.get("isTombstone").and_then(Value::as_bool) != Some(true));
        if !live {
            self.put(json!({
                "entityType": "monthlyBudget",
                "entityId": id,
                "month": month.first_day().to_string(),
                "note": null,
                "isTombstone": false
            }))?;
        }
        Ok(id)
    }

    /// Sets the note on a budget month without modifying that month's category allocations.
    pub fn set_month_note(&mut self, month: Month, note: &str) -> Result<(), Error> {
        let id = ids::monthly_budget(month);
        let note = if note.trim().is_empty() { "" } else { note };
        let mut row = match self.entity(&id) {
            Some(row) if row["isTombstone"].as_bool() != Some(true) => row,
            _ if note.is_empty() => return Ok(()),
            _ => json!({
                "entityType": "monthlyBudget",
                "entityId": id,
                "month": month.first_day().to_string(),
                "isTombstone": false
            }),
        };
        if row["note"].as_str().unwrap_or_default() == note {
            return Ok(());
        }
        row["note"] = json!(note);
        self.put(row)
    }

    fn monthly_category_budget(&mut self, month: Month, category_id: &str) -> Result<Value, Error> {
        self.live_entity_of_type(category_id, "category")?;
        let mb = self.ensure_monthly_budget(month)?;
        let id = ids::monthly_category_budget(month, category_id);
        Ok(match self.entity(&id) {
            Some(mut v) => {
                v["isTombstone"] = Value::Bool(false);
                v
            }
            None => json!({
                "entityType": "monthlyCategoryBudget",
                "entityId": id,
                "categoryId": category_id,
                "parentMonthlyBudgetId": mb,
                "budgeted": 0,
                "overspendingHandling": null,
                "note": null
            }),
        })
    }

    /// Updates the display locales in the existing versioned budget metadata.
    pub fn set_budget_locales(
        &mut self,
        code: Option<&str>,
        currency: &str,
        date: &str,
    ) -> Result<(), Error> {
        let mut metadata = self
            .budget()?
            .budget_meta_data
            .and_then(|meta| self.entity(&meta.header.entity_id))
            .ok_or_else(|| Error::InvalidEdit("Budget metadata is missing.".into()))?;
        let currency_changed = metadata["currencyLocale"].as_str().unwrap_or("en_US") != currency;
        let date_changed = metadata["dateLocale"].as_str().unwrap_or("en_US") != date;
        if code.is_none() && !currency_changed && !date_changed {
            return Ok(());
        }
        if currency_changed {
            metadata["currencyLocale"] = json!(currency);
        }
        if let Some(code) = code {
            metadata["currencyISOSymbol"] = json!(code);
        }
        if date_changed {
            metadata["dateLocale"] = json!(date);
        }
        self.put(metadata)
    }

    /// Sets the amount budgeted for a category in a month.
    pub fn set_budgeted(
        &mut self,
        month: Month,
        category_id: &str,
        amount: Money,
    ) -> Result<(), Error> {
        let mut mcb = self.monthly_category_budget(month, category_id)?;
        mcb["budgeted"] = money(amount);
        self.put(mcb)
    }

    /// Moves an allocation between two categories in one month.
    pub fn move_budgeted(
        &mut self,
        month: Month,
        source: &str,
        target: &str,
        amount: Money,
    ) -> Result<(), Error> {
        if source == target || !amount.is_positive() {
            return Err(Error::InvalidEdit(
                "Choose distinct categories and a positive amount to move.".into(),
            ));
        }
        self.live_entity_of_type(source, "category")?;
        self.live_entity_of_type(target, "category")?;
        let budget = self.budget()?;
        let monthly = budget
            .monthly_budgets
            .iter()
            .find(|row| !row.header.is_tombstone && row.month() == month);
        let allocation = |id: &str| {
            monthly
                .and_then(|row| {
                    row.category_budgets()
                        .iter()
                        .find(|line| !line.header.is_tombstone && line.category_id == id)
                })
                .and_then(|line| line.budgeted)
                .unwrap_or(Money::ZERO)
                .milli()
        };
        let from = allocation(source)
            .checked_sub(amount.milli())
            .ok_or_else(|| Error::InvalidEdit("Source allocation is out of range.".into()))?;
        let to = allocation(target)
            .checked_add(amount.milli())
            .ok_or_else(|| Error::InvalidEdit("Destination allocation is out of range.".into()))?;
        self.set_budgeted(month, source, Money::from_milli(from))?;
        self.set_budgeted(month, target, Money::from_milli(to))
    }

    /// Sets the overspending arrow for a category from a month on (`None`: same as before).
    pub fn set_overspending_handling(
        &mut self,
        month: Month,
        category_id: &str,
        handling: Option<OverspendingHandling>,
    ) -> Result<(), Error> {
        let mut mcb = self.monthly_category_budget(month, category_id)?;
        mcb["overspendingHandling"] =
            handling.map_or(Value::Null, |h| Value::String(h.to_string()));
        self.put(mcb)
    }

    fn resolve_payee(
        &mut self,
        payee: &PayeeRef,
        category_id: Option<&str>,
        amount: Money,
    ) -> Result<Option<String>, Error> {
        match payee {
            PayeeRef::None => Ok(None),
            PayeeRef::Id(id) => {
                self.live_entity_of_type(id, "payee")?;
                Ok(Some(id.clone()))
            }
            PayeeRef::Name(name) => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Error::InvalidEdit("payee name is empty".into()));
                }
                let budget = self.budget()?;
                let existing = budget.payees.iter().find(|p| {
                    !p.header.is_tombstone
                        && p.target_account_id.is_none()
                        && p.name
                            .as_deref()
                            .is_some_and(|n| n.eq_ignore_ascii_case(name))
                });
                if let Some(p) = existing {
                    return Ok(Some(p.header.entity_id.clone()));
                }
                let id = new_guid();
                self.put(json!({
                    "entityType": "payee",
                    "entityId": id,
                    "name": name,
                    "enabled": true,
                    "autoFillCategoryId": category_id,
                    "autoFillMemo": null,
                    "autoFillAmount": money(amount),
                    "targetAccountId": null
                }))?;
                Ok(Some(id))
            }
        }
    }

    /// Adds a transaction (not a transfer or split) and returns its ID.
    pub fn add_transaction(&mut self, tx: NewTransaction) -> Result<String, Error> {
        self.add_transaction_with_id(tx, new_guid())
    }

    pub fn add_transaction_with_id(
        &mut self,
        tx: NewTransaction,
        id: String,
    ) -> Result<String, Error> {
        self.live_entity_of_type(&tx.account_id, "account")?;
        if let Some(c) = tx.category_id.as_deref() {
            if c == ids::SPLIT {
                return Err(Error::InvalidEdit(
                    "split transactions are not supported yet".into(),
                ));
            }
            if c != ids::IMMEDIATE_INCOME && c != ids::DEFERRED_INCOME {
                self.live_entity_of_type(c, "category")?;
            }
        }
        let mut subs = Vec::new();
        if !tx.splits.is_empty() {
            if tx.category_id.is_some() {
                return Err(Error::InvalidEdit(
                    "a split transaction takes its categories from its lines".into(),
                ));
            }
            if tx.splits.len() < 2 {
                return Err(Error::InvalidEdit(
                    "a split needs at least two lines".into(),
                ));
            }
            let total: Money = tx.splits.iter().map(|s| s.amount).sum();
            if total != tx.amount {
                return Err(Error::InvalidEdit(format!(
                    "split lines add up to {total}, not {}",
                    tx.amount
                )));
            }
            for line in &tx.splits {
                if let Some(c) = line.category_id.as_deref() {
                    if c != ids::IMMEDIATE_INCOME && c != ids::DEFERRED_INCOME {
                        self.live_entity_of_type(c, "category")?;
                    }
                }
                subs.push(json!({
                    "entityType": "subTransaction",
                    "entityId": new_guid(),
                    "amount": money(line.amount),
                    "categoryId": line.category_id,
                    "memo": line.memo,
                    "checkNumber": null,
                    "targetAccountId": null,
                    "transferTransactionId": null
                }));
            }
        }
        let category_id = if subs.is_empty() {
            tx.category_id.clone()
        } else {
            Some(ids::SPLIT.to_owned())
        };
        let payee_id = self.resolve_payee(
            &tx.payee,
            category_id.as_deref().filter(|c| *c != ids::SPLIT),
            tx.amount,
        )?;
        self.put(json!({
            "entityType": "transaction",
            "entityId": id,
            "accountId": tx.account_id,
            "date": tx.date.to_string(),
            "amount": money(tx.amount),
            "payeeId": payee_id,
            "categoryId": category_id,
            "memo": tx.memo,
            "cleared": if tx.cleared { "Cleared" } else { "Uncleared" },
            "accepted": true,
            "flag": null,
            "checkNumber": null,
            "source": null,
            "importedPayee": null,
            "targetAccountId": null,
            "transferTransactionId": null,
            "dateEnteredFromSchedule": null,
            "parentTransactionIdIfMatched": null,
            "subTransactions": if subs.is_empty() { Value::Null } else { Value::Array(subs) },
            "matchedTransactions": null,
            "YNABID": null,
            "FITID": null
        }))?;
        self.update_payee_autofill(payee_id.as_deref(), tx.amount, category_id.as_deref())?;
        Ok(id)
    }

    /// Deletes a transaction (both sides, for a transfer).
    pub fn delete_transaction(&mut self, id: &str) -> Result<(), Error> {
        let mut tx = self.transaction_aggregate(id)?;
        let other = tx
            .get("transferTransactionId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        tx["isTombstone"] = Value::Bool(true);
        self.put(tx)?;
        if let Some(other) = other {
            if let Ok(mut t) = self.transaction_aggregate(&other) {
                t["isTombstone"] = Value::Bool(true);
                self.put(t)?;
            }
        }
        Ok(())
    }

    /// The account's transfer payee (`Payee/Transfer:<account>`), created if missing.
    fn ensure_transfer_payee(
        &mut self,
        account_id: &str,
        account_name: &str,
    ) -> Result<String, Error> {
        let id = ids::transfer_payee(account_id);
        if self.entity(&id).is_none() {
            self.put(json!({
                "entityType": "payee",
                "entityId": id,
                "name": format!("Transfer : {account_name}"),
                "enabled": true,
                "autoFillCategoryId": null,
                "autoFillMemo": null,
                "autoFillAmount": 0,
                "targetAccountId": account_id
            }))?;
        }
        Ok(id)
    }

    /// Adds an account with its transfer payee and a cleared Starting Balance transaction,
    /// as YNAB 4 does. Returns the account ID.
    pub fn add_account(&mut self, account: NewAccount) -> Result<String, Error> {
        let name = account.name.trim().to_owned();
        if name.is_empty() {
            return Err(Error::InvalidEdit("account name is empty".into()));
        }
        let budget = self.budget()?;
        if budget
            .live_accounts()
            .any(|a| a.account_name.eq_ignore_ascii_case(&name))
        {
            return Err(Error::InvalidEdit(format!(
                "there is already an account named {name:?}"
            )));
        }
        // A debt owed when the account is added goes in a Pre-YNAB Debt category, as in YNAB 4.
        let pre_ynab_debt =
            account.on_budget && account.account_type.is_debt() && account.balance.is_negative();
        // YNAB 4's sort-index scheme: halfway from the last account to the 32-bit limit.
        let sortable = Self::append_index(budget.live_accounts().filter_map(|a| a.sortable_index));
        let id = new_guid();
        self.put(json!({
            "entityType": "account",
            "entityId": id,
            "accountName": name,
            "accountType": account.account_type.as_str(),
            "onBudget": account.on_budget,
            "hidden": false,
            "sortableIndex": sortable,
            "note": null,
            "lastReconciledDate": null,
            "lastReconciledBalance": 0,
            "lastEnteredCheckNumber": -1
        }))?;
        self.ensure_transfer_payee(&id, &name)?;

        let starting = budget
            .payees
            .iter()
            .find(|p| {
                !p.header.is_tombstone
                    && p.target_account_id.is_none()
                    && p.name.as_deref() == Some("Starting Balance")
            })
            .map(|p| p.header.entity_id.clone());
        let payee_id = match starting {
            Some(p) => p,
            None => {
                let p = new_guid();
                self.put(json!({
                    "entityType": "payee",
                    "entityId": p,
                    "name": "Starting Balance",
                    "enabled": false,
                    "autoFillCategoryId": null,
                    "autoFillMemo": null,
                    "autoFillAmount": 0,
                    "targetAccountId": null
                }))?;
                p
            }
        };
        let category = if pre_ynab_debt {
            Some(self.add_pre_ynab_debt_category(&id, &name)?)
        } else {
            account.on_budget.then(|| ids::IMMEDIATE_INCOME.to_owned())
        };
        self.put(json!({
            "entityType": "transaction",
            "entityId": new_guid(),
            "accountId": id,
            "date": account.date.to_string(),
            "amount": money(account.balance),
            "payeeId": payee_id,
            "categoryId": category,
            "memo": null,
            "cleared": "Cleared",
            "accepted": true,
            "flag": null,
            "checkNumber": null,
            "source": null,
            "importedPayee": null,
            "targetAccountId": null,
            "transferTransactionId": null,
            "dateEnteredFromSchedule": null,
            "parentTransactionIdIfMatched": null,
            "subTransactions": null,
            "matchedTransactions": null,
            "YNABID": null,
            "FITID": null
        }))?;
        Ok(id)
    }

    /// Adds a transfer: two linked transactions, each paid to the other account's transfer
    /// payee. Returns (outgoing ID, incoming ID).
    pub fn add_transfer(&mut self, t: NewTransfer) -> Result<(String, String), Error> {
        self.add_transfer_with_ids(t, new_guid(), new_guid())
    }

    pub fn add_transfer_with_ids(
        &mut self,
        t: NewTransfer,
        out_id: String,
        in_id: String,
    ) -> Result<(String, String), Error> {
        if t.from_account_id == t.to_account_id {
            return Err(Error::InvalidEdit(
                "a transfer needs two different accounts".into(),
            ));
        }
        if !t.amount.is_positive() {
            return Err(Error::InvalidEdit(
                "the transfer amount must be positive".into(),
            ));
        }
        let from = self.live_entity_of_type(&t.from_account_id, "account")?;
        let to = self.live_entity_of_type(&t.to_account_id, "account")?;
        let on = |a: &Value| a.get("onBudget").and_then(Value::as_bool).unwrap_or(false);
        let name = |a: &Value| {
            a.get("accountName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let (from_on, to_on) = (on(&from), on(&to));
        if from_on != to_on {
            let c = t.category_id.as_deref().ok_or_else(|| {
                Error::InvalidEdit("a transfer between an on-budget and an off-budget account needs a category for the on-budget side".into())
            })?;
            if c != ids::IMMEDIATE_INCOME && c != ids::DEFERRED_INCOME {
                self.live_entity_of_type(c, "category")?;
            }
        } else if t.category_id.is_some() {
            return Err(Error::InvalidEdit(
                "a transfer between two on-budget (or two off-budget) accounts has no category"
                    .into(),
            ));
        }
        let from_payee = self.ensure_transfer_payee(&t.from_account_id, &name(&from))?;
        let to_payee = self.ensure_transfer_payee(&t.to_account_id, &name(&to))?;
        let side = |id: &str,
                    account: &str,
                    amount: Money,
                    payee: &str,
                    target: &str,
                    other: &str,
                    category: Option<&str>| {
            json!({
                "entityType": "transaction",
                "entityId": id,
                "accountId": account,
                "date": t.date.to_string(),
                "amount": money(amount),
                "payeeId": payee,
                "categoryId": category,
                "memo": t.memo,
                "cleared": if t.cleared { "Cleared" } else { "Uncleared" },
                "accepted": true,
                "flag": null,
                "checkNumber": null,
                "source": null,
                "importedPayee": null,
                "targetAccountId": target,
                "transferTransactionId": other,
                "dateEnteredFromSchedule": null,
                "parentTransactionIdIfMatched": null,
                "subTransactions": null,
                "matchedTransactions": null,
                "YNABID": null,
                "FITID": null
            })
        };
        let cat = t.category_id.as_deref();
        let out_tx = side(
            &out_id,
            &t.from_account_id,
            -t.amount,
            &to_payee,
            &t.to_account_id,
            &in_id,
            cat.filter(|_| from_on && !to_on),
        );
        let in_tx = side(
            &in_id,
            &t.to_account_id,
            t.amount,
            &from_payee,
            &t.from_account_id,
            &out_id,
            cat.filter(|_| to_on && !from_on),
        );
        self.put(out_tx)?;
        self.put(in_tx)?;
        Ok((out_id, in_id))
    }

    /// The next sortable index after `existing`, as YNAB 4 assigns it: 0 for the first item,
    /// then halfway between the last index and the largest 32-bit integer.
    fn append_index(existing: impl Iterator<Item = i64>) -> i64 {
        const MAX: i64 = i32::MAX as i64;
        match existing.max() {
            None => 0,
            Some(last) if last >= MAX - 1 => last + 1,
            Some(last) => last + (MAX - last) / 2,
        }
    }

    /// Keeps a payee's autofill (last amount and category) up to date, as YNAB 4 does.
    fn update_payee_autofill(
        &mut self,
        payee_id: Option<&str>,
        amount: Money,
        category: Option<&str>,
    ) -> Result<(), Error> {
        let Some(pid) = payee_id else { return Ok(()) };
        let Some(mut p) = self.entity(pid) else {
            return Ok(());
        };
        if p.get("targetAccountId").is_some_and(|t| !t.is_null()) {
            return Ok(()); // transfer payees keep no autofill
        }
        let category = category.filter(|c| *c != ids::SPLIT);
        let new_amount = money(amount);
        let new_cat = category.map_or(Value::Null, |c| json!(c));
        if p.get("autoFillAmount") == Some(&new_amount)
            && p.get("autoFillCategoryId") == Some(&new_cat)
        {
            return Ok(());
        }
        p["autoFillAmount"] = new_amount;
        p["autoFillCategoryId"] = new_cat;
        self.put(p)
    }

    fn check_category_or_income(&self, c: &str) -> Result<(), Error> {
        if c != ids::IMMEDIATE_INCOME && c != ids::DEFERRED_INCOME {
            self.live_entity_of_type(c, "category")?;
        }
        Ok(())
    }

    /// Builds split lines for transaction `tx_id`, reusing the IDs of its current lines in
    /// order (as YNAB 4 does) and deleting lines that are no longer needed.
    fn split_lines(
        &self,
        current: &[Value],
        lines: &[NewSplit],
        total: Money,
        removed_ids: &[String],
    ) -> Result<Vec<Value>, Error> {
        if lines.len() < 2 {
            return Err(Error::InvalidEdit(
                "a split needs at least two lines".into(),
            ));
        }
        let sum: Money = lines.iter().map(|l| l.amount).sum();
        if sum != total {
            return Err(Error::InvalidEdit(format!(
                "split lines add up to {sum}, not {total}"
            )));
        }
        for l in lines {
            if let Some(c) = l.category_id.as_deref() {
                self.check_category_or_income(c)?;
            }
        }
        let live: Vec<&Value> = current
            .iter()
            .filter(|v| v.get("isTombstone").and_then(Value::as_bool) != Some(true))
            .collect();
        let mut retained = Vec::new();
        let mut removed = Vec::new();
        for line in live {
            if line["entityId"]
                .as_str()
                .is_some_and(|id| removed_ids.iter().any(|removed| removed == id))
            {
                if line["transferTransactionId"].is_string() || line["targetAccountId"].is_string()
                {
                    return Err(Error::InvalidEdit(
                        "A linked transfer split line cannot be removed.".into(),
                    ));
                }
                removed.push(line);
            } else {
                retained.push(line);
            }
        }
        if removed.len() != removed_ids.len() {
            return Err(Error::InvalidEdit(
                "A removed split line no longer exists.".into(),
            ));
        }
        let mut out = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let mut v = retained.get(i).map(|v| (*v).clone()).unwrap_or_else(|| {
                json!({"entityType": "subTransaction", "entityId": new_guid(), "checkNumber": null, "targetAccountId": null, "transferTransactionId": null})
            });
            v["amount"] = money(l.amount);
            v["categoryId"] = l.category_id.as_deref().map_or(Value::Null, |c| json!(c));
            v["memo"] = l.memo.as_deref().map_or(Value::Null, |m| json!(m));
            v["isTombstone"] = Value::Bool(false);
            out.push(v);
        }
        for extra in removed.iter().chain(retained.iter().skip(lines.len())) {
            let mut v = (*extra).clone();
            v["isTombstone"] = Value::Bool(true);
            out.push(v);
        }
        Ok(out)
    }

    /// Changes an existing transaction. For a transfer, a new date or amount applies to both
    /// sides; memo and cleared apply to this side only; payee, category and splits can't change.
    pub fn edit_transaction(&mut self, id: &str, ch: TransactionChanges) -> Result<(), Error> {
        let mut tx = self.transaction_aggregate(id)?;
        if let Some(flag) = &ch.flag {
            if flag.as_deref().is_some_and(|value| {
                !matches!(
                    value,
                    "Red" | "Orange" | "Yellow" | "Green" | "Blue" | "Purple"
                )
            }) {
                return Err(Error::InvalidEdit("Unknown transaction flag.".into()));
            }
            tx["flag"] = json!(flag);
        }
        if let Some(number) = &ch.check_number {
            tx["checkNumber"] = json!(number);
        }
        if tx
            .get("transferTransactionId")
            .and_then(Value::as_str)
            .is_some()
        {
            if ch.payee.is_some() || ch.splits.is_some() {
                return Err(Error::InvalidEdit(
                    "a transfer's payee and splits can't be changed; delete it and add a new one"
                        .into(),
                ));
            }
            if let Some(cat) = &ch.category_id {
                // Only the on-budget side of a transfer to an off-budget account has a category.
                let on_budget = |acct: Option<&str>| -> bool {
                    acct.and_then(|a| self.entity(a))
                        .and_then(|a| a.get("onBudget").and_then(Value::as_bool))
                        .unwrap_or(false)
                };
                let here = on_budget(tx.get("accountId").and_then(Value::as_str));
                let there = on_budget(tx.get("targetAccountId").and_then(Value::as_str));
                if !here || there {
                    return Err(Error::InvalidEdit(
                        "only the on-budget side of a transfer to an off-budget account has a category".into(),
                    ));
                }
                match cat.as_deref() {
                    None => {
                        return Err(Error::InvalidEdit(
                            "a transfer out of the budget needs a category".into(),
                        ))
                    }
                    Some(ids::SPLIT) => {
                        return Err(Error::InvalidEdit("a transfer can't be split".into()))
                    }
                    Some(c) => {
                        self.check_category_or_income(c)?;
                        tx["categoryId"] = json!(c);
                    }
                }
            }
            let other_id = tx["transferTransactionId"].as_str().unwrap().to_owned();
            let mut other = self.transaction_aggregate(&other_id)?;
            if (ch.date.is_some() || ch.amount.is_some())
                && (tx["cleared"] == "Reconciled" || other["cleared"] == "Reconciled")
            {
                return Err(Error::InvalidEdit(
                    "A reconciled transfer's date and amount are locked.".into(),
                ));
            }
            if let Some(d) = ch.date {
                tx["date"] = json!(d.to_string());
                other["date"] = json!(d.to_string());
            }
            if let Some(a) = ch.amount {
                // The amount is given for this side; the other side mirrors it.
                tx["amount"] = money(a);
                other["amount"] = money(-a);
            }
            if let Some(m) = ch.memo {
                tx["memo"] = m.map_or(Value::Null, |m| json!(m));
            }
            if let Some(c) = ch.cleared {
                tx["cleared"] = json!(if c { "Cleared" } else { "Uncleared" });
            }
            self.put(tx)?;
            if ch.date.is_some() || ch.amount.is_some() {
                self.put(other)?;
            }
            return Ok(());
        }

        let amount = ch
            .amount
            .unwrap_or_else(|| Money::from_f64(tx["amount"].as_f64().unwrap_or(0.0)));
        let was_split = tx.get("categoryId").and_then(Value::as_str) == Some(ids::SPLIT);
        let current: Vec<Value> = match tx.get("subTransactions") {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        if let Some(d) = ch.date {
            tx["date"] = json!(d.to_string());
        }
        tx["amount"] = money(amount);
        if let Some(m) = ch.memo {
            tx["memo"] = m.map_or(Value::Null, |m| json!(m));
        }
        if let Some(c) = ch.cleared {
            tx["cleared"] = json!(if c { "Cleared" } else { "Uncleared" });
        }
        match (&ch.splits, &ch.category_id) {
            (Some(_), Some(_)) => {
                return Err(Error::InvalidEdit(
                    "give either split lines or a category, not both".into(),
                ))
            }
            (Some(lines), None) => {
                tx["categoryId"] = json!(ids::SPLIT);
                tx["subTransactions"] = Value::Array(self.split_lines(
                    &current,
                    lines,
                    amount,
                    &ch.removed_split_ids,
                )?);
            }
            (None, Some(cat)) => {
                if let Some(c) = cat.as_deref() {
                    if c == ids::SPLIT {
                        return Err(Error::InvalidEdit(
                            "give split lines to make a split".into(),
                        ));
                    }
                    self.check_category_or_income(c)?;
                }
                tx["categoryId"] = cat.as_deref().map_or(Value::Null, |c| json!(c));
                if was_split {
                    // No longer a split: delete its lines.
                    let gone: Vec<Value> = current
                        .into_iter()
                        .map(|mut v| {
                            v["isTombstone"] = Value::Bool(true);
                            v
                        })
                        .collect();
                    tx["subTransactions"] = Value::Array(gone);
                }
            }
            (None, None) => {
                if was_split && ch.amount.is_some() {
                    return Err(Error::InvalidEdit(
                        "changing a split's amount needs new split lines too".into(),
                    ));
                }
            }
        }
        if let Some(p) = &ch.payee {
            let cat = tx
                .get("categoryId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let pid = self.resolve_payee(p, cat.as_deref().filter(|c| *c != ids::SPLIT), amount)?;
            tx["payeeId"] = pid.map_or(Value::Null, |p| json!(p));
        }
        let payee_id = tx.get("payeeId").and_then(Value::as_str).map(str::to_owned);
        let category = tx
            .get("categoryId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.put(tx)?;
        // Only a change to what autofill remembers updates it: YNAB 4 left the payee alone when
        // only a flag changed (Test 52).
        if ch.amount.is_some()
            || ch.payee.is_some()
            || ch.category_id.is_some()
            || ch.splits.is_some()
        {
            self.update_payee_autofill(payee_id.as_deref(), amount, category.as_deref())?;
        }
        Ok(())
    }

    /// Adds a master category at the top of the list, as YNAB 4's "+" does. Returns its ID.
    pub fn add_master_category(&mut self, name: &str) -> Result<String, Error> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidEdit("master category name is empty".into()));
        }
        let budget = self.budget()?;
        let masters = budget.live_categories();
        if masters
            .iter()
            .any(|(m, _)| m.name.eq_ignore_ascii_case(name))
        {
            return Err(Error::InvalidEdit(format!(
                "there is already a master category named {name:?}"
            )));
        }
        // YNAB 4's "+" beside Categories puts the new master category first: halfway between 0
        // and the first one's index (Test 52: 268435455 above Pre-YNAB Debt's 536870911).
        let first = masters
            .iter()
            .filter_map(|(m, _)| m.sortable_index)
            .filter(|i| *i > 0)
            .min();
        let index = match first {
            Some(first) => first / 2,
            None => Self::append_index(std::iter::empty()),
        };
        let id = new_guid();
        self.put(json!({
            "entityType": "masterCategory",
            "entityId": id,
            "name": name,
            "type": "OUTFLOW",
            "note": null,
            "sortableIndex": index,
            "deleteable": true,
            "expanded": true
        }))?;
        Ok(id)
    }

    /// Adds a category at the end of a master category. Returns its ID.
    pub fn add_category(&mut self, master_id: &str, name: &str) -> Result<String, Error> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidEdit("category name is empty".into()));
        }
        let master = self.live_entity_of_type(master_id, "masterCategory")?;
        if master_id == ids::HIDDEN_MASTER {
            return Err(Error::InvalidEdit(
                "categories can't be added to Hidden Categories".into(),
            ));
        }
        let budget = self.budget()?;
        let subs: Vec<_> = budget
            .live_categories()
            .into_iter()
            .find(|(m, _)| m.header.entity_id == master_id)
            .map(|(_, subs)| subs.into_iter().cloned().collect())
            .unwrap_or_default();
        if subs
            .iter()
            .any(|c: &ob_model::Category| c.name.eq_ignore_ascii_case(name))
        {
            return Err(Error::InvalidEdit(format!(
                "there is already a category named {name:?} in this master category"
            )));
        }
        let index = Self::append_index(subs.iter().filter_map(|c| c.sortable_index));
        let id = new_guid();
        self.put(json!({
            "entityType": "category",
            "entityId": id,
            "name": name,
            "type": "OUTFLOW",
            "note": null,
            "sortableIndex": index,
            "masterCategoryId": master_id,
            "cachedBalance": null
        }))?;
        // YNAB 4 republishes the master category alongside a new category.
        self.put(master)?;
        Ok(id)
    }

    /// Move a category into or out of YNAB 4's Hidden Categories group.
    pub fn set_category_hidden(&mut self, id: &str, hidden: bool) -> Result<(), Error> {
        let mut category = self.live_entity_of_type(id, "category")?;
        let group_id = category["masterCategoryId"]
            .as_str()
            .ok_or_else(|| Error::InvalidEdit("Category has no group.".into()))?;
        if (group_id == ids::HIDDEN_MASTER) == hidden {
            return Ok(());
        }
        let name = category["name"]
            .as_str()
            .ok_or_else(|| Error::InvalidEdit("Category has no name.".into()))?;
        let (group, name) = if hidden {
            if group_id.starts_with("MasterCategory/__") {
                return Err(Error::InvalidEdit("This category cannot be hidden.".into()));
            }
            self.live_entity_of_type(ids::HIDDEN_MASTER, "masterCategory")?;
            let group = self.live_entity_of_type(group_id, "masterCategory")?;
            let group_name = group["name"].as_str().unwrap_or_default();
            if group_name.contains(" ` ") {
                return Err(Error::InvalidEdit(
                    "The group name contains the hidden-category separator.".into(),
                ));
            }
            (
                ids::HIDDEN_MASTER.to_owned(),
                format!("{group_name} ` {name} ` {group_id}"),
            )
        } else {
            let (_, name, original_group) = ob_model::entities::hidden_category_parts(name)
                .ok_or_else(|| {
                    Error::InvalidEdit("The original category group is unknown.".into())
                })?;
            self.live_entity_of_type(original_group, "masterCategory")?;
            if self
                .budget()?
                .categories_in(original_group)
                .iter()
                .any(|row| row.name.eq_ignore_ascii_case(name))
            {
                return Err(Error::InvalidEdit(
                    "The original group already has a category with this name.".into(),
                ));
            }
            (original_group.to_owned(), name.to_owned())
        };
        category["masterCategoryId"] = json!(group);
        category["name"] = json!(name);
        self.put(category)
    }

    /// Exchange two adjacent categories in the same editable group.
    pub fn swap_categories(&mut self, id: &str, neighbor: &str) -> Result<(), Error> {
        let category = self.live_entity_of_type(id, "category")?;
        let master = category["masterCategoryId"]
            .as_str()
            .filter(|master| !master.starts_with("MasterCategory/__"))
            .ok_or_else(|| Error::InvalidEdit("This category group cannot be reordered.".into()))?;
        let budget = self.budget()?;
        let mut rows = budget.categories_in(master);
        let position = |id| {
            rows.iter()
                .position(|category| category.header.entity_id == id)
                .ok_or_else(|| {
                    Error::InvalidEdit("Both categories must be in the same group.".into())
                })
        };
        let (from, to) = (position(id)?, position(neighbor)?);
        if from.abs_diff(to) != 1 {
            return Err(Error::InvalidEdit(
                "The categories must be adjacent.".into(),
            ));
        }
        let indexes: Vec<_> = rows
            .iter()
            .map(|row| row.sortable_index.unwrap_or(0))
            .collect();
        let unique = indexes.windows(2).all(|pair| pair[0] < pair[1]);
        rows.swap(from, to);
        for (position, row) in rows.into_iter().enumerate() {
            // Resolve ties once so ordering survives a reload regardless of the snapshot's order.
            let index = if unique {
                indexes[position]
            } else {
                position as i64
            };
            if row.sortable_index.unwrap_or(0) != index {
                let mut value = self.live_entity_of_type(&row.header.entity_id, "category")?;
                value["sortableIndex"] = json!(index);
                self.put(value)?;
            }
        }
        Ok(())
    }

    /// Renames a category or master category.
    pub fn rename_category(&mut self, id: &str, name: &str) -> Result<(), Error> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidEdit("name is empty".into()));
        }
        let mut v = self
            .entity(id)
            .ok_or_else(|| Error::EntityNotFound(id.to_owned()))?;
        let ty = v
            .get("entityType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if ty != "category" && ty != "masterCategory" {
            return Err(Error::InvalidEdit(format!("{id} is not a category")));
        }
        v = self.live_entity_of_type(id, &ty)?;
        let budget = self.budget()?;
        let clash = budget.live_categories().into_iter().any(|(m, subs)| {
            if ty == "masterCategory" {
                m.header.entity_id != id && m.name.eq_ignore_ascii_case(name)
            } else {
                subs.iter().any(|c| {
                    c.header.entity_id != id
                        && Some(&m.header.entity_id)
                            == v["masterCategoryId"].as_str().map(str::to_owned).as_ref()
                        && c.name.eq_ignore_ascii_case(name)
                })
            }
        });
        if clash {
            return Err(Error::InvalidEdit(format!("{name:?} is already used")));
        }
        v["name"] = json!(name);
        self.put(v)
    }

    /// Sets (or with `None`, clears) the note on a category or master category.
    pub fn set_category_note(&mut self, id: &str, note: Option<&str>) -> Result<(), Error> {
        let v = self
            .entity(id)
            .ok_or_else(|| Error::EntityNotFound(id.to_owned()))?;
        let ty = v
            .get("entityType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if ty != "category" && ty != "masterCategory" {
            return Err(Error::InvalidEdit(format!("{id} is not a category")));
        }
        let mut v = self.live_entity_of_type(id, &ty)?;
        v["note"] = note.map_or(Value::Null, |n| json!(n));
        self.put(v)
    }

    /// Deletes a category that no transaction uses, or an empty master category.
    pub fn delete_category(&mut self, id: &str) -> Result<(), Error> {
        let v = self
            .entity(id)
            .ok_or_else(|| Error::EntityNotFound(id.to_owned()))?;
        let ty = v
            .get("entityType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let budget = self.budget()?;
        match ty.as_str() {
            "category" => {
                let used = budget.live_transactions().any(|t| {
                    t.category_id.as_deref() == Some(id)
                        || t.splits()
                            .iter()
                            .any(|s| !s.header.is_tombstone && s.category_id.as_deref() == Some(id))
                }) || budget.scheduled_transactions.iter().any(|s| {
                    !s.transaction.header.is_tombstone
                        && s.transaction.category_id.as_deref() == Some(id)
                });
                if used {
                    return Err(Error::InvalidEdit(
                        "transactions use this category; recategorise them first".into(),
                    ));
                }
            }
            "masterCategory" => {
                if id.starts_with("MasterCategory/") {
                    return Err(Error::InvalidEdit(
                        "built-in master categories can't be deleted".into(),
                    ));
                }
                let has_subs = budget
                    .live_categories()
                    .iter()
                    .any(|(m, subs)| m.header.entity_id == id && !subs.is_empty());
                if has_subs {
                    return Err(Error::InvalidEdit(
                        "delete or move its categories first".into(),
                    ));
                }
            }
            _ => return Err(Error::InvalidEdit(format!("{id} is not a category"))),
        }
        let mut v = self.live_entity_of_type(id, &ty)?;
        v["isTombstone"] = Value::Bool(true);
        self.put(v)
    }

    /// Closes (hides) or reopens an account.
    pub fn set_account_closed(&mut self, id: &str, closed: bool) -> Result<(), Error> {
        let mut a = self.live_entity_of_type(id, "account")?;
        if a.get("hidden").and_then(Value::as_bool) == Some(closed) {
            return Err(Error::InvalidEdit(format!(
                "the account is already {}",
                if closed { "closed" } else { "open" }
            )));
        }
        a["hidden"] = Value::Bool(closed);
        self.put(a)
    }

    /// Creates the Pre-YNAB Debt category for a debt account (and the Pre-YNAB Debt master
    /// category if needed), as YNAB 4 does: the category is named after the account, and its
    /// overspending is confined (red arrow) from the budget's first month, so the debt carries
    /// forward instead of coming out of Available to Budget. Returns the category ID.
    fn add_pre_ynab_debt_category(
        &mut self,
        account_id: &str,
        account_name: &str,
    ) -> Result<String, Error> {
        const MASTER_INDEX: i64 = 536_870_911; // where YNAB 4 put it: above every other master
        if self
            .entity(ids::PRE_YNAB_DEBT_MASTER)
            .is_none_or(|m| m.get("isTombstone").and_then(Value::as_bool) == Some(true))
        {
            self.put(json!({
                "entityType": "masterCategory",
                "entityId": ids::PRE_YNAB_DEBT_MASTER,
                "name": "Pre-YNAB Debt",
                "type": "OUTFLOW",
                "note": null,
                "sortableIndex": MASTER_INDEX,
                "deleteable": true,
                "expanded": true
            }))?;
        }
        let budget = self.budget()?;
        let index = Self::append_index(
            budget
                .categories_in(ids::PRE_YNAB_DEBT_MASTER)
                .into_iter()
                .filter_map(|c| c.sortable_index),
        );
        let first_month = budget
            .monthly_budgets
            .iter()
            .filter(|m| !m.header.is_tombstone)
            .map(|m| m.month())
            .min();
        let id = ids::pre_ynab_debt_category(account_id);
        self.put(json!({
            "entityType": "category",
            "entityId": id,
            "name": account_name,
            "type": "OUTFLOW",
            "note": null,
            "sortableIndex": index,
            "masterCategoryId": ids::PRE_YNAB_DEBT_MASTER,
            "cachedBalance": null
        }))?;
        let month = first_month.unwrap_or_else(|| Month::new(2000, 1).expect("valid month"));
        let mut mcb = self.monthly_category_budget(month, &id)?;
        mcb["budgeted"] = json!(0);
        mcb["overspendingHandling"] = json!("Confined");
        self.put(mcb)?;
        Ok(id)
    }

    /// Adds a scheduled transaction and returns its ID. Payees it creates get no autofill, and
    /// existing payees' autofill is left alone, as in YNAB 4.
    pub fn add_scheduled(&mut self, st: NewScheduled) -> Result<String, Error> {
        self.live_entity_of_type(&st.account_id, "account")?;
        if let Frequency::Other(f) = &st.frequency {
            return Err(Error::InvalidEdit(format!("unknown frequency {f:?}")));
        }
        let (category_id, subs) = if st.splits.is_empty() {
            if let Some(c) = st.category_id.as_deref() {
                if c == ids::SPLIT {
                    return Err(Error::InvalidEdit(
                        "give split lines to make a split".into(),
                    ));
                }
                self.check_category_or_income(c)?;
            }
            (st.category_id.clone(), Value::Null)
        } else {
            if st.category_id.is_some() {
                return Err(Error::InvalidEdit(
                    "a split takes its categories from its lines".into(),
                ));
            }
            (
                Some(ids::SPLIT.to_owned()),
                Value::Array(self.split_lines(&[], &st.splits, st.amount, &[])?),
            )
        };
        let payee_id = self.resolve_payee(&st.payee, None, Money::ZERO)?;
        // YNAB 4 stores the earlier of a twice-a-month schedule's two days (1 to 15), else 0.
        let twice = if st.frequency == Frequency::TwiceAMonth {
            i64::from(ob_model::twice_a_month_first_day(st.date.day))
        } else {
            0
        };
        let id = new_guid();
        self.put(json!({
            "entityType": "scheduledTransaction",
            "entityId": id,
            "accountId": st.account_id,
            "date": st.date.to_string(),
            "amount": money(st.amount),
            "payeeId": payee_id,
            "categoryId": category_id,
            "memo": st.memo,
            "cleared": "Uncleared",
            "accepted": true,
            "frequency": st.frequency.to_string(),
            "twiceAMonthStartDay": twice,
            "subTransactions": subs
        }))?;
        Ok(id)
    }

    /// Deletes a scheduled transaction (and its split lines).
    pub fn delete_scheduled(&mut self, id: &str) -> Result<(), Error> {
        let mut st = self.aggregate_of_type(id, "scheduledTransaction")?;
        st["isTombstone"] = Value::Bool(true);
        if let Some(Value::Array(subs)) = st.get_mut("subTransactions") {
            for sub in subs {
                sub["isTombstone"] = Value::Bool(true);
            }
        }
        self.put(st)
    }

    /// Reconciles an account against a statement balance on `date`, as YNAB 4's Reconcile
    /// Account does: cleared transactions on or before the date become reconciled, and if the
    /// statement differs from the cleared balance, an adjustment transaction (payee
    /// "Reconciliation Balance Adjustment", memo "Entered automatically by YNAB") makes up the
    /// difference. A positive adjustment in an on-budget account is income for that month; a
    /// negative one is left uncategorised for you to categorise, as is any adjustment in an
    /// off-budget account.
    pub fn reconcile(
        &mut self,
        account_id: &str,
        date: Date,
        statement: Money,
    ) -> Result<ReconcileReport, Error> {
        let mut account = self.live_entity_of_type(account_id, "account")?;
        let on_budget = account
            .get("onBudget")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let budget = self.budget()?;
        let in_range: Vec<_> = budget
            .live_transactions()
            .filter(|t| t.account_id == account_id && t.date <= date)
            .collect();
        let cleared_balance: Money = in_range
            .iter()
            .filter(|t| t.is_cleared())
            .map(|t| t.amount)
            .sum();
        let to_mark: Vec<String> = in_range
            .iter()
            .filter(|t| t.cleared == Some(ob_model::Cleared::Cleared))
            .map(|t| t.header.entity_id.clone())
            .collect();
        let mut adjustment = None;
        let difference = statement - cleared_balance;
        if !difference.is_zero() {
            let payee = self.adjustment_payee()?;
            let category = (on_budget && difference.is_positive()).then_some(ids::IMMEDIATE_INCOME);
            let id = new_guid();
            self.put(json!({
                "entityType": "transaction",
                "entityId": id,
                "accountId": account_id,
                "date": date.to_string(),
                "amount": money(difference),
                "payeeId": payee,
                "categoryId": category,
                "memo": "Entered automatically by YNAB",
                "cleared": "Reconciled",
                "accepted": true,
                "subTransactions": null
            }))?;
            adjustment = Some((id, difference));
        }
        for id in &to_mark {
            let mut t = self.transaction_aggregate(id)?;
            t["cleared"] = json!("Reconciled");
            self.put(t)?;
        }
        // YNAB 4 was seen to store only the adjustment (2.34) here, apparently because it saved
        // the account before marking the other transactions; the reconciled balance is stored
        // instead, which is what the field names.
        account["lastReconciledDate"] = json!(date.to_string());
        account["lastReconciledBalance"] = money(statement);
        self.put(account)?;
        Ok(ReconcileReport {
            reconciled: to_mark.len(),
            cleared_balance,
            adjustment,
        })
    }

    fn adjustment_payee(&mut self) -> Result<String, Error> {
        const NAME: &str = "Reconciliation Balance Adjustment";
        let budget = self.budget()?;
        if let Some(p) = budget.payees.iter().find(|p| {
            !p.header.is_tombstone
                && p.target_account_id.is_none()
                && p.name.as_deref() == Some(NAME)
        }) {
            return Ok(p.header.entity_id.clone());
        }
        let id = new_guid();
        self.put(json!({
            "entityType": "payee",
            "entityId": id,
            "name": NAME,
            "enabled": true,
            "autoFillCategoryId": null,
            "autoFillMemo": null,
            "autoFillAmount": 0,
            "targetAccountId": null
        }))?;
        Ok(id)
    }

    /// Enters every scheduled transaction due on or before `today` in its account, as YNAB 4
    /// does when it opens a budget: each copy is unapproved (`accepted: false`), dated on its
    /// due date, with `dateEnteredFromSchedule` set to `today` and the ID
    /// `<scheduled ID>_<due date>_0` (so two devices entering the same copy write the same
    /// entity); the scheduled transaction then moves on to its next due date. Copies that
    /// already exist (even deleted ones) are not entered again.
    pub fn enter_due_scheduled(&mut self, today: Date) -> Result<EnterReport, Error> {
        let budget = self.budget()?;
        let mut report = EnterReport::default();
        for st in budget
            .scheduled_transactions
            .iter()
            .filter(|s| !s.transaction.header.is_tombstone)
        {
            let sid = st.transaction.header.entity_id.clone();
            if st.transaction.date > today {
                continue;
            }
            let freq = st.frequency.clone().unwrap_or(Frequency::Once);
            let why = match &freq {
                Frequency::Other(_) => Some("unknown frequency"),
                _ if budget
                    .account(&st.transaction.account_id)
                    .is_none_or(|a| a.header.is_tombstone) =>
                {
                    Some("its account was deleted")
                }
                _ if st
                    .transaction
                    .target_account_id
                    .as_deref()
                    .is_some_and(|t| budget.account(t).is_none_or(|a| a.header.is_tombstone)) =>
                {
                    Some("the account it transfers to was deleted")
                }
                _ => None,
            };
            if let Some(why) = why {
                report.skipped.push((sid, why.to_owned()));
                continue;
            }
            // Far enough ahead to find the next date after today for any frequency.
            let dates = ob_model::due_dates(st, today.add_months(25), 10_000);
            let mut sched = self.aggregate_of_type(&sid, "scheduledTransaction")?;
            let subs: Vec<Value> = match sched.get("subTransactions") {
                Some(Value::Array(a)) => a
                    .iter()
                    .filter(|v| v.get("isTombstone").and_then(Value::as_bool) != Some(true))
                    .cloned()
                    .collect(),
                _ => Vec::new(),
            };
            for date in dates.iter().filter(|d| **d <= today) {
                let id = format!("{sid}_{date}_0");
                if self.entity(&id).is_some() {
                    continue;
                }
                let lines: Vec<Value> = subs
                    .iter()
                    .enumerate()
                    .map(|(n, sub)| {
                        json!({
                            "entityType": "subTransaction",
                            "entityId": format!("{id}_{n}"),
                            "amount": sub.get("amount").cloned().unwrap_or(json!(0)),
                            "categoryId": sub.get("categoryId").cloned().unwrap_or(Value::Null),
                            "memo": sub.get("memo").cloned().unwrap_or(Value::Null),
                            "checkNumber": null,
                            "targetAccountId": null,
                            "transferTransactionId": null
                        })
                    })
                    .collect();
                let field = |k: &str| sched.get(k).cloned().unwrap_or(Value::Null);
                if let Some(target) = sched
                    .get("targetAccountId")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                {
                    // A scheduled transfer: both sides, linked, as YNAB 4 enters them. The other
                    // side's ID adds "_T_0"; the category stays on the scheduled side.
                    let other = format!("{id}_T_0");
                    let amount = Money::from_f64(sched["amount"].as_f64().unwrap_or(0.0));
                    let account = field("accountId");
                    let account_id = account.as_str().unwrap_or_default().to_owned();
                    self.put(json!({
                        "entityType": "transaction",
                        "entityId": id,
                        "accountId": account,
                        "date": date.to_string(),
                        "amount": money(amount),
                        "payeeId": field("payeeId"),
                        "categoryId": field("categoryId"),
                        "memo": field("memo"),
                        "flag": field("flag"),
                        "cleared": "Uncleared",
                        "accepted": false,
                        "dateEnteredFromSchedule": today.to_string(),
                        "targetAccountId": target,
                        "transferTransactionId": other,
                        "subTransactions": null
                    }))?;
                    self.put(json!({
                        "entityType": "transaction",
                        "entityId": other,
                        "accountId": target,
                        "date": date.to_string(),
                        "amount": money(-amount),
                        "payeeId": ids::transfer_payee(&account_id),
                        "categoryId": null,
                        "memo": field("memo"),
                        "flag": field("flag"),
                        "cleared": "Uncleared",
                        "accepted": false,
                        "dateEnteredFromSchedule": today.to_string(),
                        "targetAccountId": account_id,
                        "transferTransactionId": id,
                        "subTransactions": null
                    }))?;
                    report.entered.push((id, sid.clone(), *date));
                    continue;
                }
                self.put(json!({
                    "entityType": "transaction",
                    "entityId": id,
                    "accountId": field("accountId"),
                    "date": date.to_string(),
                    "amount": field("amount"),
                    "payeeId": field("payeeId"),
                    "categoryId": field("categoryId"),
                    "memo": field("memo"),
                    "flag": field("flag"),
                    "cleared": "Uncleared",
                    "accepted": false,
                    "dateEnteredFromSchedule": today.to_string(),
                    "subTransactions": if lines.is_empty() { Value::Null } else { Value::Array(lines) }
                }))?;
                report.entered.push((id, sid.clone(), *date));
            }
            if freq == Frequency::TwiceAMonth {
                // YNAB 4 rewrites it as the earlier of the two days (20 became 5 in Test 47c).
                sched["twiceAMonthStartDay"] =
                    json!(ob_model::twice_a_month_first_day(st.transaction.date.day));
            }
            match dates.iter().find(|d| **d > today) {
                Some(next) => sched["date"] = json!(next.to_string()),
                // Nothing left to enter (a one-off): the scheduled transaction is done.
                None => {
                    sched["isTombstone"] = Value::Bool(true);
                    if let Some(Value::Array(subs)) = sched.get_mut("subTransactions") {
                        for sub in subs {
                            sub["isTombstone"] = Value::Bool(true);
                        }
                    }
                }
            }
            self.put(sched)?;
        }
        Ok(report)
    }

    /// Approves a transaction entered from a schedule or imported (`accepted: true`). For a
    /// transfer, both sides are approved, as YNAB 4 does (Test 48b).
    pub fn approve_transaction(&mut self, id: &str) -> Result<(), Error> {
        let mut tx = self.transaction_aggregate(id)?;
        if tx.get("accepted").and_then(Value::as_bool) != Some(false) {
            return Err(Error::InvalidEdit(format!(
                "transaction {id} does not need approving"
            )));
        }
        let other = tx
            .get("transferTransactionId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        tx["accepted"] = Value::Bool(true);
        self.put(tx)?;
        if let Some(other) = other {
            if let Ok(mut o) = self.transaction_aggregate(&other) {
                if o.get("accepted").and_then(Value::as_bool) == Some(false) {
                    o["accepted"] = Value::Bool(true);
                    self.put(o)?;
                }
            }
        }
        Ok(())
    }

    /// Approves every transaction waiting for approval, in one account or all. Returns how many
    /// were approved (a transfer's two sides count as one).
    pub fn approve_all(&mut self, account_id: Option<&str>) -> Result<usize, Error> {
        let ids: Vec<String> = self
            .budget()?
            .live_transactions()
            .filter(|t| t.accepted == Some(false))
            .filter(|t| account_id.is_none_or(|a| t.account_id == a))
            .map(|t| t.header.entity_id.clone())
            .collect();
        let mut n = 0;
        for id in ids {
            let waiting = self
                .entity(&id)
                .is_some_and(|t| t.get("accepted").and_then(Value::as_bool) == Some(false));
            if waiting {
                self.approve_transaction(&id)?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// Changes a scheduled transaction or transfer. Split lines keep their IDs
    /// in order, as for transactions; payees' autofill is left alone, as in YNAB 4.
    pub fn edit_scheduled(&mut self, id: &str, ch: ScheduledChanges) -> Result<(), Error> {
        let mut st = self.aggregate_of_type(id, "scheduledTransaction")?;
        let transfer = st.get("targetAccountId").and_then(Value::as_str).is_some();
        if transfer && (ch.payee.is_some() || ch.category_id.is_some() || ch.splits.is_some()) {
            return Err(Error::InvalidEdit(
                "a scheduled transfer's accounts and category can't be changed; delete it and schedule a new one".into(),
            ));
        }
        if transfer && ch.amount.is_some_and(|amount| !amount.is_negative()) {
            return Err(Error::InvalidEdit(
                "A scheduled transfer must be an outflow.".into(),
            ));
        }
        if ch == ScheduledChanges::default() {
            return Err(Error::InvalidEdit("nothing to change".into()));
        }
        let amount = ch
            .amount
            .unwrap_or_else(|| Money::from_f64(st["amount"].as_f64().unwrap_or(0.0)));
        let was_split = st.get("categoryId").and_then(Value::as_str) == Some(ids::SPLIT);
        let current: Vec<Value> = match st.get("subTransactions") {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        if let Some(d) = ch.date {
            st["date"] = json!(d.to_string());
        }
        st["amount"] = money(amount);
        if let Some(m) = ch.memo {
            st["memo"] = m.map_or(Value::Null, |m| json!(m));
        }
        if let Some(f) = &ch.frequency {
            if let Frequency::Other(f) = f {
                return Err(Error::InvalidEdit(format!("unknown frequency {f:?}")));
            }
            st["frequency"] = json!(f.to_string());
        }
        // Keep twiceAMonthStartDay in step with the frequency and date, as YNAB 4 stores it.
        let freq: Frequency = st["frequency"]
            .as_str()
            .unwrap_or("Once")
            .parse()
            .unwrap_or_else(|never| match never {});
        let day = st["date"]
            .as_str()
            .and_then(|d| d.parse::<Date>().ok())
            .map_or(1, |d| d.day);
        st["twiceAMonthStartDay"] = if freq == Frequency::TwiceAMonth {
            json!(ob_model::twice_a_month_first_day(day))
        } else {
            json!(0)
        };
        match (&ch.splits, &ch.category_id) {
            (Some(_), Some(_)) => {
                return Err(Error::InvalidEdit(
                    "give either split lines or a category, not both".into(),
                ))
            }
            (Some(lines), None) => {
                st["categoryId"] = json!(ids::SPLIT);
                st["subTransactions"] =
                    Value::Array(self.split_lines(&current, lines, amount, &[])?);
            }
            (None, Some(cat)) => {
                if let Some(c) = cat.as_deref() {
                    if c == ids::SPLIT {
                        return Err(Error::InvalidEdit(
                            "give split lines to make a split".into(),
                        ));
                    }
                    self.check_category_or_income(c)?;
                }
                st["categoryId"] = cat.as_deref().map_or(Value::Null, |c| json!(c));
                if was_split {
                    let gone: Vec<Value> = current
                        .into_iter()
                        .map(|mut v| {
                            v["isTombstone"] = Value::Bool(true);
                            v
                        })
                        .collect();
                    st["subTransactions"] = Value::Array(gone);
                }
            }
            (None, None) => {
                if was_split && ch.amount.is_some() {
                    return Err(Error::InvalidEdit(
                        "changing a split's amount needs new split lines too".into(),
                    ));
                }
            }
        }
        if let Some(p) = &ch.payee {
            st["payeeId"] = self
                .resolve_payee(p, None, Money::ZERO)?
                .map_or(Value::Null, |p| json!(p));
        }
        self.put(st)
    }

    /// Schedules a transfer, as YNAB 4's "Schedule a transfer": the scheduled transaction is
    /// in `from`, with the transfer payee of `to` and `targetAccountId`; the category is set
    /// only when the money leaves the budget. When it falls due, both sides are entered.
    pub fn add_scheduled_transfer(&mut self, t: NewScheduledTransfer) -> Result<String, Error> {
        if t.from_account_id == t.to_account_id {
            return Err(Error::InvalidEdit(
                "a transfer needs two different accounts".into(),
            ));
        }
        if !t.amount.is_positive() {
            return Err(Error::InvalidEdit(
                "give the amount that moves, as a positive number".into(),
            ));
        }
        if let Frequency::Other(f) = &t.frequency {
            return Err(Error::InvalidEdit(format!("unknown frequency {f:?}")));
        }
        let from = self.live_entity_of_type(&t.from_account_id, "account")?;
        let to = self.live_entity_of_type(&t.to_account_id, "account")?;
        let on = |a: &Value| a.get("onBudget").and_then(Value::as_bool).unwrap_or(false);
        let category = match (on(&from), on(&to)) {
            (true, false) => {
                let c = t.category_id.clone().ok_or_else(|| {
                    Error::InvalidEdit("money leaving the budget needs a category".into())
                })?;
                self.check_category_or_income(&c)?;
                Some(c)
            }
            (false, true) => {
                return Err(Error::InvalidEdit(
                    "schedule it from the on-budget account, so the category goes on that side"
                        .into(),
                ))
            }
            _ => None,
        };
        let to_name = to
            .get("accountName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let from_name = from
            .get("accountName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let payee = self.ensure_transfer_payee(&t.to_account_id, &to_name)?;
        self.ensure_transfer_payee(&t.from_account_id, &from_name)?;
        let twice = if t.frequency == Frequency::TwiceAMonth {
            i64::from(ob_model::twice_a_month_first_day(t.date.day))
        } else {
            0
        };
        let id = new_guid();
        self.put(json!({
            "entityType": "scheduledTransaction",
            "entityId": id,
            "accountId": t.from_account_id,
            "date": t.date.to_string(),
            "amount": money(-t.amount),
            "payeeId": payee,
            "categoryId": category,
            "memo": t.memo,
            "cleared": "Uncleared",
            "accepted": true,
            "frequency": t.frequency.to_string(),
            "twiceAMonthStartDay": twice,
            "targetAccountId": t.to_account_id,
            "transferTransactionId": null,
            "subTransactions": null
        }))?;
        Ok(id)
    }

    fn data_version(&self) -> String {
        self.loaded
            .budget
            .file_meta_data
            .as_ref()
            .and_then(|m| m.budget_data_version.clone())
            .or_else(|| {
                self.loaded
                    .devices
                    .iter()
                    .find_map(|d| d.last_data_version_fully_known.clone())
            })
            .unwrap_or_else(|| DATA_VERSION_FALLBACK.to_owned())
    }

    /// The diff a save would write, or `None` if nothing changed.
    pub fn preview(&self) -> Option<DiffPreview> {
        if self.pending.is_empty() {
            return None;
        }
        let mut start = self.loaded.knowledge.clone();
        start.observe(&VersionStamp {
            device: self.short_id.clone(),
            counter: self.start_counter,
        });
        let mut end = start.clone();
        end.observe(&VersionStamp {
            device: self.short_id.clone(),
            counter: self.counter,
        });
        let file_name = format!("{start}_{}-{}.ydiff", self.short_id, self.counter);
        let json = json!({
            "shortDeviceId": self.short_id,
            "startVersion": start.to_string(),
            "endVersion": end.to_string(),
            "deviceGUID": self.device.guid,
            "publishTime": publish_time(std::time::SystemTime::now()),
            "budgetDataGUID": null,
            "formatVersion": null,
            "dataVersion": self.data_version(),
            "items": self.pending.values().cloned().collect::<Vec<_>>()
        });
        Some(DiffPreview {
            file_name,
            start,
            end,
            json,
        })
    }

    /// Writes this device's `.ydevice` with `knowledge`, keeping any fields already in it.
    fn write_device_file(&self, knowledge: &VersionVector) -> Result<PathBuf, Error> {
        let data = self
            .loaded
            .path
            .join(&self.loaded.meta.relative_data_folder_name);
        let devices = data.join("devices");
        fs::create_dir_all(&devices).map_err(|e| Error::Io(devices.clone(), e))?;
        let device_file = devices.join(format!("{}.ydevice", self.short_id));
        let mut device: Map<String, Value> = if device_file.is_file() {
            let bytes = fs::read(&device_file).map_err(|e| Error::Io(device_file.clone(), e))?;
            serde_json::from_slice(&bytes).map_err(|e| Error::Json(device_file.clone(), e))?
        } else {
            let mut m = Map::new();
            m.insert("friendlyName".into(), json!(self.device.friendly_name));
            m.insert("shortDeviceId".into(), json!(self.short_id));
            m.insert(
                "deviceType".into(),
                json!(format!("Jolly Budget (Rust), OS:{}", std::env::consts::OS)),
            );
            m.insert(
                "lastDataVersionFullyKnown".into(),
                json!(self.data_version()),
            );
            m.insert("hasFullKnowledge".into(), json!(true));
            m.insert(
                "YNABVersion".into(),
                json!(format!("jolly-budget {}", env!("CARGO_PKG_VERSION"))),
            );
            m.insert("formatVersion".into(), json!("1.2"));
            m.insert("highestDataVersionImported".into(), Value::Null);
            m.insert("deviceGUID".into(), json!(self.device.guid));
            // No Budget.yfull is written, so no snapshot knowledge to claim.
            m.insert("knowledgeInFullBudgetFile".into(), Value::Null);
            m
        };
        device.insert("knowledge".into(), json!(knowledge.to_string()));
        write_json_atomic(&device_file, &Value::Object(device))?;
        Ok(device_file)
    }

    /// Registers this device without changing the budget: writes its `.ydevice` with the
    /// knowledge read from disk, as YNAB's mobile app does when it links a cloud budget.
    /// Refuses for a device that is already registered.
    pub fn register_device(&self) -> Result<PathBuf, Error> {
        if !self.new_device {
            return Err(Error::InvalidEdit(format!(
                "device {} is already registered",
                self.short_id
            )));
        }
        self.write_device_file(&self.loaded.knowledge)
    }

    /// Rewrites this registered device's `.ydevice` to advertise `knowledge`, as each device
    /// does after importing other devices' changes. Returns the file, or `None` if the file
    /// already says so.
    pub fn advertise_knowledge(&self) -> Result<Option<PathBuf>, Error> {
        if self.new_device {
            return Err(Error::InvalidEdit("this device is not registered".into()));
        }
        let current = self
            .loaded
            .devices
            .iter()
            .find(|d| d.short_device_id == self.short_id)
            .and_then(|d| d.knowledge.clone())
            .unwrap_or_default();
        if current == self.loaded.knowledge {
            return Ok(None);
        }
        self.write_device_file(&self.loaded.knowledge).map(Some)
    }

    /// Writes the edits as a diff from this device. Refuses if the budget changed on disk
    /// since it was opened. Re-reads the budget afterwards to check every edit landed.
    pub fn save(self) -> Result<Option<SaveReport>, Error> {
        self.save_verified()
            .map(|result| result.map(|(report, _)| report))
    }

    /// Save and return the verified in-memory budget for callers that keep a session open.
    ///
    /// The preview is based on the knowledge observed when the editor opened.
    /// Rechecking it before publishing catches a changed base. Verification then
    /// checks both the merged knowledge and each changed entity's version.
    /// An error after the diff is written can leave a published change on disk.
    /// Reopen the package before deciding whether to retry an edit.
    pub fn save_verified(self) -> Result<Option<(SaveReport, LoadedBudget)>, Error> {
        let Some(preview) = self.preview() else {
            return Ok(None);
        };
        let root = self.loaded.path.clone();

        // An unchanged package needs no second read: it still holds what the editor started from.
        let now = if crate::changed_since(&self.loaded) {
            Some(open(&root)?)
        } else {
            None
        };
        // YNAB 4 moves the budget to a new data folder when an older version is loaded (or the
        // budget is compacted); writing into the old one would lose the edit.
        if let Some(now) = now.filter(|now| {
            now.meta.relative_data_folder_name != self.loaded.meta.relative_data_folder_name
                || now.knowledge != self.loaded.knowledge
        }) {
            let (a, b) = (
                &self.loaded.meta.relative_data_folder_name,
                &now.meta.relative_data_folder_name,
            );
            return Err(if a == b {
                Error::Stale {
                    opened: self.loaded.knowledge.to_string(),
                    now: now.knowledge.to_string(),
                }
            } else {
                Error::Stale {
                    opened: format!("{} in {a}", self.loaded.knowledge),
                    now: format!(
                        "{} in {b} (YNAB 4 moved the budget to a new data folder)",
                        now.knowledge
                    ),
                }
            });
        }

        let data = root.join(&self.loaded.meta.relative_data_folder_name);
        let device_dir = data.join(&self.device.guid);
        fs::create_dir_all(&device_dir).map_err(|e| Error::Io(device_dir.clone(), e))?;
        let diff_path = device_dir.join(&preview.file_name);
        if diff_path.exists() {
            return Err(Error::InvalidEdit(format!(
                "{} already exists",
                diff_path.display()
            )));
        }
        write_json_atomic(&diff_path, &preview.json)?;

        // Publish the diff before the device file advertises knowledge of it.
        let device_file = self.write_device_file(&preview.end)?;

        // Check: re-read, and every edit must be present with this device's version.
        let after = open(&root)?;
        if after.knowledge != preview.end {
            return Err(Error::Verify(format!(
                "knowledge is {} after saving, expected {}",
                after.knowledge, preview.end
            )));
        }
        let store = Store::from_snapshot(&after.raw);
        for (id, v) in &self.pending {
            let written = store
                .get(id)
                .and_then(|e| e.get("entityVersion"))
                .and_then(Value::as_str);
            if written != v.get("entityVersion").and_then(Value::as_str) {
                return Err(Error::Verify(format!(
                    "entity {id} did not read back as written"
                )));
            }
        }

        Ok(Some((
            SaveReport {
                diff_path,
                device_file,
                short_device_id: self.short_id,
                new_device: self.new_device,
                start: preview.start,
                end: preview.end,
                items: self.pending.len(),
            },
            after,
        )))
    }
}

/// Writes pretty JSON to a temporary file beside `path`, then renames it into place.
fn write_json_atomic(path: &Path, value: &Value) -> Result<(), Error> {
    let tmp = path.with_file_name(format!(
        ".{}.partial",
        path.file_name().unwrap().to_string_lossy()
    ));
    let bytes = serde_json::to_vec_pretty(value).expect("JSON serializes");
    fs::write(&tmp, bytes).map_err(|e| Error::Io(tmp.clone(), e))?;
    fs::rename(&tmp, path).map_err(|e| Error::Io(path.to_owned(), e))
}

/// `Thu Nov 26 22:08:34 GMT+0000 2026`, the form YNAB writes (in UTC here).
fn publish_time(t: std::time::SystemTime) -> String {
    let secs = t
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{} {} {:02} {:02}:{:02}:{:02} GMT+0000 {}",
        WEEKDAYS[days.rem_euclid(7) as usize],
        MONTHS[(month - 1) as usize],
        day,
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        year
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn publish_time_matches_ynab_format() {
        // 2016-09-12 16:52:00 UTC was a Monday.
        let t = UNIX_EPOCH + Duration::from_secs(1_473_699_120);
        assert_eq!(publish_time(t), "Mon Sep 12 16:52:00 GMT+0000 2016");
        assert_eq!(
            publish_time(UNIX_EPOCH),
            "Thu Jan 01 00:00:00 GMT+0000 1970"
        );
        // 2024-02-29 is a Thursday.
        assert_eq!(
            publish_time(UNIX_EPOCH + Duration::from_secs(1_709_164_800)),
            "Thu Feb 29 00:00:00 GMT+0000 2024"
        );
    }

    #[test]
    fn identity_guid_looks_like_ynab() {
        let d = DeviceIdentity::generate("test");
        assert_eq!(d.guid.len(), 36);
        assert_eq!(d.guid, d.guid.to_uppercase());
    }
}
