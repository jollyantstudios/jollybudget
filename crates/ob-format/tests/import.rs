//! Importing bank files, checked against what YNAB 4 wrote in Test 49: Test 48b (as YNAB 4
//! left it) with `checking.ofx` imported into Checking and `savings.qif` into Savings.

mod common;
use common::{copy_dir, scratch_dir, test_budgets_dir};
use ob_format::{DeviceIdentity, Editor, ImportOptions};
use ob_import::{DateFormat, ImportFile};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const CHECKING: &str = "470E8E6F-3D90-4286-A6CF-0DB007E98D36";
const SAVINGS: &str = "8149D264-B711-6E98-B1B3-1EC5EB08B306";

fn me() -> DeviceIdentity {
    DeviceIdentity {
        guid: "0B0B0B0B-1111-2222-3333-444455556666".into(),
        friendly_name: "jolly-budget test".into(),
    }
}

fn test_budget(prefix: &str) -> Option<PathBuf> {
    std::fs::read_dir(test_budgets_dir()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix))
}

fn ydiff(pkg: &Path, suffix: &str) -> Value {
    fn walk(d: &Path, suffix: &str) -> Option<PathBuf> {
        for e in std::fs::read_dir(d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(f) = walk(&p, suffix) {
                    return Some(f);
                }
            } else if p.to_string_lossy().ends_with(suffix) {
                return Some(p);
            }
        }
        None
    }
    let f = walk(pkg, suffix).unwrap();
    serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap()
}

fn sample(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../ob-import/tests/data")
            .join(name),
    )
    .unwrap()
}

fn is_guid(s: &str) -> bool {
    s.len() == 36
        && s.chars().filter(|c| *c == '-').count() == 4
        && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Drops versions, and names IDs that are new in this edit by order of first use, so two
/// edits that made the same entities compare equal.
fn normalise(items: &[Value], known: &BTreeSet<String>) -> Vec<Value> {
    fn walk(v: &Value, known: &BTreeSet<String>, names: &mut BTreeMap<String, String>) -> Value {
        match v {
            Value::Object(o) => Value::Object(
                o.iter()
                    .collect::<BTreeMap<_, _>>()
                    .into_iter()
                    .filter(|(k, _)| {
                        !matches!(
                            k.as_str(),
                            "entityVersion" | "madeWithKnowledge" | "isResolvedConflict"
                        )
                    })
                    .map(|(k, x)| {
                        let x = match k.as_str() {
                            "salt" | "hash" => Value::String("<secret>".into()),
                            _ => walk(x, known, names),
                        };
                        (k.clone(), x)
                    })
                    .collect::<BTreeMap<_, _>>()
                    .into_iter()
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.iter().map(|x| walk(x, known, names)).collect()),
            Value::String(s) => {
                // IDs may embed a GUID ("MT/.../MatchedTransaction/<guid>").
                let mut out = s.clone();
                for part in s.split('/') {
                    if is_guid(part) && !known.contains(part) {
                        let n = names.len();
                        let name = names
                            .entry(part.to_string())
                            .or_insert_with(|| format!("<new{n}>"))
                            .clone();
                        out = out.replace(part, &name);
                    }
                }
                Value::String(out)
            }
            other => other.clone(),
        }
    }
    // Name new IDs in a stable order: by the item they first appear in, sorted on content
    // without IDs.
    let mut sorted: Vec<&Value> = items.iter().collect();
    sorted.sort_by_key(|i| {
        let mut probe = BTreeMap::new();
        let mut v = walk(i, known, &mut probe);
        strip_ids(&mut v);
        (v["entityType"].to_string(), v.to_string())
    });
    let mut names = BTreeMap::new();
    let mut out: Vec<Value> = sorted
        .into_iter()
        .map(|i| walk(i, known, &mut names))
        .collect();
    out.sort_by_key(|v| v.to_string());
    out
}

fn strip_ids(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for (_, x) in o.iter_mut() {
                strip_ids(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(strip_ids),
        Value::String(s) if s.contains("<new") => *s = "<new>".into(),
        _ => {}
    }
}

fn known_ids(pkg: &Path) -> BTreeSet<String> {
    let text = {
        fn all(d: &Path, out: &mut String) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    all(&p, out);
                } else if p.extension().is_some_and(|x| x == "yfull" || x == "ydiff") {
                    out.push_str(&std::fs::read_to_string(&p).unwrap());
                }
            }
        }
        let mut s = String::new();
        all(pkg, &mut s);
        s
    };
    text.split(|c: char| !(c.is_ascii_hexdigit() || c == '-'))
        .filter(|w| is_guid(w))
        .map(str::to_owned)
        .collect()
}

