//! Account, payee and undo edits, written as YNAB 4 v4.3.855 wrote them in Test 52.
use super::{new_guid, Editor};
use crate::Error;
use ob_model::ids;
use serde_json::{json, Value};

/// What an account edit changes. `None` leaves a field as it is.
#[derive(Debug, Clone, Default)]
pub struct AccountChange {
    pub name: Option<String>,
    /// `Some(None)` removes the note.
    pub note: Option<Option<String>>,
}

impl Editor {
    /// Renames an account and/or sets its note. A rename also renames the account's transfer
    /// payee (`Transfer : <name>`) in the same diff, as YNAB 4 does.
    pub fn edit_account(&mut self, id: &str, change: AccountChange) -> Result<(), Error> {
        let mut account = self.live_entity_of_type(id, "account")?;
        let mut changed = false;
        let mut renamed = None;
        if let Some(name) = change.name.as_deref().map(str::trim) {
            if name.is_empty() {
                return Err(Error::InvalidEdit("account name is empty".into()));
            }
            if account["accountName"].as_str() != Some(name) {
                let budget = self.budget()?;
                if budget
                    .live_accounts()
                    .any(|a| a.header.entity_id != id && a.account_name.eq_ignore_ascii_case(name))
                {
                    return Err(Error::InvalidEdit(format!(
                        "there is already an account named {name:?}"
                    )));
                }
                account["accountName"] = json!(name);
                renamed = Some(name.to_owned());
                changed = true;
            }
        }
        if let Some(note) = change.note {
            let note = note.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
            if account["note"].as_str() != note.as_deref() {
                account["note"] = json!(note);
                changed = true;
            }
        }
        if !changed {
            return Ok(());
        }
        self.put(account)?;
        if let Some(name) = renamed {
            let payee_id = ids::transfer_payee(id);
            if let Some(mut payee) = self.entity(&payee_id) {
                payee["name"] = json!(format!("Transfer : {name}"));
                self.put(payee)?;
            }
        }
        Ok(())
    }

