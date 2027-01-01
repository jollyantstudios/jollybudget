//! Syncs a phone mirror with a fake cloud folder holding a real YNAB 4 budget (Test 52, written
//! by YNAB 4 on Windows and macOS and by jolly-budget), and checks the result with the package
//! loader. The fake provider follows the contract a real one must keep: listings carry a
//! revision per file, "add" refuses an existing file, and "update" refuses a changed one.

use ob_format::DeviceIdentity;
use ob_model::{Money, Month};
use ob_sync::{ReadOnly, RemoteEntry, WriteMode};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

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

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("ob-sync")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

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

/// A cloud folder on disk. Revisions are content hashes.
struct Cloud {
    root: PathBuf,
    downloads: Vec<String>,
}

fn rev(bytes: &[u8]) -> String {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{:016x}", h.finish())
}

impl Cloud {
    fn list(&self) -> Vec<RemoteEntry> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<RemoteEntry>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(root, &p, out);
                } else {
                    let bytes = std::fs::read(&p).unwrap();
                    out.push(RemoteEntry {
                        path: p
                            .strip_prefix(root)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                        rev: rev(&bytes),
                        size: bytes.len() as u64,
                    });
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &self.root, &mut out);
        out
    }

    fn upload(&self, path: &str, mode: &WriteMode, bytes: &[u8]) -> Result<String, ()> {
        let target = self.root.join(path);
        match mode {
            WriteMode::Add if target.exists() => return Err(()),
            WriteMode::Update { rev: r } if rev(&std::fs::read(&target).map_err(|_| ())?) != *r => {
                return Err(())
            }
            _ => {}
        }
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, bytes).unwrap();
        Ok(rev(bytes))
    }

    fn write(&self, path: &str, text: &str) {
        std::fs::write(self.root.join(path), text).unwrap();
    }
}

/// Runs pull rounds until nothing is left to fetch. Returns the deferred diffs.
fn pull(cloud: &mut Cloud, mirror: &Path, stage: &Path) -> Vec<String> {
    for _ in 0..10 {
        let listing = cloud.list();
        let plan = ob_sync::plan_pull(mirror, &listing).unwrap();
        if plan.downloads.is_empty() {
            return plan.deferred;
        }
        for path in plan.downloads {
            let entry = listing.iter().find(|e| e.path == path).unwrap();
            let tmp = stage.join("download.tmp");
            std::fs::copy(cloud.root.join(&path), &tmp).unwrap();
            ob_sync::store_download(mirror, &path, &entry.rev, &tmp).unwrap();
            cloud.downloads.push(path);
        }
    }
    panic!("pull did not settle");
}

/// Uploads everything pending; returns the paths that clashed.
fn push(cloud: &Cloud, mirror: &Path) -> Vec<String> {
    let mut clashes = Vec::new();
    for upload in ob_sync::plan_push(mirror).unwrap() {
        let bytes = std::fs::read(mirror.join(&upload.path)).unwrap();
        match cloud.upload(&upload.path, &upload.mode, &bytes) {
            Ok(rev) => ob_sync::record_upload(mirror, &upload.path, &rev).unwrap(),
            Err(()) => {
                ob_sync::record_conflict(mirror, &upload.path).unwrap();
                clashes.push(upload.path);
            }
        }
    }
    clashes
}

fn phone(guid: &str) -> DeviceIdentity {
    DeviceIdentity {
        guid: guid.into(),
        friendly_name: "Alex's iPhone".into(),
    }
}

const PHONE: &str = "6E9A3F57-2B4C-4D8E-9F10-112233445566";

struct Setup {
    cloud: Cloud,
    mirror: PathBuf,
    stage: PathBuf,
    data: String,
}

