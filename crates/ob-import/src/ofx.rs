//! OFX and QFX: OFX 1.x (SGML, where leaf tags have no end tag) and OFX 2.x (XML). Bank and
//! credit-card statements; a file can hold several accounts.

use crate::{parse_amount, Error, ImportAccount, ImportTransaction};
use ob_model::Date;

fn decode(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

/// YYYYMMDD[HHMMSS[.XXX]][[+-]TZ[:name]] — the date part only.
pub(crate) fn parse_ofx_date(s: &str) -> Option<Date> {
    let digits: String = s.trim().chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 8 {
        return None;
    }
    let (y, m, d) = (&digits[..4], &digits[4..6], &digits[6..8]);
    Date::new(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?).ok()
}

enum Token {
    Open(String),
    Close(String),
    Text(String),
}

fn tokens(body: &str) -> Vec<(usize, Token)> {
    let mut out = Vec::new();
    let mut rest = body;
    let mut line = 1;
    while let Some(start) = rest.find('<') {
        let text = &rest[..start];
        if !text.trim().is_empty() {
            out.push((line, Token::Text(decode(text))));
        }
        line += text.matches('\n').count();
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        let tag = rest[start + 1..start + end].trim();
        if let Some(name) = tag.strip_prefix('/') {
            out.push((line, Token::Close(name.trim().to_ascii_uppercase())));
        } else if !tag.starts_with('?') && !tag.starts_with('!') {
            let name = tag
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches('/');
            out.push((line, Token::Open(name.to_ascii_uppercase())));
        }
        rest = &rest[start + end + 1..];
    }
    if !rest.trim().is_empty() {
        out.push((line, Token::Text(decode(rest))));
    }
    out
}

pub(crate) fn parse(text: &str) -> Result<Vec<ImportAccount>, Error> {
    let body = match text.find("<OFX").or_else(|| text.find("<ofx")) {
        Some(i) => &text[i..],
        None => return Err(Error::UnknownFormat),
    };
    let toks = tokens(body);
    let mut accounts = Vec::new();
    let mut fid: Option<String> = None;
    let mut stack: Vec<String> = Vec::new();
    let mut account: Option<ImportAccount> = None;
    let mut tx: Option<ImportTransaction> = None;
    let mut i = 0;
    while i < toks.len() {
        let (line, tok) = &toks[i];
        match tok {
            Token::Open(name) => {
                // A leaf: <TAG>value (SGML), possibly followed by </TAG> (XML).
                if let Some((_, Token::Text(value))) = toks.get(i + 1) {
                    let parent = stack.last().map(String::as_str).unwrap_or("");
                    leaf(
                        name,
                        value,
                        parent,
                        &stack,
                        &mut fid,
                        &mut account,
                        &mut tx,
                        *line,
                    )?;
                    i += 2;
                    if let Some((_, Token::Close(c))) = toks.get(i) {
                        if c == name {
                            i += 1;
                        }
                    }
                    continue;
                }
                match name.as_str() {
                    "STMTRS" | "CCSTMTRS" => {
                        account = Some(ImportAccount {
                            fid: fid.clone(),
                            account_type: (name == "CCSTMTRS").then(|| "CREDITCARD".to_string()),
                            ..Default::default()
                        });
                    }
                    "STMTTRN" => tx = Some(ImportTransaction::default()),
                    _ => {}
                }
                stack.push(name.clone());
            }
            Token::Close(name) => {
                if let Some(pos) = stack.iter().rposition(|s| s == name) {
                    stack.truncate(pos);
                }
                match name.as_str() {
                    "STMTTRN" => {
                        if let (Some(t), Some(a)) = (tx.take(), account.as_mut()) {
                            if t.date.is_none() {
                                return Err(Error::Parse {
                                    line: *line,
                                    message: "a transaction has no DTPOSTED".into(),
                                });
                            }
                            a.transactions.push(t);
                        }
                    }
                    "STMTRS" | "CCSTMTRS" => {
                        if let Some(a) = account.take() {
                            accounts.push(a);
                        }
                    }
                    _ => {}
                }
            }
            Token::Text(_) => {}
        }
        i += 1;
    }
    // SGML files sometimes stop without closing tags.
    if let (Some(t), Some(a)) = (tx.take(), account.as_mut()) {
        if t.date.is_some() {
            a.transactions.push(t);
        }
    }
    if let Some(a) = account.take() {
        accounts.push(a);
    }
    if accounts.is_empty() {
        return Err(Error::Parse {
            line: 1,
            message: "no bank or credit card statement in the file".into(),
        });
    }
    Ok(accounts)
}

#[allow(clippy::too_many_arguments)]
fn leaf(
    name: &str,
    value: &str,
    parent: &str,
    stack: &[String],
    fid: &mut Option<String>,
    account: &mut Option<ImportAccount>,
    tx: &mut Option<ImportTransaction>,
    line: usize,
) -> Result<(), Error> {
    let in_stack = |n: &str| stack.iter().any(|s| s == n);
    if name == "FID" && parent == "FI" {
        *fid = Some(value.to_string());
        return Ok(());
    }
    if let Some(t) = tx.as_mut().filter(|_| in_stack("STMTTRN")) {
        match name {
            "DTPOSTED" => {
                t.date = Some(parse_ofx_date(value).ok_or_else(|| Error::Parse {
                    line,
                    message: format!("{value:?} is not an OFX date"),
                })?);
                t.date_text = value.to_string();
            }
            "TRNAMT" => {
                t.amount = parse_amount(value).ok_or_else(|| Error::Parse {
                    line,
                    message: format!("{value:?} is not an amount"),
                })?;
            }
            "FITID" => t.fitid = Some(value.to_string()),
            // <NAME> directly, or inside <PAYEE>.
            "NAME" => t.payee = Some(value.to_string()),
            "MEMO" => t.memo = Some(value.to_string()),
            "CHECKNUM" => t.check_number = Some(value.to_string()),
            _ => {}
        }
        return Ok(());
    }
    if let Some(a) = account.as_mut() {
        if in_stack("BANKACCTFROM") || in_stack("CCACCTFROM") {
            match name {
                "BANKID" => a.bank_id = Some(value.to_string()),
                "ACCTID" => a.account_id = Some(value.to_string()),
                "ACCTTYPE" => a.account_type = Some(value.to_string()),
                _ => {}
            }
        }
    }
    Ok(())
}
