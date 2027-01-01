//! Dates and money as YNAB 4 shows them, from the budget's own locale settings
//! (`budgetMetaData.dateLocale` and `currencyLocale`, e.g. "en_GB").
//!
//! Seen in YNAB 4 with en_GB: dates "01/10/26"; amounts in the register "1,000.00" with no
//! symbol; totals "£2,858.18" and "-£20.15". Other locales follow their usual conventions; only
//! en_GB has been checked against YNAB 4 so far.

use ob_model::{Budget, Date, Money};

pub fn currencies() -> impl Iterator<Item = [&'static str; 5]> {
    include_str!("currencies.tsv").lines().filter_map(|line| {
        let mut fields = line.split('\t');
        Some([
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
        ])
    })
}

pub fn currency_for_locale(locale: &str) -> Option<&'static str> {
    let region = locale.split('_').nth(1)?;
    include_str!("currency_regions.tsv")
        .lines()
        .find_map(|line| {
            let (key, currency) = line.split_once('\t')?;
            (region == key).then_some(currency)
        })
}

/// The order YNAB 4 writes a date's parts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrder {
    DayMonthYear,
    MonthDayYear,
    YearMonthDay,
}

/// How to show dates and money for one budget.
#[derive(Debug, Clone, PartialEq)]
pub struct Formats {
    pub date_order: DateOrder,
    /// The currency symbol, and whether it goes after the amount.
    pub symbol: String,
    pub symbol_after: bool,
    pub decimal: char,
    pub group: char,
    pub precision: u32,
}

impl Default for Formats {
    fn default() -> Self {
        Formats::for_locales("en_GB", "en_GB")
    }
}

impl Formats {
    pub fn for_budget(b: &Budget) -> Self {
        let meta = b.budget_meta_data.as_ref();
        let date = meta
            .and_then(|m| m.date_locale.as_deref())
            .unwrap_or("en_US");
        let currency = meta
            .and_then(|m| m.currency_locale.as_deref())
            .unwrap_or("en_US");
        let iso = meta.and_then(|m| m.currency_iso_symbol.as_deref());
        Formats::for_settings(date, currency, iso)
    }

    pub fn for_settings(date: &str, number: &str, code: Option<&str>) -> Self {
        let mut format = Self::for_locales(date, number);
        if let Some(code) = code.filter(|code| !code.is_empty()) {
            let entry = currencies().find(|entry| entry[0] == code);
            format.precision = entry
                .and_then(|entry| entry[4].parse::<u32>().ok())
                .unwrap_or(2)
                .min(3);
            let symbol = entry.map_or(code, |entry| entry[3]);
            format.symbol = if !format.symbol_after && symbol.chars().all(char::is_alphabetic) {
                format!("{symbol} ")
            } else {
                symbol.into()
            };
        }
        format
    }

    pub fn for_locales(date_locale: &str, currency_locale: &str) -> Self {
        let date_order = match date_locale {
            "en_US" | "es_US" | "en_PH" | "fil_PH" => DateOrder::MonthDayYear,
            "ja_JP" | "zh_CN" | "zh_TW" | "ko_KR" | "hu_HU" | "sv_SE" | "lt_LT" => {
                DateOrder::YearMonthDay
            }
            _ => DateOrder::DayMonthYear,
        };
        let country = currency_locale.split('_').nth(1).unwrap_or("");
        let lang = currency_locale.split('_').next().unwrap_or("");
        let (symbol, after) = match country {
            "GB" => ("£", false),
            // 029: English (Caribbean), which YNAB 4 shows with "$" (Test 52).
            "US" | "CA" | "AU" | "NZ" | "SG" | "HK" | "MX" | "029" => ("$", false),
            "JP" => ("¥", false),
            "IN" => ("₹", false),
            "CH" => ("CHF ", false),
            "DE" | "FR" | "ES" | "IT" | "NL" | "BE" | "AT" | "PT" | "FI" | "IE" | "GR" => {
                ("€", country != "IE" && country != "NL")
            }
            "SE" | "NO" | "DK" => ("kr", true),
            _ => ("", false),
        };
        // Languages that write 1.234,56.
        let comma = matches!(lang, "de" | "es" | "it" | "nl" | "pt" | "da" | "id" | "tr")
            || matches!(lang, "fr" | "sv" | "nb" | "fi" | "ru" | "pl" | "cs");
        let space_group = matches!(lang, "fr" | "sv" | "nb" | "fi" | "ru" | "pl" | "cs");
        Formats {
            date_order,
            precision: 2,
            symbol: symbol.into(),
            symbol_after: after,
            decimal: if comma { ',' } else { '.' },
            group: if space_group {
                '\u{a0}'
            } else if comma {
                '.'
            } else {
                ','
            },
        }
    }

    /// "01/10/26".
    pub fn date(&self, d: Date) -> String {
        let (y, m, day) = (d.year % 100, d.month, d.day);
        match self.date_order {
            DateOrder::DayMonthYear => format!("{day:02}/{m:02}/{y:02}"),
            DateOrder::MonthDayYear => format!("{m:02}/{day:02}/{y:02}"),
            DateOrder::YearMonthDay => format!("{y:02}/{m:02}/{day:02}"),
        }
    }

