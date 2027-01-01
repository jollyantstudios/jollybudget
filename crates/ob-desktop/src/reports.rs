//! The Reports screen, laid out like YNAB 4's: the five report tabs, the title with Export, the
//! filter box (Timeframe, Categories, Payees, Accounts), the chart, and the dark list on the right.

use crate::locale::{category_name, message, month_name, month_range, month_year, tr, ui_text};
use std::collections::HashSet;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use ob_app::reports::{report_csv, ReportKind};
use ob_app::{AccountScope, Formats, ReportFilter, Session, Slice, Timeframe};
use ob_model::{Date, Money, Month};

use crate::theme::{self, Icon};

/// Slice and bar colours, in YNAB 4's order.
const PALETTE: [Color32; 9] = [
    Color32::from_rgb(234, 84, 57),
    Color32::from_rgb(243, 173, 81),
    Color32::from_rgb(235, 229, 152),
    Color32::from_rgb(116, 169, 198),
    Color32::from_rgb(200, 223, 104),
    Color32::from_rgb(140, 162, 87),
    Color32::from_rgb(146, 198, 181),
    Color32::from_rgb(0, 158, 175),
    Color32::from_rgb(204, 220, 60),
];
/// "All Other Payees": the slice for everything past the ninth.
const OTHER: Color32 = Color32::from_rgb(105, 106, 105);
const SIDE: Color32 = Color32::from_rgb(74, 87, 94);
const SIDE_HEAD: Color32 = Color32::from_rgb(187, 188, 187);
const SIDE_LINE: Color32 = Color32::from_rgb(128, 130, 129);
const DEBTS: Color32 = Color32::from_rgb(234, 84, 57);
const ASSETS: Color32 = Color32::from_rgb(135, 205, 221);
const NET_LINE: Color32 = Color32::from_rgb(102, 147, 176);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    ByCategory,
    ByPayee,
    Trends,
    IncomeExpense,
    NetWorth,
}

impl Tab {
    const ALL: [Tab; 5] = [
        Tab::ByCategory,
        Tab::ByPayee,
        Tab::Trends,
        Tab::IncomeExpense,
        Tab::NetWorth,
    ];
    fn label(self) -> &'static str {
        match self {
            Tab::ByCategory => "Spending By Category",
            Tab::ByPayee => "Spending By Payee",
            Tab::Trends => "Spending Trends",
            Tab::IncomeExpense => "Income v. Expense",
            Tab::NetWorth => "Net Worth",
        }
    }
}

pub struct ReportsState {
    pub tab: Tab,
    pub timeframe: Timeframe,
    /// Accounts for the spending reports and Income v. Expense.
    pub accounts: AccountScope,
    /// Accounts for Net Worth.
    pub worth_accounts: AccountScope,
    pub(crate) worth_selection: Option<(Month, bool)>,
    pub hidden_masters: HashSet<String>,
    pub hidden_payees: HashSet<String>,
    /// Open rows of Income v. Expense.
    pub open_rows: HashSet<String>,
    pub message: Option<String>,
    /// A timeframe chosen with From and Through, instead of a preset.
    pub custom: Option<(Month, Month)>,
    /// The Timeframe popover, while open.
    pub timeframe_edit: Option<TimeframeEdit>,
    /// Spending By Category showing one master category's categories: its ID and name.
    pub drill: Option<(String, String)>,
    /// The transactions behind a figure, while their list is open: its title and what it shows.
    pub lines: Option<(String, ob_app::SpendingPick)>,
    /// Computed reports, until the budget or the filter changes.
    memo: crate::memo::Memo,
}

/// A report filter as a memo key, with its sets sorted so that equal filters make equal keys.
#[derive(Clone, PartialEq, Eq, Hash)]
struct FilterKey(Month, Month, String, Vec<String>, Vec<String>);

impl FilterKey {
    fn of(f: &ReportFilter) -> Self {
        let sorted = |set: &HashSet<String>| {
            let mut v: Vec<String> = set.iter().cloned().collect();
            v.sort();
            v
        };
        FilterKey(
            f.from,
            f.to,
            format!("{:?}", f.accounts),
            sorted(&f.hidden_masters),
            sorted(&f.hidden_payees),
        )
    }
}

/// The Timeframe popover: a preset or From/Through months, applied with Done.
pub struct TimeframeEdit {
    preset: Option<Timeframe>,
    from: Month,
    to: Month,
    anchor: Pos2,
    /// The click that opened it isn't a click outside it.
    just_opened: bool,
}

impl Default for ReportsState {
    fn default() -> Self {
        ReportsState {
            tab: Tab::ByCategory,
            timeframe: Timeframe::ThisYear,
            accounts: AccountScope::Budget,
            worth_accounts: AccountScope::All,
            worth_selection: None,
            hidden_masters: HashSet::new(),
            hidden_payees: HashSet::new(),
            open_rows: HashSet::new(),
            message: None,
            custom: None,
            timeframe_edit: None,
            drill: None,
            lines: None,
            memo: Default::default(),
        }
    }
}

fn month_short(m: Month) -> String {
    month_year(m, true)
}

fn percent(part: Money, total: Money) -> i64 {
    if total.is_zero() {
        0
    } else {
        ((part.milli() as f64 / total.milli() as f64) * 100.0).round() as i64
    }
}

/// "December 2020 to November 2026", or the preset's name.
fn timeframe_label(st: &ReportsState) -> String {
    match st.custom {
        Some((a, b)) => month_range(a, b),
        None => tr(st.timeframe.label()).to_owned(),
    }
}

