//! Status for the open budget's storage, independent of general app messages.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, vec2};
use ob_cloud::ProviderKind;

use crate::{
    locale::{message, tr},
    theme,
};

pub(crate) enum Status {
    Local,
    Folder(&'static str),
    Linking(ProviderKind),
    Synced(ProviderKind),
    Failed(&'static str, String),
    /// Linked, but this computer has no sign-in for the provider.
    SignedOut(ProviderKind, String),
}

impl Status {
    /// Draws the badge; true when its Sign in button was pressed.
    pub(crate) fn show(&self, ui: &mut egui::Ui) -> bool {
        let mut sign_in = false;
        theme::side_panel(ui.ctx()).show(ui, |ui| {
            theme::grain(ui.painter(), ui.max_rect().expand2(egui::vec2(7.0, 5.0)), 5, 0.6);
            ui.set_width(ui.available_width());
            ui.visuals_mut().override_text_color = Some(theme::ink().side_text);
            let label = match self {
                Self::Local => tr("Only on this computer").to_owned(),
                Self::Folder(label) | Self::Failed(label, _) => (*label).to_owned(),
                Self::SignedOut(provider, _) => provider.name().to_owned(),
                Self::Linking(provider) => format!("{} · {}", provider.name(), tr("syncing…")),
                Self::Synced(provider) => format!("{} {}", tr("Synced with"), provider.name()),
            };
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(34.0, 25.0), egui::Sense::hover());
                self.paint(ui, rect.min);
                ui.label(theme::bold(label).size(14.0));
            });
            if let Self::Failed(_, reason) | Self::SignedOut(_, reason) = self {
                ui.add(egui::Label::new(egui::RichText::new(reason).size(13.0)).wrap());
            }
            if let Self::SignedOut(provider, _) = self {
                ui.add_space(4.0);
                // The panel's pale text would not be readable on the button.
                ui.visuals_mut().override_text_color = None;
                let label = message("Sign in to {0}…", &[provider.name()]);
                sign_in = ui.add(theme::secondary_button(&label)).clicked();
            }
        });
        sign_in
    }

    fn paint(&self, ui: &egui::Ui, origin: Pos2) {
        let painter = ui.painter();
        let point = |x, y| origin + vec2(x, y);
        let white = Color32::from_rgb(246, 249, 248);
        if matches!(self, Self::Local) {
            let line = Stroke::new(1.7, theme::ink().side_text);
            painter.rect_stroke(
                Rect::from_min_max(point(4.0, 4.0), point(30.0, 18.0)),
                2,
                line,
                StrokeKind::Inside,
            );
            painter.line_segment([point(17.0, 18.0), point(17.0, 22.0)], line);
            painter.line_segment([point(11.0, 22.0), point(23.0, 22.0)], line);
            return;
        }

        let cloud = |extra: f32, color| {
            painter.circle_filled(point(9.0, 15.0), 6.0 + extra, color);
            painter.circle_filled(point(16.0, 10.0), 8.0 + extra, color);
            painter.circle_filled(point(24.0, 14.0), 7.0 + extra, color);
            painter.rect_filled(
                Rect::from_min_max(point(8.0, 14.0), point(25.0, 21.0)).expand(extra),
                4,
                color,
            );
        };
        if matches!(self, Self::Failed(..) | Self::SignedOut(..)) {
            cloud(1.7, Color32::from_rgb(255, 105, 105));
            cloud(0.0, Color32::from_rgb(119, 124, 130));
        } else {
            cloud(0.0, white);
        }
        let Self::Synced(provider) = self else {
            return;
        };
        let logo = provider_logo(ui.ctx(), *provider);
        let size = logo.resolution_vec2();
        let mark = Rect::from_center_size(point(17.0, 13.0), size * (15.0 / size.x.max(size.y)));
        painter.image(
            logo.id(),
            mark,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        // The green check is the only colored part of the success badge.
        let center = point(if crate::mirror::active() { 5.0 } else { 29.0 }, 19.0);
        painter.circle_filled(center, 5.0, Color32::from_rgb(0, 112, 62));
        let direction = if crate::mirror::active() { -1.0 } else { 1.0 };
        painter.add(egui::Shape::line(
            vec![
                center + vec2(-2.2 * direction, 0.0),
                center + vec2(-0.6 * direction, 1.6),
                center + vec2(2.3 * direction, -1.6),
            ],
            Stroke::new(1.2, Color32::WHITE),
        ));
    }
}

