//! Background sync for linked desktop budgets using Dropbox, Google Drive, or Yandex Disk.
//!
//! Signing in, listing budgets, linking one and every sync run on a worker thread, one job at
//! a time; the UI thread only shows dialogs and applies results. A linked budget is a mirror
//! folder that the app opens like any other budget; the app's edits land there as this
//! computer's diffs, and [`ob_cloud::sync`] uploads them and pulls other devices' changes.

use crate::locale::{message, tr};
use eframe::egui;
use ob_cloud::accounts::Accounts;
use ob_cloud::{dropbox, gdrive, yandex, Link, Provider, ProviderKind, RemoteBudget, SyncReport};
use ob_format::DeviceIdentity;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often an open linked budget syncs on its own.
const SYNC_EVERY: Duration = Duration::from_secs(60);
/// How soon after an edit it syncs.
const SYNC_AFTER_EDIT: Duration = Duration::from_secs(3);

pub enum Dialog {
    /// Waiting for the browser or the network.
    Working {
        message: String,
        cancel: Option<Arc<AtomicBool>>,
    },
    Pick {
        provider: ProviderKind,
        budgets: Vec<RemoteBudget>,
    },
    Empty(ProviderKind),
    Message {
        title: String,
        text: String,
    },
    Failure {
        provider: ProviderKind,
        retry: Retry,
        problem: Problem,
        detail: String,
    },
    /// Moving a cloud copy to the other service: says what happens before it starts.
    ConfirmMove {
        from: ProviderKind,
        to: ProviderKind,
        package: PathBuf,
        device: DeviceIdentity,
    },
    /// Keeping the budget on this computer only: says what happens to the cloud copy first.
    ConfirmLocal {
        cloud: String,
        /// Whether other devices' latest changes may be missing here.
        behind: bool,
    },
}

/// The operation a retry should resume after the user addresses the error.
#[derive(Clone)]
pub enum Retry {
    SignIn,
    Open,
    Link(RemoteBudget, DeviceIdentity),
    Upload(PathBuf, DeviceIdentity),
}

impl Retry {
    fn heading(&self) -> &'static str {
        match self {
            Self::SignIn => "Cloud sync",
            Self::Open => "Could not open cloud budgets",
            Self::Link(..) => "Could not download the budget",
            Self::Upload(..) => "Could not upload the budget",
        }
    }
}

enum Done {
    SignedIn(ProviderKind, String),
    Budgets(ProviderKind, Vec<RemoteBudget>),
    Linked(PathBuf),
    Uploaded(ProviderKind, PathBuf),
    Synced(PathBuf, ProviderKind, anyhow::Result<SyncReport>),
    Failed(ProviderKind, Retry, anyhow::Error),
}

fn safe_detail(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            if word.contains("://") {
                "[URL omitted]"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Authorization,
    Permission,
    Duplicate,
    Missing,
    Storage,
    Busy,
    Offline,
    Conflict,
    Callback,
    LocalStorage,
    Interrupted,
    Other,
}

impl Problem {
    fn classify(error: &anyhow::Error) -> Self {
        if error.is::<ob_cloud::SignInRequired>() {
            return Self::Authorization;
        }
        if error.is::<ob_cloud::BudgetExists>() {
            return Self::Duplicate;
        }
        if error.is::<ob_cloud::WriteConflict>() {
            return Self::Conflict;
        }
        if let Some(io) = error.downcast_ref::<std::io::Error>() {
            use std::io::ErrorKind::*;
            match io.kind() {
                AddrInUse => return Self::Callback,
                StorageFull | PermissionDenied => return Self::LocalStorage,
                TimedOut | NotConnected | ConnectionReset | ConnectionRefused => {
                    return Self::Offline;
                }
                _ => {}
            }
        }
        let description = format!("{error:#}").to_lowercase();
        let status = error
            .downcast_ref::<yandex::HttpFailure>()
            .map(|error| error.0)
            .or_else(|| {
                description
                    .split_once("http ")
                    .and_then(|(_, tail)| tail.get(..3)?.parse().ok())
            });
        if description.contains("storagequotaexceeded")
            || description.contains("insufficient_space")
        {
            return Self::Storage;
        }
        if description.contains("ratelimitexceeded") {
            return Self::Busy;
        }
        match status {
            Some(401) => Self::Authorization,
            Some(403) => Self::Permission,
            Some(404) => Self::Missing,
            Some(408 | 429 | 500..=506 | 508..=599) => Self::Busy,
            Some(409 | 412) => Self::Conflict,
            Some(507) => Self::Storage,
            _ if description.contains("invalid redirect")
                || description.contains("redirect_uri")
                || description.contains("sign-in timed out") =>
            {
                Self::Callback
            }
            _ if description.contains("refused the sign-in")
                || description.contains("sign-in was not completed") =>
            {
                Self::Authorization
            }
            _ if description.contains("could not reach")
                || description.contains("network is unreachable") =>
            {
                Self::Offline
            }
            _ if description.contains("missing") || description.contains("not found") => {
                Self::Missing
            }
            _ => Self::Other,
        }
    }

    fn guidance(self) -> &'static str {
        match self {
            Self::Authorization => {
                "The provider did not authorize this connection. Sign in again and approve access in your browser."
            }
            Self::Permission => {
                "The provider refused access. Check that you have permission to read and write the budget, or sign in with the account that owns it."
            }
            Self::Duplicate => {
                "A budget with this name is already in the cloud. Open the existing copy, or give the local budget another name before uploading."
            }
            Self::Missing => {
                "A required file could not be found. Check that the complete .ynab4 package is available in the cloud and hasn’t been moved or deleted."
            }
            Self::Storage => {
                "The provider has run out of storage. Free space in your cloud account, then try again."
            }
            Self::Busy => {
                "The provider is temporarily unavailable or limiting requests. Wait a moment, then try again."
            }
            Self::Offline => {
                "Jolly Budget couldn’t reach the provider. Check your internet connection, then try again."
            }
            Self::Conflict => {
                "The cloud budget changed while Jolly Budget was working. Let other devices finish syncing, then try again."
            }
            Self::Callback => {
                "The browser didn’t return to Jolly Budget. Close any other sign-in windows and try again. If the provider reports a redirect error, share the details with support."
            }
            Self::LocalStorage => {
                "Jolly Budget couldn’t write to this computer. Check available disk space and that you can write to the budget or app settings folder."
            }
            Self::Interrupted => {
                "The cloud operation stopped unexpectedly. Try again. If it stops again, share the details with support."
            }
            Self::Other => {
                "Check that you can open the budget in your cloud account, then try again. If the problem continues, share the details with support."
            }
        }
    }
}