pub fn reports_ui(ui: &mut egui::Ui, s: &Session, f: &Formats, today: Date, st: &mut ReportsState) {
    let revision = s.revision();
    let first = *st.memo.get(revision, (), || s.first_month());
    let (from, to) = st
        .custom
        .unwrap_or_else(|| st.timeframe.months(today, first));
    let filter = ReportFilter {
        from,
        to,
        accounts: if st.tab == Tab::NetWorth {
            st.worth_accounts.clone()
        } else {
            st.accounts.clone()
        },
        hidden_masters: st.hidden_masters.clone(),
        hidden_payees: st.hidden_payees.clone(),
    };

    let outer = ui.available_rect_before_wrap();
    ui.painter()
        .rect_filled(outer, CornerRadius::same(6), theme::ink().frame);

    // The tabs.
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, t) in Tab::ALL.iter().enumerate() {
            let font = FontId::proportional(13.5);
            let w = ui
                .painter()
                .layout_no_wrap(tr(t.label()).into(), font.clone(), theme::ink().text)
                .size()
                .x
                + 28.0;
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
            let selected = st.tab == *t;
            crate::access::tab(&resp, tr(t.label()), selected);
            let p = ui.painter();
            let fill = if selected {
                theme::pressed()
            } else if resp.hovered() {
                theme::ink().control_hover
            } else {
                theme::ink().control
            };
            let cr = match i {
                0 => CornerRadius {
                    nw: 5,
                    sw: 5,
                    ne: 0,
                    se: 0,
                },
                4 => CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 5,
                    se: 5,
                },
                _ => CornerRadius::ZERO,
            };
            // YNAB 4's tabs are glass buttons; the chosen one is pressed in, flat and grey.
            if selected {
                p.rect_filled(r, cr, fill);
            } else {
                theme::gloss(p, r, cr, theme::glass_top(resp.hovered(), true), theme::Shade::Glass);
            }
            p.rect_stroke(
                r,
                cr,
                Stroke::new(1.0, theme::ink().frame_edge.lerp_to_gamma(Color32::BLACK, 0.3)),
                StrokeKind::Inside,
            );
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                tr(t.label()),
                font,
                theme::ink().text,
            );
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                st.tab = *t;
            }
        }
    });
    ui.add_space(8.0);

    let body = ui.available_rect_before_wrap();
    let side_w = if st.tab == Tab::IncomeExpense {
        0.0
    } else {
        // YNAB 4's report key takes about a quarter of the window.
        (body.width() * 0.3).clamp(300.0, 380.0)
    };
    let main = Rect::from_min_max(body.min, egui::pos2(body.max.x - side_w, body.max.y));
    let side = Rect::from_min_max(egui::pos2(main.max.x, body.min.y), body.max);
    ui.painter().rect_filled(
        main,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 6,
            se: if side_w > 0.0 { 0 } else { 6 },
        },
        theme::ink().surface,
    );
    if side_w > 0.0 {
        ui.painter().rect_filled(
            side,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: 0,
                se: 6,
            },
            SIDE,
        );
    }

    let padding = if st.tab == Tab::NetWorth {
        Vec2::new(16.0, 16.0)
    } else {
        Vec2::new(16.0, 18.0)
    };
    let mut main_ui = ui.new_child(egui::UiBuilder::new().max_rect(main.shrink2(padding)));
    header(&mut main_ui, s, st, &filter);
    let chart = main_ui.available_rect_before_wrap();
    match st.tab {
        Tab::ByCategory | Tab::ByPayee => {
            if st.tab == Tab::ByPayee {
                st.drill = None;
            }
            let drill = st.drill.clone();
            let (slices, head, other) = match (&drill, st.tab) {
                (Some((master, _)), _) => (
                    report(st, s, &filter, ("subcategory", master.clone()), |f| {
                        s.spending_by_subcategory(f, master)
                    }),
                    "Category",
                    "All Other Categories",
                ),
                (None, Tab::ByCategory) => (
                    report(st, s, &filter, ("category", String::new()), |f| {
                        s.spending_by_category(f)
                    }),
                    "Category",
                    "All Other Categories",
                ),
                _ => (
                    report(st, s, &filter, ("payee", String::new()), |f| {
                        s.spending_by_payee(f)
                    }),
                    "Payee",
                    "All Other Payees",
                ),
            };
            let mut slices = Vec::clone(&slices);
            if st.tab == Tab::ByCategory {
                for slice in &mut slices {
                    slice.name = category_name(&slice.id, &slice.name).to_owned();
                }
            }
            let mut chart = chart;
            if let Some((_, name)) = &drill {
                // YNAB 4 shows one master category's categories after a click on it.
                let mut back = main_ui.new_child(egui::UiBuilder::new().max_rect(chart));
                back.horizontal(|ui| {
                    let back = egui::Label::new(
                        egui::RichText::new(crate::mirror::with_back_arrow(tr("All Categories")))
                            .color(theme::accents(ui.ctx()).action)
                            .size(15.0),
                    )
                    .sense(Sense::click());
                    if ui
                        .add(back)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        st.drill = None;
                    }
                    ui.label(theme::bold(ui_text(category_name("", name))).size(15.0));
                });
                chart.min.y += 28.0;
            }
            let shown = group_slices(&slices, tr(other));
            donut(&main_ui, chart, &shown, f);
            let grouped = slices.len() > shown.len();
            let rows: Vec<SideRow> = slices
                .iter()
                .enumerate()
                .map(|(i, sl)| SideRow {
                    clickable: true,
                    mark: None,
                    dot: Some(if grouped && i >= 9 {
                        OTHER
                    } else {
                        PALETTE[i % PALETTE.len()]
                    }),
                    name: sl.name.clone(),
                    amount: sl.amount,
                })
                .collect();
            let total = slices.iter().fold(Money::ZERO, |a, x| a + x.amount);
            if let Some(i) = side_rows(ui, side, head, "Spending", &rows, Some(total), f) {
                let slice = &slices[i];
                match (&drill, st.tab) {
                    (None, Tab::ByCategory) => {
                        st.drill = Some((slice.id.clone(), slice.name.clone()));
                    }
                    (Some(_), _) => {
                        st.lines = Some((
                            slice.name.clone(),
                            ob_app::SpendingPick::Category(slice.id.clone()),
                        ));
                    }
                    _ => {
                        st.lines = Some((
                            slice.name.clone(),
                            ob_app::SpendingPick::Payee(slice.id.clone()),
                        ));
                    }
                }
            }
        }
        Tab::Trends => {
            let t = report(st, s, &filter, (), |f| s.spending_trends(f));
            trends_chart(&main_ui, chart, &t, f);
            // YNAB 4 marks the first month too, against the month before the timeframe.
            let before = ReportFilter {
                from: filter.from.prev(),
                to: filter.from.prev(),
                ..filter.clone()
            };
            let mut prev = report(st, s, &before, (), |f| s.spending_trends(f))
                .months
                .first()
                .map(|m| m.total);
            let rows: Vec<SideRow> = t
                .months
                .iter()
                .map(|m| {
                    let mark = prev.map(|p| changed(m.total, p, PALETTE[0], PALETTE[4]));
                    prev = Some(m.total);
                    SideRow {
                        clickable: false,
                        mark: mark.flatten(),
                        dot: None,
                        name: crate::locale::month_year_raw(m.month, false),
                        amount: m.total,
                    }
                })
                .collect();
            let total = t.months.iter().fold(Money::ZERO, |a, x| a + x.total);
            side_rows(ui, side, "Month", "Spending", &rows, Some(total), f);
        }
        Tab::NetWorth => {
            let nw = report(st, s, &filter, (), |f| s.net_worth(f));
            worth_chart(&main_ui, chart, &nw, f, &mut st.worth_selection);
            let mut prev: Option<Money> = None;
            let rows: Vec<SideRow> = nw
                .iter()
                .map(|m| {
                    let mark = prev.and_then(|p| changed(m.net(), p, PALETTE[4], PALETTE[0]));
                    prev = Some(m.net());
                    SideRow {
                        clickable: false,
                        mark,
                        dot: None,
                        name: crate::locale::month_year_raw(m.month, false),
                        amount: m.net(),
                    }
                })
                .collect();
            side_rows(ui, side, "Month", "Net Worth", &rows, None, f);
        }
        Tab::IncomeExpense => {
            let ie = report(st, s, &filter, (), |f| s.income_expense(f));
            let mut table_ui = main_ui.new_child(egui::UiBuilder::new().max_rect(chart));
            income_expense_table(&mut table_ui, &ie, f, &mut st.open_rows);
        }
    }
    ui.allocate_rect(body, Sense::hover());
    timeframe_popover(ui.ctx(), s, today, st);
    transactions_window(ui.ctx(), s, f, &filter, st);
}

