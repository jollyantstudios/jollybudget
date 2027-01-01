//! The app's views against what YNAB 4 showed for the same budgets.

use std::path::{Path, PathBuf};

use ob_app::{ClearedState, Session};
use ob_format::DeviceIdentity;
use ob_model::{Money, Month};

fn test_budget(prefix: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("OB_TEST_BUDGETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-budgets"));
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.extension().is_some_and(|x| x == "ynab4")
                && p.file_name().unwrap().to_string_lossy().starts_with(prefix)
        })
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

fn me() -> DeviceIdentity {
    DeviceIdentity {
        guid: "0B5E55ED-0000-4000-8000-00000000A99".into(),
        friendly_name: "ob-app test".into(),
    }
}

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

fn month(s: &str) -> Month {
    s.parse().unwrap()
}

/// Test 47 as YNAB 4 showed it.
#[test]
fn sidebar_budget_and_register_match_ynab() {
    let Some(pkg) = test_budget("Test 47 - ") else {
        return;
    };
    let s = Session::open(&pkg, me()).unwrap();

    let side = s.sidebar();
    let names = |rows: &[ob_app::AccountRow]| -> Vec<(String, Money)> {
        rows.iter().map(|a| (a.name.clone(), a.working)).collect()
    };
    assert_eq!(
        names(&side.budget_accounts),
        [
            ("Savings Account".to_string(), m("400")),
            ("Checking".to_string(), m("900")),
            ("Credit Card".to_string(), m("-500")),
        ]
    );
    assert_eq!(
        names(&side.off_budget_accounts),
        [("Investments".to_string(), m("40"))]
    );
    assert_eq!(
        (side.budget_total, side.off_budget_total, side.total),
        (m("800"), m("40"), m("840"))
    );

    let nov = s.budget_month(month("2026-11"));
    assert_eq!(
        (
            nov.not_budgeted_last_month,
            nov.overspent_last_month,
            nov.income,
            nov.budgeted,
            nov.available
        ),
        (m("10"), m("0"), m("1502.34"), m("55"), m("1457.34"))
    );
    // Column totals as on the screen: -612.34 outflows, -657.34 balance.
    assert_eq!((nov.activity, nov.balance), (m("-612.34"), m("-657.34")));
    let first = &nov.groups[0];
    assert_eq!(first.name, "Pre-YNAB Debt");
    assert_eq!(
        (
            first.rows[0].name.as_str(),
            first.rows[0].balance,
            first.rows[0].arrow
        ),
        ("Credit Card", m("-500"), true)
    );
    let groceries = nov
        .groups
        .iter()
        .flat_map(|g| &g.rows)
        .find(|r| r.name == "Groceries")
        .unwrap();
    assert_eq!(
        (groceries.budgeted, groceries.activity, groceries.balance),
        (m("25"), m("-52.34"), m("-27.34"))
    );
    let rent = nov
        .groups
        .iter()
        .flat_map(|g| &g.rows)
        .find(|r| r.name == "Rent/Mortgage")
        .unwrap();
    assert!(rent.arrow && rent.note.is_some());
    let dec = s.budget_month(month("2026-12"));
    assert_eq!(
        (dec.overspent_last_month, dec.available, dec.balance),
        (m("-87.34"), m("1370"), m("-570"))
    );
    assert_eq!(s.budget_month(month("2027-01")).available, m("1270"));

    let savings = s.sidebar().budget_accounts[0].id.clone();
    let reg = s.register(Some(&savings));
    let rows: Vec<(String, String, String, Money, ClearedState)> = reg
        .iter()
        .map(|r| {
            (
                r.date.to_string(),
                r.payee.clone(),
                r.category.clone(),
                r.amount,
                r.cleared,
            )
        })
        .collect();
    assert_eq!(
        rows[0],
        (
            "2016-09-11".into(),
            "Starting Balance".into(),
            "Income for October".into(),
            m("10"),
            ClearedState::Uncleared
        )
    );
    let adj = rows.last().unwrap();
    assert_eq!(
        adj,
        &(
            "2026-11-26".into(),
            "Reconciliation Balance Adjustment".into(),
            "Income for November".into(),
            m("2.34"),
            ClearedState::Reconciled
        )
    );
    assert_eq!(reg.last().unwrap().running_balance, m("400"));

    let all = s.register(None);
    assert_eq!(all.last().unwrap().running_balance, m("840"));
    let split = all.iter().find(|r| r.payee == "Supermarket").unwrap();
    assert_eq!(split.category, "Split (Multiple Categories)...");
    assert_eq!(
        split
            .splits
            .iter()
            .map(|x| (x.category.as_str(), x.amount))
            .collect::<Vec<_>>(),
        [
            ("Everyday Expenses: Groceries", m("-40")),
            ("Everyday Expenses: Household Goods", m("-6")),
            ("Everyday Expenses: Fuel", m("-14"))
        ]
    );
    let transfer = all
        .iter()
        .find(|r| r.payee == "Transfer : Investments")
        .unwrap();
    assert!(transfer.is_transfer);

    let sched = s.scheduled(None);
    assert_eq!(
        sched
            .iter()
            .map(|r| (
                r.next.to_string(),
                r.repeats.as_str(),
                r.payee.as_str(),
                r.amount
            ))
            .collect::<Vec<_>>(),
        [
            ("2026-11-26".into(), "Monthly", "Climb", m("-30")),
            ("2026-11-27".into(), "Weekly", "", m("-60")),
            ("2026-12-01".into(), "Monthly", "Landlord", m("-750")),
            ("2026-12-15".into(), "Twice a month", "Employer", m("2000")),
        ]
    );
    let choices = s.category_choices();
    assert_eq!(choices[0].label, "Income for this month");
    assert!(choices.iter().any(|c| c.label == "Hobbies: Climbing"));
    assert!(!choices.iter().any(|c| c.label.starts_with("Pre-YNAB Debt")));
}

