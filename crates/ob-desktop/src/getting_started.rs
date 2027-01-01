//! A non-modal tour that spotlights the live controls for each lesson.

use eframe::egui;

use crate::{
    locale::{message, tr},
    theme,
};

pub(super) const MENU_LABEL: &str = "Getting Started";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum OfferAction {
    Start,
    Dismiss,
}

pub(super) fn offer_ui(ui: &mut egui::Ui) -> Option<OfferAction> {
    let mut action = None;
    let frame = theme::guide_frame(ui.ctx());
    egui::Panel::bottom("getting_started_offer")
        .default_size(62.0)
        .max_size(76.0)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui
                    .add(theme::primary_button(ui, tr("Start walkthrough")))
                    .clicked()
                {
                    action = Some(OfferAction::Start);
                }
                if ui.add(theme::secondary_button(tr("Dismiss"))).clicked() {
                    action = Some(OfferAction::Dismiss);
                }
                ui.add_space(12.0);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(theme::bold(tr("Your new budget is ready")));
                        ui.label(tr(
                            "Take a short tour of categories, accounts, and planning your first month.",
                        ));
                    });
                });
            });
        });
    action
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Budget,
    Account,
    AddAccount,
}

struct Lesson {
    title: &'static str,
    body: &'static str,
    action: Target,
}

const LESSONS: &[Lesson] = &[
    Lesson {
        title: "Meet your budget",
        body: "Budgeted is what you assign. Outflows is what you spend. Balance is what’s left.",
        action: Target::Budget,
    },
    Lesson {
        title: "Choose your categories",
        body: "Expand a group to see its categories. Use + to add a group or category.",
        action: Target::Budget,
    },
    Lesson {
        title: "Add your first account",
        body: "Add an on-budget account with its current balance and date to continue.",
        action: Target::AddAccount,
    },
    Lesson {
        title: "Check the starting balance",
        body: "Check the account’s starting balance in its register.",
        action: Target::Account,
    },
    Lesson {
        title: "Give Every Dollar a Job",
        body: "Assign money in the Budgeted column, starting with what you need before payday.",
        action: Target::Budget,
    },
    Lesson {
        title: "Save for a Rainy Day",
        body: "Set aside a little each month for future bills. Unspent amounts carry forward.",
        action: Target::Budget,
    },
    Lesson {
        title: "Roll with the Punches",
        body: "Open an overspent category’s balance and use Cover Overspending to move money.",
        action: Target::Budget,
    },
    Lesson {
        title: "Live on Last Month’s Income",
        body: "After covering this month’s bills, set aside what you can for next month.",
        action: Target::Budget,
    },
];

/// Geometry from the current frame. Offscreen controls are omitted so scrolling
/// and resizing never leave a spotlight floating over unrelated content.
#[derive(Default)]
pub(crate) struct Regions {
    pub budget_nav: Option<egui::Rect>,
    pub accounts_nav: Option<egui::Rect>,
    pub add_account: Option<egui::Rect>,
    pub sidebar: Option<egui::Rect>,
    pub register: Option<egui::Rect>,
    pub overview: Option<egui::Rect>,
    pub categories: Option<egui::Rect>,
    pub summary: Option<egui::Rect>,
    pub month_strip: Option<egui::Rect>,
    pub budgeted: Option<egui::Rect>,
    pub balances: Option<egui::Rect>,
}

impl Regions {
    pub fn visible(rect: egui::Rect, ui: &egui::Ui) -> Option<egui::Rect> {
        let visible = rect.intersect(ui.clip_rect());
        visible.is_positive().then_some(visible)
    }
}

/// Partition a rectangular workspace into four strips around a transparent hole.
fn shade_around(rect: egui::Rect, hole: egui::Rect) -> [egui::Rect; 4] {
    use egui::{pos2, Rect};
    [
        Rect::from_min_max(rect.min, pos2(rect.right(), hole.top())),
        Rect::from_min_max(pos2(rect.left(), hole.bottom()), rect.max),
        Rect::from_min_max(
            pos2(rect.left(), hole.top()),
            pos2(hole.left(), hole.bottom()),
        ),
        Rect::from_min_max(
            pos2(hole.right(), hole.top()),
            pos2(rect.right(), hole.bottom()),
        ),
    ]
}

