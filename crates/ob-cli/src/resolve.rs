//! Turning names typed on the command line into entity IDs.

use anyhow::{bail, Result};
use ob_model::{ids, Budget};

/// Matches an account by ID or name (case-insensitive), including closed accounts.
pub fn account(budget: &Budget, query: &str) -> Result<String> {
    let live: Vec<_> = budget.live_accounts().collect();
    if let Some(a) = live.iter().find(|a| a.header.entity_id == query) {
        return Ok(a.header.entity_id.clone());
    }
    let matches: Vec<_> = live
        .iter()
        .filter(|a| a.account_name.eq_ignore_ascii_case(query.trim()))
        .collect();
    match matches.as_slice() {
        [one] => Ok(one.header.entity_id.clone()),
        [] => bail!(
            "no account named {query:?}; accounts: {}",
            live.iter()
                .map(|a| a.account_name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        _ => bail!("several accounts are named {query:?}; use the account ID"),
    }
}

/// Matches a category by ID, `Master: Sub`, or a unique sub-category name (case-insensitive).
/// With `allow_income`, also accepts `income` / `income:this-month` and `income:next-month`.
pub fn category(budget: &Budget, query: &str, allow_income: bool) -> Result<String> {
    let q = query.trim();
    if allow_income {
        match q.to_ascii_lowercase().as_str() {
            "income" | "income:this-month" => return Ok(ids::IMMEDIATE_INCOME.into()),
            "income:next-month" => return Ok(ids::DEFERRED_INCOME.into()),
            _ => {}
        }
    }
    let all: Vec<(String, String, String)> = budget
        .live_categories()
        .into_iter()
        .flat_map(|(m, subs)| {
            subs.into_iter()
                .map(move |c| (c.header.entity_id.clone(), m.name.clone(), c.name.clone()))
        })
        .collect();
    if let Some((id, _, _)) = all.iter().find(|(id, _, _)| id == q) {
        return Ok(id.clone());
    }
    if let Some((master, sub)) = q.split_once(':') {
        if let Some((id, _, _)) = all.iter().find(|(_, m, s)| {
            m.eq_ignore_ascii_case(master.trim()) && s.eq_ignore_ascii_case(sub.trim())
        }) {
            return Ok(id.clone());
        }
    }
    let by_name: Vec<_> = all
        .iter()
        .filter(|(_, _, s)| s.eq_ignore_ascii_case(q))
        .collect();
    match by_name.as_slice() {
        [one] => Ok(one.0.clone()),
        [] => bail!("no category {query:?}; use \"Master: Category\", a category name or ID (`ob budget --all` lists them)"),
        many => bail!(
            "{query:?} matches several categories: {}",
            many.iter().map(|(_, m, s)| format!("{m}: {s}")).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// Matches a master category by ID or name (case-insensitive).
pub fn master_category(budget: &Budget, query: &str) -> Result<String> {
    let q = query.trim();
    let masters = budget.live_categories();
    if let Some((m, _)) = masters.iter().find(|(m, _)| m.header.entity_id == q) {
        return Ok(m.header.entity_id.clone());
    }
    match masters.iter().find(|(m, _)| m.name.eq_ignore_ascii_case(q)) {
        Some((m, _)) => Ok(m.header.entity_id.clone()),
        None => bail!(
            "no master category {query:?}; master categories: {}",
            masters
                .iter()
                .map(|(m, _)| m.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Matches a live payee by ID or name (case-insensitive), transfer payees excluded.
pub fn payee(budget: &Budget, query: &str) -> Result<String> {
    let live: Vec<_> = budget
        .payees
        .iter()
        .filter(|p| !p.header.is_tombstone && p.target_account_id.is_none())
        .collect();
    if let Some(p) = live.iter().find(|p| p.header.entity_id == query) {
        return Ok(p.header.entity_id.clone());
    }
    let matches: Vec<_> = live
        .iter()
        .filter(|p| {
            p.name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(query.trim()))
        })
        .collect();
    match matches.as_slice() {
        [one] => Ok(one.header.entity_id.clone()),
        [] => bail!("no payee named {query:?}"),
        _ => bail!("several payees are named {query:?}; use the payee ID"),
    }
}
