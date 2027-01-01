//! Budget Properties: a dialog over the budget in three groups, ordered by who a change
//! affects. Formats are saved in the budget, so every device uses them. Time format and
//! language belong to this computer. Sync shows where the budget lives and what can be done
//! about it. Save is enabled only when something changed; Escape or a click outside cancels
//! when nothing has.

use eframe::egui;
use ob_app::{Formats, Session};
use ob_cloud::ProviderKind;
use ob_model::{Date, Money};

use crate::{
    locale::{language, message, tr, Language},
    theme,
};
use ob_app::format::{currencies, currency_for_locale};

const NUMBERS: [(&str, &str); 3] = [
    ("en_US", "9,876,543.21"),
    ("de_DE", "9.876.543,21"),
    ("fr_FR", "9 876 543,21"),
];

const DATES: [(&str, &str); 3] = [
    ("en_GB", "25/07/2015"),
    ("en_US", "07/25/2015"),
    ("ja_JP", "2015/07/25"),
];

/// Width of the label column, and the gap before the controls.
const LABEL_WIDTH: f32 = 120.0;
const FIELD_WIDTH: f32 = 290.0;
/// The height of a dropdown, so labels center on their controls.
const ROW_HEIGHT: f32 = 28.0;

pub enum Outcome {
    Pending,
    Cancel,
    Save,
    /// Copy into the folder the Dropbox desktop app keeps in sync.
    EnableDropbox {
        new_name: bool,
    },
    Upload(ProviderKind),
    Move(ProviderKind),
    SyncNow,
    SignIn(ProviderKind),
    /// Copy the budget out of the cloud and keep only that copy up to date.
    KeepLocal,
}

/// Where the open budget lives, for the Sync group.
pub enum SyncState {
    Local,
    /// In the folder the Dropbox desktop app keeps in sync.
    DropboxFolder,
    ICloudFolder,
    Linked {
        provider: ProviderKind,
        last_sync: Option<String>,
        busy: bool,
        /// Why it isn't up to date: signed out, read-only, or the last sync failed.
        issue: Option<String>,
        signed_in: bool,
    },
}

pub struct Properties {
    name: String,
    pub currency: String,
    pub code: String,
    original_code: String,
    original_number: String,
    query: String,
    pub language: Option<Language>,
    original_language: Option<Language>,
    pub time_24: bool,
    original_time_24: bool,
    pub date: String,
    original_date: String,
    pub error: Option<String>,
    pub dropbox_name_conflict: bool,
}

impl Properties {
    pub fn new(session: &Session, time_24: bool, language_override: Option<Language>) -> Self {
        let metadata = session.budget().budget_meta_data.as_ref();
        let currency = metadata
            .and_then(|meta| meta.currency_locale.clone())
            .unwrap_or_else(|| "en_US".into());
        let code = metadata
            .and_then(|meta| meta.currency_iso_symbol.clone())
            .filter(|code| !code.is_empty())
            .unwrap_or_else(|| currency_for_locale(&currency).unwrap_or("USD").into());
        let date = metadata
            .and_then(|meta| meta.date_locale.clone())
            .unwrap_or_else(|| "en_US".into());
        Self {
            name: session.name(),
            original_number: currency.clone(),
            currency,
            original_code: code.clone(),
            code,
            query: String::new(),
            language: language_override,
            original_language: language_override,
            time_24,
            original_time_24: time_24,
            original_date: date.clone(),
            date,
            error: None,
            dropbox_name_conflict: false,
        }
    }

    pub fn budget_format_changed(&self) -> bool {
        self.changed_code().is_some() || self.date != self.original_date
    }

    pub fn changed_code(&self) -> Option<&str> {
        (self.original_code != self.code || self.original_number != self.currency)
            .then_some(&self.code)
    }

    /// True when Save has something to do.
    pub fn changed(&self) -> bool {
        self.budget_format_changed()
            || self.time_24 != self.original_time_24
            || self.language != self.original_language
    }

