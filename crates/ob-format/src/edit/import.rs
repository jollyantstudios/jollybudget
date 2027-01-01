//! Importing bank files, as YNAB 4 does it (Test 49).
//!
//! - Each imported transaction gets the ID `Transaction/YNAB:<amount>:<date>:<n>` and the same
//!   `YNABID` without the prefix (`n` counts equal amount-and-date pairs in the file), keeps the
//!   bank's `FITID`, its payee name as `importedPayee`, `source: "Imported"`, and is cleared and
//!   waiting for approval.
//! - Transactions already imported (same `FITID`, or same `YNABID`) are ignored, and so are
//!   those dated before the account's first transaction, unless asked for.
//! - The payee is the one whose import rename rules match, else the one with that name, else a
//!   new payee; its autofill category is used.
//! - A transaction matching one entered by hand (same amount, up to 10 days apart either way, the
//!   nearest first: Test 50b) replaces it with a
//!   merged transaction carrying the hand-entered details and the bank's IDs, keeping both
//!   originals in `matchedTransactions`; the hand-entered one is deleted.
//! - OFX imports remember the bank account in an `accountMapping` (FID, last four digits, and
//!   a salted SHA-256 of the account number), so the next import finds the account itself.

use super::*;
use base64::Engine as _;
use ob_import::{ImportAccount, ImportTransaction};
use sha2::{Digest, Sha256};

/// How to import one account's transactions.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportOptions {
    /// The budget account to import into.
    pub account_id: String,
    /// Import memos (YNAB 4's "Import memos", on by default).
    pub import_memos: bool,
    /// Swap payees and memos (for banks that put the payee in the memo).
    pub swap_payee_memo: bool,
    /// Also import transactions dated before the account's first transaction.
    pub include_before_start: bool,
    /// Remember the bank account (OFX), as YNAB 4 does.
    pub remember_account: bool,
}

impl ImportOptions {
    pub fn into_account(account_id: impl Into<String>) -> Self {
        ImportOptions {
            account_id: account_id.into(),
            import_memos: true,
            swap_payee_memo: false,
            include_before_start: false,
            remember_account: true,
        }
    }
}

/// What an import did, as YNAB 4 reports it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportReport {
    /// New transactions.
    pub imported: Vec<String>,
    /// Transactions matched with one entered by hand: (merged ID, hand-entered ID).
    pub matched: Vec<(String, String)>,
    /// Already imported before, so ignored.
    pub already_imported: usize,
    /// Dated before the account's first transaction, so left out (YNAB 4 doesn't report these).
    pub before_start: usize,
}

impl ImportReport {
    /// The summary YNAB 4 shows.
    pub fn summary(&self) -> String {
        let plural = |n: usize, one: &str, many: &str| {
            if n == 1 {
                one.to_string()
            } else {
                many.replace("{}", &n.to_string())
            }
        };
        let mut lines = vec![plural(
            self.imported.len() + self.matched.len(),
            "1 transaction has been imported.",
            "{} transactions have been imported.",
        )];
        if !self.matched.is_empty() {
            lines.push(plural(
                self.matched.len(),
                "1 new transaction was matched with an existing transaction.",
                "{} new transactions were matched with existing transactions.",
            ));
        }
        if self.already_imported > 0 {
            lines.push(plural(
                self.already_imported,
                "1 transaction had already been imported and was ignored.",
                "{} transactions had already been imported and were ignored.",
            ));
        }
        // YNAB 4 says nothing about transactions dated before the account's start (Test 49b).
        lines.join("\n")
    }
}

/// "1,000.00", "-60.00": the amount as YNAB 4 writes it in a YNABID.
fn ynab_amount(m: Money) -> String {
    let milli = m.milli();
    let cents = (milli.abs() + 5) / 10;
    let (whole, frac) = (cents / 100, cents % 100);
    let digits = whole.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{}{grouped}.{frac:02}", if milli < 0 { "-" } else { "" })
}

/// `base64(sha256(account number + salt))`, as in YNAB 4's account mappings.
pub fn account_hash(account_number: &str, salt: &str) -> String {
    let digest = Sha256::digest(format!("{account_number}{salt}").as_bytes());
    base64::engine::general_purpose::STANDARD.encode(digest)
}

