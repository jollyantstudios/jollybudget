//! Jolly Budget's desktop shell, drawn with egui.
//!
//! [`ObApp`] owns window state, open dialogs, and sync workers. A loaded
//! `ob_app::Session` supplies budget views and handles edits. Screen modules emit
//! actions while drawing, and this shell dispatches them after drawing. Native
//! menus and document-open events feed the same application state.
//!
//! Run with a budget path, or open one from the File menu:
//!
//! ```text
//! cargo run -p ob-desktop --release -- "~/Dropbox/YNAB/My Budget~1234ABCD.ynab4"
//! cargo run -p ob-desktop --release -- BUDGET --account Checking   # start on a register
//! cargo run -p ob-desktop --release -- BUDGET --import statement.ofx  # import a bank file
//! cargo run -p ob-desktop --release -- statement.ofx    # import into the last budget opened
//! ```

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use crate::locale::{message, tr};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Layout, RichText};
use egui_extras::{Column, TableBuilder};
use ob_app::{DateFormat, ImportFile, ImportKind, Session, Sidebar};
use ob_format::{
    DeviceIdentity, NewAccount, NewScheduled, NewScheduledTransfer, NewTransaction, NewTransfer,
};
use ob_model::{Date, Money, Month};

mod access;
mod budget;
mod cloud;
mod export;
mod getting_started;
mod help;
mod locale;
#[cfg(target_os = "macos")]
mod macos_documents;
mod memo;
mod menu;
mod mirror;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native_menu;
mod payees;
mod properties;
mod register;
mod reports;
mod setup;
mod sidebar;
mod sync_badge;
mod theme;
mod versions;
mod wifi;

const COLOR_SCHEME_KEY: &str = "color_scheme_v1";
/// Light, Dark or High Contrast, saved apart from the accent and from budget data.
const APPEARANCE_MODE_KEY: &str = "appearance_mode_v1";
const SKIP_IMPORT_GUIDE_KEY: &str = "skip_import_guide";
const AUTOCOMPLETE_KEY: &str = "payee_autocomplete";
const LAST_BUDGET_KEY: &str = "last_budget";
const RECENT_BUDGETS_KEY: &str = "recent_budgets";
const MAX_RECENT_BUDGETS: usize = 10;

fn remember_budget(recent: &mut Vec<PathBuf>, path: PathBuf) {
    recent.retain(|entry| entry != &path);
    recent.insert(0, path);
    recent.truncate(MAX_RECENT_BUDGETS);
}

const APP_NAME: &str = "Jolly Budget";
#[cfg(target_os = "macos")]
const APP_ICON: &[u8] = include_bytes!("../assets/jolly-budget-macos.png");
#[cfg(not(target_os = "macos"))]
const APP_ICON: &[u8] = include_bytes!("../assets/jolly-budget.png");

fn main() -> eframe::Result {
    // AppKit uses the process name for the first menu, including unbundled runs.
    // Set it before winit initializes NSApplication.
    #[cfg(target_os = "macos")]
    objc2_foundation::NSProcessInfo::processInfo()
        .setProcessName(&objc2_foundation::NSString::from_str(APP_NAME));
    #[cfg(target_os = "macos")]
    macos_documents::register();

    let mut args = std::env::args_os().skip(1);
    let (mut arg, mut start_account, mut import) = (None, None, None);
    while let Some(a) = args.next() {
        if a == "--account" {
            start_account = args.next().map(|s| s.to_string_lossy().into_owned());
        } else if a == "--import" {
            import = args.next().map(PathBuf::from);
        } else {
            let p = PathBuf::from(a);
            // A bank file opened with the app is imported into the last budget, as YNAB 4 does.
            let bank = p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                ["ofx", "qfx", "qif", "csv"].contains(&e.to_ascii_lowercase().as_str())
            });
            if bank {
                import = Some(p);
            } else {
                arg = Some(p);
            }
        }
    }
    let icon = eframe::icon_data::from_png_bytes(APP_ICON).expect("valid Jolly Budget icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("jolly-budget")
            .with_title(APP_NAME)
            .with_icon(icon.clone())
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            let scheme = cc
                .storage
                .and_then(|storage| storage.get_string(COLOR_SCHEME_KEY))
                .map(|value| theme::ColorScheme::from_saved(&value))
                .unwrap_or_default();
            let mode = cc
                .storage
                .and_then(|s| s.get_string(APPEARANCE_MODE_KEY))
                .map(|value| theme::Mode::from_saved(&value))
                .unwrap_or_default();
            theme::apply(&cc.egui_ctx, scheme);
            theme::set_mode(&cc.egui_ctx, mode, scheme);
            let last = cc
                .storage
                .and_then(|s| s.get_string(LAST_BUDGET_KEY))
                .map(PathBuf::from);
            let mut app = ObApp::new();
            app.brand_icon = Some(cc.egui_ctx.load_texture(
                APP_NAME,
                egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                ),
                egui::TextureOptions::LINEAR,
            ));
            if let Some(storage) = cc.storage {
                app.recent_budgets =
                    eframe::get_value(storage, RECENT_BUDGETS_KEY).unwrap_or_default();
            }
            app.color_scheme = scheme;
            app.mode = mode;
            let system_locale = locale::system_regional_locale();
            app.time_24 = system_locale
                .split_once('_')
                .is_some_and(|(_, region)| !matches!(region, "US" | "CA" | "AU" | "NZ" | "PH"));
            if let Some(storage) = cc.storage {
                if let Some(value) = storage.get_string("time_24") {
                    app.time_24 = value == "true";
                }
                app.language_override = storage
                    .get_string("language")
                    .filter(|code| code != "system")
                    .map(|code| locale::Language::from_code(&code));
            }
            locale::set_language(
                app.language_override
                    .unwrap_or_else(locale::system_language),
            );
            if let Some(path) = arg.or(last) {
                app.open(path);
            }
            app.skip_import_guide = cc
                .storage
                .and_then(|storage| storage.get_string(SKIP_IMPORT_GUIDE_KEY))
                .as_deref()
                == Some("true");
            if let Some(saved) = cc
                .storage
                .and_then(|storage| storage.get_string(AUTOCOMPLETE_KEY))
            {
                app.autocomplete = payees::Autocomplete::from_saved(&saved);
            }
            if let (Some(name), Some(s)) = (start_account, &app.session) {
                let side = s.sidebar();
                let found = side
                    .budget_accounts
                    .iter()
                    .chain(&side.off_budget_accounts)
                    .chain(&side.closed_accounts)
                    .find(|a| a.name.eq_ignore_ascii_case(&name))
                    .map(|a| a.id.clone());
                match found {
                    Some(id) => app.view = View::Register(Some(id)),
                    None => app.error(format!("No account named {name:?}.")),
                }
            }
            if let Some(file) = import {
                let account = match &app.view {
                    View::Register(a) => a.clone(),
                    View::Budget | View::Reports => None,
                };
                app.start_import(&file, account);
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            {
                app.native_menu = native_menu::NativeMenu::new(cc);
            }
            Ok(Box::new(app))
        }),
    )
}

/// Today in the computer's own time zone: YNAB 4 enters scheduled transactions by local date.
fn today() -> Date {
    let d = chrono::Local::now().date_naive();
    use chrono::Datelike;
    Date::new(d.year(), d.month() as u8, d.day() as u8).expect("a valid date")
}

#[derive(Debug, Clone, PartialEq)]
enum View {
    Budget,
    Reports,
    /// One account's register, or all accounts'.
    Register(Option<String>),
}

/// Something the user asked for while the frame was drawn; applied after drawing.
enum Action {
    Open(PathBuf),
    SetBudgeted(Month, String, Money),
    SetMonthNote(Month, String),
    QuickBudget(Month, String, ob_engine::QuickBudgetPreset),
    QuickBudgetEmpty(Month, ob_engine::QuickBudgetPreset),
    MoveBudgeted(Month, String, String, Money),
    CoverOverspending(Month, String, String),
    SetArrow(Month, String, bool),
    ToggleCleared(String),
    ApproveMany(Vec<String>),
    SetCleared(Vec<String>, bool),
    /// Sets (or with `None` removes) the flag on these transactions.
    SetFlag(Vec<String>, Option<String>),
    DeleteMany(Vec<String>),
    Add(NewTransaction, bool),
    EditTransaction(String, ob_format::TransactionChanges),
    AddTransfer(NewTransfer),
    AddAccount(NewAccount),
    SetAccountClosed(String, bool),
    EditAccount(String, ob_format::AccountChange),
    RenamePayee(String, String),
    MergePayees(String, Vec<String>, Option<String>),
    SetPayeeEnabled(String, bool),
    SetPayeeCategory(String, Option<String>),
    SetPayeeRules(String, Vec<ob_format::PayeeRule>),
    /// Combine the payees this payee's rename rules match into it.
    RenameExistingPayees(String),
    /// Rename like payees: (payee, rule operator, rule text, new name).
    RenameLikePayees(String, String, String, String),
    /// Open Payee Settings, on the payee with this name if there is one.
    OpenPayeeSettings(Option<String>),
    /// Show every account's transactions with this payee.
    ShowPayeeTransactions(String),
    /// Set the category of these transactions (`None` removes it).
    Categorize(Vec<String>, Option<String>),
    MoveToAccount(Vec<String>, String),
    Match(String, String),
    Unmatch(String),
    MoveToScheduler(String),
    /// Bring back the transactions deleted last, as YNAB 4's Undo does.
    UndoDelete,
    Reconcile(String, Date, Money),
    AddScheduled(NewScheduled),
    AddMasterCategory(String),
    AddCategory(String, String),
    /// Rename (Some name) and/or set the note (Some(None) clears it) of a category or master.
    EditCategory(String, Option<String>, Option<Option<String>>),
    DeleteCategory(String, String),
    SwapCategories(String, String),
    MoveCategory(String, String),
    SwapMasters(String, String),
    SwapAccounts(String, String),
    ChangeTransferAccount(String, String),
    SetCategoryHidden(String, bool),
    AddScheduledTransfer(NewScheduledTransfer),
    DeleteScheduled(String),
    EditScheduled(String, ob_format::ScheduledChanges),
    /// Choose a bank file to import, suggesting this account.
    PickImport(Option<String>),
    RunImport,
    CancelImport,
    CloseImportResult,
}

struct ImportGuide {
    account: Option<String>,
    skip_next_time: bool,
}

/// The import dialog: a bank file read, waiting for the user to say where each of its accounts
/// goes. Like YNAB 4's, it takes one account in the file at a time.
struct ImportDialog {
    file_name: String,
    file: ImportFile,
    /// Date formats that read every date (QIF and CSV); the user picks one if there are several.
    formats: Vec<DateFormat>,
    format: Option<DateFormat>,
    /// The account in the file being imported now.
    step: usize,
    /// The budget account for each account in the file.
    targets: Vec<Option<String>>,
    /// Whether each target came from a remembered OFX account.
    remembered: Vec<bool>,
    /// Each budget account's start date (its first transaction).
    starts: std::collections::HashMap<String, Date>,
    include_before_start: bool,
    import_memos: bool,
    swap_payee_memo: bool,
    /// The results so far, shown when the last account is done.
    results: Vec<(String, String)>,
}

/// YNAB 4's "Import successful" message: (heading, lines) for each account imported.
struct ImportResult(Vec<(String, String)>);

type DiskPoll = Receiver<Result<ob_format::LoadedBudget, ob_format::Error>>;

