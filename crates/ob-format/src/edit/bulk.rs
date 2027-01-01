//! Payee Settings (listing, autofill category, rename rules) and the register's Edit
//! Transactions menu (move to another account, match and unmatch, move to the scheduler).
//!
//! None of these has been replayed against a YNAB 4 diff yet. Each method follows what YNAB 4
//! shows on screen and writes entities the way the observed edits do; where the details are
//! inferred, the method says so.
use super::{new_guid, Editor, NewScheduled, NewScheduledTransfer, NewSplit, PayeeRef};
use crate::Error;
use ob_model::{ids, Date, Frequency, Money};
use serde_json::{json, Value};

/// YNAB 4's rename rule operators, in the order its menu lists them.
pub const RULE_OPERATORS: [&str; 4] = ["Contains", "Is", "StartsWith", "EndsWith"];

/// Whether a payee name from the bank matches a rename rule (case-insensitive).
pub fn rule_matches(operator: &str, operand: &str, name: &str) -> bool {
    let (o, n) = (operand.to_lowercase(), name.to_lowercase());
    if o.is_empty() {
        return false;
    }
    match operator {
        "Is" => n == o,
        "Contains" => n.contains(&o),
        "StartsWith" => n.starts_with(&o),
        "EndsWith" => n.ends_with(&o),
        _ => false,
    }
}

/// One of a payee's rename rules. `id` is `None` for a rule not saved yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayeeRule {
    pub id: Option<String>,
    /// One of [`RULE_OPERATORS`].
    pub operator: String,
    pub operand: String,
}

/// What moving transactions to another account did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MoveReport {
    pub moved: usize,
    /// Left where they were: reconciled, a split with a transfer line, a transfer whose other
    /// side is already in that account, or a transfer that would cross the budget's edge.
    pub skipped: usize,
}

fn amount_of(v: &Value) -> Money {
    serde_json::from_value(v.get("amount").cloned().unwrap_or(Value::Null)).unwrap_or(Money::ZERO)
}

fn is_imported(v: &Value) -> bool {
    v.get("importedPayee").is_some_and(Value::is_string)
        || v.get("FITID").is_some_and(Value::is_string)
        || v.get("YNABID").is_some_and(Value::is_string)
}

fn is_matched(v: &Value) -> bool {
    v.get("matchedTransactions")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
}

