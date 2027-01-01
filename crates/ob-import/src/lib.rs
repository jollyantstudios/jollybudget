//! Reads bank files for importing, the three kinds YNAB 4 imports: OFX/QFX ("recommended"),
//! QIF ("supported") and CSV ("advanced users only").
//!
//! This crate only reads files into [`ImportFile`]; matching and saving are in `ob-format`.

mod csv;
mod dates;
mod ofx;
mod qif;

pub use dates::{parse_with, DateFormat};
use ob_model::{Date, Money};

/// What went wrong reading a file.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum Error {
    #[error("not a file Jolly Budget can import (expected OFX, QFX, QIF or CSV)")]
    UnknownFormat,
    #[error("line {line}: {message}")]
    Parse { line: usize, message: String },
    #[error("no date format fits every date in the file")]
    NoDateFormat,
}

/// Which kind of file it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ofx,
    Qif,
    Csv,
}

/// One transaction as the bank gave it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportTransaction {
    /// As written in the file, until a date format is chosen (QIF and CSV).
    pub date_text: String,
    /// The date, once known (always for OFX).
    pub date: Option<Date>,
    pub amount: Money,
    pub payee: Option<String>,
    pub memo: Option<String>,
    pub check_number: Option<String>,
    /// The bank's own ID for the transaction (OFX `FITID`).
    pub fitid: Option<String>,
    /// A category named in the file (QIF `L`, CSV "Category").
    pub category: Option<String>,
    /// Cleared or reconciled at the bank (QIF `C`).
    pub cleared: bool,
    pub splits: Vec<ImportSplit>,
}

/// A split line (QIF `S`/`E`/`$`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportSplit {
    pub category: Option<String>,
    pub memo: Option<String>,
    pub amount: Money,
}

/// One account's transactions in a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportAccount {
    /// The financial institution's ID (OFX `FID`).
    pub fid: Option<String>,
    /// Bank or branch ID (OFX `BANKID`).
    pub bank_id: Option<String>,
    /// The account number (OFX `ACCTID`).
    pub account_id: Option<String>,
    /// OFX `ACCTTYPE` (CHECKING, SAVINGS, CREDITLINE…), "CREDITCARD", or the QIF `!Type`.
    pub account_type: Option<String>,
    /// The account's name in the file, if it has one (QIF `!Account`).
    pub name: Option<String>,
    pub transactions: Vec<ImportTransaction>,
}

/// A whole bank file.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportFile {
    pub kind: Kind,
    pub accounts: Vec<ImportAccount>,
}

impl ImportFile {
    /// Reads a file, choosing the reader from its contents (falling back to the extension).
    pub fn parse(text: &str, file_name: Option<&str>) -> Result<ImportFile, Error> {
        let text = text.trim_start_matches('\u{feff}');
        let head: String = text
            .chars()
            .take(2000)
            .collect::<String>()
            .to_ascii_uppercase();
        let ext = file_name
            .and_then(|f| f.rsplit_once('.'))
            .map(|(_, e)| e.to_ascii_lowercase());
        let kind = if head.contains("<OFX") || head.contains("OFXHEADER") {
            Kind::Ofx
        } else if head.trim_start().starts_with("!TYPE")
            || head.trim_start().starts_with("!ACCOUNT")
            || head.trim_start().starts_with("!OPTION")
        {
            Kind::Qif
        } else {
            match ext.as_deref() {
                Some("ofx" | "qfx") => Kind::Ofx,
                Some("qif") => Kind::Qif,
                Some("csv") => Kind::Csv,
                _ if text.lines().next().is_some_and(|l| l.contains(',')) => Kind::Csv,
                _ => return Err(Error::UnknownFormat),
            }
        };
        let accounts = match kind {
            Kind::Ofx => ofx::parse(text)?,
            Kind::Qif => qif::parse(text)?,
            Kind::Csv => csv::parse(text)?,
        };
        Ok(ImportFile { kind, accounts })
    }

    /// Date formats that read every undated transaction in the file (QIF and CSV), in YNAB 4's
    /// order of preference. Empty if the file has no such dates (OFX).
    pub fn date_formats(&self) -> Vec<DateFormat> {
        let texts: Vec<&str> = self
            .accounts
            .iter()
            .flat_map(|a| &a.transactions)
            .filter(|t| t.date.is_none())
            .map(|t| t.date_text.as_str())
            .collect();
        if texts.is_empty() {
            return Vec::new();
        }
        DateFormat::ALL
            .iter()
            .copied()
            .filter(|f| texts.iter().all(|t| parse_with(t, *f).is_some()))
            .collect()
    }

    /// Reads every date with `format`.
    pub fn apply_date_format(&mut self, format: DateFormat) -> Result<(), Error> {
        for t in self.accounts.iter_mut().flat_map(|a| &mut a.transactions) {
            if t.date.is_none() {
                t.date = Some(parse_with(&t.date_text, format).ok_or(Error::NoDateFormat)?);
            }
        }
        Ok(())
    }
}

/// Parses an amount as banks write it: "-1,234.56", "1234.5", "(12.00)", "£3.10", "1.234,56".
pub(crate) fn parse_amount(s: &str) -> Option<Money> {
    let mut t: String = s.trim().chars().filter(|c| !c.is_whitespace()).collect();
    let mut negative = false;
    if t.starts_with('(') && t.ends_with(')') {
        negative = true;
        t = t[1..t.len() - 1].to_string();
    }
    if let Some(rest) = t.strip_prefix('-') {
        negative = !negative;
        t = rest.to_string();
    } else if let Some(rest) = t.strip_prefix('+') {
        t = rest.to_string();
    }
    if let Some(rest) = t.strip_suffix('-') {
        negative = !negative;
        t = rest.to_string();
    }
    let t: String = t
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    if t.is_empty() {
        return None;
    }
    // The last of '.' or ',' followed by 1-2 (or 3 if it's the only separator and not grouping)
    // digits is the decimal point; the others group thousands.
    let last = t.rfind(['.', ',']);
    let normalized = match last {
        Some(i) => {
            let decimals = &t[i + 1..];
            let sep = t.as_bytes()[i] as char;
            let is_decimal = decimals.len() <= 2
                || (decimals.len() == 3 && t.matches(sep).count() == 1 && sep == '.');
            if is_decimal {
                let int: String = t[..i].chars().filter(char::is_ascii_digit).collect();
                format!("{}.{decimals}", if int.is_empty() { "0" } else { &int })
            } else {
                t.chars().filter(char::is_ascii_digit).collect()
            }
        }
        None => t,
    };
    let m: Money = normalized.parse().ok()?;
    Some(if negative { -m } else { m })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts() {
        let m = |s: &str| s.parse::<Money>().unwrap();
        assert_eq!(parse_amount("-1,234.56"), Some(m("-1234.56")));
        assert_eq!(parse_amount("1.234,56"), Some(m("1234.56")));
        assert_eq!(parse_amount("(12.00)"), Some(m("-12")));
        assert_eq!(parse_amount("£3.10"), Some(m("3.1")));
        assert_eq!(parse_amount("1,000"), Some(m("1000")));
        assert_eq!(parse_amount("12-"), Some(m("-12")));
        assert_eq!(parse_amount("0.125"), Some(m("0.125")));
        assert_eq!(parse_amount(""), None);
    }
}