#[derive(Default)]
pub(super) struct Tour {
    page: usize,
}

pub(super) enum Outcome {
    Keep,
    Close,
    Navigate(Target),
}

impl Tour {
    pub(super) fn spotlight(&self, ctx: &egui::Context, workspace: egui::Rect, regions: &Regions) {
        let (primary, secondary) = match self.page {
            0 => (regions.overview, None),
            1 => (regions.categories, None),
            2 => (regions.add_account.or(regions.sidebar), None),
            3 => (regions.register.or(regions.accounts_nav), None),
            4 => (regions.summary, regions.budgeted),
            5 => (regions.categories, regions.budgeted),
            6 => (regions.categories, regions.balances),
            _ => (regions.summary, regions.month_strip),
        };
        let regions = [primary.or(regions.budget_nav), secondary];
        let holes: Vec<_> = regions
            .into_iter()
            .flatten()
            .map(|rect| rect.intersect(workspace))
            .filter(|rect| rect.is_positive())
            .collect();
        if holes.is_empty() {
            return;
        }
        // A painter layer has no input target. The actual controls underneath
        // keep their pointer, keyboard and accessibility behavior.
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("getting_started_spotlight"),
        ));
        let mut shaded = vec![workspace];
        for hole in &holes {
            shaded = shaded
                .into_iter()
                .flat_map(|rect| {
                    let intersection = rect.intersect(*hole);
                    if intersection.is_positive() {
                        shade_around(rect, intersection)
                            .into_iter()
                            .filter(egui::Rect::is_positive)
                            .collect()
                    } else {
                        vec![rect]
                    }
                })
                .collect();
        }
        for strip in shaded {
            painter.rect_filled(strip, 0, egui::Color32::from_black_alpha(157));
        }
        for hole in holes {
            painter.rect_stroke(
                hole,
                4,
                egui::Stroke::new(2.0, egui::Color32::from_rgb(122, 215, 220)),
                egui::StrokeKind::Inside,
            );
        }
    }

    pub(super) fn account_added(&mut self) {
        if LESSONS[self.page].action == Target::AddAccount {
            self.page += 1;
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, has_budget_account: bool) -> Outcome {
        let page = self.page;
        let lesson = &LESSONS[page];
        let can_advance = lesson.action != Target::AddAccount || has_budget_account;
        let mut outcome = Outcome::Keep;
        let frame = theme::guide_frame(ui.ctx());
        egui::Panel::bottom("getting_started_guide")
            .default_size(62.0)
            .max_size(84.0)
            .show_separator_line(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let last = self.page + 1 == LESSONS.len();
                    let next = theme::primary_button(ui, tr(if last { "Done" } else { "Next" }));
                    if ui.add_enabled(can_advance, next).clicked() {
                        if last {
                            outcome = Outcome::Close;
                        } else {
                            self.page += 1;
                            if LESSONS[self.page].action != Target::AddAccount {
                                outcome = Outcome::Navigate(LESSONS[self.page].action);
                            }
                        }
                    }
                    if ui
                        .add_enabled(self.page > 0, theme::secondary_button(tr("Back")))
                        .clicked()
                    {
                        self.page -= 1;
                        if LESSONS[self.page].action != Target::AddAccount {
                            outcome = Outcome::Navigate(LESSONS[self.page].action);
                        }
                    }
                    if !last && ui.add(theme::secondary_button(tr("Close guide"))).clicked() {
                        outcome = Outcome::Close;
                    }
                    ui.add_space(12.0);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(theme::bold(tr(lesson.title)));
                            ui.label(
                                egui::RichText::new(message(
                                    "Step {0} of {1}",
                                    &[&(page + 1).to_string(), &LESSONS.len().to_string()],
                                ))
                                .size(14.0)
                                .color(theme::ink().text),
                            );
                        });
                        ui.colored_label(theme::ink().text, tr(lesson.body));
                        });
                    });
                });
            });
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotlight_shades_only_the_area_outside_the_hole() {
        let workspace = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
        let hole = egui::Rect::from_min_max(egui::pos2(20.0, 30.0), egui::pos2(80.0, 70.0));
        let strips = shade_around(workspace, hole);
        assert!(strips
            .iter()
            .all(|strip| !strip.intersect(hole).is_positive()));
        assert_eq!(
            strips.iter().map(|strip| strip.area()).sum::<f32>() + hole.area(),
            workspace.area()
        );
    }

    #[test]
    fn spotlight_does_not_intercept_the_highlighted_control() {
        let ctx = egui::Context::default();
        let workspace = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 560.0));
        let control = egui::Rect::from_min_size(egui::pos2(40.0, 60.0), egui::vec2(120.0, 30.0));
        let tour = Tour { page: 2 };
        let mut clicked = false;
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(workspace),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                clicked |= ui.put(control, egui::Button::new("Add Account")).clicked();
                tour.spotlight(
                    &ctx,
                    workspace,
                    &Regions {
                        add_account: Some(control),
                        ..Default::default()
                    },
                );
            })
            .textures_delta
            .clear();
        };
        frame(vec![]);
        let pos = control.center();
        frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(clicked);
    }

    #[test]
    fn tour_buttons_advance_and_go_back() {
        fn frame(
            ctx: &egui::Context,
            tour: &mut Tour,
            has_budget_account: bool,
            events: Vec<egui::Event>,
        ) -> (egui::FullOutput, Outcome) {
            let mut outcome = Outcome::Keep;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 560.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| outcome = tour.show(ui, has_budget_account),
            );
            output.textures_delta.clear();
            (output, outcome)
        }
        fn click(
            ctx: &egui::Context,
            tour: &mut Tour,
            label: &str,
            has_budget_account: bool,
        ) -> Outcome {
            frame(ctx, tour, has_budget_account, vec![]);
            let (output, _) = frame(ctx, tour, has_budget_account, vec![]);
            let center = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect(label);
            frame(
                ctx,
                tour,
                has_budget_account,
                vec![egui::Event::PointerMoved(center)],
            );
            let event = |pressed| egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(ctx, tour, has_budget_account, vec![event(true)]);
            frame(ctx, tour, has_budget_account, vec![event(false)]).1
        }

        let ctx = egui::Context::default();
        let mut tour = Tour::default();
        click(&ctx, &mut tour, "Next", false);
        assert_eq!(tour.page, 1);
        click(&ctx, &mut tour, "Next", false);
        assert_eq!(tour.page, 2);
        click(&ctx, &mut tour, "Back", false);
        assert_eq!(tour.page, 1);
        click(&ctx, &mut tour, "Next", false);
        assert!(matches!(
            click(&ctx, &mut tour, "Next", false),
            Outcome::Keep
        ));
        assert_eq!(tour.page, 2);
        assert!(matches!(
            click(&ctx, &mut tour, "Next", true),
            Outcome::Navigate(Target::Account)
        ));
        assert_eq!(tour.page, 3);
        tour.page = LESSONS.len() - 1;
        assert!(matches!(
            click(&ctx, &mut tour, "Done", true),
            Outcome::Close
        ));
    }

    #[test]
    fn creating_an_account_advances_only_the_account_lesson() {
        let mut tour = Tour { page: 2 };
        tour.account_added();
        assert_eq!(LESSONS[tour.page].title, "Check the starting balance");
        tour.account_added();
        assert_eq!(tour.page, 3);
    }

    #[test]
    fn tour_renders_each_lesson_and_its_navigation() {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 560.0),
            )),
            ..Default::default()
        };
        for (page, lesson) in LESSONS.iter().enumerate() {
            let mut tour = Tour { page };
            let mut render = || {
                ctx.run_ui(input.clone(), |ui| {
                    let height = ui.available_height();
                    tour.show(ui, false);
                    assert!(
                        height - ui.available_height() <= 72.0,
                        "page {page} is too tall"
                    );
                })
            };
            render().textures_delta.clear();
            let mut output = render();
            output.textures_delta.clear();
            let next = if page + 1 == LESSONS.len() {
                "Done"
            } else {
                "Next"
            };
            for label in [lesson.title, lesson.body, "Back", next] {
                assert!(
                    output.shapes.iter().any(|shape| matches!(&shape.shape,
                        egui::Shape::Text(text) if text.galley.text() == label
                            && shape.clip_rect.contains_rect(text.visual_bounding_rect())
                    )),
                    "{label} is missing or clipped on page {page}"
                );
            }
        }
    }
}
