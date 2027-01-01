//! YNAB 4's five reports: Spending By Category, Spending By Payee, Spending Trends, Income v.
//! Expense and Net Worth.
//!
//! What counts, as seen in YNAB 4 (Test 47, "This Year", Budget Accounts):
//! - Spending is every transaction or split line with an expense category (not income, not
//!   uncategorised) in the chosen accounts and months, as its outflow net of inflows. That takes in
//!   a credit card's Starting Balance under Pre-YNAB Debt and a categorised transfer to an
//!   off-budget account.
//! - By payee, split lines count under their transaction's payee; with none, "[No Payee]".
//! - Slices are largest first (ties by name).
//! - Net worth is each account's balance at the end of each month, positive balances as assets and
//!   negative ones as debts.

use std::collections::{HashMap, HashSet};

use ob_model::{entities::ids, Date, Money, Month};

use crate::Session;

/// Which accounts a report covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountScope {
    Budget,
    OffBudget,
    All,
    One(String),
}

/// What a report covers.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportFilter {
    pub from: Month,
    pub to: Month,
    pub accounts: AccountScope,
    /// Master categories left out (by ID).
    pub hidden_masters: HashSet<String>,
    /// Payees left out (by name as shown).
    pub hidden_payees: HashSet<String>,
}

/// The timeframes offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timeframe {
    ThisMonth,
    LatestThreeMonths,
    ThisYear,
    LastYear,
    AllDates,
}

impl Timeframe {
    pub const ALL: [Timeframe; 5] = [
        Timeframe::ThisMonth,
        Timeframe::LatestThreeMonths,
        Timeframe::ThisYear,
        Timeframe::LastYear,
        Timeframe::AllDates,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Timeframe::ThisMonth => "This Month",
            Timeframe::LatestThreeMonths => "Latest 3 Months",
            Timeframe::ThisYear => "This Year",
            Timeframe::LastYear => "Last Year",
            Timeframe::AllDates => "All Dates",
        }
    }

    /// The months it covers, given today and the budget's first month.
    pub fn months(self, today: Date, first: Month) -> (Month, Month) {
        let now = today.month_of();
        match self {
            Timeframe::ThisMonth => (now, now),
            Timeframe::LatestThreeMonths => (now.prev().prev(), now),
            Timeframe::ThisYear => (Month::new(today.year, 1).expect("month"), now),
            Timeframe::LastYear => (
                Month::new(today.year - 1, 1).expect("month"),
                Month::new(today.year - 1, 12).expect("month"),
            ),
            Timeframe::AllDates => (first.min(now), now),
        }
    }
}

impl AccountScope {
    pub fn label(&self, s: &Session) -> String {
        match self {
            AccountScope::Budget => "Budget Accounts".into(),
            AccountScope::OffBudget => "Off-Budget Accounts".into(),
            AccountScope::All => "All Accounts".into(),
            AccountScope::One(id) => s
                .budget()
                .account(id)
                .map_or_else(|| "Account".into(), |a| a.account_name.clone()),
        }
    }
}

/// One slice of a donut, or one row of a side list.
#[derive(Debug, Clone, PartialEq)]
pub struct Slice {
    pub id: String,
    pub name: String,
    pub amount: Money,
}