/// A report computed from `filter`, kept until the budget changes. `kind` tells apart reports of
/// the same type computed differently from one filter.
fn report<K, T>(
    st: &mut ReportsState,
    s: &Session,
    filter: &ReportFilter,
    kind: K,
    make: impl FnOnce(&ReportFilter) -> T,
) -> std::rc::Rc<T>
where
    K: Eq + std::hash::Hash + 'static,
    T: 'static,
{
    st.memo
        .get(s.revision(), (FilterKey::of(filter), kind), || make(filter))
}

/// The transactions behind a figure, as YNAB 4's `showTransactionList` lists them.
fn transactions_window(
    ctx: &egui::Context,
    s: &Session,
    f: &Formats,
    filter: &ReportFilter,
    st: &mut ReportsState,
) {
    let Some((title, pick)) = st.lines.clone() else {
        return;
    };
    let lines = report(st, s, filter, format!("{pick:?}"), |f| {
        s.spending_lines_for(f, &pick)
    });
    let total = lines.iter().fold(Money::ZERO, |a, x| a + x.amount);
    let mut close = false;
    let modal = crate::theme::modal(ctx, egui::Id::unique("report-transactions")).show(ctx, |ui| {
        ui.set_width(760.0);
        ui.horizontal(|ui| {
            ui.colored_label(
                theme::accents(ui.ctx()).action,
                theme::bold(ui_text(&title)).size(19.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(theme::bold(f.money(total)).size(17.0));
            });
        });
        ui.label(
            egui::RichText::new(crate::locale::message(
                "{0} transactions",
                &[&lines.len().to_string()],
            ))
            .weak(),
        );
        ui.add_space(6.0);
        let height = (ctx.content_rect().height() - 220.0).clamp(160.0, 520.0);
        egui_extras::TableBuilder::new(ui)
            .striped(true)
            .cell_margin(theme::CELL_MARGIN)
            .edge_margin(false)
            .max_scroll_height(height)
            .column(egui_extras::Column::exact(84.0))
            .column(egui_extras::Column::exact(120.0))
            .column(egui_extras::Column::exact(150.0))
            .column(egui_extras::Column::exact(170.0))
            .column(egui_extras::Column::remainder().at_least(80.0))
            .column(egui_extras::Column::exact(90.0))
            .header(22.0, |mut h| {
                for label in ["Date", "Account", "Payee", "Category", "Memo"] {
                    h.col(|ui| {
                        ui.strong(tr(label));
                    });
                }
                h.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.strong(tr("Amount"));
                    });
                });
            })
            .body(|body| {
                body.rows(22.0, lines.len(), |mut row| {
                    let line = &lines[row.index()];
                    row.col(|ui| {
                        ui.label(f.date(line.date));
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(ui_text(&line.account)).truncate());
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(ui_text(&line.payee)).truncate());
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(ui_text(&line.category)).truncate());
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(&line.memo).truncate());
                    });
                    row.col(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(f.signed(line.amount));
                        });
                    });
                });
            });
        ui.add_space(8.0);
        ui.separator();
        theme::dialog_footer(ui, |ui| {
            if ui.add(theme::primary_button(ui, tr("Close"))).clicked() {
                close = true;
            }
        });
    });
    if close || modal.should_close() {
        st.lines = None;
    }
}

/// The Timeframe popover: the presets across the top, From and Through months, Cancel and Done.
fn timeframe_popover(ctx: &egui::Context, s: &Session, today: Date, st: &mut ReportsState) {
    let Some(edit) = st.timeframe_edit.as_mut() else {
        return;
    };
    let first = s.first_month();
    let mut done_pick = None;
    let mut cancel = false;
    let action_color = theme::accents(ctx).action;
    // YNAB 4's Timeframe pop-up: a grey title band, white rows, a grey button band.
    let band = theme::band_grey();
    let rule = theme::ink().frame_edge;
    let w = 560.0;
    let area = egui::Area::new(egui::Id::unique("timeframe-popover"))
        .order(egui::Order::Foreground)
        .fixed_pos(edit.anchor)
        .show(ctx, |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let top = ui.cursor().min;
            // The arrow up to the Timeframe link.
            let tip = top + Vec2::new(66.0, 0.0);
            ui.add_space(9.0);
            let frame = egui::Frame::new()
                .fill(theme::ink().surface)
                .stroke(Stroke::new(1.0, theme::ink().frame_edge.lerp_to_gamma(Color32::BLACK, 0.3)))
                .corner_radius(CornerRadius::same(5))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_black_alpha(60),
                });
            frame.show(ui, |ui| {
                ui.set_width(w);
                let section = |ui: &mut egui::Ui,
                               fill: Color32,
                               h: f32,
                               add: &mut dyn FnMut(&mut egui::Ui)| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::ZERO, fill);
                    ui.painter()
                        .line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, rule));
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(r.shrink2(Vec2::new(14.0, 0.0)))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    add(&mut child);
                };
                section(ui, band, 34.0, &mut |ui| {
                    ui.label(
                        egui::RichText::new(tr("Timeframe"))
                            .size(17.0)
                            .color(theme::ink().title),
                    );
                });
                section(ui, theme::ink().surface, 34.0, &mut |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for t in Timeframe::ALL {
                        let on = edit.preset == Some(t);
                        let text = egui::RichText::new(tr(t.label())).size(14.0).color(if on {
                            Color32::WHITE
                        } else {
                            action_color
                        });
                        let b = egui::Button::new(text)
                            .fill(if on {
                                Color32::from_rgb(106, 180, 220)
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(12))
                            .min_size(Vec2::new(0.0, 24.0));
                        if ui.add(b).clicked() {
                            edit.preset = Some(t);
                            (edit.from, edit.to) = t.months(today, first);
                        }
                    }
                });
                let years: Vec<i32> = (first.year..=today.year.max(first.year)).collect();
                let mut changed = false;
                section(ui, theme::ink().surface, 48.0, &mut |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (label, m, id) in [
                        ("From:", &mut edit.from, "tf-from"),
                        ("Through:", &mut edit.to, "tf-to"),
                    ] {
                        ui.label(
                            egui::RichText::new(tr(label))
                                .size(14.0)
                                .color(theme::ink().text),
                        );
                        let (mut mo, mut y) = (m.month, m.year);
                        egui::ComboBox::from_id_salt((id, "month"))
                            .width(100.0)
                            .selected_text(ui_text(month_name(*m, false)))
                            .show_ui(ui, |ui| {
                                for k in 1..=12 {
                                    let name = ui_text(month_name(
                                        Month::new(y, k).expect("month"),
                                        false,
                                    ));
                                    changed |= ui.selectable_value(&mut mo, k, name).clicked();
                                }
                            });
                        egui::ComboBox::from_id_salt((id, "year"))
                            .width(62.0)
                            .selected_text(y.to_string())
                            .show_ui(ui, |ui| {
                                for yy in &years {
                                    changed |=
                                        ui.selectable_value(&mut y, *yy, yy.to_string()).clicked();
                                }
                            });
                        if let Ok(n) = Month::new(y, mo) {
                            *m = n;
                        }
                        ui.add_space(6.0);
                    }
                });
                if changed {
                    edit.preset = None;
                }
                section(ui, band, 40.0, &mut |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui.add(theme::done_button(tr("Done"))).clicked() {
                            done_pick = Some((edit.preset, edit.from, edit.to));
                        }
                        if ui.add(theme::cancel_button(tr("Cancel"))).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
            theme::popover_arrow(ui.painter(), tip, true, band);
        });
    // A click outside closes it, like Cancel.
    if std::mem::take(&mut edit.just_opened) {
    } else if area.response.clicked_elsewhere() && !ctx.any_popup_open() {
        cancel = true;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel = true;
    }
    if let Some((preset, from, to)) = done_pick {
        match preset {
            Some(t) => {
                st.timeframe = t;
                st.custom = None;
            }
            None => st.custom = Some(if from <= to { (from, to) } else { (to, from) }),
        }
        st.timeframe_edit = None;
    } else if cancel {
        st.timeframe_edit = None;
    }
}