fn setup(name: &str) -> Option<Setup> {
    let source = test_budget("Test 52 - ")?;
    let dir = scratch(name);
    let root = dir.join("cloud").join(source.file_name().unwrap());
    copy_dir(&source, &root);
    let mirror = dir.join("mirror");
    let stage = dir.join("stage");
    std::fs::create_dir_all(&stage).unwrap();
    let data = ob_format::open(&root)
        .unwrap()
        .meta
        .relative_data_folder_name;
    Some(Setup {
        cloud: Cloud {
            root,
            downloads: Vec::new(),
        },
        mirror,
        stage,
        data,
    })
}

fn category(root: &Path) -> String {
    ob_format::open(root)
        .unwrap()
        .budget
        .master_categories
        .iter()
        .flat_map(|m| m.sub_categories.iter().flatten())
        .find(|c| !c.header.is_tombstone && c.name == "Groceries")
        .map(|c| c.header.entity_id.clone())
        .unwrap()
}

#[test]
fn first_pull_starts_from_the_newest_snapshot_and_matches_the_cloud() {
    let Some(mut s) = setup("first") else {
        return eprintln!("no test budgets; skipping");
    };
    let deferred = pull(&mut s.cloud, &s.mirror, &s.stage);
    assert!(deferred.is_empty());
    // YNAB's macOS device advertises a snapshot that knows everything, so no diff is needed.
    let snapshots: Vec<_> = s
        .cloud
        .downloads
        .iter()
        .filter(|p| p.ends_with("Budget.yfull"))
        .collect();
    assert_eq!(
        snapshots,
        [&format!(
            "{}/090B4F0A-FEA0-0131-E617-1B772C50014B/Budget.yfull",
            s.data
        )]
    );
    assert!(!s.cloud.downloads.iter().any(|p| p.ends_with(".ydiff")));
    assert!(!s.cloud.downloads.iter().any(|p| p.ends_with(".y4backup")));

    let cloud = ob_format::open(&s.cloud.root).unwrap();
    let phone_copy = ob_format::open(&s.mirror).unwrap();
    assert_eq!(phone_copy.knowledge, cloud.knowledge);
    assert_eq!(phone_copy.raw, cloud.raw);

    let status = ob_sync::status(&s.mirror, PHONE).unwrap();
    assert!(!status.registered);
    assert_eq!(status.read_only, None);

    // Nothing changed: the next pull fetches nothing.
    let before = s.cloud.downloads.len();
    pull(&mut s.cloud, &s.mirror, &s.stage);
    assert_eq!(s.cloud.downloads.len(), before);
}

#[test]
fn phone_registers_edits_and_ynab_sees_the_change() {
    let Some(mut s) = setup("edit") else {
        return eprintln!("no test budgets; skipping");
    };
    pull(&mut s.cloud, &s.mirror, &s.stage);
    assert!(ob_sync::open_editor(&s.mirror, phone(PHONE)).is_err());
    assert_eq!(ob_sync::register(&s.mirror, phone(PHONE)).unwrap(), "E");
    // Still refused until the registration has been uploaded.
    assert!(ob_sync::open_editor(&s.mirror, phone(PHONE)).is_err());
    let uploads = ob_sync::plan_push(&s.mirror).unwrap();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0].mode, WriteMode::Add);
    assert!(push(&s.cloud, &s.mirror).is_empty());
    let registered: serde_json::Value = serde_json::from_slice(
        &std::fs::read(s.cloud.root.join(&s.data).join("devices/E.ydevice")).unwrap(),
    )
    .unwrap();
    assert_eq!(registered["deviceGUID"], PHONE);
    assert_eq!(registered["knowledge"], "A-88,B-180,C-35,D-8");
    assert_eq!(
        registered["knowledgeInFullBudgetFile"],
        serde_json::Value::Null
    );

    // Our own upload doesn't come back down.
    let before = s.cloud.downloads.len();
    pull(&mut s.cloud, &s.mirror, &s.stage);
    assert_eq!(s.cloud.downloads.len(), before);

    let groceries = category(&s.mirror);
    let mut editor = ob_sync::open_editor(&s.mirror, phone(PHONE)).unwrap();
    let month: Month = "2026-11".parse().unwrap();
    editor
        .set_budgeted(month, &groceries, Money::from_milli(123_450))
        .unwrap();
    let report = ob_sync::save(&s.mirror, editor).unwrap().unwrap();
    assert_eq!(report.end.to_string(), "A-88,B-180,C-35,D-8,E-1");

    let uploads = ob_sync::plan_push(&s.mirror).unwrap();
    assert_eq!(uploads.len(), 2);
    assert!(uploads[0].path.ends_with("_E-1.ydiff"));
    assert!(uploads[0].path.contains(PHONE));
    assert_eq!(uploads[0].mode, WriteMode::Add);
    assert!(uploads[1].path.ends_with("devices/E.ydevice"));
    assert!(matches!(uploads[1].mode, WriteMode::Update { .. }));
    assert!(push(&s.cloud, &s.mirror).is_empty());

    let cloud = ob_format::open(&s.cloud.root).unwrap();
    assert_eq!(cloud.knowledge.to_string(), "A-88,B-180,C-35,D-8,E-1");
    let budgeted = cloud
        .budget
        .monthly_budgets
        .iter()
        .flat_map(|m| m.monthly_sub_category_budgets.iter().flatten())
        .find(|b| b.header.entity_id == format!("MCB/2026-11/{groceries}"))
        .map(|b| b.budgeted);
    assert_eq!(budgeted, Some(Some(Money::from_milli(123_450))));
    assert_eq!(ob_sync::status(&s.mirror, PHONE).unwrap().read_only, None);
}