/// A month's spending, by master category.
#[derive(Debug, Clone, PartialEq)]
pub struct TrendMonth {
    pub month: Month,
    /// In the order of [`Trends::categories`].
    pub amounts: Vec<Money>,
    pub total: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trends {
    pub categories: Vec<Slice>,
    pub months: Vec<TrendMonth>,
}

/// A row of Income v. Expense: an amount per month, and the rows under it.
#[derive(Debug, Clone, PartialEq)]
pub struct IeRow {
    pub category_id: Option<String>,
    pub name: String,
    pub amounts: Vec<Money>,
    pub children: Vec<IeRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IncomeExpense {
    pub months: Vec<Month>,
    /// "All Income Sources", with a row per payee under it.
    pub income: IeRow,
    /// A row per master category with spending, in budget order, with its categories under it
    /// (negative, as YNAB 4 shows expenses).
    pub expenses: Vec<IeRow>,
    pub total_income: Vec<Money>,
    pub total_expenses: Vec<Money>,
    pub net: Vec<Money>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetWorthMonth {
    pub month: Month,
    pub assets: Money,
    pub debts: Money,
}

impl NetWorthMonth {
    pub fn net(&self) -> Money {
        self.assets - self.debts
    }
}

/// One counted line: a transaction, or a split line of one.
struct Line {
    month: Month,
    category: Option<String>,
    payee: String,
    amount: Money,
    date: ob_model::Date,
    account_id: String,
    memo: Option<String>,
}

/// What a click on a spending report picks: a master category, a category or a payee.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpendingPick {
    Master(String),
    Category(String),
    Payee(String),
}

/// One line of spending behind a report figure (a split line counts on its own).
#[derive(Debug, Clone, PartialEq)]
pub struct SpendingLine {
    pub date: ob_model::Date,
    pub account: String,
    pub payee: String,
    pub category_id: Option<String>,
    /// "Master: Category".
    pub category: String,
    pub memo: String,
    /// Spending is positive, as the report shows it; a refund is negative.
    pub amount: Money,
}

fn months_between(from: Month, to: Month) -> Vec<Month> {
    let mut out = Vec::new();
    let mut m = from;
    while m <= to {
        out.push(m);
        m = m.next();
    }
    out
}

impl Session {
    fn in_scope(&self, account_id: &str, scope: &AccountScope) -> bool {
        let Some(a) = self.budget().account(account_id) else {
            return false;
        };
        match scope {
            AccountScope::Budget => a.on_budget,
            AccountScope::OffBudget => !a.on_budget,
            AccountScope::All => true,
            AccountScope::One(id) => &a.header.entity_id == id,
        }
    }

    /// The accounts a filter covers, by ID.
    fn scope_ids(&self, scope: &AccountScope) -> HashSet<&str> {
        self.budget()
            .accounts
            .iter()
            .filter(|a| self.in_scope(&a.header.entity_id, scope))
            .map(|a| a.header.entity_id.as_str())
            .collect()
    }

    /// Payee names by ID, as reports show them.
    fn payee_names_by_id(&self) -> HashMap<&str, &str> {
        self.budget()
            .payees
            .iter()
            .filter_map(|p| Some((p.header.entity_id.as_str(), p.name.as_deref()?)))
            .filter(|(_, name)| !name.is_empty())
            .collect()
    }

    fn report_lines(&self, f: &ReportFilter) -> Vec<Line> {
        let b = self.budget();
        let accounts = self.scope_ids(&f.accounts);
        let payees = self.payee_names_by_id();
        let mut out = Vec::new();
        for t in b.live_transactions() {
            let month = t.date.month_of();
            if month < f.from || month > f.to || !accounts.contains(t.account_id.as_str()) {
                continue;
            }
            let payee = t
                .payee_id
                .as_deref()
                .and_then(|p| payees.get(p))
                .map_or_else(|| "[No Payee]".to_owned(), |n| (*n).to_owned());
            let subs: Vec<_> = t
                .splits()
                .iter()
                .filter(|s| !s.header.is_tombstone)
                .collect();
            if t.category_id.as_deref() == Some(ids::SPLIT) && !subs.is_empty() {
                for s in subs {
                    out.push(Line {
                        month,
                        category: s.category_id.clone(),
                        payee: payee.clone(),
                        amount: s.amount,
                        date: t.date,
                        account_id: t.account_id.clone(),
                        memo: s.memo.clone().or_else(|| t.memo.clone()),
                    });
                }
            } else {
                out.push(Line {
                    month,
                    category: t.category_id.clone(),
                    payee,
                    amount: t.amount,
                    date: t.date,
                    account_id: t.account_id.clone(),
                    memo: t.memo.clone(),
                });
            }
        }
        out
    }

