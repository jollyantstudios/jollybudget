use ob_model::{ids, Budget, Money, Month, OverspendingHandling};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Pseudo category for on-budget spending with no category.
pub const UNCATEGORIZED: &str = "__Uncategorized__";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryMonth {
    pub category_id: String,
    /// Brought in from last month (zero unless positive, or negative and Confined).
    pub carry_in: Money,
    pub budgeted: Money,
    pub activity: Money,
    pub balance: Money,
    /// The handling in effect this month (explicit, or inherited from earlier months).
    pub overspending: OverspendingHandling,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthSummary {
    pub month: Month,
    /// Last month's Available (`Not budgeted in <last month>`).
    pub not_budgeted_last_month: Money,
    /// Overspending taken from this month (zero or negative).
    pub overspent_last_month: Money,
    /// Immediate income dated this month.
    pub immediate_income: Money,
    /// Deferred income dated last month.
    pub deferred_income: Money,
    pub budgeted: Money,
    pub activity: Money,
    /// "Available to budget" for this month.
    pub available: Money,
    /// One entry per category with any budget, activity or balance, plus [`UNCATEGORIZED`].
    pub categories: Vec<CategoryMonth>,
}

impl MonthSummary {
    pub fn income(&self) -> Money {
        self.immediate_income + self.deferred_income
    }

    pub fn category(&self, id: &str) -> Option<&CategoryMonth> {
        self.categories.iter().find(|c| c.category_id == id)
    }
}

/// YNAB 4's Quick Budget options for a category, in the order its menu lists them (from the
/// app's strings: "Amount budgeted last month", "Outflows last month", "Average outflows for
/// last {0} months", "Average outflows for last year", "Total scheduled outflows this month",
/// "Balance to 0.00").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuickBudgetPreset {
    LastMonthAllocation,
    LastMonthNetSpending,
    /// Over up to the last three months before this one.
    AverageOutflows,
    /// Over up to the last twelve months before this one.
    AverageOutflowsYear,
    ScheduledOutflows,
    /// Changes the allocation so the category ends the month at zero.
    BalanceToZero,
}

impl QuickBudgetPreset {
    pub const ALL: [QuickBudgetPreset; 6] = [
        QuickBudgetPreset::LastMonthAllocation,
        QuickBudgetPreset::LastMonthNetSpending,
        QuickBudgetPreset::AverageOutflows,
        QuickBudgetPreset::AverageOutflowsYear,
        QuickBudgetPreset::ScheduledOutflows,
        QuickBudgetPreset::BalanceToZero,
    ];

    /// The months an average covers at most.
    pub fn span(self) -> Option<usize> {
        match self {
            QuickBudgetPreset::AverageOutflows => Some(3),
            QuickBudgetPreset::AverageOutflowsYear => Some(12),
            _ => None,
        }
    }

    /// Returns the replacement allocation. Net refunds result in zero.
    pub fn amount(self, budget: &Budget, month: Month, category: &str) -> Option<Money> {
        QuickBudget::new(budget, month).amount(self, category)
    }
}

/// Everything Quick Budget needs for one month, worked out once.
pub struct QuickBudget {
    month: Month,
    /// Month summaries from the budget's first month through `month`.
    months: Vec<MonthSummary>,
    /// Scheduled outflows due in `month`, by category.
    scheduled: HashMap<String, Money>,
}

impl QuickBudget {
    pub fn new(budget: &Budget, month: Month) -> Self {
        let months = compute_months(budget, month);
        let mut scheduled: HashMap<String, Money> = HashMap::new();
        let last_day = month.next().first_day().add_days(-1);
        for schedule in budget
            .scheduled_transactions
            .iter()
            .filter(|s| !s.transaction.header.is_tombstone)
        {
            let due = crate::due_dates(schedule, last_day, 64)
                .into_iter()
                .filter(|date| date.month_of() == month)
                .count() as i64;
            if due == 0 {
                continue;
            }
            let lines: Vec<(Option<&String>, Money)> = match &schedule.transaction.sub_transactions
            {
                Some(subs) if !subs.is_empty() => subs
                    .iter()
                    .filter(|sub| !sub.header.is_tombstone)
                    .map(|sub| (sub.category_id.as_ref(), sub.amount))
                    .collect(),
                _ => vec![(
                    schedule.transaction.category_id.as_ref(),
                    schedule.transaction.amount,
                )],
            };
            for (category, amount) in lines {
                if let (Some(category), true) = (category, amount.milli() < 0) {
                    let total = scheduled.entry(category.clone()).or_insert(Money::ZERO);
                    *total = Money::from_milli(total.milli() - amount.milli() * due);
                }
            }
        }
        QuickBudget {
            month,
            months,
            scheduled,
        }
    }