fn new_salt() -> String {
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

use super::bulk::rule_matches;

impl Editor {
    /// The budget account an OFX bank account was imported into before, if any.
    pub fn mapped_account(&self, account: &ImportAccount) -> Option<String> {
        let number = account.account_id.as_deref()?;
        let budget = self.budget().ok()?;
        budget
            .account_mappings
            .iter()
            .filter(|m| !m.header.is_tombstone)
            .filter(|m| m.fid.as_deref() == account.fid.as_deref() || account.fid.is_none())
            .find(|m| match (&m.salt, &m.hash) {
                (Some(salt), Some(hash)) => &account_hash(number, salt) == hash,
                _ => false,
            })
            .and_then(|m| m.target_ynab_account_id.clone())
            .filter(|id| budget.account(id).is_some_and(|a| !a.header.is_tombstone))
    }

    fn category_by_name(&self, name: &str) -> Option<String> {
        let budget = self.budget().ok()?;
        let wanted = name.trim();
        if wanted.starts_with('[') {
            return None; // a QIF transfer: [Account]
        }
        let (master, sub) = match wanted.split_once(':') {
            Some((m, s)) => (Some(m.trim()), s.trim()),
            None => (None, wanted),
        };
        let mut found = budget.live_categories().into_iter().flat_map(|(m, subs)| {
            subs.into_iter()
                .filter(move |c| {
                    c.name.eq_ignore_ascii_case(sub)
                        && master.is_none_or(|x| m.name.eq_ignore_ascii_case(x))
                })
                .map(|c| c.header.entity_id.clone())
        });
        let first = found.next();
        // A bare name must be unique.
        if master.is_none() && found.next().is_some() {
            return None;
        }
        first
    }

    /// The payee for a name from the bank: by import rename rule, else by name, else new.
    fn import_payee(&mut self, raw: &str) -> Result<String, Error> {
        let budget = self.budget()?;
        let live = || {
            budget
                .payees
                .iter()
                .filter(|p| !p.header.is_tombstone && p.target_account_id.is_none())
        };
        let by_rule = live().find(|p| {
            p.rename_conditions.iter().flatten().any(|c| {
                !c.header.is_tombstone
                    && rule_matches(
                        c.operator.as_deref().unwrap_or(""),
                        c.operand.as_deref().unwrap_or(""),
                        raw,
                    )
            })
        });
        if let Some(p) = by_rule.or_else(|| {
            live().find(|p| {
                p.name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(raw.trim()))
            })
        }) {
            return Ok(p.header.entity_id.clone());
        }
        let id = new_guid();
        self.put(json!({
            "entityType": "payee",
            "entityId": id,
            "name": raw.trim(),
            "enabled": true,
            "autoFillCategoryId": null,
            "autoFillMemo": null,
            "autoFillAmount": 0,
            "targetAccountId": null
        }))?;
        Ok(id)
    }

    /// Gives nested matched transactions (and their split lines) versions, as `put` does for
    /// split lines.
    pub(super) fn stamp_matched(&mut self, tx: &mut Value) {
        if let Some(Value::Array(mts)) = tx.get_mut("matchedTransactions") {
            for mt in mts.iter_mut() {
                if let Some(Value::Array(subs)) = mt.get_mut("subTransactions") {
                    for sub in subs.iter_mut() {
                        if let Some(o) = sub.as_object_mut() {
                            fill_ynab_keys(o, "subTransaction");
                            self.stamp(o);
                        }
                    }
                }
                if let Some(o) = mt.as_object_mut() {
                    self.stamp(o);
                }
            }
        }
    }

    /// Imports one account's transactions from a bank file (dates must be known: choose a
    /// format first for QIF and CSV).
    pub fn import_transactions(
        &mut self,
        file: &ImportAccount,
        opts: &ImportOptions,
    ) -> Result<ImportReport, Error> {
        let account = self.live_entity_of_type(&opts.account_id, "account")?;
        let account_id = opts.account_id.clone();
        let budget = self.budget()?;
        let in_account: Vec<&ob_model::Transaction> = budget
            .transactions
            .iter()
            .filter(|t| t.account_id == account_id)
            .collect();
        let start = in_account
            .iter()
            .filter(|t| !t.header.is_tombstone)
            .map(|t| t.date)
            .min();
        let known_fitids: std::collections::HashSet<String> =
            in_account.iter().filter_map(|t| t.fitid.clone()).collect();
        let known_ynabids: std::collections::HashSet<String> = in_account
            .iter()
            .filter_map(|t| t.ynab_id.clone())
            .collect();
        // Hand-entered transactions that a bank transaction may match.
        let mut candidates: Vec<(String, Date, Money)> = in_account
            .iter()
            .filter(|t| {
                !t.header.is_tombstone
                    && t.fitid.is_none()
                    && t.ynab_id.is_none()
                    && t.imported_payee.is_none()
            })
            .map(|t| (t.header.entity_id.clone(), t.date, t.amount))
            .collect();
        candidates.sort_by_key(|c| c.1);

        let mut report = ImportReport::default();
        let mut seen: std::collections::HashMap<(String, Date), usize> =
            std::collections::HashMap::new();
        let mut max_check: Option<i64> = None;
        for t in &file.transactions {
            let date = t.date.ok_or_else(|| {
                Error::InvalidEdit("choose a date format before importing".into())
            })?;
            let amount_text = ynab_amount(t.amount);
            let n = seen.entry((amount_text.clone(), date)).or_insert(0);
            *n += 1;
            let ynabid = format!("YNAB:{amount_text}:{date}:{n}");
            if t.fitid.as_ref().is_some_and(|f| known_fitids.contains(f))
                || known_ynabids.contains(&ynabid)
            {
                report.already_imported += 1;
                continue;
            }
            if !opts.include_before_start && start.is_some_and(|s| date < s) {
                report.before_start += 1;
                continue;
            }
            let (payee_text, memo_text) = if opts.swap_payee_memo {
                (t.memo.clone(), t.payee.clone())
            } else {
                (t.payee.clone(), t.memo.clone())
            };
            let memo = if opts.import_memos {
                memo_text.filter(|m| !m.trim().is_empty())
            } else {
                None
            };
            let raw = payee_text.filter(|p| !p.trim().is_empty());
            let payee_id = match &raw {
                Some(r) => Some(self.import_payee(r)?),
                None => None,
            };
            if let Some(n) = t
                .check_number
                .as_deref()
                .and_then(|c| c.trim().parse::<i64>().ok())
            {
                max_check = Some(max_check.map_or(n, |m| m.max(n)));
            }
            let id = format!("Transaction/{ynabid}");
            let bank_cat = self.bank_category(t, payee_id.as_deref())?;
            let bank_subs = self.bank_splits(t, &id)?;

            // Match with a hand-entered transaction: same amount, within 10 days, closest first.
            let best = candidates
                .iter()
                .enumerate()
                .filter(|(_, c)| c.2 == t.amount && (c.1.to_days() - date.to_days()).abs() <= 10)
                .min_by_key(|(_, c)| (c.1.to_days() - date.to_days()).abs())
                .map(|(i, _)| i);
            if let Some(i) = best {
                let (user_id, _, _) = candidates.remove(i);
                let user = self.transaction_aggregate(&user_id)?;
                let merged = self.merged_transaction(
                    &id,
                    &ynabid,
                    t,
                    &raw,
                    memo.clone(),
                    payee_id.clone(),
                    bank_cat.clone(),
                    &user,
                )?;
                let mut gone = user.clone();
                gone["isTombstone"] = Value::Bool(true);
                if gone.get("subTransactions").is_some_and(Value::is_array) {
                    gone["subTransactions"] = json!([]);
                }
                self.put(gone)?;
                self.put(merged)?;
                report.matched.push((id, user_id));
                continue;
            }
            let check = t.check_number.clone().filter(|c| !c.trim().is_empty());
            let is_split = !bank_subs.is_empty();
            self.put(json!({
                "entityType": "transaction",
                "entityId": id,
                "accountId": account_id,
                "date": date.to_string(),
                "amount": money(t.amount),
                "payeeId": payee_id,
                "categoryId": if is_split { json!(ids::SPLIT) } else { bank_cat.map_or(Value::Null, |c| json!(c)) },
                "memo": memo,
                "checkNumber": check,
                "cleared": "Cleared",
                "accepted": false,
                "source": "Imported",
                "FITID": t.fitid,
                "YNABID": ynabid,
                "importedPayee": raw,
                "matchedTransactions": null,
                "subTransactions": if is_split { Value::Array(bank_subs) } else { Value::Null }
            }))?;
            report.imported.push(id);
        }

        let current = account
            .get("lastEnteredCheckNumber")
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        if let Some(n) = max_check.filter(|n| *n > current) {
            let mut a = self.live_entity_of_type(&account_id, "account")?;
            a["lastEnteredCheckNumber"] = json!(n);
            self.put(a)?;
        }
        if opts.remember_account {
            if let (Some(number), None) = (file.account_id.as_deref(), self.mapped_account(file)) {
                let salt = new_salt();
                let digits: String = number
                    .chars()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                self.put(json!({
                    "entityType": "accountMapping",
                    "entityId": new_guid(),
                    "fid": file.fid,
                    "shortenedAccountId": digits,
                    "hash": account_hash(number, &salt),
                    "salt": salt,
                    "targetYNABAccountId": account_id,
                    "dateSequence": null,
                    "shouldFlipPayeesMemos": opts.swap_payee_memo,
                    "shouldImportMemos": opts.import_memos,
                    "skipImport": false
                }))?;
            }
        }
        Ok(report)
    }

    /// The category the bank's transaction gets: named in the file, else the payee's autofill.
    fn bank_category(
        &self,
        t: &ImportTransaction,
        payee_id: Option<&str>,
    ) -> Result<Option<String>, Error> {
        if let Some(c) = t
            .category
            .as_deref()
            .filter(|_| t.splits.is_empty())
            .and_then(|c| self.category_by_name(c))
        {
            return Ok(Some(c));
        }
        let budget = self.budget()?;
        Ok(payee_id
            .and_then(|p| budget.payee(p))
            .and_then(|p| p.auto_fill_category_id.clone())
            .filter(|c| c != ids::SPLIT))
    }

    fn bank_splits(&self, t: &ImportTransaction, parent: &str) -> Result<Vec<Value>, Error> {
        Ok(t.splits
            .iter()
            .map(|s| {
                json!({
                    "entityType": "subTransaction",
                    "entityId": new_guid(),
                    "parentTransactionId": parent,
                    "amount": money(s.amount),
                    "categoryId": s.category.as_deref().and_then(|c| self.category_by_name(c)),
                    "memo": s.memo,
                    "checkNumber": null,
                    "targetAccountId": null,
                    "transferTransactionId": null
                })
            })
            .collect())
    }

    /// The merged transaction for a bank transaction matched with a hand-entered one.
    #[allow(clippy::too_many_arguments)]
    fn merged_transaction(
        &mut self,
        id: &str,
        ynabid: &str,
        t: &ImportTransaction,
        raw: &Option<String>,
        memo: Option<String>,
        payee_id: Option<String>,
        bank_cat: Option<String>,
        user: &Value,
    ) -> Result<Value, Error> {
        let field = |k: &str| user.get(k).cloned().unwrap_or(Value::Null);
        let user_id = user["entityId"].as_str().unwrap_or_default().to_owned();
        let user_subs: Vec<Value> = match user.get("subTransactions") {
            Some(Value::Array(a)) => a
                .iter()
                .filter(|s| s.get("isTombstone").and_then(Value::as_bool) != Some(true))
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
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
        let bank_mt_id = format!("MT/{id}/MatchedTransaction/{id}");
        let user_mt_id = format!("MT/{id}/MatchedTransaction/{user_id}");
        let bank_mt = json!({
            "entityType": "matchedTransaction",
            "entityId": bank_mt_id,
            "accountId": field("accountId"),
            "date": t.date.map(|d| d.to_string()),
            "amount": money(t.amount),
            "payeeId": payee_id,
            "categoryId": bank_cat,
            "memo": memo,
            "checkNumber": t.check_number,
            "cleared": "Cleared",
            "accepted": false,
            "flag": null,
            "source": "Imported",
            "FITID": t.fitid,
            "YNABID": ynabid,
            "importedPayee": raw,
            "targetAccountId": null,
            "transferTransactionId": null,
            "dateEnteredFromSchedule": null,
            "parentTransactionIdIfMatched": id,
            "subTransactions": null,
            "isTombstone": false
        });
        let mut user_mt = json!({
            "entityType": "matchedTransaction",
            "entityId": user_mt_id,
            "parentTransactionIdIfMatched": id,
            "subTransactions": copy_subs(&user_mt_id),
            "isTombstone": false
        });
        for k in [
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
        ] {
            user_mt[k] = field(k);
        }
        let reconciled = field("cleared") == json!("Reconciled");
        let mut merged = json!({
            "entityType": "transaction",
            "entityId": id,
            "accountId": field("accountId"),
            "date": field("date"),
            "amount": field("amount"),
            "payeeId": field("payeeId"),
            "categoryId": field("categoryId"),
            "memo": field("memo"),
            "checkNumber": field("checkNumber"),
            "flag": field("flag"),
            "targetAccountId": field("targetAccountId"),
            "transferTransactionId": field("transferTransactionId"),
            "cleared": if reconciled { "Reconciled" } else { "Cleared" },
            "accepted": reconciled,
            "source": "Imported",
            "FITID": t.fitid,
            "YNABID": ynabid,
            "importedPayee": raw,
            "dateEnteredFromSchedule": null,
            "parentTransactionIdIfMatched": null,
            "subTransactions": copy_subs(id),
            "matchedTransactions": [bank_mt, user_mt]
        });
        self.stamp_matched(&mut merged);
        Ok(merged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ynabid_amounts_and_hash() {
        let m = |s: &str| s.parse::<Money>().unwrap();
        assert_eq!(ynab_amount(m("1000")), "1,000.00");
        assert_eq!(ynab_amount(m("-60")), "-60.00");
        assert_eq!(ynab_amount(m("-19.99")), "-19.99");
        assert_eq!(ynab_amount(m("1234567.5")), "1,234,567.50");
        assert_eq!(ynab_amount(m("3.1")), "3.10");
        // From Test 49's account mapping.
        assert_eq!(
            account_hash(
                "00112233445566",
                "j5QMXTrjgrBDN8D8g/5qjeqJ46/eACUFzu9Tr7jfka0="
            ),
            "fygttolR2urGxny4IjGkV4jhZ8FlsIlilwx+qvZ480E="
        );
    }
}