/// The title, Export, and the filter box.
fn header(ui: &mut egui::Ui, s: &Session, st: &mut ReportsState, filter: &ReportFilter) {
    let worth = st.tab == Tab::NetWorth;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(tr(st.tab.label()))
                .size(if worth { 22.0 } else { 23.0 })
                .color(theme::ink().title),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::tool_button(ui, Some(Icon::Import), tr("Export"), false)
                .on_hover_text(tr("Save this report as a CSV file"))
                .clicked()
            {
                st.message = Some(export(s, st, filter));
            }
            if let Some(m) = &st.message {
                ui.weak(m);
            }
        });
    });
    ui.add_space(10.0);
    egui::Frame::new()
        .fill(theme::ink().control)
        .stroke(Stroke::new(1.0, theme::ink().line))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(if worth {
            egui::Margin::symmetric(12, 8)
        } else {
            egui::Margin::symmetric(10, 8)
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("report-filters")
                .num_columns(2)
                .spacing(if worth { [24.0, 4.0] } else { [28.0, 5.0] })
                .show(ui, |ui| {
                    ui.label(tr("Timeframe:"));
                    let resp = link(ui, &timeframe_label(st), true);
                    if resp.clicked() {
                        let (from, to) = (filter.from, filter.to);
                        st.timeframe_edit = Some(TimeframeEdit {
                            preset: if st.custom.is_some() {
                                None
                            } else {
                                Some(st.timeframe)
                            },
                            from,
                            to,
                            anchor: resp.rect.left_bottom()
                                + Vec2::new(-66.0 + resp.rect.width() / 2.0, 2.0),
                            just_opened: true,
                        });
                    }
                    ui.end_row();

                    ui.label(tr("Categories:"));
                    let masters = s.report_masters();
                    let shown = masters
                        .iter()
                        .filter(|(id, _)| !st.hidden_masters.contains(id))
                        .count();
                    let label = if shown == masters.len() {
                        tr("All Categories").to_string()
                    } else {
                        message(
                            "{0} of {1} Categories",
                            &[&shown.to_string(), &masters.len().to_string()],
                        )
                    };
                    let resp = link(ui, &label, !worth);
                    if !worth {
                        egui::Popup::menu(&resp)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                // YNAB 4: a grey "Categories" band, then blue Select All / None.
                                theme::list_header(ui, tr("Categories"));
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    if ui.link(tr("Select All")).clicked() {
                                        st.hidden_masters.clear();
                                    }
                                    if ui.link(tr("Select None")).clicked() {
                                        st.hidden_masters =
                                            masters.iter().map(|(id, _)| id.clone()).collect();
                                    }
                                });
                                ui.separator();
                                for (id, name) in &masters {
                                    let mut on = !st.hidden_masters.contains(id);
                                    if theme::tick_label(ui, &mut on, ui_text(category_name(id, name)))
                                        .changed()
                                    {
                                        if on {
                                            st.hidden_masters.remove(id);
                                        } else {
                                            st.hidden_masters.insert(id.clone());
                                        }
                                    }
                                }
                            });
                    }
                    ui.end_row();

                    ui.label(tr("Payees:"));
                    let payees = s.report_payees();
                    let label = if st.hidden_payees.is_empty() {
                        tr("All Payees").to_string()
                    } else {
                        message(
                            "{0} of {1} Payees",
                            &[
                                &(payees.len() - st.hidden_payees.len()).to_string(),
                                &payees.len().to_string(),
                            ],
                        )
                    };
                    let resp = link(ui, &label, !worth);
                    if !worth {
                        egui::Popup::menu(&resp)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                theme::list_header(
                                    ui,
                                    tr("Payees:").trim_end_matches([':', '：', ' ', '\u{a0}']),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    if ui.link(tr("Select All")).clicked() {
                                        st.hidden_payees.clear();
                                    }
                                    if ui.link(tr("Select None")).clicked() {
                                        st.hidden_payees = payees.iter().cloned().collect();
                                    }
                                });
                                ui.separator();
                                egui::ScrollArea::vertical()
                                    .max_height(300.0)
                                    .show(ui, |ui| {
                                        for name in &payees {
                                            let mut on = !st.hidden_payees.contains(name);
                                            if theme::tick_label(ui, &mut on, ui_text(name)).changed() {
                                                if on {
                                                    st.hidden_payees.remove(name);
                                                } else {
                                                    st.hidden_payees.insert(name.clone());
                                                }
                                            }
                                        }
                                    });
                            });
                    }
                    ui.end_row();

                    ui.label(tr("Accounts:"));
                    let current = filter.accounts.clone();
                    let resp = link(ui, &scope_label(&current, s), true);
                    egui::Popup::menu(&resp).show(|ui| {
                        let choose =
                            |ui: &mut egui::Ui, scope: AccountScope, st: &mut ReportsState| {
                                if ui
                                    .selectable_label(current == scope, scope_label(&scope, s))
                                    .clicked()
                                {
                                    if worth {
                                        st.worth_accounts = scope;
                                    } else {
                                        st.accounts = scope;
                                    }
                                    ui.close();
                                }
                            };
                        choose(ui, AccountScope::Budget, st);
                        choose(ui, AccountScope::OffBudget, st);
                        choose(ui, AccountScope::All, st);
                        ui.separator();
                        for a in s
                            .sidebar()
                            .budget_accounts
                            .iter()
                            .chain(&s.sidebar().off_budget_accounts)
                        {
                            choose(ui, AccountScope::One(a.id.clone()), st);
                        }
                    });
                    ui.end_row();
                });
        });
}

/// A blue "This Year ▾" filter link (grey and inert when it doesn't apply).
fn scope_label(scope: &AccountScope, session: &Session) -> String {
    let label = scope.label(session);
    match scope {
        AccountScope::One(id) if session.budget().account(id).is_some() => ui_text(&label),
        _ => tr(&label).to_owned(),
    }
}