struct ObApp {
    brand_icon: Option<egui::TextureHandle>,
    properties: Option<properties::Properties>,
    budget_chooser: bool,
    budget_setup: Option<setup::Setup>,
    getting_started_offer: bool,
    getting_started: Option<getting_started::Tour>,
    backup_list: versions::BackupList,
    load_version: Option<versions::LoadVersion>,
    fresh_start: Option<versions::FreshStart>,
    time_24: bool,
    language_override: Option<locale::Language>,
    color_scheme: theme::ColorScheme,
    mode: theme::Mode,
    custom_accent: Option<String>,
    session: Option<Session>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    native_menu: Option<native_menu::NativeMenu>,
    window_title: String,
    wifi_pairing: Option<wifi::Pairing>,
    cloud_sync: bool,
    cloud_poll: Option<DiskPoll>,
    folder_sync_error: Option<String>,
    /// Dropbox and Google Drive budgets synced through their web APIs.
    cloud: cloud::CloudState,
    next_cloud_poll: Instant,
    device: Option<DeviceIdentity>,
    view: View,
    month: Month,
    status: Option<(bool, String)>,
    /// When `status` was set.
    status_since: std::time::Instant,
    /// Budgeted amounts being typed, by category ID.
    budget: budget::BudgetState,
    reports: reports::ReportsState,
    /// Register rows and other views of the open budget, until it changes.
    memo: memo::Memo,
    register: register::RegisterState,
    sidebar: sidebar::SidebarState,
    last_path: Option<PathBuf>,
    recent_budgets: Vec<PathBuf>,
    import: Option<ImportDialog>,
    import_guide: Option<ImportGuide>,
    skip_import_guide: bool,
    /// "Autocomplete (all payees)" in Payee Settings.
    autocomplete: payees::Autocomplete,
    import_result: Option<ImportResult>,
    payee_settings: Option<payees::PayeeSettings>,
    /// The transactions deleted last, for Undo.
    undo_delete: Option<Vec<String>>,
}

/// "Transactions updated: 3", or that there was nothing to change.
fn changed_count(count: usize) -> String {
    if count == 0 {
        tr("Nothing to change.").to_owned()
    } else {
        message("Transactions updated: {0}", &[&count.to_string()])
    }
}

/// "Budgeted 25.00 in June 2026."
fn budgeted_message(amount: Money, month: Month) -> String {
    message(
        "Budgeted {0} in {1}.",
        &[&amount.to_string(), &locale::month_year_raw(month, false)],
    )
}

impl ObApp {
    fn new() -> Self {
        let mut app = ObApp {
            brand_icon: None,
            properties: None,
            budget_chooser: false,
            budget_setup: None,
            getting_started_offer: false,
            getting_started: None,
            backup_list: Default::default(),
            load_version: None,
            fresh_start: None,
            time_24: false,
            language_override: None,
            color_scheme: Default::default(),
            mode: Default::default(),
            custom_accent: None,
            session: None,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_menu: None,
            window_title: APP_NAME.to_owned(),
            wifi_pairing: None,
            cloud_sync: false,
            cloud_poll: None,
            folder_sync_error: None,
            cloud: Default::default(),
            next_cloud_poll: Instant::now(),
            device: None,
            view: View::Budget,
            month: today().month_of(),
            status: None,
            status_since: std::time::Instant::now(),
            budget: Default::default(),
            reports: Default::default(),
            memo: Default::default(),
            register: Default::default(),
            sidebar: Default::default(),
            last_path: None,
            recent_budgets: Vec::new(),
            import: None,
            import_guide: None,
            skip_import_guide: false,
            autocomplete: Default::default(),
            import_result: None,
            payee_settings: None,
            undo_delete: None,
        };
        match ob_app::identity::load_or_create() {
            Ok((device, _, _)) => app.device = Some(device),
            Err(e) => app.error(format!("Can't set up this computer's identity: {e:#}")),
        }
        app
    }

    fn info(&mut self, msg: impl Into<String>) {
        self.status = Some((false, msg.into()));
        self.status_since = std::time::Instant::now();
    }

    fn error(&mut self, msg: impl Into<String>) {
        self.status = Some((true, msg.into()));
        self.status_since = std::time::Instant::now();
    }

    /// YNAB 4 has no status bar, so it shows only while there is something to say: an error,
    /// a message from the last few seconds, Undo, or cloud sync at work.
    fn status_bar_needed(&self) -> bool {
        const SHOWN_FOR: std::time::Duration = std::time::Duration::from_secs(8);
        match &self.status {
            Some((true, _)) => return true,
            Some((false, _)) if self.status_since.elapsed() < SHOWN_FOR => return true,
            _ => {}
        }
        self.undo_delete.is_some() || self.cloud.busy() || self.cloud.read_only.is_some()
    }