/// What the app should do after [`CloudState::poll`].
pub enum Event {
    Open(PathBuf),
    Uploaded(PathBuf),
    /// The open mirror received other devices' changes.
    Changed(PathBuf),
    /// Copy the open budget out of the cloud and use the copy.
    KeepLocal,
    Info(String),
    Error(String),
}

pub struct CloudState {
    pub dialog: Option<Dialog>,
    job: Option<Receiver<Done>>,
    accounts: Option<Accounts>,
    config_dir: Option<PathBuf>,
    /// The open budget, when it is a linked mirror.
    linked: Option<(Link, PathBuf)>,
    next_sync: Option<Instant>,
    pub last_sync: Option<String>,
    pub read_only: Option<String>,
    sync_error: Option<String>,
    /// A local budget to upload once sign-in finishes.
    pending_upload: Option<(ProviderKind, PathBuf, DeviceIdentity)>,
    pending_link: Option<(ProviderKind, RemoteBudget, DeviceIdentity)>,
    /// Only signing in was asked for, so no list of budgets follows.
    pending_sign_in: Option<ProviderKind>,
    keep_local: bool,
}

impl Default for CloudState {
    fn default() -> Self {
        let config_dir = ob_app::identity::config_dir().ok();
        let accounts = config_dir
            .as_deref()
            .and_then(|dir| Accounts::load(dir).ok());
        CloudState {
            dialog: None,
            job: None,
            accounts,
            config_dir,
            linked: None,
            next_sync: None,
            last_sync: None,
            read_only: None,
            sync_error: None,
            pending_upload: None,
            pending_link: None,
            pending_sign_in: None,
            keep_local: false,
        }
    }
}

/// A provider for a saved sign-in, built on the worker thread.
struct Recipe {
    kind: ProviderKind,
    token: String,
    dropbox_key: Option<String>,
    google: Option<gdrive::Client>,
}

impl Recipe {
    fn build(self) -> anyhow::Result<Box<dyn Provider>> {
        Ok(match self.kind {
            ProviderKind::YandexDisk => Box::new(yandex::Disk::new(&self.token)),
            ProviderKind::Dropbox => Box::new(dropbox::Dropbox::new(
                &self
                    .dropbox_key
                    .ok_or_else(|| anyhow::anyhow!(missing_dropbox_key()))?,
                &self.token,
            )),
            ProviderKind::GoogleDrive => Box::new(gdrive::GoogleDrive::new(
                self.google
                    .ok_or_else(|| anyhow::anyhow!(tr(gdrive::SETUP_HELP).to_owned()))?,
                &self.token,
            )),
        })
    }
}

fn missing_dropbox_key() -> String {
    tr("Dropbox sign-in needs the app key of a Dropbox app with file access. Set OB_DROPBOX_APP_KEY before starting Jolly Budget.").to_owned()
}

fn sign_in_issue(kind: ProviderKind) -> String {
    message(
        "Sign in to {0} from the File menu to sync this budget.",
        &[kind.name()],
    )
}

fn cloud_heading(ui: &mut egui::Ui, title: &str, provider: Option<&str>) {
    crate::theme::overlay_heading(ui, tr(title));
    if let Some(provider) = provider {
        ui.label(
            crate::theme::bold(provider)
                .size(13.0)
                .color(crate::theme::ink().text_weak),
        );
        ui.add_space(6.0);
    }
}

fn cloud_button(ui: &mut egui::Ui, label: &str, primary: bool) -> egui::Response {
    let button = if primary {
        crate::theme::primary_button(ui, tr(label))
    } else {
        crate::theme::secondary_button(tr(label))
    };
    ui.add(button)
}

