//! The sync driver against a fake provider: a folder on disk holding a real YNAB 4 budget
//! (Test 52), with per-file revisions and the same write conditions as Dropbox.

use super::*;
use ob_format::Editor;
use ob_model::Money;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

struct Folder {
    kind: ProviderKind,
    root: PathBuf,
    downloads: Vec<String>,
    uploads: Vec<String>,
    fail_download: bool,
    fail_upload: bool,
}

fn rev(bytes: &[u8]) -> String {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{:016x}", h.finish())
}

impl Provider for Folder {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn writable_budget_id(&mut self, folder: &str) -> Result<String> {
        anyhow::ensure!(
            self.root.join(folder).is_dir(),
            "The source folder is missing."
        );
        if let Some(name) = folder.strip_prefix("YNAB/") {
            let destination = format!("jolly-budget/{name}");
            if self.root.join(&destination).is_dir() {
                return Ok(destination);
            }
        }
        Ok(folder.to_owned())
    }

    fn find_budgets(&mut self) -> Result<Vec<RemoteBudget>> {
        Ok(fs::read_dir(self.root.join("YNAB"))?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".ynab4"))
            .map(|name| RemoteBudget {
                id: format!("YNAB/{name}"),
                name,
            })
            .collect())
    }

    fn create_budget_folder(&mut self, name: &str) -> Result<RemoteBudget> {
        let dir = self.root.join("YNAB").join(name);
        if dir.exists() {
            return Err(BudgetExists(name.to_owned()).into());
        }
        fs::create_dir_all(&dir)?;
        Ok(RemoteBudget {
            id: format!("YNAB/{name}"),
            name: name.to_owned(),
        })
    }

    fn list_files(&mut self, folder: &str) -> Result<Vec<RemoteEntry>> {
        fn walk(base: &Path, dir: &Path, out: &mut Vec<RemoteEntry>) {
            for e in fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(base, &p, out);
                } else {
                    let bytes = fs::read(&p).unwrap();
                    out.push(RemoteEntry {
                        path: p
                            .strip_prefix(base)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                        rev: rev(&bytes),
                        size: bytes.len() as u64,
                    });
                }
            }
        }
        let base = self.root.join(folder);
        let mut out = Vec::new();
        walk(&base, &base, &mut out);
        Ok(out)
    }

    fn download(&mut self, folder: &str, path: &str) -> Result<(Vec<u8>, String)> {
        if self.fail_download {
            bail!("Could not reach {}", self.kind.name());
        }
        self.downloads.push(path.to_owned());
        let bytes = fs::read(self.root.join(folder).join(path))?;
        let r = rev(&bytes);
        Ok((bytes, r))
    }

    fn upload(
        &mut self,
        folder: &str,
        path: &str,
        bytes: &[u8],
        mode: &WriteMode,
    ) -> Result<String> {
        if self.fail_upload {
            bail!("{} temporarily unavailable (HTTP 503).", self.kind.name());
        }
        let target = self.root.join(folder).join(path);
        match mode {
            WriteMode::Add if target.exists() => return Err(WriteConflict.into()),
            WriteMode::Update { rev: r }
                if fs::read(&target).map(|b| rev(&b)).ok() != Some(r.clone()) =>
            {
                return Err(WriteConflict.into());
            }
            _ => {}
        }
        fs::create_dir_all(target.parent().unwrap())?;
        fs::write(&target, bytes)?;
        self.uploads.push(path.to_owned());
        Ok(rev(bytes))
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            fs::copy(&src, &dst).unwrap();
        }
    }
}

const BUDGET: &str = "Test 52 - Flags, categories, payees~3F76EF73.ynab4";

fn setup(name: &str) -> Option<(Folder, PathBuf)> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-budgets")
        .join(BUDGET);
    if !source.is_dir() {
        eprintln!("no test budgets; skipping");
        return None;
    }
    let dir = std::env::temp_dir().join("ob-cloud-tests").join(name);
    let _ = fs::remove_dir_all(&dir);
    copy_dir(&source, &dir.join("cloud/YNAB").join(BUDGET));
    Some((
        Folder {
            kind: ProviderKind::Dropbox,
            root: dir.join("cloud"),
            downloads: Vec::new(),
            uploads: Vec::new(),
            fail_download: false,
            fail_upload: false,
        },
        dir.join("cache"),
    ))
}