#[test]
fn importing_matches_ynab() {
    let (Some(before), Some(after)) = (test_budget("Test 48b - "), test_budget("Test 49 - "))
    else {
        return;
    };
    let pkg = scratch_dir("import-49").join(before.file_name().unwrap());
    copy_dir(&before, &pkg);
    let known = known_ids(&before);

    // Checking: the OFX file, opened with YNAB 4.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let ofx = ImportFile::parse(&sample("checking.ofx"), Some("checking.ofx")).unwrap();
    assert_eq!(ed.mapped_account(&ofx.accounts[0]), None);
    let report = ed
        .import_transactions(&ofx.accounts[0], &ImportOptions::into_account(CHECKING))
        .unwrap();
    assert_eq!(
        report.before_start, 1,
        "OB-1001 is dated before Checking's first transaction"
    );
    let ours = ed.preview().unwrap().json;
    let theirs = ydiff(&after, "_A-156.ydiff");
    let (o, t) = (
        normalise(ours["items"].as_array().unwrap(), &known),
        normalise(theirs["items"].as_array().unwrap(), &known),
    );
    if o != t {
        if let Ok(dir) = std::env::var("OB_DUMP") {
            std::fs::write(
                format!("{dir}/ours-ofx.json"),
                serde_json::to_string_pretty(&o).unwrap(),
            )
            .unwrap();
            std::fs::write(
                format!("{dir}/theirs-ofx.json"),
                serde_json::to_string_pretty(&t).unwrap(),
            )
            .unwrap();
        }
        let only = |a: &[Value], b: &[Value]| {
            a.iter()
                .filter(|x| !b.contains(x))
                .map(|x| serde_json::to_string_pretty(x).unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        };
        panic!(
            "OFX import differs from YNAB 4's\n--- only ours:\n{}\n--- only YNAB's:\n{}",
            only(&o, &t),
            only(&t, &o)
        );
    }
    ed.save().unwrap();
    // The bank account is remembered.
    let ed = Editor::open(&pkg, me()).unwrap();
    assert_eq!(
        ed.mapped_account(&ofx.accounts[0]).as_deref(),
        Some(CHECKING)
    );

    // Savings: the QIF file (day/month/year).
    let mut ed = ed;
    let known = known_ids(&pkg);
    let mut qif = ImportFile::parse(&sample("savings.qif"), Some("savings.qif")).unwrap();
    qif.apply_date_format(DateFormat::DayMonthYear).unwrap();
    ed.import_transactions(&qif.accounts[0], &ImportOptions::into_account(SAVINGS))
        .unwrap();
    let ours = ed.preview().unwrap().json;
    let theirs = ydiff(&after, "_A-171.ydiff");
    let (o, t) = (
        normalise(ours["items"].as_array().unwrap(), &known),
        normalise(theirs["items"].as_array().unwrap(), &known),
    );
    if o != t {
        if let Ok(dir) = std::env::var("OB_DUMP") {
            std::fs::write(
                format!("{dir}/ours-qif.json"),
                serde_json::to_string_pretty(&o).unwrap(),
            )
            .unwrap();
            std::fs::write(
                format!("{dir}/theirs-qif.json"),
                serde_json::to_string_pretty(&t).unwrap(),
            )
            .unwrap();
        }
        let only = |a: &[Value], b: &[Value]| {
            a.iter()
                .filter(|x| !b.contains(x))
                .map(|x| serde_json::to_string_pretty(x).unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        };
        panic!(
            "QIF import differs from YNAB 4's\n--- only ours:\n{}\n--- only YNAB's:\n{}",
            only(&o, &t),
            only(&t, &o)
        );
    }

    // Importing the same file again imports nothing.
    ed.save().unwrap();
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let again = ed
        .import_transactions(&ofx.accounts[0], &ImportOptions::into_account(CHECKING))
        .unwrap();
    assert!(again.imported.is_empty() && again.matched.is_empty());
    assert_eq!(
        again.already_imported,
        ofx.accounts[0].transactions.len() - 1
    );
}

/// Test 50 imported `match-window.ofx` into Checking in YNAB 4 (by mistake: it was meant for Match
/// Test), so nothing matched: 22 new transactions and payees, one before the account's start left
/// out, and an account mapping for ****4433.
#[test]
fn importing_unmatched_matches_ynab() {
    let (Some(before), Some(after)) = (test_budget("Test 50 - "), test_budget("Test 50x - "))
    else {
        return;
    };
    let pkg = scratch_dir("import-50x").join(before.file_name().unwrap());
    copy_dir(&before, &pkg);
    let known = known_ids(&before);
    let ofx_text = std::fs::read_to_string(
        test_budgets_dir()
            .unwrap()
            .join("import-samples/match-window.ofx"),
    )
    .unwrap();
    let ofx = ImportFile::parse(&ofx_text, Some("match-window.ofx")).unwrap();
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let r = ed
        .import_transactions(&ofx.accounts[0], &ImportOptions::into_account(CHECKING))
        .unwrap();
    assert_eq!(
        (r.imported.len(), r.matched.len(), r.before_start),
        (22, 0, 1)
    );
    let ours = ed.preview().unwrap().json;
    let theirs = ydiff(&after, "_A-216.ydiff");
    let (o, t) = (
        normalise(ours["items"].as_array().unwrap(), &known),
        normalise(theirs["items"].as_array().unwrap(), &known),
    );
    assert!(o == t, "differs from YNAB 4's import");
}

/// Test 50b: `match-window.ofx` imported into Match Test, where 24 transactions were entered by
/// hand 1 to 30 days before or after their bank copies. YNAB 4 matched those up to 10 days apart
/// either way, and of two candidates 3 and 4 days away, the nearer one.
#[test]
fn matching_window_matches_ynab() {
    let (Some(before), Some(after)) = (test_budget("Test 50 - "), test_budget("Test 50b - "))
    else {
        return;
    };
    let pkg = scratch_dir("import-50b").join(before.file_name().unwrap());
    copy_dir(&before, &pkg);
    let known = known_ids(&before);
    let ofx_text = std::fs::read_to_string(
        test_budgets_dir()
            .unwrap()
            .join("import-samples/match-window.ofx"),
    )
    .unwrap();
    let ofx = ImportFile::parse(&ofx_text, Some("match-window.ofx")).unwrap();
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let match_test = ed
        .budget()
        .unwrap()
        .accounts
        .iter()
        .find(|a| a.account_name == "Match Test")
        .unwrap()
        .header
        .entity_id
        .clone();
    let r = ed
        .import_transactions(&ofx.accounts[0], &ImportOptions::into_account(match_test))
        .unwrap();
    assert_eq!(
        (
            r.imported.len() + r.matched.len(),
            r.matched.len(),
            r.before_start
        ),
        (23, 13, 0)
    );
    let ours = ed.preview().unwrap().json;
    let theirs = ydiff(&after, "_A-283.ydiff");
    let (o, t) = (
        normalise(ours["items"].as_array().unwrap(), &known),
        normalise(theirs["items"].as_array().unwrap(), &known),
    );
    if o != t {
        if let Ok(dir) = std::env::var("OB_DUMP") {
            std::fs::write(
                format!("{dir}/ours-50b.json"),
                serde_json::to_string_pretty(&o).unwrap(),
            )
            .unwrap();
            std::fs::write(
                format!("{dir}/theirs-50b.json"),
                serde_json::to_string_pretty(&t).unwrap(),
            )
            .unwrap();
        }
        panic!("differs from YNAB 4's import");
    }
}