    pub fn show(&mut self, ctx: &egui::Context, sync: &SyncState) -> Outcome {
        let mut outcome = Outcome::Pending;
        let max_height = (ctx.content_rect().height() - 160.0).max(240.0);
        let dialog = crate::theme::modal(ctx, egui::Id::unique("budget_properties"));
        let modal = dialog.show(ctx, |ui| {
            ui.set_width(LABEL_WIDTH + FIELD_WIDTH + 40.0);
            theme::overlay_heading(ui, tr("Budget Properties"));
            ui.add(egui::Label::new(theme::bold(&self.name)).truncate())
                .on_hover_text(&self.name);
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .max_height(max_height)
                .show(ui, |ui| {
                    self.formats(ui);
                    ui.add_space(14.0);
                    self.this_computer(ui);
                    ui.add_space(14.0);
                    if let Some(chosen) = self.sync(ui, sync) {
                        outcome = chosen;
                    }
                });
            ui.add_space(10.0);
            if let Some(error) = &self.error {
                ui.colored_label(theme::ink().negative, error);
                ui.add_space(4.0);
            }
            ui.separator();
            theme::dialog_footer(ui, |ui| {
                let changed = self.changed();
                if ui
                    .add_enabled(changed, theme::primary_button(ui, tr("Save")))
                    .on_disabled_hover_text(tr("Nothing has changed."))
                    .clicked()
                {
                    outcome = Outcome::Save;
                }
                if ui.add(theme::secondary_button(tr("Cancel"))).clicked() {
                    outcome = Outcome::Cancel;
                }
            });
        });
        // Escape or a click outside closes it, unless that would throw away changes.
        if matches!(outcome, Outcome::Pending) && modal.should_close() && !self.changed() {
            outcome = Outcome::Cancel;
        }
        outcome
    }

    /// Currency, numbers and dates: saved in the budget.
    fn formats(&mut self, ui: &mut egui::Ui) {
        section(
            ui,
            tr("Formats"),
            tr("Saved in the budget, so every device shows amounts and dates this way."),
        );
        format_fields(
            ui,
            &mut self.code,
            &mut self.currency,
            &mut self.date,
            &mut self.query,
        );
    }