fn cloud_footer(ui: &mut egui::Ui, actions: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(10.0);
    ui.with_layout(
        egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
        |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            actions(ui);
        },
    );
}

fn provider_site(provider: ProviderKind) -> &'static str {
    match provider {
        ProviderKind::Dropbox => "https://www.dropbox.com/home",
        ProviderKind::GoogleDrive => "https://drive.google.com/",
        ProviderKind::YandexDisk => "https://disk.yandex.com/",
    }
}

impl CloudState {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn linked_provider(&self) -> Option<ProviderKind> {
        self.linked.as_ref().map(|(link, _)| link.provider)
    }

    pub fn signed_in(&self, kind: ProviderKind) -> bool {
        self.accounts
            .as_ref()
            .is_some_and(|a| a.refresh_token(kind).is_some())
    }

    /// Status belongs to the open mirror. Errors from picking or uploading a
    /// different budget never update this indicator.
    pub fn sync_issue(&self, kind: ProviderKind) -> Option<String> {
        if !self.signed_in(kind) {
            Some(sign_in_issue(kind))
        } else {
            self.sync_error.clone().or_else(|| self.read_only.clone())
        }
    }

    fn cache(&self) -> Option<PathBuf> {
        self.config_dir.as_ref().map(|dir| dir.join("cloud"))
    }

    fn google_client(&self) -> Option<gdrive::Client> {
        gdrive::Client::configured(self.config_dir.as_deref().unwrap_or(Path::new(".")))
    }

    fn recipe(&self, kind: ProviderKind) -> Option<Recipe> {
        let token = self.accounts.as_ref()?.refresh_token(kind)?.to_owned();
        Some(Recipe {
            kind,
            token,
            dropbox_key: dropbox::app_key(),
            google: self.google_client(),
        })
    }

    fn run(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Done + Send + 'static) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
        self.job = Some(receiver);
    }

    /// File › Cloud accounts › Sign in to …: signs in and, when the open budget is linked to
    /// this provider, picks its sync up again.
    pub fn start_sign_in(&mut self, ctx: &egui::Context, kind: ProviderKind) {
        if self.busy() || self.signed_in(kind) {
            return;
        }
        self.start_open(ctx, kind);
        if self.busy() {
            self.pending_sign_in = Some(kind);
        }
    }

    /// File › Cloud accounts › Stop syncing…: asks first, since the cloud copy stops getting
    /// this computer's changes.
    pub fn confirm_local(&mut self, cloud: &str) {
        if !self.busy() {
            let behind = self
                .linked_provider()
                .is_some_and(|kind| self.sync_issue(kind).is_some() || self.last_sync.is_none());
            self.dialog = Some(Dialog::ConfirmLocal {
                cloud: cloud.to_owned(),
                behind,
            });
        }
    }

    /// File › Move to …: asks first, since the old cloud copy stops getting this computer's
    /// changes.
    pub fn confirm_move(
        &mut self,
        from: ProviderKind,
        to: ProviderKind,
        package: PathBuf,
        device: DeviceIdentity,
    ) {
        if !self.busy() {
            self.dialog = Some(Dialog::ConfirmMove {
                from,
                to,
                package,
                device,
            });
        }
    }

    /// File › Upload to Dropbox / Google Drive: sign in if needed, then upload the open
    /// budget to the provider’s budget folder and switch to the linked copy.
    pub fn start_upload(
        &mut self,
        ctx: &egui::Context,
        kind: ProviderKind,
        package: PathBuf,
        device: DeviceIdentity,
    ) {
        if self.busy() {
            return;
        }
        if let Some(recipe) = self.recipe(kind) {
            return self.upload(ctx, recipe, package, device);
        }
        self.start_open(ctx, kind);
        if self.job.is_some() {
            self.pending_upload = Some((kind, package, device));
        }
    }

    fn upload(
        &mut self,
        ctx: &egui::Context,
        recipe: Recipe,
        package: PathBuf,
        device: DeviceIdentity,
    ) {
        let kind = recipe.kind;
        let Some(cache) = self.cache() else {
            self.dialog = Some(Dialog::Failure {
                provider: kind,
                retry: Retry::Upload(package, device),
                problem: Problem::LocalStorage,
                detail: tr("The app settings folder is unavailable.").to_owned(),
            });
            return;
        };
        self.dialog = Some(Dialog::Working {
            message: message("Uploading the budget to {0}…", &[kind.name()]),
            cancel: None,
        });
        self.run(ctx, move || {
            let result = recipe.build().and_then(|mut provider| {
                ob_cloud::upload_budget(provider.as_mut(), &package, &cache, &device)
            });
            match result {
                Ok((mirror, _)) => Done::Uploaded(kind, mirror),
                Err(error) => Done::Failed(kind, Retry::Upload(package, device), error),
            }
        });
    }

