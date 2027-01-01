use std::fs::{self, File};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// The master categories and categories a budget made in YNAB 4 starts with (Hidden Categories,
/// Giving, Monthly Bills, Everyday Expenses, Rainy Day Funds, Savings Goals, Debt), exactly as
/// YNAB 4 wrote them as device A, versions A-1 to A-36. A blank budget without them opens in
/// YNAB 4 (Test 53) but with no categories at all.
const NEW_BUDGET_CATEGORIES: &str = include_str!("new_budget_categories.json");

/// Create a package with an initial snapshot for this device, holding what YNAB 4 puts in a
/// new budget: its default categories, and metadata with no currency ISO symbol (YNAB 4 takes
/// the currency from the locale and writes null there).
pub fn create_budget_with_locale(
    destination: &Path,
    device: &ob_format::DeviceIdentity,
    locale: &str,
) -> Result<()> {
    let currency = (locale != "en_US")
        .then(|| crate::format::currency_for_locale(locale))
        .flatten();
    create_budget_with_formats(destination, device, locale, locale, currency)
}

/// Starter category templates available when creating a budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StarterTemplate {
    #[default]
    Personal,
    Business,
}

impl StarterTemplate {
    /// Load the groups in display order, including the internal hidden group.
    pub fn categories(self) -> serde_json::Result<Vec<ob_model::MasterCategory>> {
        use serde_json::json;

        let mut personal: Vec<ob_model::MasterCategory> =
            serde_json::from_str(NEW_BUDGET_CATEGORIES)?;
        if self == Self::Personal {
            return Ok(personal);
        }
        personal.retain(|group| group.header.entity_id == ob_model::ids::HIDDEN_MASTER);

        // Use IDs outside the personal template's range. Version counters are
        // independent of entity IDs and fit under the initial A-36 knowledge.
        let mut counter = 2;
        let mut identity = || {
            let id = format!("A{}", 37 + counter);
            let version = format!("A-{counter}");
            counter += 1;
            (id, version)
        };
        // Leave room for an editor to insert groups ahead of the first one.
        const SORT_STEP: usize = 1 << 28;
        for (order, (name, labels)) in BUSINESS_GROUPS.iter().enumerate() {
            let (id, version) = identity();
            let children: Vec<_> = labels
                .iter()
                .enumerate()
                .map(|(order, label)| {
                    let (child_id, child_version) = identity();
                    json!({
                        "entityId": child_id, "entityVersion": child_version,
                        "entityType": "category", "name": label, "type": "OUTFLOW",
                        "masterCategoryId": id, "sortableIndex": order * SORT_STEP,
                    })
                })
                .collect();
            personal.push(serde_json::from_value(json!({
                "entityId": id, "entityVersion": version, "entityType": "masterCategory",
                "name": name, "type": "OUTFLOW", "deleteable": true, "expanded": true,
                "sortableIndex": (order + 1) * SORT_STEP, "subCategories": children,
            }))?);
        }
        Ok(personal)
    }
}

const BUSINESS_GROUPS: &[(&str, &[&str])] = &[
    (
        "Marketing",
        &["Printing", "Online", "Referral Fees", "Commissions"],
    ),
    ("Services", &["Accounting", "Legal", "Contractors", "Other"]),
    ("Office", &["Rent", "Telephone/Fax", "Internet"]),
    ("General", &["Meals & Entertainment", "Office Supplies"]),
    (
        "Travel",
        &["Automobile", "Hotels/Lodging", "Airfare", "Other"],
    ),
    (
        "Taxes & Licenses",
        &["Unemployment", "Payroll", "Quarterlies"],
    ),
];

/// Creates a budget with the default personal categories and chosen formats.
pub fn create_budget_with_formats(
    destination: &Path,
    device: &ob_format::DeviceIdentity,
    number_locale: &str,
    date_locale: &str,
    currency: Option<&str>,
) -> Result<()> {
    create_budget_with_categories(
        destination,
        device,
        number_locale,
        date_locale,
        currency,
        &StarterTemplate::Personal.categories()?,
    )
}