fn computer() -> DeviceIdentity {
    DeviceIdentity {
        guid: "5C1B6E0A-7D2F-4E8B-9A3C-0D1E2F3A4B5C".into(),
        friendly_name: "Alex's MacBook Pro".into(),
    }
}

fn groceries(path: &Path) -> String {
    ob_format::open(path)
        .unwrap()
        .budget
        .master_categories
        .iter()
        .flat_map(|m| m.sub_categories.iter().flatten())
        .find(|c| !c.header.is_tombstone && c.name == "Groceries")
        .map(|c| c.header.entity_id.clone())
        .unwrap()
}

/// What the desktop app's Session::edit does: an editor on the mirror, under the lock.
fn desktop_edit(mirror: &Path, milli: i64) {
    let _lock = ob_format::package_lock();
    let category = groceries(mirror);
    let mut editor = Editor::open(mirror, computer()).unwrap();
    editor
        .set_budgeted(
            "2026-12".parse().unwrap(),
            &category,
            Money::from_milli(milli),
        )
        .unwrap();
    editor.save().unwrap().unwrap();
}

#[test]
fn migrated_link_keeps_pending_edits_and_survives_legacy_folder_rename() {
    let Some((mut cloud, cache)) = setup("dropbox-migration") else {
        return;
    };
    let budget = cloud.find_budgets().unwrap().remove(0);
    let (mirror, _) = link(&mut cloud, &budget, &cache, &computer()).unwrap();
    let source = cloud.root.join(&budget.id);
    let destination = format!("jolly-budget/{BUDGET}");
    let target = cloud.root.join(&destination);
    copy_dir(&source, &target);

    desktop_edit(&mirror, 42_000);
    let report = sync(&mut cloud, &budget.id, &mirror, &computer()).unwrap();
    assert!(report.uploaded > 0);
    assert_eq!(Link::read(&mirror).unwrap().folder, destination);
    assert_ne!(
        ob_format::open(&source).unwrap().raw,
        ob_format::open(&target).unwrap().raw
    );

    fs::rename(&source, source.with_extension("archived")).unwrap();
    desktop_edit(&mirror, 43_000);
    let report = sync(&mut cloud, &budget.id, &mirror, &computer()).unwrap();
    assert!(report.uploaded > 0);
    assert_eq!(
        ob_format::open(&mirror).unwrap().raw,
        ob_format::open(&target).unwrap().raw
    );
}

#[test]
fn linking_registers_the_computer_and_edits_upload_as_its_own_diff() {
    let Some((mut cloud, cache)) = setup("link") else {
        return;
    };
    let budgets = cloud.find_budgets().unwrap();
    assert_eq!(budgets.len(), 1);
    let (mirror, report) = link(&mut cloud, &budgets[0], &cache, &computer()).unwrap();
    assert!(mirror.ends_with(BUDGET));
    assert_eq!(report.read_only, None);
    assert_eq!(report.uploaded, 1, "the registration");
    assert_eq!(Link::read(&mirror).unwrap().folder, budgets[0].id);
    let device = cloud
        .root
        .join(&budgets[0].id)
        .join("data1~DB3EA1D2/devices/E.ydevice");
    let registered: serde_json::Value =
        serde_json::from_slice(&fs::read(&device).unwrap()).unwrap();
    assert_eq!(registered["deviceGUID"], computer().guid);
    assert_eq!(registered["friendlyName"], "Alex's MacBook Pro");

    desktop_edit(&mirror, 42_000);
    let report = sync(&mut cloud, &budgets[0].id, &mirror, &computer()).unwrap();
    assert_eq!(report.uploaded, 2, "the diff, then the device file");
    assert_eq!(report.downloaded, 0);
    assert!(cloud.uploads[1].ends_with("_E-1.ydiff"));
    assert!(cloud.uploads[2].ends_with("devices/E.ydevice"));
    let remote = ob_format::open(cloud.root.join(&budgets[0].id)).unwrap();
    assert_eq!(remote.knowledge.to_string(), "A-88,B-180,C-35,D-8,E-1");
    assert_eq!(remote.raw, ob_format::open(&mirror).unwrap().raw);

    // Nothing new on either side: nothing moves.
    let report = sync(&mut cloud, &budgets[0].id, &mirror, &computer()).unwrap();
    assert_eq!((report.downloaded, report.uploaded), (0, 0));
    assert_eq!(
        ob_sync::status(&mirror, &computer().guid)
            .unwrap()
            .read_only,
        None
    );
}

