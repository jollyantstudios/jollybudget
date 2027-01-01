use std::path::PathBuf;

use ob_cloud::ProviderKind;

use super::{Action, ObApp, View, locale::{plain, tr, ui_text}, theme};
use eframe::egui;

#[derive(Clone, PartialEq, Eq)]
pub enum Command {
    UserGuide,
    GettingStarted,
    Pair,
    New,
    Open,
    Browse,
    CloseChooser,
    Recent(PathBuf),
    DropboxFolder,
    CloudOpen(ProviderKind),
    CloudUpload(ProviderKind),
    ICloud,
    Sync,
    SignIn(ProviderKind),
    SignOut(ProviderKind),
    KeepLocal,
    Import,
    Restore,
    SaveVersion,
    LoadVersion(PathBuf),
    FreshStart,
    ExportZip,
    ExportCsv,
    Properties,
    Reload,
    Accounts,
    Budget,
    Reports,
    Payees,
    Theme(theme::ColorScheme),
    Mode(theme::Mode),
    CustomAccent,
    Language(Option<super::locale::Language>),
}

#[derive(Clone, PartialEq, Eq)]
pub enum Item {
    Entry {
        title: String,
        command: Command,
        enabled: bool,
        key: Option<char>,
        checked: Option<bool>,
    },
    Menu {
        title: String,
        items: Vec<Item>,
    },
    Separator,
}

impl Item {
    fn menu(title: &str, items: Vec<Self>) -> Self {
        Self::Menu {
            title: plain(title).to_owned(),
            items,
        }
    }
    fn entry(title: &str, command: Command, enabled: bool) -> Self {
        Self::Entry {
            title: plain(title).to_owned(),
            command,
            enabled,
            key: None,
            checked: None,
        }
    }
    fn shortcut(title: &str, command: Command, enabled: bool, key: char) -> Self {
        Self::Entry {
            title: plain(title).to_owned(),
            command,
            enabled,
            key: Some(key),
            checked: None,
        }
    }
}

impl ObApp {
    pub fn menu_items(&self, modal_open: bool) -> Vec<Item> {
        use Command::*;
        use Item::Separator;
        let (entry, menu, shortcut) = (Item::entry, Item::menu, Item::shortcut);
        let open = self.session.is_some();
        let cloud_ready = !self.cloud.busy();
        let linked = self.cloud.linked_provider();
        let available = !modal_open && self.wifi_pairing.is_none();
        let providers = [
            ProviderKind::Dropbox,
            ProviderKind::GoogleDrive,
            ProviderKind::YandexDisk,
        ];
        let can_version = open && self.device.is_some() && cloud_ready && available;
        let mut file = vec![
            entry("New Budget…", New, available && cloud_ready),
            shortcut("Open Budget…", Open, available && cloud_ready, 'O'),
            Separator,
            shortcut("Save a Version", SaveVersion, can_version, 'S'),
            self.versions_menu(can_version && linked.is_none()),
            entry(
                "Make a Fresh Start…",
                FreshStart,
                can_version && linked.is_none(),
            ),
            Separator,
            shortcut("Import transactions…", Import, open && available, 'I'),
            shortcut("Pair with mobile over Wi-Fi…", Pair, can_version, 'W'),
            Separator,
            entry("Budget Properties…", Properties, open && available),
            entry(
                "Sync now",
                Sync,
                linked.is_some() && cloud_ready && available,
            ),
        ];
        let mut cloud_items = Vec::new();
        if open && self.device.is_some() {
            let verb = plain(if linked.is_some() {
                "Move to"
            } else {
                "Upload to"
            });
            cloud_items.extend(
                providers
                    .into_iter()
                    .filter(|kind| Some(*kind) != linked)
                    .map(|kind| Item::Entry {
                        title: format!("{verb} {}…", kind.name()),
                        command: CloudUpload(kind),
                        enabled: cloud_ready && available,
                        key: None,
                        checked: None,
                    }),
            );
            if self.cloud_location().is_some() {
                cloud_items.push(entry(
                    "Stop syncing…",
                    KeepLocal,
                    cloud_ready && available,
                ));
            }
            cloud_items.push(Separator);
        }
        // One entry for each account: the way in while signed out, the way out while signed in.
        cloud_items.extend(providers.into_iter().map(|kind| {
            let (title, command) = if self.cloud.signed_in(kind) {
                (
                    format!("{} {}", plain("Sign out of"), kind.name()),
                    SignOut(kind),
                )
            } else {
                (
                    plain("Sign in to {0}…").replace("{0}", kind.name()),
                    SignIn(kind),
                )
            };
            Item::Entry {
                title,
                command,
                enabled: cloud_ready && available,
                key: None,
                checked: None,
            }
        }));
        file.push(menu("Cloud accounts", cloud_items));
        file.extend([
            Separator,
            entry("Export budget ZIP…", ExportZip, open && available),
            entry(
                "Export budget and register (CSV, QIF)…",
                ExportCsv,
                open && available,
            ),
            entry("Reload", Reload, open && available),
        ]);
        let go = vec![
            shortcut("Go to Accounts", Accounts, open && available, 'T'),
            shortcut("Go to Budget", Budget, open && available, 'B'),
            shortcut("Go to Reports", Reports, open && available, 'R'),
            shortcut("Go to Payee Settings", Payees, open && available, 'Y'),
        ];
        let mut appearance: Vec<Item> = theme::Mode::OPTIONS
            .into_iter()
            .map(|mode| Item::Entry {
                title: plain(mode.label()).to_owned(),
                command: Mode(mode),
                enabled: available,
                key: None,
                checked: Some(self.mode == mode),
            })
            .collect();
        appearance.push(Separator);
        appearance.extend(
            theme::ColorScheme::OPTIONS
                .into_iter()
                .map(|scheme| Item::Entry {
                    title: plain(scheme.label()).to_owned(),
                    command: Theme(scheme),
                    enabled: available,
                    key: None,
                    checked: Some(self.color_scheme == scheme),
                }),
        );
        appearance.push(entry("Custom accent…", CustomAccent, available));
        let current = super::locale::language();
        let mut languages = vec![Item::Entry {
            title: plain("Use system language").to_owned(),
            command: Language(None),
            enabled: available,
            key: None,
            checked: Some(self.language_override.is_none()),
        }];
        languages.extend(
            super::locale::Language::AVAILABLE
                .iter()
                .map(|&choice| Item::Entry {
                    title: choice.picker_label_plain(current),
                    command: Language(Some(choice)),
                    enabled: available,
                    key: None,
                    checked: Some(self.language_override == Some(choice)),
                }),
        );
        appearance.push(menu("Language", languages));
        vec![
            menu("File", file),
            menu("Go", go),
            menu("Appearance", appearance),
            menu("Help", vec![
                entry(super::getting_started::MENU_LABEL, GettingStarted, open && available),
                entry("User Guide (English)", UserGuide, true),
            ]),
        ]
    }

