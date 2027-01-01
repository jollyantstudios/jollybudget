//! Engine results at points in the ynab4-file-structure history.
//!
//! The scenario: a Savings account opened 2016-09-11 with a +10 starting balance,
//! later moved on budget and categorised as deferred income; "Rent/Mortgage" (A8)
//! budgeted 100 then 200 in September 2016; two payments of 300 and 100 on
//! 2016-09-12; then deletions and the overspending arrow.
//!
//! Expected values follow YNAB 4's rules as written in the plan. Snapshots 36 and 46
//! were opened in YNAB 4 v4.3.855 on 2026-11-26 and every figure checked here for them
//! matched the app (budget header, category balance, account balance, September
//! spending report). The other scenarios are derived from the same rules.

use ob_model::{Money, Month};
use std::path::{Path, PathBuf};

const RENT: &str = "A8";

fn snapshot(prefix: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("OB_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus"));
    let entry = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with(prefix))?;
    let ynab = entry.path().join("YNAB");
    let pkg = std::fs::read_dir(ynab)
        .ok()?
        .flatten()
        .find(|e| e.path().extension().is_some_and(|x| x == "ynab4"))?;
    Some(pkg.path())
}

struct Expect {
    sep_available: f64,
    sep_rent_balance: f64,
    oct_overspent: f64,
    oct_income: f64,
    oct_available: f64,
    oct_rent_balance: f64,
}

fn check(prefix: &str, e: Expect) {
    let Some(pkg) = snapshot(prefix) else {
        eprintln!("corpus snapshot {prefix} not found; skipping");
        return;
    };
    let loaded = ob_format::open(&pkg).unwrap();
    let months = ob_engine::compute_months(&loaded.budget, Month::new(2016, 10).unwrap());
    let get = |m: &str| {
        months
            .iter()
            .find(|s| s.month.to_string() == m)
            .unwrap_or_else(|| panic!("{prefix}: no {m}"))
    };
    let (sep, oct) = (get("2016-09"), get("2016-10"));
    let bal = |s: &ob_engine::MonthSummary| s.category(RENT).map_or(Money::ZERO, |c| c.balance);
    let m = Money::from_f64;
    assert_eq!(
        sep.available,
        m(e.sep_available),
        "{prefix}: September available"
    );
    assert_eq!(
        bal(sep),
        m(e.sep_rent_balance),
        "{prefix}: September rent balance"
    );
    assert_eq!(
        oct.overspent_last_month,
        m(e.oct_overspent),
        "{prefix}: overspent in September"
    );
    assert_eq!(oct.income(), m(e.oct_income), "{prefix}: October income");
    assert_eq!(
        oct.available,
        m(e.oct_available),
        "{prefix}: October available"
    );
    assert_eq!(
        bal(oct),
        m(e.oct_rent_balance),
        "{prefix}: October rent balance"
    );
}

#[test]
fn allocating_100_to_rent() {
    // The account is still off budget, so its starting balance is not income.
    check(
        "22-",
        Expect {
            sep_available: -100.0,
            sep_rent_balance: 100.0,
            oct_overspent: 0.0,
            oct_income: 0.0,
            oct_available: -100.0,
            oct_rent_balance: 100.0,
        },
    );
}

#[test]
fn changing_rent_to_200() {
    check(
        "24-",
        Expect {
            sep_available: -200.0,
            sep_rent_balance: 200.0,
            oct_overspent: 0.0,
            oct_income: 0.0,
            oct_available: -200.0,
            oct_rent_balance: 200.0,
        },
    );
}

#[test]
fn starting_balance_as_deferred_income() {
    // On budget since snapshot 28; categorised as income for next month, so it lands in October.
    check(
        "30-",
        Expect {
            sep_available: -200.0,
            sep_rent_balance: 200.0,
            oct_overspent: 0.0,
            oct_income: 10.0,
            oct_available: -190.0,
            oct_rent_balance: 200.0,
        },
    );
}