fn link(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let font = FontId::proportional(14.0);
    let colour = if enabled {
        theme::accents(ui.ctx()).action
    } else {
        theme::ink().muted
    };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, colour);
    let w = galley.size().x + if enabled { 16.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(
        Vec2::new(w, galley.size().y),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled {
        crate::access::button(&resp, text);
    } else {
        crate::access::text(&resp, text);
    }
    let p = ui.painter();
    p.galley(r.min, galley.clone(), colour);
    if enabled {
        theme::paint_icon(
            p,
            Rect::from_center_size(
                egui::pos2(r.max.x - 6.0, r.center().y + 1.0),
                Vec2::splat(10.0),
            ),
            Icon::TriangleDown,
            colour,
        );
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// A row of the dark list on the right.
struct SideRow {
    /// ▲ or ▼ against the month before, and its colour.
    mark: Option<(bool, Color32)>,
    dot: Option<Color32>,
    name: String,
    amount: Money,
    /// Opens what is behind it.
    clickable: bool,
}

/// ▲ (in `up`) if the figure rose from `prev`, ▼ (in `down`) if it fell.
fn changed(now: Money, prev: Money, up: Color32, down: Color32) -> Option<(bool, Color32)> {
    match now.cmp(&prev) {
        std::cmp::Ordering::Greater => Some((true, up)),
        std::cmp::Ordering::Less => Some((false, down)),
        std::cmp::Ordering::Equal => None,
    }
}

/// The dark list on the right: a header, the rows (scrolling when they don't fit), and the
/// total, kept in view at the bottom when the list scrolls.
fn side_rows(
    ui: &mut egui::Ui,
    r: Rect,
    left: &str,
    right: &str,
    rows: &[SideRow],
    total: Option<Money>,
    f: &Formats,
) -> Option<usize> {
    let mut picked = None;
    let x0 = r.min.x + 30.0;
    let x1 = r.max.x - 26.0;
    let row_h = 29.0;
    {
        let p = ui.painter();
        let y = r.min.y + 36.0;
        p.text(
            egui::pos2(x0 - 8.0, y),
            Align2::LEFT_CENTER,
            tr(left),
            FontId::proportional(12.5),
            SIDE_HEAD,
        );
        p.text(
            egui::pos2(x1, y),
            Align2::RIGHT_CENTER,
            tr(right),
            FontId::proportional(12.5),
            SIDE_HEAD,
        );
        p.line_segment(
            [egui::pos2(r.min.x, y + 14.0), egui::pos2(r.max.x, y + 14.0)],
            Stroke::new(1.0, SIDE_LINE),
        );
    }
    let top = r.min.y + 52.0;
    let total_h = if total.is_some() { 60.0 } else { 10.0 };
    let need = row_h * rows.len() as f32;
    let room = (r.max.y - total_h - top).max(row_h);
    let scrolls = need > room;
    let list = Rect::from_min_max(
        egui::pos2(r.min.x, top),
        egui::pos2(r.max.x, top + need.min(room)),
    );
    let mut draw = |ui: &mut egui::Ui| {
        for (i, row) in rows.iter().enumerate() {
            let sense = if row.clickable {
                Sense::click()
            } else {
                Sense::hover()
            };
            let (cell, resp) = ui.allocate_exact_size(Vec2::new(list.width(), row_h), sense);
            let spoken = format!("{}: {}", row.name, f.money(row.amount));
            if row.clickable {
                crate::access::button(&resp, &spoken);
            } else {
                crate::access::text(&resp, &spoken);
            }
            if row.clickable {
                if resp.hovered() {
                    ui.painter()
                        .rect_filled(cell, 0, Color32::from_white_alpha(18));
                }
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    picked = Some(i);
                }
            }
            let p = ui.painter();
            let y = cell.center().y;
            let c = egui::pos2(x0 - 14.0, y);
            if let Some(dot) = row.dot {
                p.circle_filled(c, 3.5, dot);
            }
            if let Some((up, colour)) = row.mark {
                let pts = if up {
                    vec![
                        c + Vec2::new(0.0, -4.5),
                        c + Vec2::new(4.5, 3.5),
                        c + Vec2::new(-4.5, 3.5),
                    ]
                } else {
                    vec![
                        c + Vec2::new(-4.5, -3.5),
                        c + Vec2::new(4.5, -3.5),
                        c + Vec2::new(0.0, 4.5),
                    ]
                };
                p.add(Shape::convex_polygon(pts, colour, Stroke::NONE));
            }
            p.text(
                egui::pos2(x0 - 4.0, y),
                Align2::LEFT_CENTER,
                ui_text(&row.name),
                FontId::proportional(13.5),
                Color32::WHITE,
            );
            p.text(
                egui::pos2(x1, y),
                Align2::RIGHT_CENTER,
                f.money(row.amount),
                FontId::proportional(13.5),
                Color32::WHITE,
            );
        }
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.spacing_mut().item_spacing.y = 0.0;
    if scrolls {
        egui::ScrollArea::vertical()
            .id_salt(("side-rows", left, right))
            .max_height(list.height())
            .auto_shrink([false, true])
            .show(&mut child, &mut draw);
    } else {
        draw(&mut child);
    }
    let p = ui.painter();
    let y = list.max.y + 8.0;
    p.line_segment(
        [egui::pos2(r.min.x, y), egui::pos2(r.max.x, y)],
        Stroke::new(1.0, SIDE_LINE),
    );
    if let Some(t) = total {
        let ty = if scrolls { r.max.y - 30.0 } else { y + 20.0 };
        p.text(
            egui::pos2(x0 - 8.0, ty),
            Align2::LEFT_CENTER,
            tr("Total"),
            FontId::proportional(20.0),
            SIDE_HEAD,
        );
        p.text(
            egui::pos2(x1, ty),
            Align2::RIGHT_CENTER,
            f.money(t),
            theme::bold_font(22.0),
            Color32::WHITE,
        );
    }
    picked
}

/// A donut slice: its name, amount and colour.
struct Wedge {
    name: String,
    amount: Money,
    colour: Color32,
}

/// YNAB 4 draws at most ten slices: the nine largest, then the rest as one grey slice.
fn group_slices(slices: &[Slice], other: &str) -> Vec<Wedge> {
    let mut out: Vec<Wedge> = slices
        .iter()
        .take(if slices.len() > 10 { 9 } else { slices.len() })
        .enumerate()
        .map(|(i, s)| Wedge {
            name: s.name.clone(),
            amount: s.amount,
            colour: PALETTE[i % PALETTE.len()],
        })
        .collect();
    if slices.len() > 10 {
        let rest = slices[9..].iter().fold(Money::ZERO, |a, s| a + s.amount);
        out.push(Wedge {
            name: other.to_owned(),
            amount: rest,
            colour: OTHER,
        });
    }
    out
}

/// A donut: slices from three o'clock going anticlockwise, labels on leader lines, and the total
/// in the middle.
fn donut(ui: &egui::Ui, area: Rect, slices: &[Wedge], f: &Formats) {
    let p = ui.painter();
    let total = slices.iter().fold(Money::ZERO, |a, s| a + s.amount);
    let c = area.center() + Vec2::new(0.0, 10.0);
    let r_out = (area.width() * 0.30).min(area.height() * 0.40).max(60.0);
    let r_in = r_out * 0.5;
    if total.is_zero() {
        p.text(
            c,
            Align2::CENTER_CENTER,
            tr("No spending in this timeframe"),
            FontId::proportional(16.0),
            theme::ink().text_weak,
        );
        return;
    }
    let tau = std::f32::consts::TAU;
    let at = |a: f32, r: f32| c + Vec2::new(a.cos() * r, -a.sin() * r);
    let mut start = 0.0_f32;
    let mut labels: Vec<(f32, String, String)> = Vec::new();
    for s in slices {
        let sweep = tau * (s.amount.milli() as f32 / total.milli() as f32);
        let steps = ((sweep / tau) * 180.0).ceil().max(2.0) as usize;
        let colour = s.colour;
        // One mesh per slice, so there are no seams inside it.
        let mut mesh = egui::Mesh::default();
        for k in 0..=steps {
            let a = start + sweep * k as f32 / steps as f32;
            mesh.colored_vertex(at(a, r_in), colour);
            mesh.colored_vertex(at(a, r_out), colour);
        }
        for k in 0..steps as u32 {
            let i = 2 * k;
            mesh.add_triangle(i, i + 1, i + 3);
            mesh.add_triangle(i, i + 3, i + 2);
        }
        p.add(Shape::mesh(mesh));
        labels.push((
            start + sweep / 2.0,
            ui_text(&s.name),
            format!("{} ({}%)", f.money(s.amount), percent(s.amount, total)),
        ));
        start += sweep;
    }
    // White gaps between slices.
    let mut a = 0.0_f32;
    for s in slices {
        p.line_segment(
            [at(a, r_in), at(a, r_out)],
            Stroke::new(2.5, theme::ink().surface),
        );
        a += tau * (s.amount.milli() as f32 / total.milli() as f32);
    }
    p.text(
        c - Vec2::new(0.0, 12.0),
        Align2::CENTER_CENTER,
        tr("Total Spending"),
        FontId::proportional(20.0),
        theme::ink().text,
    );
    p.text(
        c + Vec2::new(0.0, 12.0),
        Align2::CENTER_CENTER,
        f.money(total),
        theme::bold_font(20.0),
        theme::ink().text,
    );

    // Labels: each side sorted top to bottom and kept apart.
    let mut sides: [Vec<(f32, Pos2, String, String)>; 2] = [Vec::new(), Vec::new()];
    for (mid, name, value) in labels {
        let anchor = at(mid, r_out * 0.92);
        let right = mid.cos() >= 0.0;
        let y = at(mid, r_out + 26.0).y;
        sides[usize::from(right)].push((y, anchor, name, value));
    }
    for (side, items) in sides.iter_mut().enumerate() {
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Two-line labels need about 48 points each; push them apart, then back up if the last
        // one would fall off the bottom.
        let gap = 48.0;
        let mut last = f32::MIN;
        for it in items.iter_mut() {
            it.0 = it.0.max(last + gap);
            last = it.0;
        }
        let overflow = last - (area.max.y - 24.0);
        if overflow > 0.0 {
            let mut next = f32::MAX;
            for it in items.iter_mut().rev() {
                it.0 = (it.0 - overflow).min(next - gap).max(area.min.y + 20.0);
                next = it.0;
            }
        }
        let right = side == 1;
        for (y, anchor, name, value) in items.iter() {
            let x_text = if right {
                c.x + r_out + 30.0
            } else {
                c.x - r_out - 30.0
            };
            let elbow = egui::pos2(
                if right {
                    c.x + r_out + 10.0
                } else {
                    c.x - r_out - 10.0
                }
                .min(area.max.x)
                .max(area.min.x),
                *y,
            );
            let end = egui::pos2(x_text, *y);
            let line = Stroke::new(1.0, theme::ink().chart_axis);
            p.line_segment([*anchor, elbow], line);
            p.line_segment([elbow, end], line);
            let align = if right {
                Align2::LEFT_BOTTOM
            } else {
                Align2::RIGHT_BOTTOM
            };
            // Left of the donut the two lines are still left-aligned, as one block ending at
            // the leader line (and kept inside the chart).
            let font = FontId::proportional(12.5);
            let block = p
                .layout_no_wrap(name.clone(), font.clone(), theme::ink().text)
                .size()
                .x
                .max(
                    p.layout_no_wrap(value.clone(), font.clone(), theme::ink().text)
                        .size()
                        .x,
                );
            let _ = align;
            let tx = if right {
                end.x + 4.0
            } else {
                (end.x - 4.0 - block).max(area.min.x)
            };
            p.text(
                egui::pos2(tx, *y + 2.0),
                Align2::LEFT_BOTTOM,
                name,
                font.clone(),
                theme::ink().text,
            );
            p.text(
                egui::pos2(tx, *y - 1.0),
                Align2::LEFT_TOP,
                value,
                font,
                theme::ink().text,
            );
        }
    }
}

/// YNAB 4's axis step: the smallest 1, 2 or 5 × 10ⁿ that covers `span` in at most ten steps
/// (18,500 → 2,000; 6,016 → 1,000; 702 → 100).
fn nice_step(span: f64) -> f64 {
    let raw = (span / 10.0).max(0.01);
    let mag = 10f64.powf(raw.log10().floor());
    for k in [1.0, 2.0, 5.0, 10.0] {
        if k * mag >= raw - 1e-9 {
            return k * mag;
        }
    }
    10.0 * mag
}

/// Axes with £ labels on the left and month labels below; returns the plot area and a value→y map.
fn axes(
    p: &egui::Painter,
    area: Rect,
    lo: f64,
    hi: f64,
    months: &[Month],
    f: &Formats,
) -> (Rect, impl Fn(f64) -> f32) {
    let step = nice_step(hi - lo);
    let lo = (lo / step).floor() * step;
    let hi = ((hi / step).ceil() * step).max(lo + step);
    let plot = Rect::from_min_max(
        area.min + Vec2::new(90.0, 30.0),
        area.max - Vec2::new(10.0, 40.0),
    );
    let y_of = move |v: f64| plot.max.y - ((v - lo) / (hi - lo)) as f32 * plot.height();
    let mut v = lo;
    while v <= hi + step / 2.0 {
        let y = y_of(v);
        p.line_segment(
            [egui::pos2(plot.min.x, y), egui::pos2(plot.max.x, y)],
            Stroke::new(1.0, theme::ink().chart_grid),
        );
        let m = Money::from_milli((v * 1000.0).round() as i64);
        p.text(
            egui::pos2(plot.min.x - 12.0, y),
            Align2::RIGHT_CENTER,
            f.money(m),
            FontId::proportional(14.0),
            theme::ink().text,
        );
        v += step;
    }
    p.line_segment(
        [plot.left_top(), plot.left_bottom()],
        Stroke::new(1.0, theme::ink().chart_axis),
    );
    p.line_segment(
        [
            egui::pos2(plot.min.x, y_of(lo)),
            egui::pos2(plot.max.x, y_of(lo)),
        ],
        Stroke::new(1.0, theme::ink().chart_axis),
    );
    let slot = plot.width() / months.len().max(1) as f32;
    // A tick for every month, but a label only every few, so at most eleven show.
    let every = months.len().div_ceil(11).max(1);
    for (i, m) in months.iter().enumerate() {
        let x = plot.min.x + slot * (i as f32 + 0.5);
        let tick = plot.min.x + slot * i as f32;
        p.line_segment(
            [
                egui::pos2(tick, plot.max.y),
                egui::pos2(tick, plot.max.y + 5.0),
            ],
            Stroke::new(1.0, theme::ink().chart_axis),
        );
        if i % every != 0 {
            continue;
        }
        p.text(
            egui::pos2(x, plot.max.y + 20.0),
            Align2::CENTER_CENTER,
            month_short(*m),
            FontId::proportional(14.0),
            theme::ink().text,
        );
    }
    (plot, y_of)
}

fn trends_chart(ui: &egui::Ui, area: Rect, t: &ob_app::Trends, f: &Formats) {
    let p = ui.painter();
    let months: Vec<Month> = t.months.iter().map(|m| m.month).collect();
    let max = t.months.iter().map(|m| m.total.milli()).max().unwrap_or(0) as f64 / 1000.0;
    let (plot, y_of) = axes(p, area, 0.0, max.max(1.0), &months, f);
    let slot = plot.width() / months.len().max(1) as f32;
    for (i, m) in t.months.iter().enumerate() {
        // Bars fill most of their slot; when months are packed tight, all but a pixel.
        let w = if slot > 12.0 {
            slot * 0.64
        } else {
            (slot - 1.0).max(1.0)
        };
        let x = plot.min.x + slot * i as f32 + (slot - w) / 2.0;
        let mut base = 0.0;
        for (k, a) in m.amounts.iter().enumerate() {
            if !a.is_positive() {
                continue;
            }
            let v = a.milli() as f64 / 1000.0;
            let r =
                Rect::from_min_max(egui::pos2(x, y_of(base + v)), egui::pos2(x + w, y_of(base)));
            p.rect_filled(r, CornerRadius::ZERO, PALETTE[k % PALETTE.len()]);
            base += v;
        }
    }
}

fn worth_chart(
    ui: &egui::Ui,
    area: Rect,
    nw: &[ob_app::NetWorthMonth],
    f: &Formats,
    selection: &mut Option<(Month, bool)>,
) {
    let p = ui.painter();
    let chart = Rect::from_min_max(area.min + Vec2::new(0.0, 64.0), area.max);
    let months: Vec<Month> = nw.iter().map(|m| m.month).collect();
    let to_f = |m: Money| m.milli() as f64 / 1000.0;
    let hi = nw
        .iter()
        .map(|m| to_f(m.assets).max(to_f(m.debts)).max(to_f(m.net())))
        .fold(0.0, f64::max);
    let lo = nw.iter().map(|m| to_f(m.net())).fold(0.0, f64::min);
    let (plot, y_of) = axes(p, chart, lo, hi.max(1.0), &months, f);
    let slot = plot.width() / months.len().max(1) as f32;
    let zero = y_of(0.0);
    let bar = |index: usize, assets: bool, amount: Money| {
        let offset = if assets { 0.5 } else { 0.18 };
        let left = plot.min.x + slot * (index as f32 + offset);
        Rect::from_min_max(
            egui::pos2(left, y_of(to_f(amount))),
            egui::pos2(left + slot * 0.32, zero),
        )
    };
    let hovered = ui
        .ctx()
        .pointer_hover_pos()
        .filter(|pos| plot.contains(*pos))
        .and_then(|pos| {
            nw.iter().enumerate().find_map(|(index, month)| {
                [false, true]
                    .into_iter()
                    .find(|assets| {
                        let amount = if *assets { month.assets } else { month.debts };
                        amount.is_positive() && bar(index, *assets, amount).contains(pos)
                    })
                    .map(|assets| (month.month, assets))
            })
        });
    if let Some(hovered) = hovered {
        *selection = Some(hovered);
    }
    let selected_month = selection.and_then(|(month, _)| nw.iter().find(|row| row.month == month));
    if selected_month.is_none() {
        *selection = None;
    }
    if let Some(last) = selected_month.or_else(|| nw.last()) {
        let items = [
            (tr("Debts"), DEBTS, last.debts),
            (tr("Assets"), ASSETS, last.assets),
            (tr("Net Worth"), NET_LINE, last.net()),
        ];
        // Laid out from the right edge, each item as wide as its figure, with a rule between.
        let value_font = theme::bold_font(20.0);
        let widths: Vec<f32> = items
            .iter()
            .map(|(name, _, m)| {
                let v = p
                    .layout_no_wrap(f.money(*m), value_font.clone(), theme::ink().text)
                    .size()
                    .x;
                let l = 30.0
                    + p.layout_no_wrap(
                        tr(name).into(),
                        FontId::proportional(14.0),
                        theme::ink().text,
                    )
                    .size()
                    .x;
                v.max(l)
            })
            .collect();
        let gap = 22.0;
        let total: f32 = widths.iter().sum::<f32>() + gap * 2.0 * (items.len() - 1) as f32;
        let mut x = area.max.x - total;
        let top = area.min.y + 10.0;
        for (i, (name, colour, m)) in items.iter().enumerate() {
            if i == 2 {
                p.line_segment(
                    [egui::pos2(x, top + 10.0), egui::pos2(x + 18.0, top + 10.0)],
                    Stroke::new(3.5, theme::ink().text),
                );
            } else {
                p.rect_filled(
                    Rect::from_min_size(egui::pos2(x, top + 1.0), Vec2::splat(18.0)),
                    CornerRadius::ZERO,
                    *colour,
                );
            }
            p.text(
                egui::pos2(x + 28.0, top + 10.0),
                Align2::LEFT_CENTER,
                *name,
                FontId::proportional(14.0),
                theme::ink().text,
            );
            p.text(
                egui::pos2(x, top + 34.0),
                Align2::LEFT_CENTER,
                f.money(*m),
                value_font.clone(),
                theme::ink().text,
            );
            x += widths[i] + gap;
            if i + 1 < items.len() {
                p.line_segment(
                    [egui::pos2(x, top - 6.0), egui::pos2(x, top + 46.0)],
                    Stroke::new(1.0, theme::ink().line),
                );
                x += gap;
            }
        }
    }
    // The net worth line, shaded down to zero (pink below, pale green above).
    let pts: Vec<Pos2> = nw
        .iter()
        .enumerate()
        .map(|(i, m)| egui::pos2(plot.min.x + slot * (i as f32 + 0.5), y_of(to_f(m.net()))))
        .collect();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let fill = |a: Pos2, b: Pos2| {
            let colour = if (a.y + b.y) / 2.0 > zero {
                theme::ink().expense_band
            } else {
                theme::ink().income_band
            };
            p.add(Shape::convex_polygon(
                vec![a, b, egui::pos2(b.x, zero), egui::pos2(a.x, zero)],
                colour,
                Stroke::NONE,
            ));
        };
        if (a.y - zero) * (b.y - zero) < 0.0 {
            let t = (zero - a.y) / (b.y - a.y);
            let cross = egui::pos2(a.x + (b.x - a.x) * t, zero);
            fill(a, cross);
            fill(cross, b);
        } else {
            fill(a, b);
        }
    }
    for (index, month) in nw.iter().enumerate() {
        for (assets, amount, color) in [(false, month.debts, DEBTS), (true, month.assets, ASSETS)] {
            if !amount.is_positive() {
                continue;
            }
            let rect = bar(index, assets, amount);
            let selected = *selection == Some((month.month, assets));
            let fill = if selected {
                color.lerp_to_gamma(Color32::WHITE, 0.22)
            } else {
                color
            };
            p.rect_filled(rect, CornerRadius::ZERO, fill);
            if selected {
                p.rect_stroke(
                    rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, theme::accents(ui.ctx()).action),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    if pts.len() > 1 {
        p.add(Shape::line(pts, Stroke::new(3.0, NET_LINE)));
    }
}

/// Income v. Expense: months across, Income and Expenses down, with rows that open.
fn income_expense_table(
    ui: &mut egui::Ui,
    ie: &ob_app::IncomeExpense,
    f: &Formats,
    open: &mut HashSet<String>,
) {
    let name_w = 300.0;
    let col_w = 150.0;
    ui.add_space(10.0);
    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = name_w + col_w * ie.months.len() as f32 + 20.0;
            let row = |ui: &mut egui::Ui,
                       name: &str,
                       amounts: &[Money],
                       style: u8,
                       key: Option<String>,
                       open: &mut HashSet<String>| {
                // style: 0 plain, 1 child, 2 band heading, 3 total, 4 net, 5 month heading
                // YNAB 4's rows are compact; headings and totals a little taller.
                let row_h = if style >= 2 { 27.0 } else { 22.0 };
                let (r, resp) = ui.allocate_exact_size(
                    Vec2::new(width, row_h),
                    if key.is_some() {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let spoken = std::iter::once(crate::access::words(name))
                    .chain(amounts.iter().map(|a| match style {
                        3 | 4 => f.money(*a),
                        _ => f.signed(*a),
                    }))
                    .collect::<Vec<_>>()
                    .join(", ");
                match &key {
                    Some(k) => crate::access::expander(&resp, &spoken, open.contains(k)),
                    None => crate::access::text(&resp, &spoken),
                }
                let p = ui.painter();
                let band = match style {
                    2 | 3 if name.contains("Income") => Some(theme::ink().income_band),
                    2 | 3 => Some(theme::ink().expense_band),
                    _ => None,
                };
                if let Some(b) = band {
                    p.rect_filled(r, CornerRadius::ZERO, b);
                }
                let font = match style {
                    2..=5 => theme::bold_font(if style == 1 { 15.0 } else { 17.0 }),
                    _ => FontId::proportional(15.5),
                };
                let mut x = r.min.x + 16.0;
                if let Some(k) = &key {
                    let is_open = open.contains(k);
                    let tri = if is_open {
                        Icon::TriangleDown
                    } else {
                        Icon::TriangleRight
                    };
                    theme::paint_icon(
                        p,
                        Rect::from_center_size(
                            egui::pos2(x + 4.0, r.center().y),
                            Vec2::splat(10.0),
                        ),
                        tri,
                        theme::ink().text,
                    );
                    x += 16.0;
                    if resp.clicked() {
                        if is_open {
                            open.remove(k);
                        } else {
                            open.insert(k.clone());
                        }
                    }
                } else if style == 1 {
                    x += 32.0;
                }
                p.text(
                    egui::pos2(x, r.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    font.clone(),
                    theme::ink().text,
                );
                for (i, a) in amounts.iter().enumerate() {
                    let right = r.min.x + name_w + col_w * (i as f32 + 1.0) - 12.0;
                    let text = match style {
                        3 | 4 => f.money(*a),
                        _ => f.signed(*a),
                    };
                    p.text(
                        egui::pos2(right, r.center().y),
                        Align2::RIGHT_CENTER,
                        text,
                        font.clone(),
                        theme::ink().text,
                    );
                }
                if style == 4 {
                    p.line_segment(
                        [r.left_top(), r.right_top()],
                        Stroke::new(2.5, theme::ink().text),
                    );
                    p.line_segment(
                        [r.left_bottom(), r.right_bottom()],
                        Stroke::new(2.5, theme::ink().text),
                    );
                }
            };
            // Month headings, with "open all" and "close all" at the left.
            let (r, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::hover());
            let mut x = r.min.x + 14.0;
            for (label, opening) in [("Open all", true), ("Close all", false)] {
                let g = ui.painter().layout_no_wrap(
                    tr(label).into(),
                    FontId::proportional(13.0),
                    theme::accents(ui.ctx()).action,
                );
                let hit = Rect::from_min_size(
                    egui::pos2(x, r.center().y - 9.0),
                    Vec2::new(g.size().x, 18.0),
                );
                let resp = ui.interact(hit, ui.scope_id().with(("ie-open", label)), Sense::click());
                crate::access::button(&resp, tr(label));
                let colour = if resp.hovered() {
                    theme::ink().text
                } else {
                    theme::accents(ui.ctx()).action
                };
                ui.painter().galley(
                    egui::pos2(hit.min.x, r.center().y - g.size().y / 2.0),
                    g.clone(),
                    colour,
                );
                if resp.clicked() {
                    if opening {
                        open.insert("income".into());
                        for e in &ie.expenses {
                            open.insert(format!("e/{}", e.name));
                        }
                    } else {
                        open.clear();
                    }
                }
                x = hit.max.x + 14.0;
            }
            let p = ui.painter();
            for (i, m) in ie.months.iter().enumerate() {
                let cx = r.min.x + name_w + col_w * (i as f32 + 0.5);
                p.text(
                    egui::pos2(cx, r.center().y),
                    Align2::CENTER_CENTER,
                    month_short(*m),
                    theme::bold_font(17.0),
                    theme::ink().text,
                );
            }
            p.line_segment(
                [r.left_bottom(), r.right_bottom()],
                Stroke::new(1.5, theme::ink().text),
            );

            row(ui, tr("Income"), &[], 2, None, open);
            row(
                ui,
                tr(&ie.income.name),
                &ie.income.amounts,
                0,
                Some("income".into()),
                open,
            );
            if open.contains("income") {
                for c in &ie.income.children {
                    row(ui, &ui_text(&c.name), &c.amounts, 1, None, open);
                }
            }
            row(ui, tr("Total Income"), &ie.total_income, 3, None, open);
            ui.add_space(14.0);
            row(ui, tr("Expenses"), &[], 2, None, open);
            for e in &ie.expenses {
                let key = format!("e/{}", e.name);
                row(
                    ui,
                    &ui_text(category_name(
                        e.category_id.as_deref().unwrap_or_default(),
                        &e.name,
                    )),
                    &e.amounts,
                    0,
                    Some(key.clone()),
                    open,
                );
                if open.contains(&key) {
                    for c in &e.children {
                        row(
                            ui,
                            &ui_text(category_name(
                                c.category_id.as_deref().unwrap_or_default(),
                                &c.name,
                            )),
                            &c.amounts,
                            1,
                            None,
                            open,
                        );
                    }
                }
            }
            row(ui, tr("Total Expenses"), &ie.total_expenses, 3, None, open);
            ui.add_space(14.0);
            row(ui, tr("Net Income"), &ie.net, 4, None, open);
        });
}

/// Saves the report shown as CSV; returns a line for the user.
fn export(s: &Session, st: &ReportsState, filter: &ReportFilter) -> String {
    let kind = match st.tab {
        Tab::ByCategory => ReportKind::SpendingByCategory,
        Tab::ByPayee => ReportKind::SpendingByPayee,
        Tab::Trends => ReportKind::SpendingTrends,
        Tab::IncomeExpense => ReportKind::IncomeExpense,
        Tab::NetWorth => ReportKind::NetWorth,
    };
    let csv = report_csv(s, kind, filter, crate::locale::month_year_raw);
    let Some(path) = rfd::FileDialog::new()
        .set_title(crate::locale::plain("Export report"))
        .set_file_name(format!("{}.csv", st.tab.label()))
        .add_filter("CSV", &["csv"])
        .save_file()
    else {
        return String::new();
    };
    match std::fs::write(&path, csv) {
        Ok(()) => crate::locale::message("Saved to {0}.", &[&path.display().to_string()]),
        Err(e) => crate::locale::message("Could not save: {0}", &[&e.to_string()]),
    }
}