fn provider_logo(ctx: &egui::Context, provider: ProviderKind) -> egui::TextureHandle {
    let id = egui::Id::unique(("sidebar_provider_logo", provider));
    if let Some(logo) = ctx.data_mut(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return logo;
    }
    let png: &[u8] = match provider {
        ProviderKind::Dropbox => include_bytes!("../assets/provider-dropbox.png"),
        ProviderKind::GoogleDrive => include_bytes!("../assets/provider-google-drive.png"),
        ProviderKind::YandexDisk => include_bytes!("../assets/provider-yandex-disk.png"),
    };
    let mut icon = eframe::icon_data::from_png_bytes(png).expect("valid provider logo");
    for pixel in icon.rgba.chunks_exact_mut(4) {
        let [red, green, blue] = [pixel[0], pixel[1], pixel[2]];
        let luminance =
            ((54 * u16::from(red) + 183 * u16::from(green) + 19 * u16::from(blue)) / 256) as u8;
        // Darken saturated colors so pale brand details remain visible on white.
        // Neutral details and the original transparency keep their values.
        let chroma = red.max(green).max(blue) - red.min(green).min(blue);
        pixel[..3].fill(luminance.saturating_sub(chroma / 3));
    }
    let logo = ctx.load_texture(
        provider.name(),
        egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        ),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|data| data.insert_temp(id, logo.clone()));
    logo
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_provider_logos_load_distinct_grayscale_textures() {
        let ctx = egui::Context::default();
        let ids: std::collections::HashSet<_> = [
            ProviderKind::Dropbox,
            ProviderKind::GoogleDrive,
            ProviderKind::YandexDisk,
        ]
        .into_iter()
        .map(|provider| {
            let logo = provider_logo(&ctx, provider);
            assert_eq!(logo.id(), provider_logo(&ctx, provider).id());
            logo.id()
        })
        .collect();
        assert_eq!(ids.len(), 3);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        for (id, deltas) in &output.textures_delta.set {
            if ids.contains(id) {
                let egui::ImageData::Color(image) = &deltas[0].image;
                assert!(
                    image
                        .pixels()
                        .iter()
                        .all(|pixel| { pixel.r() == pixel.g() && pixel.g() == pixel.b() })
                );
            }
        }
        assert_eq!(
            output
                .textures_delta
                .set
                .iter()
                .filter(|(id, _)| ids.contains(id))
                .count(),
            3
        );
        output.textures_delta.clear();
    }

    #[test]
    fn sidebar_shows_the_failure_reason_below_the_provider() {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(740.0, 480.0))),
            ..Default::default()
        };
        let render = || {
            ctx.run_ui(input.clone(), |ui| {
                egui::Panel::left("test_accounts")
                    .exact_size(220.0)
                    .show(ui, |ui| {
                        egui::Panel::bottom("test_sync").show(ui, |ui| {
                            Status::Failed("Dropbox", "Sign in again.".to_owned()).show(ui);
                        });
                        ui.label("Budget");
                    });
            })
        };
        render().textures_delta.clear();
        let mut output = render();
        output.textures_delta.clear();
        let label_y = |label| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.text() == label
                            && shape.clip_rect.contains_rect(text.visual_bounding_rect()) =>
                    {
                        Some(text.pos.y)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{label} is missing or clipped"))
        };
        assert!(label_y("Budget") < label_y("Dropbox"));
        assert!(label_y("Dropbox") < label_y("Sign in again."));
    }

    #[test]
    fn signed_out_badge_offers_the_way_back_in() {
        let ctx = egui::Context::default();
        let status = Status::SignedOut(ProviderKind::GoogleDrive, "Signed out.".to_owned());
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut pressed = false;
            let mut output = ctx.run_ui(input, |ui| pressed = status.show(ui));
            output.textures_delta.clear();
            let label = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Sign in to Google Drive…" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            });
            (pressed, label)
        };
        frame(Vec::new());
        let at = frame(Vec::new()).1.expect("the button is missing");
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(vec![button(true)]);
        assert!(frame(vec![button(false)]).0);
    }
}
