//! Writing to copies of real budgets and reading the result back.

mod common;

use common::{copy_dir, scratch_dir, snapshots, test_budgets_dir};
use ob_format::{DeviceIdentity, Editor, Error, NewTransaction, PayeeRef};
use ob_model::{ids, Money, Month};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const RENT: &str = "A8";
const GROCERIES: &str = "A16";
const HOUSEHOLD: &str = "A22";
const EMERGENCY: &str = "A24";
const SAVINGS: &str = "8149D264-B711-6E98-B1B3-1EC5EB08B306";
/// A month with no monthly budget yet in the corpus, so the first edit must create one.
const FUTURE: &str = "2031-01";

/// Copies a corpus snapshot (one device) into a scratch folder.
fn corpus_copy(prefix: &str, scratch: &str) -> Option<PathBuf> {
    let (_, pkg) = snapshots()
        .into_iter()
        .find(|(n, _)| n.starts_with(prefix))?;
    let dst = scratch_dir(scratch).join(pkg.file_name().unwrap());
    copy_dir(&pkg, &dst);
    Some(dst)
}

/// Copies the two-device "Test 46" budget into a scratch folder.
fn two_device_copy(scratch: &str) -> Option<PathBuf> {
    let dir = test_budgets_dir()?;
    let pkg = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.extension().is_some_and(|x| x == "ynab4")
                && p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("Test 46 - ")
        })?;
    let dst = scratch_dir(scratch).join(pkg.file_name().unwrap());
    copy_dir(&pkg, &dst);
    Some(dst)
}

fn me() -> DeviceIdentity {
    DeviceIdentity {
        guid: "0B0B0B0B-1111-2222-3333-444455556666".into(),
        friendly_name: "Jolly Budget test".into(),
    }
}

fn files_under(dir: &Path) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.insert(p);
        }
    }
    out
}

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

fn month(s: &str) -> Month {
    s.parse().unwrap()
}

#[test]
fn new_device_budget_edit_round_trips() {
    let Some(pkg) = corpus_copy("46-", "write-new-device") else {
        return;
    };
    let before = ob_format::open(&pkg).unwrap();
    assert_eq!(before.devices.len(), 1);

    let mut ed = Editor::open(&pkg, me()).unwrap();
    assert_eq!(ed.short_device_id(), "B");
    assert!(ed.is_new_device());
    ed.set_budgeted(month(FUTURE), RENT, m("50")).unwrap();
    let report = ed.save().unwrap().unwrap();

    assert!(report.new_device);
    assert_eq!(
        report.items, 2,
        "a new monthly budget and its category amount"
    );
    let name = report
        .diff_path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        name,
        format!("{}_B-2.ydiff", report.start),
        "named like YNAB: full start, own end"
    );
    assert_eq!(report.start.get("B"), 0);

    let after = ob_format::open(&pkg).unwrap();
    assert_eq!(after.devices.len(), 2);
    let b = after
        .devices
        .iter()
        .find(|d| d.short_device_id == "B")
        .unwrap();
    assert_eq!(b.device_guid, me().guid);
    assert_eq!(b.knowledge.as_ref(), Some(&after.knowledge));
    assert_eq!(after.knowledge.get("B"), 2);
    assert_eq!(after.knowledge.get("A"), before.knowledge.get("A"));
    let mb = after
        .budget
        .monthly_budgets
        .iter()
        .find(|mb| mb.header.entity_id == format!("MB/{FUTURE}"))
        .unwrap();
    assert_eq!(
        mb.header.entity_version.as_ref().unwrap().to_string(),
        "B-1"
    );
    let rent = mb
        .category_budgets()
        .iter()
        .find(|c| c.category_id == RENT)
        .unwrap();
    assert_eq!(rent.budgeted, Some(m("50")));
    assert_eq!(
        rent.header.entity_version.as_ref().unwrap().to_string(),
        "B-2"
    );
    assert!(after.report.conflicts.is_empty() && after.report.orphans.is_empty());
}

#[test]
fn edits_on_a_two_device_budget_and_a_second_session() {
    let Some(pkg) = two_device_copy("write-two-device") else {
        return;
    };
    let start_knowledge = ob_format::open(&pkg).unwrap().knowledge;

    // First session: budget, add income and a purchase with a new payee.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    assert_eq!(ed.short_device_id(), "C");
    ed.set_budgeted(month("2026-11"), GROCERIES, m("25"))
        .unwrap();
    ed.add_transaction(NewTransaction {
        account_id: SAVINGS.into(),
        date: "2026-11-20".parse().unwrap(),
        amount: m("-12.34"),
        payee: PayeeRef::Name("Corner Shop".into()),
        category_id: Some(GROCERIES.into()),
        memo: Some("milk".into()),
        cleared: false,
        splits: vec![],
    })
    .unwrap();
    let first = ed.save().unwrap().unwrap();
    // MB/2026-11 already exists (made by device B), so: category amount, payee, transaction.
    assert_eq!(first.items, 3);
    assert_eq!(first.start.to_string(), format!("{start_knowledge},C-0"));
    assert_eq!(first.end.get("C"), 3);

    // Second session reuses device C and continues its counter.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    assert_eq!(ed.short_device_id(), "C");
    assert!(!ed.is_new_device());
    let shop_payee = ed
        .budget()
        .unwrap()
        .payees
        .iter()
        .find(|p| p.name.as_deref() == Some("Corner Shop"))
        .unwrap()
        .header
        .entity_id
        .clone();
    let tx2 = ed
        .add_transaction(NewTransaction {
            account_id: SAVINGS.into(),
            date: "2026-11-21".parse().unwrap(),
            amount: m("-3"),
            payee: PayeeRef::Name("corner shop".into()),
            category_id: Some(GROCERIES.into()),
            memo: None,
            cleared: true,
            splits: vec![],
        })
        .unwrap();
    let second = ed.save().unwrap().unwrap();
    assert_eq!(
        second.items, 2,
        "existing payee reused; the transaction and the payee's new autofill amount"
    );
    assert_eq!(second.start, first.end);
    assert_eq!(
        second.diff_path.file_name().unwrap().to_string_lossy(),
        format!("{}_C-5.ydiff", first.end)
    );

    let after = ob_format::open(&pkg).unwrap();
    assert_eq!(after.knowledge.get("C"), 5);
    let shop = after.budget.payee(&shop_payee).unwrap();
    assert_eq!(shop.auto_fill_amount, Some(m("-3")));
    assert_eq!(shop.auto_fill_category_id.as_deref(), Some(GROCERIES));
    let tx = after
        .budget
        .transactions
        .iter()
        .find(|t| t.header.entity_id == tx2)
        .unwrap();
    assert_eq!(tx.payee_id.as_deref(), Some(shop_payee.as_str()));
    assert!(tx.is_cleared());
    assert_eq!(
        after
            .budget
            .payees
            .iter()
            .filter(|p| p
                .name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case("corner shop")))
            .count(),
        1
    );

    // Third session: delete the second purchase.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    ed.delete_transaction(&tx2).unwrap();
    ed.save().unwrap().unwrap();
    let after = ob_format::open(&pkg).unwrap();
    assert!(
        after
            .budget
            .transactions
            .iter()
            .find(|t| t.header.entity_id == tx2)
            .unwrap()
            .header
            .is_tombstone
    );
    assert_eq!(
        after.report.diffs_applied.len(),
        3,
        "all three of our diffs merged on top of B's snapshot"
    );
}

#[test]
fn stale_editor_refuses_to_save() {
    let Some(pkg) = corpus_copy("50-", "write-stale") else {
        return;
    };
    let mut slow = Editor::open(&pkg, me()).unwrap();
    slow.set_budgeted(month("2016-10"), RENT, m("10")).unwrap();

    let other = DeviceIdentity::generate("other");
    let mut fast = Editor::open(&pkg, other).unwrap();
    fast.set_budgeted(month("2016-10"), RENT, m("20")).unwrap();
    fast.save().unwrap().unwrap();

    match slow.save() {
        Err(Error::Stale { .. }) => {}
        other => panic!("expected a stale error, got {other:?}"),
    }
}

