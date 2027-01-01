//! Budget maths for YNAB 4 budgets.
//!
//! Everything here is derived from transactions and the amounts budgeted per
//! category per month; nothing is read from YNAB's cached values.
//!
//! Rules (YNAB 4 behaviour, see the plan doc's "Budget engine rules"):
//! - Activity: transactions and split lines in live on-budget accounts, by category and month.
//! - Income: `__ImmediateIncome__` counts in its own month, `__DeferredIncome__` in the next.
//! - Category balance = carry-in + budgeted + activity. A negative balance carries in only
//!   when the category's overspending handling is `Confined`; otherwise it resets to zero
//!   and is taken from next month's Available.
//! - Available = last month's Available − last month's overspending + income − budgeted.

mod accounts;
mod monthly;
mod schedule;

pub use accounts::{account_balances, AccountBalance};
pub use monthly::{
    compute_months, latest_data_month, CategoryMonth, MonthSummary, QuickBudget, QuickBudgetPreset,
    UNCATEGORIZED,
};
pub use schedule::{due_dates, upcoming, Occurrence};