    /// Each category's master category, by category ID, and master names and order.
    fn masters(&self) -> (HashMap<String, String>, Vec<(String, String)>) {
        let mut of = HashMap::new();
        let mut order = Vec::new();
        for (m, subs) in self.budget().live_categories() {
            order.push((m.header.entity_id.clone(), m.name.clone()));
            for c in subs {
                of.insert(c.header.entity_id.clone(), m.header.entity_id.clone());
            }
        }
        (of, order)
    }

    /// Lines that are spending: an expense category, a master not left out, a payee not left out.
    fn spending_lines<'a>(
        &self,
        f: &ReportFilter,
        lines: &'a [Line],
        master_of: &HashMap<String, String>,
    ) -> Vec<(&'a Line, String)> {
        lines
            .iter()
            .filter_map(|l| {
                let c = l.category.as_deref()?;
                let master = master_of.get(c)?;
                (!f.hidden_masters.contains(master) && !f.hidden_payees.contains(&l.payee))
                    .then(|| (l, master.clone()))
            })
            .collect()
    }

    fn sorted(mut v: Vec<Slice>) -> Vec<Slice> {
        v.retain(|s| s.amount.is_positive());
        v.sort_by(|a, b| b.amount.cmp(&a.amount).then_with(|| a.name.cmp(&b.name)));
        v
    }

    pub fn spending_by_category(&self, f: &ReportFilter) -> Vec<Slice> {
        let lines = self.report_lines(f);
        let (master_of, order) = self.masters();
        let mut sums: HashMap<String, Money> = HashMap::new();
        for (l, m) in self.spending_lines(f, &lines, &master_of) {
            *sums.entry(m).or_insert(Money::ZERO) -= l.amount;
        }
        Self::sorted(
            order
                .into_iter()
                .filter_map(|(id, name)| {
                    sums.get(&id).map(|a| Slice {
                        id,
                        name,
                        amount: *a,
                    })
                })
                .collect(),
        )
    }

    /// Spending in one master category's categories, as YNAB 4 shows after a click on it.
    pub fn spending_by_subcategory(&self, f: &ReportFilter, master: &str) -> Vec<Slice> {
        let lines = self.report_lines(f);
        let (master_of, _) = self.masters();
        let mut sums: HashMap<String, Money> = HashMap::new();
        for (l, m) in self.spending_lines(f, &lines, &master_of) {
            if m == master {
                if let Some(c) = &l.category {
                    *sums.entry(c.clone()).or_insert(Money::ZERO) -= l.amount;
                }
            }
        }
        Self::sorted(
            self.budget()
                .categories_in(master)
                .into_iter()
                .filter_map(|c| {
                    sums.get(&c.header.entity_id).map(|a| Slice {
                        id: c.header.entity_id.clone(),
                        name: c.name.clone(),
                        amount: *a,
                    })
                })
                .collect(),
        )
    }

    /// The spending behind one figure of the spending reports, newest first.
    pub fn spending_lines_for(&self, f: &ReportFilter, pick: &SpendingPick) -> Vec<SpendingLine> {
        let lines = self.report_lines(f);
        let (master_of, _) = self.masters();
        let b = self.budget();
        let names = self.category_labels();
        let mut out: Vec<SpendingLine> = self
            .spending_lines(f, &lines, &master_of)
            .into_iter()
            .filter(|(l, m)| match pick {
                SpendingPick::Master(id) => m == id,
                SpendingPick::Category(id) => l.category.as_deref() == Some(id.as_str()),
                SpendingPick::Payee(name) => &l.payee == name,
            })
            .map(|(l, _)| SpendingLine {
                date: l.date,
                account: b
                    .account(&l.account_id)
                    .map(|a| a.account_name.clone())
                    .unwrap_or_default(),
                payee: l.payee.clone(),
                category_id: l.category.clone(),
                category: l
                    .category
                    .as_deref()
                    .and_then(|c| names.get(c).cloned())
                    .unwrap_or_default(),
                memo: l.memo.clone().unwrap_or_default(),
                amount: -l.amount,
            })
            .collect();
        out.sort_by_key(|line| std::cmp::Reverse(line.date));
        out
    }