    fn open(&mut self, path: PathBuf) {
        if self.wifi_pairing.is_some() {
            self.error(tr("End Wi-Fi pairing before opening another budget."));
            return;
        }
        let Some(device) = self.device.clone() else {
            return;
        };
        let path = match dropbox_write_path(&path) {
            Ok(path) => path,
            Err(error) => {
                self.error(format!("{error:#}"));
                return;
            }
        };
        match Session::open(&path, device) {
            Ok(mut s) => {
                self.sidebar.closed_collapsed = true;
                self.getting_started_offer = false;
                self.getting_started = None;
                let today = today();
                // YNAB 4 enters scheduled transactions that have come due when it opens a budget.
                let scheduled = match s.enter_due_scheduled(today) {
                    Ok(r) if !r.entered.is_empty() => Some(locale::message(
                        "Entered scheduled transactions ({0}). They’re waiting for approval.",
                        &[&r.entered.len().to_string()],
                    )),
                    Ok(_) => None,
                    Err(e) => Some(locale::message(
                        "Could not enter scheduled transactions: {0}",
                        &[&format!("{e:#}")],
                    )),
                };
                // Chosen after the due schedules are entered, so a month they fill counts, as
                // in YNAB 4 (it opened Test 51 on December, which only they had reached).
                self.month = s.default_month(today);
                let mut msg = locale::message("Opened {0}.", &[&s.name()]);
                if let Some(scheduled) = scheduled {
                    msg.push(' ');
                    msg.push_str(&scheduled);
                }
                self.properties = None;
                self.load_version = None;
                self.fresh_start = None;
                self.backup_list.forget();
                // YNAB 4 keeps backups in the package; this computer adds one when the budget
                // changed since the newest, off the UI thread.
                {
                    let (package, device) = (s.path().to_owned(), s.device().clone());
                    std::thread::spawn(move || {
                        if let Err(error) = ob_format::write_backup(&package, &device) {
                            eprintln!("Could not back up {}: {error:#}", package.display());
                        }
                    });
                }
                self.payee_settings = None;
                self.undo_delete = None;
                self.cloud_sync = in_synced_folder(&path);
                self.cloud_poll = None;
                self.folder_sync_error = None;
                let opened = s
                    .path()
                    .canonicalize()
                    .unwrap_or_else(|_| s.path().to_owned());
                remember_budget(&mut self.recent_budgets, opened.clone());
                self.cloud.opened(&opened);
                self.session = Some(s);
                self.reports.worth_selection = None;
                self.view = View::Budget;
                self.budget = Default::default();
                self.register = Default::default();
                self.last_path = Some(opened);
                self.info(msg);
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    fn apply(&mut self, action: Action) {
        if let Action::Open(p) = action {
            self.open(p);
            return;
        }
        if let Action::PickImport(account) = action {
            if self.skip_import_guide {
                self.pick_import(account);
            } else if self.session.is_some() {
                self.import_guide = Some(ImportGuide {
                    account,
                    skip_next_time: false,
                });
            }
            return;
        }
        if let Action::CancelImport = action {
            self.import = None;
            return;
        }
        if let Action::OpenPayeeSettings(name) = &action {
            let id = name.as_ref().and_then(|name| {
                self.session.as_ref().and_then(|s| {
                    s.payee_settings()
                        .into_iter()
                        .find(|p| &p.name == name)
                        .map(|p| p.id)
                })
            });
            self.payee_settings = Some(match id {
                Some(id) => payees::PayeeSettings::for_payee(id),
                None => Default::default(),
            });
            return;
        }
        if let Action::ShowPayeeTransactions(name) = &action {
            self.payee_settings = None;
            self.view = View::Register(None);
            self.register.search = name.clone();
            return;
        }
        if let Action::CloseImportResult = action {
            self.import_result = None;
            return;
        }
        if let Action::RunImport = action {
            self.run_import();
            return;
        }
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let result: anyhow::Result<String> = match action {
            Action::Open(_)
            | Action::OpenPayeeSettings(_)
            | Action::ShowPayeeTransactions(_)
            | Action::PickImport(_)
            | Action::RunImport
            | Action::CancelImport
            | Action::CloseImportResult => {
                unreachable!()
            }
            Action::SetMonthNote(month, note) => s
                .edit(|editor| Ok(editor.set_month_note(month, &note)?))
                .map(|()| tr("Month note saved.").into()),
            Action::SetBudgeted(m, cat, amount) => s
                .set_budgeted(m, &cat, amount)
                .map(|()| budgeted_message(amount, m)),
            Action::QuickBudgetEmpty(month, preset) => {
                s.quick_budget_empty(month, preset).map(|count| {
                    crate::locale::message("Updated {0} empty allocations.", &[&count.to_string()])
                })
            }
            Action::QuickBudget(month, category, preset) => {
                s.edit(|editor| {
                    let amount = preset
                        .amount(&editor.budget()?, month, &category)
                        .ok_or_else(|| anyhow::anyhow!("Net spending is out of range."))?;
                    editor.set_budgeted(month, &category, amount)?;
                    Ok(amount)
                })
                .map(|amount| budgeted_message(amount, month))
            }
            Action::CoverOverspending(month, source, target) => {
                match s.edit(|editor| ob_app::cover_overspending(editor, month, &source, &target)) {
                    Ok(amount) => {
                        self.budget.money_move = None;
                        Ok(message("Covered {0} from another category.", &[&amount.to_string()]))
                    }
                    Err(error) => {
                        if let Some(draft) = &mut self.budget.money_move {
                            draft.error = Some(format!("{error:#}"));
                        }
                        Err(error)
                    }
                }
            }
            Action::MoveBudgeted(month, source, target, amount) => {
                match s.move_budgeted(month, &source, &target, amount) {
                    Ok(()) => {
                        self.budget.money_move = None;
                        Ok(message("Moved {0} between categories.", &[&amount.to_string()]))
                    }
                    Err(error) => {
                        if let Some(draft) = &mut self.budget.money_move {
                            draft.error = Some(format!("{error:#}"));
                        }
                        Err(error)
                    }
                }
            }
            Action::SetArrow(m, cat, on) => s.set_arrow(m, &cat, on).map(|()| {
                if on {
                    tr("Overspending will carry forward in this category.").into()
                } else {
                    tr("Overspending will come out of next month’s Available to Budget.").into()
                }
            }),
            Action::ToggleCleared(id) => s.toggle_cleared(&id).map(|()| String::new()),
            Action::ApproveMany(ids) => s.approve_many(&ids).map(|()| {
                message("Transactions approved: {0}", &[&ids.len().to_string()])
            }),
            Action::SetCleared(ids, on) => s.set_cleared_many(&ids, on).map(|n| {
                changed_count(n)
            }),
            Action::SetFlag(ids, flag) => s.set_flag_many(&ids, flag.as_deref()).map(changed_count),
            Action::DeleteMany(ids) => s.delete_many(&ids).map(|()| {
                let msg = message("Transactions deleted: {0}", &[&ids.len().to_string()]);
                self.undo_delete = Some(ids);
                msg
            }),
            Action::UndoDelete => match &self.undo_delete {
                Some(ids) => {
                    let count = ids.len();
                    s.restore_many(ids).map(|()| {
                        self.undo_delete = None;
                        message("Transactions restored: {0}", &[&count.to_string()])
                    })
                }
                None => Ok(String::new()),
            },
            Action::EditAccount(id, change) => s
                .edit_account(&id, change)
                .map(|()| tr("Account saved.").into()),
            Action::RenamePayee(id, name) => s
                .rename_payee(&id, &name)
                .map(|()| crate::locale::message("Renamed to {0}.", &[&name])),
            Action::MergePayees(keep, merged, name) => s
                .merge_payees(&keep, &merged, name.as_deref())
                .map(|()| message("Combined {0} payees.", &[&(merged.len() + 1).to_string()])),
            Action::SetPayeeEnabled(id, on) => s
                .set_payee_enabled(&id, on)
                .map(|()| tr("Payee saved.").into()),
            Action::SetPayeeCategory(id, category) => s
                .set_payee_category(&id, category.as_deref())
                .map(|()| tr("Payee saved.").into()),
            Action::SetPayeeRules(id, rules) => s
                .set_payee_rules(&id, &rules)
                .map(|()| tr("Rename rules saved.").into()),
            Action::RenameExistingPayees(id) => s.rename_existing_payees(&id).map(|n| match n {
                0 => tr("No other payee matches these rules.").into(),
                n => message("Combined {0} payees.", &[&(n + 1).to_string()]),
            }),
            Action::RenameLikePayees(from, operator, operand, name) => match s
                .rename_like_payees(&from, &operator, &operand, &name)
            {
                Ok(_) => {
                    self.register.rename_like = None;
                    Ok(message("Renamed to {0}.", &[&name]))
                }
                Err(error) => {
                    if let Some(form) = &mut self.register.rename_like {
                        form.error = Some(format!("{error:#}"));
                    }
                    Err(error)
                }
            },
            Action::Categorize(ids, category) => {
                s.categorize_many(&ids, category.as_deref()).map(|n| match n {
                    0 => tr("Nothing to change.").into(),
                    1 => tr("Category changed.").into(),
                    n => message("Changed the category of {0} transactions.", &[&n.to_string()]),
                })
            }
            Action::MoveToAccount(ids, account) => {
                s.move_transactions(&ids, &account).map(|r| {
                    let moved = match r.moved {
                        0 => tr("Nothing was moved.").to_owned(),
                        1 => tr("Moved 1 transaction.").to_owned(),
                        n => message("Moved {0} transactions.", &[&n.to_string()]),
                    };
                    if r.skipped == 0 {
                        moved
                    } else {
                        format!(
                            "{moved} {}",
                            message(
                                "{0} left where they were (reconciled, or a transfer that can't move there).",
                                &[&r.skipped.to_string()],
                            )
                        )
                    }
                })
            }
            Action::Match(a, b) => {
                let result = s.match_transactions(&a, &b);
                if let Ok(id) = &result {
                    self.register.selected = std::iter::once(id.clone()).collect();
                }
                result.map(|_| tr("Matched. Approve it to accept the match.").into())
            }
            Action::Unmatch(id) => {
                let result = s.unmatch_transaction(&id);
                if let Ok(user) = &result {
                    self.register.selected = [id.clone(), user.clone()].into_iter().collect();
                }
                result.map(|_| tr("Unmatched.").into())
            }
            Action::MoveToScheduler(id) => s.move_to_scheduler(&id).map(|_| {
                self.register.selected.remove(&id);
                self.register.show_scheduled = true;
                tr("Moved to Scheduled Transactions.").into()
            }),
            Action::EditTransaction(id, changes) => match s.edit_transaction(&id, changes) {
                Ok(()) => {
                    self.register.edit = None;
                    Ok(tr("Transaction saved.").into())
                }
                Err(error) => {
                    if let Some(draft) = &mut self.register.edit {
                        draft.error = Some(format!("{error:#}"));
                    }
                    Err(error)
                }
            },
            Action::Add(tx, add_another) => match s.add_transaction(tx) {
                Ok(_) => {
                    self.register.finish_entry(add_another);
                    Ok(tr("Transaction added.").into())
                }
                Err(error) => {
                    if let Some(entry) = &mut self.register.entry {
                        entry.error = Some(format!("{error:#}"));
                    }
                    Err(error)
                }
            },
            Action::AddTransfer(t) => s.add_transfer(t).map(|_| tr("Transaction added.").into()),
            Action::AddScheduled(t) => s.add_scheduled(t).map(|_| tr("Scheduled transaction saved.").into()),
            Action::AddCategory(master, name) => s
                .add_category(&master, &name)
                .map(|_| crate::locale::message("Added {0}.", &[&name])),
            Action::EditCategory(id, name, note) => s
                .edit_category(&id, name.as_deref(), note.as_ref().map(|n| n.as_deref()))
                .map(|()| tr("Category saved.").into()),
            Action::SetCategoryHidden(id, hidden) => s
                .edit(|editor| Ok(editor.set_category_hidden(&id, hidden)?))
                .map(|()| {
                    tr(if hidden {
                        "Category hidden."
                    } else {
                        "Category restored."
                    })
                    .into()
                }),
            Action::MoveCategory(id, master) => s
                .edit(|editor| Ok(editor.move_category_to_group(&id, &master)?))
                .map(|()| tr("Category moved.").into()),
            Action::SwapMasters(id, neighbor) => s
                .edit(|editor| Ok(editor.swap_master_categories(&id, &neighbor)?))
                .map(|()| tr("Category group moved.").into()),
            Action::SwapAccounts(id, neighbor) => s
                .edit(|editor| Ok(editor.swap_accounts(&id, &neighbor)?))
                .map(|()| tr("Account moved.").into()),
            Action::ChangeTransferAccount(id, account) => {
                match s.edit(|editor| Ok(editor.change_transfer_account(&id, &account)?)) {
                    Ok(()) => {
                        self.register.edit = None;
                        Ok(tr("Transfer updated.").into())
                    }
                    Err(error) => {
                        if let Some(draft) = &mut self.register.edit {
                            draft.error = Some(format!("{error:#}"));
                        }
                        Err(error)
                    }
                }
            }
            Action::SwapCategories(id, neighbor) => s
                .edit(|editor| Ok(editor.swap_categories(&id, &neighbor)?))
                .map(|()| tr("Category moved.").into()),
            Action::DeleteCategory(id, name) => s
                .delete_category(&id)
                .map(|()| crate::locale::message("Deleted {0}.", &[&name])),
            Action::AddMasterCategory(name) => s
                .add_master_category(&name)
                .map(|_| crate::locale::message("Added {0}.", &[&name])),
            Action::AddScheduledTransfer(t) => s
                .add_scheduled_transfer(t)
                .map(|_| tr("Scheduled transaction saved.").into()),
            Action::EditScheduled(id, changes) => s
                .edit_scheduled(&id, changes)
                .map(|()| tr("Scheduled transaction saved.").into()),
            Action::DeleteScheduled(id) => s
                .delete_scheduled(&id)
                .map(|()| tr("Scheduled transaction deleted.").into()),
            Action::SetAccountClosed(id, closed) => s.set_account_closed(&id, closed).map(|()| {
                if closed {
                    self.sidebar.closed_collapsed = false;
                    tr("Account closed.").into()
                } else {
                    self.sidebar.budget_collapsed = false;
                    self.sidebar.off_budget_collapsed = false;
                    tr("Account reopened.").into()
                }
            }),
            Action::AddAccount(a) => {
                let name = a.name.clone();
                let on_budget = a.on_budget;
                match s.add_account(a) {
                    Ok(id) => {
                        self.view = View::Register(Some(id));
                        if on_budget {
                            if let Some(tour) = &mut self.getting_started {
                                tour.account_added();
                            }
                        }
                        Ok(crate::locale::message("Added {0}.", &[&name]))
                    }
                    Err(e) => Err(e),
                }
            }
            Action::Reconcile(account, date, balance) => {
                let f = s.formats();
                s.reconcile(&account, date, balance).map(|r| {
                    let mut msg = message(
                        "Reconciled transactions: {0}. Reconciled up to {1}.",
                        &[&r.reconciled.to_string(), &f.date(date)],
                    );
                    if r.adjustment.is_some() {
                        msg.push(' ');
                        msg.push_str(tr("A balance adjustment was added for the difference."));
                    }
                    msg
                })
            }
        };
        self.cloud.edited();
        match result {
            Ok(msg) if msg.is_empty() => self.status = None,
            Ok(msg) => self.info(msg),
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    /// Asks for a bank file and opens the import dialog for it, as YNAB 4's Import button does.
    fn show_getting_started(&mut self, ui: &mut egui::Ui) {
        use getting_started::{Outcome, Target};
        let (Some(tour), Some(session)) = (&mut self.getting_started, &self.session) else {
            return;
        };
        let sidebar = self.memo.get(session.revision(), (), || session.sidebar());
        let account = sidebar.budget_accounts.first();
        match tour.show(ui, account.is_some()) {
            Outcome::Keep => {}
            Outcome::Close => {
                self.getting_started = None;
            }
            Outcome::Navigate(Target::Budget) => self.view = View::Budget,
            Outcome::Navigate(Target::Account) => {
                self.view = View::Register(account.map(|account| account.id.clone()));
            }
            Outcome::Navigate(Target::AddAccount) => {
                self.sidebar.begin_add_account(today(), &session.formats());
                ui.ctx().request_repaint();
            }
        }
    }

    fn show_import_guide(&mut self, ctx: &egui::Context) {
        let Some(guide) = &mut self.import_guide else {
            return;
        };
        let mut choose = false;
        let mut cancel = false;
        let modal = crate::theme::modal(ctx, egui::Id::unique("import_guide")).show(ctx, |ui| {
            ui.set_width(390.0);
            theme::overlay_heading(ui, tr("Import transactions"));
            ui.label(tr(
                "Download a statement from your bank or credit card provider.",
            ));
            ui.add_space(8.0);
            ui.strong("OFX or QFX");
            ui.label(
                egui::RichText::new(tr("Recommended when your bank offers either format.")).weak(),
            );
            ui.add_space(4.0);
            ui.strong("QIF or CSV");
            ui.label(
                egui::RichText::new(tr(
                    "Choose an account and check the date format in the import preview.",
                ))
                .weak(),
            );
            ui.add_space(10.0);
            ui.checkbox(&mut guide.skip_next_time, tr("Skip this guide next time"));
            ui.separator();
            theme::dialog_footer(ui, |ui| {
                choose = ui
                    .add(theme::primary_button(ui, tr("Choose statement…")))
                    .clicked();
                cancel = ui.add(theme::secondary_button(tr("Cancel"))).clicked();
            });
        });
        if choose {
            self.skip_import_guide = guide.skip_next_time;
            let account = guide.account.take();
            self.import_guide = None;
            self.pick_import(account);
        } else if cancel || modal.should_close() {
            self.import_guide = None;
        }
    }

    fn pick_import(&mut self, account: Option<String>) {
        if self.session.is_none() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title(locale::plain("Import transactions from a bank file"))
            .add_filter(
                "Bank files (OFX, QFX, QIF, CSV)",
                &["ofx", "qfx", "qif", "csv", "txt"],
            )
            .add_filter("All files", &["*"])
            .pick_file()
        else {
            return;
        };
        self.start_import(&path, account);
    }

    /// Opens the import dialog for a bank file.
    fn start_import(&mut self, path: &std::path::Path, account: Option<String>) {
        let Some(s) = &self.session else {
            return self.error(tr("Open a budget before importing a bank file."));
        };
        let file = match Session::read_import_file(path) {
            Ok(f) => f,
            Err(e) => return self.error(format!(
                "{} {e:#}",
                message("Could not read {0}.", &[&path.display().to_string()])
            )),
        };
        if file.accounts.iter().all(|a| a.transactions.is_empty()) {
            return self.error(message(
                "No transactions to import in {0}.",
                &[&path.display().to_string()],
            ));
        }
        let formats = file.date_formats();
        if file.kind != ImportKind::Ofx && formats.is_empty() {
            return self.error(tr("Jolly Budget can’t read the dates in this file. Use MM/DD/YYYY, DD/MM/YYYY or YYYY/MM/DD."));
        }
        let mapped: Vec<Option<String>> =
            file.accounts.iter().map(|a| s.mapped_account(a)).collect();
        let remembered = mapped.iter().map(Option::is_some).collect();
        // Like YNAB 4: the account being viewed, else the first one.
        let side = s.sidebar();
        let fallback = account.or_else(|| side.budget_accounts.first().map(|a| a.id.clone()));
        let targets = mapped
            .into_iter()
            .map(|m| m.or_else(|| fallback.clone()))
            .collect();
        self.import = Some(ImportDialog {
            file_name: path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            format: formats.first().copied(),
            formats,
            file,
            step: 0,
            targets,
            remembered,
            starts: s.account_starts(),
            include_before_start: false,
            import_memos: true,
            swap_payee_memo: false,
            results: Vec::new(),
        });
    }

    /// Imports the dialog's current account, then moves on to the next one in the file.
    fn run_import(&mut self) {
        let (Some(s), Some(mut d)) = (self.session.as_mut(), self.import.take()) else {
            return;
        };
        if d.file.kind != ImportKind::Ofx && d.step == 0 {
            let Some(f) = d.format else { return };
            if let Err(e) = d.file.apply_date_format(f) {
                return self.error(format!("{e}"));
            }
        }
        let acct = &d.file.accounts[d.step];
        if let Some(target) = d.targets[d.step].clone() {
            let mut opts = ob_format::ImportOptions::into_account(target.clone());
            opts.import_memos = d.import_memos;
            opts.swap_payee_memo = d.swap_payee_memo;
            opts.include_before_start = d.include_before_start;
            match s.import(acct, &opts) {
                Ok(r) => {
                    let into = s
                        .sidebar()
                        .budget_accounts
                        .iter()
                        .chain(&s.sidebar().off_budget_accounts)
                        .find(|a| a.id == target)
                        .map_or(target.clone(), |a| a.name.clone());
                    let label = Session::import_label(acct, d.step, d.file.accounts.len());
                    d.results
                        .push((format!("{label} → {into}"), r.summary()));
                    self.view = View::Register(Some(target));
                }
                Err(e) => return self.error(message("Could not import: {0}", &[&format!("{e:#}")])),
            }
        }
        d.step += 1;
        if d.step < d.file.accounts.len() {
            d.include_before_start = false;
            d.starts = s.account_starts();
            self.import = Some(d);
        } else if !d.results.is_empty() {
            self.status = None;
            self.import_result = Some(ImportResult(d.results));
        }
    }

    fn begin_budget_setup(&mut self) {
        match setup::Setup::new() {
            Ok(setup) => self.budget_setup = Some(setup),
            Err(error) => self.error(format!("Could not read the starting categories: {error}")),
        }
    }

    fn show_budget_setup(&mut self, ui: &egui::Ui) {
        let Some(setup) = &mut self.budget_setup else {
            return;
        };
        match setup.show(ui) {
            setup::Outcome::Pending => return,
            setup::Outcome::Cancel => {
                self.budget_setup = None;
                return;
            }
            setup::Outcome::Create => {}
        }
        let Some(device) = self.device.clone() else {
            setup.error = Some(tr("Could not set up this computer’s budget identity.").into());
            return;
        };
        let Some(name) = setup.package_name() else {
            return;
        };
        let destination = setup.destination;
        let directory = if destination == setup::Destination::ICloud {
            let Some(directory) = ob_cloud::icloud::budget_directory() else {
                setup.error = Some(tr("The shared Jolly Budget iCloud folder isn’t available. Enable iCloud Drive on this Mac and open Jolly Budget on your iPhone or iPad with the same Apple Account.").into());
                return;
            };
            directory
        } else {
            let Some(directory) = rfd::FileDialog::new()
                .set_title(locale::plain("New Budget"))
                .pick_folder()
            else {
                return;
            };
            directory
        };
        let path = directory.join(name);
        if let Err(error) = ob_app::package::create_budget_with_categories(
            &path,
            &device,
            &setup.number_locale,
            &setup.date_locale,
            Some(&setup.currency),
            &setup.selected_categories(),
        ) {
            setup.error = Some(message(
                "Could not create the budget: {0}",
                &[&format!("{error:#}")],
            ));
            return;
        }
        self.budget_setup = None;
        // Open the local package before starting sign-in so cancellation and
        // upload errors leave the newly created budget available.
        self.open(path.clone());
        self.getting_started_offer = self.session.as_ref().is_some_and(|s| s.path() == path);
        ui.ctx().request_repaint();
        if let setup::Destination::Cloud(provider) = destination {
            self.cloud.start_upload(ui.ctx(), provider, path, device);
        }
    }

    fn restore_budget_zip(&mut self, actions: &mut Vec<Action>) {
        let Some(archive) = rfd::FileDialog::new()
            .set_title(locale::plain("Restore budget ZIP"))
            .add_filter("Budget ZIP", &["zip"])
            .pick_file()
        else {
            return;
        };
        let Some(directory) = rfd::FileDialog::new()
            .set_title(locale::plain("Choose where to restore the budget"))
            .pick_folder()
        else {
            return;
        };
        match export::restore_budget_zip(&archive, &directory) {
            Ok(path) => actions.push(Action::Open(path)),
            Err(error) => self.error(message(
                "Could not restore the budget ZIP: {0}",
                &[&format!("{error:#}")],
            )),
        }
    }

    fn export_budget_zip(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        let filename = session
            .path()
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Budget");
        let Some(destination) = rfd::FileDialog::new()
            .set_title(locale::plain("Export budget ZIP"))
            .add_filter("Budget ZIP", &["zip"])
            .set_file_name(format!("{filename}.zip"))
            .save_file()
        else {
            return;
        };
        match export::budget_zip(session.path(), &destination) {
            Ok(()) => self.info(message(
                "Exported to {0}.",
                &[&destination.display().to_string()],
            )),
            Err(error) => self.error(message("Could not export: {0}", &[&format!("{error:#}")])),
        }
    }

    /// YNAB 4's File → Export: the budget and register as CSV and each account as QIF, named
    /// as YNAB names them, into a folder the user picks.
    fn export_csv_qif(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        let Some(folder) = rfd::FileDialog::new()
            .set_title(locale::plain("Export budget and register"))
            .pick_folder()
        else {
            return;
        };
        let now = chrono::Local::now();
        use chrono::Timelike;
        let today = today();
        let stamp = ob_app::export_stamp(today, now.hour(), now.minute());
        let names = session.export_names(&stamp);
        let mut files = vec![
            (names.budget_csv, session.budget_csv(today.month_of())),
            (names.register_csv, session.register_csv()),
        ];
        for account in session.budget().live_accounts() {
            files.push((
                session.qif_name(&account.account_name, &stamp),
                session.account_qif(&account.header.entity_id),
            ));
        }
        let result: std::io::Result<()> = files
            .into_iter()
            .try_for_each(|(name, text)| std::fs::write(folder.join(name.replace('/', "-")), text));
        match result {
            Ok(()) => self.info(message("Exported to {0}.", &[&folder.display().to_string()])),
            Err(error) => self.error(message("Could not export: {0}", &[&error.to_string()])),
        }
    }

    fn custom_accent_dialog(&mut self, ctx: &egui::Context) {
        let Some(hex) = &mut self.custom_accent else {
            return;
        };
        let mut accepted = None;
        let mut cancel = false;
        let modal = crate::theme::modal(ctx, egui::Id::unique("custom_accent")).show(ctx, |ui| {
            ui.set_width(300.0);
            theme::overlay_heading(ui, tr("Custom accent"));
            ui.label(tr("Enter a six-digit hex color."));
            ui.add_space(4.0);
            let mut changed = false;
            ui.horizontal(|ui| {
                changed = crate::mirror::text_edit(
                    ui,
                    egui::TextEdit::singleline(hex).desired_width(160.0),
                )
                .changed();
            });
            let mut candidate = theme::ColorScheme::parse_custom(hex);
            let mut rgb = match candidate {
                Some(theme::ColorScheme::Custom(rgb)) => rgb,
                _ => [46, 154, 200],
            };
            let picked_color = ui.color_edit_button_srgb(&mut rgb).changed();
            if picked_color {
                let picked = theme::ColorScheme::Custom(rgb);
                *hex = picked.saved();
                candidate = Some(picked);
            }
            if changed || picked_color {
                theme::set_scheme(ctx, candidate.unwrap_or(self.color_scheme));
            }
            theme::dialog_footer(ui, |ui| {
                if ui
                    .add_enabled(candidate.is_some(), theme::primary_button(ui, tr("Apply")))
                    .clicked()
                {
                    accepted = candidate;
                }
                cancel = ui.add(theme::secondary_button(tr("Cancel"))).clicked();
            });
        });
        if let Some(scheme) = accepted {
            self.color_scheme = scheme;
            self.custom_accent = None;
        } else if cancel || modal.should_close() {
            theme::set_scheme(ctx, self.color_scheme);
            self.custom_accent = None;
        }
    }

    fn poll_cloud_budget(&mut self, ctx: &egui::Context) {
        if !self.cloud_sync {
            return;
        }
        ctx.request_repaint_after(Duration::from_secs(5));
        // Keep a draft based on the snapshot the user was looking at.
        if self.properties.is_some()
            || self.import.is_some()
            || self.register.entry.is_some()
            || self.register.edit.is_some()
            || self.register.reconcile.is_some()
            || self.budget.has_draft()
        {
            return;
        }
        if let Some(poll) = &self.cloud_poll {
            match poll.try_recv() {
                Ok(Ok(next)) => {
                    self.folder_sync_error = None;
                    if let Some(session) = &mut self.session {
                        if session.adopt_external_update(next) {
                            let message = if ob_cloud::icloud::contains(session.path()) {
                                "Budget refreshed from iCloud Drive."
                            } else {
                                "Budget refreshed from Dropbox."
                            };
                            self.info(tr(message));
                        }
                    }
                }
                Ok(Err(error)) => {
                    self.folder_sync_error = Some(locale::message(
                        "Check the sync status in the storage provider’s desktop app and make the complete budget available offline. Details: {0}",
                        &[&error.to_string()],
                    ));
                }
                Err(TryRecvError::Disconnected) => {}
                Err(TryRecvError::Empty) => return,
            }
            self.cloud_poll = None;
        }
        if Instant::now() < self.next_cloud_poll {
            return;
        }
        if let Some(session) = &self.session {
            let path = session.path().to_owned();
            let before = if self.folder_sync_error.is_none() {
                session.loaded().fingerprint.clone()
            } else {
                None
            };
            let (sender, receiver) = mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // Reading the whole budget every few seconds is wasteful when nothing arrived.
                if before.is_some() && ob_format::fingerprint(&path).ok() == before {
                    return;
                }
                let _ = sender.send(ob_format::open(path));
                ctx.request_repaint();
            });
            self.cloud_poll = Some(receiver);
            self.next_cloud_poll = Instant::now() + Duration::from_secs(5);
        }
    }

    fn sidebar_sync_status(&self) -> sync_badge::Status {
        use sync_badge::Status;
        if let Some(provider) = self.cloud.linked_provider() {
            return if !self.cloud.signed_in(provider) && !self.cloud.busy() {
                Status::SignedOut(provider, self.cloud.sync_issue(provider).unwrap_or_default())
            } else if let Some(issue) = self.cloud.sync_issue(provider) {
                Status::Failed(provider.name(), issue)
            } else if self.cloud.last_sync.is_some() {
                Status::Synced(provider)
            } else {
                Status::Linking(provider)
            };
        }
        if self.cloud_sync {
            let label = if self
                .session
                .as_ref()
                .is_some_and(|s| ob_cloud::icloud::contains(s.path()))
            {
                tr("In iCloud Drive")
            } else {
                tr("In your Dropbox folder")
            };
            return self
                .folder_sync_error
                .as_ref()
                .map_or(Status::Folder(label), |issue| {
                    Status::Failed(label, issue.clone())
                });
        }
        Status::Local
    }

    /// The cloud that keeps the open budget in sync, if any.
    fn cloud_location(&self) -> Option<&'static str> {
        let session = self.session.as_ref()?;
        self.cloud
            .linked_provider()
            .map(ob_cloud::ProviderKind::name)
            .or_else(|| {
                if ob_cloud::icloud::contains(session.path()) {
                    Some("iCloud Drive")
                } else {
                    self.cloud_sync.then_some("Dropbox")
                }
            })
    }

    /// Copies the open budget to a folder the user picks and carries on with that copy. The
    /// cloud copy is left as it was at the last sync.
    fn keep_budget_local(&mut self) {
        let Some(source) = self.session.as_ref().map(|s| s.path().to_owned()) else {
            return;
        };
        let Some(directory) = rfd::FileDialog::new()
            .set_title(locale::plain("Stop syncing this budget"))
            .pick_folder()
        else {
            return;
        };
        if in_synced_folder(&directory) {
            self.error(tr("Choose a folder that Dropbox or iCloud Drive doesn’t sync."));
            return;
        }
        let copy = match export::copy_for_cloud_sync(&source, &directory, false) {
            // The budget it was uploaded from is often still there.
            Err(error) if error.is::<export::DropboxPackageExists>() => {
                export::copy_for_cloud_sync(&source, &directory, true)
            }
            other => other,
        };
        match copy {
            Ok(path) => {
                self.open(path.clone());
                let opened = self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.path().canonicalize().ok() == path.canonicalize().ok());
                if opened {
                    // The recent list would lead back to the synced copy under the same name.
                    let old = source.canonicalize().unwrap_or(source);
                    self.recent_budgets.retain(|recent| *recent != old);
                    self.info(message(
                        "This budget is now only on this computer, in {0}.",
                        &[&path.display().to_string()],
                    ));
                }
            }
            Err(error) => self.error(format!("{error:#}")),
        }
    }

    /// Where the open budget syncs, for Budget Properties.
    fn sync_state(&self) -> properties::SyncState {
        if let Some(provider) = self.cloud.linked_provider() {
            return properties::SyncState::Linked {
                provider,
                last_sync: self.cloud.last_sync.clone(),
                busy: self.cloud.busy(),
                issue: self.cloud.sync_issue(provider),
                signed_in: self.cloud.signed_in(provider),
            };
        }
        match &self.session {
            Some(session) if ob_cloud::icloud::contains(session.path()) => {
                properties::SyncState::ICloudFolder
            }
            Some(_) if self.cloud_sync => properties::SyncState::DropboxFolder,
            _ => properties::SyncState::Local,
        }
    }

    /// Budget Properties, shown as a dialog over the budget.
    fn versions_ui(&mut self, ctx: &egui::Context) {
        if let Some(dialog) = &mut self.load_version {
            match dialog.show(ctx) {
                versions::Outcome::Pending => {}
                versions::Outcome::Load(backup) => {
                    let (Some(session), Some(device)) = (&self.session, self.device.clone()) else {
                        return;
                    };
                    let path = session.path().to_owned();
                    match ob_format::load_backup(&path, &backup, &device) {
                        Ok(_) => {
                            let label = dialog.label.clone();
                            self.load_version = None;
                            self.open(path);
                            self.info(locale::message(
                                "Loaded the version saved on {0}.",
                                &[&label],
                            ));
                        }
                        Err(error) => dialog.error = Some(format!("{error:#}")),
                    }
                }
                _ => self.load_version = None,
            }
        }
        if let Some(dialog) = &mut self.fresh_start {
            let Some(session) = &self.session else {
                self.fresh_start = None;
                return;
            };
            let f = session.formats();
            match dialog.show(ctx, &f) {
                versions::Outcome::Pending => {}
                versions::Outcome::FreshStart(before) => {
                    let Some(device) = self.device.clone() else {
                        return;
                    };
                    let path = session.path().to_owned();
                    match ob_format::fresh_start(&path, before, today(), &device) {
                        Ok(done) => {
                            self.fresh_start = None;
                            self.open(path);
                            let copy = done
                                .copy
                                .file_stem()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let copy = copy.split_once('~').map_or(copy.as_str(), |(n, _)| n);
                            let erased = match before {
                                Some(date) => locale::message(
                                    "Erased all transactions and budget data prior to {0}.",
                                    &[&f.date(date)],
                                ),
                                None => tr("Erased all transactions and budget data.").to_owned(),
                            };
                            self.info(format!(
                                "{erased} {}",
                                locale::message("A copy was saved as \"{0}\".", &[copy])
                            ));
                        }
                        Err(error) => dialog.error = Some(format!("{error:#}")),
                    }
                }
                _ => self.fresh_start = None,
            }
        }
    }

    fn properties_ui(&mut self, ctx: &egui::Context) {
        let sync = self.sync_state();
        if let Some(properties) = &mut self.properties {
            let outcome = properties.show(ctx, &sync);
            match outcome {
                properties::Outcome::Pending => {}
                properties::Outcome::Cancel => self.properties = None,
                properties::Outcome::EnableDropbox { new_name } => {
                    let source = self.session.as_ref().expect("open budget").path();
                    let result = (|| -> anyhow::Result<PathBuf> {
                        let root = dropbox_roots().into_iter().next().ok_or_else(|| {
                            anyhow::anyhow!("Install and sign in to the Dropbox desktop app first.")
                        })?;
                        let directory = root.join("jolly-budget");
                        std::fs::create_dir_all(&directory)?;
                        export::copy_for_cloud_sync(source, &directory, new_name)
                    })();
                    match result {
                        Ok(path) => self.open(path),
                        Err(error) => {
                            properties.dropbox_name_conflict =
                                new_name || error.is::<export::DropboxPackageExists>();
                            properties.error = Some(format!("{error:#}"));
                        }
                    }
                }
                properties::Outcome::SyncNow => self.cloud.sync_now(),
                properties::Outcome::SignIn(kind) => {
                    self.properties = None;
                    self.cloud.start_sign_in(ctx, kind);
                }
                properties::Outcome::KeepLocal => {
                    self.properties = None;
                    if let Some(cloud) = self.cloud_location() {
                        self.cloud.confirm_local(cloud);
                    }
                }
                properties::Outcome::Upload(kind) => {
                    let path = self.session.as_ref().map(|s| s.path().to_owned());
                    if let (Some(path), Some(device)) = (path, self.device.clone()) {
                        self.properties = None;
                        self.cloud.start_upload(ctx, kind, path, device);
                    }
                }
                properties::Outcome::Move(kind) => {
                    let path = self.session.as_ref().map(|s| s.path().to_owned());
                    if let (Some(path), Some(device), Some(from)) =
                        (path, self.device.clone(), self.cloud.linked_provider())
                    {
                        self.properties = None;
                        self.cloud.confirm_move(from, kind, path, device);
                    }
                }
                properties::Outcome::Save => {
                    let session = self.session.as_mut().expect("open budget");
                    let result = if properties.budget_format_changed() {
                        session.edit(|editor| {
                            editor.set_budget_locales(
                                properties.changed_code(),
                                &properties.currency,
                                &properties.date,
                            )?;
                            Ok(())
                        })
                    } else {
                        Ok(())
                    };
                    match result {
                        Ok(()) => {
                            self.time_24 = properties.time_24;
                            self.language_override = properties.language;
                            locale::set_language(
                                self.language_override
                                    .unwrap_or_else(locale::system_language),
                            );
                            self.properties = None;
                            self.info(tr("Budget formats saved."));
                        }
                        Err(error) => properties.error = Some(format!("{error:#}")),
                    }
                }
            }
        }
    }

    /// Runs cloud jobs and dialogs (Dropbox and Google Drive through their web APIs).
    fn poll_cloud_account(&mut self, ctx: &egui::Context) {
        for event in self.cloud.poll(ctx, self.device.as_ref()) {
            match event {
                cloud::Event::Open(path) => self.open(path),
                cloud::Event::Uploaded(path) => {
                    let offer = self.getting_started_offer;
                    self.open(path);
                    self.getting_started_offer = offer;
                }
                cloud::Event::Changed(path) => {
                    if let Some(session) = &mut self.session {
                        if session.path() == path
                            || session.path().canonicalize().ok() == path.canonicalize().ok()
                        {
                            let refreshed = match ob_format::open(session.path()) {
                                Ok(next) => session.adopt_external_update(next),
                                Err(_) => false,
                            };
                            if refreshed || session.reload().is_ok() {
                                let name = self
                                    .cloud
                                    .linked_provider()
                                    .map_or("the cloud", |k| k.name());
                                self.info(format!("{} {name}.", tr("Budget updated from")));
                            }
                        }
                    }
                }
                cloud::Event::KeepLocal => self.keep_budget_local(),
                cloud::Event::Info(message) => self.info(message),
                cloud::Event::Error(message) => self.error(message),
            }
        }
        self.cloud.dialog_ui(ctx, self.device.as_ref());
    }

    fn wifi_pairing_ui(&mut self, ctx: &egui::Context) {
        let Some(pairing) = &mut self.wifi_pairing else {
            return;
        };
        if let Some(result) = pairing.result() {
            let manual = pairing.syncing();
            let stopped = pairing.stopped() && !manual;
            self.wifi_pairing = None;
            match result {
                Ok(()) => {
                    self.cloud.edited();
                    let reload = self.session.as_mut().map(Session::reload);
                    if let Some(Err(error)) = reload {
                        self.error(format!("{error:#}"));
                    } else {
                        self.info(tr("Mobile budget synced."));
                    }
                }
                Err(error) if !stopped => {
                    if manual {
                        // The desktop may have saved the queue before the phone disconnected.
                        self.cloud.edited();
                        let _ = self.session.as_mut().map(Session::reload);
                    }
                    self.error(format!("{error:#}"));
                }
                Err(_) => {}
            }
            return;
        }
        let mut connect = false;
        let palette = theme::accents(ctx);
        let viewport = ctx.content_rect();
        let width = (viewport.width() - 36.0).clamp(220.0, 390.0);
        let modal = crate::theme::modal(ctx, egui::Id::unique("wifi_pairing")).show(ctx, |ui| {
            ui.set_width(width);
            theme::overlay_heading(ui, tr("Wi-Fi Sync"));
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .max_height((viewport.height() - 120.0).max(100.0))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(theme::bold(tr("Scan QR code")));
                        ui.label(tr("On your phone, open Wi-Fi Sync and scan this code."));
                        ui.add_space(6.0);
                        if pairing.syncing() {
                            ui.label(tr("Syncing…"));
                        } else {
                            egui::Frame::new()
                                .fill(palette.row_selection)
                                .corner_radius(8)
                                .inner_margin(10)
                                .show(ui, |ui| {
                                    ui.set_width((width - 42.0).min(250.0));
                                    ui.vertical_centered(|ui| pairing.draw(ui));
                                });
                        }
                    });
                    ui.add_space(10.0);
                    let divider = ui.painter().layout_no_wrap(
                        tr("OR").to_owned(),
                        theme::bold_font(12.5),
                        theme::ink().text,
                    );
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 24.0),
                        egui::Sense::hover(),
                    );
                    let center = rect.center();
                    let gap = divider.size().x / 2.0 + 12.0;
                    let rule = egui::Stroke::new(1.0, palette.rule);
                    ui.painter()
                        .hline(rect.left()..=(center.x - gap), center.y, rule);
                    ui.painter()
                        .hline((center.x + gap)..=rect.right(), center.y, rule);
                    ui.painter()
                        .galley(center - divider.size() / 2.0, divider, theme::ink().text);
                    ui.add_space(5.0);
                    ui.label(theme::bold(tr("Enter details manually")));
                    ui.label(tr(
                        "On your phone, open Wi-Fi Sync and choose Start pairing.",
                    ));
                    ui.add_space(6.0);
                    ui.add_enabled_ui(!pairing.syncing(), |ui| {
                        let mut ip_field = |ui: &mut egui::Ui| {
                            ui.label(tr("Phone IP address"));
                            crate::mirror::text_edit(
                                ui,
                                egui::TextEdit::singleline(&mut pairing.phone_ip)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("192.168.1.10"),
                            );
                        };
                        let mut passcode_field = |ui: &mut egui::Ui| {
                            ui.label(tr("Phone passcode"));
                            let passcode = crate::mirror::text_edit(
                                ui,
                                egui::TextEdit::singleline(&mut pairing.phone_passcode)
                                    .desired_width(f32::INFINITY)
                                    .password(true),
                            );
                            connect = passcode.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter));
                        };
                        if width >= 330.0 {
                            ui.columns(2, |columns| {
                                ip_field(&mut columns[0]);
                                passcode_field(&mut columns[1]);
                            });
                        } else {
                            ip_field(ui);
                            passcode_field(ui);
                        }
                    });
                    if let Some(error) = &pairing.input_error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                });
            ui.add_space(8.0);
            ui.separator();
            theme::dialog_footer(ui, |ui| {
                let sync = theme::primary_button(ui, tr("Sync now"));
                let ready = !pairing.syncing()
                    && !pairing.phone_ip.trim().is_empty()
                    && !pairing.phone_passcode.trim().is_empty();
                connect = ui.add_enabled(ready, sync).clicked() || (ready && connect);
                if ui
                    .add_enabled(!pairing.syncing(), theme::secondary_button(tr("Cancel")))
                    .clicked()
                {
                    pairing.stop();
                }
                if pairing.syncing() {
                    ui.spinner();
                }
            });
        });
        if modal.should_close() && !pairing.syncing() {
            pairing.stop();
        }
        if connect {
            if let (Some(session), Some(device)) = (&self.session, self.device.clone()) {
                if let Err(error) = pairing.connect_phone(session.path().to_owned(), device) {
                    pairing.input_error = Some(format!("{error:#}"));
                }
            }
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn pick_icloud_budget(&mut self, actions: &mut Vec<Action>) {
        let Some(directory) = ob_cloud::icloud::budget_directory() else {
            self.error(tr("The shared Jolly Budget iCloud folder isn’t available. Enable iCloud Drive on this Mac and open Jolly Budget on your iPhone or iPad with the same Apple Account."));
            return;
        };
        let dialog = rfd::FileDialog::new()
            .set_title(locale::plain("Open iCloud Drive budget…"))
            .set_directory(directory);
        #[cfg(target_os = "macos")]
        let selected = dialog
            .add_filter("YNAB 4 Budget", &["ynab4"])
            .pick_file_or_folder();
        #[cfg(not(target_os = "macos"))]
        let selected = dialog.pick_folder();
        if let Some(path) = selected {
            actions.push(Action::Open(path));
        }
    }

    fn budget_chooser_ui(
        ui: &mut egui::Ui,
        recent_budgets: &[PathBuf],
        available: bool,
        current: Option<(&str, &Path, &str)>,
        can_cancel: bool,
        viewport: egui::Vec2,
    ) -> Option<menu::Command> {
        use menu::Command;

        let ink = theme::ink();
        let start_y = ui.cursor().top();
        let width = (viewport.x - 54.0).clamp(180.0, 680.0);
        ui.set_width(width);
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
        theme::overlay_heading(ui, tr("Open Budget"));

        if let Some((name, path, sync)) = current {
            egui::Frame::new()
                .fill(ink.row_a)
                .stroke(egui::Stroke::new(1.0, ink.line))
                .corner_radius(8)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width((width - 22.0).max(0.0));
                    ui.label(theme::bold(name));
                    ui.label(
                        egui::RichText::new(path.display().to_string())
                            .small()
                            .color(ink.text_weak),
                    );
                    ui.label(sync);
                });
            ui.add_space(6.0);
        }

        let open_button = |ui: &mut egui::Ui, label: &str| {
            ui.scope(|ui| {
                let inactive = &mut ui.visuals_mut().widgets.inactive;
                inactive.weak_bg_fill = ink.row_a;
                inactive.bg_fill = ink.row_a;
                inactive.bg_stroke = egui::Stroke::new(1.0, ink.line);
                let button = egui::Button::new(theme::bold(tr(label)))
                    .corner_radius(8)
                    .min_size(egui::vec2(ui.available_width(), 35.0))
                    .wrap_mode(egui::TextWrapMode::Wrap);
                ui.add_enabled(available, button).clicked()
            })
            .inner
        };
        if open_button(ui, "Open a budget on this device") {
            return Some(Command::Browse);
        }

        let recent: Vec<_> = recent_budgets
            .iter()
            .map(|path| {
                let title = path
                    .file_stem()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy();
                let title = title
                    .split_once('~')
                    .map_or(title.as_ref(), |(name, _)| name);
                (path, title.to_owned())
            })
            .collect();
        let show_recent = |ui: &mut egui::Ui| {
            ui.label(theme::bold(tr("Open Recent")).color(ink.text_weak));
            egui::Frame::new()
                .fill(ink.row_a)
                .stroke(egui::Stroke::new(1.0, ink.line))
                .corner_radius(8)
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (index, (path, title)) in recent.iter().enumerate() {
                        let duplicate = recent.iter().filter(|(_, name)| name == title).count() > 1;
                        let row = egui::Button::new(title.as_str())
                            .frame_when_inactive(false)
                            .wrap_mode(egui::TextWrapMode::Truncate)
                            .min_size(egui::vec2(ui.available_width(), 32.0));
                        if ui.add_enabled(available, row).clicked() {
                            return Some(Command::Recent((*path).clone()));
                        }
                        if duplicate {
                            let location = path.parent().unwrap_or(path);
                            let location = location
                                .file_name()
                                .and_then(|name| name.to_str())
                                .filter(|name| !name.is_empty())
                                .unwrap_or_else(|| title.as_str());
                            let location = match path
                                .ancestors()
                                .nth(3)
                                .and_then(|part| part.file_name())
                                .and_then(|name| name.to_str())
                            {
                                Some("cloud") => match path
                                    .ancestors()
                                    .nth(2)
                                    .and_then(|part| part.file_name())
                                    .and_then(|name| name.to_str())
                                {
                                    Some("google-drive") => "Google Drive",
                                    Some("yandex-disk") => "Yandex Disk",
                                    Some("dropbox") => "Dropbox",
                                    _ => location,
                                },
                                _ => location,
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(location).small().color(ink.text_weak),
                                )
                                .truncate(),
                            );
                        }
                        if index + 1 < recent.len() {
                            ui.separator();
                        }
                    }
                    None
                })
                .inner
        };

        let mut providers = vec![
            (
                "Open from Dropbox account…",
                Command::CloudOpen(ob_cloud::ProviderKind::Dropbox),
            ),
            (
                "Open from Google Drive…",
                Command::CloudOpen(ob_cloud::ProviderKind::GoogleDrive),
            ),
            (
                "Open from Yandex Disk…",
                Command::CloudOpen(ob_cloud::ProviderKind::YandexDisk),
            ),
        ];
        if dropbox_budget_directory().is_some() {
            providers.insert(
                1,
                ("Open from local Dropbox folder…", Command::DropboxFolder),
            );
        }
        if cfg!(target_os = "macos") {
            providers.push(("Open iCloud Drive budget…", Command::ICloud));
        }
        let show_cloud = |ui: &mut egui::Ui| {
            ui.label(theme::bold(tr("Cloud budgets")).color(ink.text_weak));
            providers
                .iter()
                .find_map(|(label, command)| open_button(ui, label).then(|| command.clone()))
        };

        ui.add_space(12.0);
        let compact = width < 500.0;
        let header_height = ui.cursor().top() - start_y;
        let body_height =
            (viewport.y - header_height - if compact { 128.0 } else { 88.0 }).max(48.0);
        let selected = ui
            .scope(|ui| {
                // An anchored egui area may initially report only the space below
                // its anchor. Set the body limit from the full window instead.
                ui.set_max_height(body_height);
                egui::ScrollArea::vertical()
                    .max_height(body_height)
                    .min_scrolled_height(body_height)
                    .show(ui, |ui| {
                        if !recent.is_empty() && width >= 500.0 {
                            ui.scope(|ui| {
                                ui.spacing_mut().item_spacing.x = 18.0;
                                ui.columns(2, |cells| {
                                    let recent = show_recent(&mut cells[0]);
                                    let cloud = show_cloud(&mut cells[1]);
                                    recent.or(cloud)
                                })
                            })
                            .inner
                        } else {
                            let selected = if recent.is_empty() {
                                None
                            } else {
                                let selected = show_recent(ui);
                                ui.add_space(10.0);
                                selected
                            };
                            selected.or_else(|| show_cloud(ui))
                        }
                    })
                    .inner
            })
            .inner;
        if selected.is_some() {
            return selected;
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (label, command) in [
                ("New Budget…", Command::New),
                ("Restore budget ZIP…", Command::Restore),
            ] {
                if ui
                    .add_enabled(available, theme::secondary_button(tr(label)))
                    .clicked()
                {
                    return Some(command);
                }
            }
            if can_cancel {
                return ui
                    .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(theme::secondary_button(tr("Cancel")))
                            .clicked()
                            .then_some(Command::CloseChooser)
                    })
                    .inner;
            }
            None
        })
        .inner
    }

    fn pick_budget(&mut self, actions: &mut Vec<Action>, from_dropbox: bool) {
        let title = if from_dropbox {
            "Open Dropbox budget…"
        } else {
            "Open a YNAB 4 budget (.ynab4)"
        };
        let mut dialog = rfd::FileDialog::new().set_title(locale::plain(title));
        if from_dropbox {
            if let Some(directory) = dropbox_budget_directory() {
                dialog = dialog.set_directory(directory);
            }
        }
        // Finder exposes registered packages as documents, even though the
        // budget reader opens them as directories.
        #[cfg(target_os = "macos")]
        let selected = dialog
            .add_filter("YNAB 4 Budget", &["ynab4"])
            .pick_file_or_folder();
        #[cfg(not(target_os = "macos"))]
        let selected = dialog.pick_folder();

        if let Some(path) = selected {
            actions.push(Action::Open(path));
        }
    }
}

