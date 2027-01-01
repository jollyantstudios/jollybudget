//! The Budget screen, laid out like YNAB 4's: the month strip, a dark summary box per month
//! ("Not Budgeted in Aug … = £10.00 Available to Budget"), the column totals, the category list
//! with master categories in blue bands, and each month's Budgeted, Outflows and Balance, with
//! balances as pills (red with an arrow when overspending is carried forward).

use crate::locale::{category_name, message, month_name, month_year_raw, tr, ui_text};
use std::collections::{HashMap, HashSet};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use ob_app::{BudgetMonth, CategoryGroup, CategoryRow, Formats};
use ob_model::{Money, Month};

use crate::theme::{self, Icon};
use crate::Action;

const STRIP: Color32 = Color32::from_rgb(72, 86, 93);
const STRIP_YEAR: Color32 = Color32::from_rgb(45, 53, 56);
const SUMMARY: Color32 = Color32::from_rgb(60, 70, 77);
const SUMMARY_EDGE: Color32 = Color32::from_rgb(40, 47, 52);
/// The blue rule between Budgeted and Outflows on category rows.
const AVAILABLE: Color32 = Color32::from_rgb(173, 205, 92);
const OVERBUDGETED: Color32 = Color32::from_rgb(226, 141, 135);
const CORNER: Color32 = Color32::from_rgb(240, 210, 60);

const LEFT_W: f32 = 192.0;
/// The narrowest a month column gets; months widen to fill the window, as in YNAB 4.
const MONTH_W: f32 = 300.0;
const MAX_MONTH_W: f32 = 380.0;
/// YNAB 4's budget rows are 22 points high.
const ROW_H: f32 = 22.0;

thread_local! {
    /// This frame's month column width (see `budget_ui`).
    static MONTH_WIDTH: std::cell::Cell<f32> = const { std::cell::Cell::new(MONTH_W) };
}

fn month_w() -> f32 {
    MONTH_WIDTH.with(std::cell::Cell::get)
}

#[derive(Default)]
pub struct BudgetState {
    /// Budgeted amounts being typed, by "month/category".
    pub edits: HashMap<String, String>,
    pub collapsed: HashSet<String>,
    pub new_master: Option<String>,
    new_category: Option<(String, String)>,
    pub money_move: Option<MoneyMove>,
    month_note: Option<(Month, String)>,
    /// The box YNAB 4 opens when a category's name is clicked: rename, note, delete.
    category_edit: Option<CategoryEdit>,
    /// The category whose Quick Budget menu just opened; the app fills `quick_options`.
    pub quick_request: Option<(Month, String)>,
    /// Quick Budget suggestions for one category: option, amount, months an average used.
    pub quick_options: Option<QuickOptions>,
}

pub type QuickOptions = (
    (Month, String),
    Vec<(ob_engine::QuickBudgetPreset, Option<Money>, usize)>,
);

/// YNAB 4's wording for a Quick Budget option.
fn quick_label(preset: ob_engine::QuickBudgetPreset, months: usize, f: &Formats) -> String {
    use ob_engine::QuickBudgetPreset as P;
    match preset {
        P::LastMonthAllocation => tr("Amount budgeted last month").to_owned(),
        P::LastMonthNetSpending => tr("Outflows last month").to_owned(),
        P::AverageOutflows => crate::locale::message(
            "Average outflows for last {0} months",
            &[&months.max(1).to_string()],
        ),
        P::AverageOutflowsYear if months > 0 && months < 12 => crate::locale::message(
            "Average outflows for last year (only {0} months available)",
            &[&months.to_string()],
        ),
        P::AverageOutflowsYear => tr("Average outflows for last year").to_owned(),
        P::ScheduledOutflows => tr("Total scheduled outflows this month").to_owned(),
        P::BalanceToZero => crate::locale::message("Balance to {0}", &[&f.amount(Money::ZERO)]),
    }
}

/// YNAB 4 words three of the options differently in a month's own Quick Budget menu.
fn month_quick_label(
    preset: ob_engine::QuickBudgetPreset,
    months: usize,
    f: &Formats,
) -> String {
    use ob_engine::QuickBudgetPreset as P;
    match preset {
        P::LastMonthAllocation => tr("Budget values used last month").to_owned(),
        P::AverageOutflows => crate::locale::message(
            "Average outflows for the last {0} months",
            &[&months.max(1).to_string()],
        ),
        P::AverageOutflowsYear if months == 0 || months >= 12 => {
            tr("Average outflows for the last year").to_owned()
        }
        _ => quick_label(preset, months, f),
    }
}

struct CategoryEdit {
    id: String,
    master: bool,
    name: String,
    note: String,
    original: (String, String),
    anchor: egui::Pos2,
    /// The click that opened it isn't a click outside it.
    just_opened: bool,
}

impl CategoryEdit {
    fn new(id: &str, master: bool, name: &str, note: Option<&str>, anchor: egui::Pos2) -> Self {
        let note = note.unwrap_or_default().to_owned();
        CategoryEdit {
            id: id.to_owned(),
            master,
            name: name.to_owned(),
            note: note.clone(),
            original: (name.to_owned(), note),
            anchor,
            just_opened: true,
        }
    }
}

impl BudgetState {
    pub fn category_editor_open(&self) -> bool {
        self.new_master.is_some() || self.new_category.is_some() || self.category_edit.is_some()
    }

    pub fn has_draft(&self) -> bool {
        !self.edits.is_empty()
            || self.category_editor_open()
            || self.money_move.is_some()
            || self.month_note.is_some()
    }
}

pub struct MoneyMove {
    month: Month,
    source: String,
    source_name: String,
    cover: bool,
    target: Option<String>,
    amount: String,
    pub error: Option<String>,
}

/// How many months fit side by side.
pub fn months_that_fit(width: f32) -> usize {
    (((width - LEFT_W - 10.0) / MONTH_W).floor() as usize).clamp(1, 5)
}

fn short(m: Month) -> &'static str {
    month_name(m, true)
}

fn text(
    p: &egui::Painter,
    pos: egui::Pos2,
    align: Align2,
    s: impl ToString,
    font: FontId,
    c: Color32,
) {
    p.text(pos, align, s.to_string(), font, c);
}

/// A name in the categories column, cut short with "…" where it would run past the column's edge.
fn name_galley(p: &egui::Painter, name: String, font: FontId) -> std::sync::Arc<egui::Galley> {
    theme::cut_short(name, LEFT_W - 4.0 - 26.0 - 5.0, |text| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, font.clone(), theme::ink().text);
        job.wrap.max_width = LEFT_W - 4.0 - 26.0 - 5.0;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        p.layout_job(job)
    })
}

