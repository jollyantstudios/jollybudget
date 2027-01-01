//! The reports against what YNAB 4 showed for Test 47 on 27/11/26 ("Test 47r - Reports" is that
//! budget as YNAB 4 left it): This Year, Budget Accounts (All Accounts for Net Worth).

use std::path::{Path, PathBuf};

use ob_app::{AccountScope, ReportFilter, Session, Timeframe};
use ob_format::DeviceIdentity;
use ob_model::{Date, Money, Month};

fn test_budget(prefix: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("OB_TEST_BUDGETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-budgets"));
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix))
}

fn me() -> DeviceIdentity {
    DeviceIdentity {
        guid: "0B5E55ED-0000-4000-8000-0000000AE909".into(),
        friendly_name: "ob-app reports test".into(),
    }
}

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

fn this_year(s: &Session, accounts: AccountScope) -> ReportFilter {
    let today: Date = "2026-11-27".parse().unwrap();
    let (from, to) = Timeframe::ThisYear.months(today, s.first_month());
    ReportFilter {
        from,
        to,
        accounts,
        hidden_masters: Default::default(),
        hidden_payees: Default::default(),
    }
}

#[test]
fn reports_match_ynab() {
    let Some(pkg) = test_budget("Test 47r - ") else {
        return;
    };
    // Reading only: no copy needed.
    let s = Session::open(&pkg, me()).unwrap();
    let f = this_year(&s, AccountScope::Budget);
    assert_eq!(
        (f.from, f.to),
        (Month::new(2026, 1).unwrap(), Month::new(2026, 11).unwrap())
    );

    let slices = |v: Vec<ob_app::Slice>| -> Vec<(String, Money)> {
        v.into_iter().map(|s| (s.name, s.amount)).collect()
    };
    // Spending By Category: total £702.34.
    assert_eq!(
        slices(s.spending_by_category(&f)),
        [
            ("Pre-YNAB Debt".to_string(), m("500")),
            ("Everyday Expenses".to_string(), m("132.34")),
            ("Rainy Day Funds".to_string(), m("40")),
            ("Hobbies".to_string(), m("30")),
        ]
    );
    // Spending By Payee.
    assert_eq!(
        slices(s.spending_by_payee(&f)),
        [
            ("Starting Balance".to_string(), m("500")),
            ("Supermarket".to_string(), m("60")),
            ("[No Payee]".to_string(), m("60")),
            ("Transfer : Investments".to_string(), m("40")),
            ("Climb".to_string(), m("30")),
            ("Corner Shop".to_string(), m("12.34")),
        ]
    );
    // Spending Trends: nothing until November, then £702.34.
    let t = s.spending_trends(&f);
    let totals: Vec<Money> = t.months.iter().map(|x| x.total).collect();
    assert_eq!(totals.len(), 11);
    assert!(totals[..10].iter().all(|x| x.is_zero()));
    assert_eq!(totals[10], m("702.34"));
    // Income v. Expense: nothing from January to April (the visible months), and the expense rows
    // YNAB 4 listed.
    let ie = s.income_expense(&f);
    assert!(ie.total_income[..4].iter().all(|x| x.is_zero()));
    assert!(ie.total_expenses[..4].iter().all(|x| x.is_zero()));
    assert_eq!(
        ie.expenses
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        [
            "Pre-YNAB Debt",
            "Everyday Expenses",
            "Rainy Day Funds",
            "Hobbies"
        ]
    );
    assert_eq!(ie.total_expenses[10], m("-702.34"));
    // Net Worth (All Accounts): -£90.00 from January to October; in November debts £500.00,
    // assets £1,250.00, net worth £750.00.
    let nw = s.net_worth(&this_year(&s, AccountScope::All));
    assert!(nw[..10]
        .iter()
        .all(|x| x.net() == m("-90") && x.debts == m("90")));
    let nov = &nw[10];
    assert_eq!(
        (nov.debts, nov.assets, nov.net()),
        (m("500"), m("1250"), m("750"))
    );
}