fn dropbox_budget_directory() -> Option<PathBuf> {
    let roots = dropbox_roots();
    roots
        .iter()
        .flat_map(|root| ["jolly-budget", "YNAB", "YNAB4"].map(|name| root.join(name)))
        .find(|path| path.is_dir())
        .or_else(|| roots.into_iter().next())
}

fn dropbox_write_path(path: &Path) -> anyhow::Result<PathBuf> {
    let Ok(source) = path.canonicalize() else {
        return Ok(path.to_owned());
    };
    for root in dropbox_roots()
        .into_iter()
        .filter_map(|root| root.canonicalize().ok())
    {
        let Ok(relative) = source.strip_prefix(&root) else {
            continue;
        };
        let directory = root.join("jolly-budget");
        if relative
            .iter()
            .next()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("jolly-budget"))
        {
            break;
        }
        let Some(name) = source.file_name() else {
            break;
        };
        std::fs::create_dir_all(&directory)?;
        match export::copy_for_cloud_sync(&source, &directory, false) {
            Ok(copy) => return Ok(copy),
            Err(error) if error.is::<export::DropboxPackageExists>() => {
                let target = directory.join(name);
                let original = ob_format::open(&source)?;
                let copy = ob_format::open(&target)?;
                anyhow::ensure!(
                    original.meta.relative_data_folder_name == copy.meta.relative_data_folder_name
                        || target
                            .join(&original.meta.relative_data_folder_name)
                            .is_dir(),
                    "A different budget with the same name already exists in /jolly-budget."
                );
                return Ok(target);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(path.to_owned())
}

/// Whether iCloud Drive or the Dropbox app keeps this path in sync by itself.
fn in_synced_folder(path: &std::path::Path) -> bool {
    ob_cloud::icloud::contains(path)
        || path.canonicalize().is_ok_and(|path| {
            dropbox_roots().into_iter().any(|root| {
                root.canonicalize()
                    .is_ok_and(|root| path.starts_with(root))
            })
        })
}

fn dropbox_roots() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    // Dropbox records both personal and work folders, including relocated folders.
    #[cfg(target_os = "windows")]
    let configs = ["APPDATA", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|dir| PathBuf::from(dir).join("Dropbox").join("info.json"));
    #[cfg(not(target_os = "windows"))]
    let configs = home
        .iter()
        .map(|home| home.join(".dropbox").join("info.json"));
    let mut roots = Vec::new();
    for config in configs {
        if let Ok(bytes) = std::fs::read(config) {
            roots.extend(dropbox_configured_paths(&bytes));
        }
    }
    if let Some(home) = home {
        roots.push(home.join("Dropbox"));
        let cloud_storage = home.join("Library").join("CloudStorage");
        if let Ok(entries) = std::fs::read_dir(cloud_storage) {
            let mut additional: Vec<_> = entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("Dropbox"))
                .map(|entry| entry.path())
                .collect();
            additional.sort();
            roots.extend(additional);
        }
    }
    roots.retain(|root| root.is_dir());
    roots
}