#[test]
fn phone_imports_another_devices_diffs_and_advertises_its_knowledge() {
    let Some(mut s) = setup("import") else {
        return eprintln!("no test budgets; skipping");
    };
    pull(&mut s.cloud, &s.mirror, &s.stage);
    ob_sync::register(&s.mirror, phone(PHONE)).unwrap();
    push(&s.cloud, &s.mirror);

    // A desktop on the same cloud folder edits the budget (written with the same editor
    // YNAB 4 has accepted in Tests 46–56).
    let desktop = DeviceIdentity {
        guid: "1C981C3C-9F61-42BA-97D0-7E2F1749C608".into(),
        friendly_name: "jolly-budget".into(),
    };
    let groceries = category(&s.cloud.root);
    let mut editor = ob_format::Editor::open(&s.cloud.root, desktop).unwrap();
    editor
        .set_budgeted(
            "2026-12".parse().unwrap(),
            &groceries,
            Money::from_milli(5_000),
        )
        .unwrap();
    editor.save().unwrap().unwrap();

    pull(&mut s.cloud, &s.mirror, &s.stage);
    let last = s.cloud.downloads.iter().rev().take(2).collect::<Vec<_>>();
    assert!(last[0].ends_with("_D-9.ydiff"), "{last:?}");
    assert!(last[1].ends_with("devices/D.ydevice"), "{last:?}");
    let phone_copy = ob_format::open(&s.mirror).unwrap();
    assert_eq!(phone_copy.knowledge.to_string(), "A-88,B-180,C-35,D-9");
    assert_eq!(phone_copy.raw, ob_format::open(&s.cloud.root).unwrap().raw);

    assert!(ob_sync::advertise(&s.mirror, phone(PHONE)).unwrap());
    assert!(push(&s.cloud, &s.mirror).is_empty());
    let device: serde_json::Value = serde_json::from_slice(
        &std::fs::read(s.cloud.root.join(&s.data).join("devices/E.ydevice")).unwrap(),
    )
    .unwrap();
    assert_eq!(device["knowledge"], "A-88,B-180,C-35,D-9");
    assert!(!ob_sync::advertise(&s.mirror, phone(PHONE)).unwrap());
}