#[allow(clippy::too_many_arguments)]
pub fn budget_ui(
    ui: &mut egui::Ui,
    first: &mut Month,
    today: Month,
    views: &[BudgetMonth],
    f: &Formats,
    st: &mut BudgetState,
    actions: &mut Vec<Action>,
    regions: &mut crate::getting_started::Regions,
) {
    let n = views.len();
    let fill = ((ui.available_width() - LEFT_W - 10.0) / n.max(1) as f32).clamp(MONTH_W, MAX_MONTH_W);
    MONTH_WIDTH.with(|width| width.set(fill));
    let total_w = LEFT_W + month_w() * n as f32;
    let x0 = ui.max_rect().min.x + ((ui.available_width() - total_w) / 2.0).max(0.0);

    // The month strip: ◀ 2026 Jan … Dec ▶, the shown months in blue, a marker on this month.
    let (strip, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
    {
        // At least wide enough to read the month names; it grows leftwards over the categories.
        let width = (month_w() * n as f32).max(560.0);
        let months_x = x0 + LEFT_W + month_w() * n as f32 - width;
        let arrow_w = 34.0;
        let cells = Rect::from_min_size(
            egui::pos2(months_x + arrow_w, strip.min.y + 2.0),
            Vec2::new(width - 2.0 * arrow_w, 23.0),
        );
        let p = ui.painter();
        theme::gloss(p, cells, 0, STRIP.lerp_to_gamma(Color32::WHITE, 0.06), theme::Shade::Fall);
        let year_w = 50.0;
        let cell_w = (cells.width() - year_w) / 12.0;
        let year = first.year;
        let yr = Rect::from_min_size(cells.min, Vec2::new(year_w, cells.height()));
        p.rect_filled(yr, 0, STRIP_YEAR);
        text(
            p,
            yr.center(),
            Align2::CENTER_CENTER,
            year,
            theme::bold_font(13.0),
            Color32::from_rgb(190, 196, 200),
        );
        let shown: Vec<Month> = views.iter().map(|v| v.month).collect();
        for i in 0..12u8 {
            let m = Month::new(year, i + 1).expect("month");
            let r = Rect::from_min_size(
                egui::pos2(cells.min.x + year_w + cell_w * f32::from(i), cells.min.y),
                Vec2::new(cell_w, cells.height()),
            );
            let resp = ui.interact(r, ui.scope_id().with(("strip", i)), Sense::click());
            crate::access::tab(
                &resp,
                &crate::locale::month_year_raw(m, false),
                shown.contains(&m),
            );
            let p = ui.painter();
            if shown.contains(&m) {
                theme::gloss(p, r, 0, theme::accents(ui.ctx()).month, theme::Shade::Fall);
            } else if resp.hovered() {
                p.rect_filled(r, 0, Color32::from_rgb(90, 104, 112));
            }
            p.line_segment(
                [r.left_top(), r.left_bottom()],
                Stroke::new(1.0, Color32::from_rgb(60, 72, 78)),
            );
            // YNAB 4 spells the months out when they all fit ("September"), else "Sep".
            let fits = (1..=12u8).all(|n| {
                let month = Month::new(year, n).expect("month");
                p.layout_no_wrap(ui_text(month_name(month, false)), theme::bold_font(13.0), Color32::WHITE)
                    .size()
                    .x
                    <= cell_w - 6.0
            });
            text(
                p,
                r.center(),
                Align2::CENTER_CENTER,
                if fits { ui_text(month_name(m, false)) } else { ui_text(short(m)) },
                theme::bold_font(13.0),
                if shown.contains(&m) {
                    theme::on_action(ui.ctx())
                } else {
                    Color32::WHITE
                },
            );
            if m == today {
                // YNAB 4 marks the current month with a small yellow corner.
                p.add(egui::Shape::convex_polygon(
                    vec![
                        r.left_top(),
                        r.left_top() + Vec2::new(9.0, 0.0),
                        r.left_top() + Vec2::new(0.0, 9.0),
                    ],
                    CORNER,
                    Stroke::NONE,
                ));
            }
            if resp.clicked() {
                *first = m;
            }
        }
        for (dx, back) in [(months_x, true), (cells.max.x, false)] {
            let r = Rect::from_min_size(
                egui::pos2(dx, cells.min.y),
                Vec2::new(arrow_w, cells.height()),
            );
            let resp = ui.interact(r, ui.scope_id().with(("strip-arrow", back)), Sense::click());
            crate::access::button(
                &resp,
                tr(if back { "Previous month" } else { "Next month" }),
            );
            // YNAB 4's arrows: pale glass tabs pointed at the far end, with no symbol inside.
            paint_chevron(ui.painter(), r, back, theme::glass_top(resp.hovered(), true));
            if resp.clicked() {
                *first = if back { first.prev() } else { first.next() };
            }
        }
    }
    ui.add_space(6.0);

    // A dark summary box per month.
    let (head, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 118.0), Sense::hover());
    for (i, b) in views.iter().enumerate() {
        let r = Rect::from_min_size(
            egui::pos2(x0 + LEFT_W + month_w() * i as f32 + 3.0, head.min.y),
            Vec2::new(month_w() - 6.0, head.height()),
        );
        summary_box(ui, r, b, f, b.month == today, b.month > today);
        let summary = ui.interact(
            r,
            ui.scope_id().with(("month-actions", b.month)),
            Sense::click(),
        );
        crate::access::text(&summary, &summary_words(b, f));
        summary.context_menu(|ui| {
            ui.label(tr("Fill in all empty budget cells with:"));
            for preset in ob_engine::QuickBudgetPreset::ALL {
                let label = month_quick_label(preset, preset.span().unwrap_or(0), f);
                if ui.button(label).clicked() {
                    actions.push(Action::QuickBudgetEmpty(b.month, preset));
                    ui.close();
                }
            }
        });
        // YNAB 4's two icons down the card's right edge: the month's note, then Quick Budget.
        let strip_x = r.max.x - SUMMARY_ICONS;
        let note_rect = Rect::from_center_size(
            egui::pos2(strip_x + SUMMARY_ICONS / 2.0, r.min.y + 18.0),
            Vec2::splat(22.0),
        );
        let note = ui.interact(note_rect, ui.scope_id().with(("month-note", b.month)), Sense::click());
        let hint = b.note.as_deref().unwrap_or_else(|| tr("Click to add a note here"));
        paint_note_icon(ui.painter(), note_rect.center(), b.note.is_some(), note.hovered());
        crate::access::button(&note, hint);
        if note.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            st.month_note = Some((b.month, b.note.clone().unwrap_or_default()));
        }
        let quick_rect = note_rect.translate(Vec2::new(0.0, 26.0));
        let quick = ui.interact(quick_rect, ui.scope_id().with(("month-quick", b.month)), Sense::click());
        paint_bolt_icon(ui.painter(), quick_rect.center(), quick.hovered());
        let quick = crate::access::named(quick, tr("Fill in all empty budget cells with:"))
            .on_hover_text(tr("Fill in all empty budget cells with:"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        egui::Popup::menu(&quick).show(|ui| {
            // YNAB 4's Quick Budget menu opens with a greyed heading.
            theme::menu_heading(ui, tr("Fill in all empty budget cells with:"));
            for preset in ob_engine::QuickBudgetPreset::ALL {
                let label = month_quick_label(preset, preset.span().unwrap_or(0), f);
                if ui.button(label).clicked() {
                    actions.push(Action::QuickBudgetEmpty(b.month, preset));
                    ui.close();
                }
            }
        });
    }
    ui.add_space(6.0 - ui.spacing().item_spacing.y);

    // "Categories [+]" and the column totals.
    let (tot, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 35.0), Sense::hover());
    {
        // YNAB 4: a bold heading lit from below, then a small glossy "+" right beside it.
        let p = ui.painter();
        let middle = tot.max.y - 7.0;
        let mut job = egui::text::LayoutJob::simple_singleline(
            tr("Categories").to_owned(),
            theme::bold_font(14.0),
            theme::ink().text,
        );
        job.wrap.max_width = LEFT_W - 2.0 - 41.0 - 7.0 - 5.0 - 16.0 - 6.0;
        job.wrap.break_anywhere = true;
        let label = p.layout_job(job);
        let label_pos = egui::pos2(x0 + 9.0, middle - label.size().y / 2.0);
        let label_right = label_pos.x + label.size().x;
        if !theme::ink().dark {
            p.galley_with_override_text_color(
                label_pos + Vec2::new(0.0, 1.0),
                label.clone(),
                Color32::from_white_alpha(170),
            );
        }
        p.galley(label_pos, label, theme::ink().text);
        let plus = Rect::from_center_size(
            egui::pos2((label_right + 13.0).round(), middle.round()),
            Vec2::splat(16.0),
        );
        let resp = ui.interact(plus, ui.scope_id().with("add-master"), Sense::click());
        paint_plus_button(ui.painter(), plus, resp.hovered());
        crate::access::button(&resp, tr("Add a master category"));
        if resp.on_hover_text(tr("Add a master category")).clicked() {
            st.new_master = Some(String::new());
        }
        // YNAB 4's two buttons at the right of the Categories heading: open all, close all.
        for (k, open_all) in [(0, true), (1, false)] {
            let r = Rect::from_center_size(
                egui::pos2(x0 + LEFT_W - 2.0 - 32.5 + 24.0 * k as f32, middle.round()),
                Vec2::new(22.0, 18.0),
            );
            let resp = ui.interact(r, ui.scope_id().with(("fold-all", k)), Sense::click());
            let c = if resp.hovered() {
                theme::accents(ui.ctx()).action
            } else {
                dark_grey()
            };
            paint_fold_icon(ui.painter(), r.center(), open_all, c);
            let hint = if open_all {
                tr("Open all master categories")
            } else {
                tr("Close all master categories")
            };
            crate::access::button(&resp, hint);
            if resp.on_hover_text(hint).clicked() {
                if open_all {
                    st.collapsed.clear();
                } else if let Some(v) = views.first() {
                    st.collapsed.extend(v.groups.iter().map(|g| g.id.clone()));
                }
            }
        }
        for (i, b) in views.iter().enumerate() {
            let r = Rect::from_min_size(
                egui::pos2(x0 + LEFT_W + month_w() * i as f32 + 3.0, tot.min.y),
                Vec2::new(month_w() - 6.0, tot.height()),
            );
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(BOX_RADIUS as u8), theme::ink().totals);
            // The dotted rules run the box's full height and on down to the columns below.
            let rule = theme::ink().muted.lerp_to_gamma(theme::ink().text, 0.3);
            for j in 1..3 {
                let x = r.min.x + r.width() * j as f32 / 3.0;
                dots(p, x, r.min.y + 3.0, r.max.y - 1.0, rule);
                p.line_segment(
                    [egui::pos2(x + 0.5, r.max.y), egui::pos2(x + 0.5, r.max.y + BOX_GAP)],
                    Stroke::new(1.0, rule),
                );
            }
            inset_box(p, r);
            let cols = [
                ("Budgeted", b.budgeted),
                ("Outflows", b.activity),
                ("Balance", b.balance),
            ];
            for (j, (label, m)) in cols.iter().enumerate() {
                let right = r.min.x + r.width() * (j as f32 + 1.0) / 3.0 - 8.0;
                text(
                    p,
                    egui::pos2(right, r.min.y + 10.0),
                    Align2::RIGHT_CENTER,
                    tr(label),
                    theme::bold_font(12.5),
                    theme::ink().text.lerp_to_gamma(theme::ink().frame, 0.28),
                );
                text(
                    p,
                    egui::pos2(right, r.min.y + 25.0),
                    Align2::RIGHT_CENTER,
                    f.money(*m),
                    theme::bold_font(12.5),
                    dark_grey(),
                );
            }
        }
    }
    ui.add_space(BOX_GAP - ui.spacing().item_spacing.y);

    let bottom = ui.available_rect_before_wrap().bottom();
    let capture = |left, top, right, bottom| {
        crate::getting_started::Regions::visible(
            Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom)),
            ui,
        )
    };
    let month_x = x0 + LEFT_W;
    regions.overview = capture(x0, strip.top(), x0 + total_w, bottom);
    regions.month_strip = capture(x0, strip.top(), x0 + total_w, strip.bottom());
    regions.categories = capture(x0, tot.top(), month_x, bottom);
    regions.summary = capture(month_x, head.top(), month_x + month_w(), head.bottom());
    regions.budgeted = capture(month_x, tot.top(), month_x + month_w() / 3.0, bottom);
    regions.balances = capture(
        month_x + 2.0 * month_w() / 3.0,
        tot.top(),
        month_x + month_w(),
        bottom,
    );

    // The categories and each month's figures.
    let Some(first_view) = views.first() else {
        return;
    };
    let mut columns = vec![(x0 + 2.0, x0 + LEFT_W - 2.0)];
    columns.extend((0..n).map(|i| {
        let left = x0 + LEFT_W + month_w() * i as f32;
        (left + 3.0, left + month_w() - 3.0)
    }));
    let view = ui.available_rect_before_wrap();
    let rows_end = egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // YNAB 4's rows touch, each closed by a thin line.
            ui.spacing_mut().item_spacing.y = 0.0;
            // The first group's colour carries on up behind the boxes' top edge.
            let (pad, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), 2.0),
                Sense::hover(),
            );
            let fill = palette_group(ui);
            for (left, right) in &columns {
                ui.painter().rect_filled(
                    Rect::from_x_y_ranges(*left..=*right, pad.y_range()),
                    0,
                    fill,
                );
            }
            for (gi, g) in first_view.groups.iter().enumerate() {
                let collapsed = st.collapsed.contains(&g.id);
                master_row(ui, x0, g, gi, views, f, collapsed, st, actions);
                if collapsed {
                    continue;
                }
                for (row_index, c) in g.rows.iter().enumerate() {
                    category_row(ui, x0, gi, row_index, c, views, f, st, actions);
                }
            }
            ui.min_rect().max.y
        })
        .inner;
    // The rows scroll inside fixed rounded boxes, one for the names and one for each month.
    let end = rows_end.min(view.max.y - 1.0);
    let p = ui.painter();
    for (left, right) in columns {
        let r = Rect::from_min_max(egui::pos2(left, view.min.y), egui::pos2(right, end));
        round_corners(p, r);
        inset_box(p, r);
    }

    if let Some(name) = st.new_master.as_mut() {
        let mut done = false;
        let modal = theme::modal(ui.ctx(), egui::Id::unique("new-master")).show(ui.ctx(), |ui| {
            ui.set_width(300.0);
            theme::overlay_heading(ui, tr("Add a Master Category"));
            let input = crate::mirror::text_edit(
                ui,
                egui::TextEdit::singleline(name)
                    .hint_text(tr("Name"))
                    .desired_width(f32::INFINITY),
            );
            if ui.memory(|memory| memory.focused().is_none()) {
                input.request_focus();
            }
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            theme::dialog_footer(ui, |ui| {
                let add = ui.add_enabled(
                    !name.trim().is_empty(),
                    theme::primary_button(ui, tr("Add")),
                );
                if (add.clicked() || enter) && !name.trim().is_empty() {
                    actions.push(Action::AddMasterCategory(name.trim().to_owned()));
                    done = true;
                }
                if ui.add(theme::secondary_button(tr("Cancel"))).clicked() {
                    done = true;
                }
            });
        });
        if done || modal.should_close() {
            st.new_master = None;
        }
    }
    if let Some((master, name)) = st.new_category.as_mut() {
        let mut done = false;
        let modal = theme::modal(ui.ctx(), egui::Id::unique("new-category")).show(ui.ctx(), |ui| {
            ui.set_width(300.0);
            theme::overlay_heading(ui, tr("Add a Category"));
            let input = crate::mirror::text_edit(
                ui,
                egui::TextEdit::singleline(name)
                    .hint_text(tr("Name"))
                    .desired_width(f32::INFINITY),
            );
            if ui.memory(|memory| memory.focused().is_none()) {
                input.request_focus();
            }
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            theme::dialog_footer(ui, |ui| {
                let add = ui.add_enabled(
                    !name.trim().is_empty(),
                    theme::primary_button(ui, tr("Add")),
                );
                if (add.clicked() || enter) && !name.trim().is_empty() {
                    actions.push(Action::AddCategory(master.clone(), name.trim().to_owned()));
                    done = true;
                }
                if ui.add(theme::secondary_button(tr("Cancel"))).clicked() {
                    done = true;
                }
            });
        });
        if done || modal.should_close() {
            st.new_category = None;
        }
    }
    if let Some((month, note)) = &mut st.month_note {
        let mut close = false;
        let modal = crate::theme::modal(ui.ctx(), egui::Id::unique("month-note-editor")).show(
            ui.ctx(),
            |ui| {
                ui.set_width(340.0);
                theme::overlay_heading(ui, month_year_raw(*month, false));
                let input = crate::mirror::text_edit(
                    ui,
                    egui::TextEdit::multiline(note)
                        .desired_width(f32::INFINITY)
                        .desired_rows(5),
                );
                if ui.memory(|memory| memory.focused().is_none()) {
                    input.request_focus();
                }
                // YNAB 4's note pop-up: a red Delete link, then Cancel and Done badged.
                if !note.trim().is_empty() {
                    ui.add_space(8.0);
                    if theme::danger_link(ui, tr("Delete Note")).clicked() {
                        actions.push(Action::SetMonthNote(*month, String::new()));
                        close = true;
                    }
                }
                theme::dialog_footer(ui, |ui| {
                    if ui.add(theme::done_button(tr("Done"))).clicked() {
                        actions.push(Action::SetMonthNote(*month, note.clone()));
                        close = true;
                    }
                    if ui.add(theme::cancel_button(tr("Cancel"))).clicked() {
                        close = true;
                    }
                });
            },
        );
        if close || modal.should_close() {
            st.month_note = None;
        }
    }
    move_money_dialog(ui.ctx(), views, st, actions, f);
    category_edit_box(ui.ctx(), st, actions);
}

