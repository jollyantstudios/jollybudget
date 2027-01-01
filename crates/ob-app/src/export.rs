//! YNAB 4's File → Export: the budget and register as CSV, and each account as QIF, laid out as
//! YNAB 4 v4.3.855 wrote them for Test 52 (en_029 currency, en_GB dates).
use crate::Session;
use ob_model::{ids, Cleared, Date, Money, Month, Transaction};
use serde_json::Value;

/// "as of 2026-11-29 535 PM": how YNAB 4 stamps export file names.
pub fn export_stamp(date: Date, hour: u32, minute: u32) -> String {
    let (h12, ampm) = match hour {
        0 => (12, "AM"),
        1..=11 => (hour, "AM"),
        12 => (12, "PM"),
        _ => (hour - 12, "PM"),
    };
    format!("as of {date} {h12}{minute:02} {ampm}")
}

/// The file names YNAB 4 gives its exports.
pub struct ExportNames {
    pub budget_csv: String,
    pub register_csv: String,
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// A field quoted when it has text and left empty otherwise, as YNAB 4 does for payees and memos.
fn quote_or_empty(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        quote(s)
    }
}

fn check_number(v: &Option<Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

impl Session {
    pub fn export_names(&self, stamp: &str) -> ExportNames {
        let name = self.name();
        ExportNames {
            budget_csv: format!("{name} {stamp}-Budget.csv"),
            register_csv: format!("{name} {stamp}-Register.csv"),
        }
    }

    /// `<budget>-<account> as of …qif`.
    pub fn qif_name(&self, account: &str, stamp: &str) -> String {
        format!("{}-{account} {stamp}.qif", self.name())
    }

    /// Money as YNAB 4's exports write it: the symbol, no thousands separators ("-$1000.00").
    fn export_money(&self, m: Money) -> String {
        let f = self.formats();
        let digits = f.amount(m).replace(f.group, "");
        let sign = if m.is_negative() { "-" } else { "" };
        let symbol = f.symbol.trim();
        if f.symbol_after {
            format!("{sign}{digits}{symbol}")
        } else {
            format!("{sign}{symbol}{digits}")
        }
    }

    /// A date with the full year, in the budget's order ("27/11/2026").
    fn export_date(&self, d: Date) -> String {
        let short = self.formats().date(d);
        let yy = format!("{:02}", d.year % 100);
        // The short form ends (or, year first, starts) with the two-digit year.
        if let Some(rest) = short.strip_suffix(&yy) {
            format!("{rest}{}", d.year)
        } else {
            format!("{}{}", d.year, &short[2..])
        }
    }

    /// (Category, Master Category, Sub Category) for a category ID, as the exports name them.
    fn export_category(&self, id: Option<&str>) -> (String, String, String) {
        let pair = |m: &str, s: &str| (format!("{m}:{s}"), m.to_owned(), s.to_owned());
        match id {
            None => Default::default(),
            Some(ids::IMMEDIATE_INCOME) => pair("Income", "Available this month"),
            Some(ids::DEFERRED_INCOME) => pair("Income", "Available next month"),
            Some(c) => {
                for m in &self.budget().master_categories {
                    if let Some(s) = m.subs().iter().find(|s| s.header.entity_id == c) {
                        return pair(&m.name, &s.name);
                    }
                }
                Default::default()
            }
        }
    }

    fn exported_accounts(&self) -> Vec<&ob_model::Account> {
        let mut accounts: Vec<_> = self.budget().live_accounts().collect();
        accounts.sort_by_key(|a| a.sortable_index.unwrap_or(0));
        accounts
    }

    fn account_transactions(&self, account: &str) -> Vec<&Transaction> {
        let mut txs: Vec<&Transaction> = self
            .budget()
            .live_transactions()
            .filter(|t| t.account_id == account)
            .collect();
        txs.sort_by(|x, y| (x.date, &x.header.entity_id).cmp(&(y.date, &y.header.entity_id)));
        txs
    }

    /// The register of every account as CSV: accounts in their sidebar order, each oldest
    /// first, a row per split line with "(Split i/n)" before its memo, and a running balance.
    pub fn register_csv(&self) -> String {
        let mut out = String::from("\u{feff}\"Account\",\"Flag\",\"Check Number\",\"Date\",\"Payee\",\"Category\",\"Master Category\",\"Sub Category\",\"Memo\",\"Outflow\",\"Inflow\",\"Cleared\",\"Running Balance\"\n");
        let b = self.budget();
        for account in self.exported_accounts() {
            let mut running = Money::ZERO;
            for t in self.account_transactions(&account.header.entity_id) {
                running += t.amount;
                let payee = t
                    .payee_id
                    .as_deref()
                    .and_then(|p| b.payee(p))
                    .and_then(|p| p.name.clone())
                    .unwrap_or_default();
                let cleared = match t.cleared {
                    Some(Cleared::Reconciled) => "R",
                    Some(Cleared::Cleared) => "C",
                    _ => "U",
                };
                let memo = t.memo.clone().unwrap_or_default();
                let lines: Vec<(Money, Option<&str>, String)> = if t.is_split() {
                    let subs: Vec<_> = t
                        .splits()
                        .iter()
                        .filter(|s| !s.header.is_tombstone)
                        .collect();
                    subs.iter()
                        .enumerate()
                        .map(|(i, s)| {
                            let memo = s.memo.clone().unwrap_or_default();
                            (
                                s.amount,
                                s.category_id.as_deref(),
                                format!("(Split {}/{}) {memo}", i + 1, subs.len()),
                            )
                        })
                        .collect()
                } else {
                    vec![(t.amount, t.category_id.as_deref(), memo)]
                };
                for (amount, category, memo) in lines {
                    let (cat, master, sub) = self.export_category(category);
                    let (outflow, inflow) = if amount.is_negative() {
                        (-amount, Money::ZERO)
                    } else {
                        (Money::ZERO, amount)
                    };
                    let row = [
                        quote(&account.account_name),
                        t.flag.clone().unwrap_or_default(),
                        check_number(&t.check_number),
                        self.export_date(t.date),
                        quote_or_empty(&payee),
                        quote_or_empty(&cat),
                        quote_or_empty(&master),
                        quote_or_empty(&sub),
                        quote_or_empty(&memo),
                        self.export_money(outflow),
                        self.export_money(inflow),
                        cleared.to_owned(),
                        self.export_money(running),
                    ];
                    out.push_str(&row.join(","));
                    out.push('\n');
                }
            }
        }
        out
    }

    /// The budget as CSV: every month from the first through `through`, a row per visible
    /// category (after one for uncategorized transactions), and a blank line after each month.
    pub fn budget_csv(&self, through: Month) -> String {
        let mut out = String::from("\u{feff}\"Month\",\"Category\",\"Master Category\",\"Sub Category\",\"Budgeted\",\"Outflows\",\"Category Balance\"\n");
        let b = self.budget();
        let summaries = ob_engine::compute_months(b, through);
        // From the month of the first transaction (Test 52: September 2016, though its monthly
        // budget rows go back to 2015).
        let first = b
            .live_transactions()
            .map(|t| t.date.month_of())
            .min()
            .unwrap_or(through)
            .min(through);
        let categories: Vec<(String, String, String)> = b
            .live_categories()
            .into_iter()
            .filter(|(m, _)| m.header.entity_id != ids::HIDDEN_MASTER)
            .flat_map(|(m, subs)| {
                subs.into_iter()
                    .map(|s| (s.header.entity_id.clone(), m.name.clone(), s.name.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut month = first;
        while month <= through {
            let summary = summaries.iter().find(|s| s.month == month);
            let row = |id: &str| summary.and_then(|s| s.category(id));
            let label = format!("{} {}", crate::month_name(month), month.year);
            let figures = |id: &str| {
                let c = row(id);
                let budgeted = c.map_or(Money::ZERO, |c| c.budgeted);
                let outflows = -c.map_or(Money::ZERO, |c| c.activity);
                let balance = c.map_or(Money::ZERO, |c| c.balance);
                format!(
                    "{},{},{}",
                    self.export_money(budgeted),
                    self.export_money(outflows),
                    self.export_money(balance)
                )
            };
            out.push_str(&format!(
                "{},\"\",\"Uncategorized Transactions\",,{}\n",
                quote(&label),
                figures(ob_engine::UNCATEGORIZED)
            ));
            for (id, master, sub) in &categories {
                out.push_str(&format!(
                    "{},{},{},{},{}\n",
                    quote(&label),
                    quote(&format!("{master}:{sub}")),
                    quote(master),
                    quote(sub),
                    figures(id)
                ));
            }
            out.push('\n');
            month = month.next();
        }
        out
    }

    /// One account as QIF (always "!Type:Bank"): date with the full year, amount without a
    /// symbol, payee, memo, check number, "Cc" or "CR" when cleared or reconciled, the category
    /// (or "Split Transaction" with S/E/$ lines), and "^" after each transaction.
    pub fn account_qif(&self, account: &str) -> String {
        let b = self.budget();
        let mut out = String::from("!Type:Bank\n");
        let plain = |m: Money| {
            let f = self.formats();
            let digits = f.amount(m).replace(f.group, "").replace(f.decimal, ".");
            if m.is_negative() {
                format!("-{digits}")
            } else {
                digits
            }
        };
        let category = |id: Option<&str>| self.export_category(id).0;
        for t in self.account_transactions(account) {
            let payee = t
                .payee_id
                .as_deref()
                .and_then(|p| b.payee(p))
                .and_then(|p| p.name.clone())
                .unwrap_or_default();
            out.push_str(&format!("D{}\n", self.export_date(t.date)));
            out.push_str(&format!("T{}\n", plain(t.amount)));
            out.push_str(&format!("P{payee}\n"));
            out.push_str(&format!("M{}\n", t.memo.clone().unwrap_or_default()));
            out.push_str(&format!("N{}\n", check_number(&t.check_number)));
            match t.cleared {
                Some(Cleared::Cleared) => out.push_str("Cc\n"),
                Some(Cleared::Reconciled) => out.push_str("CR\n"),
                _ => {}
            }
            if t.is_split() {
                out.push_str("LSplit Transaction\n");
                for s in t.splits().iter().filter(|s| !s.header.is_tombstone) {
                    out.push_str(&format!("S{}\n", category(s.category_id.as_deref())));
                    out.push_str(&format!("E{}\n", s.memo.clone().unwrap_or_default()));
                    out.push_str(&format!("${}\n", plain(s.amount)));
                }
            } else {
                let c = category(t.category_id.as_deref());
                if !c.is_empty() {
                    out.push_str(&format!("L{c}\n"));
                }
            }
            out.push_str("^\n");
        }
        out
    }
}
