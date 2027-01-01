//! iCloud Drive on a Mac. The system keeps iCloud Drive in sync as ordinary folders, so a
//! budget there is opened in place, like one in a Dropbox folder kept by the Dropbox app.

use std::path::PathBuf;

/// The iCloud container of Jolly Budget's iPhone app, which iCloud Drive shows as "Jolly Budget".
pub const CONTAINER: &str = "iCloud~com~jollyant~jollybudget";

/// The shared Jolly Budget container used by iPhone and iPad.
pub fn budget_directory() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let app = PathBuf::from(std::env::var_os("HOME")?)
        .join("Library/Mobile Documents")
        .join(CONTAINER)
        .join("Documents");
    if !app.is_dir() {
        return None;
    }
    let folder = app.join("jolly-budget");
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// True for a budget inside iCloud Drive, which other devices may change.
pub fn contains(path: &std::path::Path) -> bool {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return false;
    };
    let root = home.join("Library").join("Mobile Documents");
    match (path.canonicalize(), root.canonicalize()) {
        (Ok(path), Ok(root)) => path.starts_with(root),
        _ => false,
    }
}