/// YNAB 4: "To rename a category click the name and type a new one in the box that appears…
/// To delete a category, click the name and click 'delete'." The note is edited here too.
fn category_edit_box(ctx: &egui::Context, st: &mut BudgetState, actions: &mut Vec<Action>) {
    let Some(e) = st.category_edit.as_mut() else {
        return;
    };
    let mut close = false;
    // Near the bottom of the window the box opens above the name instead.
    let above = e.anchor.y + 300.0 > ctx.content_rect().max.y;
    // A popover, its arrow pointing at the name (YNAB 4's "Edit category").
    let arrow = 9.0;
    let area = egui::Area::new(egui::Id::unique("category-edit"))
        .order(egui::Order::Foreground)
        .pivot(if above {
            Align2::LEFT_BOTTOM
        } else {
            Align2::LEFT_TOP
        })
        .fixed_pos(if above {
            e.anchor - Vec2::new(0.0, ROW_H + 2.0 + arrow)
        } else {
            e.anchor + Vec2::new(0.0, arrow)
        })
        .show(ctx, |ui| {
            let frame = theme::overlay_frame(ctx).show(ui, |ui| {
                ui.set_width(300.0);
                theme::overlay_heading(
                    ui,
                    if e.master {
                        tr("Master category")
                    } else {
                        tr("Edit category")
                    },
                );
                let name = crate::mirror::text_edit(
                    ui,
                    egui::TextEdit::singleline(&mut e.name)
                        .font(theme::bold_font(14.5))
                        .desired_width(f32::INFINITY),
                );
                if name.gained_focus() || ui.memory(|m| m.focused().is_none()) {
                    name.request_focus();
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new(tr("Note")).color(theme::ink().text_weak));
                crate::mirror::text_edit(
                    ui,
                    egui::TextEdit::multiline(&mut e.note)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3),
                );
                ui.add_space(8.0);
                // YNAB 4 offers deleting as a red link in the body, away from Done and Cancel.
                // Hiding sits above it, for categories only.
                if !e.master && theme::hide_link(ui, tr("Hide this category")).clicked() {
                    actions.push(Action::SetCategoryHidden(e.id.clone(), true));
                    close = true;
                }
                let delete = if e.master { "Delete" } else { "Delete this category" };
                if theme::danger_link(ui, tr(delete))
                    .on_hover_text(if e.master {
                        tr("Only an empty master category can be deleted.")
                    } else {
                        tr("Only a category no transaction uses can be deleted.")
                    })
                    .clicked()
                {
                    actions.push(Action::DeleteCategory(e.id.clone(), e.original.0.clone()));
                    close = true;
                }
                let new_name = e.name.trim();
                let rename = (new_name != e.original.0 && !new_name.is_empty())
                    .then(|| new_name.to_owned());
                let note = (e.note.trim() != e.original.1.trim())
                    .then(|| Some(e.note.trim().to_owned()).filter(|n| !n.is_empty()));
                let enter = name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                theme::dialog_footer(ui, |ui| {
                    if ui.add(theme::done_button(tr("Done"))).clicked() || enter {
                        if rename.is_some() || note.is_some() {
                            actions.push(Action::EditCategory(e.id.clone(), rename, note));
                        }
                        close = true;
                    }
                    if ui.add(theme::cancel_button(tr("Cancel"))).clicked() {
                        close = true;
                    }
                });
            });
            let r = frame.response.rect;
            let tip = if above {
                egui::pos2(r.min.x + 36.0, r.max.y + arrow)
            } else {
                egui::pos2(r.min.x + 36.0, r.min.y - arrow)
            };
            // Both ends of the popover are grey bands, so the arrow is grey either way.
            theme::popover_arrow(ui.painter(), tip, !above, theme::band_grey());
        });
    let fresh = std::mem::take(&mut e.just_opened);
    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
        || (!fresh && area.response.clicked_elsewhere() && !ctx.any_popup_open())
    {
        close = true;
    }
    if close {
        st.category_edit = None;
    }
}

