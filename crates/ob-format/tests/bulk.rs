//! Payee Settings and the register's Edit Transactions menu, saved and read back. These edits
//! are inferred from YNAB 4's screens (no YNAB diff to compare with yet), so the tests check
//! that the budget comes back as described and stays consistent.
mod common;

use common::{copy_dir, scratch_dir, test_budgets_dir};
use ob_format::{DeviceIdentity, Editor, PayeeRule};
use ob_model::{Budget, Cleared, Money};
use std::path::PathBuf;

fn package(prefix: &str, scratch: &str) -> Option<PathBuf> {
    let src = std::fs::read_dir(test_budgets_dir()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix))?;
    let pkg = scratch_dir(scratch).join(src.file_name().unwrap());
    copy_dir(&src, &pkg);
    Some(pkg)
}

fn me() -> DeviceIdentity {
    DeviceIdentity {
        guid: "0B000000-0000-4000-8000-0000000000B1".into(),
        friendly_name: "jolly-budget bulk test".into(),
    }
}

fn edit(pkg: &PathBuf, f: impl FnOnce(&mut Editor)) -> Budget {
    let mut ed = Editor::open(pkg, me()).unwrap();
    f(&mut ed);
    ed.save().unwrap();
    ob_format::open(pkg).unwrap().budget
}

fn payee_named<'a>(b: &'a Budget, name: &str) -> &'a ob_model::Payee {
    b.payees
        .iter()
        .find(|p| !p.header.is_tombstone && p.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no payee {name}"))
}

fn rules(p: &ob_model::Payee) -> Vec<(String, String)> {
    p.rename_conditions
        .iter()
        .flatten()
        .filter(|r| !r.header.is_tombstone)
        .map(|r| {
            (
                r.operator.clone().unwrap_or_default(),
                r.operand.clone().unwrap_or_default(),
            )
        })
        .collect()
}

#[test]
fn payee_settings_rules_toggle_and_category() {
    let Some(pkg) = package("Test 52 - ", "bulk-payee-rules") else {
        return;
    };
    let b = ob_format::open(&pkg).unwrap().budget;
    let id = payee_named(&b, "Climb1234").header.entity_id.clone();
    let category = b
        .master_categories
        .iter()
        .filter(|m| !m.header.is_tombstone && !m.header.entity_id.starts_with("MasterCategory/__"))
        .flat_map(|m| m.sub_categories.iter().flatten())
        .find(|c| !c.header.is_tombstone)
        .map(|c| c.header.entity_id.clone())
        .unwrap();
    // Climb1234 has "Is Climb". Change it, add two (one empty, ignored) and turn listing off.
    let old = rules(payee_named(&b, "Climb1234"));
    assert_eq!(old, [("Is".to_string(), "Climb".to_string())]);
    let saved_id = payee_named(&b, "Climb1234")
        .rename_conditions
        .iter()
        .flatten()
        .find(|r| !r.header.is_tombstone)
        .map(|r| r.header.entity_id.clone());
    let b = edit(&pkg, |ed| {
        ed.set_payee_rules(
            &id,
            &[
                PayeeRule {
                    id: saved_id.clone(),
                    operator: "StartsWith".into(),
                    operand: "CLIMB ".into(),
                },
                PayeeRule {
                    id: None,
                    operator: "Contains".into(),
                    operand: " WALL ".into(),
                },
                PayeeRule {
                    id: None,
                    operator: "Contains".into(),
                    operand: "  ".into(),
                },
            ],
        )
        .unwrap();
        ed.set_payee_enabled(&id, false).unwrap();
        ed.set_payee_category(&id, Some(&category)).unwrap();
    });
    let p = payee_named(&b, "Climb1234");
    assert_eq!(
        rules(p),
        [
            ("StartsWith".to_string(), "CLIMB".to_string()),
            ("Contains".to_string(), "WALL".to_string())
        ]
    );
    assert_eq!(p.enabled, Some(false));
    assert_eq!(p.auto_fill_category_id.as_deref(), Some(category.as_str()));
    // Removing every rule deletes them.
    let b = edit(&pkg, |ed| ed.set_payee_rules(&id, &[]).unwrap());
    assert!(rules(payee_named(&b, "Climb1234")).is_empty());
    // Transfer payees are named after their accounts.
    let transfer = b
        .payees
        .iter()
        .find(|p| !p.header.is_tombstone && p.target_account_id.is_some())
        .unwrap()
        .header
        .entity_id
        .clone();
    let mut ed = Editor::open(&pkg, me()).unwrap();
    assert!(ed.set_payee_enabled(&transfer, false).is_err());
    assert!(ed.set_payee_rules(&transfer, &[]).is_err());
    assert!(ed
        .set_payee_rules(
            &id,
            &[PayeeRule {
                id: None,
                operator: "Sounds like".into(),
                operand: "x".into()
            }]
        )
        .is_err());
}