/// Test 51 (the ten-year demo) as YNAB 4 showed it on 27/11/26.
#[test]
fn ten_year_reports_match_ynab() {
    let Some(pkg) = test_budget("Test 51 - ") else {
        return;
    };
    let s = Session::open(&pkg, me()).unwrap();
    let today: Date = "2026-11-27".parse().unwrap();
    let filter = |t: Timeframe, accounts: AccountScope| {
        let (from, to) = t.months(today, s.first_month());
        ReportFilter {
            from,
            to,
            accounts,
            hidden_masters: Default::default(),
            hidden_payees: Default::default(),
        }
    };
    let slices = |v: Vec<ob_app::Slice>| -> Vec<(String, Money)> {
        v.into_iter().map(|s| (s.name, s.amount)).collect()
    };
    let year = filter(Timeframe::ThisYear, AccountScope::Budget);
    let all = filter(Timeframe::AllDates, AccountScope::Budget);
    assert_eq!(all.from, Month::new(2016, 12).unwrap());

    // Spending By Category, This Year and All Dates.
    assert_eq!(
        slices(s.spending_by_category(&year)),
        [
            ("Monthly Bills".to_string(), m("18401.24")),
            ("Everyday Expenses".to_string(), m("16040.84")),
            ("Savings Goals".to_string(), m("6973.25")),
            ("Rainy Day Funds".to_string(), m("5005.04")),
            ("Giving".to_string(), m("110")),
        ]
    );
    assert_eq!(
        slices(s.spending_by_category(&all)),
        [
            ("Monthly Bills".to_string(), m("190994.24")),
            ("Everyday Expenses".to_string(), m("169736.45")),
            ("Savings Goals".to_string(), m("73778.64")),
            ("Rainy Day Funds".to_string(), m("43591.36")),
            ("Debt".to_string(), m("9552")),
            ("Pre-YNAB Debt".to_string(), m("1850")),
            ("Giving".to_string(), m("1200")),
        ]
    );
    // Spending By Payee, All Dates: the first ten.
    let payees = slices(s.spending_by_payee(&all));
    assert_eq!(
        payees[..10],
        [
            ("Transfer : Mortgage".to_string(), m("130200")),
            ("Transfer : Vanguard ISA".to_string(), m("39420")),
            ("British Gas".to_string(), m("22587.99")),
            ("Westminster Council".to_string(), m("16969.87")),
            ("Arnold Clark".to_string(), m("14250")),
            ("Waitrose".to_string(), m("10848.41")),
            ("Lidl".to_string(), m("10176.34")),
            ("Ocado".to_string(), m("9878.59")),
            ("Booking.com".to_string(), m("9847.74")),
            ("Tesco".to_string(), m("9568.41")),
        ]
    );
    // Spending Trends: total £490,702.69; the first months, and this year's.
    let t = s.spending_trends(&all);
    let total = t.months.iter().fold(Money::ZERO, |a, x| a + x.total);
    assert_eq!(total, m("490702.69"));
    let firsts: Vec<Money> = t.months[..3].iter().map(|x| x.total).collect();
    assert_eq!(firsts, [m("5638.05"), m("3317.34"), m("3286.86")]);
    let ty: Vec<Money> = s
        .spending_trends(&year)
        .months
        .iter()
        .map(|x| x.total)
        .collect();
    assert_eq!(ty[0], m("3561.91"));
    assert_eq!(ty[10], m("4696.56"));
    // Trends stack the master categories in budget order.
    let order: Vec<&str> = t.categories.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        order,
        [
            "Pre-YNAB Debt",
            "Giving",
            "Monthly Bills",
            "Everyday Expenses",
            "Rainy Day Funds",
            "Savings Goals",
            "Debt"
        ]
    );

    // Income v. Expense, January 2018 and January 2026: expenses are negative.
    let ie = s.income_expense(&all);
    let jan18 = ie
        .months
        .iter()
        .position(|x| *x == Month::new(2018, 1).unwrap())
        .unwrap();
    assert_eq!(ie.total_income[jan18], m("4969.50"));
    let row = |name: &str| ie.expenses.iter().find(|r| r.name == name).unwrap().amounts[jan18];
    assert_eq!(row("Monthly Bills"), m("-1608.05"));
    assert_eq!(row("Everyday Expenses"), m("-1280.48"));
    assert_eq!(row("Rainy Day Funds"), m("-644.34"));
    assert_eq!(row("Savings Goals"), m("-265"));
    assert_eq!(row("Debt"), m("-199"));
    assert_eq!(row("Giving"), m("-10"));
    assert_eq!(row("Pre-YNAB Debt"), m("0"));
    assert_eq!(ie.total_expenses[jan18], m("-4006.87"));
    assert_eq!(ie.net[jan18], m("962.63"));
    let ie = s.income_expense(&year);
    assert_eq!(
        (ie.total_income[0], ie.total_expenses[0], ie.net[0]),
        (m("6821.99"), m("-3561.91"), m("3260.08"))
    );
    assert_eq!(
        ie.expenses
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        [
            "Giving",
            "Monthly Bills",
            "Everyday Expenses",
            "Rainy Day Funds",
            "Savings Goals"
        ]
    );

    // Net Worth, All Dates.
    let nw = s.net_worth(&filter(Timeframe::AllDates, AccountScope::All));
    let at = |y: i32, mo: u8| {
        nw.iter()
            .find(|x| x.month == Month::new(y, mo).unwrap())
            .unwrap()
            .net()
    };
    assert_eq!(at(2016, 12), m("162132.03"));
    assert_eq!(at(2017, 1), m("175732.14"));
    assert_eq!(at(2018, 12), m("240496.60"));
    assert_eq!(at(2020, 12), m("333628.70"));
    assert_eq!(at(2021, 5), m("349166.69"));
    assert_eq!(at(2026, 11), m("643081.87"));
    // The month YNAB 4's legend showed under the mouse.
    assert!(nw.iter().any(|x| x.debts == m("123837.49")
        && x.assets == m("617178.42")
        && x.net() == m("493340.93")));
}