#[test]
fn editing_from_memory_checks_the_package_before_saving() {
    let Some(pkg) = two_device_copy("write-from-memory") else {
        return;
    };
    let loaded = ob_format::open(&pkg).unwrap();
    assert!(!ob_format::changed_since(&loaded));

    // Another device saves, so the copy in memory is out of date.
    let mut other = Editor::open(&pkg, DeviceIdentity::generate("other")).unwrap();
    other.set_budgeted(month(FUTURE), GROCERIES, m("20")).unwrap();
    other.save().unwrap().unwrap();
    assert!(ob_format::changed_since(&loaded));
    let mut stale = Editor::from_loaded(loaded, me()).unwrap();
    stale.set_budgeted(month(FUTURE), GROCERIES, m("10")).unwrap();
    match stale.save() {
        Err(Error::Stale { .. }) => {}
        other => panic!("expected a stale error, got {other:?}"),
    }

    // A current copy saves without reading the package first, and the budget it returns is
    // current too.
    let fresh = ob_format::open(&pkg).unwrap();
    let mut ed = Editor::from_loaded(fresh, me()).unwrap();
    ed.set_budgeted(month(FUTURE), GROCERIES, m("30")).unwrap();
    let (_, after) = ed.save_verified().unwrap().unwrap();
    assert!(!ob_format::changed_since(&after));
    assert_eq!(after.knowledge, ob_format::open(&pkg).unwrap().knowledge);
}

#[test]
fn preview_writes_nothing() {
    let Some(pkg) = corpus_copy("46-", "write-preview") else {
        return;
    };
    let before = files_under(&pkg);
    let mut ed = Editor::open(&pkg, me()).unwrap();
    assert!(ed.preview().is_none());
    ed.set_budgeted(month(FUTURE), RENT, m("5")).unwrap();
    let p = ed.preview().unwrap();
    assert_eq!(p.json["items"].as_array().unwrap().len(), 2);
    drop(ed);
    assert_eq!(files_under(&pkg), before);
}

#[test]
fn invalid_edits_are_rejected_and_nothing_is_written() {
    let Some(pkg) = corpus_copy("50-", "write-invalid") else {
        return;
    };
    let before = files_under(&pkg);
    let mut ed = Editor::open(&pkg, me()).unwrap();
    assert!(matches!(
        ed.set_budgeted(month("2016-10"), "NOPE", m("5")),
        Err(Error::EntityNotFound(_))
    ));
    assert!(matches!(
        ed.set_budgeted(month("2016-10"), ids::IMMEDIATE_INCOME, m("5")),
        Err(Error::EntityNotFound(_))
    ));
    let tx = NewTransaction {
        account_id: "missing".into(),
        date: "2016-10-01".parse().unwrap(),
        amount: m("1"),
        payee: PayeeRef::None,
        category_id: None,
        memo: None,
        cleared: false,
        splits: vec![],
    };
    assert!(ed.add_transaction(tx).is_err());
    assert!(!ed.has_changes());
    assert!(ed.save().unwrap().is_none());
    assert_eq!(files_under(&pkg), before);
}

/// Our diff items carry at least every key YNAB writes for the same entity type.
#[test]
fn items_have_the_keys_ynab_writes() {
    let Some((_, ynab_pkg)) = snapshots().into_iter().find(|(n, _)| n.starts_with("50-")) else {
        return;
    };
    let mut ynab_keys: std::collections::BTreeMap<String, BTreeSet<String>> = Default::default();
    // YNAB's own diffs: the corpus, plus device B's diff in test-budgets/ (which has monthly budgets).
    let mut sources = files_under(&ynab_pkg);
    if let Some(dir) = test_budgets_dir() {
        sources.extend(files_under(&dir));
    }
    // Only diffs YNAB itself wrote: skip device folders whose .ydevice identifies this app.
    let ours: BTreeSet<String> = sources
        .iter()
        .filter(|p| p.extension().is_some_and(|x| x == "ydevice"))
        .filter_map(|p| serde_json::from_slice::<Value>(&std::fs::read(p).unwrap()).ok())
        .filter(|d| {
            d["YNABVersion"]
                .as_str()
                .is_some_and(|v| v.starts_with("open-budget") || v.starts_with("Jolly Budget"))
        })
        .filter_map(|d| d["deviceGUID"].as_str().map(str::to_owned))
        .collect();
    for f in sources.into_iter().filter(|p| {
        p.extension().is_some_and(|x| x == "ydiff")
            && !p
                .parent()
                .and_then(|d| d.file_name())
                .is_some_and(|d| ours.contains(&*d.to_string_lossy()))
    }) {
        let v: Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
        for item in v["items"].as_array().unwrap() {
            let ty = item["entityType"].as_str().unwrap().to_owned();
            ynab_keys
                .entry(ty)
                .or_default()
                .extend(item.as_object().unwrap().keys().cloned());
            for sub in item["subTransactions"].as_array().into_iter().flatten() {
                ynab_keys
                    .entry("subTransaction".into())
                    .or_default()
                    .extend(sub.as_object().unwrap().keys().cloned());
            }
        }
    }

    let Some(pkg) = corpus_copy("46-", "write-keys") else {
        return;
    };
    let mut ed = Editor::open(&pkg, me()).unwrap();
    ed.set_budgeted(month(FUTURE), RENT, m("5")).unwrap();
    ed.add_transaction(NewTransaction {
        account_id: SAVINGS.into(),
        date: "2016-10-01".parse().unwrap(),
        amount: m("-1"),
        payee: PayeeRef::Name("Somebody New".into()),
        category_id: Some(RENT.into()),
        memo: None,
        cleared: false,
        splits: vec![],
    })
    .unwrap();
    // Entities read from the snapshot (which drops nulls) get YNAB's keys back when edited.
    let existing = ed
        .budget()
        .unwrap()
        .live_transactions()
        .find(|t| t.transfer_transaction_id.is_none())
        .unwrap()
        .header
        .entity_id
        .clone();
    ed.edit_transaction(
        &existing,
        ob_format::TransactionChanges {
            date: Some("2016-10-02".parse().unwrap()),
            ..Default::default()
        },
    )
    .unwrap();
    ed.set_category_note(RENT, Some("note")).unwrap();
    ed.rename_category("A7", "Bills").unwrap();
    ed.add_transaction(NewTransaction {
        account_id: SAVINGS.into(),
        date: "2016-10-03".parse().unwrap(),
        amount: m("-3"),
        payee: PayeeRef::None,
        category_id: None,
        memo: None,
        cleared: false,
        splits: vec![split("-1", RENT, None), split("-2", GROCERIES, None)],
    })
    .unwrap();
    let preview = ed.preview().unwrap();
    let mut checked = BTreeSet::new();
    let mut check = |item: &Value, ty: &str| {
        let ours: BTreeSet<String> = item.as_object().unwrap().keys().cloned().collect();
        if let Some(theirs) = ynab_keys.get(ty) {
            let missing: Vec<_> = theirs.difference(&ours).collect();
            assert!(missing.is_empty(), "{ty} item lacks {missing:?}: {item}");
            // Nor any key YNAB never writes: a child list such as "subCategories": null makes
            // YNAB 4 drop the children and refuse to load the budget.
            let extra: Vec<_> = ours.difference(theirs).collect();
            assert!(
                extra.is_empty(),
                "{ty} item has keys YNAB never writes: {extra:?}: {item}"
            );
            checked.insert(ty.to_owned());
        }
    };
    for item in preview.json["items"].as_array().unwrap() {
        check(item, item["entityType"].as_str().unwrap());
        for sub in item["subTransactions"].as_array().into_iter().flatten() {
            check(sub, "subTransaction");
        }
    }
    let mut expected = vec![
        "monthlyCategoryBudget",
        "transaction",
        "payee",
        "category",
        "masterCategory",
        "subTransaction",
    ];
    if test_budgets_dir().is_some() {
        expected.push("monthlyBudget");
    }
    for ty in expected {
        assert!(checked.contains(ty), "no YNAB {ty} item to compare with");
    }
    for header in [
        "publishTime",
        "startVersion",
        "endVersion",
        "deviceGUID",
        "shortDeviceId",
        "dataVersion",
        "budgetDataGUID",
        "formatVersion",
    ] {
        assert!(preview.json.get(header).is_some(), "diff lacks {header}");
    }
}

#[test]
fn deleted_account_is_refused() {
    let Some(pkg) = corpus_copy("50-", "write-deleted-account") else {
        return;
    };
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let err = ed
        .add_transaction(NewTransaction {
            account_id: SAVINGS.into(),
            date: "2016-10-01".parse().unwrap(),
            amount: m("-1"),
            payee: PayeeRef::None,
            category_id: None,
            memo: None,
            cleared: false,
            splits: vec![],
        })
        .unwrap_err();
    assert!(err.to_string().contains("deleted"), "{err}");
}

fn new_account(name: &str, on_budget: bool, balance: &str) -> ob_format::NewAccount {
    ob_format::NewAccount {
        name: name.into(),
        account_type: ob_model::AccountType::Checking,
        on_budget,
        balance: m(balance),
        date: "2026-11-01".parse().unwrap(),
    }
}