#[test]
fn rename_like_and_existing_payees_combine_matches() {
    let Some(pkg) = package("Test 49 - ", "bulk-rename-like") else {
        return;
    };
    let b = ob_format::open(&pkg).unwrap().budget;
    // Test 49's import made payees from the bank's names; pick one in use.
    let live = |b: &Budget| -> Vec<(String, String)> {
        b.payees
            .iter()
            .filter(|p| !p.header.is_tombstone && p.target_account_id.is_none())
            .filter_map(|p| Some((p.header.entity_id.clone(), p.name.clone()?)))
            .collect()
    };
    let used: Vec<(String, String)> = live(&b)
        .into_iter()
        .filter(|(id, _)| {
            b.live_transactions()
                .any(|t| t.payee_id.as_deref() == Some(id.as_str()))
        })
        .collect();
    let (from, from_name) = used[0].clone();
    let count = |b: &Budget, id: &str| {
        b.live_transactions()
            .filter(|t| t.payee_id.as_deref() == Some(id))
            .count()
    };
    let before = count(&b, &from);
    // Rename it to a brand new name with an "Is" rule on its old name: renamed, ruled.
    let b = edit(&pkg, |ed| {
        let keep = ed
            .rename_like_payees(&from, "Is", &from_name, "Renamed Payee")
            .unwrap();
        assert_eq!(keep, from);
    });
    let p = payee_named(&b, "Renamed Payee");
    assert_eq!(p.header.entity_id, from);
    assert_eq!(rules(p), [("Is".to_string(), from_name.clone())]);
    assert_eq!(count(&b, &from), before);

    // A second payee renamed like it to the same name joins it, with its transactions.
    let (other, other_name) = used
        .iter()
        .find(|(id, _)| *id != from)
        .cloned()
        .unwrap();
    let other_count = count(&b, &other);
    let b = edit(&pkg, |ed| {
        let keep = ed
            .rename_like_payees(&other, "Is", &other_name, "renamed payee")
            .unwrap();
        assert_eq!(keep, from);
    });
    assert_eq!(count(&b, &from), before + other_count);
    assert!(b
        .payees
        .iter()
        .any(|p| p.header.entity_id == other && p.header.is_tombstone));

    // Rename Existing Payees: a payee named like a rule is combined into the rule's payee.
    let b = edit(&pkg, |ed| {
        ed.add_transaction(ob_format::NewTransaction {
            account_id: b.live_accounts().next().unwrap().header.entity_id.clone(),
            date: "2026-11-20".parse().unwrap(),
            amount: "-1.00".parse::<Money>().unwrap(),
            payee: ob_format::PayeeRef::Name(format!("{from_name} 1234")),
            category_id: None,
            memo: None,
            cleared: false,
            splits: vec![],
        })
        .unwrap();
    });
    let stray = payee_named(&b, &format!("{from_name} 1234")).header.entity_id.clone();
    let renamed = payee_named(&b, "Renamed Payee");
    let rule_id = renamed
        .rename_conditions
        .iter()
        .flatten()
        .find(|r| !r.header.is_tombstone)
        .map(|r| r.header.entity_id.clone());
    let b = edit(&pkg, |ed| {
        ed.set_payee_rules(
            &from,
            &[PayeeRule {
                id: rule_id.clone(),
                operator: "StartsWith".into(),
                operand: from_name.clone(),
            }],
        )
        .unwrap();
        assert_eq!(ed.rename_existing_payees(&from).unwrap(), 1);
    });
    assert!(b
        .payees
        .iter()
        .any(|p| p.header.entity_id == stray && p.header.is_tombstone));
    assert_eq!(count(&b, &from), before + other_count + 1);
    // No "Is" rule copied for the payee the rule already matched.
    assert_eq!(rules(payee_named(&b, "Renamed Payee")).len(), 1);
}