    pub fn spending_by_payee(&self, f: &ReportFilter) -> Vec<Slice> {
        let lines = self.report_lines(f);
        let (master_of, _) = self.masters();
        let mut sums: HashMap<String, Money> = HashMap::new();
        for (l, _) in self.spending_lines(f, &lines, &master_of) {
            *sums.entry(l.payee.clone()).or_insert(Money::ZERO) -= l.amount;
        }
        Self::sorted(
            sums.into_iter()
                .map(|(name, amount)| Slice {
                    id: name.clone(),
                    name,
                    amount,
                })
                .collect(),
        )
    }

    /// Spending by month, the master categories stacked in budget order (as YNAB 4 stacks and
    /// colours them).
    pub fn spending_trends(&self, f: &ReportFilter) -> Trends {
        let by_size = self.spending_by_category(f);
        let categories: Vec<Slice> = self
            .masters()
            .1
            .into_iter()
            .filter_map(|(id, _)| by_size.iter().find(|s| s.id == id).cloned())
            .collect();
        let lines = self.report_lines(f);
        let (master_of, _) = self.masters();
        let spending = self.spending_lines(f, &lines, &master_of);
        let mut sums: HashMap<(Month, &str), Money> = HashMap::new();
        for (l, m) in &spending {
            *sums.entry((l.month, m.as_str())).or_insert(Money::ZERO) -= l.amount;
        }
        let months = months_between(f.from, f.to)
            .into_iter()
            .map(|month| {
                let amounts: Vec<Money> = categories
                    .iter()
                    .map(|c| {
                        sums.get(&(month, c.id.as_str()))
                            .copied()
                            .unwrap_or(Money::ZERO)
                    })
                    .collect();
                let total = amounts.iter().copied().fold(Money::ZERO, |a, b| a + b);
                TrendMonth {
                    month,
                    amounts,
                    total,
                }
            })
            .collect();
        Trends { categories, months }
    }