    /// Reads a date typed in this budget's order ("27/11/26", "27/11/2026", "27/11"), or as
    /// 2026-11-27. `today` supplies a missing year.
    pub fn parse_date(&self, text: &str, today: Date) -> Option<Date> {
        let t = text.trim();
        if let Ok(d) = t.parse::<Date>() {
            return Some(d);
        }
        let parts: Vec<&str> = t.split(['/', '.', '-']).map(str::trim).collect();
        let num = |s: &str| s.parse::<i32>().ok();
        let year = |y: i32| if y < 100 { 2000 + y } else { y };
        let (y, m, d) = match (self.date_order, parts.as_slice()) {
            (DateOrder::DayMonthYear, [d, m]) => (today.year, num(m)?, num(d)?),
            (DateOrder::DayMonthYear, [d, m, y]) => (year(num(y)?), num(m)?, num(d)?),
            (DateOrder::MonthDayYear, [m, d]) => (today.year, num(m)?, num(d)?),
            (DateOrder::MonthDayYear, [m, d, y]) => (year(num(y)?), num(m)?, num(d)?),
            (DateOrder::YearMonthDay, [m, d]) => (today.year, num(m)?, num(d)?),
            (DateOrder::YearMonthDay, [y, m, d]) => (year(num(y)?), num(m)?, num(d)?),
            _ => return None,
        };
        Date::new(y, u8::try_from(m).ok()?, u8::try_from(d).ok()?).ok()
    }

    /// "1,000.00" (no sign: the register puts outflows and inflows in their own columns).
    pub fn amount(&self, m: Money) -> String {
        let unit = 10_u64.pow(self.precision);
        let divisor = 1000 / unit;
        let minor = (m.milli().unsigned_abs() + divisor / 2) / divisor;
        let digits = (minor / unit).to_string();
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(self.group);
            }
            out.push(c);
        }
        if self.precision == 0 {
            out
        } else {
            format!(
                "{out}{}{:0width$}",
                self.decimal,
                minor % unit,
                width = self.precision as usize
            )
        }
    }

    pub fn parse_amount(&self, value: &str) -> Result<Money, ob_model::money::MoneyError> {
        value
            .trim()
            .replace(self.group, "")
            .replace(self.decimal, ".")
            .parse()
    }

    /// "-1,000.00": an amount with its sign, no symbol (account balances in the sidebar).
    pub fn signed(&self, m: Money) -> String {
        format!(
            "{}{}",
            if m.is_negative() { "-" } else { "" },
            self.amount(m)
        )
    }

    /// "£2,858.18", "-£20.15": a total.
    pub fn money(&self, m: Money) -> String {
        let sign = if m.is_negative() { "-" } else { "" };
        if self.symbol_after {
            format!("{sign}{} {}", self.amount(m), self.symbol)
        } else {
            format!("{sign}{}{}", self.symbol, self.amount(m))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn currency_precision_is_independent_of_number_and_date_formats() {
        let amount = Money::from_milli(1_234_567);
        let date = Date::new(2026, 11, 28).unwrap();
        let f = Formats::for_settings("en_US", "de_DE", Some("GBP"));
        assert_eq!(f.money(amount), "1.234,57 £");
        assert_eq!(f.date(date), "11/28/26");
        assert_eq!(f.parse_amount("1.234,567").unwrap(), amount);
        assert_eq!(
            Formats::for_settings("en_GB", "en_US", Some("JPY")).money(amount),
            "¥1,235"
        );
        assert_eq!(
            Formats::for_settings("en_GB", "en_US", Some("BHD")).amount(amount),
            "1,234.567"
        );
        assert_eq!(currency_for_locale("en_ZW"), Some("ZWG"));
        assert_eq!(currencies().count(), 143);
    }

    #[test]
    fn as_ynab_shows_them() {
        let f = Formats::for_locales("en_GB", "en_GB");
        let m = |s: &str| s.parse::<Money>().unwrap();
        assert_eq!(f.date(Date::new(2026, 10, 1).unwrap()), "01/10/26");
        assert_eq!(f.amount(m("-1000")), "1,000.00");
        assert_eq!(f.signed(m("-500")), "-500.00");
        assert_eq!(f.money(m("2858.18")), "£2,858.18");
        assert_eq!(f.money(m("-20.15")), "-£20.15");
        let us = Formats::for_locales("en_US", "en_US");
        assert_eq!(us.date(Date::new(2026, 10, 1).unwrap()), "10/01/26");
        assert_eq!(us.money(m("1234.5")), "$1,234.50");
        let today = Date::new(2026, 11, 27).unwrap();
        assert_eq!(f.parse_date("01/10/26", today), Date::new(2026, 10, 1).ok());
        assert_eq!(f.parse_date("1/10", today), Date::new(2026, 10, 1).ok());
        assert_eq!(
            f.parse_date("2026-10-01", today),
            Date::new(2026, 10, 1).ok()
        );
        assert_eq!(
            us.parse_date("10/01/2026", today),
            Date::new(2026, 10, 1).ok()
        );
        assert_eq!(f.parse_date("31/02/26", today), None);
    }
}