    fn summary(&self, month: Month) -> Option<&MonthSummary> {
        self.months
            .iter()
            .rev()
            .find(|summary| summary.month == month)
    }

    /// Months before this one that have budget data, newest first, at most `span`.
    fn previous(&self, span: usize) -> Vec<&MonthSummary> {
        self.months
            .iter()
            .rev()
            .filter(|summary| summary.month < self.month)
            .take(span)
            .collect()
    }

    /// How many months an average preset can use (fewer than its span for a young budget).
    pub fn months_available(&self, preset: QuickBudgetPreset) -> usize {
        preset.span().map_or(0, |span| self.previous(span).len())
    }

    /// The allocation the preset suggests, or None when it has nothing to go on.
    pub fn amount(&self, preset: QuickBudgetPreset, category: &str) -> Option<Money> {
        let outflow = |row: Option<&CategoryMonth>| {
            row.map_or(0, |row| row.activity.milli().min(0))
                .checked_neg()
        };
        match preset {
            QuickBudgetPreset::LastMonthAllocation => Some(
                self.summary(self.month.prev())
                    .and_then(|s| s.category(category))
                    .map_or(Money::ZERO, |row| row.budgeted),
            ),
            QuickBudgetPreset::LastMonthNetSpending => outflow(
                self.summary(self.month.prev())
                    .and_then(|s| s.category(category)),
            )
            .map(Money::from_milli),
            QuickBudgetPreset::AverageOutflows | QuickBudgetPreset::AverageOutflowsYear => {
                let months = self.previous(preset.span().unwrap_or(0));
                if months.is_empty() {
                    return None;
                }
                let mut total: i64 = 0;
                for summary in &months {
                    total = total.checked_add(outflow(summary.category(category))?)?;
                }
                Some(Money::from_milli(round_to_cents(
                    total,
                    months.len() as i64,
                )))
            }
            QuickBudgetPreset::ScheduledOutflows => {
                Some(self.scheduled.get(category).copied().unwrap_or(Money::ZERO))
            }
            QuickBudgetPreset::BalanceToZero => {
                let row = self.summary(self.month).and_then(|s| s.category(category));
                let (budgeted, balance) =
                    row.map_or((0, 0), |row| (row.budgeted.milli(), row.balance.milli()));
                budgeted.checked_sub(balance).map(Money::from_milli)
            }
        }
    }

    /// Fills a category from last month's summary, as the month header's Quick Budget does.
    pub fn amount_from(preset: QuickBudgetPreset, last: Option<&CategoryMonth>) -> Option<Money> {
        match preset {
            QuickBudgetPreset::LastMonthAllocation => {
                Some(last.map_or(Money::ZERO, |row| row.budgeted))
            }
            QuickBudgetPreset::LastMonthNetSpending => {
                let activity = last.map_or(Money::ZERO, |row| row.activity);
                activity.milli().min(0).checked_neg().map(Money::from_milli)
            }
            _ => None,
        }
    }
}

/// `total / count` milliunits, rounded half away from zero to whole cents (10 milliunits).
fn round_to_cents(total: i64, count: i64) -> i64 {
    let numerator = total as i128;
    let denominator = count as i128 * 10;
    let quotient = numerator / denominator;
    let rounded = if (numerator % denominator).abs() * 2 >= denominator {
        quotient + numerator.signum()
    } else {
        quotient
    };
    (rounded * 10) as i64
}

/// Per-month inputs gathered from the budget.
#[derive(Default)]
struct Inputs {
    budgeted: BTreeMap<(Month, String), Money>,
    handling: BTreeMap<(Month, String), OverspendingHandling>,
    activity: BTreeMap<(Month, String), Money>,
    immediate: BTreeMap<Month, Money>,
    deferred: BTreeMap<Month, Money>,
    categories: BTreeSet<String>,
    months: BTreeSet<Month>,
}