    /// YNAB 4's File > Load Another Version: the package's backups, newest first.
    fn versions_menu(&self, enabled: bool) -> Item {
        let title = plain("Load Another Version").to_owned();
        let (Some(session), true) = (&self.session, self.device.is_some()) else {
            return Item::Menu {
                title,
                items: Vec::new(),
            };
        };
        let f = session.formats();
        let devices = session.devices();
        let mut items: Vec<Item> = self
            .backup_list
            .get(session.path())
            .into_iter()
            .map(|backup| {
                let from = devices
                    .iter()
                    .find(|d| d.device_guid == backup.device_guid)
                    .and_then(|d| d.friendly_name.clone())
                    .unwrap_or_else(|| backup.short_device_id.clone());
                Item::Entry {
                    title: format!(
                        "{}  ·  {from}",
                        super::versions::backup_label(&backup, &f, self.time_24)
                    ),
                    command: Command::LoadVersion(backup.path),
                    enabled,
                    key: None,
                    checked: None,
                }
            })
            .collect();
        if items.is_empty() {
            items.push(Item::Entry {
                title: plain("There are no backups available yet").to_owned(),
                command: Command::LoadVersion(PathBuf::new()),
                enabled: false,
                key: None,
                checked: None,
            });
        }
        Item::Menu { title, items }
    }