#[test]
fn another_devices_changes_arrive_and_the_computer_advertises_them() {
    let Some((mut cloud, cache)) = setup("arrive") else {
        return;
    };
    let budget = cloud.find_budgets().unwrap().remove(0);
    let (mirror, _) = link(&mut cloud, &budget, &cache, &computer()).unwrap();

    // A phone (device F) edits in the cloud.
    let phone = DeviceIdentity {
        guid: "6E9A3F57-2B4C-4D8E-9F10-112233445566".into(),
        friendly_name: "Alex's iPhone".into(),
    };
    let remote_path = cloud.root.join(&budget.id);
    let category = groceries(&remote_path);
    let mut editor = Editor::open(&remote_path, phone).unwrap();
    editor
        .set_budgeted(
            "2026-12".parse().unwrap(),
            &category,
            Money::from_milli(7_000),
        )
        .unwrap();
    editor.save().unwrap().unwrap();

    let report = sync(&mut cloud, &budget.id, &mirror, &computer()).unwrap();
    assert_eq!(report.downloaded, 2, "the phone's device file and diff");
    assert_eq!(
        report.uploaded, 1,
        "this computer's device file, advertising F-1"
    );
    let mine: serde_json::Value = serde_json::from_slice(
        &fs::read(remote_path.join("data1~DB3EA1D2/devices/E.ydevice")).unwrap(),
    )
    .unwrap();
    assert_eq!(mine["knowledge"], "A-88,B-180,C-35,D-8,F-1");
    assert_eq!(
        ob_format::open(&mirror).unwrap().raw,
        ob_format::open(&remote_path).unwrap().raw
    );
}

#[test]
fn a_changed_device_file_stops_uploads() {
    let Some((mut cloud, cache)) = setup("readonly") else {
        return;
    };
    let budget = cloud.find_budgets().unwrap().remove(0);
    let (mirror, _) = link(&mut cloud, &budget, &cache, &computer()).unwrap();
    let device = cloud
        .root
        .join(&budget.id)
        .join("data1~DB3EA1D2/devices/E.ydevice");
    let text = fs::read_to_string(&device).unwrap();
    fs::write(&device, text.replace("D-8\"", "D-8,E-9\"")).unwrap();

    desktop_edit(&mirror, 1_000);
    let before = cloud.uploads.len();
    let report = sync(&mut cloud, &budget.id, &mirror, &computer()).unwrap();
    assert!(report.read_only.is_some());
    assert_eq!(
        cloud.uploads.len(),
        before,
        "nothing uploaded while read-only"
    );
}

#[test]
fn losing_a_registration_race_takes_the_next_letter() {
    let Some((mut cloud, cache)) = setup("race") else {
        return;
    };
    let budget = cloud.find_budgets().unwrap().remove(0);
    let link = Link {
        provider: ProviderKind::Dropbox,
        folder: budget.id.clone(),
        name: budget.name.clone(),
    };
    let mirror = link.mirror(&cache).unwrap();
    // Pull and register locally, then another device takes E before the upload.
    pull(&mut cloud, &budget.id, &mirror, &mut SyncReport::default()).unwrap();
    ob_sync::register(&mirror, computer()).unwrap();
    fs::write(
        cloud.root.join(&budget.id).join("data1~DB3EA1D2/devices/E.ydevice"),
        r#"{"deviceGUID":"99999999-0000-0000-0000-000000000000","shortDeviceId":"E","knowledge":"A-88,B-180,C-35,D-8","hasFullKnowledge":true,"formatVersion":"1.2"}"#,
    )
    .unwrap();
    let report = sync(&mut cloud, &budget.id, &mirror, &computer()).unwrap();
    assert_eq!(report.read_only, None);
    assert_eq!(
        ob_sync::status(&mirror, &computer().guid)
            .unwrap()
            .short_id
            .as_deref(),
        Some("F")
    );
}

