//! The budgets in test-budgets/, exactly as YNAB 4 left them after they were opened
//! on a second device (a Mac) on 2026-11-26. The expected figures are what YNAB 4
//! showed on screen for these files. Skipped when the folder is absent.

use ob_model::{Money, Month, OverspendingHandling};
use std::path::{Path, PathBuf};

fn package(name_prefix: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("OB_TEST_BUDGETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-budgets"));
    let found = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.extension().is_some_and(|x| x == "ynab4")
                && p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(name_prefix)
        });
    if found.is_none() {
        eprintln!("{name_prefix} not found in test-budgets; skipping");
    }
    found
}

/// (budget, Available to Budget in Nov and Dec 2026, Rent/Mortgage balance, red arrow, account balance)
const SEEN_IN_YNAB: &[(&str, f64, f64, bool, f64)] = &[
    ("Test 36 - ", -390.0, 0.0, false, -390.0),
    ("Test 46 - ", 10.0, -100.0, true, -90.0),
];

#[test]
fn figures_match_ynab_screens() {
    let m = Money::from_f64;
    for &(prefix, available, rent, arrow, account) in SEEN_IN_YNAB {
        let Some(pkg) = package(prefix) else { continue };
        let loaded = ob_format::open(&pkg).unwrap();
        let months = ob_engine::compute_months(&loaded.budget, Month::new(2026, 12).unwrap());
        for month in ["2026-11", "2026-12"] {
            let s = months
                .iter()
                .find(|s| s.month.to_string() == month)
                .unwrap();
            assert_eq!(s.not_budgeted_last_month, m(available), "{prefix} {month}");
            assert_eq!(s.available, m(available), "{prefix} {month}");
            let rent_row = s.category("A8");
            assert_eq!(
                rent_row.map_or(Money::ZERO, |c| c.balance),
                m(rent),
                "{prefix} {month}"
            );
            assert_eq!(
                rent_row.is_some_and(|c| c.overspending == OverspendingHandling::Confined),
                arrow,
                "{prefix} {month}"
            );
        }
        let accounts = ob_engine::account_balances(&loaded.budget);
        assert_eq!(accounts[0].working, m(account), "{prefix}");
    }
}

/// Test 46b: edited by `ob` as device C, then opened in YNAB 4 on 2026-11-26. November 2026
/// matched on screen: Available 485.00, Groceries 25.00 / -12.34 / 12.66, Rent -100.00 with
/// the arrow, Savings Account cleared 500.00, uncleared -102.34, working 397.66.
#[test]
fn edited_budget_matches_ynab_screens() {
    let Some(pkg) = package("Test 46b - ") else {
        return;
    };
    let loaded = ob_format::open(&pkg).unwrap();
    assert!(loaded.devices.iter().any(|d| d.short_device_id == "C"));
    let m = Money::from_f64;
    let months = ob_engine::compute_months(&loaded.budget, Month::new(2026, 11).unwrap());
    let nov = months.last().unwrap();
    assert_eq!(nov.available, m(485.0));
    assert_eq!(nov.income(), m(500.0));
    assert_eq!(nov.budgeted, m(25.0));
    let groceries = nov.category("A16").unwrap();
    assert_eq!(
        (groceries.budgeted, groceries.activity, groceries.balance),
        (m(25.0), m(-12.34), m(12.66))
    );
    let rent = nov.category("A8").unwrap();
    assert_eq!(
        (rent.balance, rent.overspending.clone()),
        (m(-100.0), OverspendingHandling::Confined)
    );
    let a = &ob_engine::account_balances(&loaded.budget)[0];
    assert_eq!(
        (a.cleared, a.uncleared, a.working),
        (m(500.0), m(-102.34), m(397.66))
    );
}

