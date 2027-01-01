use std::collections::HashMap;

use ob_model::{Budget, Cleared, Money};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountBalance {
    pub account_id: String,
    pub name: String,
    pub on_budget: bool,
    pub hidden: bool,
    /// Cleared and reconciled transactions.
    pub cleared: Money,
    pub uncleared: Money,
    /// Cleared + uncleared.
    pub working: Money,
    /// The reconciled part of `cleared`.
    pub reconciled: Money,
}

/// Balances for every live account, in sidebar order.
pub fn account_balances(budget: &Budget) -> Vec<AccountBalance> {
    let mut accounts: Vec<_> = budget.live_accounts().collect();
    accounts.sort_by_key(|a| (!a.on_budget, a.sortable_index.unwrap_or(0)));
    let mut totals: HashMap<&str, (Money, Money, Money)> = HashMap::with_capacity(accounts.len());
    for transaction in budget.live_transactions() {
        let (cleared, uncleared, reconciled) =
            totals.entry(transaction.account_id.as_str()).or_default();
        if transaction.cleared == Some(Cleared::Reconciled) {
            *reconciled += transaction.amount;
        }
        if transaction.is_cleared() {
            *cleared += transaction.amount;
        } else {
            *uncleared += transaction.amount;
        }
    }

    accounts
        .into_iter()
        .map(|a| {
            let id = &a.header.entity_id;
            let (cleared, uncleared, reconciled) =
                totals.get(id.as_str()).copied().unwrap_or_default();
            AccountBalance {
                account_id: id.clone(),
                name: a.account_name.clone(),
                on_budget: a.on_budget,
                hidden: a.hidden,
                cleared,
                uncleared,
                working: cleared + uncleared,
                reconciled,
            }
        })
        .collect()
}