fn gather(budget: &Budget) -> Inputs {
    let mut inp = Inputs::default();
    let on_budget: HashMap<&str, bool> = budget
        .live_accounts()
        .map(|a| (a.header.entity_id.as_str(), a.on_budget))
        .collect();

    let payee_targets: HashMap<&str, &str> = budget
        .payees
        .iter()
        .filter(|payee| !payee.header.is_tombstone)
        .filter_map(|payee| {
            Some((
                payee.header.entity_id.as_str(),
                payee.target_account_id.as_deref()?,
            ))
        })
        .collect();
    let payee_target = |id: Option<&str>| id.and_then(|id| payee_targets.get(id).copied());

    for mb in budget
        .monthly_budgets
        .iter()
        .filter(|m| !m.header.is_tombstone)
    {
        let month = mb.month();
        for mcb in mb
            .category_budgets()
            .iter()
            .filter(|c| !c.header.is_tombstone)
        {
            let key = (month, mcb.category_id.clone());
            let amount = mcb.budgeted.unwrap_or_default();
            if !amount.is_zero() {
                inp.budgeted.insert(key.clone(), amount);
                inp.months.insert(month);
            }
            if let Some(h) = &mcb.overspending_handling {
                inp.handling.insert(key, h.clone());
            }
            inp.categories.insert(mcb.category_id.clone());
        }
    }

    for t in budget.live_transactions() {
        if !on_budget
            .get(t.account_id.as_str())
            .copied()
            .unwrap_or(false)
        {
            continue;
        }
        let month = t.date.month_of();
        inp.months.insert(month);
        // A split's lines carry the categories; otherwise the transaction itself does.
        let lines: Vec<(Option<&str>, Money, Option<&str>)> = if t.is_split() {
            t.splits()
                .iter()
                .filter(|s| !s.header.is_tombstone)
                .map(|s| {
                    (
                        s.category_id.as_deref(),
                        s.amount,
                        s.target_account_id.as_deref().or_else(|| {
                            payee_target(s.extra.get("payeeId").and_then(|id| id.as_str()))
                        }),
                    )
                })
                .collect()
        } else {
            vec![(
                t.category_id.as_deref(),
                t.amount,
                t.target_account_id
                    .as_deref()
                    .or_else(|| payee_target(t.payee_id.as_deref())),
            )]
        };
        for (category, amount, target) in lines {
            match category {
                Some(ids::IMMEDIATE_INCOME) => *inp.immediate.entry(month).or_default() += amount,
                Some(ids::DEFERRED_INCOME) => {
                    let next = month.next();
                    inp.months.insert(next);
                    *inp.deferred.entry(next).or_default() += amount;
                }
                Some(c) => {
                    *inp.activity.entry((month, c.to_owned())).or_default() += amount;
                    inp.categories.insert(c.to_owned());
                }
                None => {
                    // A transfer between two on-budget accounts moves money, not budget.
                    let to_on_budget =
                        target.is_some_and(|id| on_budget.get(id).copied().unwrap_or(false));
                    if !to_on_budget {
                        *inp.activity
                            .entry((month, UNCATEGORIZED.to_owned()))
                            .or_default() += amount;
                        inp.categories.insert(UNCATEGORIZED.to_owned());
                    }
                }
            }
        }
    }
    inp
}

/// The last month that has a budgeted amount, a transaction or deferred income landing in it.
pub fn latest_data_month(budget: &Budget) -> Option<Month> {
    gather(budget).months.last().copied()
}