    /// Time format and language: only this computer.
    fn this_computer(&mut self, ui: &mut egui::Ui) {
        section(
            ui,
            tr("This computer"),
            tr("Only changes how Jolly Budget looks here."),
        );
        row(ui, tr("Time"), |ui| {
            segmented(
                ui,
                &mut self.time_24,
                &[(false, "8:00 PM"), (true, "20:00")],
            );
        });
        row(ui, tr("Language"), |ui| {
            let current = language();
            egui::ComboBox::from_id_salt("budget-language")
                .width(ui.available_width())
                .truncate()
                .selected_text(self.language.map_or_else(
                    || tr("Use system language").to_owned(),
                    |language| language.picker_label(current),
                ))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.language, None, tr("Use system language"));
                    ui.separator();
                    for &option in Language::AVAILABLE {
                        ui.selectable_value(
                            &mut self.language,
                            Some(option),
                            option.picker_label(current),
                        );
                    }
                });
        });
    }

    /// Where the budget lives, with the actions that fit.
    fn sync(&mut self, ui: &mut egui::Ui, sync: &SyncState) -> Option<Outcome> {
        section(
            ui,
            tr("Sync"),
            tr("Keep this budget up to date on your other devices."),
        );
        let mut outcome = None;
        let indent = LABEL_WIDTH + ui.spacing().item_spacing.x;
        match sync {
            SyncState::Linked {
                provider,
                last_sync,
                busy,
                issue,
                signed_in,
            } => {
                status(
                    ui,
                    if issue.is_some() {
                        theme::ink().negative
                    } else {
                        theme::ink().green
                    },
                    &if issue.is_some() {
                        provider.name().to_owned()
                    } else {
                        format!("{} {}", tr("Synced with"), provider.name())
                    },
                    &match (issue, busy, last_sync) {
                        (Some(reason), _, _) => reason.clone(),
                        (None, true, _) => tr("Syncing now…").to_owned(),
                        (None, false, Some(at)) => format!("{} {at}", tr("Last synced at")),
                        (None, false, None) => tr("Waiting for the first sync.").to_owned(),
                    },
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    let (label, action) = if *signed_in {
                        (tr("Sync now").to_owned(), Outcome::SyncNow)
                    } else {
                        (
                            message("Sign in to {0}…", &[provider.name()]),
                            Outcome::SignIn(*provider),
                        )
                    };
                    let button = theme::secondary_button(&label).min_size(egui::vec2(
                        ui.available_width(),
                        theme::ACTION_BUTTON_HEIGHT,
                    ));
                    if ui.add_enabled(!busy, button).clicked() {
                        outcome = Some(action);
                    }
                });
                for other in [
                    ProviderKind::Dropbox,
                    ProviderKind::GoogleDrive,
                    ProviderKind::YandexDisk,
                ]
                .into_iter()
                .filter(|kind| kind != provider)
                {
                    ui.horizontal(|ui| {
                        ui.add_space(indent);
                        let label = format!("{} {}…", tr("Move to"), other.name());
                        let button = theme::secondary_button(&label).min_size(egui::vec2(
                            ui.available_width(),
                            theme::ACTION_BUTTON_HEIGHT,
                        ));
                        if ui.add_enabled(!busy, button).clicked() {
                            outcome = Some(Outcome::Move(other));
                        }
                    });
                }
                stop_syncing(ui, indent, !busy, &mut outcome);
            }
            SyncState::DropboxFolder => {
                status(
                    ui,
                    theme::ink().green,
                    tr("In your Dropbox folder"),
                    tr("The Dropbox desktop app keeps it in sync."),
                );
                stop_syncing(ui, indent, true, &mut outcome);
            }
            SyncState::ICloudFolder => {
                status(
                    ui,
                    theme::ink().green,
                    tr("In iCloud Drive"),
                    tr("macOS keeps it in sync."),
                );
                stop_syncing(ui, indent, true, &mut outcome);
            }
            SyncState::Local => {
                status(
                    ui,
                    ui.visuals().weak_text_color(),
                    tr("Only on this computer"),
                    tr("Upload it to sync with your phone and other computers."),
                );
                ui.add_space(6.0);
                for kind in [
                    ProviderKind::Dropbox,
                    ProviderKind::GoogleDrive,
                    ProviderKind::YandexDisk,
                ] {
                    ui.horizontal(|ui| {
                        ui.add_space(indent);
                        let label = format!("{} {}…", tr("Upload to"), kind.name());
                        let button = theme::secondary_button(&label).min_size(egui::vec2(
                            ui.available_width(),
                            theme::ACTION_BUTTON_HEIGHT,
                        ));
                        if ui.add(button).clicked() {
                            outcome = Some(Outcome::Upload(kind));
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(tr("Using the Dropbox desktop app?")).weak());
                        if ui.link(tr("Copy to your Dropbox folder")).clicked() {
                            outcome = Some(Outcome::EnableDropbox { new_name: false });
                        }
                    });
                });
                if self.dropbox_name_conflict {
                    ui.horizontal(|ui| {
                        ui.add_space(indent);
                        if ui
                            .add(theme::secondary_button(tr(
                                "Copy to Dropbox with a new name",
                            )))
                            .clicked()
                        {
                            outcome = Some(Outcome::EnableDropbox { new_name: true });
                        }
                    });
                }
            }
        }
        outcome
    }
}

/// The way back to a budget that lives on this computer only.
fn stop_syncing(ui: &mut egui::Ui, indent: f32, enabled: bool, outcome: &mut Option<Outcome>) {
    ui.horizontal(|ui| {
        ui.add_space(indent);
        let button = theme::secondary_button(tr("Stop syncing…")).min_size(egui::vec2(
            ui.available_width(),
            theme::ACTION_BUTTON_HEIGHT,
        ));
        if ui.add_enabled(enabled, button).clicked() {
            *outcome = Some(Outcome::KeepLocal);
        }
    });
}

/// A group heading with one line saying what the group affects.
fn section(ui: &mut egui::Ui, title: &str, note: &str) {
    ui.label(theme::bold(title).size(15.0));
    ui.label(egui::RichText::new(note).weak().size(12.5));
    ui.add_space(6.0);
}

/// A label column and a control, so every control lines up.
fn row(ui: &mut egui::Ui, label: &str, control: impl FnOnce(&mut egui::Ui)) {
    if ui.available_width() < LABEL_WIDTH + FIELD_WIDTH + 12.0 {
        if !label.is_empty() {
            ui.label(label);
        }
        control(ui);
        ui.add_space(4.0);
        return;
    }
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LABEL_WIDTH, ROW_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(LABEL_WIDTH);
                ui.label(label);
            },
        );
        control(ui);
    });
    ui.add_space(4.0);
}

