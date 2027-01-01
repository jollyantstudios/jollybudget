//! Calendar dates without time or time zone (YNAB writes `"2016-09-11"`), and months.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid date: {0:?}")]
pub struct DateError(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Date {
    pub fn new(year: i32, month: u8, day: u8) -> Result<Self, DateError> {
        let d = Date { year, month, day };
        if (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month) {
            Ok(d)
        } else {
            Err(DateError(format!("{year}-{month}-{day}")))
        }
    }

    pub fn month_of(self) -> Month {
        Month {
            year: self.year,
            month: self.month,
        }
    }

    /// Days since 1970-01-01 (negative before).
    pub fn to_days(self) -> i64 {
        // Howard Hinnant's days_from_civil.
        let (y, m, d) = (self.year as i64, self.month as i64, self.day as i64);
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date `days` days after 1970-01-01.
    pub fn from_days(days: i64) -> Date {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
        Date { year, month, day }
    }

    pub fn add_days(self, n: i64) -> Date {
        Date::from_days(self.to_days() + n)
    }

    /// The same day `n` months later, or the last day of that month if it is shorter.
    pub fn add_months(self, n: i32) -> Date {
        self.add_months_on_day(n, self.day)
    }

    /// Day `day` of the month `n` months later, or that month's last day if it is shorter.
    pub fn add_months_on_day(self, n: i32, day: u8) -> Date {
        let total = self.year * 12 + (self.month as i32 - 1) + n;
        let (year, month) = (total.div_euclid(12), (total.rem_euclid(12) + 1) as u8);
        Date {
            year,
            month,
            day: day.min(days_in_month(year, month)),
        }
    }

    /// The last day of this date's month.
    pub fn last_of_month(self) -> u8 {
        days_in_month(self.year, self.month)
    }
}

impl FromStr for Date {
    type Err = DateError;
    fn from_str(s: &str) -> Result<Self, DateError> {
        let err = || DateError(s.to_string());
        let mut parts = s.splitn(3, '-');
        let y = parts.next().and_then(|p| p.parse().ok()).ok_or_else(err)?;
        let m = parts.next().and_then(|p| p.parse().ok()).ok_or_else(err)?;
        let d = parts.next().and_then(|p| p.parse().ok()).ok_or_else(err)?;
        Date::new(y, m, d).map_err(|_| err())
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&format!(
            "{:04}-{:02}-{:02}",
            self.year, self.month, self.day
        ))
    }
}

impl Serialize for Date {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Date {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// A calendar month, the unit of budgeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month {
    pub year: i32,
    pub month: u8,
}

impl Month {
    pub fn new(year: i32, month: u8) -> Result<Self, DateError> {
        if (1..=12).contains(&month) {
            Ok(Month { year, month })
        } else {
            Err(DateError(format!("{year}-{month}")))
        }
    }

    pub fn next(self) -> Month {
        if self.month == 12 {
            Month {
                year: self.year + 1,
                month: 1,
            }
        } else {
            Month {
                year: self.year,
                month: self.month + 1,
            }
        }
    }

    pub fn prev(self) -> Month {
        if self.month == 1 {
            Month {
                year: self.year - 1,
                month: 12,
            }
        } else {
            Month {
                year: self.year,
                month: self.month - 1,
            }
        }
    }

    pub fn first_day(self) -> Date {
        Date {
            year: self.year,
            month: self.month,
            day: 1,
        }
    }

    /// Iterates months from `self` to `last`, both included.
    pub fn through(self, last: Month) -> impl Iterator<Item = Month> {
        std::iter::successors(Some(self), move |m| (*m < last).then(|| m.next()))
    }
}

impl FromStr for Month {
    type Err = DateError;
    /// Accepts `2016-09` and `2016-09-01` (the form used in monthlyBudget.month).
    fn from_str(s: &str) -> Result<Self, DateError> {
        let err = || DateError(s.to_string());
        let mut parts = s.split('-');
        let y = parts.next().and_then(|p| p.parse().ok()).ok_or_else(err)?;
        let m = parts.next().and_then(|p| p.parse().ok()).ok_or_else(err)?;
        Month::new(y, m).map_err(|_| err())
    }
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&format!("{:04}-{:02}", self.year, self.month))
    }
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dates_and_months() {
        let d: Date = "2016-09-11".parse().unwrap();
        assert_eq!(d.month_of().to_string(), "2016-09");
        assert!("2016-02-30".parse::<Date>().is_err());
        assert!("2016-02-29".parse::<Date>().is_ok());
        let m: Month = "2016-09-01".parse().unwrap();
        assert_eq!(m, Month::new(2016, 9).unwrap());
    }

    #[test]
    fn month_arithmetic() {
        let dec = Month::new(2016, 12).unwrap();
        assert_eq!(dec.next().to_string(), "2017-01");
        assert_eq!(dec.next().prev(), dec);
        let months: Vec<_> = Month::new(2016, 11)
            .unwrap()
            .through(Month::new(2017, 2).unwrap())
            .collect();
        assert_eq!(months.len(), 4);
    }

    #[test]
    fn day_arithmetic() {
        let d: Date = "2026-11-26".parse().unwrap();
        assert_eq!(Date::from_days(0).to_string(), "1970-01-01");
        assert_eq!(Date::from_days(d.to_days()), d);
        assert_eq!(d.add_days(7).to_string(), "2026-12-03");
        assert_eq!(d.add_days(-366).to_string(), "2025-11-25");
        let jan31: Date = "2027-01-31".parse().unwrap();
        assert_eq!(jan31.add_months(1).to_string(), "2027-02-28");
        assert_eq!(jan31.add_months(13).to_string(), "2028-02-29");
        assert_eq!(jan31.add_months(-2).to_string(), "2026-11-30");
        for n in -800_000..800_000i64 {
            if n % 997 == 0 {
                assert_eq!(Date::from_days(n).to_days(), n);
            }
        }
    }
}