/// YNAB 4's spending reports drill into a master category's categories, and list the
/// transactions behind a category or payee (`showTransactionList`).
#[test]
fn spending_reports_drill_down_to_categories_and_transactions() {
    let Some(pkg) = test_budget("Test 47r - ") else {
        return;
    };
    let s = Session::open(&pkg, me()).unwrap();
    let f = this_year(&s, AccountScope::Budget);
    let masters = s.spending_by_category(&f);
    for master in &masters {
        let subs = s.spending_by_subcategory(&f, &master.id);
        let total = subs.iter().fold(Money::ZERO, |a, x| a + x.amount);
        assert_eq!(total, master.amount, "{}", master.name);
        let lines = s.spending_lines_for(&f, &ob_app::SpendingPick::Master(master.id.clone()));
        let total = lines.iter().fold(Money::ZERO, |a, x| a + x.amount);
        assert_eq!(total, master.amount, "{}", master.name);
        for sub in subs {
            let lines = s.spending_lines_for(&f, &ob_app::SpendingPick::Category(sub.id.clone()));
            assert!(lines.windows(2).all(|w| w[0].date >= w[1].date));
            let total = lines.iter().fold(Money::ZERO, |a, x| a + x.amount);
            assert_eq!(total, sub.amount, "{}", sub.name);
        }
    }
    for payee in s.spending_by_payee(&f) {
        let lines = s.spending_lines_for(&f, &ob_app::SpendingPick::Payee(payee.id.clone()));
        let total = lines.iter().fold(Money::ZERO, |a, x| a + x.amount);
        assert_eq!(total, payee.amount, "{}", payee.name);
    }
}
