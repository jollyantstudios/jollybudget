//! Saved sign-ins: one refresh token per provider, in a file only this user can read.

use crate::ProviderKind;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Accounts {
    #[serde(default)]
    refresh_tokens: BTreeMap<ProviderKind, String>,
    #[serde(default)]
    google_drive_file_scope: bool,
    #[serde(skip)]
    path: PathBuf,
}

impl Accounts {
    /// `cloud-accounts.json` in the app's configuration folder.
    pub fn load(config_dir: &Path) -> Result<Self> {
        let path = config_dir.join("cloud-accounts.json");
        let mut accounts: Accounts = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("reading {}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Accounts::default(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        accounts.path = path;
        Ok(accounts)
    }

    pub fn refresh_token(&self, provider: ProviderKind) -> Option<&str> {
        if provider == ProviderKind::GoogleDrive && !self.google_drive_file_scope {
            return None;
        }
        self.refresh_tokens.get(&provider).map(String::as_str)
    }

    pub fn set(&mut self, provider: ProviderKind, refresh_token: Option<String>) -> Result<()> {
        if provider == ProviderKind::GoogleDrive {
            self.google_drive_file_scope = refresh_token.is_some();
        }
        match refresh_token {
            Some(token) => self.refresh_tokens.insert(provider, token),
            None => self.refresh_tokens.remove(&provider),
        };
        self.save()
    }

    fn save(&self) -> Result<()> {
        let dir = self.path.parent().context("No folder for saved sign-ins")?;
        fs::create_dir_all(dir)?;
        let tmp = self.path.with_extension("json.partial");
        let bytes = serde_json::to_vec_pretty(self)?;
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        #[cfg(not(unix))]
        fs::write(&tmp, &bytes)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_drive_token_requires_new_consent() {
        let accounts: Accounts = serde_json::from_str(
            r#"{"refresh_tokens":{"google-drive":"legacy","yandex-disk":"yandex"}}"#,
        )
        .unwrap();
        assert_eq!(accounts.refresh_token(ProviderKind::GoogleDrive), None);
        assert_eq!(
            accounts.refresh_token(ProviderKind::YandexDisk),
            Some("yandex")
        );
    }

    #[test]
    fn tokens_persist_and_can_be_forgotten() {
        let dir = std::env::temp_dir().join(format!("ob-cloud-accounts-{}", uuid::Uuid::new_v4()));
        let mut accounts = Accounts::load(&dir).unwrap();
        accounts
            .set(ProviderKind::GoogleDrive, Some("r1".into()))
            .unwrap();
        let again = Accounts::load(&dir).unwrap();
        assert_eq!(again.refresh_token(ProviderKind::GoogleDrive), Some("r1"));
        assert_eq!(again.refresh_token(ProviderKind::Dropbox), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("cloud-accounts.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        accounts.set(ProviderKind::GoogleDrive, None).unwrap();
        assert_eq!(
            Accounts::load(&dir)
                .unwrap()
                .refresh_token(ProviderKind::GoogleDrive),
            None
        );
        fs::remove_dir_all(dir).ok();
    }
}
