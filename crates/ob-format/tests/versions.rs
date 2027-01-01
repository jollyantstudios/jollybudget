//! Backups, Load Another Version and Make a Fresh Start, on copies of budgets YNAB 4 wrote.

mod common;

use common::{copy_dir, scratch_dir, test_budgets_dir};
use ob_format::{DeviceIdentity, Editor};
use ob_model::{Date, Month};
use serde_json::Value;
use std::path::PathBuf;

fn copy_of(prefix: &str, scratch: &str) -> Option<PathBuf> {
    let dir = test_budgets_dir()?;
    let source = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix))?;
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

fn count(root: &serde_json::Map<String, Value>, key: &str) -> usize {
    root[key]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e.get("isTombstone").and_then(Value::as_bool) != Some(true))
        .count()
}

#[test]
fn ynab_4_backups_are_listed_newest_first_and_read() {
    let Some(pkg) = copy_of("Test 50x - ", "versions-list") else {
        return eprintln!("no test-budgets folder; skipping");
    };
    let found = ob_format::backups(&pkg).unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].time, "2026-11-27T14-18-16");
    assert_eq!(found[0].short_device_id, "A");
    assert_eq!(found[0].device_guid, "090B4F0A-FEA0-0131-E617-1B772C50014B");
    assert!(found[0].unix_time().unwrap() > found[1].unix_time().unwrap());
    let (budget, settings) = found[0].read().unwrap();
    assert_eq!(
        budget["fileMetaData"]["currentKnowledge"],
        "A-216,B-138,C-54,D-63"
    );
    assert!(settings.is_some());
}

#[test]
fn loading_another_version_moves_the_budget_to_a_new_data_folder() {
    let Some(pkg) = copy_of("Test 50x - ", "versions-load") else {
        return eprintln!("no test-budgets folder; skipping");
    };
    let before = ob_format::open(&pkg).unwrap();
    let older = ob_format::backups(&pkg).unwrap().pop().unwrap();
    let (old_budget, _) = older.read().unwrap();

    // YNAB's newest backup already holds the budget as it is, so no second copy is written.
    let saved = ob_format::load_backup(&pkg, &older, &me()).unwrap();
    assert!(saved.is_none());
    assert_eq!(ob_format::backups(&pkg).unwrap().len(), 2);

    let after = ob_format::open(&pkg).unwrap();
    assert_eq!(
        after.meta.relative_data_folder_name.split('-').next(),
        Some("data3")
    );
    assert!(pkg.join("data2-62D135B1").is_dir(), "the old folder stays");
    assert_eq!(after.meta.extra.get("TED"), before.meta.extra.get("TED"));
    assert_eq!(
        count(&after.raw, "transactions"),
        count(&old_budget, "transactions")
    );
    assert!(after.knowledge.dominates(&before.knowledge));

    // Going back to the newest: now the restored budget is backed up first.
    let newest = ob_format::backups(&pkg).unwrap()[0].clone();
    let saved = ob_format::load_backup(&pkg, &newest, &me()).unwrap();
    assert!(saved.is_some_and(|p| p.is_file()));
    let back = ob_format::open(&pkg).unwrap();
    assert_eq!(
        back.meta.relative_data_folder_name.split('-').next(),
        Some("data4")
    );
    assert_eq!(
        count(&back.raw, "transactions"),
        count(&before.raw, "transactions")
    );
    assert_eq!(after.devices.len(), 1);
    assert_eq!(after.devices[0].short_device_id, "A");
    assert!(after.report.conflicts.is_empty());

    // This device edits it as A, with versions newer than anything seen before.
    let mut editor = Editor::open(&pkg, me()).unwrap();
    assert_eq!(editor.short_device_id(), "A");
    editor
        .set_month_note(Month::new(2026, 11).unwrap(), "Restored")
        .unwrap();
    editor.save().unwrap().expect("a diff was written");
    let edited = ob_format::open(&pkg).unwrap();
    assert!(edited.knowledge.get("A") > before.knowledge.get("A"));
}

