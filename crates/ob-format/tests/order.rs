//! Reordering accounts and categories, moving categories between groups, and moving a transfer.

mod common;

use common::{copy_dir, scratch_dir, test_budgets_dir};
use ob_format::{DeviceIdentity, Editor};
use std::path::PathBuf;

fn demo(scratch: &str) -> Option<PathBuf> {
    let dir = test_budgets_dir()?;
    let source = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("Test 51 - ")
        })?;
    let target = scratch_dir(scratch).join(source.file_name().unwrap());
    copy_dir(&source, &target);
    Some(target)
}

fn me() -> DeviceIdentity {
    DeviceIdentity {
        guid: "FF7FA781-83CA-419F-B87E-F95D0B1DF9DA".into(),
        friendly_name: "jolly-budget (test edits)".into(),
    }
}

fn on_budget_order(pkg: &PathBuf) -> Vec<String> {
    let b = ob_format::open(pkg).unwrap().budget;
    let mut accounts: Vec<_> = b
        .live_accounts()
        .filter(|a| a.on_budget && !a.hidden)
        .collect();
    accounts.sort_by_key(|a| a.sortable_index.unwrap_or(0));
    accounts
        .iter()
        .map(|a| a.header.entity_id.clone())
        .collect()
}

#[test]
fn accounts_and_groups_swap_places() {
    let Some(pkg) = demo("order-swap") else {
        return eprintln!("no test-budgets folder; skipping");
    };
    let before = on_budget_order(&pkg);
    assert!(before.len() >= 2);
    let mut e = Editor::open(&pkg, me()).unwrap();
    e.swap_accounts(&before[0], &before[1]).unwrap();
    e.save().unwrap();
    let after = on_budget_order(&pkg);
    assert_eq!(after[0], before[1]);
    assert_eq!(after[1], before[0]);
    assert_eq!(after[2..], before[2..]);

    let groups = |pkg: &PathBuf| -> Vec<String> {
        ob_format::open(pkg)
            .unwrap()
            .budget
            .live_categories()
            .into_iter()
            .map(|(m, _)| m.header.entity_id.clone())
            .filter(|id| !id.starts_with("MasterCategory/__"))
            .collect()
    };
    let g = groups(&pkg);
    let mut e = Editor::open(&pkg, me()).unwrap();
    e.swap_master_categories(&g[1], &g[2]).unwrap();
    assert!(
        e.swap_master_categories(&g[0], &g[3]).is_err(),
        "not adjacent"
    );
    e.save().unwrap();
    let swapped = groups(&pkg);
    assert_eq!(
        (swapped[1].clone(), swapped[2].clone()),
        (g[2].clone(), g[1].clone())
    );
}

#[test]
fn a_category_moves_to_the_end_of_another_group_with_its_budget() {
    let Some(pkg) = demo("order-move") else {
        return eprintln!("no test-budgets folder; skipping");
    };
    let loaded = ob_format::open(&pkg).unwrap();
    let groups = loaded.budget.live_categories();
    let (from, cats) = groups
        .iter()
        .find(|(m, c)| !m.header.entity_id.starts_with("MasterCategory/__") && c.len() > 1)
        .unwrap();
    let to = groups
        .iter()
        .map(|(m, _)| m)
        .find(|m| {
            m.header.entity_id != from.header.entity_id
                && !m.header.entity_id.starts_with("MasterCategory/__")
        })
        .unwrap();
    let id = cats[0].header.entity_id.clone();
    let budgeted = |b: &ob_model::Budget| -> i64 {
        b.monthly_budgets
            .iter()
            .flat_map(|m| m.category_budgets())
            .filter(|s| s.category_id == id && !s.header.is_tombstone)
            .map(|s| s.budgeted.map_or(0, |m| m.milli()))
            .sum()
    };
    let total = budgeted(&loaded.budget);
    let mut e = Editor::open(&pkg, me()).unwrap();
    e.move_category_to_group(&id, &to.header.entity_id).unwrap();
    assert!(e
        .move_category_to_group(&id, ob_model::ids::HIDDEN_MASTER)
        .is_err());
    e.save().unwrap();
    let after = ob_format::open(&pkg).unwrap().budget;
    let rows = after.categories_in(&to.header.entity_id);
    assert_eq!(rows.last().unwrap().header.entity_id, id);
    assert!(!after
        .categories_in(&from.header.entity_id)
        .iter()
        .any(|c| c.header.entity_id == id));
    assert_eq!(budgeted(&after), total);
}

#[test]
fn a_transfer_moves_to_another_account() {
    let Some(pkg) = demo("order-transfer") else {
        return eprintln!("no test-budgets folder; skipping");
    };
    let b = ob_format::open(&pkg).unwrap().budget;
    let on = |id: &str| b.account(id).is_some_and(|a| a.on_budget && !a.hidden);
    let t = b
        .live_transactions()
        .find(|t| {
            t.transfer_transaction_id.as_deref().is_some_and(|other| {
                b.live_transactions().any(|o| {
                    o.header.entity_id == other
                        && !matches!(o.cleared, Some(ob_model::Cleared::Reconciled))
                })
            }) && on(&t.account_id)
                && t.target_account_id.as_deref().is_some_and(on)
        })
        .expect("an on-budget transfer");
    let target = t.target_account_id.clone().unwrap();
    let third = b
        .live_accounts()
        .find(|a| {
            a.on_budget
                && !a.hidden
                && a.header.entity_id != t.account_id
                && a.header.entity_id != target
        })
        .unwrap()
        .header
        .entity_id
        .clone();
    let off = b
        .live_accounts()
        .find(|a| !a.on_budget && !a.hidden)
        .map(|a| a.header.entity_id.clone());
    let (id, other) = (
        t.header.entity_id.clone(),
        t.transfer_transaction_id.clone().unwrap(),
    );

    let mut e = Editor::open(&pkg, me()).unwrap();
    assert!(e.change_transfer_account(&id, &t.account_id).is_err());
    if let Some(off) = off {
        assert!(
            e.change_transfer_account(&id, &off).is_err(),
            "on to off budget"
        );
    }
    e.change_transfer_account(&id, &third).unwrap();
    e.save().unwrap();

    let after = ob_format::open(&pkg).unwrap();
    assert!(after.report.conflicts.is_empty());
    let b = after.budget;
    let mine = b
        .live_transactions()
        .find(|t| t.header.entity_id == id)
        .unwrap();
    let theirs = b
        .live_transactions()
        .find(|t| t.header.entity_id == other)
        .unwrap();
    assert_eq!(mine.target_account_id.as_deref(), Some(third.as_str()));
    assert_eq!(theirs.account_id, third);
    assert_eq!(
        mine.payee_id.as_deref(),
        Some(ob_model::ids::transfer_payee(&third).as_str())
    );
    assert_eq!(theirs.amount, -mine.amount);
}