#[test]
fn diffs_wait_for_the_ones_before_them_and_conflicted_copies_are_ignored() {
    let Some(mut s) = setup("order") else {
        return eprintln!("no test budgets; skipping");
    };
    pull(&mut s.cloud, &s.mirror, &s.stage);
    let folder = format!("{}/1C981C3C-9F61-42BA-97D0-7E2F1749C608", s.data);
    let body = |start: &str, end: &str| {
        format!(
            r#"{{"items":[],"dataVersion":"4.2","deviceGUID":"1C981C3C-9F61-42BA-97D0-7E2F1749C608","startVersion":"{start}","endVersion":"{end}","budgetDataGUID":"x","publishTime":"Sun Nov 29 12:00:00 GMT+0000 2026"}}"#
        )
    };
    // D-9..D-10 arrives before D-8..D-9 has finished uploading.
    let late = format!("{folder}/A-88,B-180,C-35,D-9_D-10.ydiff");
    s.cloud.write(&late, &body("A-88,B-180,C-35,D-9", "D-10"));
    s.cloud.write(
        &format!("{folder}/A-88,B-180,C-35,D-8_D-9 (Alex's conflicted copy 2026-11-29).ydiff"),
        &body("A-88,B-180,C-35,D-8", "D-9"),
    );
    let deferred = pull(&mut s.cloud, &s.mirror, &s.stage);
    assert_eq!(deferred, std::slice::from_ref(&late));
    assert!(!s.cloud.downloads.iter().any(|p| p.contains("conflicted")));

    s.cloud.write(
        &format!("{folder}/A-88,B-180,C-35,D-8_D-9.ydiff"),
        &body("A-88,B-180,C-35,D-8", "D-9"),
    );
    let deferred = pull(&mut s.cloud, &s.mirror, &s.stage);
    assert!(deferred.is_empty());
    let last: Vec<_> = s.cloud.downloads.iter().rev().take(2).cloned().collect();
    assert!(
        last[1].ends_with(",D-8_D-9.ydiff") && last[0] == late,
        "{last:?}"
    );
    assert_eq!(
        ob_format::open(&s.mirror).unwrap().knowledge.to_string(),
        "A-88,B-180,C-35,D-10"
    );
}

#[test]
fn a_changed_device_file_makes_the_budget_read_only_until_the_phone_registers_again() {
    let Some(mut s) = setup("changed") else {
        return eprintln!("no test budgets; skipping");
    };
    pull(&mut s.cloud, &s.mirror, &s.stage);
    ob_sync::register(&s.mirror, phone(PHONE)).unwrap();
    push(&s.cloud, &s.mirror);

    // A restored backup of the phone, with the same identity, writes as E elsewhere.
    let path = format!("{}/devices/E.ydevice", s.data);
    let text = std::fs::read_to_string(s.cloud.root.join(&path)).unwrap();
    s.cloud.write(
        &path,
        &text.replace("A-88,B-180,C-35,D-8", "A-88,B-180,C-35,D-8,E-3"),
    );
    pull(&mut s.cloud, &s.mirror, &s.stage);
    let status = ob_sync::status(&s.mirror, PHONE).unwrap();
    assert_eq!(
        status.read_only,
        Some(ReadOnly::DeviceChanged {
            short_id: "E".into()
        })
    );
    assert!(ob_sync::open_editor(&s.mirror, phone(PHONE)).is_err());

    ob_sync::reset_registration(&s.mirror).unwrap();
    let fresh = "0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0";
    assert_eq!(ob_sync::register(&s.mirror, phone(fresh)).unwrap(), "F");
    assert!(push(&s.cloud, &s.mirror).is_empty());
    assert_eq!(ob_sync::status(&s.mirror, fresh).unwrap().read_only, None);
}