fn move_money_dialog(
    ctx: &egui::Context,
    views: &[BudgetMonth],
    st: &mut BudgetState,
    actions: &mut Vec<Action>,
    f: &Formats,
) {
    let Some(draft) = &mut st.money_move else {
        return;
    };
    let mut cancel = false;
    let modal = crate::theme::modal(ctx, egui::Id::unique("move_money")).show(ctx, |ui| {
        ui.set_width(340.0);
        theme::overlay_heading(
            ui,
            tr(if draft.cover {
                "Cover Overspending"
            } else {
                "Move money"
            }),
        );
        ui.label(message(
            if draft.cover {
                "To {0} · {1}"
            } else {
                "From {0} · {1}"
            },
            &[&draft.source_name, &month_year_raw(draft.month, false)],
        ));

        let rows = || {
            views
                .iter()
                .find(|view| view.month == draft.month)
                .into_iter()
                .flat_map(|view| &view.groups)
                .flat_map(|group| group.rows.iter().map(move |row| (group, row)))
        };
        let shortfall = if draft.cover {
            rows()
                .find(|(_, row)| row.id == draft.source && row.balance.is_negative())
                .and_then(|(_, row)| row.balance.milli().checked_neg())
                .map(Money::from_milli)
        } else {
            None
        };
        let choices = rows()
            .filter(|(_, row)| row.id != draft.source)
            .filter(|(_, row)| {
                !draft.cover || shortfall.is_some_and(|amount| row.balance >= amount)
            })
            .collect::<Vec<_>>();
        let selected = choices
            .iter()
            .find(|(_, row)| draft.target.as_deref() == Some(&row.id));
        let label = selected.map_or_else(
            || {
                tr(if draft.cover {
                    "Choose source"
                } else {
                    "Choose destination"
                })
                .into()
            },
            |(group, row)| {
                ui_text(&format!(
                    "{} › {}",
                    category_name(&group.id, &group.name),
                    category_name(&row.id, &row.name)
                ))
            },
        );
        egui::ComboBox::from_id_salt("destination")
            .selected_text(label)
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                for (group, row) in &choices {
                    ui.selectable_value(
                        &mut draft.target,
                        Some(row.id.clone()),
                        ui_text(&format!(
                            "{} › {}",
                            category_name(&group.id, &group.name),
                            category_name(&row.id, &row.name)
                        )),
                    );
                }
            });
        if draft.cover {
            if let Some(amount) = shortfall {
                ui.label(message("Amount to cover {0}", &[&f.money(amount)]));
            }
            if choices.is_empty() {
                ui.label(tr("No category can cover the shortfall in this view."));
            }
        } else {
            crate::mirror::text_edit(
                ui,
                egui::TextEdit::singleline(&mut draft.amount)
                    .hint_text(tr("Amount"))
                    .desired_width(f32::INFINITY),
            );
        }
        if let Some(error) = &draft.error {
            ui.colored_label(theme::ink().negative, error);
        }
        theme::dialog_footer(ui, |ui| {
            if ui
                .add_enabled(
                    selected.is_some(),
                    theme::done_button(tr(if draft.cover { "Cover" } else { "Move" })),
                )
                .clicked()
            {
                if draft.cover {
                    actions.push(Action::CoverOverspending(
                        draft.month,
                        draft.target.clone().unwrap(),
                        draft.source.clone(),
                    ));
                } else {
                    match draft.amount.trim().parse::<Money>() {
                        Ok(amount) if amount.is_positive() => actions.push(Action::MoveBudgeted(
                            draft.month,
                            draft.source.clone(),
                            draft.target.clone().unwrap(),
                            amount,
                        )),
                        _ => draft.error = Some("Enter a positive amount.".into()),
                    }
                }
            }
            cancel = ui.add(theme::cancel_button(tr("Cancel"))).clicked();
        });
    });
    if cancel || modal.should_close() {
        st.money_move = None;
    }
}

/// A month-strip arrow: a glass pentagon pointing left (`back`) or right.
fn paint_chevron(p: &egui::Painter, r: Rect, back: bool, top: Color32) {
    let point = 9.0;
    let (y0, y1, ym) = (r.min.y, r.max.y, r.center().y);
    let pts = if back {
        vec![
            egui::pos2(r.min.x, ym),
            egui::pos2(r.min.x + point, y0),
            egui::pos2(r.max.x, y0),
            egui::pos2(r.max.x, y1),
            egui::pos2(r.min.x + point, y1),
        ]
    } else {
        vec![
            egui::pos2(r.min.x, y0),
            egui::pos2(r.max.x - point, y0),
            egui::pos2(r.max.x, ym),
            egui::pos2(r.max.x - point, y1),
            egui::pos2(r.min.x, y1),
        ]
    };
    // The glass shading by height: 232 → 215 down the top half, 206 → 196 below.
    let shade = |y: f32| {
        let t = ((y - y0) / (y1 - y0)).clamp(0.0, 1.0);
        let v = if t < 0.5 {
            1.0 - 0.073 * (t / 0.5)
        } else {
            0.888 - 0.043 * ((t - 0.5) / 0.5)
        };
        Color32::from_rgb(
            (f32::from(top.r()) * v) as u8,
            (f32::from(top.g()) * v) as u8,
            (f32::from(top.b()) * v) as u8,
        )
    };
    let mut mesh = egui::Mesh::default();
    let c = egui::pos2(r.center().x, ym);
    mesh.colored_vertex(c, shade(ym));
    for q in &pts {
        mesh.colored_vertex(*q, shade(q.y));
    }
    for i in 0..pts.len() as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % pts.len() as u32);
    }
    p.add(mesh);
    p.add(egui::Shape::closed_line(
        pts,
        Stroke::new(1.0, theme::ink().frame_edge.lerp_to_gamma(Color32::BLACK, 0.35)),
    ));
}