#[test]
fn external_refresh_applies_new_knowledge_and_rejects_the_previous_snapshot() {
    let Some(src) = test_budget("Test 51 - ") else {
        return;
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("app-external-refresh");
    let _ = std::fs::remove_dir_all(&dir);
    let pkg = dir.join(src.file_name().unwrap());
    copy_dir(&src, &pkg);

    let mut reader = Session::open(&pkg, me()).unwrap();
    let previous = reader.loaded().clone();
    let mut writer = Session::open(&pkg, me()).unwrap();
    writer.add_master_category("From another device").unwrap();

    assert!(reader.adopt_external_update(ob_format::open(&pkg).unwrap()));
    assert!(reader
        .report_masters()
        .iter()
        .any(|(_, name)| name == "From another device"));
    assert!(!reader.adopt_external_update(previous));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Edits through the session save a diff each and show up in the views at once; opening on
/// the 27th enters the due schedules waiting for approval, as YNAB 4 did with Test 47b.
#[test]
fn edits_show_up_in_the_views() {
    let Some(src) = test_budget("Test 47 - ") else {
        return;
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("app-edits");
    let _ = std::fs::remove_dir_all(&dir);
    let pkg = dir.join(src.file_name().unwrap());
    copy_dir(&src, &pkg);
    let mut s = Session::open(&pkg, me()).unwrap();
    let checking = s.sidebar().budget_accounts[1].id.clone();

    let entered = s
        .enter_due_scheduled("2026-11-27".parse().unwrap())
        .unwrap();
    assert_eq!(entered.entered.len(), 2);
    let side = s.sidebar();
    assert_eq!(
        (
            side.budget_accounts[1].working,
            side.budget_accounts[1].unapproved
        ),
        (m("810"), 2)
    );
    for (id, _, _) in &entered.entered {
        s.approve(id).unwrap();
    }
    assert_eq!(s.sidebar().budget_accounts[1].unapproved, 0);

    let groceries = s
        .category_choices()
        .into_iter()
        .find(|c| c.label == "Everyday Expenses: Groceries")
        .unwrap()
        .id;
    s.set_budgeted(month("2026-11"), &groceries, m("100"))
        .unwrap();
    assert_eq!(s.budget_month(month("2026-11")).available, m("1382.34"));

    let corner = s
        .register(Some(&checking))
        .iter()
        .find(|r| r.payee == "Climb")
        .unwrap()
        .id
        .clone();
    assert_eq!(
        s.register(Some(&checking))
            .iter()
            .find(|r| r.id == corner)
            .unwrap()
            .cleared,
        ClearedState::Uncleared
    );
    s.toggle_cleared(&corner).unwrap();
    assert_eq!(
        s.register(Some(&checking))
            .iter()
            .find(|r| r.id == corner)
            .unwrap()
            .cleared,
        ClearedState::Cleared
    );
    let reconciled = s
        .register(None)
        .into_iter()
        .find(|r| r.cleared == ClearedState::Reconciled)
        .unwrap();
    assert!(s.toggle_cleared(&reconciled.id).is_err());

    s.set_arrow(month("2026-11"), &groceries, true).unwrap();
    let g = s
        .budget_month(month("2026-11"))
        .groups
        .into_iter()
        .flat_map(|g| g.rows)
        .find(|r| r.id == groceries)
        .unwrap();
    // 100 budgeted, -52.34 - 50 (the split entered on the 27th): -2.34, so the arrow shows.
    assert_eq!(g.balance, m("-2.34"));
    assert!(g.arrow);
    assert!(ob_format::open(&pkg).unwrap().report.conflicts.is_empty());
}

#[test]
fn cached_budget_months_refresh_after_saves_and_external_updates() -> anyhow::Result<()> {
    use ob_model::Money;

    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("session-month-cache");
    std::fs::create_dir_all(&root)?;
    let package = root.join(format!(
        "Cache~{}.ynab4",
        DeviceIdentity::generate("fixture").guid
    ));
    let device = DeviceIdentity::generate("session");
    ob_app::package::create_budget_with_locale(&package, &device, "en_US")?;
    let result = (|| -> anyhow::Result<()> {
        let mut session = Session::open(&package, device)?;
        let category = session
            .budget()
            .live_categories()
            .into_iter()
            .flat_map(|(_, categories)| categories)
            .find(|category| category.name == "Groceries")
            .expect("starter category")
            .header
            .entity_id
            .clone();
        let month = "2026-11".parse::<ob_model::Month>()?;
        let values = |session: &Session| {
            session
                .budget_months(&[month.next(), month])
                .into_iter()
                .map(|view| {
                    view.groups
                        .into_iter()
                        .flat_map(|group| group.rows)
                        .find(|row| row.id == category)
                        .expect("category view")
                        .balance
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(values(&session), [Money::ZERO; 2]);
        let first = Money::from_milli(25_000);
        session.set_budgeted(month, &category, first)?;
        assert_eq!(values(&session), [first; 2]);

        let second = Money::from_milli(30_000);
        let mut editor = ob_format::Editor::open(&package, DeviceIdentity::generate("external"))?;
        editor.set_budgeted(month, &category, second)?;
        editor.save()?;
        assert!(session.adopt_external_update(ob_format::open(&package)?));
        assert_eq!(values(&session), [second; 2]);
        Ok(())
    })();
    std::fs::remove_dir_all(&package)?;
    result
}

#[test]
fn moving_a_category_preserves_its_allocation_after_reopening() -> anyhow::Result<()> {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("category-order");
    std::fs::create_dir_all(&root)?;
    let package = root.join(format!(
        "Order~{}.ynab4",
        DeviceIdentity::generate("fixture").guid
    ));
    let device = DeviceIdentity::generate("session");
    ob_app::package::create_budget_with_locale(&package, &device, "en_US")?;
    let result = (|| -> anyhow::Result<()> {
        let mut session = Session::open(&package, device.clone())?;
        let month = "2026-11".parse::<Month>()?;
        let group = |session: &Session| {
            session
                .budget_month(month)
                .groups
                .into_iter()
                .find(|group| group.name == "Everyday Expenses")
                .unwrap()
                .rows
        };
        let original = group(&session);
        let first = &original[0].id;
        let second = &original[1].id;
        let amount = Money::from_milli(25_000);
        session.set_budgeted(month, first, amount)?;
        assert!(session
            .edit(|editor| Ok(editor.swap_categories(first, &original[2].id)?))
            .is_err());
        session.edit(|editor| Ok(editor.swap_categories(first, second)?))?;
        let reopened = Session::open(&package, device)?;
        let reordered = group(&reopened);
        assert_eq!(&reordered[0].id, second);
        assert_eq!(&reordered[1].id, first);
        assert_eq!(reordered[1].budgeted, amount);
        assert_eq!(reordered[2..], original[2..]);
        Ok(())
    })();
    std::fs::remove_dir_all(&package)?;
    result
}

#[test]
fn hiding_and_unhiding_preserves_category_history_and_order() -> anyhow::Result<()> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("category-visibility");
    std::fs::create_dir_all(&root)?;
    let package = root.join(format!(
        "Visibility~{}.ynab4",
        DeviceIdentity::generate("fixture").guid
    ));
    let device = DeviceIdentity::generate("session");
    ob_app::package::create_budget_with_locale(&package, &device, "en_US")?;
    let result = (|| -> anyhow::Result<()> {
        let mut session = Session::open(&package, device.clone())?;
        let month = "2026-11".parse::<Month>()?;
        let view = session.budget_month(month);
        let group = view
            .groups
            .iter()
            .find(|group| group.name == "Everyday Expenses")
            .unwrap();
        let id = group.rows[0].id.as_str();
        let amount = Money::from_milli(25_000);
        session.set_budgeted(month, id, amount)?;
        session.edit(|editor| Ok(editor.set_category_hidden(id, true)?))?;

        let mut session = Session::open(&package, device)?;
        let hidden = session.budget().categories_in(ob_model::ids::HIDDEN_MASTER);
        assert_eq!(hidden[0].header.entity_id, id);
        assert_eq!(
            hidden[0].name,
            format!("{} ` {} ` {}", group.name, group.rows[0].name, group.id)
        );
        let hidden_view = session.budget_month(month);
        assert_eq!(
            hidden_view.groups.last().unwrap().rows[0].name,
            group.rows[0].name
        );
        assert_eq!(hidden_view.groups.last().unwrap().rows[0].budgeted, amount);

        session.edit(|editor| Ok(editor.set_category_hidden(id, false)?))?;
        assert!(session
            .budget()
            .categories_in(ob_model::ids::HIDDEN_MASTER)
            .is_empty());
        let restored = session.budget_month(month);
        let row = &restored
            .groups
            .iter()
            .find(|candidate| candidate.id == group.id)
            .unwrap()
            .rows[0];
        assert_eq!(row.id, id);
        assert_eq!(row.budgeted, amount);
        Ok(())
    })();
    std::fs::remove_dir_all(&package)?;
    result
}

#[test]
fn month_notes_round_trip_without_changing_allocations() -> anyhow::Result<()> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("month-notes");
    std::fs::create_dir_all(&root)?;
    let package = root.join(format!(
        "Notes~{}.ynab4",
        DeviceIdentity::generate("fixture").guid
    ));
    let device = DeviceIdentity::generate("session");
    ob_app::package::create_budget_with_locale(&package, &device, "en_US")?;
    let result = (|| -> anyhow::Result<()> {
        let month = "2026-11".parse::<Month>()?;
        let mut session = Session::open(&package, device.clone())?;
        let category = session
            .budget()
            .live_categories()
            .into_iter()
            .flat_map(|(_, categories)| categories)
            .find(|category| category.name == "Groceries")
            .unwrap()
            .header
            .entity_id
            .clone();
        let amount = Money::from_milli(25_000);
        session.set_budgeted(month, &category, amount)?;
        assert_eq!(session.budget_month(month).note, None);
        session.edit(|editor| Ok(editor.set_month_note(month, "Holiday plans\nBuy tickets")?))?;

        let mut session = Session::open(&package, device)?;
        assert_eq!(
            session.budget_month(month).note.as_deref(),
            Some("Holiday plans\nBuy tickets")
        );
        assert_eq!(session.budget_month(month).budgeted, amount);

        session.edit(|editor| Ok(editor.set_month_note(month, "")?))?;
        assert_eq!(session.budget_month(month).note, None);
        assert_eq!(session.budget_month(month).budgeted, amount);
        Ok(())
    })();
    std::fs::remove_dir_all(&package)?;
    result
}

#[test]
fn month_quick_budget_fills_empty_allocations_without_overwriting() -> anyhow::Result<()> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("month-quick-budget");
    std::fs::create_dir_all(&root)?;
    let package = root.join(format!(
        "Quick~{}.ynab4",
        DeviceIdentity::generate("fixture").guid
    ));
    let device = DeviceIdentity::generate("session");
    ob_app::package::create_budget_with_locale(&package, &device, "en_US")?;
    let result = (|| -> anyhow::Result<()> {
        let month = "2026-11".parse::<Month>()?;
        let mut session = Session::open(&package, device.clone())?;
        let find_category = |name| {
            session
                .budget()
                .live_categories()
                .into_iter()
                .flat_map(|(_, categories)| categories)
                .find(|category| category.name == name)
                .unwrap()
                .header
                .entity_id
                .clone()
        };
        let food = find_category("Groceries");
        let fuel = find_category("Fuel");
        for (period, id, amount) in [
            (month.prev(), &food, 25_000),
            (month.prev(), &fuel, 10_000),
            (month, &fuel, 30_000),
        ] {
            session.set_budgeted(period, id, Money::from_milli(amount))?;
        }
        let preset = ob_engine::QuickBudgetPreset::LastMonthAllocation;
        assert_eq!(session.quick_budget_empty(month, preset)?, 1);
        assert_eq!(session.quick_budget_empty(month, preset)?, 0);

        let reopened = Session::open(&package, device)?;
        let amounts: std::collections::HashMap<_, _> = reopened
            .budget_month(month)
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| (row.id, row.budgeted.milli()))
            .collect();
        assert_eq!(amounts[&food], 25_000);
        assert_eq!(amounts[&fuel], 30_000);
        Ok(())
    })();
    std::fs::remove_dir_all(&package)?;
    result
}

/// YNAB 4's six Quick Budget options for one category in the ten-year demo, each checked
/// against figures read from the monthly views.
#[test]
fn quick_budget_offers_ynab_4s_six_options() -> anyhow::Result<()> {
    use ob_engine::QuickBudgetPreset as P;
    let Some(source) = test_budget("Test 51 - ") else {
        eprintln!("no test budgets; skipping");
        return Ok(());
    };
    let package = std::env::temp_dir().join(format!("ob-quick-budget-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&package);
    copy_dir(&source, &package);
    let result = (|| -> anyhow::Result<()> {
        let mut session = Session::open(&package, me())?;
        let november = month("2026-11");
        let row = |session: &Session, period: Month, name: &str| {
            session
                .budget_month(period)
                .groups
                .into_iter()
                .flat_map(|group| group.rows)
                .find(|row| row.name == name)
                .unwrap()
        };
        let groceries = row(&session, november, "Groceries").id;
        let outflow = |period: Month| -row(&session, period, "Groceries").activity.milli().min(0);
        let options = session.quick_budget_options(november, &groceries);
        let amount = |preset| {
            options
                .iter()
                .find(|(p, _, _)| *p == preset)
                .and_then(|(_, amount, _)| amount.map(|a| a.milli()))
        };
        let october = november.prev();
        assert_eq!(
            amount(P::LastMonthAllocation),
            Some(row(&session, october, "Groceries").budgeted.milli())
        );
        assert_eq!(amount(P::LastMonthNetSpending), Some(outflow(october)));
        let average = |months: usize| {
            let mut period = november;
            let mut total = 0;
            for _ in 0..months {
                period = period.prev();
                total += outflow(period);
            }
            // Whole cents, half away from zero.
            let cents = total as f64 / months as f64 / 10.0;
            cents.round() as i64 * 10
        };
        assert_eq!(amount(P::AverageOutflows), Some(average(3)));
        assert_eq!(amount(P::AverageOutflowsYear), Some(average(12)));
        assert!(options
            .iter()
            .any(|(p, _, months)| *p == P::AverageOutflowsYear && *months == 12));
        let now = row(&session, november, "Groceries");
        assert_eq!(
            amount(P::BalanceToZero),
            Some(now.budgeted.milli() - now.balance.milli())
        );

        // A monthly 42.50 bill and a weekly 10.00 shop for Groceries, both due this month.
        let before = amount(P::ScheduledOutflows).unwrap();
        let account = session.sidebar().budget_accounts[0].id.clone();
        for (day, milli, frequency) in [
            (3, -42_500, ob_model::Frequency::Monthly),
            (2, -10_000, ob_model::Frequency::Weekly),
        ] {
            session.add_scheduled(ob_format::NewScheduled {
                account_id: account.clone(),
                date: ob_model::Date::new(2026, 11, day)?,
                amount: Money::from_milli(milli),
                payee: ob_format::PayeeRef::None,
                category_id: Some(groceries.clone()),
                memo: None,
                frequency,
                splits: vec![],
            })?;
        }
        let after = session.quick_budget_options(november, &groceries);
        let scheduled = after
            .iter()
            .find(|(p, _, _)| *p == P::ScheduledOutflows)
            .and_then(|(_, amount, _)| *amount)
            .unwrap();
        // Weekly from the 2nd: the 2nd, 9th, 16th, 23rd and 30th.
        assert_eq!(scheduled.milli() - before, 42_500 + 5 * 10_000);

        // Balance to 0.00 lands the category on zero.
        let target = after
            .iter()
            .find(|(p, _, _)| *p == P::BalanceToZero)
            .and_then(|(_, amount, _)| *amount)
            .unwrap();
        session.set_budgeted(november, &groceries, target)?;
        assert_eq!(row(&session, november, "Groceries").balance, Money::ZERO);
        Ok(())
    })();
    std::fs::remove_dir_all(&package)?;
    result
}