    pub fn income_expense(&self, f: &ReportFilter) -> IncomeExpense {
        let months = months_between(f.from, f.to);
        let lines = self.report_lines(f);
        let (master_of, order) = self.masters();
        let idx = |m: Month| months.iter().position(|x| *x == m);
        let zero = || vec![Money::ZERO; months.len()];

        // Income, by payee.
        let mut by_payee: Vec<(String, Vec<Money>)> = Vec::new();
        for l in &lines {
            let income = matches!(
                l.category.as_deref(),
                Some(ids::IMMEDIATE_INCOME) | Some(ids::DEFERRED_INCOME)
            );
            if !income || f.hidden_payees.contains(&l.payee) {
                continue;
            }
            let Some(i) = idx(l.month) else { continue };
            match by_payee.iter_mut().find(|(p, _)| p == &l.payee) {
                Some((_, v)) => v[i] += l.amount,
                None => {
                    let mut v = zero();
                    v[i] = l.amount;
                    by_payee.push((l.payee.clone(), v));
                }
            }
        }
        by_payee.sort_by(|a, b| a.0.cmp(&b.0));
        let mut income_total = zero();
        for (_, v) in &by_payee {
            for (t, a) in income_total.iter_mut().zip(v) {
                *t += *a;
            }
        }
        let income = IeRow {
            category_id: None,
            name: "All Income Sources".into(),
            amounts: income_total.clone(),
            children: by_payee
                .into_iter()
                .map(|(name, amounts)| IeRow {
                    category_id: None,
                    name,
                    amounts,
                    children: vec![],
                })
                .collect(),
        };

        // Expenses, by master category and category, in budget order.
        let spending = self.spending_lines(f, &lines, &master_of);
        let names = self.category_labels();
        let mut expenses = Vec::new();
        for (mid, mname) in &order {
            let mine: Vec<&(&Line, String)> = spending.iter().filter(|(_, m)| m == mid).collect();
            if mine.is_empty() {
                continue;
            }
            let mut cats: Vec<(String, Vec<Money>)> = Vec::new();
            for (l, _) in &mine {
                let Some(i) = idx(l.month) else { continue };
                let c = l.category.clone().unwrap_or_default();
                // Expenses show as negative amounts, as in YNAB 4.
                match cats.iter_mut().find(|(x, _)| x == &c) {
                    Some((_, v)) => v[i] += l.amount,
                    None => {
                        let mut v = zero();
                        v[i] = l.amount;
                        cats.push((c, v));
                    }
                }
            }
            let mut total = zero();
            for (_, v) in &cats {
                for (t, a) in total.iter_mut().zip(v) {
                    *t += *a;
                }
            }
            let children = cats
                .into_iter()
                .map(|(id, amounts)| IeRow {
                    category_id: Some(id.clone()),
                    name: names
                        .get(&id)
                        .and_then(|n| n.split_once(": ").map(|(_, c)| c.to_owned()))
                        .unwrap_or(id),
                    amounts,
                    children: vec![],
                })
                .collect();
            expenses.push(IeRow {
                category_id: Some(mid.clone()),
                name: mname.clone(),
                amounts: total,
                children,
            });
        }
        let mut total_expenses = zero();
        for r in &expenses {
            for (t, a) in total_expenses.iter_mut().zip(&r.amounts) {
                *t += *a;
            }
        }
        let net = income_total
            .iter()
            .zip(&total_expenses)
            .map(|(i, e)| *i + *e)
            .collect();
        IncomeExpense {
            months,
            income,
            expenses,
            total_income: income_total,
            total_expenses,
            net,
        }
    }

    pub fn net_worth(&self, f: &ReportFilter) -> Vec<NetWorthMonth> {
        let b = self.budget();
        let accounts: Vec<String> = b
            .accounts
            .iter()
            .filter(|a| !a.header.is_tombstone && self.in_scope(&a.header.entity_id, &f.accounts))
            .map(|a| a.header.entity_id.clone())
            .collect();
        let index: HashMap<&str, usize> = accounts
            .iter()
            .enumerate()
            .map(|(i, a)| (a.as_str(), i))
            .collect();
        // Each account's balance before the first month, then its change in each month.
        let months = months_between(f.from, f.to);
        let mut balances = vec![Money::ZERO; accounts.len()];
        let mut changes = vec![vec![Money::ZERO; accounts.len()]; months.len()];
        for t in b.live_transactions() {
            let Some(&i) = index.get(t.account_id.as_str()) else {
                continue;
            };
            let month = t.date.month_of();
            if month < f.from {
                balances[i] += t.amount;
            } else if month <= f.to {
                let m = months.iter().position(|x| *x == month).expect("month in range");
                changes[m][i] += t.amount;
            }
        }
        months
            .into_iter()
            .zip(changes)
            .map(|(month, change)| {
                let (mut assets, mut debts) = (Money::ZERO, Money::ZERO);
                for (balance, change) in balances.iter_mut().zip(change) {
                    *balance += change;
                    if balance.is_negative() {
                        debts -= *balance;
                    } else {
                        assets += *balance;
                    }
                }
                NetWorthMonth {
                    month,
                    assets,
                    debts,
                }
            })
            .collect()
    }