/// Creates a budget with the selected starter categories and chosen formats.
pub fn create_budget_with_categories(
    destination: &Path,
    device: &ob_format::DeviceIdentity,
    number_locale: &str,
    date_locale: &str,
    currency: Option<&str>,
    categories: &[ob_model::MasterCategory],
) -> Result<()> {
    use serde_json::json;

    fs::create_dir(destination)
        .with_context(|| format!("Could not create a new budget at {}", destination.display()))?;
    let result = (|| {
        let data_name = format!(
            "data1~{}",
            &ob_format::DeviceIdentity::generate("").guid[..8]
        );
        let data = destination.join(&data_name);
        let snapshots = data.join(&device.guid);
        fs::create_dir_all(&snapshots)?;
        fs::create_dir(data.join("devices"))?;
        let write = |path: PathBuf, value: serde_json::Value| -> Result<()> {
            serde_json::to_writer_pretty(File::create(path)?, &value)?;
            Ok(())
        };
        write(
            snapshots.join("Budget.yfull"),
            json!({
                "fileMetaData": {"entityType": "fileMetaData", "currentKnowledge": "A-36", "budgetDataVersion": "4.2"},
                "budgetMetaData": {
                    "entityType": "budgetMetaData", "entityId": "A2", "entityVersion": "A-0",
                    "currencyISOSymbol": currency,
                    "currencyLocale": number_locale, "dateLocale": date_locale,
                    "budgetType": "Personal", "strictBudget": "TRUE"
                },
                "accounts": [], "payees": [],
                "masterCategories": categories,
                "monthlyBudgets": [],
                "transactions": [], "scheduledTransactions": [], "accountMappings": []
            }),
        )?;
        write(
            data.join("devices/A.ydevice"),
            json!({
                "deviceGUID": device.guid, "shortDeviceId": "A", "friendlyName": device.friendly_name,
                "formatVersion": "1.2", "knowledge": "A-36", "knowledgeInFullBudgetFile": "A-36",
                "lastDataVersionFullyKnown": "4.2", "hasFullKnowledge": true
            }),
        )?;
        write(
            destination.join("Budget.ymeta"),
            json!({
                "formatVersion": "2", "relativeDataFolderName": data_name
            }),
        )?;
        let opened = ob_format::open(destination)?;
        anyhow::ensure!(
            opened.report.snapshot.is_some(),
            "The new budget snapshot could not be opened."
        );
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

/// Restore one ZIP into a new package in the selected directory.
pub fn restore_budget_zip(source: &Path, directory: &Path) -> Result<PathBuf> {
    let directory = directory.canonicalize()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let stage = directory.join(format!(
        ".jolly-budget-restore-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir(&stage)?;
    let result = (|| {
        let package = ob_format::extract_budget_zip(source, &stage)?;
        if package.parent() != Some(stage.as_path())
            || !package
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ynab4"))
        {
            bail!("Choose a ZIP containing one top-level .ynab4 budget package.");
        }
        let loaded = ob_format::open(&package)?;
        if (loaded.report.snapshot.is_none() && loaded.report.diffs_applied.is_empty())
            || !loaded.report.conflicts.is_empty()
            || !loaded.report.orphans.is_empty()
        {
            bail!("The ZIP does not contain a complete, conflict-free budget.");
        }
        let destination = directory.join(package.file_name().context("Missing package name")?);
        fs::create_dir(&destination).with_context(|| {
            format!(
                "Could not reserve {}. Choose a folder without an existing copy.",
                destination.display()
            )
        })?;
        if let Err(error) = install_restored_package(&package, &destination) {
            let _ = fs::remove_dir_all(&destination);
            return Err(error.into());
        }
        Ok(destination)
    })();
    let _ = fs::remove_dir_all(stage);
    result
}

#[cfg(not(windows))]
fn install_restored_package(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

// Windows cannot replace an existing directory with rename. Keep the destination
// reserved and move the metadata last, when the data it points to is in place.
#[cfg(windows)]
fn install_restored_package(source: &Path, destination: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if name != "Budget.ymeta" {
            fs::rename(entry.path(), destination.join(name))?;
        }
    }
    fs::rename(
        source.join("Budget.ymeta"),
        destination.join("Budget.ymeta"),
    )
}

/// The system's regional locale in the form used by budget package metadata.
pub fn system_regional_locale() -> String {
    let Some(locale) = sys_locale::get_locale() else {
        return "en_US".into();
    };
    regional_locale(&locale)
}

fn regional_locale(locale: &str) -> String {
    let mut parts = locale
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .split(['-', '_']);
    let language = parts.next().unwrap_or_default().to_ascii_lowercase();
    if !(2..=3).contains(&language.len())
        || !language.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return "en_US".into();
    }
    parts
        .find(|part| {
            (part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_alphabetic()))
                || (part.len() == 3 && part.bytes().all(|byte| byte.is_ascii_digit()))
        })
        .map_or_else(
            || language.clone(),
            |region| format!("{language}_{}", region.to_ascii_uppercase()),
        )
}

#[cfg(test)]
mod tests {
    use super::regional_locale;

    #[test]
    fn device_locale_keeps_the_region_and_strips_posix_suffixes() {
        assert_eq!(regional_locale("es-MX"), "es_MX");
        assert_eq!(regional_locale("zh-Hant-TW"), "zh_TW");
        assert_eq!(regional_locale("pt_BR.UTF-8"), "pt_BR");
        assert_eq!(regional_locale("C.UTF-8"), "en_US");
    }
}