#[test]
fn accounts_transfers_and_splits_round_trip() {
    let Some(pkg) = two_device_copy("write-accounts") else {
        return;
    };
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let checking = ed
        .add_account(new_account("Checking", true, "1000"))
        .unwrap();
    let invest = ed
        .add_account(new_account("Investments", false, "0"))
        .unwrap();
    assert!(
        ed.add_account(new_account("checking", true, "1")).is_err(),
        "duplicate name"
    );

    // On budget to on budget: no category. On budget to off budget: needs one.
    let (out_id, in_id) = ed
        .add_transfer(ob_format::NewTransfer {
            from_account_id: checking.clone(),
            to_account_id: SAVINGS.into(),
            date: "2026-11-02".parse().unwrap(),
            amount: m("200"),
            category_id: None,
            memo: Some("to savings".into()),
            cleared: true,
        })
        .unwrap();
    let to_invest = ob_format::NewTransfer {
        from_account_id: checking.clone(),
        to_account_id: invest.clone(),
        date: "2026-11-03".parse().unwrap(),
        amount: m("50"),
        category_id: None,
        memo: None,
        cleared: false,
    };
    assert!(
        ed.add_transfer(to_invest.clone()).is_err(),
        "crossing the budget needs a category"
    );
    ed.add_transfer(ob_format::NewTransfer {
        category_id: Some(EMERGENCY.into()),
        ..to_invest
    })
    .unwrap();

    // A split purchase: 45 groceries + 15 household goods.
    let split_id = ed
        .add_transaction(NewTransaction {
            account_id: checking.clone(),
            date: "2026-11-04".parse().unwrap(),
            amount: m("-60"),
            payee: PayeeRef::Name("Supermarket".into()),
            category_id: None,
            memo: None,
            cleared: false,
            splits: vec![
                ob_format::NewSplit {
                    amount: m("-45"),
                    category_id: Some(GROCERIES.into()),
                    memo: Some("food".into()),
                },
                ob_format::NewSplit {
                    amount: m("-15"),
                    category_id: Some(HOUSEHOLD.into()),
                    memo: None,
                },
            ],
        })
        .unwrap();
    let bad_split = NewTransaction {
        account_id: checking.clone(),
        date: "2026-11-04".parse().unwrap(),
        amount: m("-60"),
        payee: PayeeRef::None,
        category_id: None,
        memo: None,
        cleared: false,
        splits: vec![
            ob_format::NewSplit {
                amount: m("-59"),
                category_id: None,
                memo: None,
            },
            ob_format::NewSplit {
                amount: m("-2"),
                category_id: None,
                memo: None,
            },
        ],
    };
    assert!(ed
        .add_transaction(bad_split)
        .unwrap_err()
        .to_string()
        .contains("add up to"));

    // The split is published as one item with its lines nested and versioned.
    let preview = ed.preview().unwrap();
    let split_item = preview.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["entityId"] == split_id.as_str())
        .unwrap();
    let lines = split_item["subTransactions"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    for l in lines {
        assert_eq!(l["entityType"], "subTransaction");
        assert_eq!(l["parentTransactionId"], split_id.as_str());
        assert!(l["entityVersion"].as_str().unwrap().starts_with("C-"));
    }
    assert!(
        !preview.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["entityType"] == "subTransaction"),
        "no flat sub-transaction items"
    );
    ed.save().unwrap().unwrap();

    let after = ob_format::open(&pkg).unwrap();
    assert!(after.report.orphans.is_empty() && after.report.conflicts.is_empty());
    let b = &after.budget;
    let acct = |id: &str| b.account(id).unwrap();
    assert!(acct(&checking).on_budget && !acct(&invest).on_budget);
    for id in [&checking, &invest] {
        assert!(
            b.payee(&ob_model::ids::transfer_payee(id)).is_some(),
            "transfer payee for {id}"
        );
    }
    let tx = |id: &str| {
        b.transactions
            .iter()
            .find(|t| t.header.entity_id == id)
            .unwrap()
    };
    let (out_tx, in_tx) = (tx(&out_id), tx(&in_id));
    assert_eq!((out_tx.amount, in_tx.amount), (m("-200"), m("200")));
    assert_eq!(
        out_tx.transfer_transaction_id.as_deref(),
        Some(in_id.as_str())
    );
    assert_eq!(
        in_tx.transfer_transaction_id.as_deref(),
        Some(out_id.as_str())
    );
    assert_eq!(
        out_tx.payee_id.as_deref(),
        Some(ob_model::ids::transfer_payee(SAVINGS).as_str())
    );
    assert_eq!(out_tx.category_id, None);
    let split = tx(&split_id);
    assert!(split.is_split());
    assert_eq!(split.splits().len(), 2);
    assert_eq!(
        split.splits().iter().map(|s| s.amount).sum::<Money>(),
        m("-60")
    );

    // Deleting one side of a transfer deletes both.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    ed.delete_transaction(&in_id).unwrap();
    assert_eq!(ed.pending().count(), 2);
    // Deleting a split re-publishes it with its lines.
    ed.delete_transaction(&split_id).unwrap();
    let item = ed
        .pending()
        .find(|i| i["entityId"] == split_id.as_str())
        .unwrap()
        .clone();
    assert_eq!(item["subTransactions"].as_array().map(Vec::len), Some(2));
    ed.save().unwrap().unwrap();
    let after = ob_format::open(&pkg).unwrap();
    for id in [&out_id, &in_id, &split_id] {
        assert!(
            after
                .budget
                .transactions
                .iter()
                .find(|t| &t.header.entity_id == id)
                .unwrap()
                .header
                .is_tombstone,
            "{id}"
        );
    }
}

#[test]
fn transfers_and_splits_in_the_budget_maths() {
    let Some(pkg) = two_device_copy("write-maths") else {
        return;
    };
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let checking = ed
        .add_account(new_account("Checking", true, "1000"))
        .unwrap();
    let invest = ed
        .add_account(new_account("Investments", false, "0"))
        .unwrap();
    ed.add_transfer(ob_format::NewTransfer {
        from_account_id: checking.clone(),
        to_account_id: SAVINGS.into(),
        date: "2026-11-02".parse().unwrap(),
        amount: m("200"),
        category_id: None,
        memo: None,
        cleared: true,
    })
    .unwrap();
    ed.add_transfer(ob_format::NewTransfer {
        from_account_id: checking.clone(),
        to_account_id: invest,
        date: "2026-11-03".parse().unwrap(),
        amount: m("50"),
        category_id: Some(EMERGENCY.into()),
        memo: None,
        cleared: false,
    })
    .unwrap();
    ed.add_transaction(NewTransaction {
        account_id: checking,
        date: "2026-11-04".parse().unwrap(),
        amount: m("-60"),
        payee: PayeeRef::Name("Supermarket".into()),
        category_id: None,
        memo: None,
        cleared: false,
        splits: vec![
            ob_format::NewSplit {
                amount: m("-45"),
                category_id: Some(GROCERIES.into()),
                memo: None,
            },
            ob_format::NewSplit {
                amount: m("-15"),
                category_id: Some(HOUSEHOLD.into()),
                memo: None,
            },
        ],
    })
    .unwrap();
    let budget = ed.budget().unwrap();
    let months = ob_engine::compute_months(&budget, month("2026-12"));
    let get = |mo: &str| months.iter().find(|s| s.month == month(mo)).unwrap();
    let (nov, dec) = (get("2026-11"), get("2026-12"));
    let act = |c: &str| nov.category(c).map_or(Money::ZERO, |c| c.activity);
    // The 1000 starting balance is income for November; the transfer to savings moves no budget.
    assert_eq!(nov.immediate_income, m("1000"));
    assert_eq!(nov.available, m("1010"));
    assert_eq!(
        (act(GROCERIES), act(HOUSEHOLD), act(EMERGENCY)),
        (m("-45"), m("-15"), m("-50"))
    );
    // Unbudgeted spending comes out of December's Available.
    assert_eq!(dec.overspent_last_month, m("-110"));
    assert_eq!(dec.available, m("900"));
    let bal: std::collections::HashMap<String, Money> = ob_engine::account_balances(&budget)
        .into_iter()
        .map(|a| (a.name, a.working))
        .collect();
    assert_eq!(bal["Checking"], m("690"));
    assert_eq!(bal["Savings Account"], m("110"));
    assert_eq!(bal["Investments"], m("50"));
}

fn raw_items(pkg: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    for f in files_under(pkg) {
        if f.extension().is_some_and(|x| x == "ydiff") {
            let v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
            out.extend(v["items"].as_array().unwrap().iter().cloned());
        }
    }
    out
}