    /// Payee names that appear in spending, for the Payees filter.
    pub fn report_payees(&self) -> Vec<String> {
        let payees = self.payee_names_by_id();
        let mut v: Vec<String> = self
            .budget()
            .live_transactions()
            .map(|t| {
                t.payee_id
                    .as_deref()
                    .and_then(|p| payees.get(p))
                    .map_or("[No Payee]", |n| *n)
            })
            .collect::<HashSet<_>>()
            .into_iter()
            .map(str::to_owned)
            .collect();
        v.sort();
        v
    }

    /// Master categories, in budget order, for the Categories filter.
    pub fn report_masters(&self) -> Vec<(String, String)> {
        self.masters().1
    }

    /// The budget's first month with a transaction.
    pub fn first_month(&self) -> Month {
        self.budget()
            .live_transactions()
            .map(|t| t.date.month_of())
            .min()
            .unwrap_or_else(|| Month::new(2000, 1).expect("month"))
    }
}

/// A report available in both the desktop application and the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    SpendingByCategory,
    SpendingByPayee,
    SpendingTrends,
    IncomeExpense,
    NetWorth,
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn plain(m: Money) -> String {
    let milli = m.milli();
    let cents = (milli.unsigned_abs() + 5) / 10;
    format!(
        "{}{}.{:02}",
        if milli < 0 { "-" } else { "" },
        cents / 100,
        cents % 100
    )
}

/// Render the desktop CSV layout using the caller's month label format.
/// The label's boolean argument requests the abbreviated form.
pub fn report_csv(
    s: &Session,
    kind: ReportKind,
    filter: &ReportFilter,
    month_label: impl Fn(Month, bool) -> String,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    match kind {
        ReportKind::SpendingByCategory | ReportKind::SpendingByPayee => {
            let (head, slices) = if kind == ReportKind::SpendingByCategory {
                ("Category", s.spending_by_category(filter))
            } else {
                ("Payee", s.spending_by_payee(filter))
            };
            lines.push(format!("{head},Spending"));
            for sl in &slices {
                lines.push(format!("{},{}", csv_field(&sl.name), plain(sl.amount)));
            }
        }
        ReportKind::SpendingTrends => {
            let t = s.spending_trends(filter);
            let mut head = vec!["Month".to_string()];
            head.extend(t.categories.iter().map(|c| csv_field(&c.name)));
            head.push("Total".into());
            lines.push(head.join(","));
            for m in &t.months {
                let mut row = vec![month_label(m.month, false)];
                row.extend(m.amounts.iter().map(|a| plain(*a)));
                row.push(plain(m.total));
                lines.push(row.join(","));
            }
        }
        ReportKind::NetWorth => {
            lines.push("Month,Debts,Assets,Net Worth".into());
            for m in s.net_worth(filter) {
                lines.push(format!(
                    "{},{},{},{}",
                    month_label(m.month, false),
                    plain(m.debts),
                    plain(m.assets),
                    plain(m.net())
                ));
            }
        }
        ReportKind::IncomeExpense => {
            let ie = s.income_expense(filter);
            let mut head = vec![String::new()];
            head.extend(ie.months.iter().map(|m| month_label(*m, true)));
            lines.push(head.join(","));
            let mut add = |name: &str, v: &[Money]| {
                let mut row = vec![csv_field(name)];
                row.extend(v.iter().map(|a| plain(*a)));
                lines.push(row.join(","));
            };
            let rows: Vec<&IeRow> = std::iter::once(&ie.income)
                .chain(ie.income.children.iter())
                .collect();
            for r in rows {
                add(&r.name, &r.amounts);
            }
            add("Total Income", &ie.total_income);
            for e in &ie.expenses {
                add(&e.name, &e.amounts);
                for c in &e.children {
                    add(&format!("{}: {}", e.name, c.name), &c.amounts);
                }
            }
            add("Total Expenses", &ie.total_expenses);
            add("Net Income", &ie.net);
        }
    }
    lines.join("\n") + "\n"
}