/// YNAB 4's row rule: 1-point dots every 3 points, in a pale tint of the grid blue.
fn dotted_row(ui: &egui::Ui, p: &egui::Painter, x0: f32, x1: f32, y: f32) {
    let colour = theme::accents(ui.ctx())
        .rule
        .lerp_to_gamma(theme::ink().surface, 0.45);
    // Snapped to whole pixels: a 1-point dot straddling two pixels fades to nothing.
    let ppp = p.pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let (y, dot) = (snap(y - 1.0), 1.0f32.max(1.0 / ppp));
    let mut x = snap(x0 + 1.0);
    // One unfeathered mesh: egui's anti-aliasing erases shapes this small.
    let mut mesh = egui::Mesh::default();
    while x < x1 {
        mesh.add_colored_rect(Rect::from_min_size(egui::pos2(x, y), Vec2::splat(dot)), colour);
        x += 3.0;
    }
    p.add(mesh);
}

/// The dotted rule YNAB 4 draws between Outflows and Balance.
fn dotted_column(ui: &egui::Ui, p: &egui::Painter, x: f32, y0: f32, y1: f32) {
    let colour = theme::accents(ui.ctx())
        .rule
        .lerp_to_gamma(theme::ink().surface, 0.45);
    dots(p, x, y0, y1, colour);
}

/// Corner radius of the totals and column boxes, and the gap between them.
const BOX_RADIUS: f32 = 5.0;
const BOX_GAP: f32 = 4.0;

/// The dark grey of YNAB 4's box edges.
fn box_edge() -> Color32 {
    let toward = if theme::ink().dark { Color32::WHITE } else { Color32::BLACK };
    let amount = if theme::ink().dark { 0.3 } else { 0.45 };
    theme::ink().frame_edge.lerp_to_gamma(toward, amount)
}

/// The softer dark grey of YNAB 4's icons and column totals.
fn dark_grey() -> Color32 {
    theme::ink().text.lerp_to_gamma(theme::ink().frame, 0.15)
}

/// A master category row's colour when the pointer is elsewhere.
fn palette_group(ui: &egui::Ui) -> Color32 {
    theme::accents(ui.ctx()).group
}

/// Points round one corner of `r`, `radius` in from its sides, from `from` quarter turns
/// clockwise of due left.
fn arc(r: Rect, radius: f32, from: usize) -> Vec<egui::Pos2> {
    let inner = r.shrink(radius);
    let centre = [inner.left_top(), inner.right_top(), inner.right_bottom(), inner.left_bottom()][from];
    (0..=6)
        .map(|step| {
            let turn = std::f32::consts::FRAC_PI_2 * (from as f32 + step as f32 / 6.0);
            centre + Vec2::new(-turn.cos(), -turn.sin()) * radius
        })
        .collect()
}

/// Covers the corners of `r` outside its rounding with the panel's grey, so rows scrolled
/// underneath don't show past the edge.
fn round_corners(p: &egui::Painter, r: Rect) {
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
    for (k, corner) in corners.into_iter().enumerate() {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(corner, theme::ink().frame);
        for point in arc(r, BOX_RADIUS, k) {
            mesh.colored_vertex(point, theme::ink().frame);
        }
        for i in 1..7 {
            mesh.add_triangle(0, i, i + 1);
        }
        p.add(mesh);
    }
}

/// YNAB 4's sunken box: a dark rounded edge, a soft shadow inside its top and sides, and a
/// light line under it.
fn inset_box(p: &egui::Painter, r: Rect) {
    let inner = r.shrink(1.5);
    let mut shadow = vec![inner.left_bottom() - Vec2::new(0.0, BOX_RADIUS)];
    shadow.extend(arc(inner, BOX_RADIUS - 1.5, 0));
    shadow.extend(arc(inner, BOX_RADIUS - 1.5, 1));
    shadow.push(inner.right_bottom() - Vec2::new(0.0, BOX_RADIUS));
    p.add(egui::Shape::line(shadow, Stroke::new(1.0, Color32::from_black_alpha(51))));
    let (left, right) = (r.min.x + BOX_RADIUS - 1.0, r.max.x - BOX_RADIUS + 1.0);
    p.line_segment(
        [egui::pos2(left, r.min.y + 2.5), egui::pos2(right, r.min.y + 2.5)],
        Stroke::new(1.0, Color32::from_black_alpha(45)),
    );
    p.rect_stroke(
        r,
        CornerRadius::same(BOX_RADIUS as u8),
        Stroke::new(1.0, box_edge()),
        StrokeKind::Inside,
    );
    let light = if theme::ink().dark { 20 } else { 255 };
    p.line_segment(
        [egui::pos2(left, r.max.y + 0.5), egui::pos2(right, r.max.y + 0.5)],
        Stroke::new(1.0, Color32::from_white_alpha(light)),
    );
}

/// YNAB 4's small glossy "+" button.
fn paint_plus_button(p: &egui::Painter, r: Rect, hovered: bool) {
    let top = if theme::ink().dark {
        theme::glass_top(hovered, true)
    } else if hovered {
        Color32::WHITE
    } else {
        Color32::from_rgb(250, 250, 250)
    };
    theme::gloss(p, r, 2, top, theme::Shade::Fall);
    p.rect_stroke(r, 2, Stroke::new(1.0, box_edge()), StrokeKind::Inside);
    let c = r.center();
    let s = Stroke::new(2.0, dark_grey());
    p.line_segment([c - Vec2::new(4.0, 0.0), c + Vec2::new(4.0, 0.0)], s);
    p.line_segment([c - Vec2::new(0.0, 4.0), c + Vec2::new(0.0, 4.0)], s);
}

/// The open-all and close-all icons: a bulleted list with an arrow down or up beside it.
fn paint_fold_icon(p: &egui::Painter, c: egui::Pos2, open: bool, colour: Color32) {
    let o = egui::pos2(c.x - 8.5, c.y - 5.0);
    let bar = |x: f32, y: f32, w: f32, h: f32| {
        p.rect_filled(Rect::from_min_size(o + Vec2::new(x, y), Vec2::new(w, h)), 0, colour);
    };
    // Open: four lines, every other one a bulleted group. Closed: three groups.
    let (lines, step) = if open { (4, 3.0) } else { (3, 4.0) };
    for i in 0..lines {
        let y = step * i as f32;
        bar(3.0, y, 7.0, 1.0);
        if !open || i % 2 == 0 {
            bar(0.0, y, 2.0, 2.0);
        }
    }
    bar(13.0, if open { 0.0 } else { 2.0 }, 2.0, 8.0);
    let (tip, base) = if open { (10.5, 7.0) } else { (-0.5, 3.0) };
    p.add(egui::Shape::convex_polygon(
        vec![
            o + Vec2::new(14.0, tip),
            o + Vec2::new(11.0, base),
            o + Vec2::new(17.0, base),
        ],
        colour,
        Stroke::NONE,
    ));
}

/// 1-point dots every 3 points down from `y0` to `y1`.
fn dots(p: &egui::Painter, x: f32, y0: f32, y1: f32, colour: Color32) {
    let ppp = p.pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let dot = 1.0f32.max(1.0 / ppp);
    let (x, mut y) = (snap(x), snap(y0 + 1.0));
    let mut mesh = egui::Mesh::default();
    while y < y1 {
        mesh.add_colored_rect(Rect::from_min_size(egui::pos2(x, y), Vec2::splat(dot)), colour);
        y += 3.0;
    }
    p.add(mesh);
}

/// "SEP 2026 | 10.00 Not Budgeted in Aug … = £10.00 Available to Budget"
/// What a screen reader says for a month's summary box: the same lines, in reading order.
fn summary_words(b: &BudgetMonth, f: &Formats) -> String {
    use crate::access::words;
    let prev = short(b.month.prev());
    let this = short(b.month);
    let available = if b.available.is_negative() {
        tr("Overbudgeted")
    } else {
        tr("Available to Budget")
    };
    format!(
        "{}. {} {}. -{} {}. +{} {}. -{} {}. {}: {}",
        crate::locale::month_year_raw(b.month, false),
        f.signed(b.not_budgeted_last_month),
        words(&message("Not Budgeted in {0}", &[prev])),
        f.amount(b.overspent_last_month),
        words(&message("Overspent in {0}", &[prev])),
        f.amount(b.income),
        words(&message("Income for {0}", &[this])),
        f.amount(b.budgeted),
        words(&message("Budgeted in {0}", &[this])),
        words(available),
        f.money(b.available),
    )
}