fn split(amount: &str, category: &str, memo: Option<&str>) -> ob_format::NewSplit {
    ob_format::NewSplit {
        amount: m(amount),
        category_id: Some(category.into()),
        memo: memo.map(Into::into),
    }
}

/// Edits the way YNAB 4 was seen to make them in Test 46c: a changed split keeps its
/// line IDs, a payee's autofill follows the latest amount, and a transfer's date and
/// amount change on both sides.
#[test]
fn editing_transactions_like_ynab() {
    use ob_format::TransactionChanges;
    let Some(pkg) = two_device_copy("write-edit-tx") else {
        return;
    };
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let checking = ed
        .add_account(new_account("Checking", true, "1000"))
        .unwrap();
    let split_id = ed
        .add_transaction(NewTransaction {
            account_id: checking.clone(),
            date: "2026-11-04".parse().unwrap(),
            amount: m("-60"),
            payee: PayeeRef::Name("Supermarket".into()),
            category_id: None,
            memo: None,
            cleared: false,
            splits: vec![
                split("-45", GROCERIES, Some("food")),
                split("-15", HOUSEHOLD, None),
            ],
        })
        .unwrap();
    let (out_id, in_id) = ed
        .add_transfer(ob_format::NewTransfer {
            from_account_id: checking.clone(),
            to_account_id: SAVINGS.into(),
            date: "2026-11-02".parse().unwrap(),
            amount: m("200"),
            category_id: None,
            memo: None,
            cleared: true,
        })
        .unwrap();
    ed.save().unwrap().unwrap();
    let before = ob_format::open(&pkg).unwrap();
    let old_lines: Vec<String> = before
        .budget
        .transactions
        .iter()
        .find(|t| t.header.entity_id == split_id)
        .unwrap()
        .splits()
        .iter()
        .map(|s| s.header.entity_id.clone())
        .collect();

    // The edit you made in YNAB: 45/15 → 54/6.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    ed.edit_transaction(
        &split_id,
        TransactionChanges {
            splits: Some(vec![
                split("-54", GROCERIES, Some("food")),
                split("-6", HOUSEHOLD, None),
            ]),
            ..Default::default()
        },
    )
    .unwrap();
    // Invalid edits change nothing.
    for bad in [
        TransactionChanges {
            amount: Some(m("-70")),
            ..Default::default()
        },
        TransactionChanges {
            splits: Some(vec![split("-60", GROCERIES, None)]),
            ..Default::default()
        },
        TransactionChanges {
            splits: Some(vec![
                split("-50", GROCERIES, None),
                split("-5", HOUSEHOLD, None),
            ]),
            ..Default::default()
        },
    ] {
        assert!(matches!(
            ed.edit_transaction(&split_id, bad),
            Err(Error::InvalidEdit(_))
        ));
    }
    assert!(matches!(
        ed.edit_transaction(
            &out_id,
            TransactionChanges {
                category_id: Some(Some(GROCERIES.into())),
                ..Default::default()
            }
        ),
        Err(Error::InvalidEdit(_))
    ));
    // Moving a transfer moves both sides.
    ed.edit_transaction(
        &out_id,
        TransactionChanges {
            date: Some("2026-11-05".parse().unwrap()),
            amount: Some(m("-150")),
            memo: Some(Some("moved".into())),
            flag: Some(Some("Blue".into())),
            check_number: Some(Some("0042".into())),
            ..Default::default()
        },
    )
    .unwrap();
    ed.save().unwrap().unwrap();

    let after = ob_format::open(&pkg).unwrap();
    assert!(after.report.conflicts.is_empty() && after.report.orphans.is_empty());
    let b = &after.budget;
    let tx = |id: &str| {
        b.transactions
            .iter()
            .find(|t| t.header.entity_id == id)
            .unwrap()
    };
    assert_eq!(tx(&out_id).flag.as_deref(), Some("Blue"));
    assert_eq!(tx(&out_id).check_number, Some(serde_json::json!("0042")));
    assert!(tx(&in_id).flag.is_none());
    let lines: Vec<_> = tx(&split_id)
        .splits()
        .iter()
        .map(|s| {
            (
                s.header.entity_id.clone(),
                s.amount,
                s.category_id.clone().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        lines,
        [
            (old_lines[0].clone(), m("-54"), GROCERIES.to_string()),
            (old_lines[1].clone(), m("-6"), HOUSEHOLD.to_string()),
        ]
    );
    let supermarket = b
        .payees
        .iter()
        .find(|p| p.name.as_deref() == Some("Supermarket"))
        .unwrap();
    assert_eq!(supermarket.auto_fill_amount, Some(m("-60")));
    assert_eq!(
        supermarket.auto_fill_category_id, None,
        "a split leaves no autofill category"
    );
    let (o, i) = (tx(&out_id), tx(&in_id));
    assert_eq!((o.amount, i.amount), (m("-150"), m("150")));
    assert_eq!(
        (o.date.to_string(), i.date.to_string()),
        ("2026-11-05".into(), "2026-11-05".into())
    );
    assert_eq!(
        (o.memo.as_deref(), i.memo.as_deref()),
        (Some("moved"), None)
    );

    let mut ed = Editor::open(&pkg, me()).unwrap();
    ed.edit_transaction(
        &split_id,
        TransactionChanges {
            splits: Some(vec![
                split("-50", GROCERIES, None),
                split("-6", HOUSEHOLD, None),
                split("-4", GROCERIES, None),
            ]),
            ..Default::default()
        },
    )
    .unwrap();
    let staged = ed.budget().unwrap();
    let third = staged
        .live_transactions()
        .find(|t| t.header.entity_id == split_id)
        .unwrap()
        .splits()
        .iter()
        .find(|line| line.amount == m("-4"))
        .unwrap()
        .header
        .entity_id
        .clone();
    ed.edit_transaction(
        &split_id,
        TransactionChanges {
            splits: Some(vec![
                split("-56", GROCERIES, None),
                split("-4", GROCERIES, None),
            ]),
            removed_split_ids: vec![old_lines[1].clone()],
            ..Default::default()
        },
    )
    .unwrap();
    ed.save().unwrap().unwrap();
    let reloaded = ob_format::open(&pkg).unwrap();
    let retained: Vec<_> = reloaded
        .budget
        .live_transactions()
        .find(|t| t.header.entity_id == split_id)
        .unwrap()
        .splits()
        .iter()
        .filter(|line| !line.header.is_tombstone)
        .map(|line| line.header.entity_id.as_str())
        .collect();
    assert_eq!(retained, [old_lines[0].as_str(), third.as_str()]);

    // Un-splitting deletes the lines; fewer lines deletes the extras.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    ed.edit_transaction(
        &split_id,
        TransactionChanges {
            category_id: Some(Some(GROCERIES.into())),
            payee: Some(PayeeRef::Name("Corner Shop".into())),
            ..Default::default()
        },
    )
    .unwrap();
    ed.save().unwrap().unwrap();
    let after = ob_format::open(&pkg).unwrap();
    let t = after
        .budget
        .transactions
        .iter()
        .find(|t| t.header.entity_id == split_id)
        .unwrap();
    assert_eq!(t.category_id.as_deref(), Some(GROCERIES));
    assert!(t.splits().iter().all(|s| s.header.is_tombstone));
    assert!(!t.is_split());
    let months = ob_engine::compute_months(&after.budget, month("2026-11"));
    let nov = months.last().unwrap();
    assert_eq!(nov.category(GROCERIES).unwrap().activity, m("-60"));
    assert!(nov.category(HOUSEHOLD).is_none_or(|c| c.activity.is_zero()));

    // Every item still has the keys YNAB writes.
    for item in raw_items(&pkg) {
        if item["entityType"] == "subTransaction" {
            panic!("sub-transactions must stay nested: {item}");
        }
    }
}

