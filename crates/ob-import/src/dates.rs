//! Dates in QIF and CSV files, which say nothing about their format. YNAB 4 asks which of the
//! formats that read every date in the file to use (MM/DD/YYYY, DD/MM/YYYY, YYYY/MM/DD and their
//! two-digit-year forms); any separator is accepted, as are Quicken's `1/ 2'03` dates.

use ob_model::Date;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateFormat {
    /// MM/DD/YYYY (and MM/DD/YY)
    MonthDayYear,
    /// DD/MM/YYYY (and DD/MM/YY)
    DayMonthYear,
    /// YYYY/MM/DD (and YY/MM/DD)
    YearMonthDay,
}

impl DateFormat {
    pub const ALL: [DateFormat; 3] = [
        DateFormat::MonthDayYear,
        DateFormat::DayMonthYear,
        DateFormat::YearMonthDay,
    ];

    /// How YNAB 4 names it.
    pub fn label(self) -> &'static str {
        match self {
            DateFormat::MonthDayYear => "MM/DD/YYYY",
            DateFormat::DayMonthYear => "DD/MM/YYYY",
            DateFormat::YearMonthDay => "YYYY/MM/DD",
        }
    }

    pub fn from_label(s: &str) -> Option<DateFormat> {
        let s = s.to_ascii_uppercase().replace(['-', '.'], "/");
        DateFormat::ALL
            .into_iter()
            .find(|f| f.label() == s || f.label().replace("YYYY", "YY") == s)
    }
}

fn year(n: u32, digits: usize, apostrophe: bool) -> i32 {
    match digits {
        4 => n as i32,
        _ if apostrophe => 2000 + n as i32,
        _ if n < 50 => 2000 + n as i32,
        _ => 1900 + n as i32,
    }
}

/// Reads `text` as `format`; `None` if it doesn't fit.
pub fn parse_with(text: &str, format: DateFormat) -> Option<Date> {
    let t = text.trim();
    let apostrophe = t.contains('\'');
    let parts: Vec<&str> = t
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .collect();
    let (a, b, c) = match parts.as_slice() {
        [a, b, c] => (*a, *b, *c),
        // Compact forms: YYYYMMDD, DDMMYYYY, MMDDYYYY.
        [one] if one.len() == 8 => match format {
            DateFormat::YearMonthDay => (&one[..4], &one[4..6], &one[6..]),
            _ => (&one[..2], &one[2..4], &one[4..]),
        },
        _ => return None,
    };
    let n = |s: &str| s.parse::<u32>().ok();
    let (y, m, d) = match format {
        DateFormat::MonthDayYear => (year(n(c)?, c.len(), apostrophe), n(a)?, n(b)?),
        DateFormat::DayMonthYear => (year(n(c)?, c.len(), apostrophe), n(b)?, n(a)?),
        DateFormat::YearMonthDay => (year(n(a)?, a.len(), apostrophe), n(b)?, n(c)?),
    };
    if a.len() > 4 || b.len() > 2 || c.len() > 4 {
        return None;
    }
    // The year must be where the format puts it.
    let year_part = if format == DateFormat::YearMonthDay {
        a
    } else {
        c
    };
    let other_parts = if format == DateFormat::YearMonthDay {
        [b, c]
    } else {
        [a, b]
    };
    if other_parts.iter().any(|p| p.len() > 2) || !(year_part.len() == 2 || year_part.len() == 4) {
        return None;
    }
    Date::new(y, u8::try_from(m).ok()?, u8::try_from(d).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str, f: DateFormat) -> Option<String> {
        parse_with(s, f).map(|d| d.to_string())
    }

    #[test]
    fn formats() {
        use DateFormat::*;
        assert_eq!(p("21/11/2026", DayMonthYear).as_deref(), Some("2026-11-21"));
        assert_eq!(p("21/11/2026", MonthDayYear), None);
        assert_eq!(p("11/21/26", MonthDayYear).as_deref(), Some("2026-11-21"));
        assert_eq!(p("2026-11-21", YearMonthDay).as_deref(), Some("2026-11-21"));
        assert_eq!(p("2026-11-21", DayMonthYear), None);
        assert_eq!(p(" 1/ 2'03", MonthDayYear).as_deref(), Some("2003-01-02"));
        assert_eq!(p("12.31.99", MonthDayYear).as_deref(), Some("1999-12-31"));
        assert_eq!(p("20261121", YearMonthDay).as_deref(), Some("2026-11-21"));
        assert_eq!(p("31/02/2026", DayMonthYear), None);
        assert_eq!(DateFormat::from_label("dd-mm-yy"), Some(DayMonthYear));
    }
}