/// The strip down a month card's right edge holding its note and Quick Budget icons.
const SUMMARY_ICONS: f32 = 30.0;

fn paint_note_icon(p: &egui::Painter, c: egui::Pos2, filled: bool, hovered: bool) {
    let colour = if hovered { Color32::WHITE } else { Color32::from_rgb(150, 158, 164) };
    let page = Rect::from_center_size(c, Vec2::new(12.0, 15.0));
    if filled {
        p.rect_filled(page, CornerRadius::same(1), colour);
    }
    p.rect_stroke(page, CornerRadius::same(1), Stroke::new(1.4, colour), StrokeKind::Inside);
    let ink = if filled { SUMMARY } else { colour };
    for dy in [-2.5, 0.5, 3.5] {
        p.line_segment(
            [c + Vec2::new(-3.0, dy), c + Vec2::new(3.0, dy)],
            Stroke::new(1.2, ink),
        );
    }
}

fn paint_bolt_icon(p: &egui::Painter, c: egui::Pos2, hovered: bool) {
    let colour = if hovered { Color32::WHITE } else { Color32::from_rgb(150, 158, 164) };
    let pt = |x: f32, y: f32| c + Vec2::new(x, y);
    p.add(egui::Shape::convex_polygon(
        vec![pt(1.5, -8.0), pt(-5.0, 1.0), pt(-0.5, 1.0)],
        colour,
        Stroke::NONE,
    ));
    p.add(egui::Shape::convex_polygon(
        vec![pt(0.5, -1.0), pt(5.0, -1.0), pt(-1.5, 8.0)],
        colour,
        Stroke::NONE,
    ));
}

fn summary_box(ui: &egui::Ui, r: Rect, b: &BudgetMonth, f: &Formats, current: bool, future: bool) {
    let p = ui.painter();
    // YNAB 4's cards fall a shade darker towards the bottom (66,78,85 → 57,66,73).
    theme::gloss(
        p,
        r,
        CornerRadius::same(6),
        SUMMARY.lerp_to_gamma(Color32::WHITE, 0.05),
        theme::Shade::Fall,
    );
    p.rect_stroke(
        r,
        CornerRadius::same(6),
        Stroke::new(1.5, SUMMARY_EDGE),
        StrokeKind::Inside,
    );
    if current {
        // The yellow corner again, on the current month's box.
        p.add(egui::Shape::convex_polygon(
            vec![
                r.left_top() + Vec2::new(1.0, 1.0),
                r.left_top() + Vec2::new(14.0, 1.0),
                r.left_top() + Vec2::new(1.0, 14.0),
            ],
            CORNER,
            Stroke::NONE,
        ));
    }
    let light = Color32::from_rgb(232, 234, 236);
    let name = ui_text(&short(b.month).to_uppercase());
    text(
        p,
        r.min + Vec2::new(14.0, 22.0),
        Align2::LEFT_CENTER,
        name,
        theme::bold_font(21.0),
        light,
    );
    text(
        p,
        r.min + Vec2::new(14.0, 46.0),
        Align2::LEFT_CENTER,
        b.month.year,
        theme::bold_font(13.0),
        light,
    );
    let sep = r.min.x + 72.0;
    p.line_segment(
        [
            egui::pos2(sep, r.min.y + 2.0),
            egui::pos2(sep, r.max.y - 2.0),
        ],
        Stroke::new(1.0, SUMMARY_EDGE),
    );
    let prev = short(b.month.prev());
    let this = short(b.month);
    let lines = [
        (
            f.signed(b.not_budgeted_last_month),
            message("Not Budgeted in {0}", &[prev]),
        ),
        (
            format!("-{}", f.amount(b.overspent_last_month)),
            message("Overspent in {0}", &[prev]),
        ),
        (
            format!("+{}", f.amount(b.income)),
            message("Income for {0}", &[this]),
        ),
        (
            format!("-{}", f.amount(b.budgeted)),
            message("Budgeted in {0}", &[this]),
        ),
    ];
    let num_x = sep + 82.0;
    for (i, (num, label)) in lines.iter().enumerate() {
        let y = r.min.y + 13.0 + 14.5 * i as f32;
        text(
            p,
            egui::pos2(num_x, y),
            Align2::RIGHT_CENTER,
            num,
            FontId::proportional(12.0),
            light,
        );
        text(
            p,
            egui::pos2(num_x + 6.0, y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.0),
            light,
        );
    }
    let strip_x = r.max.x - SUMMARY_ICONS;
    p.line_segment(
        [egui::pos2(strip_x, r.min.y + 2.0), egui::pos2(strip_x, r.max.y - 2.0)],
        Stroke::new(1.0, SUMMARY_EDGE),
    );
    let mid = (sep + strip_x) / 2.0;
    let available = b.available;
    // Green for this month and earlier, white for months to come (as YNAB 4 shows them).
    let (colour, caption) = if available.is_negative() {
        (OVERBUDGETED, "Overbudgeted")
    } else if future {
        (Color32::WHITE, "Available to Budget")
    } else {
        (AVAILABLE, "Available to Budget")
    };
    // "= £0.00": a grey equals sign, then the amount in green, or red when overbudgeted.
    let amount = p.layout_no_wrap(f.money(available), theme::bold_font(24.0), colour);
    let eq = p.layout_no_wrap(
        "= ".into(),
        FontId::proportional(24.0),
        Color32::from_rgb(150, 156, 160),
    );
    let x = mid - (amount.size().x + eq.size().x) / 2.0;
    let y = r.max.y - 34.0;
    p.galley(
        egui::pos2(x, y - eq.size().y / 2.0),
        eq.clone(),
        Color32::WHITE,
    );
    p.galley(
        egui::pos2(x + eq.size().x, y - amount.size().y / 2.0),
        amount,
        colour,
    );
    text(
        p,
        egui::pos2(mid, r.max.y - 12.0),
        Align2::CENTER_CENTER,
        tr(caption),
        theme::bold_font(14.0),
        light,
    );
}

