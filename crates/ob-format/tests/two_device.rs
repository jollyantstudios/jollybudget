//! Budgets opened on a second device.
//!
//! The copies in test-budgets/ (snapshots 36 and 46 of the corpus) were opened in
//! YNAB 4 on a Mac, which registered it as device B. YNAB wrote `devices/B.ydevice`,
//! a diff `A-83,B-0_B-122.ydiff` (122 empty monthly budgets, 2017-11 to 2027-12) and
//! a full snapshot in B's own folder. Skipped when the folder is absent.

mod common;

use common::{copy_dir, normalize, scratch_dir, test_budgets_dir};
use std::path::PathBuf;

fn two_device_packages() -> Vec<PathBuf> {
    let Some(dir) = test_budgets_dir() else {
        eprintln!("no test-budgets folder; skipping");
        return Vec::new();
    };
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "ynab4"))
        // Only the copies YNAB opened (36 and 46); later copies also carry edits by `ob`.
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.starts_with("Test 36 - ") || n.starts_with("Test 46 - ")
        })
        .filter(|p| {
            ob_format::open(p)
                .map(|b| b.devices.len() >= 2)
                .unwrap_or(false)
        })
        .collect();
    out.sort();
    out
}

#[test]
fn second_device_snapshot_is_used() {
    for pkg in two_device_packages() {
        let b = ob_format::open(&pkg).unwrap();
        let name = b.name();
        assert!(
            b.report.conflicts.is_empty(),
            "{name}: {:?}",
            b.report.conflicts
        );
        assert!(
            b.report.orphans.is_empty(),
            "{name}: {:?}",
            b.report.orphans
        );
        assert_eq!(b.knowledge.get("B"), 122, "{name}");
        // B knows everything, so its snapshot is the starting point and no diff is pending.
        let snap_dir = b
            .report
            .snapshot
            .as_ref()
            .unwrap()
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_owned();
        let b_guid = &b
            .devices
            .iter()
            .find(|d| d.short_device_id == "B")
            .unwrap()
            .device_guid;
        assert_eq!(snap_dir.to_string_lossy(), b_guid.as_str(), "{name}");
        assert!(b.report.diffs_applied.is_empty(), "{name}");
        // B knows everything; A (the original machine) has not seen B's changes.
        let device = |id: &str| b.devices.iter().find(|d| d.short_device_id == id).unwrap();
        assert_eq!(device("B").knowledge.as_ref(), Some(&b.knowledge), "{name}");
        let a = device("A").knowledge.clone().unwrap();
        assert!(
            b.knowledge.strictly_dominates(&a),
            "{name}: A should be behind"
        );
        assert_eq!(a.get("B"), 0, "{name}");
    }
}

/// Without B's snapshot, A's snapshot plus B's diff must rebuild what YNAB wrote for B.
#[test]
fn first_device_snapshot_plus_second_device_diff_equals_second_snapshot() {
    let packages = two_device_packages();
    for (i, pkg) in packages.iter().enumerate() {
        let full = ob_format::open(pkg).unwrap();
        let b_guid = full
            .devices
            .iter()
            .find(|d| d.short_device_id == "B")
            .unwrap()
            .device_guid
            .clone();

        let copy = scratch_dir(&format!("two-device-{i}")).join(pkg.file_name().unwrap());
        copy_dir(pkg, &copy);
        let b_snapshot = copy
            .join(&full.meta.relative_data_folder_name)
            .join(&b_guid)
            .join("Budget.yfull");
        std::fs::remove_file(&b_snapshot).unwrap();

        let rebuilt = ob_format::open(&copy).unwrap();
        let name = full.name();
        assert_eq!(
            rebuilt.report.diffs_applied.len(),
            1,
            "{name}: only B's diff should be pending"
        );
        assert_eq!(rebuilt.report.diffs_applied[0].item_count, 122, "{name}");
        assert_eq!(rebuilt.knowledge, full.knowledge, "{name}");
        let (a, b) = (normalize(&rebuilt.raw), normalize(&full.raw));
        for id in a.keys().chain(b.keys()) {
            assert_eq!(a.get(id), b.get(id), "{name}: entity {id} differs");
        }
        assert_eq!(
            rebuilt.budget.monthly_budgets.len(),
            full.budget.monthly_budgets.len(),
            "{name}"
        );
    }
}
