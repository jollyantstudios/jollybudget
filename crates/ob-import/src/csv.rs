//! CSV with a header row naming its columns: Date, Payee, Category, Memo, Outflow, Inflow (in
//! any order; an Amount column may stand for Outflow and Inflow). Fields may be quoted.

use crate::{parse_amount, Error, ImportAccount, ImportTransaction};

fn split_line(line: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).collect()
}

pub(crate) fn parse(text: &str) -> Result<Vec<ImportAccount>, Error> {
    let mut lines = text
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty());
    let Some((_, header)) = lines.next() else {
        return Err(Error::Parse {
            line: 1,
            message: "the file is empty".into(),
        });
    };
    let sep = if header.matches(';').count() > header.matches(',').count() {
        ';'
    } else {
        ','
    };
    let cols: Vec<String> = split_line(header, sep)
        .iter()
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let col = |names: &[&str]| cols.iter().position(|c| names.contains(&c.as_str()));
    let date = col(&["date"]).ok_or(Error::Parse {
        line: 1,
        message: "the first line should name the columns, with a Date column".into(),
    })?;
    let payee = col(&["payee", "description", "name"]);
    let category = col(&["category"]);
    let memo = col(&["memo", "notes", "reference"]);
    let outflow = col(&["outflow", "debit", "withdrawal"]);
    let inflow = col(&["inflow", "credit", "deposit"]);
    let amount = col(&["amount"]);
    if outflow.is_none() && inflow.is_none() && amount.is_none() {
        return Err(Error::Parse {
            line: 1,
            message: "the file needs Outflow and Inflow columns (or Amount)".into(),
        });
    }
    let mut account = ImportAccount::default();
    for (n, line) in lines {
        let f = split_line(line, sep);
        let get = |i: Option<usize>| {
            i.and_then(|i| f.get(i))
                .map(|s| s.as_str())
                .filter(|s| !s.is_empty())
        };
        let money = |i: Option<usize>| -> Result<Option<ob_model::Money>, Error> {
            get(i)
                .map(|s| {
                    parse_amount(s).ok_or_else(|| Error::Parse {
                        line: n + 1,
                        message: format!("{s:?} is not an amount"),
                    })
                })
                .transpose()
        };
        let value = match amount {
            Some(_) => money(amount)?.unwrap_or_default(),
            None => {
                money(inflow)?.unwrap_or_default()
                    - money(outflow)?
                        .map(|m| if m.is_negative() { -m } else { m })
                        .unwrap_or_default()
            }
        };
        account.transactions.push(ImportTransaction {
            date_text: get(Some(date)).unwrap_or_default().to_string(),
            amount: value,
            payee: get(payee).map(str::to_string),
            memo: get(memo).map(str::to_string),
            category: get(category).map(str::to_string),
            ..Default::default()
        });
    }
    Ok(vec![account])
}
