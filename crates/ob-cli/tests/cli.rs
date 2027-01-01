//! Runs the `jb-cli` binary against a copy of corpus snapshot 46. Skipped without a corpus.

use std::path::{Path, PathBuf};
use std::process::Command;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

fn snapshot_46_copy() -> Option<(PathBuf, PathBuf)> {
    snapshot_46_copy_named("cli-test")
}

fn snapshot_46_copy_named(scratch_name: &str) -> Option<(PathBuf, PathBuf)> {
    let corpus = std::env::var_os("OB_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus"));
    let snap = std::fs::read_dir(&corpus)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("46-"))?;
    let pkg = std::fs::read_dir(snap.path().join("YNAB"))
        .ok()?
        .flatten()
        .find(|e| e.path().extension().is_some_and(|x| x == "ynab4"))?;
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join(scratch_name);
    let _ = std::fs::remove_dir_all(&scratch);
    let dst = scratch.join(pkg.file_name());
    copy_dir(&pkg.path(), &dst);
    Some((dst, scratch.join("config")))
}

fn ob(config: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_jb-cli"))
        .args(args)
        .env("OB_CONFIG_DIR", config)
        .env("RUST_BACKTRACE", "0")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[test]
fn edit_commands_change_the_budget() {
    let Some((pkg, config)) = snapshot_46_copy() else {
        eprintln!("no corpus; skipping");
        return;
    };
    let b = pkg.to_str().unwrap();

    let (ok, text) = ob(
        &config,
        &[
            "set-budget",
            b,
            "--month",
            "2016-10",
            "--category",
            "Groceries",
            "--amount",
            "25",
            "--dry-run",
        ],
    );
    assert!(ok, "{text}");
    assert!(
        text.contains("Dry run") && text.contains("\"budgeted\": 25"),
        "{text}"
    );
    assert!(
        !pkg.join("data1~DB3EA1D2/devices/B.ydevice").exists(),
        "dry run wrote files"
    );

    for args in [
        vec![
            "set-budget",
            b,
            "--month",
            "2016-10",
            "--category",
            "Everyday Expenses: Groceries",
            "--amount",
            "25",
        ],
        vec![
            "add-transaction",
            b,
            "--account",
            "Savings Account",
            "--date",
            "2016-10-03",
            "--amount",
            "500",
            "--payee",
            "Employer",
            "--category",
            "income",
            "--cleared",
        ],
        vec![
            "add-transaction",
            b,
            "--account",
            "savings account",
            "--date",
            "2016-10-04",
            "--amount",
            "-12.34",
            "--payee",
            "Corner Shop",
            "--category",
            "groceries",
        ],
    ] {
        let (ok, text) = ob(&config, &args);
        assert!(ok, "{args:?}: {text}");
    }
    assert!(config.join("device.json").is_file());

    // October 2016: 10 deferred + 500 income - 25 budgeted; the arrow keeps rent's -100 out of it.
    let (ok, text) = ob(&config, &["budget", b, "--month", "2016-10"]);
    assert!(ok, "{text}");
    assert!(
        text.lines()
            .any(|l| l.contains("Available to budget") && l.trim_end().ends_with("485.00")),
        "{text}"
    );
    assert!(
        text.lines()
            .any(|l| l.contains("Groceries") && l.trim_end().ends_with("12.66")),
        "{text}"
    );

    let (ok, text) = ob(&config, &["info", b]);
    assert!(ok && text.contains("knows A-88,B-5"), "{text}");

    // Delete the purchase by the ID `transactions` shows.
    let (_, list) = ob(&config, &["transactions", b, "--month", "2016-10"]);
    let id = list
        .lines()
        .find(|l| l.contains("Corner Shop"))
        .and_then(|l| l.split_whitespace().last())
        .unwrap()
        .to_string();
    let (ok, text) = ob(&config, &["delete-transaction", b, &id]);
    assert!(ok, "{text}");
    let (_, list) = ob(&config, &["transactions", b, "--month", "2016-10"]);
    assert!(!list.contains("Corner Shop"), "{list}");

    let (ok, text) = ob(
        &config,
        &[
            "add-transaction",
            b,
            "--account",
            "Nope",
            "--date",
            "2016-10-04",
            "--amount",
            "1",
        ],
    );
    assert!(!ok && text.contains("no account named"), "{text}");
}

#[test]
fn category_and_transaction_edits() {
    let Some((pkg, config)) = snapshot_46_copy_named("cli-test-2") else {
        eprintln!("no corpus; skipping");
        return;
    };
    let b = pkg.to_str().unwrap();
    let run = |args: &[&str]| {
        let (ok, text) = ob(&config, args);
        assert!(ok, "{args:?}: {text}");
        text
    };
    run(&["add-master-category", b, "Hobbies"]);
    run(&["add-category", b, "--master", "hobbies", "Climbing"]);
    run(&["rename-category", b, "Hobbies: Climbing", "Bouldering"]);
    run(&["set-note", b, "Bouldering", "gym fees"]);
    run(&["rename-category", b, "--master", "Hobbies", "Sport"]);
    let text = run(&["budget", b, "--month", "2016-10", "--all"]);
    assert!(text.contains("Sport: Bouldering"), "{text}");

    run(&[
        "add-transaction",
        b,
        "--account",
        "Savings Account",
        "--date",
        "2016-10-05",
        "--amount",
        "-20",
        "--payee",
        "Shop",
        "--category",
        "Bouldering",
    ]);
    let (ok, text) = ob(&config, &["delete-category", b, "Bouldering"]);
    assert!(!ok && text.contains("recategorise"), "{text}");
    let list = run(&["transactions", b, "--month", "2016-10"]);
    let id = list
        .lines()
        .find(|l| l.contains("Shop"))
        .and_then(|l| l.split_whitespace().last())
        .unwrap()
        .to_string();
    run(&[
        "edit-transaction",
        b,
        &id,
        "--amount",
        "-20",
        "--split",
        "-15|Bouldering|shoes",
        "--split",
        "-5|Groceries",
        "--memo",
        "kit",
    ]);
    let list = run(&["transactions", b, "--month", "2016-10"]);
    assert!(
        list.contains("Split (2 lines)") && list.contains("shoes"),
        "{list}"
    );
    run(&[
        "edit-transaction",
        b,
        &id,
        "--category",
        "Groceries",
        "--cleared",
    ]);
    run(&["delete-category", b, "Bouldering"]);
    run(&["delete-category", b, "--master", "Sport"]);
    let text = run(&["budget", b, "--month", "2016-10", "--all"]);
    assert!(
        !text.contains("Sport") && !text.contains("Bouldering"),
        "{text}"
    );
    let (ok, text) = ob(&config, &["edit-transaction", b, &id]);
    assert!(!ok && text.contains("nothing to change"), "{text}");
}

#[test]
fn create_backup_and_restore_budget() {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-budget-lifecycle");
    let _ = std::fs::remove_dir_all(&scratch);
    let restore = scratch.join("restore");
    std::fs::create_dir_all(&restore).unwrap();
    let package = scratch.join("Household~1A2B3C4D.ynab4");
    let config = scratch.join("config");
    let b = package.to_str().unwrap();
    let (ok, output) = ob(&config, &["new-budget", b, "--locale", "en_GB"]);
    assert!(ok, "{output}");
    assert!(!ob(&config, &["new-budget", b]).0);
    let (ok, output) = ob(
        &config,
        &[
            "set-budget",
            b,
            "--month",
            "2026-11",
            "--category",
            "Groceries",
            "--amount",
            "25",
        ],
    );
    assert!(ok, "{output}");

    let output = Command::new(env!("CARGO_BIN_EXE_jb-cli"))
        .current_dir(&scratch)
        .args(["backup", b, "budget.zip"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let archive = scratch.join("budget.zip");
    let args = [
        "restore",
        archive.to_str().unwrap(),
        restore.to_str().unwrap(),
    ];
    let (ok, output) = ob(&config, &args);
    assert!(ok, "{output}");
    assert!(!ob(&config, &args).0);
    let restored = restore.join(package.file_name().unwrap());
    let (ok, output) = ob(
        &config,
        &["budget", restored.to_str().unwrap(), "--month", "2026-11"],
    );
    assert!(
        ok && output.contains("Groceries") && output.contains("25"),
        "{output}"
    );
}

#[test]
fn reports_and_budget_shortcuts_use_the_saved_transactions() {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-budget-shortcuts");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let config = scratch.join("config");
    let budget = scratch.join("Shortcuts.ynab4");
    let b = budget.to_str().unwrap();
    let run = |args: &[&str]| {
        let (ok, output) = ob(&config, args);
        assert!(ok, "{args:?}\n{output}");
        output
    };
    run(&["new-budget", b]);
    run(&[
        "add-account",
        b,
        "--name",
        "Checking",
        "--balance",
        "100",
        "--date",
        "2026-10-01",
    ]);
    run(&[
        "add-transaction",
        b,
        "--account",
        "Checking",
        "--date",
        "2026-10-02",
        "--amount",
        "-12",
        "--category",
        "Groceries",
        "--payee",
        "Market",
        "--flag",
        "Red",
        "--check-number",
        "007",
    ]);
    let dump = || serde_json::from_str::<serde_json::Value>(&run(&["dump", b])).unwrap();
    let data = dump();
    let transaction = data["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|transaction| transaction["flag"] == "Red")
        .unwrap();
    assert_eq!(transaction["checkNumber"], "007");
    let id = transaction["entityId"].as_str().unwrap();
    run(&[
        "edit-transaction",
        b,
        id,
        "--flag",
        "",
        "--check-number",
        "",
    ]);
    let data = dump();
    let transaction = data["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|transaction| transaction["entityId"] == id)
        .unwrap();
    assert!(transaction["flag"].is_null() && transaction["checkNumber"].is_null());

    for kind in [
        "spending-by-category",
        "spending-by-payee",
        "spending-trends",
        "income-expense",
        "net-worth",
    ] {
        let output = run(&["report", b, kind, "--from", "2026-10", "--to", "2026-10"]);
        let report: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert!(!report.is_null(), "{kind}");
    }
    for (kind, header) in [
        ("spending-by-category", "Category,Spending"),
        ("spending-by-payee", "Payee,Spending"),
        ("spending-trends", "Month,Everyday Expenses,Total"),
        ("income-expense", ",2026-10"),
        ("net-worth", "Month,Debts,Assets,Net Worth"),
    ] {
        let csv = run(&[
            "report", b, kind, "--format", "csv", "--from", "2026-10", "--to", "2026-10",
        ]);
        assert_eq!(csv.lines().next(), Some(header), "{kind}");
        assert!(csv.lines().count() > 1, "{kind}");
    }
    let csv = run(&["report", b, "spending-by-payee", "--format", "csv"]);
    assert_eq!(csv, "Payee,Spending\nMarket,12.00\n");
    let yearly = run(&["report", b, "spending-trends", "--timeframe", "last-year"]);
    let yearly: serde_json::Value = serde_json::from_str(&yearly).unwrap();
    assert_eq!(yearly["months"].as_array().unwrap().len(), 12);
    assert!(
        !ob(
            &config,
            &[
                "report",
                b,
                "net-worth",
                "--timeframe",
                "last-year",
                "--from",
                "2026-10",
            ]
        )
        .0
    );
    let output = run(&["report", b, "spending-by-payee", "--account", "Checking"]);
    let report: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(report[0]["name"], "Market");
    assert_eq!(report[0]["amount"], 12);
    let output = run(&[
        "report",
        b,
        "spending-by-payee",
        "--exclude-payee",
        "Market",
    ]);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&output).unwrap(),
        serde_json::json!([])
    );

    run(&[
        "set-budget",
        b,
        "--month",
        "2026-10",
        "--category",
        "Fuel",
        "--amount",
        "25",
    ]);
    let move_money = [
        "move-money",
        b,
        "--month",
        "2026-10",
        "--from",
        "Fuel",
        "--to",
        "Groceries",
        "--amount",
        "2",
    ];
    run(&move_money);
    let cover = [
        "cover-overspending",
        b,
        "--month",
        "2026-10",
        "--from",
        "Fuel",
        "--to",
        "Groceries",
    ];
    let before = dump();
    run(&[cover.as_slice(), &["--dry-run"]].concat());
    assert_eq!(dump(), before);
    let insufficient = [
        "cover-overspending",
        b,
        "--month",
        "2026-10",
        "--from",
        "Clothing",
        "--to",
        "Groceries",
    ];
    assert!(!ob(&config, &insufficient).0);
    assert_eq!(dump(), before);
    assert!(run(&cover).contains("Covered 10.00"));
    assert!(!ob(&config, &cover).0);

    for (category, preset, amount) in [
        ("Fuel", "last-month-allocation", "13.00"),
        ("Groceries", "last-month-net-spending", "12.00"),
    ] {
        let output = run(&[
            "quick-budget",
            b,
            "--month",
            "2026-11",
            "--category",
            category,
            "--preset",
            preset,
        ]);
        assert!(
            output.contains(&format!("Set {category} to {amount}")),
            "{output}"
        );
    }
}