fn dropbox_configured_paths(bytes: &[u8]) -> Vec<PathBuf> {
    let Ok(config) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Vec::new();
    };
    ["personal", "business"]
        .into_iter()
        .filter_map(|account| config[account]["path"].as_str())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect()
}

fn right(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(text))
        .inner
}

impl eframe::App for ObApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("time_24", self.time_24.to_string());
        storage.set_string(
            "language",
            self.language_override
                .map_or("system", locale::Language::code)
                .into(),
        );
        storage.set_string(COLOR_SCHEME_KEY, self.color_scheme.saved());
        storage.set_string(APPEARANCE_MODE_KEY, self.mode.label().to_owned());
        storage.set_string(SKIP_IMPORT_GUIDE_KEY, self.skip_import_guide.to_string());
        storage.set_string(AUTOCOMPLETE_KEY, self.autocomplete.saved());
        eframe::set_value(storage, RECENT_BUDGETS_KEY, &self.recent_budgets);
        if let Some(p) = &self.last_path {
            storage.set_string(LAST_BUDGET_KEY, p.to_string_lossy().into_owned());
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        theme::follow_language(ctx);
        mirror::mirror_input(ctx, raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.frame_ui(ui, frame);
        // Right-to-left languages see the whole window mirrored.
        mirror::mirror_output(ui.ctx());
    }
}

