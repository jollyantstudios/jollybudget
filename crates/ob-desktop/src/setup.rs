//! The setup overlay collects preferences before any package is written.

use std::collections::HashSet;

use eframe::egui;
use ob_app::package::StarterTemplate;
use ob_cloud::ProviderKind;
use ob_model::MasterCategory;

use crate::{
    locale::{category_name, tr},
    mirror, properties, theme,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Destination {
    Local,
    Cloud(ProviderKind),
    ICloud,
}

impl Destination {
    fn label(self) -> &'static str {
        match self {
            Self::Local => tr("Only on this computer"),
            Self::Cloud(provider) => provider.name(),
            Self::ICloud => "iCloud Drive",
        }
    }
}

pub(crate) enum Outcome {
    Pending,
    Cancel,
    Create,
}

pub(crate) struct Setup {
    pub name: String,
    pub destination: Destination,
    pub currency: String,
    pub number_locale: String,
    pub date_locale: String,
    pub error: Option<String>,
    query: String,
    focus_name: bool,
    modal_id: egui::Id,
    template: StarterTemplate,
    personal: Vec<MasterCategory>,
    business: Vec<MasterCategory>,
    excluded: HashSet<String>,
}

impl Setup {
    pub fn new() -> serde_json::Result<Self> {
        let locale = crate::locale::system_regional_locale();
        let currency = ob_app::format::currency_for_locale(&locale).unwrap_or("USD");
        Ok(Self {
            name: String::new(),
            destination: Destination::Local,
            currency: currency.to_owned(),
            number_locale: locale.clone(),
            date_locale: locale,
            error: None,
            query: String::new(),
            focus_name: true,
            modal_id: egui::Id::unique(("new_budget_setup", std::time::Instant::now())),
            template: StarterTemplate::Personal,
            personal: StarterTemplate::Personal.categories()?,
            business: StarterTemplate::Business.categories()?,
            excluded: HashSet::new(),
        })
    }

    pub fn package_name(&self) -> Option<String> {
        let name = self.name.trim();
        let stem = name
            .get(..name.len().saturating_sub(".ynab4".len()))
            .filter(|stem| name[stem.len()..].eq_ignore_ascii_case(".ynab4"))
            .unwrap_or(name);
        if stem.is_empty()
            || stem.ends_with(['.', ' '])
            || stem
                .chars()
                .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
        {
            return None;
        }
        Some(format!("{stem}.ynab4"))
    }