    pub fn run_menu(&mut self, command: Command, ctx: &egui::Context, actions: &mut Vec<Action>) {
        use Command::*;
        match command {
            GettingStarted => {
                self.getting_started_offer = false;
                self.getting_started = Some(super::getting_started::Tour::default());
                ctx.request_repaint();
            }
            UserGuide => {
                if let Err(error) = super::help::open() {
                    self.error(format!("{error:#}"));
                }
            }
            Pair => {
                if let (Some(session), Some(device)) = (&self.session, self.device.clone()) {
                    match super::wifi::Pairing::start(session.path().to_owned(), device) {
                        Ok(pairing) => self.wifi_pairing = Some(pairing),
                        Err(error) => self.error(format!("{error:#}")),
                    }
                }
            }
            New => {
                self.begin_budget_setup();
                ctx.request_repaint();
            }
            Open => self.budget_chooser = true,
            CloseChooser => self.budget_chooser = false,
            Browse => self.pick_budget(actions, false),
            Recent(path) => actions.push(Action::Open(path)),
            DropboxFolder => self.pick_budget(actions, true),
            CloudOpen(kind) => self.cloud.start_open(ctx, kind),
            CloudUpload(kind) => {
                if let (Some(session), Some(device)) = (&self.session, self.device.clone()) {
                    let package = session.path().to_owned();
                    match self.cloud.linked_provider() {
                        Some(from) => self.cloud.confirm_move(from, kind, package, device),
                        None => self.cloud.start_upload(ctx, kind, package, device),
                    }
                }
            }
            ICloud => self.pick_icloud_budget(actions),
            Sync => match self.cloud.linked_provider() {
                // Nothing can sync until the account is back.
                Some(kind) if !self.cloud.signed_in(kind) => self.cloud.start_sign_in(ctx, kind),
                _ => self.cloud.sync_now(),
            },
            SignIn(kind) => self.cloud.start_sign_in(ctx, kind),
            KeepLocal => {
                if let Some(cloud) = self.cloud_location() {
                    self.cloud.confirm_local(cloud);
                }
            }
            SignOut(kind) => {
                if let Some(message) = self.cloud.sign_out(kind) {
                    self.info(message);
                }
            }
            Import => actions.push(Action::PickImport(match &self.view {
                View::Register(account) => account.clone(),
                View::Budget | View::Reports => None,
            })),
            Restore => self.restore_budget_zip(actions),
            SaveVersion => {
                if let (Some(session), Some(device)) = (&self.session, &self.device) {
                    match ob_format::save_version(session.path(), device) {
                        Ok(()) => {
                            self.backup_list.forget();
                            self.info(tr("Version saved.").to_owned());
                        }
                        Err(error) => self.error(format!("{error:#}")),
                    }
                }
            }
            LoadVersion(path) => {
                if let Some(session) = &self.session {
                    let f = session.formats();
                    if let Some(backup) = ob_format::Backup::from_path(&path) {
                        self.load_version = Some(super::versions::LoadVersion {
                            label: super::versions::backup_label(&backup, &f, self.time_24),
                            backup,
                            error: None,
                        });
                    }
                }
            }
            FreshStart => {
                if let Some(session) = &self.session {
                    self.fresh_start =
                        Some(super::versions::FreshStart::new(session, super::today()));
                }
            }
            ExportZip => self.export_budget_zip(),
            ExportCsv => self.export_csv_qif(),
            Properties => {
                if let Some(session) = &self.session {
                    self.properties = Some(super::properties::Properties::new(
                        session,
                        self.time_24,
                        self.language_override,
                    ));
                }
            }
            Reload => {
                if let Some(session) = &mut self.session {
                    match session.reload() {
                        Ok(()) => self.info(tr("Budget refreshed.")),
                        Err(error) => self.error(format!("{error:#}")),
                    }
                }
            }
            Accounts => self.view = View::Register(None),
            Budget => self.view = View::Budget,
            Reports => self.view = View::Reports,
            Payees => self.payee_settings = Some(Default::default()),
            Mode(mode) => {
                self.mode = mode;
                theme::set_mode(ctx, mode, self.color_scheme);
            }
            Theme(scheme) => {
                self.color_scheme = scheme;
                theme::set_scheme(ctx, scheme);
            }
            Language(choice) => {
                self.language_override = choice;
                super::locale::set_language(choice.unwrap_or_else(super::locale::system_language));
                ctx.request_repaint();
            }
            CustomAccent => {
                let value = match self.color_scheme {
                    theme::ColorScheme::Custom(_) => self.color_scheme.saved(),
                    _ => "#2E9AC8".to_owned(),
                };
                if let Some(scheme) = theme::ColorScheme::parse_custom(&value) {
                    theme::set_scheme(ctx, scheme);
                }
                self.custom_accent = Some(value);
            }
        }
    }
}

impl Item {
    pub fn enabled_command(&self, query: &Command) -> bool {
        match self {
            Self::Entry {
                command, enabled, ..
            } => *enabled && command == query,
            Self::Menu { items, .. } => items.iter().any(|item| item.enabled_command(query)),
            Self::Separator => false,
        }
    }

    pub fn draw(&self, ui: &mut egui::Ui, selected: &mut Vec<Command>) {
        match self {
            Self::Entry {
                title,
                command,
                enabled,
                key,
                checked,
            } => {
                // Choices such as Light or Dark show as radio buttons, so the titles line up
                // whichever one is selected.
                if let (Some(yes), None) = (checked, key) {
                    let radio = egui::RadioButton::new(*yes, ui_text(title));
                    if ui.add_enabled(*enabled, radio).clicked() {
                        selected.push(command.clone());
                        ui.close_kind(egui::UiKind::Menu);
                    }
                    return;
                }
                let label = match checked {
                    Some(true) => format!("• {}", ui_text(title)),
                    _ => ui_text(title),
                };
                let mut button = egui::Button::new(label);
                if let Some(key) = key {
                    button = button.shortcut_text(format!(
                        "{}{}",
                        if cfg!(target_os = "macos") {
                            "⌘"
                        } else {
                            "Ctrl+"
                        },
                        key
                    ));
                }
                if ui.add_enabled(*enabled, button).clicked() {
                    selected.push(command.clone());
                    ui.close_kind(egui::UiKind::Menu);
                }
            }
            Self::Menu { title, items } => {
                ui.add_enabled_ui(!items.is_empty(), |ui| {
                    ui.menu_button(ui_text(title), |ui| {
                        for item in items {
                            item.draw(ui, selected);
                        }
                    });
                });
            }
            Self::Separator => {
                ui.separator();
            }
        }
    }
}