/// A dot, a headline and a quieter detail line, aligned with the controls above.
fn status(ui: &mut egui::Ui, color: egui::Color32, headline: &str, detail: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(LABEL_WIDTH, 20.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(egui::pos2(rect.right() - 10.0, rect.center().y), 4.5, color);
        ui.vertical(|ui| {
            ui.label(headline);
            ui.label(egui::RichText::new(detail).weak().size(12.5));
        });
    });
    ui.add_space(6.0);
}

/// Buttons joined into one control, the selected one filled.
fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    let palette = theme::accents(ui.ctx());
    ui.spacing_mut().item_spacing.x = 0.0;
    for (index, (option, label)) in options.iter().enumerate() {
        let selected = *value == *option;
        let radius = 6;
        let corners = match (index, options.len() - 1) {
            (0, _) => egui::CornerRadius {
                nw: radius,
                sw: radius,
                ne: 0,
                se: 0,
            },
            (i, last) if i == last => egui::CornerRadius {
                nw: 0,
                sw: 0,
                ne: radius,
                se: radius,
            },
            _ => egui::CornerRadius::ZERO,
        };
        let text = egui::RichText::new(*label);
        let button = egui::Button::new(if selected {
            text.color(theme::on_action(ui.ctx()))
        } else {
            text
        })
        .corner_radius(corners)
        .min_size(egui::vec2(88.0, 0.0))
        .fill(if selected {
            palette.action
        } else {
            ui.visuals().widgets.inactive.weak_bg_fill
        });
        if ui.add(button).clicked() {
            *value = *option;
        }
    }
}

fn locale_picker(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut String,
    options: &[(&str, &str)],
    fallback: &str,
) {
    let label = options
        .iter()
        .find(|(locale, _)| *locale == value)
        .map_or(fallback, |(_, label)| *label);
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .truncate()
        .selected_text(label)
        .show_ui(ui, |ui| {
            if !options.iter().any(|(locale, _)| *locale == value) {
                // The budget's own format, kept selectable so opening the list doesn't lose it.
                let _ = ui.selectable_label(true, fallback);
            }
            for &(locale, label) in options {
                if ui.selectable_label(locale == value, label).clicked() {
                    *value = locale.into();
                }
            }
        });
}

/// Shared by budget setup and Budget Properties so both offer the same formats.
pub(crate) fn format_fields(
    ui: &mut egui::Ui,
    code: &mut String,
    number: &mut String,
    date: &mut String,
    query: &mut String,
) {
    let name_column = if language() == Language::Spanish {
        2
    } else {
        1
    };
    let label = |entry: &[&str]| format!("{} · {}", entry[name_column], entry[0]);
    row(ui, tr("Currency"), |ui| {
        let selected = currencies()
            .find(|entry| entry[0] == *code)
            .map_or_else(|| code.to_owned(), |entry| label(&entry[..]));
        egui::ComboBox::from_id_salt("currency_code")
            .width(ui.available_width())
            .truncate()
            .selected_text(selected)
            .height(280.0)
            .show_ui(ui, |ui| {
                crate::mirror::text_edit(
                    ui,
                    egui::TextEdit::singleline(query)
                        .hint_text(tr("Search currencies"))
                        .desired_width(f32::INFINITY),
                )
                .request_focus();
                let search = query.trim().to_lowercase();
                for entry in currencies().filter(|entry| {
                    entry[..3]
                        .iter()
                        .any(|text| text.to_lowercase().contains(&search))
                }) {
                    if ui
                        .selectable_label(*code == entry[0], label(&entry[..]))
                        .clicked()
                    {
                        *code = entry[0].into();
                        query.clear();
                        ui.close();
                    }
                }
            });
    });
    let current = Formats::for_locales(date, number);
    let amount = current.amount(Money::from_milli(9_876_543_210));
    row(ui, tr("Numbers"), |ui| {
        locale_picker(ui, "number", number, &NUMBERS, &amount);
    });
    let date_example = current.date(Date::new(2015, 7, 25).expect("valid date"));
    row(ui, tr("Dates"), |ui| {
        locale_picker(ui, "date", date, &DATES, &date_example);
    });
    let formats = Formats::for_settings(date, number, Some(code));
    row(ui, "", |ui| {
        ui.label(
            egui::RichText::new(format!(
                "{}  ·  {}",
                formats.money(Money::from_milli(-1_234_560)),
                formats.date(Date::new(2015, 7, 25).expect("valid date")),
            ))
            .weak(),
        )
        .on_hover_text(tr("How amounts and dates will look."));
    });
}