/// Test 46c: accounts, transfers and a split written by jolly-budget (device C), then
/// edited in YNAB 4 (device B): the split changed from 45/15 to 54/6 and the 200.00
/// Checking → Savings transfer deleted.
#[test]
fn ynab_edits_of_our_split_and_transfer_merge() {
    let Some(pkg) = package("Test 46c - ") else {
        return;
    };
    let loaded = ob_format::open(&pkg).unwrap();
    let m = Money::from_f64;
    let b = &loaded.budget;

    // YNAB kept our IDs, republishing each changed line with its own version.
    let split = b
        .transactions
        .iter()
        .find(|t| t.header.entity_id == "39955DC2-A9BA-4606-8166-24F9BD803EE0")
        .unwrap();
    let lines: Vec<_> = split
        .splits()
        .iter()
        .map(|s| {
            (
                s.header.entity_id.as_str(),
                s.amount,
                s.category_id.as_deref(),
                s.header.entity_version.as_ref().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        lines,
        [
            (
                "AB883895-7C2D-461B-ABC2-328A771D71EE",
                m(-54.0),
                Some("A16"),
                "B-124".to_string()
            ),
            (
                "305360CD-154F-4F30-B043-28F48E2ABDEC",
                m(-6.0),
                Some("A22"),
                "B-126".to_string()
            ),
        ]
    );

    // Deleting a transfer tombstones both sides.
    for id in [
        "64B67737-306A-49FF-A9ED-99105B630A4E",
        "26D63F20-BEFE-4A6E-BD34-EC1EAF24C28B",
    ] {
        assert!(b
            .transactions
            .iter()
            .any(|t| t.header.entity_id == id && t.header.is_tombstone));
    }

    // Seen in YNAB after the edits.
    let balances = ob_engine::account_balances(b);
    let working = |name: &str| balances.iter().find(|a| a.name == name).unwrap().working;
    assert_eq!(working("Checking"), m(890.0));
    assert_eq!(working("Savings Account"), m(397.66));
    assert_eq!(working("Investments"), m(50.0));

    // Moving 9.00 between two overspent categories leaves the months as YNAB showed them.
    let months = ob_engine::compute_months(b, Month::new(2027, 1).unwrap());
    let get = |s: &str| months.iter().find(|x| x.month.to_string() == s).unwrap();
    assert_eq!(get("2026-11").available, m(1485.0));
    assert_eq!(get("2026-12").available, m(1387.66));
    assert_eq!(get("2027-01").available, m(1287.66));
    let nov = get("2026-11");
    assert_eq!(nov.category("A16").unwrap().balance, m(-41.34));
    assert_eq!(nov.category("A22").unwrap().balance, m(-6.0));
}

/// Test 46d: jolly-budget (device C, counters 21-35) edited entries YNAB 4 had saved with higher
/// counters (Rent/Mortgage at A-76, Savings Account at A-77, the split at B-127). YNAB 4 applied
/// every edit, so a diff's startVersion, not the counters, decides. Figures as YNAB 4 showed them.
#[test]
fn edits_of_ynab_entries_win_as_in_ynab() {
    let Some(pkg) = package("Test 46d - ") else {
        return;
    };
    let loaded = ob_format::open(&pkg).unwrap();
    assert!(
        loaded.report.conflicts.is_empty(),
        "{:?}",
        loaded.report.conflicts
    );
    let m = Money::from_f64;
    let b = &loaded.budget;

    let balances = ob_engine::account_balances(b);
    let acct = |name: &str| balances.iter().find(|a| a.name == name).unwrap();
    let savings = acct("Savings Account");
    assert!(!savings.hidden, "reopened");
    assert_eq!(
        (savings.cleared, savings.uncleared, savings.working),
        (m(487.66), m(-90.0), m(397.66))
    );
    assert_eq!(acct("Checking").working, m(900.0));
    assert_eq!(acct("Investments").working, m(40.0));

    let cats = b.live_categories();
    let (bills, subs) = cats
        .iter()
        .find(|(mc, _)| mc.header.entity_id == "A7")
        .unwrap();
    assert_eq!(bills.name, "Bills");
    let rent = subs.iter().find(|c| c.header.entity_id == "A8").unwrap();
    assert_eq!(rent.note.as_deref(), Some("due on the 1st"));
    let climbing = cats
        .iter()
        .find(|(mc, _)| mc.name == "Hobbies")
        .and_then(|(_, s)| s.iter().find(|c| c.name == "Climbing"))
        .unwrap()
        .header
        .entity_id
        .clone();

    let months = ob_engine::compute_months(b, Month::new(2027, 1).unwrap());
    let get = |s: &str| months.iter().find(|x| x.month.to_string() == s).unwrap();
    let nov = get("2026-11");
    assert_eq!((nov.budgeted, nov.available), (m(55.0), m(1455.0)));
    let row = |c: &str| nov.category(c).unwrap();
    assert_eq!(
        (row("A16").budgeted, row("A16").activity, row("A16").balance),
        (m(25.0), m(-52.34), m(-27.34))
    );
    assert_eq!(row("A17").balance, m(-14.0));
    assert_eq!(row("A22").balance, m(-6.0));
    assert_eq!(row("A24").balance, m(-40.0));
    assert_eq!(row(&climbing).balance, m(30.0));
    assert_eq!(row("A8").overspending, OverspendingHandling::Confined);
    assert_eq!(get("2026-12").available, m(1367.66));
    assert_eq!(get("2027-01").available, m(1267.66));
    assert_eq!(get("2027-01").category(&climbing).unwrap().balance, m(30.0));
}