#[test]
fn a_device_taking_the_same_slot_first_sends_the_phone_to_the_next_one() {
    let Some(mut s) = setup("race") else {
        return eprintln!("no test budgets; skipping");
    };
    pull(&mut s.cloud, &s.mirror, &s.stage);
    ob_sync::register(&s.mirror, phone(PHONE)).unwrap();
    // Another phone uploads E.ydevice between our pull and our push.
    let path = format!("{}/devices/E.ydevice", s.data);
    s.cloud.write(
        &path,
        r#"{"deviceGUID":"99999999-0000-0000-0000-000000000000","shortDeviceId":"E","knowledge":"A-88,B-180,C-35,D-8","hasFullKnowledge":true,"formatVersion":"1.2"}"#,
    );
    assert_eq!(push(&s.cloud, &s.mirror), [path]);
    assert!(!ob_sync::status(&s.mirror, PHONE).unwrap().registered);
    pull(&mut s.cloud, &s.mirror, &s.stage);
    assert_eq!(ob_sync::register(&s.mirror, phone(PHONE)).unwrap(), "F");
    assert!(push(&s.cloud, &s.mirror).is_empty());
}

#[test]
fn unsent_changes_go_to_lost_and_found_when_the_budget_moves_to_a_new_data_folder() {
    let Some(mut s) = setup("moved") else {
        return eprintln!("no test budgets; skipping");
    };
    pull(&mut s.cloud, &s.mirror, &s.stage);
    ob_sync::register(&s.mirror, phone(PHONE)).unwrap();
    assert!(push(&s.cloud, &s.mirror).is_empty());
    let groceries = category(&s.mirror);
    let mut editor = ob_sync::open_editor(&s.mirror, phone(PHONE)).unwrap();
    editor
        .set_budgeted(
            "2026-11".parse().unwrap(),
            &groceries,
            Money::from_milli(1_000),
        )
        .unwrap();
    ob_sync::save(&s.mirror, editor).unwrap().unwrap();

    // Offline meanwhile, YNAB 4 moves the budget to a new data folder.
    let moved = "data2~0A1B2C3D";
    std::fs::rename(s.cloud.root.join(&s.data), s.cloud.root.join(moved)).unwrap();
    let meta = std::fs::read_to_string(s.cloud.root.join("Budget.ymeta")).unwrap();
    s.cloud.write("Budget.ymeta", &meta.replace(&s.data, moved));

    for _ in 0..10 {
        let plan = ob_sync::plan_pull(&s.mirror, &s.cloud.list()).unwrap();
        if plan.downloads.is_empty() {
            break;
        }
        let listing = s.cloud.list();
        for path in plan.downloads {
            let entry = listing.iter().find(|e| e.path == path).unwrap();
            let tmp = s.stage.join("download.tmp");
            std::fs::copy(s.cloud.root.join(&path), &tmp).unwrap();
            ob_sync::store_download(&s.mirror, &path, &entry.rev, &tmp).unwrap();
        }
    }
    assert!(!s.mirror.join(&s.data).exists());
    let uploads = ob_sync::plan_push(&s.mirror).unwrap();
    assert_eq!(uploads.len(), 1);
    assert!(uploads[0]
        .path
        .starts_with(&format!("lost+found/{}-", s.data)));
    assert!(uploads[0].path.ends_with("_E-1.ydiff"));
    assert!(push(&s.cloud, &s.mirror).is_empty());
    assert!(s.cloud.root.join(&uploads[0].path).is_file());
    assert_eq!(
        ob_format::open(&s.mirror).unwrap().raw,
        ob_format::open(&s.cloud.root).unwrap().raw
    );
}

#[test]
fn a_newer_format_is_read_only() {
    let Some(mut s) = setup("format") else {
        return eprintln!("no test budgets; skipping");
    };
    let meta = std::fs::read_to_string(s.cloud.root.join("Budget.ymeta")).unwrap();
    s.cloud.write(
        "Budget.ymeta",
        &meta.replace("\"formatVersion\": \"2\"", "\"formatVersion\": \"3\""),
    );
    pull(&mut s.cloud, &s.mirror, &s.stage);
    let status = ob_sync::status(&s.mirror, PHONE).unwrap();
    assert_eq!(
        status.read_only,
        Some(ReadOnly::NewerFormat {
            version: "3".into()
        })
    );
    assert!(ob_sync::register(&s.mirror, phone(PHONE)).is_err());
}