#[test]
fn mirrors_are_named_like_the_cloud_budget() {
    let link = Link {
        provider: ProviderKind::GoogleDrive,
        folder: "1AbC".into(),
        name: "Home~1A2B3C4D.ynab4".into(),
    };
    let mirror = link.mirror(Path::new("/cache")).unwrap();
    assert!(mirror.starts_with("/cache/google-drive"));
    assert!(mirror.ends_with("Home~1A2B3C4D.ynab4"));
    for bad in ["../x.ynab4", ".ynab4", "a/b.ynab4", "notes"] {
        let mut l = link.clone();
        l.name = bad.into();
        assert!(l.mirror(Path::new("/cache")).is_err(), "{bad}");
    }
}

#[test]
fn a_local_budget_uploads_into_the_ynab_folder_and_becomes_a_linked_copy() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-budgets")
        .join(BUDGET);
    if !source.is_dir() {
        return eprintln!("no test budgets; skipping");
    }
    let dir = std::env::temp_dir().join("ob-cloud-tests").join("upload");
    let _ = fs::remove_dir_all(&dir);
    let local = dir.join("local").join(BUDGET);
    copy_dir(&source, &local);
    fs::create_dir_all(dir.join("cloud/YNAB")).unwrap();
    let mut cloud = Folder {
        kind: ProviderKind::Dropbox,
        root: dir.join("cloud"),
        downloads: Vec::new(),
        uploads: Vec::new(),
        fail_download: false,
        fail_upload: false,
    };
    let (mirror, budget) =
        upload_budget(&mut cloud, &local, &dir.join("cache"), &computer()).unwrap();
    assert_eq!(budget.name, BUDGET);
    let remote = cloud.root.join(&budget.id);
    assert!(remote.join("Budget.ymeta").is_file());
    assert!(!fs::read_dir(&remote)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().ends_with(".y4backup")));
    let original = ob_format::open(&local).unwrap();
    assert_eq!(ob_format::open(&remote).unwrap().raw, original.raw);
    assert_eq!(ob_format::open(&mirror).unwrap().raw, original.raw);
    assert_eq!(Link::read(&mirror).unwrap().folder, budget.id);
    // The computer registered in the uploaded budget.
    assert!(remote.join("data1~DB3EA1D2/devices/E.ydevice").is_file());

    // Uploading the same budget again is refused, and so is uploading the linked copy.
    let again = upload_budget(&mut cloud, &local, &dir.join("cache"), &computer()).unwrap_err();
    assert!(again.is::<BudgetExists>(), "{again:#}");
    assert!(upload_budget(&mut cloud, &mirror, &dir.join("cache"), &computer()).is_err());
}

