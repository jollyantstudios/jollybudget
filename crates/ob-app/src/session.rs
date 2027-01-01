//! An open budget: views built from what is on disk, and edits saved one diff at a time.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ob_format::{
    DeviceIdentity, Editor, EnterReport, LoadedBudget, NewAccount, NewScheduled, NewTransaction,
    NewTransfer, ReconcileReport, ScheduledChanges, TransactionChanges,
};
use ob_model::{ids, Budget, Cleared, Date, Money, Month, OverspendingHandling, Transaction};

use crate::views::*;

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The name of a month, e.g. "November".
pub fn month_name(month: Month) -> &'static str {
    MONTH_NAMES[usize::from(month.month - 1)]
}

/// Move the exact shortfall after checking both balances in the editor's current budget.
pub fn cover_overspending(
    editor: &mut Editor,
    month: Month,
    source: &str,
    target: &str,
) -> Result<Money> {
    if source == target {
        anyhow::bail!("Choose two distinct categories.");
    }
    let summaries = ob_engine::compute_months(&editor.budget()?, month);
    let summary = summaries.last().filter(|summary| summary.month == month);
    let balance = |id| {
        summary
            .and_then(|summary| summary.category(id))
            .map_or(Money::ZERO, |row| row.balance)
    };
    let shortfall = balance(target);
    if !shortfall.is_negative() {
        anyhow::bail!("The destination is not overspent in {month}.");
    }
    let amount = Money::from_milli(
        shortfall
            .milli()
            .checked_neg()
            .context("Shortfall is out of range.")?,
    );
    if balance(source) < amount {
        anyhow::bail!("The source category has less than {amount} available in {month}.");
    }
    editor.move_budgeted(month, source, target, amount)?;
    Ok(amount)
}

/// A budget opened by this installation.
pub struct Session {
    path: PathBuf,
    device: DeviceIdentity,
    loaded: LoadedBudget,
    month_cache: std::sync::Mutex<MonthCache>,
    revision: u64,
}

/// Every budget read by any session gets its own revision, so a view computed from one is never
/// mistaken for a view of another.
fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

// Monthly balances depend on carry-in from prior months. Keep the calculated
// prefix and formatted views together, and discard both when the loaded budget changes.
#[derive(Default)]
struct MonthCache {
    through: Option<Month>,
    summaries: Vec<ob_engine::MonthSummary>,
    views: HashMap<Month, BudgetMonth>,
}