    /// File › Open from Dropbox / Google Drive: sign in if needed, then list budgets.
    pub fn start_open(&mut self, ctx: &egui::Context, kind: ProviderKind) {
        if self.busy() {
            return;
        }
        if self.accounts.is_none() {
            self.dialog = Some(Dialog::Message {
                title: tr("Cloud budgets").to_owned(),
                text: tr(
                    "Can’t find this computer’s settings folder, so cloud sign-ins can’t be saved.",
                )
                .to_owned(),
            });
            return;
        }
        if let Some(recipe) = self.recipe(kind) {
            return self.list_budgets(ctx, recipe);
        }
        match kind {
            ProviderKind::Dropbox => {
                let Some(key) = dropbox::app_key() else {
                    self.dialog = Some(Dialog::Message {
                        title: "Dropbox".to_owned(),
                        text: missing_dropbox_key(),
                    });
                    return;
                };
                let cancel = Arc::new(AtomicBool::new(false));
                self.dialog = Some(Dialog::Working {
                    message: tr("Finish signing in to Dropbox in your web browser.").to_owned(),
                    cancel: Some(cancel.clone()),
                });
                self.run(ctx, move || match dropbox::sign_in(&key, &cancel) {
                    Ok(token) => Done::SignedIn(kind, token),
                    Err(error) => Done::Failed(kind, Retry::Open, error),
                });
            }
            ProviderKind::YandexDisk => {
                let cancel = Arc::new(AtomicBool::new(false));
                self.dialog = Some(Dialog::Working {
                    message: tr("Finish signing in to Yandex Disk in your web browser.").to_owned(),
                    cancel: Some(cancel.clone()),
                });
                self.run(ctx, move || match yandex::sign_in(&cancel) {
                    Ok(token) => Done::SignedIn(kind, token),
                    Err(error) => Done::Failed(kind, Retry::Open, error),
                });
            }
            ProviderKind::GoogleDrive => {
                let Some(client) = self.google_client() else {
                    self.dialog = Some(Dialog::Message {
                        title: "Google Drive".to_owned(),
                        text: tr(gdrive::SETUP_HELP).to_owned(),
                    });
                    return;
                };
                let cancel = Arc::new(AtomicBool::new(false));
                self.dialog = Some(Dialog::Working {
                    message: tr("Finish signing in to Google Drive in your web browser.")
                        .to_owned(),
                    cancel: Some(cancel.clone()),
                });
                self.run(ctx, move || match gdrive::sign_in(&client, &cancel) {
                    Ok(token) => Done::SignedIn(ProviderKind::GoogleDrive, token),
                    Err(error) => Done::Failed(kind, Retry::Open, error),
                });
            }
        }
    }

    fn list_budgets(&mut self, ctx: &egui::Context, recipe: Recipe) {
        let kind = recipe.kind;
        self.dialog = Some(Dialog::Working {
            message: message("Looking for budgets in {0}…", &[kind.name()]),
            cancel: None,
        });
        self.run(ctx, move || {
            match recipe
                .build()
                .and_then(|mut provider| provider.find_budgets())
            {
                Ok(budgets) => Done::Budgets(kind, budgets),
                Err(error) => Done::Failed(kind, Retry::Open, error),
            }
        });
    }

    fn link(
        &mut self,
        ctx: &egui::Context,
        kind: ProviderKind,
        budget: RemoteBudget,
        device: DeviceIdentity,
    ) {
        let Some(cache) = self.cache() else {
            self.dialog = Some(Dialog::Failure {
                provider: kind,
                retry: Retry::Link(budget, device),
                problem: Problem::LocalStorage,
                detail: tr("The app settings folder is unavailable.").to_owned(),
            });
            return;
        };
        let Some(recipe) = self.recipe(kind) else {
            self.start_open(ctx, kind);
            if self.busy() {
                self.pending_link = Some((kind, budget, device));
            }
            return;
        };
        self.dialog = Some(Dialog::Working {
            message: message("Downloading the budget from {0}…", &[kind.name()]),
            cancel: None,
        });
        self.run(ctx, move || {
            let result = recipe.build().and_then(|mut provider| {
                ob_cloud::link(provider.as_mut(), &budget, &cache, &device)
            });
            match result {
                Ok((mirror, _)) => Done::Linked(mirror),
                Err(error) => Done::Failed(kind, Retry::Link(budget, device), error),
            }
        });
    }

    /// Called whenever the app opens a budget.
    pub fn opened(&mut self, path: &Path) {
        self.linked = Link::read(path).map(|link| (link, path.to_owned()));
        self.next_sync = self.linked.as_ref().map(|_| Instant::now());
        self.last_sync = None;
        self.read_only = None;
        self.sync_error = None;
    }

    /// Called after an edit: upload it soon.
    pub fn edited(&mut self) {
        if self.linked.is_some() {
            let soon = Instant::now() + SYNC_AFTER_EDIT;
            self.next_sync = Some(self.next_sync.map_or(soon, |at| at.min(soon)));
        }
    }

    pub fn sync_now(&mut self) {
        if self.linked.is_some() {
            self.next_sync = Some(Instant::now());
        }
    }

    pub fn sign_out(&mut self, kind: ProviderKind) -> Option<String> {
        let accounts = self.accounts.as_mut()?;
        match accounts.set(kind, None) {
            Ok(()) => Some(message("Signed out of {0}.", &[kind.name()])),
            Err(error) => Some(format!("{error:#}")),
        }
    }

