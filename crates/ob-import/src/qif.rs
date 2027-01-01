//! QIF: `!Type:Bank` (also Cash, CCard, Oth A, Oth L), optionally several accounts introduced by
//! `!Account` blocks. Fields: D date, T/U amount, P payee, M memo, N number, L category,
//! C cleared, and S/E/$ split lines; `^` ends a transaction.

use crate::{parse_amount, Error, ImportAccount, ImportSplit, ImportTransaction};

pub(crate) fn parse(text: &str) -> Result<Vec<ImportAccount>, Error> {
    let mut accounts: Vec<ImportAccount> = Vec::new();
    let mut current = ImportAccount::default();
    let mut tx = ImportTransaction::default();
    let mut has_tx = false;
    let mut in_account_block = false;
    let mut pending_name: Option<String> = None;
    let mut in_transactions = false;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let lineno = n + 1;
        if let Some(header) = line.strip_prefix('!') {
            let h = header.trim();
            if h.eq_ignore_ascii_case("Account") {
                in_account_block = true;
                in_transactions = false;
                continue;
            }
            if let Some(ty) = h.strip_prefix("Type:").or_else(|| h.strip_prefix("type:")) {
                let is_tx_list = ["bank", "cash", "ccard", "oth a", "oth l", "invst"]
                    .contains(&ty.trim().to_ascii_lowercase().as_str());
                if is_tx_list {
                    if !current.transactions.is_empty() || current.name.is_some() {
                        accounts.push(std::mem::take(&mut current));
                    }
                    current.name = pending_name.take();
                    current.account_type = Some(ty.trim().to_string());
                }
                in_transactions = is_tx_list;
            }
            continue;
        }
        if in_account_block {
            match line.chars().next() {
                Some('N') => pending_name = Some(line[1..].trim().to_string()),
                Some('^') => in_account_block = false,
                _ => {}
            }
            continue;
        }
        if !in_transactions {
            continue;
        }
        let (code, value) =
            line.split_at(line.char_indices().nth(1).map_or(line.len(), |(i, _)| i));
        let value = value.trim();
        match code {
            "^" => {
                if has_tx {
                    current.transactions.push(std::mem::take(&mut tx));
                }
                has_tx = false;
            }
            "D" => {
                tx.date_text = value.to_string();
                has_tx = true;
            }
            "T" | "U" => {
                tx.amount = parse_amount(value).ok_or_else(|| Error::Parse {
                    line: lineno,
                    message: format!("{value:?} is not an amount"),
                })?;
                has_tx = true;
            }
            "P" => tx.payee = Some(value.to_string()).filter(|s| !s.is_empty()),
            "M" => tx.memo = Some(value.to_string()).filter(|s| !s.is_empty()),
            "N" => tx.check_number = Some(value.to_string()).filter(|s| !s.is_empty()),
            "L" => tx.category = Some(value.to_string()).filter(|s| !s.is_empty()),
            "C" => tx.cleared = matches!(value, "*" | "X" | "x" | "R" | "c" | "C"),
            "S" => tx.splits.push(ImportSplit {
                category: Some(value.to_string()).filter(|s| !s.is_empty()),
                ..Default::default()
            }),
            "E" => {
                if let Some(s) = tx.splits.last_mut() {
                    s.memo = Some(value.to_string()).filter(|s| !s.is_empty());
                }
            }
            "$" => {
                let amount = parse_amount(value).ok_or_else(|| Error::Parse {
                    line: lineno,
                    message: format!("{value:?} is not an amount"),
                })?;
                match tx.splits.last_mut() {
                    Some(s) => s.amount = amount,
                    None => tx.splits.push(ImportSplit {
                        amount,
                        ..Default::default()
                    }),
                }
            }
            _ => {}
        }
    }
    if has_tx {
        current.transactions.push(tx);
    }
    if !current.transactions.is_empty() || current.name.is_some() || accounts.is_empty() {
        accounts.push(current);
    }
    Ok(accounts)
}