#[test]
fn moving_transactions_between_accounts() {
    let Some(pkg) = package("Test 46c - ", "bulk-move") else {
        return;
    };
    let b = ob_format::open(&pkg).unwrap().budget;
    let on: Vec<String> = b
        .live_accounts()
        .filter(|a| a.on_budget)
        .map(|a| a.header.entity_id.clone())
        .collect();
    assert!(on.len() >= 2, "Test 46c has two budget accounts");
    let plain = b
        .live_transactions()
        .find(|t| {
            t.account_id == on[0]
                && t.transfer_transaction_id.is_none()
                && t.cleared != Some(Cleared::Reconciled)
                && t.splits().is_empty()
        })
        .unwrap()
        .header
        .entity_id
        .clone();
    let transfer = b
        .live_transactions()
        .find(|t| t.transfer_transaction_id.is_some() && t.splits().is_empty())
        .cloned();
    let b2 = edit(&pkg, |ed| {
        let r = ed.move_transactions(&[plain.clone()], &on[1]).unwrap();
        assert_eq!((r.moved, r.skipped), (1, 0));
    });
    let t = b2
        .live_transactions()
        .find(|t| t.header.entity_id == plain)
        .unwrap();
    assert_eq!(t.account_id, on[1]);
    assert_ne!(t.cleared, Some(Cleared::Cleared));
    // A transfer can't move into the account on its other side.
    if let Some(tr) = transfer {
        let other = b2
            .live_transactions()
            .find(|o| Some(o.header.entity_id.as_str()) == tr.transfer_transaction_id.as_deref())
            .unwrap()
            .account_id
            .clone();
        let mut ed = Editor::open(&pkg, me()).unwrap();
        let r = ed
            .move_transactions(&[tr.header.entity_id.clone()], &other)
            .unwrap();
        assert_eq!((r.moved, r.skipped), (0, 1));
    }
}

#[test]
fn unmatching_and_matching_again() {
    let Some(pkg) = package("Test 50b - ", "bulk-match") else {
        return;
    };
    let b = ob_format::open(&pkg).unwrap().budget;
    let matched = b
        .live_transactions()
        .find(|t| t.matched_transactions.is_some())
        .expect("Test 50b has matched transactions")
        .clone();
    let id = matched.header.entity_id.clone();
    let mut user_id = String::new();
    let b2 = edit(&pkg, |ed| user_id = ed.unmatch_transaction(&id).unwrap());
    let bank = b2
        .live_transactions()
        .find(|t| t.header.entity_id == id)
        .unwrap();
    let user = b2
        .live_transactions()
        .find(|t| t.header.entity_id == user_id)
        .expect("the hand-entered transaction is back");
    assert!(bank.matched_transactions.is_none());
    assert!(bank.imported_payee.is_some());
    assert_eq!(bank.accepted, Some(false));
    assert!(user.imported_payee.is_none() && user.fitid.is_none());
    assert_eq!(bank.amount, user.amount);
    assert_eq!(bank.account_id, user.account_id);
    // Matching them again makes one matched transaction with the hand-entered details.
    let b3 = edit(&pkg, |ed| {
        assert_eq!(ed.match_transactions(&user_id, &id).unwrap(), id);
    });
    let again = b3
        .live_transactions()
        .find(|t| t.header.entity_id == id)
        .unwrap();
    assert_eq!(again.matched_transactions.as_ref().map(Vec::len), Some(2));
    assert_eq!(again.payee_id, matched.payee_id);
    assert_eq!(again.memo, matched.memo);
    assert!(!b3.live_transactions().any(|t| t.header.entity_id == user_id));
    // Two hand-entered transactions can't be matched.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    assert!(ed.match_transactions(&id, &id).is_err());
}

#[test]
fn moving_a_future_transaction_to_the_scheduler() {
    let Some(pkg) = package("Test 46c - ", "bulk-scheduler") else {
        return;
    };
    let b = ob_format::open(&pkg).unwrap().budget;
    let t = b
        .live_transactions()
        .find(|t| t.transfer_transaction_id.is_none() && t.splits().is_empty())
        .unwrap()
        .clone();
    let before = b
        .scheduled_transactions
        .iter()
        .filter(|s| !s.transaction.header.is_tombstone)
        .count();
    let b2 = edit(&pkg, |ed| {
        ed.move_to_scheduler(&t.header.entity_id).unwrap();
    });
    assert!(!b2
        .live_transactions()
        .any(|x| x.header.entity_id == t.header.entity_id));
    let live: Vec<_> = b2
        .scheduled_transactions
        .iter()
        .filter(|s| !s.transaction.header.is_tombstone)
        .collect();
    assert_eq!(live.len(), before + 1);
    assert!(live
        .iter()
        .any(|s| s.transaction.amount == t.amount && s.transaction.date == t.date));
}