impl ObApp {
    // Poll background work before reading views. Widgets then collect actions
    // against a stable session for this frame, so an edit can replace the session's
    // loaded data after those views are no longer in use.
    fn frame_ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.wifi_pairing.is_none() {
            self.poll_cloud_budget(ui.ctx());
            if self.budget_setup.is_none() {
                self.poll_cloud_account(ui.ctx());
            }
        }
        self.wifi_pairing_ui(ui.ctx());
        let mut actions = Vec::new();

        let modal_open = self.budget_setup.is_some()
            || ui.ctx().memory(|memory| memory.top_modal_layer().is_some());
        #[cfg(target_os = "macos")]
        if !modal_open && self.wifi_pairing.is_none() && !self.cloud.busy() {
            actions.extend(macos_documents::take().into_iter().map(Action::Open));
        }
        let menu_items = self.menu_items(modal_open);
        let mut selected = Vec::new();
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let native = if let Some(menu) = &mut self.native_menu {
            menu.drain(&mut selected);
            if let Err(error) = menu.refresh(&menu_items) {
                self.native_menu = None;
                self.error(format!("Could not install the native menu: {error}"));
                false
            } else {
                true
            }
        } else {
            false
        };
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let native = false;
        if !native {
            egui::Panel::top("menu").show(ui, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    for item in &menu_items {
                        item.draw(ui, &mut selected);
                    }
                    if let Some(session) = &self.session {
                        ui.separator();
                        ui.strong(session.name());
                    }
                });
            });
        }
        if !native && !modal_open {
            use egui::{Key, KeyboardShortcut, Modifiers};
            for (key, command) in [
                (Key::O, menu::Command::Open),
                (Key::S, menu::Command::SaveVersion),
                (Key::I, menu::Command::Import),
                (Key::W, menu::Command::Pair),
            ] {
                if ui.ctx().input_mut(|input| {
                    input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key))
                }) {
                    selected.push(command);
                }
            }
        }
        for command in selected {
            if self
                .menu_items(modal_open)
                .iter()
                .any(|item| item.enabled_command(&command))
            {
                self.run_menu(command, ui.ctx(), &mut actions);
            }
        }
        if native {
            // As YNAB 4 titles its window ("YNAB 4 v4.3.855 - Test 51 - Ten year demo").
            let title = self.session.as_ref().map_or_else(
                || APP_NAME.to_owned(),
                |session| {
                    format!(
                        "{APP_NAME} v{} - {}",
                        env!("CARGO_PKG_VERSION"),
                        session.name()
                    )
                },
            );
            if self.window_title != title {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
                self.window_title = title;
            }
        }

        self.custom_accent_dialog(ui.ctx());
        self.show_import_guide(ui.ctx());
        self.show_budget_setup(ui);

        let mut undo_clicked = false;
        let status_bar = self.status_bar_needed();
        if self.status.is_some() && !status_bar {
            self.status = None;
        } else if status_bar {
            // Check again when the message is due to go.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
        if status_bar {
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(21, 41, 51))
                    .inner_margin(egui::Margin::symmetric(8, 4)),
            )
            .show(ui, |ui| {
                let secondary = |ui: &mut egui::Ui, text: &str| {
                    ui.colored_label(egui::Color32::from_rgb(220, 236, 242), text)
                };
                ui.horizontal(|ui| {
                    match &self.status {
                        Some((true, msg)) => {
                            ui.colored_label(egui::Color32::from_rgb(255, 189, 186), tr(msg));
                        }
                        Some((false, msg)) => {
                            ui.colored_label(egui::Color32::WHITE, tr(msg));
                            if self.undo_delete.is_some() && ui.small_button(tr("Undo")).clicked() {
                                undo_clicked = true;
                            }
                        }
                        None => {
                            secondary(ui, tr("Ready."));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(kind) = self.cloud.linked_provider() {
                            let text = if self.cloud.read_only.is_some() {
                                format!("{} · {}", kind.name(), tr("read-only"))
                            } else if self.cloud.busy() {
                                format!("{} · {}", kind.name(), tr("syncing…"))
                            } else if let Some(at) = &self.cloud.last_sync {
                                format!("{} · {} {at}", kind.name(), tr("synced"))
                            } else {
                                kind.name().to_owned()
                            };
                            let label = secondary(ui, &text);
                            if let Some(reason) = &self.cloud.read_only {
                                label.on_hover_text(reason.as_str());
                            }
                        }
                    });
                });
            });
        }
        if self.session.is_some() && self.budget_setup.is_none() {
            // YNAB 4's Go menu shortcuts, and ⌘Z to undo a delete.
            use egui::{Key, KeyboardShortcut, Modifiers};
            let pressed = |key| {
                ui.ctx().input_mut(|i| {
                    i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key))
                })
            };
            if pressed(Key::T) {
                self.view = View::Register(None);
            }
            if pressed(Key::B) {
                self.view = View::Budget;
            }
            if pressed(Key::R) {
                self.view = View::Reports;
            }
            if pressed(Key::Y) {
                self.payee_settings = Some(Default::default());
            }
            if (pressed(Key::Z) && self.undo_delete.is_some()) || undo_clicked {
                actions.push(Action::UndoDelete);
            }
        }

        if self.session.is_some() {
            self.properties_ui(ui.ctx());
            self.versions_ui(ui.ctx());
        }
        if self.session.is_none() {
            let mut selection = None;
            egui::CentralPanel::default().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(32.0);
                    if let Some(icon) = &self.brand_icon {
                        ui.image((icon.id(), egui::vec2(56.0, 56.0)));
                    }
                    ui.heading(APP_NAME);
                    ui.add_space(16.0);
                    let viewport = ui.available_size();
                    selection = crate::theme::overlay_frame(ui.ctx())
                        .show(ui, |ui| {
                            Self::budget_chooser_ui(
                                ui,
                                &self.recent_budgets,
                                !self.cloud.busy(),
                                None,
                                false,
                                viewport,
                            )
                        })
                        .inner;
                });
            });
            if let Some(command) = selection {
                self.run_menu(command, ui.ctx(), &mut actions);
            }
            for action in actions {
                self.apply(action);
            }
            return;
        }
        if self.budget_chooser {
            let frame = crate::theme::overlay_frame(ui.ctx());
            let session = self.session.as_ref().expect("a budget is open");
            let name = session.name();
            let sync = match self.sync_state() {
                properties::SyncState::Local => tr("Only on this computer").to_owned(),
                properties::SyncState::DropboxFolder => tr("In your Dropbox folder").to_owned(),
                properties::SyncState::ICloudFolder => tr("In iCloud Drive").to_owned(),
                properties::SyncState::Linked { provider, .. } => {
                    if !self.cloud.signed_in(provider) {
                        locale::message(
                            "Sign in to {0} from the File menu to sync this budget.",
                            &[provider.name()],
                        )
                    } else if self.cloud.read_only.is_some() {
                        format!("{} · {}", provider.name(), tr("read-only"))
                    } else {
                        format!("{} {}", tr("Synced with"), provider.name())
                    }
                }
            };
            let viewport = ui.ctx().content_rect().size();
            let chooser = theme::modal(ui.ctx(), egui::Id::unique("budget_chooser"))
                .frame(frame)
                .show(ui.ctx(), |ui| {
                    Self::budget_chooser_ui(
                        ui,
                        &self.recent_budgets,
                        !self.cloud.busy(),
                        Some((&name, session.path(), &sync)),
                        true,
                        viewport,
                    )
                });
            if chooser.should_close() {
                self.budget_chooser = false;
            }
            if let Some(command) = chooser.inner {
                self.budget_chooser = false;
                self.run_menu(command, ui.ctx(), &mut actions);
            }
        }
        let guide_available = self.sidebar.add.is_none()
            && self.cloud.dialog.is_none()
            && !self.budget_chooser
            && self.budget_setup.is_none()
            && self.wifi_pairing.is_none()
            && !ui.ctx().memory(|memory| memory.top_modal_layer().is_some());
        let show_tour = guide_available && self.getting_started.is_some();
        if show_tour {
            self.show_getting_started(ui);
        } else if guide_available && self.getting_started_offer {
            match getting_started::offer_ui(ui) {
                Some(getting_started::OfferAction::Start) => {
                    self.getting_started_offer = false;
                    self.getting_started = Some(getting_started::Tour::default());
                    self.view = View::Budget;
                    ui.ctx().request_repaint();
                }
                Some(getting_started::OfferAction::Dismiss) => {
                    self.getting_started_offer = false;
                    ui.ctx().request_repaint();
                }
                None => {}
            }
        }
        let workspace = ui.available_rect_before_wrap();
        let mut tour_regions = getting_started::Regions::default();

        let session = self.session.as_ref().expect("a budget is open");

        let revision = session.revision();
        let sidebar = self.memo.get(revision, (), || session.sidebar());
        if self.payee_settings.is_some() {
            let choices = self.memo.get(revision, (), || session.category_choices());
            payees::payee_settings_window(
                ui.ctx(),
                session,
                &choices,
                &mut self.autocomplete,
                &mut self.payee_settings,
                &mut actions,
            );
        }
        if let Some(d) = self.import.as_mut() {
            import_dialog_ui(ui.ctx(), d, &sidebar, &mut actions);
        }
        if let Some(r) = &self.import_result {
            import_result_ui(ui.ctx(), r, &mut actions);
        }
        let formats = session.formats();
        let sync_status = self.sidebar_sync_status();
        let mut sidebar_sign_in = false;
        egui::Panel::left("accounts")
            .resizable(true)
            // YNAB 4's sidebar: 270 points wide, its panels 7 points from the window's edge.
            .default_size(270.0)
            .size_range(220.0..=340.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::accents(ui.ctx()).page)
                    .inner_margin(egui::Margin::symmetric(7, 4)),
            )
            .show(ui, |ui| {
                theme::grain(ui.painter(), ui.clip_rect(), 0, 0.7);
                egui::Panel::bottom("sidebar_sync")
                    .show_separator_line(false)
                    .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 6)))
                    .show(ui, |ui| sidebar_sign_in = sync_status.show(ui));
                tour_regions.sidebar =
                    getting_started::Regions::visible(ui.available_rect_before_wrap(), ui);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    sidebar::sidebar_ui(
                        ui,
                        &sidebar,
                        &formats,
                        &mut self.view,
                        &mut self.sidebar,
                        today(),
                        &mut actions,
                        &mut tour_regions,
                    );
                });
            });
        if sidebar_sign_in {
            if let Some(kind) = self.cloud.linked_provider() {
                self.cloud.start_sign_in(ui.ctx(), kind);
            }
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::accents(ui.ctx()).page)
                    .inner_margin(egui::Margin {
                        left: 4,
                        right: 10,
                        top: 8,
                        bottom: 8,
                    }),
            )
            .show(ui, |ui| {
                theme::grain(ui.painter(), ui.clip_rect(), 0, 0.7);
                match self.view.clone() {
                View::Budget => {
                    theme::panel(ui.ctx()).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        let n = budget::months_that_fit(ui.available_width());
                        let mut months = vec![self.month];
                        while months.len() < n {
                            let next = months[months.len() - 1].next();
                            months.push(next);
                        }
                        let views = session.budget_months(&months);
                        if let Some((month, category)) = self.budget.quick_request.take() {
                            let options = session.quick_budget_options(month, &category);
                            self.budget.quick_options = Some(((month, category), options));
                        }
                        budget::budget_ui(
                            ui,
                            &mut self.month,
                            today().month_of(),
                            &views,
                            &formats,
                            &mut self.budget,
                            &mut actions,
                            &mut tour_regions,
                        );
                    });
                }
                View::Reports => {
                    reports::reports_ui(ui, session, &formats, today(), &mut self.reports);
                }
                View::Register(account) => {
                    tour_regions.register =
                        getting_started::Regions::visible(ui.available_rect_before_wrap(), ui);
                    let memo = &mut self.memo;
                    let rows = memo.get(revision, account.clone(), || {
                        session.register(account.as_deref())
                    });
                    let scheduled = memo.get(revision, account.clone(), || {
                        session.scheduled(account.as_deref())
                    });
                    let choices = memo.get(revision, (), || session.category_choices());
                    let payees = memo.get(revision, (), || session.payee_names());
                    let autofills = memo.get(revision, (), || session.payee_autofills());
                    let data = register::RegisterData {
                        session,
                        side: &sidebar,
                        account: account.as_deref(),
                        rows: &rows,
                        scheduled: &scheduled,
                        choices: &choices,
                        payees: &payees,
                        autofills: &autofills,
                        autocomplete: self.autocomplete,
                        formats: &formats,
                        today: today(),
                    };
                    register::register_ui(ui, &data, &mut self.register, &mut actions);
                }
                }
            });

        if show_tour
            && !self.budget.category_editor_open()
            && self.sidebar.add.is_none()
            && !egui::Popup::is_any_open(ui.ctx())
            && !ui.ctx().memory(|memory| memory.top_modal_layer().is_some())
        {
            if let Some(tour) = &self.getting_started {
                tour.spotlight(ui.ctx(), workspace, &tour_regions);
            }
        }
        for a in actions {
            self.apply(a);
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// The import dialog, laid out like YNAB 4's "Import Transactions": where this account in the file
/// goes, the transactions dated before that account's start, a preview, and the memo options.
fn import_dialog_ui(
    ctx: &egui::Context,
    d: &mut ImportDialog,
    side: &Sidebar,
    actions: &mut Vec<Action>,
) {
    let accounts: Vec<&ob_app::AccountRow> = side
        .budget_accounts
        .iter()
        .chain(&side.off_budget_accounts)
        .collect();
    let n = d.step;
    let acct = &d.file.accounts[n];
    let label = Session::import_label(acct, n, d.file.accounts.len());
    // Dates as they will be read.
    let format = d.format;
    let date_of = |t: &ob_app::ImportTransaction| -> Option<Date> {
        t.date
            .or_else(|| format.and_then(|f| ob_import_date(&t.date_text, f)))
    };
    let start = d.targets[n]
        .as_ref()
        .and_then(|id| d.starts.get(id))
        .copied();
    let before: usize = acct
        .transactions
        .iter()
        .filter(|t| start.is_some_and(|s| date_of(t).is_some_and(|d| d < s)))
        .count();
    let count = acct.transactions.len() - if d.include_before_start { 0 } else { before };
    let mut open = true;
    crate::theme::dim_behind(ctx);
    let shown = egui::Window::new(tr("Import Transactions"))
        .frame(crate::theme::overlay_frame(ctx))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .default_width(620.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .open(&mut open)
        .show(ctx, |ui| {
            theme::overlay_heading(ui, tr("Import Transactions"));
            if d.file.accounts.len() > 1 {
                ui.weak(format!(
                    "{} — {} / {}",
                    d.file_name,
                    n + 1,
                    d.file.accounts.len()
                ));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(message("Transactions to import: {0}", &[&count.to_string()]));
                ui.strong(locale::ui_text(&label));
                ui.label(tr("into:"));
            });
            let current = d.targets[n]
                .as_deref()
                .and_then(|id| accounts.iter().find(|a| a.id == id))
                .map_or(tr("Choose an account…"), |a| a.name.as_str())
                .to_owned();
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("import-target", n))
                    .selected_text(current)
                    .width(420.0)
                    .show_ui(ui, |ui| {
                        for a in &accounts {
                            ui.selectable_value(&mut d.targets[n], Some(a.id.clone()), &a.name);
                        }
                    });
                if d.remembered[n] {
                    ui.weak(tr("(remembered)"));
                }
            });
            if d.formats.len() > 1 && n == 0 {
                ui.horizontal(|ui| {
                    ui.label(tr("Dates are written as"));
                    for f in d.formats.clone() {
                        ui.radio_value(&mut d.format, Some(f), f.label());
                    }
                });
            }
            if before > 0 {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "This file has transactions that are dated before this account's start \
                         date. Importing them will modify the account's starting balance.",
                    )
                    .italics(),
                );
                ui.checkbox(
                    &mut d.include_before_start,
                    format!("Include transactions dated before account start date ({before})"),
                );
            }
            ui.add_space(10.0);
            ui.label(theme::bold(tr("Import Preview")));
            let swap = d.swap_payee_memo;
            let memos = d.import_memos;
            TableBuilder::new(ui)
                .id_salt(("import-preview", n))
                .striped(true)
                .cell_margin(theme::CELL_MARGIN)
                .edge_margin(false)
                .max_scroll_height(200.0)
                .column(Column::exact(90.0))
                .column(Column::exact(60.0))
                .column(Column::exact(170.0))
                .column(Column::exact(150.0))
                .column(Column::remainder().at_least(80.0))
                .header(20.0, |mut h| {
                    for t in ["Date", "Check#", "Payee", "Memo", "Amount"] {
                        h.col(|ui| {
                            ui.strong(t);
                        });
                    }
                })
                .body(|mut body| {
                    for t in &acct.transactions {
                        let date = date_of(t);
                        if !d.include_before_start
                            && start.is_some_and(|s| date.is_some_and(|x| x < s))
                        {
                            continue;
                        }
                        let (payee, memo) = if swap {
                            (&t.memo, &t.payee)
                        } else {
                            (&t.payee, &t.memo)
                        };
                        body.row(20.0, |mut row| {
                            row.col(|ui| {
                                ui.label(date.map_or(t.date_text.clone(), |d| d.to_string()));
                            });
                            row.col(|ui| {
                                ui.label(t.check_number.as_deref().unwrap_or(""));
                            });
                            row.col(|ui| {
                                ui.label(payee.as_deref().unwrap_or(""));
                            });
                            row.col(|ui| {
                                ui.label(if memos {
                                    memo.as_deref().unwrap_or("")
                                } else {
                                    ""
                                });
                            });
                            row.col(|ui| {
                                right(ui, t.amount.to_string());
                            });
                        });
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(tr("Memos:"));
                ui.checkbox(&mut d.import_memos, tr("Import"));
                ui.checkbox(&mut d.swap_payee_memo, tr("Swap with Payees"));
            });
            ui.separator();
            theme::dialog_footer(ui, |ui| {
                let ready = d.targets[n].is_some()
                    && (d.file.kind == ImportKind::Ofx || d.format.is_some());
                if ui
                    .add_enabled(ready, theme::primary_button(ui, tr("Import")))
                    .clicked()
                {
                    actions.push(Action::RunImport);
                }
                if ui.add(theme::secondary_button(tr("Cancel"))).clicked() {
                    actions.push(Action::CancelImport);
                }
            });
        });
    crate::theme::raise(ctx, &shown);
    if !open {
        actions.push(Action::CancelImport);
    }
}