    /// Starts a due sync, applies finished jobs, and returns what the app must do.
    pub fn poll(&mut self, ctx: &egui::Context, device: Option<&DeviceIdentity>) -> Vec<Event> {
        let mut events = Vec::new();
        if std::mem::take(&mut self.keep_local) {
            events.push(Event::KeepLocal);
        }
        if let Some(job) = &self.job {
            match job.try_recv() {
                Ok(done) => {
                    self.job = None;
                    self.finish(ctx, done, &mut events);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    let issue = tr(Problem::Interrupted.guidance()).to_owned();
                    if matches!(self.dialog, Some(Dialog::Working { .. })) {
                        self.pending_upload = None;
                        self.pending_link = None;
                        self.pending_sign_in = None;
                        self.dialog = Some(Dialog::Message {
                            title: tr("Cloud sync").to_owned(),
                            text: issue,
                        });
                    } else {
                        self.sync_error = Some(issue.clone());
                        events.push(Event::Error(issue));
                    }
                }
            }
        }
        // Leave the job slot available for actions in the current cloud dialog.
        if let (Some((link, mirror)), Some(at), None, None) =
            (&self.linked, self.next_sync, &self.job, &self.dialog)
        {
            if Instant::now() >= at {
                if let (Some(recipe), Some(device)) = (self.recipe(link.provider), device) {
                    let (folder, mirror) = (link.folder.clone(), mirror.clone());
                    let kind = link.provider;
                    let device = device.clone();
                    self.next_sync = Some(Instant::now() + SYNC_EVERY);
                    self.run(ctx, move || {
                        let result = recipe.build().and_then(|mut provider| {
                            ob_cloud::sync(provider.as_mut(), &folder, &mirror, &device)
                        });
                        Done::Synced(mirror, kind, result)
                    });
                } else {
                    self.next_sync = None;
                    let issue = self.sync_issue(link.provider).unwrap_or_else(|| {
                        tr("Cloud sync could not start. Check the app settings folder and sign in again from Cloud accounts.").to_owned()
                    });
                    self.sync_error = Some(issue.clone());
                    events.push(Event::Error(issue));
                }
            } else {
                ctx.request_repaint_after(at - Instant::now());
            }
        }
        events
    }

    fn finish(&mut self, ctx: &egui::Context, done: Done, events: &mut Vec<Event>) {
        match done {
            Done::SignedIn(kind, token) => {
                if let Some(accounts) = &mut self.accounts {
                    if let Err(error) = accounts.set(kind, Some(token)) {
                        self.finish(ctx, Done::Failed(kind, Retry::Open, error), events);
                        return;
                    }
                }
                if self.linked_provider() == Some(kind) {
                    self.sync_error = None;
                    self.next_sync = Some(Instant::now());
                }
                if self.pending_sign_in.take() == Some(kind) {
                    self.dialog = None;
                    events.push(Event::Info(message("Signed in to {0}.", &[kind.name()])));
                    return;
                }
                let upload = self
                    .pending_upload
                    .take()
                    .filter(|(target, _, _)| *target == kind);
                let link = self
                    .pending_link
                    .take()
                    .filter(|(target, _, _)| *target == kind);
                if let Some((_, budget, device)) = link {
                    self.link(ctx, kind, budget, device);
                    return;
                }
                match (self.recipe(kind), upload) {
                    (Some(recipe), Some((_, package, device))) => {
                        self.upload(ctx, recipe, package, device)
                    }
                    (Some(recipe), None) => self.list_budgets(ctx, recipe),
                    (None, _) => self.dialog = None,
                }
            }
            Done::Budgets(provider, budgets) => {
                self.dialog = Some(if budgets.is_empty() {
                    Dialog::Empty(provider)
                } else {
                    Dialog::Pick { provider, budgets }
                });
            }
            Done::Linked(mirror) => {
                self.dialog = None;
                events.push(Event::Open(mirror));
            }
            Done::Uploaded(kind, mirror) => {
                self.dialog = Some(Dialog::Message {
                    title: kind.name().to_owned(),
                    text: message(
                        "The budget is now in {0} {1}. Jolly Budget has opened the cloud copy and keeps it in sync. Keep using this copy; the original on this computer is no longer updated.",
                        &[kind.name(), kind.budget_root()],
                    ),
                });
                events.push(Event::Uploaded(mirror));
            }
            Done::Synced(mirror, kind, result) => {
                let current = self
                    .linked
                    .as_ref()
                    .is_some_and(|(link, path)| link.provider == kind && *path == mirror);
                if !current {
                    return;
                }
                let report = match result {
                    Ok(report) => report,
                    Err(error) => {
                        let problem = Problem::classify(&error);
                        if problem == Problem::Authorization {
                            if let Some(accounts) = &mut self.accounts {
                                let _ = accounts.set(kind, None);
                            }
                        }
                        let issue = if problem == Problem::Authorization {
                            sign_in_issue(kind)
                        } else {
                            format!(
                                "{} {}",
                                tr(problem.guidance()),
                                safe_detail(&error.to_string())
                            )
                        };
                        self.sync_error = Some(issue.clone());
                        events.push(Event::Error(issue));
                        return;
                    }
                };
                self.sync_error = None;
                let now = chrono::Local::now().format("%H:%M").to_string();
                self.last_sync = Some(now);
                if report.read_only != self.read_only {
                    if let Some(message) = &report.read_only {
                        events.push(Event::Error(message.clone()));
                    }
                    self.read_only = report.read_only.clone();
                }
                if report.downloaded > 0 {
                    events.push(Event::Changed(mirror));
                }
            }
            Done::Failed(provider, retry, error) => {
                let pending = self.pending_upload.take();
                let link = self.pending_link.take();
                let sign_in = self.pending_sign_in.take();
                self.dialog = None;
                if error.to_string() == "Sign-in cancelled." {
                    return;
                }
                let problem = Problem::classify(&error);
                if error.is::<ob_cloud::SignInRequired>() {
                    if let Some(accounts) = &mut self.accounts {
                        let _ = accounts.set(provider, None);
                    }
                }
                let retry = match pending {
                    Some((kind, package, device)) if kind == provider => {
                        Retry::Upload(package, device)
                    }
                    _ => match link {
                        Some((kind, budget, device)) if kind == provider => {
                            Retry::Link(budget, device)
                        }
                        _ if sign_in == Some(provider) => Retry::SignIn,
                        _ => retry,
                    },
                };
                self.dialog = Some(Dialog::Failure {
                    provider,
                    retry,
                    problem,
                    detail: safe_detail(&format!("{error:#}")),
                });
            }
        }
    }

