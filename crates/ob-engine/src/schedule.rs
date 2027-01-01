//! When scheduled transactions fall due.
//!
//! A scheduled transaction's `date` is its next due date; YNAB 4 moves it on each time it
//! enters a copy in the register. Months are counted from that date's day, falling back to
//! the month's last day when the month is shorter.
//!
//! Twice a month is provisional until checked in YNAB 4: due on the scheduled day and on
//! `twiceAMonthStartDay` (or the last day of the month when that is missing).

pub use ob_model::due_dates;
use ob_model::{Budget, Date, Money};

/// One upcoming copy of a scheduled transaction.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub scheduled_id: String,
    pub date: Date,
    pub account_id: String,
    pub amount: Money,
    pub payee_id: Option<String>,
    pub category_id: Option<String>,
    pub memo: Option<String>,
}

/// Every live scheduled transaction's copies due from today's next due dates through `through`,
/// in date order (at most `per_schedule` each).
pub fn upcoming(budget: &Budget, through: Date, per_schedule: usize) -> Vec<Occurrence> {
    let mut out: Vec<Occurrence> = budget
        .scheduled_transactions
        .iter()
        .filter(|s| !s.transaction.header.is_tombstone)
        .filter(|s| {
            budget
                .account(&s.transaction.account_id)
                .is_some_and(|a| !a.header.is_tombstone)
        })
        .flat_map(|s| {
            due_dates(s, through, per_schedule)
                .into_iter()
                .map(move |date| Occurrence {
                    scheduled_id: s.transaction.header.entity_id.clone(),
                    date,
                    account_id: s.transaction.account_id.clone(),
                    amount: s.transaction.amount,
                    payee_id: s.transaction.payee_id.clone(),
                    category_id: s.transaction.category_id.clone(),
                    memo: s.transaction.memo.clone(),
                })
        })
        .collect();
    out.sort_by(|a, b| (a.date, &a.scheduled_id).cmp(&(b.date, &b.scheduled_id)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_model::ScheduledTransaction;
    use serde_json::json;

    fn sched(date: &str, freq: &str, twice: Option<i64>) -> ScheduledTransaction {
        serde_json::from_value(json!({
            "entityId": "S", "entityType": "scheduledTransaction", "entityVersion": "A-1",
            "accountId": "X", "date": date, "amount": -10, "frequency": freq,
            "twiceAMonthStartDay": twice
        }))
        .unwrap()
    }

    fn dates(st: &ScheduledTransaction, through: &str) -> Vec<String> {
        due_dates(st, through.parse().unwrap(), 100)
            .iter()
            .map(|d| d.to_string())
            .collect()
    }

    #[test]
    fn frequencies() {
        assert_eq!(
            dates(&sched("2026-11-27", "Weekly", None), "2026-12-15"),
            ["2026-11-27", "2026-12-04", "2026-12-11"]
        );
        // Monthly drifts from one due date to the next (seen in YNAB 4: 31 Aug, 30 Sep, 30 Oct).
        assert_eq!(
            dates(&sched("2026-08-31", "Monthly", None), "2026-11-30"),
            ["2026-08-31", "2026-09-30", "2026-10-30", "2026-11-30"]
        );
        assert_eq!(
            dates(&sched("2026-12-01", "Every3Months", None), "2027-12-31"),
            [
                "2026-12-01",
                "2027-03-01",
                "2027-06-01",
                "2027-09-01",
                "2027-12-01"
            ]
        );
        assert_eq!(
            dates(&sched("2026-12-01", "Once", None), "2027-12-31"),
            ["2026-12-01"]
        );
        assert_eq!(
            dates(&sched("2026-12-01", "Once", None), "2026-11-30"),
            Vec::<String>::new()
        );
        assert_eq!(
            dates(&sched("2026-11-26", "Every4Weeks", None), "2027-01-31"),
            ["2026-11-26", "2026-12-24", "2027-01-21"]
        );
        // Twice a month: two days 15 apart (seen in YNAB 4 for the 1st, 10th and 20th).
        assert_eq!(
            dates(&sched("2026-10-01", "TwiceAMonth", Some(1)), "2026-11-27"),
            ["2026-10-01", "2026-10-16", "2026-11-01", "2026-11-16"]
        );
        assert_eq!(
            dates(&sched("2026-10-10", "TwiceAMonth", Some(10)), "2026-11-27"),
            ["2026-10-10", "2026-10-25", "2026-11-10", "2026-11-25"]
        );
        assert_eq!(
            dates(&sched("2026-10-20", "TwiceAMonth", Some(20)), "2026-12-05"),
            ["2026-10-20", "2026-11-05", "2026-11-20", "2026-12-05"]
        );
        assert_eq!(
            dates(&sched("2026-12-15", "TwiceAMonth", Some(15)), "2027-01-31"),
            ["2026-12-15", "2026-12-30", "2027-01-15", "2027-01-30"]
        );
    }
}