    /// Renames a payee. As in YNAB 4's Payee Settings, the old name becomes a rename rule
    /// (`Is <old name>`) so that imported transactions with the old name still find the payee.
    pub fn rename_payee(&mut self, id: &str, name: &str) -> Result<(), Error> {
        let mut payee = self.editable_payee(id)?;
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidEdit("payee name is empty".into()));
        }
        let old = payee["name"].as_str().unwrap_or_default().to_owned();
        if old == name {
            return Ok(());
        }
        self.refuse_duplicate_payee(name, &[id])?;
        payee["name"] = json!(name);
        self.put(payee)?;
        self.add_rename_rule(id, &old)
    }

    /// Merges payees into `keep`, optionally renaming it, as YNAB 4's Payee Settings does: each
    /// merged payee is deleted, its transactions move to `keep`, and its name becomes one of
    /// `keep`'s rename rules (as does `keep`'s old name when it is renamed).
    pub fn merge_payees(
        &mut self,
        keep: &str,
        merged: &[&str],
        name: Option<&str>,
    ) -> Result<(), Error> {
        self.combine_payees(keep, merged, name, true)
    }

    /// [`Editor::merge_payees`], adding each merged payee's name as a rename rule only when
    /// `name_rules` is set (rules that already match them need no copy).
    pub(super) fn combine_payees(
        &mut self,
        keep: &str,
        merged: &[&str],
        name: Option<&str>,
        name_rules: bool,
    ) -> Result<(), Error> {
        let mut kept = self.editable_payee(keep)?;
        if merged.is_empty() || merged.contains(&keep) {
            return Err(Error::InvalidEdit(
                "choose payees to merge other than the one kept".into(),
            ));
        }
        let mut gone = Vec::new();
        for id in merged {
            gone.push(self.editable_payee(id)?);
        }
        let old = kept["name"].as_str().unwrap_or_default().to_owned();
        let name = name.map(str::trim).filter(|n| !n.is_empty() && *n != old);
        if let Some(name) = name {
            let mut skip = vec![keep];
            skip.extend_from_slice(merged);
            self.refuse_duplicate_payee(name, &skip)?;
        }
        for mut payee in gone.clone() {
            payee["isTombstone"] = json!(true);
            self.put(payee)?;
        }
        if let Some(name) = name {
            kept["name"] = json!(name);
            self.put(kept)?;
            self.add_rename_rule(keep, &old)?;
        }
        for payee in &gone {
            let id = payee["entityId"].as_str().unwrap_or_default().to_owned();
            if name_rules {
                self.add_rename_rule(keep, payee["name"].as_str().unwrap_or_default())?;
            }
            // Not seen in YNAB 4 yet (Test 52's merged payee had none): the merged payee's own
            // rename rules move with it rather than being lost.
            for mut rule in self
                .base
                .children(&id, "payeeStringCondition", "parentPayeeId")
            {
                if rule["isTombstone"].as_bool() == Some(true) {
                    continue;
                }
                rule["parentPayeeId"] = json!(keep);
                self.put(rule)?;
            }
        }
        // Transactions (and, not yet seen in YNAB 4, schedules) of the merged payees move to the
        // kept payee, whatever their cleared state.
        let budget = self.budget()?;
        let moved: Vec<(String, &'static str)> = budget
            .live_transactions()
            .filter(|t| t.payee_id.as_deref().is_some_and(|p| merged.contains(&p)))
            .map(|t| (t.header.entity_id.clone(), "transaction"))
            .chain(
                budget
                    .scheduled_transactions
                    .iter()
                    .map(|s| &s.transaction)
                    .filter(|t| !t.header.is_tombstone)
                    .filter(|t| t.payee_id.as_deref().is_some_and(|p| merged.contains(&p)))
                    .map(|t| (t.header.entity_id.clone(), "scheduledTransaction")),
            )
            .collect();
        for (id, ty) in moved {
            let mut tx = self.aggregate_of_type(&id, ty)?;
            tx["payeeId"] = json!(keep);
            self.put(tx)?;
        }
        Ok(())
    }

    /// Brings back a deleted transaction (both sides of a transfer), as YNAB 4's Undo does
    /// after a delete: the same entities, no longer tombstones.
    pub fn restore_transaction(&mut self, id: &str) -> Result<(), Error> {
        let tx = self
            .entity(id)
            .ok_or_else(|| Error::EntityNotFound(id.to_owned()))?;
        if tx["entityType"] != "transaction" {
            return Err(Error::InvalidEdit(format!("{id} is not a transaction")));
        }
        if tx["isTombstone"].as_bool() != Some(true) {
            return Err(Error::InvalidEdit("the transaction is not deleted".into()));
        }
        let other = tx["transferTransactionId"].as_str().map(str::to_owned);
        for id in std::iter::once(id.to_owned()).chain(other) {
            let Some(mut t) = self.entity(&id) else {
                continue;
            };
            if t["isTombstone"].as_bool() != Some(true) {
                continue;
            }
            let subs = match self.pending.get(&id).and_then(|v| v.get("subTransactions")) {
                Some(Value::Array(a)) => a.clone(),
                _ => self
                    .base
                    .children(&id, "subTransaction", "parentTransactionId"),
            };
            if !subs.is_empty() {
                t["subTransactions"] = Value::Array(subs);
            }
            t["isTombstone"] = json!(false);
            self.put(t)?;
        }
        Ok(())
    }

    /// A live payee that Payee Settings can change: not a transfer payee.
    pub(super) fn editable_payee(&self, id: &str) -> Result<Value, Error> {
        let payee = self.live_entity_of_type(id, "payee")?;
        if payee["targetAccountId"].is_string() || id.starts_with("Payee/Transfer:") {
            return Err(Error::InvalidEdit(
                "a transfer payee is named after its account".into(),
            ));
        }
        Ok(payee)
    }

    fn refuse_duplicate_payee(&self, name: &str, except: &[&str]) -> Result<(), Error> {
        let budget = self.budget()?;
        if budget.payees.iter().any(|p| {
            !p.header.is_tombstone
                && !except.contains(&p.header.entity_id.as_str())
                && p.name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
        }) {
            return Err(Error::InvalidEdit(format!(
                "there is already a payee named {name:?}"
            )));
        }
        Ok(())
    }

    /// Adds "Is <operand>" to a payee's rename rules unless it already has that rule.
    fn add_rename_rule(&mut self, payee: &str, operand: &str) -> Result<(), Error> {
        if operand.is_empty() {
            return Ok(());
        }
        let mut rules = self
            .base
            .children(payee, "payeeStringCondition", "parentPayeeId");
        rules.extend(
            self.pending
                .values()
                .filter(|v| {
                    v["entityType"] == "payeeStringCondition" && v["parentPayeeId"] == payee
                })
                .cloned(),
        );
        let exists = rules.iter().any(|r| {
            r["isTombstone"].as_bool() != Some(true)
                && r["operator"] == "Is"
                && r["operand"]
                    .as_str()
                    .is_some_and(|o| o.eq_ignore_ascii_case(operand))
        });
        if exists {
            return Ok(());
        }
        self.put(json!({
            "entityType": "payeeStringCondition",
            "entityId": new_guid(),
            "parentPayeeId": payee,
            "operand": operand,
            "operator": "Is"
        }))
    }
}
