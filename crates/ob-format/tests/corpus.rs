//! Tests against real YNAB 4 budgets.
//!
//! The corpus is the history of github.com/jackturnbull/ynab4-file-structure, one
//! folder per commit, made with `scripts/extract-corpus.sh <repo> corpus`. Each test
//! action was committed twice: "pt 1" right after the action (stale `Budget.yfull`
//! plus a new `.ydiff`) and "pt 2" after YNAB rewrote the snapshot. So loading any
//! two snapshots with the same knowledge must give the same budget.
//!
//! Set OB_CORPUS to use another folder. Tests are skipped when no corpus is present.

mod common;

use common::{corpus_dir, normalize, snapshots};

#[test]
fn every_snapshot_loads_cleanly() {
    for (name, pkg) in snapshots() {
        let b = ob_format::open(&pkg).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            b.report.orphans.is_empty(),
            "{name}: orphans {:?}",
            b.report.orphans
        );
        assert!(
            b.report.conflicts.is_empty(),
            "{name}: conflicts {:?}",
            b.report.conflicts
        );
        assert_eq!(b.name(), "ReverseBudget", "{name}");
        // The merged knowledge must match what the device says it knows.
        let device_knowledge = b.devices[0].knowledge.clone().unwrap();
        assert_eq!(b.knowledge, device_knowledge, "{name}");
    }
}

/// Consecutive commits at the same knowledge are a "pt 1" (snapshot + diffs) and
/// "pt 2" (rewritten snapshot) pair, so they must hold the same budget. Commits further
/// apart can share a knowledge level after a revert yet differ, so only neighbours count.
#[test]
fn consecutive_snapshots_with_equal_knowledge_are_identical() {
    let loaded: Vec<_> = snapshots()
        .into_iter()
        .map(|(name, pkg)| {
            let b = ob_format::open(&pkg).unwrap();
            let pending = b.report.diffs_applied.len();
            (name, b.knowledge.to_string(), pending, normalize(&b.raw))
        })
        .collect();
    let mut compared = 0;
    let mut with_pending_diffs = 0;
    for pair in loaded.windows(2) {
        let (a_name, a_k, a_pending, a) = &pair[0];
        let (b_name, b_k, _, b) = &pair[1];
        if a_k != b_k {
            continue;
        }
        compared += 1;
        if *a_pending > 0 {
            with_pending_diffs += 1;
        }
        for id in a.keys().chain(b.keys()) {
            assert_eq!(
                a.get(id),
                b.get(id),
                "knowledge {a_k}: entity {id} differs between {a_name} and {b_name}"
            );
        }
    }
    if corpus_dir().is_some() {
        assert!(compared >= 15, "expected many pairs, got {compared}");
        assert!(
            with_pending_diffs >= 15,
            "expected pairs where diffs were merged, got {with_pending_diffs}"
        );
    }
}

#[test]
fn diffs_are_applied_only_when_newer_than_snapshot() {
    for (name, pkg) in snapshots() {
        let b = ob_format::open(&pkg).unwrap();
        let snap_k = &b.report.snapshot_knowledge;
        for d in &b.report.diffs_applied {
            assert!(
                !snap_k.dominates(&d.end_version),
                "{name}: applied a diff the snapshot already knew"
            );
        }
    }
}
