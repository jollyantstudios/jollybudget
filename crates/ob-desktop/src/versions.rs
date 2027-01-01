//! File > Load Another Version and File > Make a Fresh Start.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use ob_format::Backup;
use ob_model::Date;

use crate::locale::{message, tr};
use crate::theme;

/// What the dialogs asked for.
pub enum Outcome {
    Pending,
    Cancel,
    Load(Backup),
    FreshStart(Option<Date>),
}

/// The package's backups, read again at most every few seconds while menus are drawn.
#[derive(Default)]
pub struct BackupList {
    cache: RefCell<Option<(PathBuf, Instant, Vec<Backup>)>>,
}

impl BackupList {
    pub fn get(&self, package: &Path) -> Vec<Backup> {
        let mut cache = self.cache.borrow_mut();
        let fresh = cache.as_ref().is_some_and(|(path, read, _)| {
            path == package && read.elapsed() < Duration::from_secs(5)
        });
        if !fresh {
            let list = ob_format::backups(package).unwrap_or_default();
            *cache = Some((package.to_owned(), Instant::now(), list));
        }
        cache
            .as_ref()
            .map(|(_, _, list)| list.clone())
            .unwrap_or_default()
    }

    pub fn forget(&self) {
        *self.cache.borrow_mut() = None;
    }
}

/// A backup's time in this computer's time zone, as the menu lists it.
pub fn backup_label(backup: &Backup, f: &ob_app::Formats, time_24: bool) -> String {
    use chrono::TimeZone;
    let Some(local) = backup
        .unix_time()
        .and_then(|secs| chrono::Local.timestamp_opt(secs, 0).single())
    else {
        return backup.time.clone();
    };
    use chrono::Datelike;
    let date = Date::new(local.year(), local.month() as u8, local.day() as u8)
        .map(|d| f.date(d))
        .unwrap_or_else(|_| backup.time.clone());
    let clock = local.format(if time_24 { "%H:%M" } else { "%-I:%M %p" });
    format!("{date}  {clock}")
}

/// The confirmation before loading a backup.
pub struct LoadVersion {
    pub backup: Backup,
    pub label: String,
    pub error: Option<String>,
}

impl LoadVersion {
    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let mut outcome = Outcome::Pending;
        let modal = crate::theme::modal(ctx, egui::Id::unique("load_version")).show(ctx, |ui| {
            ui.set_width(440.0);
            theme::overlay_heading(ui, tr("Load Another Version"));
            ui.label(message("Load the version saved on {0}?", &[&self.label]));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(tr(
                    "The budget as it is now is backed up first, so you can load it again from this menu. Other devices load the version you choose the next time they open the budget.",
                ))
                .weak(),
            );
            if let Some(error) = &self.error {
                ui.add_space(6.0);
                ui.colored_label(theme::ink().negative, error);
            }
            match buttons(ui, theme::primary_button(ui, tr("Load This Version"))) {
                Some(true) => outcome = Outcome::Load(self.backup.clone()),
                Some(false) => outcome = Outcome::Cancel,
                None => {}
            }
        });
        if matches!(outcome, Outcome::Pending) && modal.should_close() {
            outcome = Outcome::Cancel;
        }
        outcome
    }
}

/// YNAB 4's "Make a fresh start with your budget" dialog.
pub struct FreshStart {
    /// First days of months to offer, newest first.
    pub choices: Vec<Date>,
    pub before: Option<Date>,
    pub error: Option<String>,
}

impl FreshStart {
    pub fn new(session: &ob_app::Session, today: Date) -> Self {
        let first = session
            .budget()
            .transactions
            .iter()
            .filter(|t| !t.header.is_tombstone)
            .map(|t| t.date)
            .min()
            .unwrap_or(today);
        let mut choices = Vec::new();
        let mut month = today.month_of().next();
        while month >= first.month_of().next() && choices.len() < 600 {
            choices.push(month.first_day());
            month = month.prev();
        }
        FreshStart {
            choices,
            before: None,
            error: None,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, f: &ob_app::Formats) -> Outcome {
        let mut outcome = Outcome::Pending;
        let modal = crate::theme::modal(ctx, egui::Id::unique("fresh_start")).show(ctx, |ui| {
            ui.set_width(460.0);
            theme::overlay_heading(ui, tr("Make a fresh start with your budget"));
            ui.horizontal(|ui| {
                ui.label(tr("Delete everything before:"));
                let shown = self.before.map_or_else(|| tr("ALL DATES").to_owned(), |d| f.date(d));
                egui::ComboBox::from_id_salt("fresh_start_date")
                    .selected_text(shown)
                    .width(180.0)
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.before, None, tr("ALL DATES"));
                        for &date in &self.choices {
                            ui.selectable_value(&mut self.before, Some(date), f.date(date));
                        }
                    });
            });
            ui.add_space(8.0);
            ui.label(tr(
                "Your accounts, scheduled transactions and budget categories will be saved and all transactions and budget data will be deleted. This allows you to start budgeting from today without having to do all that setup again. A copy of your current budget will be saved in case you need it later.",
            ));
            if self.before.is_some() {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tr(
                        "Account balances will only count the transactions you keep. Reconcile each account afterwards to set its balance.",
                    ))
                    .weak(),
                );
            }
            if let Some(error) = &self.error {
                ui.add_space(6.0);
                ui.colored_label(theme::ink().negative, error);
            }
            match buttons(ui, theme::danger_button(tr("Make a Fresh Start"))) {
                Some(true) => outcome = Outcome::FreshStart(self.before),
                Some(false) => outcome = Outcome::Cancel,
                None => {}
            }
        });
        if matches!(outcome, Outcome::Pending) && modal.should_close() {
            outcome = Outcome::Cancel;
        }
        outcome
    }
}

/// Cancel and the action, right-aligned with the action first: `Some(true)` for the action,
/// `Some(false)` for Cancel.
fn buttons(ui: &mut egui::Ui, action: theme::Glass) -> Option<bool> {
    theme::dialog_footer(ui, |ui| {
        if ui.add(action).clicked() {
            return Some(true);
        }
        ui.add(theme::secondary_button(tr("Cancel")))
            .clicked()
            .then_some(false)
    })
}
