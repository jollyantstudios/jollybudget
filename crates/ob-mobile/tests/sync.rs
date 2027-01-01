//! Drives `ob_mobile_sync` with the JSON the app sends, against a cloud folder on disk
//! holding Test 52, and checks that the phone's queued transactions reach the cloud as a
//! diff from the phone's own device.

use serde_json::{json, Value};
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

fn call(request: Value) -> Value {
    let input = CString::new(request.to_string()).unwrap();
    let pointer = unsafe { ob_mobile::ob_mobile_sync(input.as_ptr()) };
    let out: Value = serde_json::from_slice(unsafe { CStr::from_ptr(pointer) }.to_bytes()).unwrap();
    unsafe { ob_mobile::ob_mobile_free(pointer) };
    out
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

fn list(root: &Path) -> Vec<Value> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<Value>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                let bytes = std::fs::read(&p).unwrap();
                out.push(json!({
                    "path": p.strip_prefix(root).unwrap().to_string_lossy(),
                    "rev": format!("{}-{}", bytes.len(), bytes.iter().map(|&b| b as u64).sum::<u64>()),
                    "size": bytes.len(),
                }));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

const PHONE: &str = "6e9a3f57-2b4c-4d8e-9f10-112233445566";

#[test]
fn queued_transactions_upload_as_the_phones_own_diff() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-budgets/Test 52 - Flags, categories, payees~3F76EF73.ynab4");
    if !source.is_dir() {
        return eprintln!("no test budgets; skipping");
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ob-mobile-sync");
    let _ = std::fs::remove_dir_all(&dir);
    let cloud = dir.join("cloud");
    copy_dir(&source, &cloud);
    let mirror = dir.join("mirror");
    std::fs::create_dir_all(&mirror).unwrap();
    let mirror_text = mirror.to_str().unwrap();

    for _ in 0..10 {
        let listing = list(&cloud);
        let plan = call(json!({"op": "planPull", "mirror": mirror_text, "listing": listing}));
        let downloads = plan["downloads"].as_array().expect("plan");
        if downloads.is_empty() {
            break;
        }
        for path in downloads {
            let path = path.as_str().unwrap();
            let rev = listing.iter().find(|e| e["path"] == path).unwrap()["rev"].clone();
            let tmp = dir.join("download.tmp");
            std::fs::copy(cloud.join(path), &tmp).unwrap();
            let stored = call(
                json!({"op": "store", "mirror": mirror_text, "path": path, "rev": rev, "source": tmp}),
            );
            assert_eq!(stored["ok"], true, "{stored}");
        }
    }
    let status = call(json!({"op": "status", "mirror": mirror_text, "device": PHONE}));
    assert_eq!(status["readOnly"], Value::Null, "{status}");

    let budget = call(json!({"op": "read", "mirror": mirror_text}));
    let accounts = budget["budget"]["accounts"].as_array().unwrap();
    let live = |name: &str| {
        accounts
            .iter()
            .find(|a| a["accountName"] == name && a["isTombstone"] != true)
            .unwrap_or_else(|| panic!("no account {name}"))["entityId"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let checking = live("Checking");
    let savings = live("Renamed Savings Account");

    let refused =
        call(json!({"op": "enterQueued", "mirror": mirror_text, "device": PHONE, "entries": [{}]}));
    assert!(
        refused["error"].is_string(),
        "editing needs a registration: {refused}"
    );
    let registered = call(
        json!({"op": "register", "mirror": mirror_text, "device": PHONE, "deviceName": "Alex's iPhone"}),
    );
    assert_eq!(registered["shortId"], "E");
    let claim = &registered["uploads"][0];
    assert_eq!(claim["mode"], "add");
    let path = claim["path"].as_str().unwrap();
    std::fs::copy(mirror.join(path), cloud.join(path)).unwrap();
    call(json!({"op": "uploaded", "mirror": mirror_text, "path": path, "rev": "r0"}));

    let sent = call(json!({
        "op": "enterQueued",
        "mirror": mirror_text,
        "device": PHONE,
        "deviceName": "Alex's iPhone",
        "entries": [
            {"id": "aaaaaaaaaaaaaaaaaaaaaaaa", "account": checking, "date": "2026-11-29", "amount": -12340,
             "payee": "Corner Shop", "memo": "milk", "cleared": false, "category": null,
             "targetAccount": null, "flag": "Blue", "checkNumber": "", "splits": []},
            {"id": "bbbbbbbbbbbbbbbbbbbbbbbb", "account": checking, "date": "2026-11-29", "amount": -50000,
             "payee": "", "memo": "", "cleared": true, "category": null,
             "targetAccount": savings, "flag": null, "checkNumber": "", "splits": []}
        ]
    }));
    let uploads = sent["uploads"]
        .as_array()
        .unwrap_or_else(|| panic!("{sent}"));
    assert_eq!(sent["knowledge"], "A-88,B-180,C-35,D-8,E-5");
    assert_eq!(uploads.len(), 2);
    assert_eq!(uploads[0]["mode"], "add");
    assert_eq!(uploads[1]["mode"], "update");
    assert_eq!(uploads[1]["rev"], "r0");

    for upload in uploads {
        let path = upload["path"].as_str().unwrap();
        let target = cloud.join(path);
        assert_eq!(target.exists(), upload["mode"] == "update");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::copy(mirror.join(path), &target).unwrap();
        let done =
            call(json!({"op": "uploaded", "mirror": mirror_text, "path": path, "rev": "r1"}));
        assert_eq!(done["ok"], true);
    }
    let after = ob_format::open(&cloud).unwrap();
    assert_eq!(after.knowledge.to_string(), "A-88,B-180,C-35,D-8,E-5");
    let device = after
        .devices
        .iter()
        .find(|d| d.short_device_id == "E")
        .unwrap();
    assert_eq!(device.device_guid, PHONE.to_uppercase());
    assert_eq!(device.friendly_name.as_deref(), Some("Alex's iPhone"));
    let shop = after
        .budget
        .live_transactions()
        .find(|t| t.memo.as_deref() == Some("milk"))
        .expect("queued purchase");
    assert_eq!(shop.amount, ob_model::Money::from_milli(-12340));
    assert_eq!(shop.flag.as_deref(), Some("Blue"));
    let transfer = after
        .budget
        .live_transactions()
        .filter(|t| t.amount.milli().abs() == 50000 && t.date.to_string() == "2026-11-29")
        .count();
    assert_eq!(transfer, 2, "both sides of the transfer");
    let pending = call(json!({"op": "planPush", "mirror": mirror_text}));
    assert_eq!(pending["uploads"], json!([]));
}