fn live_subs(v: &Value) -> Vec<Value> {
    v.get("subTransactions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|s| s.get("isTombstone").and_then(Value::as_bool) != Some(true))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

impl Editor {
    /// "List and Autocomplete this payee": a payee that is off is left out of the payee list
    /// offered while typing (YNAB 4 keeps its transactions as they are).
    pub fn set_payee_enabled(&mut self, id: &str, enabled: bool) -> Result<(), Error> {
        let mut p = self.editable_payee(id)?;
        if p.get("enabled").and_then(Value::as_bool).unwrap_or(true) == enabled {
            return Ok(());
        }
        p["enabled"] = json!(enabled);
        self.put(p)
    }

    /// "Automatically categorize this payee as": the payee's autofill category, which YNAB 4
    /// also updates to the last category used with it.
    pub fn set_payee_category(&mut self, id: &str, category: Option<&str>) -> Result<(), Error> {
        let mut p = self.editable_payee(id)?;
        if let Some(c) = category {
            if c == ids::SPLIT {
                return Err(Error::InvalidEdit("choose a single category".into()));
            }
            self.check_category_or_income(c)?;
        }
        let new = category.map_or(Value::Null, |c| json!(c));
        if p.get("autoFillCategoryId") == Some(&new) {
            return Ok(());
        }
        p["autoFillCategoryId"] = new;
        self.put(p)
    }

    /// A payee's live rename rules, saved and pending, in the order they were added.
    pub(super) fn live_rules(&self, payee: &str) -> Vec<Value> {
        let mut ids: Vec<String> = self
            .base
            .children(payee, "payeeStringCondition", "parentPayeeId")
            .iter()
            .filter_map(|r| r["entityId"].as_str().map(str::to_owned))
            .collect();
        for v in self.pending.values() {
            if v["entityType"] == "payeeStringCondition" && v["parentPayeeId"] == payee {
                if let Some(id) = v["entityId"].as_str() {
                    if !ids.iter().any(|i| i == id) {
                        ids.push(id.to_owned());
                    }
                }
            }
        }
        ids.iter()
            .filter_map(|id| self.entity(id))
            .filter(|r| r["parentPayeeId"] == payee && r["isTombstone"].as_bool() != Some(true))
            .collect()
    }

    /// Replaces a payee's rename rules with `rules`: rules with an ID are changed where they
    /// differ, rules without one are added, and saved rules left out are deleted. Rules with no
    /// text are ignored.
    pub fn set_payee_rules(&mut self, payee: &str, rules: &[PayeeRule]) -> Result<(), Error> {
        self.editable_payee(payee)?;
        for r in rules {
            if !RULE_OPERATORS.contains(&r.operator.as_str()) {
                return Err(Error::InvalidEdit(format!(
                    "unknown rename rule {:?}",
                    r.operator
                )));
            }
        }
        let wanted: Vec<&PayeeRule> = rules
            .iter()
            .filter(|r| !r.operand.trim().is_empty())
            .collect();
        for mut old in self.live_rules(payee) {
            let id = old["entityId"].as_str().unwrap_or_default().to_owned();
            match wanted.iter().find(|r| r.id.as_deref() == Some(id.as_str())) {
                Some(r) => {
                    let operand = r.operand.trim();
                    if old["operator"] != r.operator.as_str() || old["operand"] != operand {
                        old["operator"] = json!(r.operator);
                        old["operand"] = json!(operand);
                        self.put(old)?;
                    }
                }
                None => {
                    old["isTombstone"] = json!(true);
                    self.put(old)?;
                }
            }
        }
        for r in wanted.iter().filter(|r| r.id.is_none()) {
            self.put(json!({
                "entityType": "payeeStringCondition",
                "entityId": new_guid(),
                "parentPayeeId": payee,
                "operand": r.operand.trim(),
                "operator": r.operator
            }))?;
        }
        Ok(())
    }

    /// The other payees (not transfer payees) whose names `rules` match.
    fn payees_matching(
        &self,
        rules: &[(String, String)],
        except: &str,
    ) -> Result<Vec<String>, Error> {
        let budget = self.budget()?;
        Ok(budget
            .payees
            .iter()
            .filter(|p| !p.header.is_tombstone && p.target_account_id.is_none())
            .filter(|p| p.header.entity_id != except)
            .filter(|p| {
                let name = p.name.as_deref().unwrap_or("");
                rules.iter().any(|(op, text)| rule_matches(op, text, name))
            })
            .map(|p| p.header.entity_id.clone())
            .collect())
    }

    /// "Rename Existing Payees": the payees that this payee's rename rules match are combined
    /// into it, so their transactions take its name. Returns how many were combined.
    pub fn rename_existing_payees(&mut self, payee: &str) -> Result<usize, Error> {
        self.editable_payee(payee)?;
        let rules: Vec<(String, String)> = self
            .live_rules(payee)
            .iter()
            .map(|r| {
                (
                    r["operator"].as_str().unwrap_or_default().to_owned(),
                    r["operand"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        let matching = self.payees_matching(&rules, payee)?;
        if matching.is_empty() {
            return Ok(0);
        }
        let refs: Vec<&str> = matching.iter().map(String::as_str).collect();
        self.combine_payees(payee, &refs, None, false)?;
        Ok(matching.len())
    }

    /// "Rename like payees": payees named like `operand` (by `operator`), and the payee
    /// `from`, become the payee `name`. The payee already named `name` is kept if there is one,
    /// else `from` is renamed; either way it gets the rule, so later imports follow it.
    /// Returns the payee kept. Inferred from YNAB 4's menu: not yet compared with its diffs.
    pub fn rename_like_payees(
        &mut self,
        from: &str,
        operator: &str,
        operand: &str,
        name: &str,
    ) -> Result<String, Error> {
        let name = name.trim();
        let operand = operand.trim();
        if name.is_empty() {
            return Err(Error::InvalidEdit("payee name is empty".into()));
        }
        if !RULE_OPERATORS.contains(&operator) {
            return Err(Error::InvalidEdit(format!(
                "unknown rename rule {operator:?}"
            )));
        }
        self.editable_payee(from)?;
        let budget = self.budget()?;
        let existing = budget
            .payees
            .iter()
            .filter(|p| !p.header.is_tombstone)
            .find(|p| {
                p.name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
            .map(|p| (p.header.entity_id.clone(), p.target_account_id.is_some()));
        let keep = match existing {
            Some((_, true)) => {
                return Err(Error::InvalidEdit(
                    "a transfer payee is named after its account".into(),
                ))
            }
            Some((id, false)) => id,
            None => {
                let mut p = self.editable_payee(from)?;
                p["name"] = json!(name);
                self.put(p)?;
                from.to_owned()
            }
        };
        if !operand.is_empty() {
            let mut rules: Vec<PayeeRule> = self
                .live_rules(&keep)
                .iter()
                .map(|r| PayeeRule {
                    id: r["entityId"].as_str().map(str::to_owned),
                    operator: r["operator"].as_str().unwrap_or_default().to_owned(),
                    operand: r["operand"].as_str().unwrap_or_default().to_owned(),
                })
                .collect();
            if !rules
                .iter()
                .any(|r| r.operator == operator && r.operand.eq_ignore_ascii_case(operand))
            {
                rules.push(PayeeRule {
                    id: None,
                    operator: operator.to_owned(),
                    operand: operand.to_owned(),
                });
                self.set_payee_rules(&keep, &rules)?;
            }
        }
        let mut merged =
            self.payees_matching(&[(operator.to_owned(), operand.to_owned())], &keep)?;
        if from != keep && !merged.iter().any(|m| m == from) {
            merged.push(from.to_owned());
        }
        if !merged.is_empty() {
            let refs: Vec<&str> = merged.iter().map(String::as_str).collect();
            self.combine_payees(&keep, &refs, None, false)?;
        }
        Ok(keep)
    }

    /// "Move to account": transactions move to `account`. Their cleared state described the
    /// old account's statement, so cleared ones become uncleared, as when a transfer changes
    /// account. Moving off budget drops the category. Inferred: not yet compared with YNAB 4.
    pub fn move_transactions(
        &mut self,
        ids: &[String],
        account: &str,
    ) -> Result<MoveReport, Error> {
        let target = self.live_entity_of_type(account, "account")?;
        if target.get("hidden").and_then(Value::as_bool) == Some(true) {
            return Err(Error::InvalidEdit("That account is closed.".into()));
        }
        let on_budget = |v: &Value| v.get("onBudget").and_then(Value::as_bool).unwrap_or(false);
        let target_on = on_budget(&target);
        let name = target["accountName"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let mut report = MoveReport::default();
        for id in ids {
            let mut tx = self.transaction_aggregate(id)?;
            let here = tx["accountId"].as_str().unwrap_or_default().to_owned();
            if here == account {
                continue;
            }
            let subs = live_subs(&tx);
            if tx["cleared"] == "Reconciled"
                || subs.iter().any(|s| {
                    s.get("transferTransactionId").is_some_and(Value::is_string)
                        || s.get("targetAccountId").is_some_and(Value::is_string)
                })
            {
                report.skipped += 1;
                continue;
            }
            let here_on = on_budget(&self.live_entity_of_type(&here, "account")?);
            if tx["cleared"] == "Cleared" {
                tx["cleared"] = json!("Uncleared");
            }
            if let Some(other_id) = tx["transferTransactionId"].as_str().map(str::to_owned) {
                let mut other = self.transaction_aggregate(&other_id)?;
                if other["accountId"] == account || here_on != target_on {
                    report.skipped += 1;
                    continue;
                }
                let payee = self.ensure_transfer_payee(account, &name)?;
                tx["accountId"] = json!(account);
                other["targetAccountId"] = json!(account);
                other["payeeId"] = json!(payee);
                self.put(tx)?;
                self.put(other)?;
                report.moved += 1;
                continue;
            }
            if here_on && !target_on {
                if !subs.is_empty() {
                    report.skipped += 1;
                    continue;
                }
                tx["categoryId"] = Value::Null;
            }
            tx["accountId"] = json!(account);
            self.put(tx)?;
            report.moved += 1;
        }
        Ok(report)
    }

    /// "Match": an imported transaction and one entered by hand in the same account, for the
    /// same amount, become one matched transaction, as an import matches them (Test 50b): the
    /// hand-entered details with the bank's IDs, both originals kept, waiting for approval.
    pub fn match_transactions(&mut self, a: &str, b: &str) -> Result<String, Error> {
        let ta = self.transaction_aggregate(a)?;
        let tb = self.transaction_aggregate(b)?;
        let (bank, user) = match (is_imported(&ta), is_imported(&tb)) {
            (true, false) => (ta, tb),
            (false, true) => (tb, ta),
            _ => {
                return Err(Error::InvalidEdit(
                    "Choose one imported transaction and one entered by hand.".into(),
                ))
            }
        };
        if is_matched(&bank) || is_matched(&user) {
            return Err(Error::InvalidEdit(
                "One of these is already matched.".into(),
            ));
        }
        if bank["accountId"] != user["accountId"] {
            return Err(Error::InvalidEdit(
                "Only transactions in the same account can be matched.".into(),
            ));
        }
        if amount_of(&bank) != amount_of(&user) {
            return Err(Error::InvalidEdit(
                "Only transactions for the same amount can be matched.".into(),
            ));
        }
        if !live_subs(&bank).is_empty() {
            return Err(Error::InvalidEdit(
                "An imported split can't be matched.".into(),
            ));
        }
        if bank["cleared"] == "Reconciled" || bank["transferTransactionId"].is_string() {
            return Err(Error::InvalidEdit(
                "This imported transaction can't be matched.".into(),
            ));
        }
        let id = bank["entityId"].as_str().unwrap_or_default().to_owned();
        let user_id = user["entityId"].as_str().unwrap_or_default().to_owned();
        let field = |v: &Value, k: &str| v.get(k).cloned().unwrap_or(Value::Null);
        let user_subs = live_subs(&user);
        let copy_subs = |parent: &str| -> Value {
            if user_subs.is_empty() {
                return Value::Null;
            }
            Value::Array(
                user_subs
                    .iter()
                    .map(|s| {
                        let mut c = s.clone();
                        c["entityId"] = json!(new_guid());
                        c["parentTransactionId"] = json!(parent);
                        c
                    })
                    .collect(),
            )
        };
        const FIELDS: [&str; 17] = [
            "accountId",
            "date",
            "amount",
            "payeeId",
            "categoryId",
            "memo",
            "checkNumber",
            "cleared",
            "accepted",
            "flag",
            "source",
            "FITID",
            "YNABID",
            "importedPayee",
            "targetAccountId",
            "transferTransactionId",
            "dateEnteredFromSchedule",
        ];
        let side = |v: &Value, mt_id: String, subs: Value| {
            let mut mt = json!({
                "entityType": "matchedTransaction",
                "entityId": mt_id,
                "parentTransactionIdIfMatched": id,
                "subTransactions": subs,
                "isTombstone": false
            });
            for k in FIELDS {
                mt[k] = field(v, k);
            }
            mt
        };
        let user_mt_id = format!("MT/{id}/MatchedTransaction/{user_id}");
        let bank_mt = side(
            &bank,
            format!("MT/{id}/MatchedTransaction/{id}"),
            Value::Null,
        );
        let user_mt = side(&user, user_mt_id.clone(), copy_subs(&user_mt_id));
        let reconciled = user["cleared"] == "Reconciled";
        let mut merged = json!({
            "entityType": "transaction",
            "entityId": id,
            "accountId": field(&user, "accountId"),
            "date": field(&user, "date"),
            "amount": field(&user, "amount"),
            "payeeId": field(&user, "payeeId"),
            "categoryId": field(&user, "categoryId"),
            "memo": field(&user, "memo"),
            "checkNumber": field(&user, "checkNumber"),
            "flag": field(&user, "flag"),
            "targetAccountId": field(&user, "targetAccountId"),
            "transferTransactionId": field(&user, "transferTransactionId"),
            "cleared": if reconciled { "Reconciled" } else { "Cleared" },
            "accepted": reconciled,
            "source": "Imported",
            "FITID": field(&bank, "FITID"),
            "YNABID": field(&bank, "YNABID"),
            "importedPayee": field(&bank, "importedPayee"),
            "dateEnteredFromSchedule": null,
            "parentTransactionIdIfMatched": null,
            "subTransactions": copy_subs(&id),
            "matchedTransactions": [bank_mt, user_mt]
        });
        self.stamp_matched(&mut merged);
        let mut gone = user.clone();
        gone["isTombstone"] = json!(true);
        if gone.get("subTransactions").is_some_and(Value::is_array) {
            gone["subTransactions"] = json!([]);
        }
        self.put(gone)?;
        self.put(merged)?;
        Ok(id)
    }

    /// "Unmatch": a matched transaction comes apart again. The hand-entered original comes
    /// back as it was, and the matched transaction becomes the bank's copy alone, waiting for
    /// approval. Inferred: not yet compared with YNAB 4.
    pub fn unmatch_transaction(&mut self, id: &str) -> Result<String, Error> {
        let tx = self.transaction_aggregate(id)?;
        let mts = tx
            .get("matchedTransactions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let own = format!("/MatchedTransaction/{id}");
        let bank = mts
            .iter()
            .find(|m| m["entityId"].as_str().is_some_and(|e| e.ends_with(&own)));
        let user = mts
            .iter()
            .find(|m| m["entityId"].as_str().is_some_and(|e| !e.ends_with(&own)));
        let (Some(bank), Some(user)) = (bank, user) else {
            return Err(Error::InvalidEdit("This transaction isn't matched.".into()));
        };
        if tx["cleared"] == "Reconciled" {
            return Err(Error::InvalidEdit(
                "A reconciled transaction can't be unmatched.".into(),
            ));
        }
        let user_id = user["entityId"]
            .as_str()
            .and_then(|e| e.rsplit_once("/MatchedTransaction/"))
            .map(|(_, u)| u.to_owned())
            .unwrap_or_default();
        let mut alone = tx.clone();
        for (k, v) in bank.as_object().into_iter().flatten() {
            if matches!(
                k.as_str(),
                "entityType"
                    | "entityId"
                    | "entityVersion"
                    | "parentTransactionIdIfMatched"
                    | "subTransactions"
                    | "isTombstone"
                    | "madeWithKnowledge"
                    | "isResolvedConflict"
            ) {
                continue;
            }
            alone[k.as_str()] = v.clone();
        }
        alone["accepted"] = json!(false);
        alone["matchedTransactions"] = Value::Null;
        alone["parentTransactionIdIfMatched"] = Value::Null;
        alone["targetAccountId"] = Value::Null;
        alone["transferTransactionId"] = Value::Null;
        if let Some(Value::Array(subs)) = alone.get_mut("subTransactions") {
            for s in subs.iter_mut() {
                s["isTombstone"] = json!(true);
            }
        }
        self.put(alone)?;
        if !user_id.is_empty()
            && self
                .entity(&user_id)
                .is_some_and(|u| u["isTombstone"].as_bool() == Some(true))
        {
            self.restore_transaction(&user_id)?;
        }
        Ok(user_id)
    }

    /// "Move to scheduler": a transaction dated in the future becomes a scheduled transaction
    /// due on that date, once (both sides of a transfer become a scheduled transfer). Inferred:
    /// not yet compared with YNAB 4.
    pub fn move_to_scheduler(&mut self, id: &str) -> Result<String, Error> {
        let tx = self.transaction_aggregate(id)?;
        let date: Date = tx["date"]
            .as_str()
            .and_then(|d| d.parse().ok())
            .ok_or_else(|| Error::InvalidEdit("the transaction has no date".into()))?;
        let amount = amount_of(&tx);
        let account = tx["accountId"].as_str().unwrap_or_default().to_owned();
        let memo = tx["memo"]
            .as_str()
            .map(str::to_owned)
            .filter(|m| !m.is_empty());
        let category = tx["categoryId"]
            .as_str()
            .filter(|c| *c != ids::SPLIT)
            .map(str::to_owned);
        let subs = live_subs(&tx);
        if subs.iter().any(|s| {
            s.get("transferTransactionId").is_some_and(Value::is_string)
                || s.get("targetAccountId").is_some_and(Value::is_string)
        }) {
            return Err(Error::InvalidEdit(
                "A split with a transfer can't be scheduled.".into(),
            ));
        }
        let scheduled = if let Some(other_id) = tx["transferTransactionId"].as_str() {
            let other = self.transaction_aggregate(other_id)?;
            let there = other["accountId"].as_str().unwrap_or_default().to_owned();
            let category = category.or_else(|| {
                other["categoryId"]
                    .as_str()
                    .filter(|c| *c != ids::SPLIT)
                    .map(str::to_owned)
            });
            let (from, to) = if amount.is_negative() {
                (account, there)
            } else {
                (there, account)
            };
            self.add_scheduled_transfer(NewScheduledTransfer {
                from_account_id: from,
                to_account_id: to,
                date,
                amount: if amount.is_negative() {
                    -amount
                } else {
                    amount
                },
                category_id: category,
                memo,
                frequency: Frequency::Once,
            })?
        } else {
            let splits = subs
                .iter()
                .map(|s| NewSplit {
                    amount: amount_of(s),
                    category_id: s["categoryId"].as_str().map(str::to_owned),
                    memo: s["memo"]
                        .as_str()
                        .map(str::to_owned)
                        .filter(|m| !m.is_empty()),
                })
                .collect::<Vec<_>>();
            self.add_scheduled(NewScheduled {
                account_id: account,
                date,
                amount,
                payee: match tx["payeeId"].as_str() {
                    Some(p) => PayeeRef::Id(p.to_owned()),
                    None => PayeeRef::None,
                },
                category_id: if splits.is_empty() { category } else { None },
                memo,
                frequency: Frequency::Once,
                splits,
            })?
        };
        self.delete_transaction(id)?;
        Ok(scheduled)
    }
}
