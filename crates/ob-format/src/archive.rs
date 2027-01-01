//! ZIP interchange for YNAB 4 budget packages.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde_json::Value;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;

/// Extract the supported files from one budget ZIP into an empty private directory.
pub fn extract_budget_zip(source: &Path, staging: &Path) -> Result<PathBuf> {
    let file = File::open(source)?;
    if file.metadata()?.len() > MAX_BYTES {
        bail!("Budget archive is larger than 64 MB.");
    }
    let mut archive = ZipArchive::new(file).context("Expected a ZIP of one .ynab4 folder")?;
    if archive.len() > MAX_ENTRIES {
        bail!("Budget archive contains too many files.");
    }
    let mut remaining = MAX_BYTES;
    let mut metadata = None;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let path = entry
            .enclosed_name()
            .context("Unsafe path in budget archive")?;
        if entry.is_dir() || path.components().any(|part| part.as_os_str() == "__MACOSX") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|part| part.to_str())
            .unwrap_or("");
        let is_metadata = name == "Budget.ymeta";
        let supported = is_metadata
            || name == "Budget.yfull"
            || matches!(
                path.extension().and_then(|part| part.to_str()),
                Some("ydiff" | "ydevice" | "ybsettings")
            );
        if !supported {
            continue;
        }
        if entry.is_symlink() || entry.size() > remaining {
            bail!("Unsupported member or expanded size in budget archive.");
        }
        let output = staging.join(&path);
        fs::create_dir_all(output.parent().context("Missing member directory")?)?;
        let mut target = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)?;
        let size = io::copy(&mut (&mut entry).take(remaining + 1), &mut target)?;
        if size != entry.size() || size > remaining {
            bail!("Invalid member size in budget archive.");
        }
        remaining -= size;
        if is_metadata && metadata.replace(output).is_some() {
            bail!("Select an archive containing only one budget.");
        }
    }
    let metadata = metadata.context("Budget.ymeta was missing from the ZIP")?;
    let meta: Value = serde_json::from_reader(File::open(&metadata)?)?;
    let data_folder = meta["relativeDataFolderName"]
        .as_str()
        .context("Missing budget data folder")?;
    let mut components = Path::new(data_folder).components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        bail!("Invalid budget data folder.");
    }
    Ok(metadata
        .parent()
        .context("Missing budget directory")?
        .to_owned())
}

/// Write the active budget data to a new ZIP suitable for desktop and mobile import.
pub fn write_budget_zip(source: &Path, destination: &Path) -> Result<()> {
    let loaded = crate::open(source)?;
    if loaded.report.snapshot.is_none() && loaded.report.diffs_applied.is_empty() {
        bail!("The budget has no readable snapshot or changes.");
    }
    let root = loaded.path.canonicalize()?;
    let package = root
        .file_name()
        .and_then(|name| name.to_str())
        .context("Invalid budget folder name")?;
    let parent = destination.parent().context("Missing export folder")?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    if parent.canonicalize()?.starts_with(&root) {
        bail!("Choose a destination outside the budget package.");
    }

    let data_name = Path::new(&loaded.meta.relative_data_folder_name);
    let mut components = data_name.components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        bail!("Invalid active data folder name.");
    }
    let data = root.join(data_name);
    let metadata = root.join("Budget.ymeta");
    if !fs::symlink_metadata(&data)?.is_dir() || !fs::symlink_metadata(&metadata)?.is_file() {
        bail!("The budget metadata and active data folder must be part of the package.");
    }
    let mut files = vec![metadata];
    for directory in fs::read_dir(data)? {
        let directory = directory?;
        if !directory.file_type()?.is_dir() {
            continue;
        }
        for entry in fs::read_dir(directory.path())? {
            let entry = entry?;
            let path = entry.path();
            let recognized = if directory.file_name() == "devices" {
                path.extension().is_some_and(|ext| ext == "ydevice")
            } else {
                // budgetSettings.ybsettings keeps each device's YNAB 4 window state (column
                // widths, last month shown); YNAB 4 writes it beside the snapshot.
                entry.file_name() == "Budget.yfull"
                    || path
                        .extension()
                        .is_some_and(|ext| ext == "ydiff" || ext == "ybsettings")
            };
            if recognized && entry.file_type()?.is_file() {
                files.push(path);
            }
        }
    }

    if files.len() > MAX_ENTRIES {
        bail!("The package contains too many files for mobile import.");
    }
    let output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(destination)
        .context("Could not create the ZIP. Choose an unused file name.")?;
    let result = (|| -> Result<()> {
        let mut zip = ZipWriter::new(output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut remaining = MAX_BYTES;
        for path in files {
            let relative = path
                .strip_prefix(&root)?
                .to_str()
                .context("Invalid budget file name")?
                .replace(std::path::MAIN_SEPARATOR, "/");
            zip.start_file(format!("{package}/{relative}"), options)?;
            let size = io::copy(&mut File::open(path)?.take(remaining + 1), &mut zip)?;
            remaining = remaining
                .checked_sub(size)
                .context("The budget exceeds the 64 MiB mobile import limit.")?;
        }
        let output = zip.finish()?;
        if output.metadata()?.len() > MAX_BYTES {
            bail!("The ZIP exceeds the 64 MiB mobile import limit.");
        }
        output.sync_all()?;
        let current = crate::open(&root)?;
        if current.knowledge != loaded.knowledge
            || current.meta.relative_data_folder_name != loaded.meta.relative_data_folder_name
        {
            bail!("The budget changed during export. Try exporting again.");
        }
        Ok(())
    })();
    if result.is_err() {
        fs::remove_file(destination).context("Could not remove the incomplete budget ZIP")?;
    }
    result
}