#[test]
fn a_backup_is_written_once_per_change() {
    let Some(pkg) = copy_of("Test 46 - ", "versions-write") else {
        return eprintln!("no test-budgets folder; skipping");
    };
    let mut edit = Editor::open(&pkg, me()).unwrap();
    edit.set_month_note("2026-11".parse().unwrap(), "Backup test revision")
        .unwrap();
    edit.save().unwrap().expect("wrote a new version");
    let start = ob_format::backups(&pkg).unwrap().len();
    let written = ob_format::write_backup(&pkg, &me()).unwrap().unwrap();
    assert!(written.is_file());
    assert!(ob_format::write_backup(&pkg, &me()).unwrap().is_none());
    let found = ob_format::backups(&pkg).unwrap();
    assert_eq!(found.len(), start + 1);
    let (budget, _) = found[0].read().unwrap();
    let now = ob_format::open(&pkg).unwrap();
    assert_eq!(
        budget["fileMetaData"]["currentKnowledge"].as_str(),
        Some(now.knowledge.to_string().as_str())
    );
    ob_format::save_version(&pkg, &me()).unwrap();
    let versions = ob_format::backups(&pkg).unwrap();
    assert_ne!(versions[0].path, written);
    assert_eq!(versions[0].read().unwrap().0, budget);
}

#[test]
fn a_fresh_start_keeps_accounts_schedules_and_categories() {
    let Some(pkg) = copy_of("Test 51 - ", "versions-fresh") else {
        return eprintln!("no test-budgets folder; skipping");
    };
    let before = ob_format::open(&pkg).unwrap();
    let cutoff = Date::new(2026, 1, 1).unwrap();
    let today = Date::new(2026, 11, 30).unwrap();
    let done = ob_format::fresh_start(&pkg, Some(cutoff), today, &me()).unwrap();
    assert!(done.transactions > 0 && done.months > 0);
    assert!(
        done.copy
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("Test 51 - Ten year demo Before Fresh Start on 2026-11-30~")
    );
    // The copy is the budget as it was.
    let copy = ob_format::open(&done.copy).unwrap();
    assert_eq!(copy.knowledge, before.knowledge);

    let after = ob_format::open(&pkg).unwrap();
    for t in after.raw["transactions"].as_array().unwrap() {
        assert!(t["date"].as_str().unwrap() >= "2026-01-01");
    }
    for m in after.raw["monthlyBudgets"].as_array().unwrap() {
        assert!(m["month"].as_str().unwrap() >= "2026-01-01");
    }
    for key in [
        "accounts",
        "scheduledTransactions",
        "masterCategories",
        "payees",
    ] {
        assert_eq!(count(&after.raw, key), count(&before.raw, key), "{key}");
    }
    assert_eq!(
        count(&after.raw, "transactions") + done.transactions,
        count(&before.raw, "transactions")
    );

    // Everything, when no date is chosen.
    let all = ob_format::fresh_start(&pkg, None, today, &me()).unwrap();
    let empty = ob_format::open(&pkg).unwrap();
    assert_eq!(count(&empty.raw, "transactions"), 0);
    assert_eq!(count(&empty.raw, "monthlyBudgets"), 0);
    assert_eq!(
        count(&empty.raw, "accounts"),
        count(&before.raw, "accounts")
    );
    assert!(all.copy.is_dir());
    Editor::open(&pkg, me()).unwrap();
}

#[test]
fn invalid_restore_leaves_the_live_metadata_and_budget_intact() {
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    let Some(pkg) = copy_of("Test 46 - ", "versions-invalid") else {
        return eprintln!("no test-budgets folder; skipping");
    };
    let meta = pkg.join("Budget.ymeta");
    let before_meta = std::fs::read(&meta).unwrap();
    let before = ob_format::open(&pkg).unwrap();
    let mut invalid = Value::Object(before.raw.clone());
    invalid["accounts"][0]["accountName"] = serde_json::json!([]);
    let source = pkg.join("Backup_2000-01-01T00-00-00_X_invalid.y4backup");
    let mut zip = ZipWriter::new(std::fs::File::create(&source).unwrap());
    zip.start_file("invalid.ynab4", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(&invalid).unwrap())
        .unwrap();
    zip.finish().unwrap();

    let backup = ob_format::Backup::from_path(&source).unwrap();
    assert!(ob_format::load_backup(&pkg, &backup, &me()).is_err());
    assert_eq!(std::fs::read(&meta).unwrap(), before_meta);
    assert_eq!(ob_format::open(&pkg).unwrap().raw, before.raw);
}