    /// Shows the open dialog, if any. Returns an Open event when a budget was picked and
    /// linked.
    pub fn dialog_ui(&mut self, ctx: &egui::Context, device: Option<&DeviceIdentity>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let mut close = false;
        let mut picked: Option<(ProviderKind, RemoteBudget)> = None;
        let mut confirmed = false;
        let mut recovery = None;
        let modal = crate::theme::modal(ctx, egui::Id::unique("cloud_dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.0).clamp(240.0, 510.0));
            match dialog {
                Dialog::Working { message, cancel } => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::theme::bold(message.as_str()).size(17.0));
                    });
                    if let Some(cancel) = cancel {
                        cloud_footer(ui, |ui| {
                            if cloud_button(ui, "Cancel", false).clicked() {
                                cancel.store(true, Ordering::Relaxed);
                            }
                        });
                    }
                }
                Dialog::Pick { provider, budgets } => {
                    cloud_heading(ui, "Open a cloud budget", Some(provider.name()));
                    let max_height = (ctx.content_rect().height() - 205.0).clamp(64.0, 320.0);
                    egui::ScrollArea::vertical().max_height(max_height).show(ui, |ui| {
                        for budget in budgets.iter() {
                            let name = budget.name.trim_end_matches(".ynab4");
                            let name = name.split_once('~').map_or(name, |(title, _)| title);
                            let row = crate::theme::secondary_button(name)
                                .min_size(egui::vec2(ui.available_width(), 34.0));
                            if ui.add(row).on_hover_text(&budget.name).clicked() {
                                picked = Some((*provider, budget.clone()));
                            }
                        }
                    });
                    cloud_footer(ui, |ui| {
                        if cloud_button(ui, "Cancel", false).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::Empty(provider) => {
                    cloud_heading(ui, "No budgets found", Some(provider.name()));
                    if *provider == ProviderKind::GoogleDrive {
                        ui.label(tr("Upload the budget from Jolly Budget and sign in with the same Google account on each device."));
                    } else {
                        ui.label(tr("Make sure you signed in to the right account and that the complete .ynab4 package is in its jolly-budget folder."));
                    }
                    cloud_footer(ui, |ui| {
                        if cloud_button(ui, "Check cloud folder", true).clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(provider_site(*provider)));
                        }
                        if cloud_button(ui, "Close", false).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::ConfirmMove { from, to, .. } => {
                    cloud_heading(ui, "Move cloud budget", Some(to.name()));
                    ui.label(message(
                        "This uploads the budget to {0} {1} and syncs it there instead of {2}. The copy in {2} stays, but stops getting this computer’s changes. Move your other devices to the new copy too, or the two will drift apart.",
                        &[to.name(), to.budget_root(), from.name()],
                    ));
                    cloud_footer(ui, |ui| {
                        if cloud_button(ui, "Move", true).clicked() {
                            confirmed = true;
                        }
                        if cloud_button(ui, "Cancel", false).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::ConfirmLocal { cloud, behind } => {
                    cloud_heading(ui, "Stop syncing this budget", Some(cloud.as_str()));
                    ui.label(message(
                        "This saves a copy in a folder you choose and opens it. The copy in {0} stays there, but no longer gets this computer’s changes.",
                        &[cloud.as_str()],
                    ));
                    if *behind {
                        ui.add_space(6.0);
                        ui.label(tr("Changes made on other devices since the last sync aren’t included."));
                    }
                    cloud_footer(ui, |ui| {
                        if cloud_button(ui, "Choose folder…", true).clicked() {
                            confirmed = true;
                        }
                        if cloud_button(ui, "Cancel", false).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::Failure { provider, retry, problem, detail } => {
                    cloud_heading(ui, retry.heading(), Some(provider.name()));
                    ui.label(tr(problem.guidance()));
                    ui.add_space(8.0);
                    egui::CollapsingHeader::new(tr("Details")).show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                            ui.add(egui::Label::new(detail.as_str()).wrap().selectable(true));
                        });
                    });
                    cloud_footer(ui, |ui| {
                        match problem {
                            Problem::Duplicate => {
                                if cloud_button(ui, "Find existing budget", true).clicked() {
                                    recovery = Some((*provider, Retry::Open, false));
                                }
                            }
                            Problem::Permission | Problem::Authorization => {
                                if cloud_button(ui, "Sign in again", true).clicked() {
                                    recovery = Some((*provider, retry.clone(), true));
                                }
                            }
                            _ => {
                                if cloud_button(ui, "Try again", true).clicked() {
                                    recovery = Some((*provider, retry.clone(), false));
                                }
                            }
                        }
                        if matches!(problem, Problem::Missing | Problem::Permission | Problem::Storage | Problem::Duplicate) &&
                            cloud_button(ui, "Check cloud folder", false).clicked()
                        {
                            ctx.open_url(egui::OpenUrl::new_tab(provider_site(*provider)));
                        }
                        if cloud_button(ui, "Close", false).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::Message { title, text } => {
                    cloud_heading(ui, title, None);
                    ui.label(text.as_str());
                    cloud_footer(ui, |ui| {
                        if cloud_button(ui, "Close", true).clicked() {
                            close = true;
                        }
                    });
                }
            }
        });
        let busy = matches!(self.dialog, Some(Dialog::Working { .. }));
        if close || (modal.should_close() && !busy) {
            self.pending_upload = None;
            self.pending_link = None;
            self.dialog = None;
        }
        if confirmed {
            match self.dialog.take() {
                Some(Dialog::ConfirmMove {
                    to,
                    package,
                    device,
                    ..
                }) => self.start_upload(ctx, to, package, device),
                Some(Dialog::ConfirmLocal { .. }) => {
                    self.keep_local = true;
                    ctx.request_repaint();
                }
                _ => {}
            }
        }
        if let Some((kind, retry, change_account)) = recovery {
            self.dialog = None;
            if change_account {
                self.sign_out(kind);
            }
            match retry {
                Retry::SignIn => self.start_sign_in(ctx, kind),
                Retry::Open => self.start_open(ctx, kind),
                Retry::Link(budget, device) if self.signed_in(kind) => {
                    self.link(ctx, kind, budget, device)
                }
                Retry::Link(budget, device) => {
                    self.start_open(ctx, kind);
                    if self.busy() {
                        self.pending_link = Some((kind, budget, device));
                    }
                }
                Retry::Upload(package, device) => self.start_upload(ctx, kind, package, device),
            }
        }
        if let (Some((kind, budget)), Some(device)) = (picked, device) {
            self.link(ctx, kind, budget, device.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROVIDERS: [ProviderKind; 3] = [
        ProviderKind::Dropbox,
        ProviderKind::GoogleDrive,
        ProviderKind::YandexDisk,
    ];

    #[test]
    fn every_provider_keeps_failed_uploads_recoverable() {
        let ctx = egui::Context::default();
        for provider in PROVIDERS {
            let package = PathBuf::from("Local budget.ynab4");
            let device = DeviceIdentity::generate("Cloud failure test");
            let mut cloud = CloudState {
                pending_upload: Some((provider, package.clone(), device)),
                ..CloudState::default()
            };
            let mut events = Vec::new();
            cloud.finish(
                &ctx,
                Done::Failed(
                    provider,
                    Retry::Open,
                    ob_cloud::BudgetExists("Local budget".into()).into(),
                ),
                &mut events,
            );
            let Some(Dialog::Failure {
                provider: shown,
                retry: Retry::Upload(path, _),
                problem: Problem::Duplicate,
                ..
            }) = cloud.dialog.as_ref()
            else {
                panic!("missing duplicate upload recovery for {provider:?}");
            };
            assert_eq!(*shown, provider);
            assert_eq!(*path, package);
            assert!(events.is_empty());

            cloud.finish(
                &ctx,
                Done::Failed(provider, Retry::Open, anyhow::anyhow!("Sign-in cancelled.")),
                &mut events,
            );
            assert!(cloud.dialog.is_none());

            cloud.finish(&ctx, Done::Budgets(provider, Vec::new()), &mut events);
            assert!(matches!(cloud.dialog, Some(Dialog::Empty(shown)) if shown == provider));
        }
    }

    #[test]
    fn signing_back_in_resumes_the_linked_budget_without_listing_others() {
        let ctx = egui::Context::default();
        for kind in PROVIDERS {
            let home = std::env::temp_dir().join(format!(
                "ob-sign-in-{}",
                DeviceIdentity::generate("Sign in").guid
            ));
            let mut cloud = CloudState {
                accounts: Some(Accounts::load(&home).unwrap()),
                linked: Some((
                    Link {
                        provider: kind,
                        folder: "/YNAB/current.ynab4".into(),
                        name: "Current".into(),
                    },
                    PathBuf::from("current.ynab4"),
                )),
                sync_error: Some("old error".into()),
                pending_sign_in: Some(kind),
                ..CloudState::default()
            };
            assert!(!cloud.signed_in(kind));
            let mut events = Vec::new();
            cloud.finish(&ctx, Done::SignedIn(kind, "token".into()), &mut events);
            assert!(cloud.signed_in(kind));
            assert!(cloud.sync_issue(kind).is_none());
            assert!(cloud.next_sync.is_some());
            assert!(!cloud.busy() && cloud.dialog.is_none());
            assert!(matches!(events.as_slice(), [Event::Info(_)]));

            // A sign-in that fails can be tried again on its own.
            cloud.pending_sign_in = Some(kind);
            cloud.finish(
                &ctx,
                Done::Failed(kind, Retry::Open, anyhow::anyhow!("Could not reach it")),
                &mut events,
            );
            assert!(matches!(
                cloud.dialog,
                Some(Dialog::Failure {
                    retry: Retry::SignIn,
                    ..
                })
            ));
            assert!(cloud.pending_sign_in.is_none());
            std::fs::remove_dir_all(&home).unwrap();
        }
    }

    #[test]
    fn classifies_provider_and_local_failures() {
        let cases = [
            (
                "Dropbox could not complete list_folder (HTTP 429).",
                Problem::Busy,
            ),
            (
                "Google Drive could not list the folder (HTTP 403).",
                Problem::Permission,
            ),
            (
                "Google Drive rejected the request: storageQuotaExceeded",
                Problem::Storage,
            ),
            ("Yandex Disk request failed (HTTP 507).", Problem::Storage),
            ("The Dropbox budget folder is missing.", Problem::Missing),
            ("Could not reach Google Drive", Problem::Offline),
            ("Dropbox rejected redirect_uri", Problem::Callback),
            ("The provider returned an unexpected result", Problem::Other),
        ];
        for (reason, expected) in cases {
            assert_eq!(Problem::classify(&anyhow::anyhow!(reason)), expected);
        }
        assert_eq!(
            Problem::classify(&ob_cloud::SignInRequired("Dropbox").into()),
            Problem::Authorization
        );
        assert_eq!(
            Problem::classify(&ob_cloud::WriteConflict.into()),
            Problem::Conflict
        );
        assert_eq!(
            Problem::classify(&std::io::Error::from(std::io::ErrorKind::StorageFull).into()),
            Problem::LocalStorage
        );
    }

    #[test]
    fn collision_overlay_prioritizes_opening_the_existing_budget() {
        let ctx = egui::Context::default();
        let mut cloud = CloudState {
            dialog: Some(Dialog::Failure {
                provider: ProviderKind::YandexDisk,
                retry: Retry::Open,
                problem: Problem::Duplicate,
                detail: "This detail should start collapsed.".into(),
            }),
            ..CloudState::default()
        };
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(430.0, 420.0),
            )),
            ..Default::default()
        };
        let mut render = || ctx.run_ui(input.clone(), |_| cloud.dialog_ui(&ctx, None));
        render().textures_delta.clear();
        let mut output = render();
        output.textures_delta.clear();
        let visible = |label| {
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == label
                && shape.clip_rect.contains_rect(text.visual_bounding_rect()))
            })
        };
        for label in ["Yandex Disk", "Details", "Find existing budget", "Close"] {
            assert!(visible(label), "{label} is missing or clipped");
        }
        assert!(!visible("Try again"));
        assert!(!visible("This detail should start collapsed."));
    }

    #[test]
    fn sync_errors_follow_the_open_budget_and_clear_on_recovery() {
        let kind = ProviderKind::YandexDisk;
        let mirror = PathBuf::from("current.ynab4");
        let ctx = egui::Context::default();
        let mut cloud = CloudState {
            accounts: Some(
                serde_json::from_value(serde_json::json!({
                    "refresh_tokens": {"yandex-disk": "test"}
                }))
                .unwrap(),
            ),
            linked: Some((
                Link {
                    provider: kind,
                    folder: "/YNAB/current.ynab4".into(),
                    name: "Current".into(),
                },
                mirror.clone(),
            )),
            ..CloudState::default()
        };
        let mut events = Vec::new();

        cloud.finish(
            &ctx,
            Done::Synced(
                PathBuf::from("previous.ynab4"),
                kind,
                Err(anyhow::anyhow!("old error")),
            ),
            &mut events,
        );
        assert!(cloud.sync_issue(kind).is_none());

        cloud.finish(
            &ctx,
            Done::Synced(
                mirror.clone(),
                kind,
                Err(anyhow::anyhow!(
                    "Download failed (HTTP 503) at https://example.invalid/private"
                )),
            ),
            &mut events,
        );
        let issue = cloud.sync_issue(kind).unwrap();
        assert!(issue.contains("HTTP 503"));
        assert!(!issue.contains("example.invalid"));

        cloud.finish(
            &ctx,
            Done::Synced(mirror, kind, Ok(SyncReport::default())),
            &mut events,
        );
        assert!(cloud.sync_issue(kind).is_none());
        assert!(cloud.last_sync.is_some());

        cloud.accounts = None;
        assert!(cloud
            .sync_issue(kind)
            .unwrap()
            .contains("Sign in to Yandex Disk"));
    }
}