#[test]
fn categories_and_closing_accounts() {
    let Some(pkg) = two_device_copy("write-categories") else {
        return;
    };
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let master = ed.add_master_category("Hobbies").unwrap();
    let first = ed.add_category(&master, "Climbing").unwrap();
    let second = ed.add_category(&master, "Books").unwrap();
    assert!(
        ed.add_master_category("hobbies").is_err(),
        "duplicate master"
    );
    assert!(
        ed.add_category(&master, "books").is_err(),
        "duplicate category"
    );
    assert!(ed.add_category(ids::HIDDEN_MASTER, "Nope").is_err());
    ed.rename_category(&second, "Reading").unwrap();
    ed.set_category_note(&first, Some("gym fees")).unwrap();
    ed.set_category_note(RENT, Some("due on the 1st")).unwrap();
    ed.set_budgeted(month("2026-11"), &first, m("30")).unwrap();
    ed.add_transaction(NewTransaction {
        account_id: SAVINGS.into(),
        date: "2026-11-22".parse().unwrap(),
        amount: m("-12"),
        payee: PayeeRef::Name("Bookshop".into()),
        category_id: Some(second.clone()),
        memo: None,
        cleared: false,
        splits: vec![],
    })
    .unwrap();
    assert!(
        matches!(ed.delete_category(&second), Err(Error::InvalidEdit(_))),
        "used by a transaction"
    );
    assert!(
        matches!(ed.delete_category(&master), Err(Error::InvalidEdit(_))),
        "not empty"
    );
    ed.save().unwrap().unwrap();

    let after = ob_format::open(&pkg).unwrap();
    let cats = after.budget.live_categories();
    let (hobbies, subs) = cats
        .iter()
        .find(|(m, _)| m.header.entity_id == master)
        .unwrap();
    assert_eq!(hobbies.name, "Hobbies");
    // As YNAB 4's "+" does (Test 52): first, halfway between 0 and the first master's index.
    let first_before = cats
        .iter()
        .filter(|(m, _)| m.header.entity_id != master)
        .filter_map(|(m, _)| m.sortable_index)
        .filter(|i| *i > 0)
        .min()
        .unwrap();
    assert_eq!(hobbies.sortable_index, Some(first_before / 2));
    let names: Vec<_> = subs
        .iter()
        .map(|c| (c.name.as_str(), c.sortable_index))
        .collect();
    assert_eq!(
        names,
        [("Climbing", Some(0)), ("Reading", Some(1073741823))]
    );
    assert_eq!(subs[0].note.as_deref(), Some("gym fees"));
    let rent = cats
        .iter()
        .flat_map(|(_, s)| s.iter())
        .find(|c| c.header.entity_id == RENT)
        .unwrap();
    assert_eq!(rent.note.as_deref(), Some("due on the 1st"));
    let nov = ob_engine::compute_months(&after.budget, month("2026-11"))
        .pop()
        .unwrap();
    assert_eq!(nov.category(&first).unwrap().balance, m("30"));
    assert_eq!(nov.category(&second).unwrap().balance, m("-12"));

    // Delete the unused category, then close and reopen an account.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    ed.delete_category(&first).unwrap();
    let closed = ed.budget().unwrap().account(SAVINGS).unwrap().hidden;
    assert!(ed.set_account_closed(SAVINGS, !closed).is_ok());
    assert!(
        ed.set_account_closed(SAVINGS, !closed).is_err(),
        "already in that state"
    );
    ed.save().unwrap().unwrap();
    let after = ob_format::open(&pkg).unwrap();
    assert_eq!(after.budget.account(SAVINGS).unwrap().hidden, !closed);
    let cats = after.budget.live_categories();
    let (_, subs) = cats
        .iter()
        .find(|(m, _)| m.header.entity_id == master)
        .unwrap();
    assert_eq!(
        subs.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["Reading"]
    );
}

/// The value with every object's keys in sorted order (snapshots and diffs order them differently).
fn canonical(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let sorted: std::collections::BTreeMap<_, _> =
                o.iter().map(|(k, x)| (k.clone(), canonical(x))).collect();
            Value::Object(sorted.into_iter().collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

fn test_budget(prefix: &str) -> Option<PathBuf> {
    let dir = test_budgets_dir()?;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.extension().is_some_and(|x| x == "ynab4")
                && p.file_name().unwrap().to_string_lossy().starts_with(prefix)
        })
}

/// Repeats, with Jolly Budget on a copy of Test 46d, what was done in YNAB 4 to make Test 47
/// (four scheduled transactions, reconciling Savings at 490.00, adding a Credit Card owing
/// 500.00), and checks the result against YNAB 4's own: the same entities with the same
/// fields (IDs aside), the same balances and the same budget.
#[test]
fn schedules_reconcile_and_debt_match_ynab() {
    use ob_format::NewScheduled;
    use ob_model::Frequency;
    let (Some(src), Some(ynab)) = (test_budget("Test 46d - "), test_budget("Test 47 - ")) else {
        return;
    };
    let pkg = scratch_dir("write-47").join(src.file_name().unwrap());
    copy_dir(&src, &pkg);
    let theirs = ob_format::open(&ynab).unwrap();
    let climbing = theirs
        .budget
        .live_categories()
        .iter()
        .flat_map(|(_, s)| s.iter())
        .find(|c| c.name == "Climbing")
        .unwrap()
        .header
        .entity_id
        .clone();
    let checking = "470E8E6F-3D90-4286-A6CF-0DB007E98D36";

    let mut ed = Editor::open(&pkg, me()).unwrap();
    let sched = |payee: Option<&str>,
                 date: &str,
                 amount: &str,
                 category: Option<&str>,
                 memo: Option<&str>,
                 frequency: Frequency,
                 splits: Vec<ob_format::NewSplit>| NewScheduled {
        account_id: checking.into(),
        date: date.parse().unwrap(),
        amount: m(amount),
        payee: payee.map_or(PayeeRef::None, |p| PayeeRef::Name(p.into())),
        category_id: category.map(Into::into),
        memo: memo.map(Into::into),
        frequency,
        splits,
    };
    ed.add_scheduled(sched(
        Some("Landlord"),
        "2026-12-01",
        "-750",
        Some(RENT),
        Some("test memo"),
        Frequency::Monthly,
        vec![],
    ))
    .unwrap();
    ed.add_scheduled(sched(
        Some("Employer"),
        "2026-12-15",
        "2000",
        Some(ids::IMMEDIATE_INCOME),
        Some("memo2"),
        Frequency::TwiceAMonth,
        vec![],
    ))
    .unwrap();
    ed.add_scheduled(sched(
        None,
        "2026-11-27",
        "-60",
        None,
        None,
        Frequency::Weekly,
        vec![
            split("-10", HOUSEHOLD, Some("house-10")),
            split("-50", GROCERIES, Some("groceries-50")),
        ],
    ))
    .unwrap();
    ed.add_scheduled(sched(
        Some("Climb"),
        "2026-11-26",
        "-30",
        Some(&climbing),
        None,
        Frequency::Monthly,
        vec![],
    ))
    .unwrap();
    let r = ed
        .reconcile(SAVINGS, "2026-11-26".parse().unwrap(), m("490"))
        .unwrap();
    assert_eq!((r.reconciled, r.cleared_balance), (2, m("487.66")));
    assert_eq!(r.adjustment.as_ref().map(|a| a.1), Some(m("2.34")));
    let card = ed
        .add_account(ob_format::NewAccount {
            name: "Credit Card".into(),
            account_type: ob_model::AccountType::CreditCard,
            on_budget: true,
            balance: m("-500"),
            date: "2026-11-26".parse().unwrap(),
        })
        .unwrap();
    ed.save().unwrap().unwrap();
    let ours = ob_format::open(&pkg).unwrap();
    assert!(ours.report.conflicts.is_empty() && ours.report.orphans.is_empty());

    // Entities compared field by field, with IDs replaced by what they stand for.
    let card_ynab = theirs
        .budget
        .live_accounts()
        .find(|a| a.account_name == "Credit Card")
        .unwrap()
        .header
        .entity_id
        .clone();
    let normalize = |v: &Value, card_id: &str, payees: &ob_model::Budget| -> Value {
        let mut v = v.clone();
        let o = v.as_object_mut().unwrap();
        for k in [
            "entityId",
            "entityVersion",
            "madeWithKnowledge",
            "isResolvedConflict",
            "parentTransactionId",
            "cachedBalance",
            "subCategories",
        ] {
            o.remove(k);
        }
        o.retain(|_, x| !x.is_null() && *x != json!(false));
        if let Some(p) = o.get("payeeId").and_then(Value::as_str) {
            let name = payees
                .payee(p)
                .and_then(|p| p.name.clone())
                .unwrap_or_default();
            o.insert("payeeId".into(), json!(name));
        }
        let s = serde_json::to_string(&v)
            .unwrap()
            .replace(card_id, "<card>");
        let mut v: Value = serde_json::from_str(&s).unwrap();
        if let Some(Value::Array(subs)) = v.get_mut("subTransactions") {
            for sub in subs.iter_mut() {
                let o = sub.as_object_mut().unwrap();
                for k in [
                    "entityId",
                    "entityVersion",
                    "madeWithKnowledge",
                    "isResolvedConflict",
                    "parentTransactionId",
                ] {
                    o.remove(k);
                }
                o.retain(|_, x| !x.is_null() && *x != json!(false));
            }
            subs.sort_by_key(|s| canonical(s).to_string());
        }
        canonical(&v)
    };
    let pick = |b: &ob_format::LoadedBudget,
                card_id: &str,
                collection: &str,
                f: &dyn Fn(&Value) -> bool|
     -> Vec<Value> {
        let mut out: Vec<Value> = b.raw[collection]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| f(v))
            .map(|v| normalize(v, card_id, &b.budget))
            .collect();
        out.sort_by_key(|v| v.to_string());
        out
    };
    let is_new_sched = |v: &Value| v["isTombstone"] != json!(true);
    assert_eq!(
        pick(&ours, &card, "scheduledTransactions", &is_new_sched),
        pick(&theirs, &card_ynab, "scheduledTransactions", &is_new_sched),
        "scheduled transactions"
    );
    let savings_or_card = |v: &Value| {
        v["accountId"] == json!(SAVINGS) && v["date"] == json!("2026-11-26")
            || v["accountId"]
                .as_str()
                .is_some_and(|a| a == card || a == card_ynab)
    };
    assert_eq!(
        pick(&ours, &card, "transactions", &savings_or_card),
        pick(&theirs, &card_ynab, "transactions", &savings_or_card),
        "adjustment and starting balance"
    );
    let reconciled = |b: &ob_format::LoadedBudget| -> Vec<(String, String)> {
        let mut v: Vec<_> = b
            .budget
            .live_transactions()
            .filter(|t| t.account_id == SAVINGS)
            .map(|t| (t.date.to_string(), format!("{:?}", t.cleared)))
            .collect();
        v.sort();
        v
    };
    assert_eq!(reconciled(&ours), reconciled(&theirs));
    let debt_master = |v: &Value| v["entityId"] == json!(ids::PRE_YNAB_DEBT_MASTER);
    assert_eq!(
        pick(&ours, &card, "masterCategories", &debt_master),
        pick(&theirs, &card_ynab, "masterCategories", &debt_master)
    );
    let debt_category =
        |b: &ob_format::LoadedBudget, card_id: &str| -> Vec<(String, Option<i64>, String)> {
            b.budget
                .categories_in(ids::PRE_YNAB_DEBT_MASTER)
                .iter()
                .map(|c| {
                    (
                        c.header.entity_id.replace(card_id, "<card>"),
                        c.sortable_index,
                        c.name.clone(),
                    )
                })
                .collect()
        };
    assert_eq!(
        debt_category(&ours, &card),
        debt_category(&theirs, &card_ynab)
    );
    let account = |b: &ob_format::LoadedBudget, id: &str| b.budget.account(id).unwrap().clone();
    let (a, t) = (account(&ours, &card), account(&theirs, &card_ynab));
    assert_eq!(
        (a.sortable_index, a.account_type.clone(), a.on_budget),
        (t.sortable_index, t.account_type.clone(), t.on_budget)
    );
    let mcb_month = |b: &ob_format::LoadedBudget, card_id: &str| -> Vec<String> {
        b.budget
            .monthly_budgets
            .iter()
            .flat_map(|mb| mb.category_budgets().iter().map(move |c| (mb.month(), c)))
            .filter(|(_, c)| c.category_id == ids::pre_ynab_debt_category(card_id))
            .map(|(m, c)| format!("{m} {:?} {:?}", c.overspending_handling, c.budgeted))
            .collect()
    };
    assert_eq!(mcb_month(&ours, &card), mcb_month(&theirs, &card_ynab));
    let (sa, st) = (account(&ours, SAVINGS), account(&theirs, SAVINGS));
    assert_eq!(sa.last_reconciled_date, st.last_reconciled_date);
    assert_eq!(st.last_reconciled_balance, Some(m("2.34")), "YNAB's quirk");
    assert_eq!(
        sa.last_reconciled_balance,
        Some(m("490")),
        "ours: the reconciled balance"
    );

    // The same balances and budget.
    let balances = |b: &ob_format::LoadedBudget| -> Vec<(String, Money, Money)> {
        ob_engine::account_balances(&b.budget)
            .into_iter()
            .map(|a| (a.name, a.cleared, a.working))
            .collect()
    };
    assert_eq!(balances(&ours), balances(&theirs));
    type MonthRow = (String, Money, Vec<(String, Money)>);
    let months = |b: &ob_format::LoadedBudget| -> Vec<MonthRow> {
        ob_engine::compute_months(&b.budget, month("2027-01"))
            .into_iter()
            .filter(|s| s.month >= month("2026-11"))
            .map(|s| {
                let cats = s
                    .categories
                    .iter()
                    .map(|c| {
                        (
                            c.category_id
                                .replace(&card, "<card>")
                                .replace(&card_ynab, "<card>"),
                            c.balance,
                        )
                    })
                    .collect();
                (s.month.to_string(), s.available, cats)
            })
            .collect()
    };
    assert_eq!(months(&ours), months(&theirs));
    let avail: Vec<Money> = months(&theirs).iter().map(|m| m.1).collect();
    assert_eq!(
        avail,
        [m("1457.34"), m("1370"), m("1270")],
        "as YNAB 4 showed"
    );
}