#[test]
fn a_dropbox_copy_moves_to_google_drive_keeping_the_computers_registration() {
    let Some((mut dropbox, cache)) = setup("move") else {
        return;
    };
    let budget = dropbox.find_budgets().unwrap().remove(0);
    let (mirror, _) = link(&mut dropbox, &budget, &cache, &computer()).unwrap();
    desktop_edit(&mirror, 9_000);
    sync(&mut dropbox, &budget.id, &mirror, &computer()).unwrap();

    let drive_root = cache.parent().unwrap().join("drive");
    fs::create_dir_all(drive_root.join("YNAB")).unwrap();
    let mut drive = Folder {
        kind: ProviderKind::GoogleDrive,
        root: drive_root,
        downloads: Vec::new(),
        uploads: Vec::new(),
        fail_download: false,
        fail_upload: false,
    };
    let (moved, uploaded) = upload_budget(&mut drive, &mirror, &cache, &computer()).unwrap();
    assert_ne!(moved, mirror);
    assert_eq!(
        Link::read(&moved).unwrap().provider,
        ProviderKind::GoogleDrive
    );
    let remote = drive.root.join(&uploaded.id);
    assert!(!remote.join(".ob-sync.json").exists());
    assert!(!remote.join(".ob-cloud.json").exists());
    assert_eq!(
        ob_sync::status(&moved, &computer().guid)
            .unwrap()
            .short_id
            .as_deref(),
        Some("E"),
        "still device E, whose diff came along"
    );
    assert_eq!(
        ob_format::open(&moved).unwrap().raw,
        ob_format::open(&mirror).unwrap().raw
    );
    // Edits on the moved copy go to Google Drive as E-2.
    desktop_edit(&moved, 10_000);
    let report = sync(&mut drive, &uploaded.id, &moved, &computer()).unwrap();
    assert_eq!(report.read_only, None);
    assert!(
        drive.uploads.iter().any(|p| p.ends_with("_E-2.ydiff")),
        "{:?}",
        drive.uploads
    );
    assert!(upload_budget(&mut drive, &moved, &cache, &computer()).is_err());
}

#[test]
fn transfer_failures_do_not_link_incomplete_budgets_and_can_be_retried() -> Result<()> {
    for kind in [
        ProviderKind::Dropbox,
        ProviderKind::GoogleDrive,
        ProviderKind::YandexDisk,
    ] {
        let temporary =
            std::env::temp_dir().join(format!("ob-cloud-failure-{}", uuid::Uuid::new_v4()));
        let provider_root = temporary.join("cloud");
        let remote_id = "YNAB/Recovery.ynab4";
        let remote = provider_root.join(remote_id);
        let device = computer();
        let data = remote.join("data1~Recovery");
        fs::create_dir_all(data.join(&device.guid))?;
        fs::create_dir_all(data.join("devices"))?;
        fs::write(
            remote.join("Budget.ymeta"),
            br#"{"relativeDataFolderName":"data1~Recovery","formatVersion":"2"}"#,
        )?;
        fs::write(
            data.join(&device.guid).join("Budget.yfull"),
            br#"{"fileMetaData":{"currentKnowledge":"A-1","budgetDataVersion":"4.2"}}"#,
        )?;
        fs::write(
            data.join("devices/A.ydevice"),
            serde_json::json!({
                "deviceGUID": device.guid, "shortDeviceId": "A", "formatVersion": "1.2",
                "knowledge": "A-1", "knowledgeInFullBudgetFile": "A-1",
                "hasFullKnowledge": true
            })
            .to_string(),
        )?;

        let budget = RemoteBudget {
            id: remote_id.into(),
            name: "Recovery.ynab4".into(),
        };
        let cache = temporary.join("cache");
        let expected = Link {
            provider: kind,
            folder: budget.id.clone(),
            name: budget.name.clone(),
        };
        let mirror = expected.mirror(&cache)?;
        let mut provider = Folder {
            kind,
            root: provider_root,
            downloads: Vec::new(),
            uploads: Vec::new(),
            fail_download: true,
            fail_upload: false,
        };
        assert!(link(&mut provider, &budget, &cache, &device)
            .unwrap_err()
            .to_string()
            .contains("Could not reach"));
        assert!(Link::read(&mirror).is_none());

        provider.fail_download = false;
        provider.fail_upload = true;
        let new_device = DeviceIdentity::generate("Recovery test");
        assert!(link(&mut provider, &budget, &cache, &new_device)
            .unwrap_err()
            .to_string()
            .contains("HTTP 503"));
        assert!(Link::read(&mirror).is_none());

        provider.fail_upload = false;
        let (linked, _) = link(&mut provider, &budget, &cache, &new_device)?;
        assert_eq!(Link::read(&linked), Some(expected));
        fs::remove_dir_all(temporary)?;
    }
    Ok(())
}