fn ob_import_date(text: &str, f: DateFormat) -> Option<Date> {
    ob_app::parse_date_with(text, f)
}

/// YNAB 4's "Import successful" message.
fn import_result_ui(ctx: &egui::Context, r: &ImportResult, actions: &mut Vec<Action>) {
    crate::theme::dim_behind(ctx);
    let shown = egui::Window::new(tr("Import successful"))
        .frame(crate::theme::overlay_frame(ctx))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(320.0);
            theme::overlay_heading(ui, tr("Import successful"));
            for (heading, lines) in &r.0 {
                ui.strong(heading);
                for l in lines.lines() {
                    ui.label(format!("  •  {}", l.trim_end_matches('.')));
                }
                ui.add_space(6.0);
            }
            theme::dialog_footer(ui, |ui| {
                if ui.add(theme::primary_button(ui, tr("Close"))).clicked() {
                    actions.push(Action::CloseImportResult);
                }
            });
        });
    crate::theme::raise(ctx, &shown);
}

#[cfg(test)]
mod budget_chooser_tests {
    use super::*;

    #[test]
    fn dropbox_folder_discovery_reads_personal_and_business_paths() {
        let root = std::env::temp_dir();
        let personal = root.join("Relocated personal Dropbox");
        let business = root.join("Relocated work Dropbox");
        let config = serde_json::json!({
            "personal": {"path": personal},
            "business": {"path": business},
        });
        assert_eq!(
            dropbox_configured_paths(config.to_string().as_bytes()),
            [personal, business]
        );
        assert!(dropbox_configured_paths(br#"{"personal":{"path":"relative"}}"#).is_empty());
        assert!(dropbox_configured_paths(b"invalid JSON").is_empty());
    }

    #[test]
    fn chooser_keeps_its_header_and_footer_visible() {
        use egui::{pos2, vec2, RawInput, Rect, Shape};

        let paths = [
            PathBuf::from("/Local/Test 51~A.ynab4"),
            PathBuf::from("/cloud/google-drive/id/Test 51~A.ynab4"),
            PathBuf::from("/Local/Warm Opening.ynab4"),
            PathBuf::from("/Local/Cold Opening.ynab4"),
        ];
        for viewport in [vec2(960.0, 640.0), vec2(440.0, 480.0)] {
            let ctx = egui::Context::default();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), viewport)),
                ..Default::default()
            };
            let render = || {
                ctx.run_ui(input.clone(), |ui| {
                    let frame =
                        crate::theme::overlay_frame(ui.ctx());
                    egui::Modal::new(egui::Id::unique("budget_chooser_test"))
                        .frame(frame)
                        .show(&ctx, |ui| {
                            ObApp::budget_chooser_ui(
                                ui,
                                &paths,
                                true,
                                Some(("Current budget", &paths[0], "Synced with Google Drive")),
                                true,
                                viewport,
                            );
                        });
                })
            };
            render().textures_delta.clear();
            let mut output = render();
            output.textures_delta.clear();
            let is_visible = |label: &str| {
                output.shapes.iter().any(|item| {
                    if let Shape::Text(text) = &item.shape {
                        text.galley.text() == label
                            && item.clip_rect.contains_rect(text.visual_bounding_rect())
                    } else {
                        false
                    }
                })
            };
            for label in [
                "Open Budget",
                "Open a budget on this device",
                "Cancel",
                "Current budget",
                "Synced with Google Drive",
            ] {
                assert!(is_visible(tr(label)), "{label} clipped at {viewport:?}");
            }
            if viewport.x > 500.0 {
                assert!(is_visible(tr("Open from Yandex Disk…")));
                assert!(is_visible("Cold Opening"));
            }
        }
    }
}