/// Test 47b: when YNAB 4 opened the budget Jolly Budget wrote, on 2026-11-27, it entered the two
/// scheduled transactions then due (26th and 27th) and moved both schedules on. Entering them
/// with Jolly Budget from the same starting point writes the same entities, IDs included.
#[test]
fn entering_due_schedules_matches_ynab() {
    let Some(src) = test_budget("Test 47b - ") else {
        return;
    };
    let ynab = ob_format::open(&src).unwrap();
    // The budget as YNAB found it: without the diff YNAB wrote when it entered them.
    let pkg = scratch_dir("write-47b").join(src.file_name().unwrap());
    copy_dir(&src, &pkg);
    let ynab_diff = files_under(&pkg)
        .into_iter()
        .find(|f| f.to_string_lossy().ends_with("_B-138.ydiff"))
        .unwrap();
    let theirs: Value = serde_json::from_slice(&std::fs::read(&ynab_diff).unwrap()).unwrap();
    std::fs::remove_file(&ynab_diff).unwrap();

    let mut ed = Editor::open(&pkg, me()).unwrap();
    let report = ed
        .enter_due_scheduled("2026-11-27".parse().unwrap())
        .unwrap();
    assert_eq!(report.entered.len(), 2);
    assert!(
        report.skipped.is_empty(),
        "the twice-a-month one is not due until 15/12"
    );
    let preview = ed.preview().unwrap();
    let strip = |v: &Value| -> Value {
        let mut v = v.clone();
        let o = v.as_object_mut().unwrap();
        for k in ["entityVersion", "madeWithKnowledge", "isResolvedConflict"] {
            o.remove(k);
        }
        if let Some(Value::Array(subs)) = o.get_mut("subTransactions") {
            for sub in subs.iter_mut() {
                let so = sub.as_object_mut().unwrap();
                for k in ["entityVersion", "madeWithKnowledge", "isResolvedConflict"] {
                    so.remove(k);
                }
            }
        }
        canonical(&v)
    };
    let items = |d: &Value| -> Vec<Value> {
        let mut v: Vec<Value> = d["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["entityType"] != json!("payee"))
            .map(strip)
            .collect();
        v.sort_by_key(|i| i["entityId"].to_string());
        v
    };
    assert_eq!(items(&preview.json), items(&theirs));
    ed.save().unwrap().unwrap();

    let ours = ob_format::open(&pkg).unwrap();
    let balances = |b: &ob_format::LoadedBudget| -> Vec<(String, Money)> {
        ob_engine::account_balances(&b.budget)
            .into_iter()
            .map(|a| (a.name, a.working))
            .collect()
    };
    assert_eq!(balances(&ours), balances(&ynab));
    let checking = balances(&ours)
        .into_iter()
        .find(|a| a.0 == "Checking")
        .unwrap();
    assert_eq!(checking.1, m("810"), "as YNAB 4 showed");
    let dec = |b: &ob_format::LoadedBudget| {
        ob_engine::compute_months(&b.budget, month("2026-12"))
            .pop()
            .unwrap()
            .available
    };
    assert_eq!((dec(&ours), dec(&ynab)), (m("1310"), m("1310")));

    // Entering again changes nothing; approving clears the "needs approval" state.
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let again = ed
        .enter_due_scheduled("2026-11-27".parse().unwrap())
        .unwrap();
    assert!(again.entered.is_empty());
    assert!(!ed.has_changes());
    for (id, _, _) in &report.entered {
        ed.approve_transaction(id).unwrap();
        assert!(ed.approve_transaction(id).is_err());
    }
    ed.save().unwrap().unwrap();
    let after = ob_format::open(&pkg).unwrap();
    assert!(after
        .budget
        .live_transactions()
        .all(|t| t.accepted != Some(false)));
}

/// Test 47c: six schedules dated in the past, written by Jolly Budget (kept as "Test 47c0"),
/// then opened in YNAB 4 on 2026-11-27, which entered every missed copy. Entering them with
/// Jolly Budget from the same state writes the same entities: twice a month on two days 15
/// apart, monthly drifting from the 31st to the 30th, all missed weeks, and a one-off
/// schedule deleted once entered.
#[test]
fn entering_missed_schedules_matches_ynab() {
    let (Some(before), Some(after)) = (test_budget("Test 47c0 - "), test_budget("Test 47c - "))
    else {
        return;
    };
    let ynab_diff = files_under(&after)
        .into_iter()
        .find(|f| f.to_string_lossy().ends_with("_B-156.ydiff"))
        .unwrap();
    let theirs: Value = serde_json::from_slice(&std::fs::read(ynab_diff).unwrap()).unwrap();
    let pkg = scratch_dir("write-47c").join(before.file_name().unwrap());
    copy_dir(&before, &pkg);

    let mut ed = Editor::open(&pkg, me()).unwrap();
    let report = ed
        .enter_due_scheduled("2026-11-27".parse().unwrap())
        .unwrap();
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(report.entered.len(), 19);
    let strip = |v: &Value| -> Value {
        let mut v = v.clone();
        let o = v.as_object_mut().unwrap();
        for k in ["entityVersion", "madeWithKnowledge", "isResolvedConflict"] {
            o.remove(k);
        }
        canonical(&v)
    };
    let items = |d: &Value| -> Vec<Value> {
        let mut v: Vec<Value> = d["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["entityType"] != json!("payee"))
            .map(strip)
            .collect();
        v.sort_by_key(|i| i["entityId"].to_string());
        v
    };
    let (ours, theirs) = (items(&ed.preview().unwrap().json), items(&theirs));
    assert_eq!(ours.len(), theirs.len());
    for (a, b) in ours.iter().zip(&theirs) {
        assert_eq!(a, b);
    }
    ed.save().unwrap().unwrap();
    let ours = ob_format::open(&pkg).unwrap();
    let ynab = ob_format::open(&after).unwrap();
    let balances = |b: &ob_format::LoadedBudget| -> Vec<(String, Money)> {
        ob_engine::account_balances(&b.budget)
            .into_iter()
            .map(|a| (a.name, a.working))
            .collect()
    };
    assert_eq!(balances(&ours), balances(&ynab));
}

#[test]
fn editing_schedules() {
    use ob_format::ScheduledChanges;
    use ob_model::Frequency;
    let Some(src) = test_budget("Test 47b - ") else {
        return;
    };
    let pkg = scratch_dir("write-edit-sched").join(src.file_name().unwrap());
    copy_dir(&src, &pkg);
    let (landlord, split_id, employer) = (
        "B832BF23-F5B8-4424-9ACE-ECE85F1EA248",
        "9D4B631D-97C7-4E93-91AF-76BB260DFFDE",
        "4660523E-A669-464E-8776-E634290D3BAC",
    );
    let before = ob_format::open(&pkg).unwrap();
    let sched = |b: &ob_format::LoadedBudget, id: &str| {
        b.budget
            .scheduled_transactions
            .iter()
            .find(|s| s.transaction.header.entity_id == id)
            .unwrap()
            .clone()
    };
    let old_lines: Vec<String> = sched(&before, split_id)
        .transaction
        .splits()
        .iter()
        .map(|s| s.header.entity_id.clone())
        .collect();

    let mut ed = Editor::open(&pkg, me()).unwrap();
    ed.edit_scheduled(
        landlord,
        ScheduledChanges {
            amount: Some(m("-800")),
            memo: Some(Some("new memo".into())),
            ..Default::default()
        },
    )
    .unwrap();
    ed.edit_scheduled(
        split_id,
        ScheduledChanges {
            splits: Some(vec![
                split("-45", GROCERIES, None),
                split("-15", HOUSEHOLD, None),
            ]),
            ..Default::default()
        },
    )
    .unwrap();
    // Moving a twice-a-month schedule to the 20th stores the earlier day, 5.
    ed.edit_scheduled(
        employer,
        ScheduledChanges {
            date: Some("2026-12-20".parse().unwrap()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(ed
        .edit_scheduled(landlord, ScheduledChanges::default())
        .is_err());
    assert!(ed
        .edit_scheduled(
            split_id,
            ScheduledChanges {
                amount: Some(m("-70")),
                ..Default::default()
            }
        )
        .is_err());
    ed.save().unwrap().unwrap();

    let after = ob_format::open(&pkg).unwrap();
    assert!(after.report.conflicts.is_empty());
    let l = sched(&after, landlord);
    assert_eq!(
        (l.transaction.amount, l.transaction.memo.as_deref()),
        (m("-800"), Some("new memo"))
    );
    let s = sched(&after, split_id);
    let lines: Vec<(String, Money)> = s
        .transaction
        .splits()
        .iter()
        .map(|x| (x.header.entity_id.clone(), x.amount))
        .collect();
    assert_eq!(
        lines,
        [
            (old_lines[0].clone(), m("-45")),
            (old_lines[1].clone(), m("-15"))
        ]
    );
    let e = sched(&after, employer);
    assert_eq!(e.twice_a_month_start_day, Some(5));
    assert_eq!(e.frequency, Some(Frequency::TwiceAMonth));
    let dates: Vec<String> = ob_model::due_dates(&e, "2027-01-10".parse().unwrap(), 10)
        .iter()
        .map(|d| d.to_string())
        .collect();
    assert_eq!(dates, ["2026-12-20", "2027-01-05"]);
}

/// Test 48: two scheduled transfers made in YNAB 4 (Checking → Savings, Checking →
/// Investments off budget, with a category), which YNAB 4 entered on 27/11 after an older
/// version was loaded (so the budget lives in a second data folder, `data2-…`). Entering them
/// with Jolly Budget when they next fall due (27/12) writes what YNAB 4 wrote for 27/11, a month on.
#[test]
fn entering_scheduled_transfers_matches_ynab() {
    let Some(src) = test_budget("Test 48 - ") else {
        return;
    };
    let pkg = scratch_dir("write-48").join(src.file_name().unwrap());
    copy_dir(&src, &pkg);
    let before = ob_format::open(&pkg).unwrap();
    assert_eq!(before.meta.relative_data_folder_name, "data2-62D135B1");
    let ynab_diff = files_under(&pkg)
        .into_iter()
        .find(|f| f.to_string_lossy().ends_with("_A-102.ydiff"))
        .unwrap();
    let theirs: Value = serde_json::from_slice(&std::fs::read(ynab_diff).unwrap()).unwrap();
    let transfers = [
        "D7CCCD6E-17B8-E502-3D5C-1D2821566641",
        "C6A0CC5C-1140-2ACC-1F82-1D2870AFD3C9",
    ];

    let mut ed = Editor::open(&pkg, me()).unwrap();
    // A new device in a data folder whose knowledge already has A, B and C takes D.
    assert_eq!(ed.short_device_id(), "D");
    let report = ed
        .enter_due_scheduled("2026-12-27".parse().unwrap())
        .unwrap();
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let preview = ed.preview().unwrap();
    let strip = |v: &Value| -> Value {
        let mut v = v.clone();
        let o = v.as_object_mut().unwrap();
        for k in ["entityVersion", "madeWithKnowledge", "isResolvedConflict"] {
            o.remove(k);
        }
        canonical(&v)
    };
    let pick = |d: &Value, shift: bool| -> Vec<Value> {
        let mut v: Vec<Value> = d["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| {
                transfers
                    .iter()
                    .any(|t| i["entityId"].as_str().unwrap().starts_with(t))
            })
            .map(|i| {
                let mut s = serde_json::to_string(&strip(i)).unwrap();
                if shift {
                    s = s
                        .replace("2026-12-27", "2027-01-27")
                        .replace("2026-11-27", "2026-12-27");
                }
                serde_json::from_str(&s).unwrap()
            })
            .collect();
        v.sort_by_key(|i| i["entityId"].to_string());
        v
    };
    let (ours, theirs) = (pick(&preview.json, false), pick(&theirs, true));
    assert_eq!(
        ours.len(),
        6,
        "two transfers of two sides each, and their two schedules"
    );
    for (a, b) in ours.iter().zip(&theirs) {
        assert_eq!(a, b);
    }
    ed.save().unwrap().unwrap();
    let after = ob_format::open(&pkg).unwrap();
    assert!(after.report.conflicts.is_empty() && after.report.orphans.is_empty());
    assert_eq!(after.meta.relative_data_folder_name, "data2-62D135B1");
    let bal = |name: &str| {
        ob_engine::account_balances(&after.budget)
            .into_iter()
            .find(|a| a.name == name)
            .unwrap()
            .working
    };
    // Before: Savings 500, Investments 65; +100 and +25 more.
    assert_eq!(
        (bal("Savings Account"), bal("Investments")),
        (m("600"), m("90"))
    );
}

/// Scheduling a transfer with Jolly Budget writes the schedule as YNAB 4 does (Test 48).
#[test]
fn scheduled_transfers_match_ynab() {
    use ob_format::NewScheduledTransfer;
    use ob_model::Frequency;
    let Some(src) = test_budget("Test 48 - ") else {
        return;
    };
    let pkg = scratch_dir("write-48-add").join(src.file_name().unwrap());
    copy_dir(&src, &pkg);
    let before = ob_format::open(&pkg).unwrap();
    let theirs = |id: &str| {
        let v = before.raw["scheduledTransactions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["entityId"] == json!(id))
            .unwrap()
            .clone();
        v
    };
    let (checking, savings, investments) = (
        "470E8E6F-3D90-4286-A6CF-0DB007E98D36",
        SAVINGS,
        "22061611-5D08-4D90-9664-4C05E5DA8804",
    );
    let mut ed = Editor::open(&pkg, me()).unwrap();
    let a = ed
        .add_scheduled_transfer(NewScheduledTransfer {
            from_account_id: checking.into(),
            to_account_id: savings.into(),
            date: "2026-12-27".parse().unwrap(),
            amount: m("100"),
            category_id: None,
            memo: Some("100memo".into()),
            frequency: Frequency::Monthly,
        })
        .unwrap();
    let b = ed
        .add_scheduled_transfer(NewScheduledTransfer {
            from_account_id: checking.into(),
            to_account_id: investments.into(),
            date: "2026-12-27".parse().unwrap(),
            amount: m("25"),
            category_id: Some("A24".into()),
            memo: Some("emerg".into()),
            frequency: Frequency::Monthly,
        })
        .unwrap();
    for bad in [
        NewScheduledTransfer {
            from_account_id: checking.into(),
            to_account_id: investments.into(),
            date: "2026-12-27".parse().unwrap(),
            amount: m("25"),
            category_id: None,
            memo: None,
            frequency: Frequency::Monthly,
        },
        NewScheduledTransfer {
            from_account_id: investments.into(),
            to_account_id: checking.into(),
            date: "2026-12-27".parse().unwrap(),
            amount: m("25"),
            category_id: Some("A24".into()),
            memo: None,
            frequency: Frequency::Monthly,
        },
        NewScheduledTransfer {
            from_account_id: checking.into(),
            to_account_id: checking.into(),
            date: "2026-12-27".parse().unwrap(),
            amount: m("25"),
            category_id: None,
            memo: None,
            frequency: Frequency::Monthly,
        },
    ] {
        assert!(matches!(
            ed.add_scheduled_transfer(bad),
            Err(Error::InvalidEdit(_))
        ));
    }
    let preview = ed.preview().unwrap();
    let ours = |id: &str| {
        preview.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["entityId"] == json!(id))
            .unwrap()
            .clone()
    };
    let norm = |mut v: Value| {
        let o = v.as_object_mut().unwrap();
        for k in [
            "entityId",
            "entityVersion",
            "madeWithKnowledge",
            "isResolvedConflict",
        ] {
            o.remove(k);
        }
        o.retain(|_, x| !x.is_null() && *x != json!(false));
        canonical(&v)
    };
    assert_eq!(
        norm(ours(&a)),
        norm(theirs("D7CCCD6E-17B8-E502-3D5C-1D2821566641"))
    );
    assert_eq!(
        norm(ours(&b)),
        norm(theirs("C6A0CC5C-1140-2ACC-1F82-1D2870AFD3C9"))
    );
}

/// If YNAB 4 moves the budget to a new data folder while Jolly Budget has it open (an older
/// version loaded, or the budget compacted), saving is refused, even if the knowledge matches.
#[test]
fn saving_after_the_data_folder_moved_is_refused() {
    let Some(src) = test_budget("Test 47b - ") else {
        return;
    };
    let pkg = scratch_dir("write-moved").join(src.file_name().unwrap());
    copy_dir(&src, &pkg);
    let mut ed = Editor::open(&pkg, me()).unwrap();
    ed.set_budgeted(month("2026-12"), GROCERIES, m("10"))
        .unwrap();

    // What YNAB 4 does: a copy of the data in a new folder, and Budget.ymeta pointing at it.
    let meta_path = pkg.join("Budget.ymeta");
    let mut meta: Value = serde_json::from_slice(&std::fs::read(&meta_path).unwrap()).unwrap();
    let old = meta["relativeDataFolderName"].as_str().unwrap().to_owned();
    copy_dir(&pkg.join(&old), &pkg.join("data2-0000ABCD"));
    meta["relativeDataFolderName"] = json!("data2-0000ABCD");
    std::fs::write(&meta_path, serde_json::to_vec(&meta).unwrap()).unwrap();

    match ed.save() {
        Err(Error::Stale { now, .. }) => assert!(now.contains("new data folder"), "{now}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
    // Nothing was written, in either folder.
    let guid = me().guid;
    assert!(!pkg.join(&old).join(&guid).exists());
    assert!(!pkg.join("data2-0000ABCD").join(&guid).exists());
}

/// Test 48b: Jolly Budget scheduled a weekly transfer and entered two copies (kept as "Test 48b0");
/// approving them in YNAB 4 approved both sides of each. Jolly Budget does the same.
#[test]
fn approving_a_transfer_approves_both_sides_as_ynab() {
    let (Some(before), Some(after)) = (test_budget("Test 48b0 - "), test_budget("Test 48b - "))
    else {
        return;
    };
    let ynab_diff = files_under(&after)
        .into_iter()
        .find(|f| f.to_string_lossy().ends_with("_A-112.ydiff"))
        .unwrap();
    let theirs: Value = serde_json::from_slice(&std::fs::read(ynab_diff).unwrap()).unwrap();
    let pkg = scratch_dir("write-48b").join(before.file_name().unwrap());
    copy_dir(&before, &pkg);
    let mut ed = Editor::open(&pkg, me()).unwrap();
    assert_eq!(
        ed.approve_all(Some("470E8E6F-3D90-4286-A6CF-0DB007E98D36"))
            .unwrap(),
        2
    );
    assert_eq!(
        ed.approve_all(None).unwrap(),
        0,
        "the Savings sides were approved with them"
    );
    let strip = |v: &Value| -> Value {
        let mut v = v.clone();
        let o = v.as_object_mut().unwrap();
        for k in ["entityVersion", "madeWithKnowledge", "isResolvedConflict"] {
            o.remove(k);
        }
        canonical(&v)
    };
    let items = |d: &Value| -> Vec<Value> {
        let mut v: Vec<Value> = d["items"].as_array().unwrap().iter().map(strip).collect();
        v.sort_by_key(|i| i["entityId"].to_string());
        v
    };
    assert_eq!(items(&ed.preview().unwrap().json), items(&theirs));
}

/// A budget ZIP keeps what YNAB 4 needs to open the package as before, including each
/// device's budgetSettings.ybsettings (window state YNAB 4 writes beside the snapshot).
#[test]
fn budget_zip_round_trip_keeps_settings() {
    let Some(src) = test_budget("Test 47r - ") else {
        return;
    };
    let scratch = scratch_dir("zip-round-trip");
    let zip = scratch.join("budget.zip");
    ob_format::write_budget_zip(&src, &zip).unwrap();
    let stage = scratch.join("stage");
    std::fs::create_dir(&stage).unwrap();
    let restored = ob_format::extract_budget_zip(&zip, &stage).unwrap();
    let count = |root: &Path, ext: &str| {
        walk(root)
            .iter()
            .filter(|p| p.extension().is_some_and(|x| x == ext))
            .count()
    };
    let data = |root: &Path| {
        let meta: Value =
            serde_json::from_slice(&std::fs::read(root.join("Budget.ymeta")).unwrap()).unwrap();
        root.join(meta["relativeDataFolderName"].as_str().unwrap())
    };
    for ext in ["ydiff", "ydevice", "yfull", "ybsettings"] {
        assert_eq!(
            count(&data(&restored), ext),
            count(&data(&src), ext),
            "{ext}"
        );
    }
    let a = ob_format::open(&src).unwrap();
    let b = ob_format::open(&restored).unwrap();
    let json = |l: &ob_format::LoadedBudget| serde_json::to_value(&l.budget).unwrap();
    assert_eq!(canonical(&json(&a)), canonical(&json(&b)));
}

fn walk(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(root).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}