#[test]
fn two_rent_payments_overspend() {
    // 200 budgeted, 400 spent: -200 in September, reset in October and taken from Available.
    check(
        "36-",
        Expect {
            sep_available: -200.0,
            sep_rent_balance: -200.0,
            oct_overspent: -200.0,
            oct_income: 10.0,
            oct_available: -390.0,
            oct_rent_balance: 0.0,
        },
    );
}

#[test]
fn deleting_the_300_payment() {
    check(
        "38-",
        Expect {
            sep_available: -200.0,
            sep_rent_balance: 100.0,
            oct_overspent: 0.0,
            oct_income: 10.0,
            oct_available: -190.0,
            oct_rent_balance: 100.0,
        },
    );
}

#[test]
fn rent_budget_back_to_zero() {
    // "Pre-test" for rollover: budgeted set to 0 with the 100 payment still there.
    check(
        "44-",
        Expect {
            sep_available: 0.0,
            sep_rent_balance: -100.0,
            oct_overspent: -100.0,
            oct_income: 10.0,
            oct_available: -90.0,
            oct_rent_balance: 0.0,
        },
    );
}

#[test]
fn confined_overspending_rolls_over() {
    // The red arrow: -100 stays in the category instead of reducing October's Available.
    check(
        "46-",
        Expect {
            sep_available: 0.0,
            sep_rent_balance: -100.0,
            oct_overspent: 0.0,
            oct_income: 10.0,
            oct_available: 10.0,
            oct_rent_balance: -100.0,
        },
    );
}

/// Seen in YNAB 4 on 2026-11-26: with no activity after 2016, the October 2016 result
/// carries unchanged to November 2026 ("Overbudgeted in Oct -390.00", Rent 0.00 for
/// snapshot 36; "Not Budgeted in Oct 10.00", Rent -100.00 with the red arrow for 46).
#[test]
fn results_carry_forward_ten_years_as_ynab_shows() {
    let m = Money::from_f64;
    for (prefix, available, rent, confined) in
        [("36-", -390.0, 0.0, false), ("46-", 10.0, -100.0, true)]
    {
        let Some(pkg) = snapshot(prefix) else {
            eprintln!("corpus snapshot {prefix} not found; skipping");
            continue;
        };
        let loaded = ob_format::open(&pkg).unwrap();
        let months = ob_engine::compute_months(&loaded.budget, Month::new(2026, 12).unwrap());
        for month in ["2026-11", "2026-12"] {
            let s = months
                .iter()
                .find(|s| s.month.to_string() == month)
                .unwrap();
            assert_eq!(
                s.not_budgeted_last_month,
                m(available),
                "{prefix} {month}: carried in"
            );
            assert_eq!(
                s.overspent_last_month,
                Money::ZERO,
                "{prefix} {month}: overspent"
            );
            assert_eq!(s.available, m(available), "{prefix} {month}: available");
            let c = s.category(RENT);
            assert_eq!(
                c.map_or(Money::ZERO, |c| c.balance),
                m(rent),
                "{prefix} {month}: rent"
            );
            assert_eq!(
                c.is_some_and(|c| c.overspending == ob_model::OverspendingHandling::Confined),
                confined,
                "{prefix} {month}: arrow"
            );
        }
    }
}

/// Account working balances shown in YNAB 4's All Accounts view on 2026-11-26.
#[test]
fn account_balances_match_ynab() {
    for (prefix, working) in [("36-", -390.0), ("46-", -90.0)] {
        let Some(pkg) = snapshot(prefix) else {
            continue;
        };
        let loaded = ob_format::open(&pkg).unwrap();
        let accounts = ob_engine::account_balances(&loaded.budget);
        assert_eq!(accounts.len(), 1, "{prefix}");
        assert_eq!(accounts[0].working, Money::from_f64(working), "{prefix}");
        assert_eq!(accounts[0].cleared, Money::ZERO, "{prefix}");
    }
}
