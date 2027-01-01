//! Money stored as an integer number of milliunits (1/1000 of the currency unit).
//!
//! YNAB 4 writes amounts as JSON numbers (IEEE doubles), e.g. `10`, `-300`, `12.34`.
//! Keeping them as integers internally means totals never drift; they are rounded
//! once on the way in and written back as plain decimal numbers.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Money(i64);

impl Money {
    pub const ZERO: Money = Money(0);

    pub const fn from_milli(milli: i64) -> Self {
        Money(milli)
    }

    pub const fn milli(self) -> i64 {
        self.0
    }

    /// Converts a YNAB JSON number to milliunits, rounding half away from zero.
    pub fn from_f64(value: f64) -> Self {
        Money((value * 1000.0).round() as i64)
    }

    pub fn to_f64(self) -> f64 {
        self.0 as f64 / 1000.0
    }

    pub fn is_negative(self) -> bool {
        self.0 < 0
    }

    pub fn is_positive(self) -> bool {
        self.0 > 0
    }

    pub fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub fn min(self, other: Money) -> Money {
        Money(self.0.min(other.0))
    }

    pub fn max(self, other: Money) -> Money {
        Money(self.0.max(other.0))
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid amount {0:?}: use a number like -12.50 (at most 3 decimal places)")]
pub struct MoneyError(pub String);

impl FromStr for Money {
    type Err = MoneyError;
    /// Parses a plain decimal such as `-12.50`, `500` or `+0.125`, exactly (no floating point).
    fn from_str(s: &str) -> Result<Self, MoneyError> {
        let err = || MoneyError(s.to_string());
        let t = s.trim();
        let (neg, digits) = match t.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, t.strip_prefix('+').unwrap_or(t)),
        };
        let (units, frac) = digits.split_once('.').unwrap_or((digits, ""));
        if units.is_empty() && frac.is_empty() || frac.len() > 3 {
            return Err(err());
        }
        if !units
            .chars()
            .chain(frac.chars())
            .all(|c| c.is_ascii_digit())
        {
            return Err(err());
        }
        let units: i64 = if units.is_empty() {
            0
        } else {
            units.parse().map_err(|_| err())?
        };
        let frac_milli: i64 = format!("{frac:0<3}").parse().map_err(|_| err())?;
        let milli = units
            .checked_mul(1000)
            .and_then(|u| u.checked_add(frac_milli))
            .ok_or_else(err)?;
        Ok(Money(if neg { -milli } else { milli }))
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, rhs: Money) -> Money {
        Money(self.0 + rhs.0)
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, rhs: Money) {
        self.0 += rhs.0;
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Money) -> Money {
        Money(self.0 - rhs.0)
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, rhs: Money) {
        self.0 -= rhs.0;
    }
}

impl Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        Money(-self.0)
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Money {
        iter.fold(Money::ZERO, Add::add)
    }
}

impl fmt::Display for Money {
    /// Plain decimal with two places, e.g. `-1234.50`. Locale formatting belongs in the UI.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let units = abs / 1000;
        let milli = abs % 1000;
        let text = if milli.is_multiple_of(10) {
            format!("{sign}{units}.{:02}", milli / 10)
        } else {
            format!("{sign}{units}.{milli:03}")
        };
        // pad() honours width and alignment, so `{:>12}` works in tables.
        f.pad(&text)
    }
}

impl Serialize for Money {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0 % 1000 == 0 {
            s.serialize_i64(self.0 / 1000)
        } else {
            s.serialize_f64(self.to_f64())
        }
    }
}

impl<'de> Deserialize<'de> for Money {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = f64::deserialize(d)?;
        Ok(Money::from_f64(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_rounds() {
        assert_eq!(Money::from_f64(10.0).milli(), 10_000);
        assert_eq!(Money::from_f64(-300.0).milli(), -300_000);
        assert_eq!(Money::from_f64(0.1 + 0.2).milli(), 300);
        assert_eq!(Money::from_f64(12.345).milli(), 12_345);
    }

    #[test]
    fn displays() {
        assert_eq!(Money::from_milli(-1_234_500).to_string(), "-1234.50");
        assert_eq!(Money::from_milli(5).to_string(), "0.005");
        assert_eq!(Money::ZERO.to_string(), "0.00");
        assert_eq!(format!("{:>8}", Money::from_milli(1_500)), "    1.50");
    }

    #[test]
    fn parses_text_exactly() {
        assert_eq!("-12.50".parse::<Money>().unwrap().milli(), -12_500);
        assert_eq!("500".parse::<Money>().unwrap().milli(), 500_000);
        assert_eq!("+0.125".parse::<Money>().unwrap().milli(), 125);
        assert_eq!(".5".parse::<Money>().unwrap().milli(), 500);
        for bad in ["", "-", "1.2345", "12a", "1,000", "."] {
            assert!(bad.parse::<Money>().is_err(), "{bad}");
        }
    }

    #[test]
    fn serde_round_trip() {
        let m: Money = serde_json::from_str("-300").unwrap();
        assert_eq!(serde_json::to_string(&m).unwrap(), "-300");
        let m: Money = serde_json::from_str("12.34").unwrap();
        assert_eq!(serde_json::to_string(&m).unwrap(), "12.34");
    }
}
