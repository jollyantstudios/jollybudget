use std::{fs, io::Cursor, path::PathBuf};

use anyhow::{Context, Result, anyhow};
use sha2::{Digest, Sha256};

pub fn open() -> Result<()> {
    let executable = std::env::current_exe().context("Locate Jolly Budget")?;
    let directory = executable.parent().context("Locate the app directory")?;
    let archive = [
        directory.join("jolly-budget-help.zip"),
        directory.join("../Resources/jolly-budget-help.zip"),
        PathBuf::from("/usr/share/jolly-budget/jolly-budget-help.zip"),
        directory.join("../jolly-budget-help.zip"),
    ]
    .into_iter()
    .find(|path| path.is_file());
    let bytes = match (embedded_help(), archive) {
        (Some(bytes), _) => std::borrow::Cow::Borrowed(bytes),
        (None, Some(path)) => std::borrow::Cow::Owned(fs::read(path)?),
        (None, None) => anyhow::bail!("The bundled Jolly Budget user guide is missing."),
    };
    let help = eframe::storage_dir("jolly-budget")
        .context("Locate the Jolly Budget settings directory")?
        .join("help");
    fs::create_dir_all(&help)?;
    let digest: String = Sha256::digest(&*bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let edition = help.join(digest);
    if !edition.is_dir() {
        let staging = help.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&staging)?;
        let result = (|| -> Result<()> {
            zip::ZipArchive::new(Cursor::new(bytes))?.extract(&staging)?;
            if let Err(error) = fs::rename(&staging, &edition) {
                // Another app instance may have unpacked the same edition.
                if !edition.is_dir() {
                    return Err(error.into());
                }
            }
            Ok(())
        })();
        if staging.exists() {
            let _ = fs::remove_dir_all(staging);
        }
        result?;
    }
    let url = url::Url::from_file_path(edition.join("en/index.html"))
        .map_err(|_| anyhow!("Could not open the bundled user guide."))?;
    webbrowser::open(url.as_str()).context("Open the bundled user guide")
}

fn embedded_help() -> Option<&'static [u8]> {
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/jolly-budget-help.zip"));
    (!bytes.is_empty()).then_some(bytes)
}
