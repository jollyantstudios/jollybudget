//! The budget's entities, shaped like the JSON in `Budget.yfull`.
//!
//! Every struct keeps unknown keys in `extra`, so a field this code doesn't model
//! is preserved when a budget is written back.

use crate::date::{Date, Month};
use crate::enums::{AccountType, CategoryType, Cleared, Frequency, OverspendingHandling};
use crate::money::Money;
use crate::version::{VersionStamp, VersionVector};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub type Extra = Map<String, Value>;

/// Fields every syncable entity carries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHeader {
    pub entity_id: String,
    pub entity_type: String,
    #[serde(default)]
    pub entity_version: Option<VersionStamp>,
    #[serde(default)]
    pub made_with_knowledge: Option<VersionVector>,
    #[serde(default)]
    pub is_tombstone: bool,
    #[serde(default)]
    pub is_resolved_conflict: Option<bool>,
}

/// Reserved IDs that YNAB 4 creates itself. They are never stored as categories
/// in the file but transactions and budgets refer to them.
pub mod ids {
    pub const IMMEDIATE_INCOME: &str = "Category/__ImmediateIncome__";
    pub const DEFERRED_INCOME: &str = "Category/__DeferredIncome__";
    pub const SPLIT: &str = "Category/__Split__";
    pub const HIDDEN_MASTER: &str = "MasterCategory/__Hidden__";
    pub const TRANSFER_PAYEE_PREFIX: &str = "Payee/Transfer:";
    pub const PRE_YNAB_DEBT_PREFIX: &str = "Category/PreYNABDebt/";
    pub const PRE_YNAB_DEBT_MASTER: &str = "MasterCategory/__PreYNABDebtMaster__";

    /// `MB/2016-09`
    pub fn monthly_budget(month: crate::Month) -> String {
        format!("MB/{month}")
    }

    /// `MCB/2016-09/A8`
    pub fn monthly_category_budget(month: crate::Month, category_id: &str) -> String {
        format!("MCB/{month}/{category_id}")
    }

    pub fn transfer_payee(account_id: &str) -> String {
        format!("{TRANSFER_PAYEE_PREFIX}{account_id}")
    }