    pub fn show(&mut self, ui: &egui::Ui) -> Outcome {
        let ctx = ui.ctx();
        let viewport = ctx.content_rect();
        let frame = crate::theme::overlay_frame(ui.ctx());
        let modal = theme::modal(ctx, self.modal_id)
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((viewport.width() - 64.0).clamp(240.0, 560.0));
                theme::overlay_heading(ui, tr("New Budget"));
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .max_height((viewport.height() - 154.0).max(64.0))
                    .show(ui, |ui| self.fields(ui));
                if let Some(error) = &self.error {
                    ui.add_space(6.0);
                    ui.colored_label(theme::ink().negative, error);
                }
                ui.add_space(6.0);
                ui.separator();
                theme::dialog_footer(ui, |ui| {
                    let create = theme::primary_button(ui, tr("Create a new budget"));
                    if ui
                        .add_enabled(self.package_name().is_some(), create)
                        .clicked()
                    {
                        Outcome::Create
                    } else if ui.add(theme::secondary_button(tr("Cancel"))).clicked() {
                        Outcome::Cancel
                    } else {
                        Outcome::Pending
                    }
                })
            });
        if modal.should_close() {
            Outcome::Cancel
        } else {
            modal.inner
        }
    }

    fn fields(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::bold(tr("Budget name")));
        let name = mirror::text_edit(
            ui,
            egui::TextEdit::singleline(&mut self.name)
                .hint_text(tr("Enter a budget name."))
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut self.focus_name) {
            name.request_focus();
        }
        if name.changed() {
            self.error = None;
        }

        ui.add_space(12.0);
        ui.label(theme::bold(tr("Sync")));
        let previous = self.destination;
        egui::ComboBox::from_id_salt("setup_destination")
            .width(ui.available_width())
            .selected_text(self.destination.label())
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut self.destination,
                    Destination::Local,
                    Destination::Local.label(),
                );
                for provider in [
                    ProviderKind::Dropbox,
                    ProviderKind::GoogleDrive,
                    ProviderKind::YandexDisk,
                ] {
                    ui.selectable_value(
                        &mut self.destination,
                        Destination::Cloud(provider),
                        provider.name(),
                    );
                }
                if cfg!(target_os = "macos") {
                    ui.selectable_value(
                        &mut self.destination,
                        Destination::ICloud,
                        Destination::ICloud.label(),
                    );
                }
            });
        if self.destination != previous {
            self.error = None;
        }

        ui.add_space(12.0);
        self.category_fields(ui);

        ui.add_space(12.0);
        ui.label(theme::bold(tr("Formats")));
        properties::format_fields(
            ui,
            &mut self.currency,
            &mut self.number_locale,
            &mut self.date_locale,
            &mut self.query,
        );
    }

    fn category_fields(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::bold(tr("Categories")));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.radio_value(
                &mut self.template,
                StarterTemplate::Personal,
                tr("Personal/Family"),
            );
            ui.radio_value(
                &mut self.template,
                StarterTemplate::Business,
                tr("Small Business"),
            );
        });
        let groups = match self.template {
            StarterTemplate::Personal => &self.personal,
            StarterTemplate::Business => &self.business,
        };
        egui::CollapsingHeader::new(tr("Starting categories"))
            .id_salt(self.template)
            .show(ui, |ui| {
                for group in groups.iter().filter(|group| !group.subs().is_empty()) {
                    let id = &group.header.entity_id;
                    egui::CollapsingHeader::new(category_name(id, &group.name))
                        .id_salt(id)
                        .show(ui, |ui| {
                            for category in group.subs() {
                                let id = &category.header.entity_id;
                                let mut enabled = !self.excluded.contains(id);
                                if ui
                                    .checkbox(&mut enabled, category_name(id, &category.name))
                                    .changed()
                                {
                                    if enabled {
                                        self.excluded.remove(id);
                                    } else {
                                        self.excluded.insert(id.clone());
                                    }
                                }
                            }
                        });
                }
            });
    }

    pub fn selected_categories(&self) -> Vec<MasterCategory> {
        let groups = match self.template {
            StarterTemplate::Personal => &self.personal,
            StarterTemplate::Business => &self.business,
        };
        groups
            .iter()
            .cloned()
            .filter_map(|mut group| {
                if group.header.entity_id == ob_model::ids::HIDDEN_MASTER {
                    // The internal Hidden Categories group is required even for an empty budget.
                    return Some(group);
                }
                let categories = group.sub_categories.as_mut()?;
                categories.retain(|category| !self.excluded.contains(&category.header.entity_id));
                (!categories.is_empty()).then_some(group)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_keeps_the_footer_visible() {
        let mut setup = Setup::new().unwrap();
        for viewport in [egui::vec2(960.0, 640.0), egui::vec2(440.0, 420.0)] {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, viewport)),
                ..Default::default()
            };
            let mut render = || {
                ctx.run_ui(input.clone(), |ui| {
                    setup.show(ui);
                })
            };
            render().textures_delta.clear();
            let mut output = render();
            output.textures_delta.clear();
            for label in ["New Budget", "Categories", "Cancel", "Create a new budget"] {
                assert!(
                    output.shapes.iter().any(|shape| {
                        let egui::Shape::Text(text) = &shape.shape else {
                            return false;
                        };
                        text.galley.text() == label
                            && shape.clip_rect.contains_rect(text.visual_bounding_rect())
                    }),
                    "{label} was clipped at {viewport:?}"
                );
            }
        }
    }

    #[test]
    fn both_templates_start_selected_and_business_choices_round_trip() -> anyhow::Result<()> {
        let mut setup = Setup::new()?;
        let count =
            |groups: &[MasterCategory]| groups.iter().map(|g| g.subs().len()).sum::<usize>();
        assert_eq!(count(&setup.selected_categories()), 29);
        let personal_id = setup.personal[1].subs()[0].header.entity_id.clone();
        setup.excluded.insert(personal_id);
        assert_eq!(count(&setup.selected_categories()), 28);

        setup.template = StarterTemplate::Business;
        assert_eq!(count(&setup.selected_categories()), 20);
        let business_id = |group: &str, category: &str| {
            setup
                .business
                .iter()
                .find(|g| g.name == group)
                .unwrap()
                .subs()
                .iter()
                .find(|c| c.name == category)
                .unwrap()
                .header
                .entity_id
                .clone()
        };
        setup.excluded.insert(business_id("Services", "Other"));
        for label in ["Unemployment", "Payroll", "Quarterlies"] {
            setup
                .excluded
                .insert(business_id("Taxes & Licenses", label));
        }
        let selected = setup.selected_categories();
        let device = ob_format::DeviceIdentity::generate("Setup test");
        let path = std::env::temp_dir().join(format!("ob-business-{}.ynab4", device.guid));
        ob_app::package::create_budget_with_categories(
            &path,
            &device,
            "en_US",
            "en_GB",
            Some("USD"),
            &selected,
        )?;
        let loaded = ob_format::open(&path);
        std::fs::remove_dir_all(&path)?;
        let loaded = loaded?;
        assert!(loaded.report.conflicts.is_empty() && loaded.report.orphans.is_empty());
        let groups = loaded.budget.master_categories;
        assert_eq!(count(&groups), 16);
        assert_eq!(groups[0].header.entity_id, ob_model::ids::HIDDEN_MASTER);
        assert!(!groups.iter().any(|g| g.name == "Taxes & Licenses"));
        let services = groups.iter().find(|g| g.name == "Services").unwrap();
        let travel = groups.iter().find(|g| g.name == "Travel").unwrap();
        assert!(!services.subs().iter().any(|c| c.name == "Other"));
        assert!(travel.subs().iter().any(|c| c.name == "Other"));

        setup.template = StarterTemplate::Personal;
        assert_eq!(count(&setup.selected_categories()), 28);
        Ok(())
    }

    #[test]
    fn package_name_stays_in_the_selected_directory() {
        let mut setup = Setup::new().unwrap();
        for name in [
            "",
            "  ",
            "..",
            "../Budget",
            r"Work\Budget",
            ".ynab4",
            "Work..",
        ] {
            setup.name = name.to_owned();
            assert_eq!(setup.package_name(), None, "{name}");
        }
        setup.name = "家計簿.YNAB4 ".to_owned();
        assert_eq!(setup.package_name().as_deref(), Some("家計簿.ynab4"));
    }
}