impl Session {
    /// Opens a `.ynab4` budget. Nothing is written until an edit is made.
    pub fn open(path: impl AsRef<Path>, device: DeviceIdentity) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let loaded =
            ob_format::open(&path).with_context(|| format!("opening {}", path.display()))?;
        Ok(Session {
            path,
            device,
            loaded,
            month_cache: Default::default(),
            revision: next_revision(),
        })
    }

    /// Reads the budget from disk again (after an edit, or another device's changes).
    pub fn reload(&mut self) -> Result<()> {
        let loaded = ob_format::open(&self.path)
            .with_context(|| format!("reading {}", self.path.display()))?;
        self.replace_loaded(loaded);
        Ok(())
    }

    /// Adopt a complete, newer disk snapshot without reopening the budget.
    pub fn adopt_external_update(&mut self, next: LoadedBudget) -> bool {
        // A background result may arrive after a local edit or a budget switch.
        // Adopt only an unambiguous successor for the package still open.
        if next.path != self.loaded.path
            || !next.knowledge.strictly_dominates(&self.loaded.knowledge)
            || next.report.snapshot.is_none()
            || !next.report.conflicts.is_empty()
            || !next.report.orphans.is_empty()
        {
            return false;
        }
        self.replace_loaded(next);
        true
    }

    fn replace_loaded(&mut self, loaded: LoadedBudget) {
        self.loaded = loaded;
        self.month_cache = Default::default();
        self.revision = next_revision();
    }

    /// Changes whenever the budget in memory does, so views computed from it can be kept until
    /// then.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// This computer's identity in the budget.
    pub fn device(&self) -> &DeviceIdentity {
        &self.device
    }

    /// The devices registered in the budget's data folder.
    pub fn devices(&self) -> &[ob_format::Device] {
        &self.loaded.devices
    }

    pub fn name(&self) -> String {
        self.loaded.name()
    }

    pub fn budget(&self) -> &Budget {
        &self.loaded.budget
    }

    pub fn loaded(&self) -> &LoadedBudget {
        &self.loaded
    }

    // ----- views -----

    pub fn sidebar(&self) -> Sidebar {
        let b = self.budget();
        let mut unapproved: HashMap<&str, usize> = HashMap::new();
        for t in b.live_transactions().filter(|t| t.accepted == Some(false)) {
            *unapproved.entry(t.account_id.as_str()).or_default() += 1;
        }
        let mut accounts: Vec<_> = b.live_accounts().collect();
        accounts.sort_by_key(|a| a.sortable_index.unwrap_or(0));
        let balances = ob_engine::account_balances(b);
        let mut side = Sidebar::default();
        for a in accounts {
            let Some(bal) = balances.iter().find(|x| x.account_id == a.header.entity_id) else {
                continue;
            };
            let row = AccountRow {
                id: a.header.entity_id.clone(),
                name: a.account_name.clone(),
                on_budget: a.on_budget,
                closed: a.hidden,
                cleared: bal.cleared,
                uncleared: bal.uncleared,
                working: bal.working,
                unapproved: unapproved
                    .get(a.header.entity_id.as_str())
                    .copied()
                    .unwrap_or(0),
                note: a.note.clone().filter(|n| !n.is_empty()),
            };
            side.total += row.working;
            if row.closed {
                side.closed_accounts.push(row);
            } else if row.on_budget {
                side.budget_total += row.working;
                side.budget_accounts.push(row);
            } else {
                side.off_budget_total += row.working;
                side.off_budget_accounts.push(row);
            }
        }
        side
    }

    /// The month to show first: the current month if the budget reaches it, else its last month.
    pub fn default_month(&self, today: Date) -> Month {
        let now = today.month_of();
        match ob_engine::latest_data_month(self.budget()) {
            Some(last) if last < now => last,
            _ => now,
        }
    }

    pub fn budget_month(&self, month: Month) -> BudgetMonth {
        self.budget_months(&[month])
            .pop()
            .expect("requested one month")
    }

    pub fn budget_months(&self, months: &[Month]) -> Vec<BudgetMonth> {
        let Some(&through) = months.iter().max() else {
            return Vec::new();
        };
        let mut cache = self
            .month_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if cache.through.is_none_or(|cached| cached < through) {
            cache.summaries = ob_engine::compute_months(self.budget(), through);
            cache.through = Some(through);
        }
        let MonthCache {
            summaries, views, ..
        } = &mut *cache;
        months
            .iter()
            .map(|&month| {
                views
                    .entry(month)
                    .or_insert_with(|| {
                        let summary = summaries
                            .binary_search_by_key(&month, |row| row.month)
                            .ok()
                            .map(|index| &summaries[index]);
                        self.build_budget_month(month, summary)
                    })
                    .clone()
            })
            .collect()
    }

    fn build_budget_month(
        &self,
        month: Month,
        summary: Option<&ob_engine::MonthSummary>,
    ) -> BudgetMonth {
        let b = self.budget();
        let cat = |id: &str| summary.and_then(|s| s.category(id));
        let mut groups = Vec::new();
        // YNAB 4 always shows Hidden Categories last, even with nothing in it (Test 53).
        let hidden = b
            .master_categories
            .iter()
            .find(|m| m.header.entity_id == ob_model::ids::HIDDEN_MASTER);
        let hidden_subs: Vec<&ob_model::Category> = hidden
            .map(|m| m.subs().iter().filter(|c| !c.header.is_tombstone).collect())
            .unwrap_or_default();
        let masters = b
            .live_categories()
            .into_iter()
            .map(|(m, subs)| {
                (
                    m.header.entity_id.clone(),
                    m.name.clone(),
                    m.note.clone(),
                    subs,
                )
            })
            .chain(std::iter::once((
                ob_model::ids::HIDDEN_MASTER.to_owned(),
                hidden
                    .map(|m| m.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "Hidden Categories".to_owned()),
                None,
                hidden_subs,
            )));
        for (master_id, master_name, master_note, subs) in masters {
            let rows: Vec<CategoryRow> = subs
                .iter()
                .map(|c| {
                    let m = cat(&c.header.entity_id);
                    CategoryRow {
                        id: c.header.entity_id.clone(),
                        name: if master_id == ids::HIDDEN_MASTER {
                            ob_model::entities::hidden_category_parts(&c.name).map_or_else(
                                || c.name.clone(),
                                |(_, category, _)| category.to_owned(),
                            )
                        } else {
                            c.name.clone()
                        },
                        note: c.note.clone().filter(|n| !n.is_empty()),
                        budgeted: m.map_or(Money::ZERO, |m| m.budgeted),
                        activity: m.map_or(Money::ZERO, |m| m.activity),
                        balance: m.map_or(Money::ZERO, |m| m.balance),
                        arrow: m.is_some_and(|m| {
                            m.overspending == OverspendingHandling::Confined
                                && m.balance.is_negative()
                        }),
                    }
                })
                .collect();
            groups.push(CategoryGroup {
                id: master_id,
                name: master_name,
                note: master_note.filter(|n| !n.is_empty()),
                budgeted: rows.iter().map(|r| r.budgeted).sum(),
                activity: rows.iter().map(|r| r.activity).sum(),
                balance: rows.iter().map(|r| r.balance).sum(),
                rows,
            });
        }
        let zero = Money::ZERO;
        BudgetMonth {
            month,
            note: b
                .monthly_budgets
                .iter()
                .find(|row| !row.header.is_tombstone && row.month() == month)
                .and_then(|row| row.note.as_ref())
                .filter(|note| !note.trim().is_empty())
                .cloned(),
            not_budgeted_last_month: summary.map_or(zero, |s| s.not_budgeted_last_month),
            overspent_last_month: summary.map_or(zero, |s| s.overspent_last_month),
            income: summary.map_or(zero, |s| s.immediate_income + s.deferred_income),
            budgeted: summary.map_or(zero, |s| s.budgeted),
            available: summary.map_or(zero, |s| s.available),
            activity: groups.iter().map(|g| g.activity).sum(),
            balance: groups.iter().map(|g| g.balance).sum(),
            uncategorized: cat(ob_engine::UNCATEGORIZED).map_or(zero, |c| c.activity),
            groups,
        }
    }

    pub(crate) fn category_labels(&self) -> HashMap<String, String> {
        let mut names = HashMap::new();
        for m in &self.budget().master_categories {
            for c in m.subs() {
                let (group, category) = if m.header.entity_id == ids::HIDDEN_MASTER {
                    ob_model::entities::hidden_category_parts(&c.name).map_or(
                        (m.name.as_str(), c.name.as_str()),
                        |(group, category, _)| (group, category),
                    )
                } else {
                    (m.name.as_str(), c.name.as_str())
                };
                names.insert(c.header.entity_id.clone(), format!("{group}: {category}"));
            }
        }
        names
    }

    fn category_label(
        &self,
        names: &HashMap<String, String>,
        id: Option<&str>,
        date: Date,
    ) -> String {
        match id {
            None => String::new(),
            Some(ids::IMMEDIATE_INCOME) => format!("Income for {}", month_name(date.month_of())),
            Some(ids::DEFERRED_INCOME) => {
                format!("Income for {}", month_name(date.month_of().next()))
            }
            Some(ids::SPLIT) => "Split (Multiple Categories)...".to_string(),
            Some(c) => names.get(c).cloned().unwrap_or_else(|| c.to_string()),
        }
    }

    fn payee_label(&self, id: Option<&str>) -> String {
        id.and_then(|p| self.budget().payee(p))
            .and_then(|p| p.name.clone())
            .unwrap_or_default()
    }

    /// The register for one account, or all accounts, oldest first, with running balances.
    pub fn register(&self, account_id: Option<&str>) -> Vec<RegisterRow> {
        let b = self.budget();
        let names = self.category_labels();
        // Looked up for every row: index them once rather than search each time.
        let accounts: HashMap<&str, &ob_model::Account> = b
            .accounts
            .iter()
            .map(|a| (a.header.entity_id.as_str(), a))
            .collect();
        let account = |id: &str| accounts.get(id).copied();
        let payees: HashMap<&str, &str> = b
            .payees
            .iter()
            .filter_map(|p| Some((p.header.entity_id.as_str(), p.name.as_deref()?)))
            .collect();
        let payee_label = |id: Option<&str>| {
            id.and_then(|p| payees.get(p))
                .map(|n| (*n).to_owned())
                .unwrap_or_default()
        };
        let transfer_accounts: HashMap<&str, &str> = b
            .transactions
            .iter()
            .map(|x| (x.header.entity_id.as_str(), x.account_id.as_str()))
            .collect();
        let on_budget = |id: &str| account(id).is_some_and(|a| a.on_budget);
        let needs_category = |t: &Transaction| {
            // On budget, not a split, no category, and not a transfer to another budget account.
            on_budget(&t.account_id)
                && t.category_id.is_none()
                && !t
                    .transfer_transaction_id
                    .as_deref()
                    .and_then(|id| transfer_accounts.get(id))
                    .is_some_and(|a| on_budget(a))
        };
        let mut txs: Vec<&Transaction> = b
            .live_transactions()
            .filter(|t| account_id.is_none_or(|a| t.account_id == a))
            .filter(|t| account(&t.account_id).is_some_and(|a| !a.header.is_tombstone))
            .collect();
        txs.sort_by(|x, y| (x.date, &x.header.entity_id).cmp(&(y.date, &y.header.entity_id)));
        let reconciled_ids: std::collections::HashSet<_> = b
            .live_transactions()
            .filter(|tx| tx.cleared == Some(Cleared::Reconciled))
            .map(|tx| tx.header.entity_id.as_str())
            .collect();
        let mut running = Money::ZERO;
        txs.into_iter()
            .map(|t| {
                running += t.amount;
                RegisterRow {
                    id: t.header.entity_id.clone(),
                    account_id: t.account_id.clone(),
                    account: account(&t.account_id)
                        .map(|a| a.account_name.clone())
                        .unwrap_or_default(),
                    date: t.date,
                    payee: payee_label(t.payee_id.as_deref()),
                    category: self.category_label(&names, t.category_id.as_deref(), t.date),
                    memo: t.memo.clone().unwrap_or_default(),
                    amount: t.amount,
                    cleared: match t.cleared {
                        Some(Cleared::Reconciled) => ClearedState::Reconciled,
                        _ if t.is_cleared() => ClearedState::Cleared,
                        _ => ClearedState::Uncleared,
                    },
                    unapproved: t.accepted == Some(false),
                    is_transfer: t.transfer_transaction_id.is_some(),
                    transfer_account_id: t
                        .transfer_transaction_id
                        .as_ref()
                        .and(t.target_account_id.clone()),
                    transfer_partner_reconciled: t
                        .transfer_transaction_id
                        .as_deref()
                        .is_some_and(|id| reconciled_ids.contains(id)),
                    category_id: t.category_id.clone(),
                    category_editable: on_budget(&t.account_id)
                        && (t.transfer_transaction_id.is_none()
                            || t.target_account_id
                                .as_deref()
                                .and_then(account)
                                .is_some_and(|a| !a.on_budget)),
                    splits: t
                        .splits()
                        .iter()
                        .filter(|s| !s.header.is_tombstone)
                        .map(|s| SplitRow {
                            id: s.header.entity_id.clone(),
                            is_transfer: s.transfer_transaction_id.is_some()
                                || s.target_account_id.is_some(),
                            category_id: s.category_id.clone(),
                            category: self.category_label(&names, s.category_id.as_deref(), t.date),
                            memo: s.memo.clone().unwrap_or_default(),
                            amount: s.amount,
                        })
                        .collect(),
                    running_balance: running,
                    flag: t.flag.clone().filter(|f| !f.is_empty()),
                    check_number: match &t.check_number {
                        Some(serde_json::Value::String(c)) => c.clone(),
                        Some(serde_json::Value::Number(n)) => n.to_string(),
                        _ => String::new(),
                    },
                    needs_category: needs_category(t),
                    imported: t.imported_payee.is_some()
                        || t.fitid.is_some()
                        || t.ynab_id.is_some(),
                    matched: t
                        .matched_transactions
                        .as_ref()
                        .and_then(|_| self.matched_view(&names, t)),
                }
            })
            .collect()
    }

    /// The budget's date and money formats.
    pub fn formats(&self) -> crate::Formats {
        crate::Formats::for_budget(self.budget())
    }

    fn matched_view(
        &self,
        names: &std::collections::HashMap<String, String>,
        t: &Transaction,
    ) -> Option<MatchedView> {
        let mts = t.matched_transactions.as_ref()?;
        let side = |v: &serde_json::Value| -> Option<MatchedSide> {
            let date: Date = v.get("date")?.as_str()?.parse().ok()?;
            let payee = v
                .get("importedPayee")
                .and_then(|p| p.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| self.payee_label(v.get("payeeId").and_then(|p| p.as_str())));
            let category =
                self.category_label(names, v.get("categoryId").and_then(|c| c.as_str()), date);
            let memo = v
                .get("memo")
                .and_then(|m| m.as_str())
                .unwrap_or("")
                .to_owned();
            Some(MatchedSide {
                date,
                payee,
                category,
                memo,
            })
        };
        let id = &t.header.entity_id;
        let bank_id = format!("MT/{id}/MatchedTransaction/{id}");
        let bank = mts
            .iter()
            .find(|m| m.get("entityId").and_then(|e| e.as_str()) == Some(&bank_id))?;
        let yours = mts
            .iter()
            .find(|m| m.get("entityId").and_then(|e| e.as_str()) != Some(&bank_id))?;
        // The hand-entered side shows its own payee, not the bank's text.
        let mut y = side(yours)?;
        y.payee = self.payee_label(yours.get("payeeId").and_then(|p| p.as_str()));
        Some(MatchedView {
            bank: side(bank)?,
            yours: y,
        })
    }

    /// Scheduled transactions for one account, or all, by next due date.
    pub fn scheduled(&self, account_id: Option<&str>) -> Vec<ScheduledRow> {
        let b = self.budget();
        let names = self.category_labels();
        let mut rows: Vec<ScheduledRow> = b
            .scheduled_transactions
            .iter()
            .filter(|s| !s.transaction.header.is_tombstone)
            .filter(|s| account_id.is_none_or(|a| s.transaction.account_id == a))
            .map(|s| {
                let t = &s.transaction;
                ScheduledRow {
                    id: t.header.entity_id.clone(),
                    account: b
                        .account(&t.account_id)
                        .map(|a| a.account_name.clone())
                        .unwrap_or_default(),
                    next: t.date,
                    repeats: s
                        .frequency
                        .as_ref()
                        .map_or_else(String::new, |f| frequency_label(&f.to_string())),
                    payee: self.payee_label(t.payee_id.as_deref()),
                    category: self.category_label(&names, t.category_id.as_deref(), t.date),
                    category_id: t.category_id.clone(),
                    memo: t.memo.clone().unwrap_or_default(),
                    amount: t.amount,
                    frequency: s.frequency.clone(),
                    transfer: t.target_account_id.is_some(),
                }
            })
            .collect();
        rows.sort_by(|a, b| (a.next, &a.id).cmp(&(b.next, &b.id)));
        rows
    }

    /// Categories to pick from for a transaction, in budget order, income first.
    pub fn category_choices(&self) -> Vec<CategoryChoice> {
        let mut out = vec![
            CategoryChoice {
                id: ids::IMMEDIATE_INCOME.into(),
                label: "Income for this month".into(),
            },
            CategoryChoice {
                id: ids::DEFERRED_INCOME.into(),
                label: "Income for next month".into(),
            },
        ];
        for (m, subs) in self.budget().live_categories() {
            if m.header.entity_id == ids::PRE_YNAB_DEBT_MASTER {
                continue;
            }
            for c in subs {
                out.push(CategoryChoice {
                    id: c.header.entity_id.clone(),
                    label: format!("{}: {}", m.name, c.name),
                });
            }
        }
        out
    }

    /// Names of payees to suggest (not transfer payees), alphabetically.
    pub fn payee_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .budget()
            .payees
            .iter()
            .filter(|p| !p.header.is_tombstone && p.target_account_id.is_none())
            .filter(|p| p.enabled != Some(false))
            .filter_map(|p| p.name.clone())
            .collect();
        v.sort_by_key(|n| n.to_lowercase());
        v.dedup();
        v
    }

    /// Each payee's autofill, by lower-case name.
    pub fn payee_autofills(&self) -> HashMap<String, PayeeAutofill> {
        self.budget()
            .payees
            .iter()
            .filter(|p| !p.header.is_tombstone && p.target_account_id.is_none())
            .filter_map(|p| {
                let name = p.name.as_ref()?.to_lowercase();
                Some((
                    name,
                    PayeeAutofill {
                        category_id: p.auto_fill_category_id.clone(),
                        amount: p.auto_fill_amount.unwrap_or(Money::ZERO),
                        memo: p.auto_fill_memo.clone().filter(|m| !m.is_empty()),
                    },
                ))
            })
            .collect()
    }

    // ----- edits: each one is saved as its own diff -----

    /// Opens an editor as this device, applies `f`, saves if anything changed, and reads the
    /// budget again. Returns `f`'s message.
    pub fn edit<T>(&mut self, f: impl FnOnce(&mut Editor) -> Result<T>) -> Result<T> {
        let (out, saved) = {
            // Cloud sync changes the package on another thread; keep it out until the diff is
            // written.
            let _lock = ob_format::package_lock();
            // Start from the budget already in memory unless the package changed since.
            let mut ed = if ob_format::changed_since(&self.loaded) {
                Editor::open(&self.path, self.device.clone())?
            } else {
                Editor::from_loaded(self.loaded.clone(), self.device.clone())?
            };
            let out = f(&mut ed)?;
            (out, ed.save_verified()?)
        };
        if let Some((_, loaded)) = saved {
            self.replace_loaded(loaded);
        } else {
            self.reload()?;
        }
        Ok(out)
    }

    /// Fill zero-budgeted visible categories in one versioned edit. Only positive suggestions
    /// are applied, so Balance to 0.00 covers overspending without taking back carried money.
    pub fn quick_budget_empty(
        &mut self,
        month: Month,
        preset: ob_engine::QuickBudgetPreset,
    ) -> Result<usize> {
        self.edit(|editor| {
            let budget = editor.budget()?;
            let quick = ob_engine::QuickBudget::new(&budget, month);
            let summaries = ob_engine::compute_months(&budget, month);
            let current = summaries
                .iter()
                .rev()
                .find(|summary| summary.month == month);
            let mut changed = 0;
            for (_, categories) in budget.live_categories() {
                for category in categories {
                    let id = &category.header.entity_id;
                    if current
                        .and_then(|summary| summary.category(id))
                        .is_some_and(|row| !row.budgeted.is_zero())
                    {
                        continue;
                    }
                    let Some(amount) = quick.amount(preset, id) else {
                        continue;
                    };
                    if amount.milli() > 0 {
                        editor.set_budgeted(month, id, amount)?;
                        changed += 1;
                    }
                }
            }
            Ok(changed)
        })
    }

    /// Each Quick Budget option's suggestion for a category, with how many months an average
    /// could use, for the budget screen's menu.
    pub fn quick_budget_options(
        &self,
        month: Month,
        category: &str,
    ) -> Vec<(ob_engine::QuickBudgetPreset, Option<Money>, usize)> {
        let quick = ob_engine::QuickBudget::new(self.budget(), month);
        ob_engine::QuickBudgetPreset::ALL
            .iter()
            .map(|&preset| {
                (
                    preset,
                    quick.amount(preset, category),
                    quick.months_available(preset),
                )
            })
            .collect()
    }

    pub fn set_budgeted(&mut self, month: Month, category_id: &str, amount: Money) -> Result<()> {
        self.edit(|ed| Ok(ed.set_budgeted(month, category_id, amount)?))
    }

    pub fn move_budgeted(
        &mut self,
        month: Month,
        source: &str,
        target: &str,
        amount: Money,
    ) -> Result<()> {
        self.edit(|editor| Ok(editor.move_budgeted(month, source, target, amount)?))
    }

    /// Turns the red arrow on or off for a category from `month` on.
    pub fn set_arrow(&mut self, month: Month, category_id: &str, on: bool) -> Result<()> {
        let handling = if on {
            OverspendingHandling::Confined
        } else {
            OverspendingHandling::AffectsBuffer
        };
        self.edit(|ed| Ok(ed.set_overspending_handling(month, category_id, Some(handling))?))
    }

    pub fn add_transaction(&mut self, tx: NewTransaction) -> Result<String> {
        self.edit(|ed| Ok(ed.add_transaction(tx)?))
    }

    pub fn edit_transaction(&mut self, id: &str, changes: TransactionChanges) -> Result<()> {
        self.edit(|ed| Ok(ed.edit_transaction(id, changes)?))
    }

    pub fn delete_transaction(&mut self, id: &str) -> Result<()> {
        self.edit(|ed| Ok(ed.delete_transaction(id)?))
    }

    /// Cleared ↔ uncleared. Reconciled transactions stay as they are.
    pub fn toggle_cleared(&mut self, id: &str) -> Result<()> {
        let t = self
            .budget()
            .live_transactions()
            .find(|t| t.header.entity_id == id)
            .context("no such transaction")?;
        if t.cleared == Some(Cleared::Reconciled) {
            anyhow::bail!("this transaction is reconciled; change it in a reconciliation");
        }
        let cleared = !t.is_cleared();
        self.edit_transaction(
            id,
            TransactionChanges {
                cleared: Some(cleared),
                ..Default::default()
            },
        )
    }

    pub fn approve(&mut self, id: &str) -> Result<()> {
        self.edit(|ed| Ok(ed.approve_transaction(id)?))
    }

    /// Approves these transactions (and the other sides of transfers), as one edit.
    pub fn approve_many(&mut self, ids: &[String]) -> Result<()> {
        self.edit(|ed| {
            for id in ids {
                ed.approve_transaction(id)?;
            }
            Ok(())
        })
    }

    /// Marks these transactions cleared or uncleared, as one edit; reconciled ones stay.
    pub fn set_cleared_many(&mut self, ids: &[String], cleared: bool) -> Result<usize> {
        let b = self.budget();
        let todo: Vec<String> = ids
            .iter()
            .filter(|id| {
                b.live_transactions().any(|t| {
                    &t.header.entity_id == *id
                        && t.cleared != Some(Cleared::Reconciled)
                        && t.is_cleared() != cleared
                })
            })
            .cloned()
            .collect();
        let n = todo.len();
        if n == 0 {
            return Ok(0);
        }
        self.edit(|ed| {
            for id in &todo {
                ed.edit_transaction(
                    id,
                    TransactionChanges {
                        cleared: Some(cleared),
                        ..Default::default()
                    },
                )?;
            }
            Ok(())
        })?;
        Ok(n)
    }

    /// Sets or removes the flag on these transactions, as one edit. Reconciled transactions can
    /// be flagged too, as in YNAB 4. Returns how many changed.
    pub fn set_flag_many(&mut self, ids: &[String], flag: Option<&str>) -> Result<usize> {
        let b = self.budget();
        let todo: Vec<String> = ids
            .iter()
            .filter(|id| {
                b.live_transactions()
                    .any(|t| &t.header.entity_id == *id && t.flag.as_deref() != flag)
            })
            .cloned()
            .collect();
        if todo.is_empty() {
            return Ok(0);
        }
        self.edit(|ed| {
            for id in &todo {
                ed.edit_transaction(
                    id,
                    TransactionChanges {
                        flag: Some(flag.map(str::to_owned)),
                        ..Default::default()
                    },
                )?;
            }
            Ok(())
        })?;
        Ok(todo.len())
    }

    /// Deletes these transactions, as one edit.
    pub fn delete_many(&mut self, ids: &[String]) -> Result<()> {
        self.edit(|ed| {
            for id in ids {
                ed.delete_transaction(id)?;
            }
            Ok(())
        })
    }

    /// Approves everything waiting, in one account or all; returns how many.
    pub fn approve_all(&mut self, account_id: Option<&str>) -> Result<usize> {
        self.edit(|ed| Ok(ed.approve_all(account_id)?))
    }

    pub fn add_account(&mut self, account: NewAccount) -> Result<String> {
        self.edit(|ed| Ok(ed.add_account(account)?))
    }

    /// Renames an account (and its transfer payee) and/or sets its note.
    pub fn edit_account(&mut self, id: &str, change: ob_format::AccountChange) -> Result<()> {
        self.edit(|ed| Ok(ed.edit_account(id, change)?))
    }

    /// The payees Payee Settings lists, by name, with their rename rules. Transfer payees are
    /// listed for open and closed accounts alike, as YNAB 4 lists them.
    pub fn payee_settings(&self) -> Vec<crate::PayeeSetting> {
        let b = self.budget();
        let mut counts = HashMap::new();
        for t in b.live_transactions() {
            if let Some(p) = &t.payee_id {
                *counts.entry(p.as_str()).or_insert(0usize) += 1;
            }
        }
        let live_account = |id: &str| b.live_accounts().any(|a| a.header.entity_id == id);
        let mut out: Vec<crate::PayeeSetting> = b
            .payees
            .iter()
            .filter(|p| !p.header.is_tombstone)
            .filter(|p| p.target_account_id.as_deref().is_none_or(live_account))
            .map(|p| crate::PayeeSetting {
                id: p.header.entity_id.clone(),
                name: p.name.clone().unwrap_or_default(),
                transfer: p.target_account_id.is_some(),
                enabled: p.enabled != Some(false),
                category_id: p
                    .auto_fill_category_id
                    .clone()
                    .filter(|c| c != ob_model::ids::SPLIT),
                rules: p
                    .rename_conditions
                    .iter()
                    .flatten()
                    .filter(|r| !r.header.is_tombstone)
                    .map(|r| ob_format::PayeeRule {
                        id: Some(r.header.entity_id.clone()),
                        operator: r.operator.clone().unwrap_or_default(),
                        operand: r.operand.clone().unwrap_or_default(),
                    })
                    .collect(),
                transactions: counts
                    .get(p.header.entity_id.as_str())
                    .copied()
                    .unwrap_or(0),
            })
            .collect();
        out.sort_by_key(|p| p.name.to_lowercase());
        out
    }

    /// The names of the other payees (not transfer payees) that a rename rule matches.
    pub fn payees_matching(&self, rules: &[(String, String)], except: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .budget()
            .payees
            .iter()
            .filter(|p| !p.header.is_tombstone && p.target_account_id.is_none())
            .filter(|p| p.header.entity_id != except)
            .filter_map(|p| p.name.clone())
            .filter(|n| {
                rules
                    .iter()
                    .any(|(op, text)| ob_format::rule_matches(op, text, n))
            })
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    pub fn set_payee_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        self.edit(|ed| Ok(ed.set_payee_enabled(id, enabled)?))
    }

    pub fn set_payee_category(&mut self, id: &str, category: Option<&str>) -> Result<()> {
        self.edit(|ed| Ok(ed.set_payee_category(id, category)?))
    }

    pub fn set_payee_rules(&mut self, id: &str, rules: &[ob_format::PayeeRule]) -> Result<()> {
        self.edit(|ed| Ok(ed.set_payee_rules(id, rules)?))
    }

    /// Combines the payees this payee's rename rules match into it; returns how many.
    pub fn rename_existing_payees(&mut self, id: &str) -> Result<usize> {
        self.edit(|ed| Ok(ed.rename_existing_payees(id)?))
    }

    /// The register's "Rename like payees": see [`ob_format::Editor::rename_like_payees`].
    pub fn rename_like_payees(
        &mut self,
        from: &str,
        operator: &str,
        operand: &str,
        name: &str,
    ) -> Result<String> {
        self.edit(|ed| Ok(ed.rename_like_payees(from, operator, operand, name)?))
    }

    /// Sets the category of these transactions (`None` removes it), leaving out splits and
    /// those that already have it. Returns how many changed.
    pub fn categorize_many(&mut self, ids: &[String], category: Option<&str>) -> Result<usize> {
        let b = self.budget();
        let todo: Vec<String> = ids
            .iter()
            .filter(|id| {
                b.live_transactions().any(|t| {
                    &t.header.entity_id == *id
                        && t.category_id.as_deref() != Some(ob_model::ids::SPLIT)
                        && t.category_id.as_deref() != category
                })
            })
            .cloned()
            .collect();
        if todo.is_empty() {
            return Ok(0);
        }
        self.edit(|ed| {
            for id in &todo {
                ed.edit_transaction(
                    id,
                    TransactionChanges {
                        category_id: Some(category.map(str::to_owned)),
                        ..Default::default()
                    },
                )?;
            }
            Ok(())
        })?;
        Ok(todo.len())
    }

    pub fn move_transactions(
        &mut self,
        ids: &[String],
        account: &str,
    ) -> Result<ob_format::MoveReport> {
        self.edit(|ed| Ok(ed.move_transactions(ids, account)?))
    }

    pub fn match_transactions(&mut self, a: &str, b: &str) -> Result<String> {
        self.edit(|ed| Ok(ed.match_transactions(a, b)?))
    }

    pub fn unmatch_transaction(&mut self, id: &str) -> Result<String> {
        self.edit(|ed| Ok(ed.unmatch_transaction(id)?))
    }

    pub fn move_to_scheduler(&mut self, id: &str) -> Result<String> {
        self.edit(|ed| Ok(ed.move_to_scheduler(id)?))
    }

    pub fn rename_payee(&mut self, id: &str, name: &str) -> Result<()> {
        self.edit(|ed| Ok(ed.rename_payee(id, name)?))
    }

    pub fn merge_payees(
        &mut self,
        keep: &str,
        merged: &[String],
        name: Option<&str>,
    ) -> Result<()> {
        let refs: Vec<&str> = merged.iter().map(String::as_str).collect();
        self.edit(|ed| Ok(ed.merge_payees(keep, &refs, name)?))
    }

    /// Brings back deleted transactions, as YNAB 4's Undo does after a delete.
    pub fn restore_many(&mut self, ids: &[String]) -> Result<()> {
        self.edit(|ed| {
            for id in ids {
                // Both sides of a transfer come back with the first.
                if ed.entity(id).is_some_and(|t| t["isTombstone"] == true) {
                    ed.restore_transaction(id)?;
                }
            }
            Ok(())
        })
    }

    pub fn set_account_closed(&mut self, id: &str, closed: bool) -> Result<()> {
        self.edit(|editor| Ok(editor.set_account_closed(id, closed)?))
    }

    pub fn add_transfer(&mut self, transfer: NewTransfer) -> Result<(String, String)> {
        self.edit(|ed| Ok(ed.add_transfer(transfer)?))
    }

    pub fn reconcile(
        &mut self,
        account_id: &str,
        date: Date,
        statement: Money,
    ) -> Result<ReconcileReport> {
        self.edit(|ed| Ok(ed.reconcile(account_id, date, statement)?))
    }

    /// Each account's start: the date of its first transaction. YNAB 4 leaves out imported
    /// transactions dated before it unless asked.
    pub fn account_starts(&self) -> std::collections::HashMap<String, Date> {
        let mut out: std::collections::HashMap<String, Date> = Default::default();
        for t in self
            .loaded
            .budget
            .transactions
            .iter()
            .filter(|t| !t.header.is_tombstone)
        {
            out.entry(t.account_id.clone())
                .and_modify(|d| *d = (*d).min(t.date))
                .or_insert(t.date);
        }
        out
    }

    /// How YNAB 4 names an account in a bank file: "CHECKING: ********5566" for OFX (Test 49b);
    /// otherwise its name in the file, or "Account N" when the file has several.
    pub fn import_label(account: &ob_import::ImportAccount, n: usize, of: usize) -> String {
        match (&account.account_id, &account.name) {
            (Some(id), _) => {
                let last4: String = id
                    .chars()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                match &account.account_type {
                    Some(t) => format!("{}: ********{last4}", t.to_uppercase()),
                    None => format!("********{last4}"),
                }
            }
            (None, Some(name)) => name.clone(),
            (None, None) if of == 1 => "Transactions".into(),
            (None, None) => format!("Account {}", n + 1),
        }
    }

    /// Reads a bank file (OFX/QFX, QIF or CSV) to import.
    pub fn read_import_file(path: &std::path::Path) -> Result<ob_import::ImportFile> {
        let text = std::fs::read(path)?;
        let text = String::from_utf8(text.clone())
            .unwrap_or_else(|_| text.iter().map(|&b| b as char).collect());
        Ok(ob_import::ImportFile::parse(
            &text,
            path.file_name().and_then(|n| n.to_str()),
        )?)
    }

    /// The account a bank account in an OFX file was imported into before, if any.
    pub fn mapped_account(&self, account: &ob_import::ImportAccount) -> Option<String> {
        Editor::open(&self.path, self.device.clone())
            .ok()?
            .mapped_account(account)
    }

    /// Imports one account's transactions from a bank file into the budget account in `opts`.
    pub fn import(
        &mut self,
        account: &ob_import::ImportAccount,
        opts: &ob_format::ImportOptions,
    ) -> Result<ob_format::ImportReport> {
        self.edit(|ed| Ok(ed.import_transactions(account, opts)?))
    }

    /// Enters scheduled transactions due by `today`, as YNAB 4 does when it opens a budget.
    pub fn enter_due_scheduled(&mut self, today: Date) -> Result<EnterReport> {
        self.edit(|ed| Ok(ed.enter_due_scheduled(today)?))
    }

    pub fn add_scheduled(&mut self, st: NewScheduled) -> Result<String> {
        self.edit(|ed| Ok(ed.add_scheduled(st)?))
    }

    pub fn add_scheduled_transfer(&mut self, t: ob_format::NewScheduledTransfer) -> Result<String> {
        self.edit(|ed| Ok(ed.add_scheduled_transfer(t)?))
    }

    pub fn edit_scheduled(&mut self, id: &str, changes: ScheduledChanges) -> Result<()> {
        self.edit(|ed| Ok(ed.edit_scheduled(id, changes)?))
    }

    pub fn delete_scheduled(&mut self, id: &str) -> Result<()> {
        self.edit(|ed| Ok(ed.delete_scheduled(id)?))
    }

    pub fn add_master_category(&mut self, name: &str) -> Result<String> {
        self.edit(|ed| Ok(ed.add_master_category(name)?))
    }

    pub fn add_category(&mut self, master_id: &str, name: &str) -> Result<String> {
        self.edit(|ed| Ok(ed.add_category(master_id, name)?))
    }

    pub fn rename_category(&mut self, id: &str, name: &str) -> Result<()> {
        self.edit(|ed| Ok(ed.rename_category(id, name)?))
    }

    /// Renames a category or master category and/or sets its note, in one save.
    pub fn edit_category(
        &mut self,
        id: &str,
        name: Option<&str>,
        note: Option<Option<&str>>,
    ) -> Result<()> {
        self.edit(|ed| {
            if let Some(name) = name {
                ed.rename_category(id, name)?;
            }
            if let Some(note) = note {
                ed.set_category_note(id, note)?;
            }
            Ok(())
        })
    }

    /// Deletes a category no transaction uses, or an empty master category.
    pub fn delete_category(&mut self, id: &str) -> Result<()> {
        self.edit(|ed| Ok(ed.delete_category(id)?))
    }
}

/// "TwiceAMonth" → "Twice a month", as YNAB 4 shows it.
pub fn frequency_label(f: &str) -> String {
    match f {
        "Once" => "Once",
        "Daily" => "Daily",
        "Weekly" => "Weekly",
        "EveryOtherWeek" => "Every other week",
        "TwiceAMonth" => "Twice a month",
        "Every4Weeks" => "Every 4 weeks",
        "Monthly" => "Monthly",
        "EveryOtherMonth" => "Every other month",
        "Every3Months" => "Every 3 months",
        "Every4Months" => "Every 4 months",
        "TwiceAYear" => "Twice a year",
        "Yearly" => "Yearly",
        "EveryOtherYear" => "Every other year",
        other => other,
    }
    .to_string()
}