#[allow(clippy::too_many_arguments)]
fn master_row(
    ui: &mut egui::Ui,
    x0: f32,
    g: &CategoryGroup,
    gi: usize,
    views: &[BudgetMonth],
    f: &Formats,
    collapsed: bool,
    st: &mut BudgetState,
    actions: &mut Vec<Action>,
) {
    let (row, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
    crate::access::expander(&resp, category_name(&g.id, &g.name), !collapsed);
    let p = ui.painter();
    let hovered = resp.hovered();
    let palette = theme::accents(ui.ctx());
    let group_fill = if hovered { palette.group_hover } else { palette.group };
    let left = Rect::from_min_size(
        egui::pos2(x0 + 2.0, row.min.y),
        Vec2::new(LEFT_W - 4.0, ROW_H),
    );
    p.rect_filled(
        left,
        0,
        group_fill,
    );
    dotted_row(ui, p, left.min.x, left.max.x, left.max.y);
    // YNAB 4's small flat arrow.
    let c = left.left_center() + Vec2::new(19.5, 0.0);
    p.add(egui::Shape::convex_polygon(
        if collapsed {
            vec![c + Vec2::new(-2.0, -3.5), c + Vec2::new(2.0, 0.0), c + Vec2::new(-2.0, 3.5)]
        } else {
            vec![c + Vec2::new(-3.5, -1.5), c + Vec2::new(3.5, -1.5), c + Vec2::new(0.0, 2.5)]
        },
        dark_grey(),
        Stroke::NONE,
    ));
    let galley = name_galley(p, ui_text(category_name(&g.id, &g.name)), theme::bold_font(13.5));
    // The "+" takes the end of the row while it shows.
    let name_clip = left.with_max_x(left.max.x - if hovered { 22.0 } else { 0.0 });
    p.with_clip_rect(name_clip.intersect(p.clip_rect())).galley(
        left.left_center() + Vec2::new(26.0, -galley.size().y / 2.0),
        galley,
        theme::ink().text,
    );
    for (i, b) in views.iter().enumerate() {
        let Some(m) = b.groups.get(gi).filter(|x| x.id == g.id) else {
            continue;
        };
        let cell = Rect::from_min_size(
            egui::pos2(x0 + LEFT_W + month_w() * i as f32 + 3.0, row.min.y),
            Vec2::new(month_w() - 6.0, ROW_H),
        );
        p.rect_filled(
            cell,
            0,
            group_fill,
        );
        // Dotted between the columns and under the row, but solid over the first Budgeted cell.
        let third = cell.width() / 3.0;
        for j in 1..3 {
            dotted_column(ui, p, cell.min.x + third * j as f32, cell.min.y, cell.max.y);
        }
        let split = if collapsed { cell.min.x } else { cell.min.x + third };
        if !collapsed {
            p.line_segment(
                [egui::pos2(cell.min.x, cell.max.y - 0.5), egui::pos2(split, cell.max.y - 0.5)],
                Stroke::new(1.0, palette.rule),
            );
        }
        dotted_row(ui, p, split, cell.max.x, cell.max.y);
        for (j, v) in [m.budgeted, m.activity, m.balance].iter().enumerate() {
            let right = cell.min.x + cell.width() * (j as f32 + 1.0) / 3.0 - 8.0;
            let c = if j == 2 {
                if v.is_negative() {
                    theme::ink().red_text
                } else if v.is_zero() {
                    palette.zero_text
                } else {
                    theme::ink().text
                }
            } else {
                theme::ink().text
            };
            text(
                p,
                egui::pos2(right, row.center().y),
                Align2::RIGHT_CENTER,
                f.signed(*v),
                theme::bold_font(13.5),
                c,
            );
        }
    }
    // YNAB 4's "+" at the end of a group row, under the pointer: add a category to the group.
    let plus_rect = Rect::from_center_size(left.right_center() - Vec2::new(12.0, 0.0), Vec2::splat(15.0));
    let plus = ui.interact(plus_rect, ui.scope_id().with(("add-category", &g.id)), Sense::click());
    crate::access::button(&plus, tr("Add a Category"));
    if hovered || plus.hovered() {
        let p = ui.painter();
        theme::gloss(p, plus_rect, 2, theme::glass_top(plus.hovered(), true), theme::Shade::Glass);
        p.rect_stroke(
            plus_rect,
            2,
            Stroke::new(1.0, theme::ink().text_weak),
            StrokeKind::Inside,
        );
        theme::paint_icon(
            p,
            plus_rect.shrink(3.0),
            Icon::Plus,
            theme::ink().text,
        );
    }
    let plus_clicked = plus.on_hover_text(tr("Add a Category")).clicked();
    if plus_clicked {
        st.new_category = Some((g.id.clone(), String::new()));
    }
    // The built-in masters (Pre-YNAB Debt, Hidden Categories) can't be renamed.
    let editable = !g.id.starts_with("MasterCategory/__");
    resp.context_menu(|ui| {
        if ui.button(tr("Add a Category")).clicked() {
            st.new_category = Some((g.id.clone(), String::new()));
            ui.close();
        }
        if editable && ui.button(tr("Rename, Note or Delete…")).clicked() {
            st.category_edit = Some(CategoryEdit::new(
                &g.id,
                true,
                &g.name,
                g.note.as_deref(),
                left.left_bottom() + Vec2::new(28.0, 2.0),
            ));
            ui.close();
        }
        if !editable {
            return;
        }
        // The groups that can move, in order; Pre-YNAB Debt stays where it is.
        let movable: Vec<&CategoryGroup> = views[0]
            .groups
            .iter()
            .filter(|group| !group.id.starts_with("MasterCategory/__"))
            .collect();
        let at = movable.iter().position(|group| group.id == g.id);
        for (label, neighbor) in [
            ("Move Up", at.and_then(|i| i.checked_sub(1))),
            ("Move Down", at.map(|i| i + 1)),
        ] {
            let neighbor = neighbor.and_then(|i| movable.get(i));
            if ui
                .add_enabled(neighbor.is_some(), egui::Button::new(tr(label)))
                .clicked()
            {
                if let Some(neighbor) = neighbor {
                    actions.push(Action::SwapMasters(g.id.clone(), neighbor.id.clone()));
                }
                ui.close();
            }
        }
    });
    let on_name = resp
        .interact_pointer_pos()
        .is_some_and(|pos| pos.x > left.min.x + 26.0 && pos.x < left.max.x);
    if plus_clicked {
        // Handled above.
    } else if resp.clicked() && on_name && editable {
        st.category_edit = Some(CategoryEdit::new(
            &g.id,
            true,
            &g.name,
            g.note.as_deref(),
            left.left_bottom() + Vec2::new(28.0, 2.0),
        ));
    } else if resp.clicked() {
        if collapsed {
            st.collapsed.remove(&g.id);
        } else {
            st.collapsed.insert(g.id.clone());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn category_row(
    ui: &mut egui::Ui,
    x0: f32,
    gi: usize,
    row_index: usize,
    c: &CategoryRow,
    views: &[BudgetMonth],
    f: &Formats,
    st: &mut BudgetState,
    actions: &mut Vec<Action>,
) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::hover());
    {
        let p = ui.painter();
        let left = Rect::from_min_size(
            egui::pos2(x0 + 2.0, row.min.y),
            Vec2::new(LEFT_W - 4.0, ROW_H),
        );
        p.rect_filled(left, 0, theme::ink().surface);
        dotted_row(ui, p, left.min.x, left.max.x, left.max.y);
        let galley = name_galley(
            p,
            ui_text(category_name(&c.id, &c.name)),
            FontId::proportional(13.5),
        );
        let name_w = galley.size().x;
        let cut = galley.elided || galley.text().starts_with('…');
        p.galley(
            left.left_center() + Vec2::new(25.0, -galley.size().y / 2.0),
            galley,
            theme::ink().text,
        );
        let name_rect = Rect::from_min_size(
            left.left_center() + Vec2::new(24.0, -ROW_H / 2.0),
            Vec2::new(name_w + 8.0, ROW_H),
        );
        let editable = !c.id.starts_with("Category/__");
        let name_resp = ui.interact(
            name_rect,
            ui.scope_id().with(("category-name", &c.id)),
            if editable {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let name_resp = if cut {
            name_resp.on_hover_text(ui_text(category_name(&c.id, &c.name)))
        } else {
            name_resp
        };
        if editable {
            crate::access::button(&name_resp, category_name(&c.id, &c.name));
        } else {
            crate::access::text(&name_resp, category_name(&c.id, &c.name));
        }
        if editable {
            let name_resp = name_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let group = &views[0].groups[gi];
            let hidden = group.id == ob_model::ids::HIDDEN_MASTER;
            if hidden || !group.id.starts_with("MasterCategory/__") {
                name_resp.context_menu(|ui| {
                    if ui
                        .button(tr(if hidden {
                            "Unhide Category"
                        } else {
                            "Hide Category"
                        }))
                        .clicked()
                    {
                        actions.push(Action::SetCategoryHidden(c.id.clone(), !hidden));
                        ui.close();
                    }
                    if hidden {
                        return;
                    }
                    for (label, index) in [
                        ("Move Up", row_index.checked_sub(1)),
                        ("Move Down", row_index.checked_add(1)),
                    ] {
                        let neighbor = index.and_then(|index| group.rows.get(index));
                        if ui
                            .add_enabled(neighbor.is_some(), egui::Button::new(tr(label)))
                            .clicked()
                        {
                            if let Some(neighbor) = neighbor {
                                actions.push(Action::SwapCategories(
                                    c.id.clone(),
                                    neighbor.id.clone(),
                                ));
                                ui.close();
                            }
                        }
                    }
                    let others: Vec<_> = views[0]
                        .groups
                        .iter()
                        .filter(|g| g.id != group.id && !g.id.starts_with("MasterCategory/__"))
                        .collect();
                    ui.add_enabled_ui(!others.is_empty(), |ui| {
                        ui.menu_button(tr("Move to Group"), |ui| {
                            for other in others {
                                if ui
                                    .button(ui_text(category_name(&other.id, &other.name)))
                                    .clicked()
                                {
                                    actions
                                        .push(Action::MoveCategory(c.id.clone(), other.id.clone()));
                                    ui.close();
                                }
                            }
                        });
                    });
                });
            }
            if name_resp.clicked() && !hidden {
                st.category_edit = Some(CategoryEdit::new(
                    &c.id,
                    false,
                    &c.name,
                    c.note.as_deref(),
                    name_rect.left_bottom(),
                ));
            }
        }
        let p = ui.painter();
        if let Some(note) = &c.note {
            let icon = Rect::from_center_size(
                left.left_center() + Vec2::new(38.0 + name_w, 0.0),
                Vec2::new(11.0, 14.0),
            );
            p.rect_stroke(
                icon,
                CornerRadius::same(1),
                Stroke::new(1.0, theme::ink().text_weak),
                StrokeKind::Inside,
            );
            for k in 0..3 {
                let y = icon.min.y + 4.0 + 3.0 * k as f32;
                p.line_segment(
                    [
                        egui::pos2(icon.min.x + 2.5, y),
                        egui::pos2(icon.max.x - 2.5, y),
                    ],
                    Stroke::new(0.8, theme::ink().text_weak),
                );
            }
            let note_resp = ui.interact(icon, ui.scope_id().with(("note", &c.id)), Sense::hover());
            crate::access::text(
                &note_resp,
                &format!("{}: {note}", crate::access::words(tr("Note"))),
            );
            let _ = note_resp.on_hover_text(note);
        }
    }
    for (i, b) in views.iter().enumerate() {
        let cell = Rect::from_min_size(
            egui::pos2(x0 + LEFT_W + month_w() * i as f32 + 3.0, row.min.y),
            Vec2::new(month_w() - 6.0, ROW_H),
        );
        let third = cell.width() / 3.0;
        {
            let p = ui.painter();
            p.rect_filled(cell, 0, theme::ink().surface);
            // YNAB 4 boxes the Budgeted cell in solid blue and dots the rest of the row.
            let rule = Stroke::new(1.0, theme::accents(ui.ctx()).rule);
            let split = cell.min.x + third;
            p.line_segment(
                [egui::pos2(cell.min.x, cell.max.y - 0.5), egui::pos2(split, cell.max.y - 0.5)],
                rule,
            );
            p.line_segment(
                [egui::pos2(split, cell.min.y), egui::pos2(split, cell.max.y)],
                rule,
            );
            dotted_row(ui, p, split, cell.max.x, cell.max.y);
            dotted_column(ui, p, cell.min.x + third * 2.0, cell.min.y, cell.max.y);
        }
        let Some(cat) = b
            .groups
            .get(gi)
            .and_then(|g| g.rows.iter().find(|x| x.id == c.id))
        else {
            continue;
        };

        // Budgeted: typed in place.
        let key = format!("{}/{}", b.month, cat.id);
        let shown = if cat.budgeted.is_zero() {
            String::new()
        } else {
            f.signed(cat.budgeted)
        };
        let mut value = st.edits.get(&key).cloned().unwrap_or(shown);
        let edit_rect = Rect::from_min_size(
            cell.min + Vec2::new(4.0, 2.0),
            Vec2::new(third - 10.0, ROW_H - 4.0),
        );
        let resp = crate::mirror::text_edit_put(
            ui,
            edit_rect,
            egui::TextEdit::singleline(&mut value)
                .frame(egui::Frame::NONE)
                .align(crate::mirror::align(Align2::RIGHT_CENTER))
                .font(FontId::proportional(13.5)),
        );
        let spoken_cell = |column: &str| {
            format!(
                "{}, {}, {}",
                category_name(&cat.id, &cat.name),
                crate::locale::month_year_raw(b.month, false),
                crate::access::words(tr(column)),
            )
        };
        crate::access::name(&resp, &spoken_cell("Budgeted"));
        resp.context_menu(|ui| {
            ui.menu_button(tr("Quick Budget"), |ui| {
                let wanted = (b.month, cat.id.clone());
                let options = match &st.quick_options {
                    Some((key, options)) if *key == wanted => Some(options.clone()),
                    _ => {
                        st.quick_request = Some(wanted);
                        ui.ctx().request_repaint();
                        None
                    }
                };
                let Some(options) = options else {
                    ui.spinner();
                    return;
                };
                ui.set_min_width(330.0);
                for (preset, amount, months) in options {
                    let button = egui::Button::new(quick_label(preset, months, f))
                        .shortcut_text(amount.map_or_else(|| "—".to_owned(), |a| f.signed(a)));
                    if ui.add_enabled(amount.is_some(), button).clicked() {
                        st.edits.remove(&key);
                        st.quick_options = None;
                        actions.push(Action::QuickBudget(b.month, cat.id.clone(), preset));
                        ui.close();
                    }
                }
            });
        });
        if resp.changed() {
            st.edits.insert(key.clone(), value.clone());
        }
        if resp.lost_focus() {
            if let Some(t) = st.edits.remove(&key) {
                let t = t.trim();
                let amount = if t.is_empty() {
                    Ok(Money::ZERO)
                } else {
                    f.parse_amount(t)
                };
                if let Ok(a) = amount {
                    if a != cat.budgeted {
                        actions.push(Action::SetBudgeted(b.month, cat.id.clone(), a));
                    }
                }
            }
        }

        let activity = ui.interact(
            Rect::from_min_max(
                egui::pos2(cell.min.x + third, cell.min.y),
                egui::pos2(cell.min.x + third * 2.0, cell.max.y),
            ),
            ui.scope_id().with(("activity", b.month, &cat.id)),
            Sense::hover(),
        );
        crate::access::text(
            &activity,
            &format!("{}: {}", spoken_cell("Activity"), f.signed(cat.activity)),
        );
        let p = ui.painter();
        // Outflows.
        if !cat.activity.is_zero() {
            let right = cell.min.x + third * 2.0 - 8.0;
            text(
                p,
                egui::pos2(right, row.center().y),
                Align2::RIGHT_CENTER,
                f.signed(cat.activity),
                FontId::proportional(13.5),
                theme::ink().text,
            );
        }
        // Balance: plain when positive; a red pill when overspent (with an arrow if carried
        // forward); a grey 0.00 when money moved through the category this month, else blank.
        let right = cell.max.x - 4.0;
        if cat.balance.is_negative() {
            let label = f.signed(cat.balance);
            let font = FontId::proportional(13.5);
            let galley = p.layout_no_wrap(label, font, theme::ink().red_text);
            let arrow_w = if cat.arrow { 16.0 } else { 0.0 };
            let w = galley.size().x + 12.0 + arrow_w;
            let pill = Rect::from_min_max(
                egui::pos2(right - w, row.min.y + 3.0),
                egui::pos2(right, row.max.y - 3.0),
            );
            p.rect_filled(pill, CornerRadius::same(11), theme::ink().red_pill);
            p.galley(
                egui::pos2(pill.min.x + 6.0, pill.center().y - galley.size().y / 2.0),
                galley,
                theme::ink().red_text,
            );
            if cat.arrow {
                let c = egui::pos2(pill.max.x - 11.0, pill.center().y);
                p.line_segment(
                    [c + Vec2::new(-5.0, 0.0), c + Vec2::new(3.0, 0.0)],
                    Stroke::new(2.4, theme::ink().red_text),
                );
                p.add(egui::Shape::convex_polygon(
                    vec![
                        c + Vec2::new(1.0, -5.0),
                        c + Vec2::new(7.0, 0.0),
                        c + Vec2::new(1.0, 5.0),
                    ],
                    theme::ink().red_text,
                    Stroke::NONE,
                ));
            }
        } else if cat.balance.is_positive() || !cat.budgeted.is_zero() || !cat.activity.is_zero() {
            text(
                p,
                egui::pos2(right - 4.0, row.center().y),
                Align2::RIGHT_CENTER,
                f.signed(cat.balance),
                FontId::proportional(13.5),
                if cat.balance.is_zero() {
                    theme::accents(ui.ctx()).zero_text
                } else {
                    theme::ink().balance
                },
            );
        }
        let bal_rect =
            Rect::from_min_max(egui::pos2(cell.min.x + third * 2.0, cell.min.y), cell.max);
        let resp = ui.interact(
            bal_rect,
            ui.scope_id().with(("balance", b.month, &cat.id)),
            Sense::click(),
        );
        crate::access::button(
            &resp,
            &format!("{}: {}", spoken_cell("Balance"), f.signed(cat.balance)),
        );
        resp.context_menu(|ui| {
            let cover = cat.balance.is_negative() && ui.button(tr("Cover Overspending…")).clicked();
            if cover || ui.button(tr("Move Money…")).clicked() {
                st.money_move = Some(MoneyMove {
                    month: b.month,
                    source: cat.id.clone(),
                    source_name: category_name(&cat.id, &cat.name).to_owned(),
                    cover,
                    target: None,
                    amount: String::new(),
                    error: None,
                });
                ui.close();
            }
            if ui
                .button(tr("Carry overspending forward (red arrow)"))
                .clicked()
            {
                actions.push(Action::SetArrow(b.month, cat.id.clone(), true));
                ui.close();
            }
            if ui.button(tr("Take overspending from next month")).clicked() {
                actions.push(Action::SetArrow(b.month, cat.id.clone(), false));
                ui.close();
            }
        });
    }
}