    /// `Category/PreYNABDebt/<account>`: a debt account's Pre-YNAB Debt category.
    pub fn pre_ynab_debt_category(account_id: &str) -> String {
        format!("{PRE_YNAB_DEBT_PREFIX}{account_id}")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    #[serde(flatten)]
    pub header: SyncHeader,
    #[serde(default)]
    pub account_name: String,
    pub account_type: AccountType,
    #[serde(default)]
    pub on_budget: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub sortable_index: Option<i64>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub last_reconciled_date: Option<Date>,
    #[serde(default)]
    pub last_reconciled_balance: Option<Money>,
    #[serde(default)]
    pub last_entered_check_number: Option<Value>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payee {
    #[serde(flatten)]
    pub header: SyncHeader,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub target_account_id: Option<String>,
    #[serde(default)]
    pub auto_fill_category_id: Option<String>,
    #[serde(default)]
    pub auto_fill_memo: Option<String>,
    #[serde(default)]
    pub auto_fill_amount: Option<Money>,
    #[serde(default)]
    pub rename_conditions: Option<Vec<PayeeStringCondition>>,
    #[serde(default)]
    pub locations: Option<Vec<PayeeLocation>>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayeeStringCondition {
    #[serde(flatten)]
    pub header: SyncHeader,
    #[serde(default)]
    pub parent_payee_id: Option<String>,
    /// Is, Contains, StartsWith or EndsWith.
    #[serde(default)]
    pub operator: Option<String>,
    #[serde(default)]
    pub operand: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayeeLocation {
    #[serde(flatten)]
    pub header: SyncHeader,
    #[serde(default)]
    pub parent_payee_id: Option<String>,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MasterCategory {
    #[serde(flatten)]
    pub header: SyncHeader,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type", default)]
    pub category_type: Option<CategoryType>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub sortable_index: Option<i64>,
    #[serde(default)]
    pub deleteable: Option<bool>,
    #[serde(default)]
    pub expanded: Option<bool>,
    #[serde(default)]
    pub sub_categories: Option<Vec<Category>>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl MasterCategory {
    pub fn subs(&self) -> &[Category] {
        self.sub_categories.as_deref().unwrap_or(&[])
    }
}

/// YNAB 4 stores the original group name, category name and group ID in a hidden category's name.
pub fn hidden_category_parts(name: &str) -> Option<(&str, &str, &str)> {
    let (label, group_id) = name.rsplit_once(" ` ")?;
    let (group, category) = label.split_once(" ` ")?;
    (!group_id.is_empty() && !category.is_empty()).then_some((group, category, group_id))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    #[serde(flatten)]
    pub header: SyncHeader,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type", default)]
    pub category_type: Option<CategoryType>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub sortable_index: Option<i64>,
    #[serde(default)]
    pub master_category_id: Option<String>,
    /// YNAB 4's own last-computed balance. Informational; the engine recomputes it.
    #[serde(default)]
    pub cached_balance: Option<Money>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyBudget {
    #[serde(flatten)]
    pub header: SyncHeader,
    /// First day of the month, e.g. `2016-09-01`.
    pub month: Date,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub monthly_sub_category_budgets: Option<Vec<MonthlyCategoryBudget>>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl MonthlyBudget {
    pub fn month(&self) -> Month {
        self.month.month_of()
    }

    pub fn category_budgets(&self) -> &[MonthlyCategoryBudget] {
        self.monthly_sub_category_budgets.as_deref().unwrap_or(&[])
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyCategoryBudget {
    #[serde(flatten)]
    pub header: SyncHeader,
    pub category_id: String,
    #[serde(default)]
    pub parent_monthly_budget_id: Option<String>,
    #[serde(default)]
    pub budgeted: Option<Money>,
    /// None means "same as the previous month".
    #[serde(default)]
    pub overspending_handling: Option<OverspendingHandling>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transaction {
    #[serde(flatten)]
    pub header: SyncHeader,
    pub account_id: String,
    pub date: Date,
    #[serde(default)]
    pub amount: Money,
    #[serde(default)]
    pub payee_id: Option<String>,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub memo: Option<String>,
    #[serde(default)]
    pub check_number: Option<Value>,
    #[serde(default)]
    pub cleared: Option<Cleared>,
    #[serde(default)]
    pub flag: Option<String>,
    #[serde(default)]
    pub accepted: Option<bool>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub imported_payee: Option<String>,
    #[serde(rename = "FITID", default)]
    pub fitid: Option<String>,
    #[serde(rename = "YNABID", default)]
    pub ynab_id: Option<String>,
    #[serde(default)]
    pub target_account_id: Option<String>,
    #[serde(default)]
    pub transfer_transaction_id: Option<String>,
    #[serde(default)]
    pub date_entered_from_schedule: Option<Date>,
    #[serde(default)]
    pub parent_transaction_id_if_matched: Option<String>,
    #[serde(default)]
    pub sub_transactions: Option<Vec<SubTransaction>>,
    /// Bank-side copies kept when an import was matched. Kept raw until modelled.
    #[serde(default)]
    pub matched_transactions: Option<Vec<Value>>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Transaction {
    pub fn splits(&self) -> &[SubTransaction] {
        self.sub_transactions.as_deref().unwrap_or(&[])
    }

    pub fn is_split(&self) -> bool {
        self.category_id.as_deref() == Some(ids::SPLIT)
    }

    pub fn is_cleared(&self) -> bool {
        self.cleared.as_ref().is_some_and(Cleared::is_cleared)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubTransaction {
    #[serde(flatten)]
    pub header: SyncHeader,
    #[serde(default)]
    pub parent_transaction_id: Option<String>,
    #[serde(default)]
    pub amount: Money,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub memo: Option<String>,
    #[serde(default)]
    pub check_number: Option<Value>,
    #[serde(default)]
    pub target_account_id: Option<String>,
    #[serde(default)]
    pub transfer_transaction_id: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTransaction {
    #[serde(default)]
    pub frequency: Option<Frequency>,
    #[serde(default)]
    pub twice_a_month_start_day: Option<i64>,
    #[serde(flatten)]
    pub transaction: Transaction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountMapping {
    #[serde(flatten)]
    pub header: SyncHeader,
    #[serde(default)]
    pub fid: Option<String>,
    #[serde(default)]
    pub shortened_account_id: Option<String>,
    #[serde(default)]
    pub hash: Option<String>,
    #[serde(default)]
    pub salt: Option<String>,
    #[serde(rename = "targetYNABAccountId", default)]
    pub target_ynab_account_id: Option<String>,
    #[serde(default)]
    pub date_sequence: Option<String>,
    #[serde(default)]
    pub should_flip_payees_memos: Option<bool>,
    #[serde(default)]
    pub should_import_memos: Option<bool>,
    #[serde(default)]
    pub skip_import: Option<bool>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetMetaData {
    #[serde(flatten)]
    pub header: SyncHeader,
    #[serde(rename = "currencyISOSymbol", default)]
    pub currency_iso_symbol: Option<String>,
    #[serde(default)]
    pub currency_locale: Option<String>,
    #[serde(default)]
    pub date_locale: Option<String>,
    /// Personal or Business.
    #[serde(default)]
    pub budget_type: Option<String>,
    #[serde(default)]
    pub strict_budget: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMetaData {
    #[serde(default)]
    pub entity_type: Option<String>,
    #[serde(default)]
    pub current_knowledge: Option<VersionVector>,
    #[serde(default)]
    pub budget_data_version: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// The whole budget: the root object of `Budget.yfull`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    #[serde(default)]
    pub file_meta_data: Option<FileMetaData>,
    #[serde(default)]
    pub budget_meta_data: Option<BudgetMetaData>,
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub payees: Vec<Payee>,
    #[serde(default)]
    pub master_categories: Vec<MasterCategory>,
    #[serde(default)]
    pub monthly_budgets: Vec<MonthlyBudget>,
    #[serde(default)]
    pub transactions: Vec<Transaction>,
    #[serde(default)]
    pub scheduled_transactions: Vec<ScheduledTransaction>,
    #[serde(default)]
    pub account_mappings: Vec<AccountMapping>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Budget {
    /// Live (not deleted) accounts.
    pub fn live_accounts(&self) -> impl Iterator<Item = &Account> {
        self.accounts.iter().filter(|a| !a.header.is_tombstone)
    }

    /// Live transactions.
    pub fn live_transactions(&self) -> impl Iterator<Item = &Transaction> {
        self.transactions.iter().filter(|t| !t.header.is_tombstone)
    }

    /// Live master categories with their live sub-categories, sorted as shown in YNAB.
    pub fn live_categories(&self) -> Vec<(&MasterCategory, Vec<&Category>)> {
        let mut masters: Vec<_> = self
            .master_categories
            .iter()
            .filter(|m| !m.header.is_tombstone && m.header.entity_id != ids::HIDDEN_MASTER)
            .collect();
        masters.sort_by_key(|m| m.sortable_index.unwrap_or(0));
        masters
            .into_iter()
            .map(|m| {
                let mut subs: Vec<_> = m.subs().iter().filter(|c| !c.header.is_tombstone).collect();
                subs.sort_by_key(|c| c.sortable_index.unwrap_or(0));
                (m, subs)
            })
            .collect()
    }

    /// Live categories in a master category, in sort order.
    pub fn categories_in(&self, master_id: &str) -> Vec<&Category> {
        let mut out: Vec<_> = self
            .master_categories
            .iter()
            .filter(|m| m.header.entity_id == master_id)
            .flat_map(|m| m.subs().iter())
            .filter(|c| !c.header.is_tombstone)
            .collect();
        out.sort_by_key(|c| c.sortable_index.unwrap_or(0));
        out
    }

    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.header.entity_id == id)
    }

    pub fn payee(&self, id: &str) -> Option<&Payee> {
        self.payees.iter().find(|p| p.header.entity_id == id)
    }
}