/// Computes the budget month by month, from the first month with data through `through`.
/// Returns an empty list if the budget has no data on or before `through`.
///
/// Aggregate transaction and allocation inputs before walking months in sequence.
/// Empty months still carry balances and overspending policy forward, so a later
/// month cannot be calculated from that month's rows alone.
pub fn compute_months(budget: &Budget, through: Month) -> Vec<MonthSummary> {
    let inp = gather(budget);
    let Some(&first) = inp.months.first() else {
        return Vec::new();
    };
    if first > through {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut prev_balance: BTreeMap<&str, Money> = BTreeMap::new();
    let mut prev_handling: BTreeMap<&str, OverspendingHandling> = BTreeMap::new();
    // Handling set before the first month with data still applies: YNAB 4 sets a Pre-YNAB Debt
    // category's arrow in the budget's first month, often years before any transaction.
    for ((month, cat), h) in &inp.handling {
        if *month < first {
            prev_handling.insert(cat.as_str(), h.clone());
        }
    }
    let mut prev_available = Money::ZERO;

    for month in first.through(through) {
        let mut overspent = Money::ZERO;
        let mut categories = Vec::new();
        let (mut total_budgeted, mut total_activity) = (Money::ZERO, Money::ZERO);
        let mut balances = BTreeMap::new();
        let mut handlings = BTreeMap::new();

        for cat in &inp.categories {
            let key = (month, cat.clone());
            let handling = inp
                .handling
                .get(&key)
                .or_else(|| prev_handling.get(cat.as_str()))
                .cloned()
                .unwrap_or(OverspendingHandling::AffectsBuffer);
            let last = prev_balance.get(cat.as_str()).copied().unwrap_or_default();
            let last_handling = prev_handling
                .get(cat.as_str())
                .cloned()
                .unwrap_or(OverspendingHandling::AffectsBuffer);
            let carry_in = if last.is_negative() && last_handling != OverspendingHandling::Confined
            {
                overspent += last;
                Money::ZERO
            } else {
                last
            };
            let budgeted = inp.budgeted.get(&key).copied().unwrap_or_default();
            let activity = inp.activity.get(&key).copied().unwrap_or_default();
            let balance = carry_in + budgeted + activity;
            total_budgeted += budgeted;
            total_activity += activity;
            balances.insert(cat.as_str(), balance);
            handlings.insert(cat.as_str(), handling.clone());
            if !(carry_in.is_zero()
                && budgeted.is_zero()
                && activity.is_zero()
                && balance.is_zero())
            {
                categories.push(CategoryMonth {
                    category_id: cat.clone(),
                    carry_in,
                    budgeted,
                    activity,
                    balance,
                    overspending: handling,
                });
            }
        }

        let immediate = inp.immediate.get(&month).copied().unwrap_or_default();
        let deferred = inp.deferred.get(&month).copied().unwrap_or_default();
        let available = prev_available + overspent + immediate + deferred - total_budgeted;
        out.push(MonthSummary {
            month,
            not_budgeted_last_month: prev_available,
            overspent_last_month: overspent,
            immediate_income: immediate,
            deferred_income: deferred,
            budgeted: total_budgeted,
            activity: total_activity,
            available,
            categories,
        });
        prev_available = available;
        prev_balance = balances;
        prev_handling = handlings;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn budget(v: serde_json::Value) -> Budget {
        serde_json::from_value(v).unwrap()
    }

    fn account(id: &str, on_budget: bool) -> serde_json::Value {
        json!({"entityId": id, "entityType": "account", "accountName": id, "accountType": "Checking", "onBudget": on_budget})
    }

    fn tx(
        id: &str,
        account: &str,
        date: &str,
        amount: f64,
        category: Option<&str>,
    ) -> serde_json::Value {
        json!({"entityId": id, "entityType": "transaction", "accountId": account, "date": date, "amount": amount, "categoryId": category, "cleared": "Cleared"})
    }

    fn mcb(month: &str, cat: &str, budgeted: f64, handling: Option<&str>) -> serde_json::Value {
        json!({"entityId": format!("MCB/{month}/{cat}"), "entityType": "monthlyCategoryBudget", "categoryId": cat,
               "budgeted": budgeted, "overspendingHandling": handling, "parentMonthlyBudgetId": format!("MB/{month}")})
    }

    fn mb(month: &str, cats: Vec<serde_json::Value>) -> serde_json::Value {
        json!({"entityId": format!("MB/{month}"), "entityType": "monthlyBudget", "month": format!("{month}-01"), "monthlySubCategoryBudgets": cats})
    }

    fn m(s: &str) -> Month {
        s.parse().unwrap()
    }

    fn money(v: f64) -> Money {
        Money::from_f64(v)
    }

    #[test]
    fn immediate_income_and_budgeting() {
        let b = budget(json!({
            "accounts": [account("acc", true)],
            "transactions": [tx("t1", "acc", "2020-01-05", 1000.0, Some(ids::IMMEDIATE_INCOME)),
                             tx("t2", "acc", "2020-01-10", -50.0, Some("C1"))],
            "monthlyBudgets": [mb("2020-01", vec![mcb("2020-01", "C1", 200.0, None)])]
        }));
        let months = compute_months(&b, m("2020-02"));
        let jan = &months[0];
        assert_eq!(jan.available, money(800.0));
        assert_eq!(jan.category("C1").unwrap().balance, money(150.0));
        let feb = &months[1];
        assert_eq!(feb.not_budgeted_last_month, money(800.0));
        assert_eq!(feb.category("C1").unwrap().carry_in, money(150.0));
        assert_eq!(feb.available, money(800.0));
    }

    #[test]
    fn deferred_income_lands_next_month() {
        let b = budget(json!({
            "accounts": [account("acc", true)],
            "transactions": [tx("t1", "acc", "2020-01-25", 500.0, Some(ids::DEFERRED_INCOME))]
        }));
        let months = compute_months(&b, m("2020-02"));
        assert_eq!(months[0].income(), Money::ZERO);
        assert_eq!(months[1].deferred_income, money(500.0));
        assert_eq!(months[1].available, money(500.0));
    }

    #[test]
    fn overspending_resets_and_hits_next_month() {
        let b = budget(json!({
            "accounts": [account("acc", true)],
            "transactions": [tx("t1", "acc", "2020-01-10", -80.0, Some("C1"))],
            "monthlyBudgets": [mb("2020-01", vec![mcb("2020-01", "C1", 50.0, None)])]
        }));
        let months = compute_months(&b, m("2020-02"));
        assert_eq!(months[0].category("C1").unwrap().balance, money(-30.0));
        assert_eq!(months[0].available, money(-50.0));
        assert_eq!(months[1].overspent_last_month, money(-30.0));
        assert!(months[1].category("C1").is_none(), "balance reset to zero");
        assert_eq!(months[1].available, money(-80.0));
    }

    #[test]
    fn confined_overspending_carries_in_the_category() {
        let b = budget(json!({
            "accounts": [account("acc", true)],
            "transactions": [tx("t1", "acc", "2020-01-10", -80.0, Some("C1"))],
            "monthlyBudgets": [mb("2020-01", vec![mcb("2020-01", "C1", 50.0, Some("Confined"))])]
        }));
        let months = compute_months(&b, m("2020-03"));
        assert_eq!(months[1].overspent_last_month, Money::ZERO);
        assert_eq!(months[1].category("C1").unwrap().carry_in, money(-30.0));
        // The handling is inherited, so the negative balance keeps carrying.
        assert_eq!(months[2].category("C1").unwrap().carry_in, money(-30.0));
        assert_eq!(months[2].available, money(-50.0));
    }

    #[test]
    fn transfers_and_off_budget_accounts() {
        let b = budget(json!({
            "accounts": [account("a", true), account("b", true), account("off", false)],
            "payees": [{"entityId": "transfer-b", "entityType": "payee", "targetAccountId": "b"}],
            "transactions": [
                {"entityId": "x1", "entityType": "transaction", "accountId": "a", "date": "2020-01-02", "amount": -100, "payeeId": "transfer-b"},
                {"entityId": "x2", "entityType": "transaction", "accountId": "b", "date": "2020-01-02", "amount": 100, "targetAccountId": "a"},
                {"entityId": "x3", "entityType": "transaction", "accountId": "a", "date": "2020-01-03", "amount": -40, "targetAccountId": "off", "categoryId": "C1"},
                {"entityId": "x4", "entityType": "transaction", "accountId": "off", "date": "2020-01-03", "amount": 40, "targetAccountId": "a"},
                {"entityId": "x5", "entityType": "transaction", "accountId": "a", "date": "2020-01-04", "amount": -5}
            ]
        }));
        let jan = &compute_months(&b, m("2020-01"))[0];
        assert_eq!(jan.category("C1").unwrap().activity, money(-40.0));
        assert_eq!(jan.category(UNCATEGORIZED).unwrap().activity, money(-5.0));
        assert_eq!(jan.activity, money(-45.0));
    }

    #[test]
    fn splits_and_tombstones() {
        let b = budget(json!({
            "accounts": [account("acc", true), account("savings", true)],
            "payees": [{"entityId": "transfer", "entityType": "payee", "targetAccountId": "savings"}],
            "transactions": [
                {"entityId": "s", "entityType": "transaction", "accountId": "acc", "date": "2020-01-02", "amount": -45, "categoryId": ids::SPLIT,
                 "subTransactions": [
                    {"entityId": "s1", "entityType": "subTransaction", "parentTransactionId": "s", "amount": -10, "categoryId": "C1"},
                    {"entityId": "s2", "entityType": "subTransaction", "parentTransactionId": "s", "amount": -20, "categoryId": "C2"},
                    {"entityId": "s3", "entityType": "subTransaction", "parentTransactionId": "s", "amount": -15, "payeeId": "transfer"}]},
                {"entityId": "dead", "entityType": "transaction", "accountId": "acc", "date": "2020-01-02", "amount": -999, "categoryId": "C1", "isTombstone": true}
            ]
        }));
        let jan = &compute_months(&b, m("2020-01"))[0];
        assert_eq!(jan.category("C1").unwrap().activity, money(-10.0));
        assert_eq!(jan.category("C2").unwrap().activity, money(-20.0));
        assert!(jan.category(UNCATEGORIZED).is_none());
    }
}
