//! jolly-budget's exports against the files YNAB 4 v4.3.855 exported from Test 52.
use ob_app::Session;
use ob_format::DeviceIdentity;
use std::path::{Path, PathBuf};

fn test_budgets() -> Option<PathBuf> {
    let dir = std::env::var_os("OB_TEST_BUDGETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-budgets"));
    dir.is_dir().then_some(dir)
}

fn find(dir: &Path, prefix: &str, suffix: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.starts_with(prefix) && n.ends_with(suffix)
        })
}

/// Equal texts, or a panic naming the first line that differs.
fn same(ours: &str, theirs: &str, what: &str) {
    for (i, (a, b)) in ours.split('\n').zip(theirs.split('\n')).enumerate() {
        assert_eq!(a, b, "{what}, line {}", i + 1);
    }
    assert_eq!(ours.len(), theirs.len(), "{what}: lengths differ");
}

#[test]
fn exports_match_ynab() {
    let Some(dir) = test_budgets() else { return };
    let Some(pkg) = find(&dir, "Test 52 - ", ".ynab4") else {
        return;
    };
    let exports = dir.join("exports");
    let me = DeviceIdentity {
        guid: "0B000000-0000-4000-8000-0000000000E5".into(),
        friendly_name: "test".into(),
    };
    let s = Session::open(&pkg, me).unwrap();
    let read = |suffix: &str| {
        std::fs::read_to_string(find(&exports, "Test 52 - ", suffix).unwrap()).unwrap()
    };

    let names = s.export_names("as of 2026-11-29 535 PM");
    assert!(
        exports.join(&names.budget_csv).is_file(),
        "{}",
        names.budget_csv
    );
    assert!(
        exports.join(&names.register_csv).is_file(),
        "{}",
        names.register_csv
    );
    assert_eq!(
        ob_app::export_stamp("2026-11-29".parse().unwrap(), 17, 35),
        "as of 2026-11-29 535 PM"
    );

    same(&s.register_csv(), &read("-Register.csv"), "register");
    same(
        &s.budget_csv(ob_model::Month::new(2026, 11).unwrap()),
        &read("-Budget.csv"),
        "budget",
    );
    for (account, name) in [
        ("470E8E6F-3D90-4286-A6CF-0DB007E98D36", "Checking"),
        (
            "8149D264-B711-6E98-B1B3-1EC5EB08B306",
            "Renamed Savings Account",
        ),
        ("22061611-5D08-4D90-9664-4C05E5DA8804", "Investments"),
        ("B6471FF4-B7FE-3132-49FD-1B52EA5C4EF1", "Credit Card"),
    ] {
        let file = s.qif_name(name, "as of 2026-11-29 535 PM");
        same(
            &s.account_qif(account),
            &std::fs::read_to_string(exports.join(&file)).unwrap(),
            &file,
        );
    }
}

#[test]
fn payee_settings_show_rename_rules() {
    let Some(dir) = test_budgets() else { return };
    let Some(pkg) = find(&dir, "Test 52 - ", ".ynab4") else {
        return;
    };
    let me = DeviceIdentity {
        guid: "0B000000-0000-4000-8000-0000000000E6".into(),
        friendly_name: "test".into(),
    };
    let s = Session::open(&pkg, me).unwrap();
    let payees = s.payee_settings();
    let climb = payees.iter().find(|p| p.name == "Climb1234").unwrap();
    let rules: Vec<(&str, &str)> = climb
        .rules
        .iter()
        .map(|r| (r.operator.as_str(), r.operand.as_str()))
        .collect();
    assert_eq!(rules, [("Is", "Climb")]);
    let employer = payees
        .iter()
        .find(|p| p.name == "Employer Corner Shop combined")
        .unwrap();
    assert_eq!(employer.rules.len(), 2);
    assert_eq!(employer.transactions, 2);
    assert!(payees
        .iter()
        .all(|p| p.name != "Corner Shop" && (p.transfer || !p.name.starts_with("Transfer"))));
}
