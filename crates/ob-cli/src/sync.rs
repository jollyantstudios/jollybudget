use anyhow::{bail, Context, Result};
use clap::{Subcommand, ValueEnum};
use ob_app::identity::{config_dir, load_or_create};
use ob_cloud::{
    accounts::Accounts, dropbox, gdrive, yandex, Link, Provider, ProviderKind, RemoteBudget,
    SyncReport,
};
use std::{
    io::{self, IsTerminal, Write},
    net::{Ipv4Addr, SocketAddrV4},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Clone, Copy, ValueEnum)]
pub enum CloudProvider {
    Dropbox,
    GoogleDrive,
    YandexDisk,
}

impl From<CloudProvider> for ProviderKind {
    fn from(value: CloudProvider) -> Self {
        match value {
            CloudProvider::Dropbox => Self::Dropbox,
            CloudProvider::GoogleDrive => Self::GoogleDrive,
            CloudProvider::YandexDisk => Self::YandexDisk,
        }
    }
}

#[derive(Subcommand)]
pub enum CloudCommand {
    /// Connect an account using your browser.
    SignIn { provider: CloudProvider },
    /// Remove the saved account connection.
    SignOut { provider: CloudProvider },
    /// List remote budget IDs and names.
    List { provider: CloudProvider },
    /// Download or refresh a local mirror by remote ID or exact package name.
    Open {
        provider: CloudProvider,
        remote: String,
    },
    /// Upload a local package and print its new mirror path.
    Upload {
        provider: CloudProvider,
        budget: PathBuf,
    },
    /// Pull and push changes for a linked local mirror.
    Sync { budget: PathBuf },
}

fn prompt(message: &str) -> Result<String> {
    if io::stdin().is_terminal() {
        eprint!("{message} ");
        io::stderr().flush()?;
    }
    let mut value = String::new();
    io::stdin().read_line(&mut value)?;
    Ok(value.trim().to_owned())
}

fn dropbox_key() -> Result<String> {
    dropbox::app_key().context("Set OB_DROPBOX_APP_KEY to the Dropbox app key.")
}

fn drive_client(config: &Path) -> Result<gdrive::Client> {
    gdrive::Client::configured(config).context(gdrive::SETUP_HELP)
}

fn provider(kind: ProviderKind, accounts: &Accounts, config: &Path) -> Result<Box<dyn Provider>> {
    let token = accounts
        .refresh_token(kind)
        .with_context(|| format!("Run ob cloud sign-in {} first.", kind.id()))?;
    match kind {
        ProviderKind::YandexDisk => Ok(Box::new(yandex::Disk::new(token))),
        ProviderKind::Dropbox => Ok(Box::new(dropbox::Dropbox::new(&dropbox_key()?, token))),
        ProviderKind::GoogleDrive => Ok(Box::new(gdrive::GoogleDrive::new(
            drive_client(config)?,
            token,
        ))),
    }
}

fn sign_in(kind: ProviderKind, config: &Path) -> Result<String> {
    let cancel = AtomicBool::new(false);
    match kind {
        ProviderKind::YandexDisk => yandex::sign_in(&cancel),
        ProviderKind::GoogleDrive => gdrive::sign_in(&drive_client(config)?, &cancel),
        ProviderKind::Dropbox => dropbox::sign_in(&dropbox_key()?, &cancel),
    }
}

fn select_budget(budgets: Vec<RemoteBudget>, selector: &str) -> Result<RemoteBudget> {
    if let Some(budget) = budgets.iter().find(|budget| budget.id == selector) {
        return Ok(budget.clone());
    }
    let mut matches = budgets.into_iter().filter(|budget| budget.name == selector);
    let budget = matches
        .next()
        .context("Budget not found. Run ob cloud list to find its ID.")?;
    if matches.next().is_some() {
        bail!("More than one budget has this name. Use its ID from ob cloud list.");
    }
    Ok(budget)
}

fn report_sync(report: SyncReport) -> Result<()> {
    if let Some(reason) = report.read_only {
        bail!("Budget is read-only. {reason}");
    }
    eprintln!(
        "{} downloaded, {} uploaded, {} waiting for earlier changes.",
        report.downloaded, report.uploaded, report.waiting,
    );
    Ok(())
}

pub fn cloud(command: CloudCommand) -> Result<()> {
    let config = config_dir()?;
    let cache = config.join("cloud");
    let mut accounts = Accounts::load(&config)?;
    match command {
        CloudCommand::SignIn { provider } => {
            let kind = provider.into();
            accounts.set(kind, Some(sign_in(kind, &config)?))?;
        }
        CloudCommand::SignOut { provider } => accounts.set(provider.into(), None)?,
        CloudCommand::List { provider: kind } => {
            let mut remote = provider(kind.into(), &accounts, &config)?;
            let mut stdout = io::stdout().lock();
            for budget in remote.find_budgets()? {
                writeln!(stdout, "{}\t{}", budget.id, budget.name)?;
            }
        }
        CloudCommand::Open {
            provider: kind,
            remote,
        } => {
            let mut connection = provider(kind.into(), &accounts, &config)?;
            let budget = select_budget(connection.find_budgets()?, &remote)?;
            let (device, _, _) = load_or_create()?;
            let (path, report) = ob_cloud::link(connection.as_mut(), &budget, &cache, &device)?;
            report_sync(report)?;
            writeln!(io::stdout().lock(), "{}", path.display())?;
        }
        CloudCommand::Upload {
            provider: kind,
            budget,
        } => {
            let mut remote = provider(kind.into(), &accounts, &config)?;
            let (device, _, _) = load_or_create()?;
            let (path, _) = ob_cloud::upload_budget(remote.as_mut(), &budget, &cache, &device)?;
            writeln!(io::stdout().lock(), "{}", path.display())?;
        }
        CloudCommand::Sync { budget } => {
            let link =
                Link::read(&budget).context("Open or upload this budget with ob cloud first.")?;
            let mut remote = provider(link.provider, &accounts, &config)?;
            let (device, _, _) = load_or_create()?;
            report_sync(ob_cloud::sync(
                remote.as_mut(),
                &link.folder,
                &budget,
                &device,
            )?)?;
        }
    }
    Ok(())
}

pub fn wifi(budget: PathBuf, ip: Ipv4Addr) -> Result<()> {
    if !ip.is_private() && !ip.is_link_local() {
        bail!("Enter the phone's local IPv4 address.");
    }
    let passcode = prompt("Enter the eight-character passcode shown on the phone.")?;
    if passcode.len() != 8 || !passcode.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        bail!("Enter the eight-character passcode shown on the phone.");
    }
    let (device, _, _) = load_or_create()?;
    ob_mobile::send_to_phone(SocketAddrV4::new(ip, 5250), &passcode, budget, device)?;
    eprintln!("Wi-Fi sync complete.");
    Ok(())
}
