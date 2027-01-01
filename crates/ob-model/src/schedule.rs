//! When scheduled transactions fall due, as YNAB 4 works it out (checked in Test 47c).
//!
//! A scheduled transaction's `date` is its next due date; YNAB 4 moves it on each time it
//! enters a copy in the register.
//!
//! - Monthly and longer steps go from one due date to the next, falling back to the month's
//!   last day when the month is shorter, so a schedule on the 31st drifts: 31 Aug, 30 Sep,
//!   30 Oct.
//! - Twice a month means two days 15 apart in every month: the 1st and 16th, the 10th and 25th,
//!   the 5th and 20th. `twiceAMonthStartDay` holds the earlier one (1 to 15); a schedule on the
//!   20th is due on the 5th and the 20th.

use crate::{Date, Frequency, ScheduledTransaction};

/// The earlier of a twice-a-month schedule's two days, for a schedule due on `day`.
pub fn twice_a_month_first_day(day: u8) -> u8 {
    if day > 15 {
        day - 15
    } else {
        day
    }
}

/// Due dates of `st` from its next due date through `through`, at most `limit` of them.
pub fn due_dates(st: &ScheduledTransaction, through: Date, limit: usize) -> Vec<Date> {
    let start = st.transaction.date;
    let freq = st.frequency.clone().unwrap_or(Frequency::Once);
    let mut out = Vec::new();
    let days = |n: i64, out: &mut Vec<Date>| {
        let mut d = start;
        while d <= through && out.len() < limit {
            out.push(d);
            d = d.add_days(n);
        }
    };
    let months = |n: i32, out: &mut Vec<Date>| {
        let mut d = start;
        while d <= through && out.len() < limit {
            out.push(d);
            d = d.add_months(n);
        }
    };
    match freq {
        Frequency::Once => {
            if start <= through && limit > 0 {
                out.push(start);
            }
        }
        Frequency::Daily => days(1, &mut out),
        Frequency::Weekly => days(7, &mut out),
        Frequency::EveryOtherWeek => days(14, &mut out),
        Frequency::Every4Weeks => days(28, &mut out),
        Frequency::Monthly => months(1, &mut out),
        Frequency::EveryOtherMonth => months(2, &mut out),
        Frequency::Every3Months => months(3, &mut out),
        Frequency::Every4Months => months(4, &mut out),
        Frequency::TwiceAYear => months(6, &mut out),
        Frequency::Yearly => months(12, &mut out),
        Frequency::EveryOtherYear => months(24, &mut out),
        Frequency::TwiceAMonth => {
            let first = st
                .twice_a_month_start_day
                .and_then(|d| u8::try_from(d).ok())
                .filter(|d| (1..=15).contains(d))
                .unwrap_or_else(|| twice_a_month_first_day(start.day));
            let mut k = 0;
            'months: loop {
                for day in [first, first + 15] {
                    let d = start.add_months_on_day(k, day);
                    if d > through || out.len() >= limit {
                        break 'months;
                    }
                    if d >= start && out.last() != Some(&d) {
                        out.push(d);
                    }
                }
                k += 1;
            }
        }
        Frequency::Other(_) => {}
    }
    out
}
