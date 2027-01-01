//! Plain data for what the screens show.

use ob_model::{Date, Money, Month};

/// An account in the sidebar.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountRow {
    pub id: String,
    pub name: String,
    pub on_budget: bool,
    pub closed: bool,
    pub cleared: Money,
    pub uncleared: Money,
    pub working: Money,
    /// Transactions waiting for approval.
    pub unapproved: usize,
    pub note: Option<String>,
}

/// A payee as Payee Settings lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct PayeeSetting {
    pub id: String,
    pub name: String,
    /// A transfer payee ("Transfer : Savings"), named after its account and not editable.
    pub transfer: bool,
    /// "List and Autocomplete this payee".
    pub enabled: bool,
    /// "Automatically categorize this payee as" (its autofill category).
    pub category_id: Option<String>,
    /// Rename rules ("Is Climb") for imported transactions.
    pub rules: Vec<ob_format::PayeeRule>,
    pub transactions: usize,
}

/// The sidebar: open accounts on and off budget, closed ones, and totals.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sidebar {
    pub budget_accounts: Vec<AccountRow>,
    pub off_budget_accounts: Vec<AccountRow>,
    pub closed_accounts: Vec<AccountRow>,
    pub budget_total: Money,
    pub off_budget_total: Money,
    pub total: Money,
}

/// One category in a budget month.
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryRow {
    pub id: String,
    pub name: String,
    pub note: Option<String>,
    pub budgeted: Money,
    /// Outflows (and inflows) this month.
    pub activity: Money,
    pub balance: Money,
    /// The red arrow: overspending stays in the category instead of coming out of next month.
    pub arrow: bool,
}

/// A master category and its categories in a budget month.
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryGroup {
    pub id: String,
    pub name: String,
    pub note: Option<String>,
    pub budgeted: Money,
    pub activity: Money,
    pub balance: Money,
    pub rows: Vec<CategoryRow>,
}

/// One month of the budget screen.
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetMonth {
    pub month: Month,
    pub note: Option<String>,
    pub not_budgeted_last_month: Money,
    pub overspent_last_month: Money,
    /// Income for this month (dated this month, or last month for next month).
    pub income: Money,
    pub budgeted: Money,
    pub available: Money,
    pub activity: Money,
    pub balance: Money,
    pub groups: Vec<CategoryGroup>,
    /// Activity with no category (on-budget transactions not yet categorised).
    pub uncategorized: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearedState {
    Uncleared,
    Cleared,
    Reconciled,
}

/// A split line in the register.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitRow {
    pub id: String,
    pub is_transfer: bool,
    pub category_id: Option<String>,
    pub category: String,
    pub memo: String,
    pub amount: Money,
}

/// A transaction in the register.
#[derive(Debug, Clone, PartialEq)]
pub struct RegisterRow {
    pub id: String,
    pub account_id: String,
    pub account: String,
    pub date: Date,
    pub payee: String,
    pub category: String,
    pub memo: String,
    pub amount: Money,
    pub cleared: ClearedState,
    /// Entered from a schedule (or imported) and waiting for approval.
    pub unapproved: bool,
    pub is_transfer: bool,
    /// For a transfer, the account on the other side.
    pub transfer_account_id: Option<String>,
    pub transfer_partner_reconciled: bool,
    pub category_id: Option<String>,
    pub category_editable: bool,
    pub splits: Vec<SplitRow>,
    /// The account's (or, for all accounts, the total) working balance after this row.
    pub running_balance: Money,
    /// Red, Orange, Yellow, Green, Blue or Purple.
    pub flag: Option<String>,
    pub check_number: String,
    /// On budget with no category (YNAB 4 shows "This needs a category").
    pub needs_category: bool,
    /// Imported from a bank file (it has the bank's payee name or IDs).
    pub imported: bool,
    /// An imported transaction matched with one entered by hand: both sides, which YNAB 4 shows
    /// as "Bank:" and "Yours:" under it until it is approved.
    pub matched: Option<MatchedView>,
}

/// The two sides of a matched transaction.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchedView {
    pub bank: MatchedSide,
    pub yours: MatchedSide,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchedSide {
    pub date: Date,
    pub payee: String,
    pub category: String,
    pub memo: String,
}

/// A scheduled transaction.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledRow {
    pub id: String,
    pub account: String,
    pub next: Date,
    pub repeats: String,
    pub payee: String,
    pub category: String,
    pub category_id: Option<String>,
    pub memo: String,
    pub amount: Money,
    pub frequency: Option<ob_model::Frequency>,
    /// A scheduled transfer (edited in YNAB 4 as a transfer, not here yet).
    pub transfer: bool,
}

/// Something to pick in a category menu.
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryChoice {
    pub id: String,
    /// "Master: Category", or "Income for this month" / "Income for next month".
    pub label: String,
}

/// What YNAB 4 fills in when a known payee is picked: its last category, amount and memo.
#[derive(Debug, Clone, PartialEq)]
pub struct PayeeAutofill {
    pub category_id: Option<String>,
    pub amount: Money,
    pub memo: Option<String>,
}
