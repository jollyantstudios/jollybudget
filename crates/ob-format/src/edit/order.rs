//! Reordering categories, master categories and accounts, and pointing a transfer at another
//! account. All of them only change entities YNAB 4 already writes (`sortableIndex`,
//! `masterCategoryId`, a transfer's `accountId`, `targetAccountId` and `payeeId`).
use super::Editor;
use crate::Error;
use serde_json::{json, Value};

/// A group the user can't reorder or move categories into: Hidden Categories and Pre-YNAB Debt.
fn fixed_group(master: &str) -> bool {
    master.starts_with("MasterCategory/__")
}

impl Editor {
    /// Moves a category to the end of another master category, as dragging it there in YNAB 4
    /// does. Hidden Categories and Pre-YNAB Debt can't be moved into or out of.
    pub fn move_category_to_group(&mut self, id: &str, master: &str) -> Result<(), Error> {
        let mut category = self.live_entity_of_type(id, "category")?;
        let from = category["masterCategoryId"].as_str().unwrap_or_default();
        if fixed_group(from) || fixed_group(master) {
            return Err(Error::InvalidEdit(
                "Categories can't be moved into or out of this group.".into(),
            ));
        }
        if from == master {
            return Ok(());
        }
        self.live_entity_of_type(master, "masterCategory")?;
        let budget = self.budget()?;
        let name = category["name"].as_str().unwrap_or_default().to_owned();
        let rows = budget.categories_in(master);
        if rows.iter().any(|row| row.name.eq_ignore_ascii_case(&name)) {
            return Err(Error::InvalidEdit(
                "That group already has a category with this name.".into(),
            ));
        }
        let index = Self::append_index(rows.iter().filter_map(|c| c.sortable_index));
        category["masterCategoryId"] = json!(master);
        category["sortableIndex"] = json!(index);
        self.put(category)
    }

    /// Exchanges two adjacent master categories.
    pub fn swap_master_categories(&mut self, id: &str, neighbor: &str) -> Result<(), Error> {
        if fixed_group(id) || fixed_group(neighbor) {
            return Err(Error::InvalidEdit("This group cannot be reordered.".into()));
        }
        let budget = self.budget()?;
        let rows: Vec<(String, i64)> = budget
            .live_categories()
            .into_iter()
            .map(|(m, _)| m)
            .filter(|m| !fixed_group(&m.header.entity_id))
            .map(|m| (m.header.entity_id.clone(), m.sortable_index.unwrap_or(0)))
            .collect();
        self.swap_in("masterCategory", rows, id, neighbor)
    }

    /// Exchanges two adjacent accounts in the same sidebar section (on or off budget, open or
    /// closed), as dragging one past the other in YNAB 4 does.
    pub fn swap_accounts(&mut self, id: &str, neighbor: &str) -> Result<(), Error> {
        let budget = self.budget()?;
        let section = |account: &ob_model::Account| (account.on_budget, account.hidden);
        let mine = budget
            .account(id)
            .filter(|a| !a.header.is_tombstone)
            .ok_or_else(|| Error::EntityNotFound(id.to_owned()))?;
        let mut rows: Vec<_> = budget
            .live_accounts()
            .filter(|a| section(a) == section(mine))
            .collect();
        rows.sort_by_key(|a| a.sortable_index.unwrap_or(0));
        let rows = rows
            .into_iter()
            .map(|a| (a.header.entity_id.clone(), a.sortable_index.unwrap_or(0)))
            .collect();
        self.swap_in("account", rows, id, neighbor)
    }

    /// Swaps two adjacent rows of `ty` and rewrites the `sortableIndex` of those that moved.
    /// Ties are resolved once, so the order survives a reload whatever the snapshot's order.
    fn swap_in(
        &mut self,
        ty: &str,
        mut rows: Vec<(String, i64)>,
        id: &str,
        neighbor: &str,
    ) -> Result<(), Error> {
        let position = |rows: &[(String, i64)], wanted: &str| {
            rows.iter()
                .position(|(row, _)| row == wanted)
                .ok_or_else(|| Error::InvalidEdit("Both must be in the same list.".into()))
        };
        let (from, to) = (position(&rows, id)?, position(&rows, neighbor)?);
        if from.abs_diff(to) != 1 {
            return Err(Error::InvalidEdit(
                "They must be next to each other.".into(),
            ));
        }
        let indexes: Vec<i64> = rows.iter().map(|(_, index)| *index).collect();
        let unique = indexes.windows(2).all(|pair| pair[0] < pair[1]);
        rows.swap(from, to);
        for (position, (row, current)) in rows.into_iter().enumerate() {
            let index = if unique {
                indexes[position]
            } else {
                position as i64
            };
            if current != index {
                let mut value = self.live_entity_of_type(&row, ty)?;
                value["sortableIndex"] = json!(index);
                self.put(value)?;
            }
        }
        Ok(())
    }

    /// Points a transfer at another account: the other side moves to `account`, and this side's
    /// payee becomes that account's transfer payee. The new account must be on or off budget
    /// like the old one, so the categories both sides carry stay valid.
    pub fn change_transfer_account(&mut self, id: &str, account: &str) -> Result<(), Error> {
        let mut tx = self.transaction_aggregate(id)?;
        let other_id = tx
            .get("transferTransactionId")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::InvalidEdit("This is not a transfer.".into()))?
            .to_owned();
        let mut other = self.transaction_aggregate(&other_id)?;
        if tx["entityType"] != "transaction" || other["entityType"] != "transaction" {
            return Err(Error::InvalidEdit(
                "A transfer in a split can't be moved; edit the split instead.".into(),
            ));
        }
        let here = tx["accountId"].as_str().unwrap_or_default().to_owned();
        let old = tx["targetAccountId"]
            .as_str()
            .or_else(|| other["accountId"].as_str())
            .unwrap_or_default()
            .to_owned();
        if account == old {
            return Ok(());
        }
        if account == here {
            return Err(Error::InvalidEdit(
                "A transfer can't go to the account it comes from.".into(),
            ));
        }
        let target = self.live_entity_of_type(account, "account")?;
        if target.get("hidden").and_then(Value::as_bool) == Some(true) {
            return Err(Error::InvalidEdit("That account is closed.".into()));
        }
        let on_budget = |value: &Value| value.get("onBudget").and_then(Value::as_bool);
        let previous = self.live_entity_of_type(&old, "account")?;
        if on_budget(&target) != on_budget(&previous) {
            return Err(Error::InvalidEdit(
                "A transfer can only move to another account that is also on budget (or also off budget). Delete it and enter a new transfer instead.".into(),
            ));
        }
        if other["cleared"] == "Reconciled" {
            return Err(Error::InvalidEdit(
                "The other side of this transfer is reconciled.".into(),
            ));
        }
        let name = target["accountName"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let payee = self.ensure_transfer_payee(account, &name)?;
        tx["targetAccountId"] = json!(account);
        tx["payeeId"] = json!(payee);
        other["accountId"] = json!(account);
        // Its cleared state described the old account's statement.
        if other["cleared"] == "Cleared" {
            other["cleared"] = json!("Uncleared");
        }
        self.put(tx)?;
        self.put(other)?;
        Ok(())
    }
}
