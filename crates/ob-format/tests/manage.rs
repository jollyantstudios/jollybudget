//! Replays, with jolly-budget, what YNAB 4 v4.3.855 did in Test 52 (a copy of Test 47r), one
//! diff at a time, and checks each against YNAB's own diff: flags, renaming an account and its
//! note, adding a master category and its note, renaming and merging payees, deleting a
//! transfer and undoing it, and changing the budget's locales.
mod common;

use common::{copy_dir, scratch_dir, test_budgets_dir};
use ob_format::{AccountChange, DeviceIdentity, Editor, TransactionChanges};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const YNAB: &str = "090B4F0A-FEA0-0131-E617-1B772C50014B";

fn package(prefix: &str) -> Option<PathBuf> {
    std::fs::read_dir(test_budgets_dir()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix))
}

fn data_folder(pkg: &Path) -> PathBuf {
    let meta: Value =
        serde_json::from_slice(&std::fs::read(pkg.join("Budget.ymeta")).unwrap()).unwrap();
    pkg.join(meta["relativeDataFolderName"].as_str().unwrap())
}

/// YNAB's diff in Test 52 that ends at B-`end`.
fn ynab_diff(end: u32) -> Value {
    let dir = data_folder(&package("Test 52 - ").unwrap()).join(YNAB);
    let file = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.to_string_lossy().ends_with(&format!("_B-{end}.ydiff")))
        .unwrap();
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

/// Test 47r with YNAB's Test 52 diffs up to B-`upto` added: the budget as YNAB had it just
/// before the step being replayed.
fn before(upto: u32, scratch: &str) -> Option<PathBuf> {
    let base = package("Test 47r - ")?;
    let t52 = package("Test 52 - ")?;
    let pkg = scratch_dir(scratch).join(base.file_name().unwrap());
    copy_dir(&base, &pkg);
    let theirs = data_folder(&t52).join(YNAB);
    let ours = data_folder(&pkg).join(YNAB);
    for e in std::fs::read_dir(theirs).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(end) = name
            .strip_suffix(".ydiff")
            .and_then(|n| n.rsplit_once("_B-"))
            .and_then(|(_, n)| n.parse::<u32>().ok())
        else {
            continue;
        };
        if end > 159 && end <= upto {
            std::fs::copy(e.path(), ours.join(&name)).unwrap();
        }
    }
    Some(pkg)
}

fn me() -> DeviceIdentity {
    DeviceIdentity {
        guid: "0B000000-0000-4000-8000-000000000052".into(),
        friendly_name: "jolly-budget test".into(),
    }
}

/// Items with the sync bookkeeping removed, new entities' IDs replaced by "NEW", sorted.
fn items(diff: &Value, known: &BTreeSet<String>) -> Vec<Value> {
    let mut out: Vec<Value> = diff["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            let mut i = i.clone();
            let o = i.as_object_mut().unwrap();
            for k in ["entityVersion", "madeWithKnowledge", "isResolvedConflict"] {
                o.remove(k);
            }
            if !known.contains(o["entityId"].as_str().unwrap()) {
                o.insert("entityId".into(), "NEW".into());
            }
            i
        })
        .collect();
    out.sort_by_key(|i| {
        (
            i["entityType"].to_string(),
            i["entityId"].to_string(),
            i.to_string(),
        )
    });
    out
}

fn known_ids(pkg: &Path) -> BTreeSet<String> {
    fn walk(v: &Value, out: &mut BTreeSet<String>) {
        match v {
            Value::Object(o) => {
                if let Some(Value::String(id)) = o.get("entityId") {
                    out.insert(id.clone());
                }
                o.values().for_each(|v| walk(v, out));
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(&Value::Object(ob_format::open(pkg).unwrap().raw), &mut out);
    out
}

/// Runs `edit` on the budget as YNAB had it before B-`start`+1, and compares the diff with
/// YNAB's diff ending at B-`end`.
fn replay(start: u32, end: u32, edit: impl FnOnce(&mut Editor)) {
    let Some(pkg) = before(start, &format!("manage-{end}")) else {
        return;
    };
    let known = known_ids(&pkg);
    let mut ed = Editor::open(&pkg, me()).unwrap();
    edit(&mut ed);
    let ours = ed.preview().expect("a change").json;
    assert_eq!(
        items(&ours, &known),
        items(&ynab_diff(end), &known),
        "B-{end}"
    );
}

#[test]
fn flags_match_ynab() {
    let flag = |c: &str| TransactionChanges {
        flag: Some(Some(c.into())),
        ..Default::default()
    };
    replay(159, 161, |ed| {
        ed.edit_transaction("FE21D933-A4AD-424F-BB94-783D29E61F1F", flag("Red"))
            .unwrap();
        ed.edit_transaction("14D01A0D-663D-C3F6-DFD1-1F5381331AFB", flag("Orange"))
            .unwrap();
    });
    // A transaction entered from a schedule, and a reconciled one.
    replay(161, 163, |ed| {
        ed.edit_transaction(
            "47C1C1E5-B4EB-4017-1142-1B512F0B7576_2026-11-26_0",
            flag("Yellow"),
        )
        .unwrap();
        ed.edit_transaction("6C68DE8A-8C36-4922-9D8D-8300902EE607", flag("Green"))
            .unwrap();
    });
    replay(163, 164, |ed| {
        ed.edit_transaction("13F2770B-DB7C-0D61-4D91-1B52EA64969A", flag("Blue"))
            .unwrap();
    });
}

#[test]
fn renaming_an_account_matches_ynab() {
    replay(164, 166, |ed| {
        ed.edit_account(
            "8149D264-B711-6E98-B1B3-1EC5EB08B306",
            AccountChange {
                name: Some("Renamed Savings Account".into()),
                note: Some(Some("with a note".into())),
            },
        )
        .unwrap();
    });
}

#[test]
fn adding_a_master_category_matches_ynab() {
    replay(166, 167, |ed| {
        ed.add_master_category("Test12345").unwrap();
    });
    replay(167, 168, |ed| {
        ed.set_category_note("1539E6EF-2E2D-1200-0F73-29A8370B20D8", Some("abcd123"))
            .unwrap();
    });
}

#[test]
fn renaming_and_merging_payees_matches_ynab() {
    // Climb → Climb1234 adds the rule "Is Climb".
    replay(168, 170, |ed| {
        ed.rename_payee("EAADFA25-0866-168F-9B1A-1B519240C1CE", "Climb1234")
            .unwrap();
    });
    // Corner Shop merged into Employer, renamed "Employer Corner Shop combined".
    replay(170, 175, |ed| {
        ed.merge_payees(
            "8BE8C28F-6FDE-49B8-B7C9-60D02DC97D5B",
            &["0C7F4813-083C-455D-9477-7B35F95B6A94"],
            Some("Employer Corner Shop combined"),
        )
        .unwrap();
    });
}

#[test]
fn deleting_and_undoing_a_transfer_matches_ynab() {
    replay(175, 177, |ed| {
        ed.delete_transaction("F71D6F45-BAE1-4860-8A5A-913E73F3A6A3")
            .unwrap();
    });
    replay(177, 179, |ed| {
        ed.restore_transaction("F71D6F45-BAE1-4860-8A5A-913E73F3A6A3")
            .unwrap();
    });
}

#[test]
fn changing_locales_matches_ynab() {
    replay(179, 180, |ed| {
        ed.set_budget_locales(None, "en_029", "en_GB").unwrap();
    });
}
