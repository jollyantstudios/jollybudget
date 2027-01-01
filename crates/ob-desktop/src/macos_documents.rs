use std::{
    ffi::{CStr, OsStr, c_char},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    sync::Mutex,
};

static DOCUMENTS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

unsafe extern "C" {
    fn jolly_budget_register_document_receiver();
}

pub fn register() {
    // AppKit registration runs on the main thread before eframe starts its event loop.
    unsafe { jolly_budget_register_document_receiver() };
}

#[unsafe(no_mangle)]
extern "C" fn jolly_budget_open_document(path: *const c_char) {
    if path.is_null() {
        return;
    }
    // AppKit owns the filesystem representation until this call returns.
    let path = unsafe { CStr::from_ptr(path) };
    let path = PathBuf::from(OsStr::from_bytes(path.to_bytes()));
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ynab4"))
    {
        DOCUMENTS.lock().unwrap().push(path);
    }
}

pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *DOCUMENTS.lock().unwrap())
}
