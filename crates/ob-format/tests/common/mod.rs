//! Shared helpers for tests that read real YNAB 4 budgets from disk.
#![allow(dead_code)]

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn corpus_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("OB_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus"));
    dir.is_dir().then_some(dir)
}

/// (snapshot folder name, path to its .ynab4 package), in commit order.
pub fn snapshots() -> Vec<(String, PathBuf)> {
    let Some(dir) = corpus_dir() else {
        eprintln!("no corpus found; skipping (see scripts/extract-corpus.sh)");
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for snap in entries {
        if let Some(pkg) = find_package(&snap) {
            out.push((
                snap.file_name().unwrap().to_string_lossy().into_owned(),
                pkg,
            ));
        }
    }
    out
}

pub fn find_package(dir: &Path) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "ynab4") {
            return Some(p);
        }
        if p.is_dir() {
            if let Some(found) = find_package(&p) {
                return Some(found);
            }
        }
    }
    None
}

const NESTED_KEYS: &[&str] = &[
    "subCategories",
    "monthlySubCategoryBudgets",
    "subTransactions",
    "renameConditions",
    "locations",
];

/// Flattens a budget into entityId → entity, dropping what YNAB writes inconsistently
/// between snapshots and diffs (nulls, false defaults, nested arrays).
pub fn normalize(root: &Map<String, Value>) -> BTreeMap<String, Value> {
    fn clean(v: &Value, out: &mut BTreeMap<String, Value>) {
        let Some(obj) = v.as_object() else { return };
        let mut m = Map::new();
        for (k, val) in obj {
            if NESTED_KEYS.contains(&k.as_str()) {
                if let Value::Array(children) = val {
                    for c in children {
                        clean(c, out);
                    }
                }
                continue;
            }
            let is_default = val.is_null()
                || val.as_str() == Some("")
                || (matches!(k.as_str(), "isTombstone" | "isResolvedConflict") && val == &Value::Bool(false))
                || k == "madeWithKnowledge"
                // Written by YNAB when it rewrites the snapshot; derived, not synced.
                || k == "cachedBalance";
            if !is_default {
                m.insert(k.clone(), val.clone());
            }
        }
        if let Some(id) = obj.get("entityId").and_then(Value::as_str) {
            out.insert(id.to_owned(), Value::Object(m));
        }
    }
    let mut out = BTreeMap::new();
    for (k, v) in root {
        match v {
            Value::Array(items) => items.iter().for_each(|i| clean(i, &mut out)),
            Value::Object(_) if k == "budgetMetaData" => clean(v, &mut out),
            _ => {}
        }
    }
    out
}

/// Folder of git-ignored test budgets that have been opened in YNAB 4 (see test-budgets/EXPECTED.md).
/// Set OB_TEST_BUDGETS to use another folder.
pub fn test_budgets_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("OB_TEST_BUDGETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-budgets"));
    dir.is_dir().then_some(dir)
}

/// Copies a directory tree (files and folders only).
pub fn copy_dir(from: &Path, to: &Path) {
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

/// A fresh empty folder under the target directory, removed first if it exists.
pub fn scratch_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
