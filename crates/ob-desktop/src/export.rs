use std::fs;
#[cfg(test)]
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
pub use ob_format::write_budget_zip as budget_zip;

pub use ob_app::package::restore_budget_zip;

#[cfg(test)]
pub fn create_budget(destination: &Path, device: &ob_format::DeviceIdentity) -> Result<()> {
    ob_app::package::create_budget_with_locale(destination, device, "en_US")
}

#[derive(Debug)]
pub struct DropboxPackageExists(PathBuf);

impl std::fmt::Display for DropboxPackageExists {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "A budget folder already exists at {}", self.0.display())
    }
}

impl std::error::Error for DropboxPackageExists {}

/// Copy the active package to another directory, such as one the Dropbox app keeps in sync, or
/// one on this computer when leaving a cloud. The link to a cloud copy is not part of it.
pub fn copy_for_cloud_sync(source: &Path, directory: &Path, new_name: bool) -> Result<PathBuf> {
    let loaded = ob_format::open(source)?;
    let root = loaded.path.canonicalize()?;
    let directory = directory.canonicalize()?;
    if directory.starts_with(&root) {
        bail!("Choose a folder outside the current budget package.");
    }
    if !loaded.report.conflicts.is_empty() || !loaded.report.orphans.is_empty() {
        bail!("Resolve the budget's package conflicts before copying it.");
    }
    let name = root.file_name().context("Missing budget package name")?;
    let destination = directory.join(name);
    if !new_name {
        match destination.symlink_metadata() {
            Ok(_) => return Err(DropboxPackageExists(destination).into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("Cannot check the budget folder."),
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let stage = directory.join(format!(".jolly-budget-setup-{}-{stamp}", std::process::id()));
    fs::create_dir(&stage)?;
    let result = (|| {
        let archive = stage.join("package.zip");
        budget_zip(&root, &archive)?;
        let package = ob_format::extract_budget_zip(&archive, &stage)?;
        let copy = ob_format::open(&package)?;
        let current = ob_format::open(&root)?;
        if copy.knowledge != current.knowledge
            || copy.raw != current.raw
            || copy.meta.relative_data_folder_name != current.meta.relative_data_folder_name
        {
            bail!("The budget changed during setup. Try again after saves complete.");
        }
        // Reserve the name without replacing an existing Dropbox package.
        let destination = if new_name {
            let stem = root
                .file_stem()
                .and_then(|name| name.to_str())
                .context("Invalid budget package name")?;
            let (title, id) = stem.rsplit_once('~').unwrap_or((stem, ""));
            let suffix = if id.is_empty() {
                String::new()
            } else {
                format!("~{id}")
            };
            let mut reserved = None;
            for number in 2..=1000 {
                let candidate = directory.join(format!("{title} ({number}){suffix}.ynab4"));
                match fs::create_dir(&candidate) {
                    Ok(()) => {
                        reserved = Some(candidate);
                        break;
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => {
                        return Err(error).context("Cannot reserve a new budget folder.")
                    }
                }
            }
            reserved.context("No unused budget folder name is available.")?
        } else {
            match fs::create_dir(&destination) {
                Ok(()) => destination,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(DropboxPackageExists(destination).into());
                }
                Err(error) => {
                    return Err(error).context("Cannot reserve the budget folder.")
                }
            }
        };
        if let Err(error) = fs::rename(&package, &destination) {
            let _ = fs::remove_dir(&destination);
            return Err(error.into());
        }
        Ok(destination)
    })();
    let _ = fs::remove_dir_all(stage);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_an_editable_budget_without_replacing_it() -> Result<()> {
        let device = ob_format::DeviceIdentity::generate("Test desktop");
        let path = std::env::temp_dir().join(format!("ob-new-budget-{}.ynab4", device.guid));
        create_budget(&path, &device)?;
        let result = (|| {
            assert!(create_budget(&path, &device).is_err());
            let mut editor = ob_format::Editor::open(&path, device)?;
            assert!(editor.budget()?.accounts.is_empty());
            editor.add_master_category("Household")?;
            assert!(editor.save()?.is_some());
            let budget = ob_format::open(&path)?;
            // YNAB 4's seven defaults (29 categories) and the new one, written as A-37.
            assert_eq!(budget.budget.master_categories.len(), 8);
            let live = budget.budget.live_categories();
            assert_eq!(live.iter().map(|(_, subs)| subs.len()).sum::<usize>(), 29);
            assert_eq!(live[0].0.name, "Household", "first, as YNAB 4's + puts it");
            assert_eq!(budget.knowledge.to_string(), "A-37");
            assert!(budget
                .budget
                .budget_meta_data
                .unwrap()
                .currency_iso_symbol
                .is_none());
            Ok(())
        })();
        fs::remove_dir_all(&path)?;
        result
    }

    #[test]
    fn setup_formats_and_starter_categories_round_trip() -> Result<()> {
        let device = ob_format::DeviceIdentity::generate("Test budget setup");
        let path = std::env::temp_dir().join(format!("ob-setup-{}.ynab4", device.guid));
        ob_app::package::create_budget_with_formats(&path, &device, "de_DE", "en_GB", Some("CAD"))?;
        let loaded = ob_format::open(&path);
        fs::remove_dir_all(&path)?;
        let budget = loaded?.budget;
        let metadata = budget.budget_meta_data.unwrap();
        assert_eq!(metadata.currency_locale.as_deref(), Some("de_DE"));
        assert_eq!(metadata.date_locale.as_deref(), Some("en_GB"));
        assert_eq!(metadata.currency_iso_symbol.as_deref(), Some("CAD"));
        assert_eq!(budget.master_categories, ob_app::package::StarterTemplate::Personal.categories()?);
        Ok(())
    }

    #[test]
    fn exports_the_active_budget_and_preserves_existing_destination() -> Result<()> {
        let base = std::env::temp_dir().join(format!("ob-desktop-export-{}", std::process::id()));
        fs::create_dir(&base)?;
        let result = (|| {
            let source = base.join("Demo.ynab4");
            let device = source.join("data/device");
            fs::create_dir_all(&device)?;
            fs::write(
                source.join("Budget.ymeta"),
                r#"{"relativeDataFolderName":"data"}"#,
            )?;
            fs::write(
                device.join("Budget.yfull"),
                r#"{"fileMetaData":{"currentKnowledge":"A-1","budgetDataVersion":"4.2"}}"#,
            )?;
            fs::write(source.join("Backup_old.y4backup"), b"old data")?;
            let destination = base.join("Demo.zip");
            budget_zip(&source, &destination)?;
            let original_zip = fs::read(&destination)?;
            assert!(budget_zip(&source, &destination).is_err());
            assert_eq!(fs::read(&destination)?, original_zip);
            let mut zip = zip::ZipArchive::new(File::open(&destination)?)?;
            assert_eq!(zip.len(), 2);
            let restored = base.join("restored");
            zip.extract(&restored)?;
            let original = ob_format::open(&source)?;
            let restore_folder = base.join("restore");
            fs::create_dir(&restore_folder)?;
            let restored_package = restore_budget_zip(&destination, &restore_folder)?;
            assert_eq!(ob_format::open(&restored_package)?.raw, original.raw);
            assert!(restore_budget_zip(&destination, &restore_folder).is_err());
            assert_eq!(
                ob_format::open(&restored_package)?.knowledge,
                original.knowledge
            );
            let copy = ob_format::open(restored.join("Demo.ynab4"))?;
            assert_eq!(copy.knowledge, original.knowledge);
            assert_eq!(copy.raw, original.raw);
            let dropbox = base.join("Dropbox");
            fs::create_dir(&dropbox)?;
            let cloud = copy_for_cloud_sync(&source, &dropbox, false)?;
            assert_eq!(ob_format::open(&cloud)?.raw, original.raw);
            // A copy taken out of a cloud must not carry the link that would sync it again.
            fs::write(source.join(ob_cloud::LINK_FILE), b"{}")?;
            let local = base.join("Local");
            fs::create_dir(&local)?;
            let unlinked = copy_for_cloud_sync(&source, &local, false)?;
            assert!(!unlinked.join(ob_cloud::LINK_FILE).exists());
            assert!(source.join(ob_cloud::LINK_FILE).is_file());
            assert!(source.join("Backup_old.y4backup").is_file());
            let collision = copy_for_cloud_sync(&source, &dropbox, false).unwrap_err();
            assert!(collision.is::<DropboxPackageExists>());
            fs::create_dir(dropbox.join("Demo (2).ynab4"))?;
            let alternate = copy_for_cloud_sync(&source, &dropbox, true)?;
            assert_eq!(alternate.file_name().unwrap(), "Demo (3).ynab4");
            assert_eq!(ob_format::open(alternate)?.raw, original.raw);
            assert_eq!(ob_format::open(&cloud)?.knowledge, original.knowledge);
            fs::remove_dir_all(&cloud)?;
            assert_eq!(copy_for_cloud_sync(&source, &dropbox, false)?, cloud);
            Ok(())
        })();
        fs::remove_dir_all(base)?;
        result
    }
}
