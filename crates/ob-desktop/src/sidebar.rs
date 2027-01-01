//! The sidebar, laid out like YNAB 4's: Budget and All Accounts, then the Budget and Off-Budget
//! account groups (collapsible, with totals and counts of transactions to approve), then
//! "Add Account".

use crate::locale::{message, tr};
use eframe::egui::{self, Sense, Vec2};
use ob_app::{AccountRow, Formats, Sidebar};
use ob_format::NewAccount;
use ob_model::{AccountType, Date, Money};

use crate::theme;
use crate::{Action, View};

pub struct SidebarState {
    pub budget_collapsed: bool,
    pub off_budget_collapsed: bool,
    pub closed_collapsed: bool,
    pub add: Option<AddAccountForm>,
    dialogs: AccountDialogs,
}

impl Default for SidebarState {
    fn default() -> Self {
        Self {
            budget_collapsed: false,
            off_budget_collapsed: false,
            closed_collapsed: true,
            add: None,
            dialogs: AccountDialogs::default(),
        }
    }
}

impl SidebarState {
    pub(crate) fn begin_add_account(&mut self, today: Date, formats: &Formats) {
        self.add = Some(AddAccountForm {
            name: String::new(),
            account_type: None,
            on_budget: true,
            balance: "0.00".into(),
            confirm_zero: None,
            date: formats.date(today),
            error: None,
        });
    }
}

/// The account dialogs opened from an account's menu.
#[derive(Default)]
struct AccountDialogs {
    close: Option<AccountRow>,
    edit: Option<EditAccountForm>,
}

/// Edit Account: the name (the transfer payee follows it) and the note.
struct EditAccountForm {
    id: String,
    name: String,
    note: String,
    original: (String, String),
}

pub struct AddAccountForm {
    pub name: String,
    /// Not chosen until the user picks one, as in YNAB 4.
    pub account_type: Option<AccountType>,
    pub on_budget: bool,
    pub balance: String,
    confirm_zero: Option<NewAccount>,
    pub date: String,
    pub error: Option<String>,
}

const TYPES: [(AccountType, &str); 11] = [
    (AccountType::Checking, "Checking"),
    (AccountType::Savings, "Savings"),
    (AccountType::CreditCard, "Credit Card"),
    (AccountType::Cash, "Cash"),
    (AccountType::LineOfCredit, "Line of Credit"),
    (AccountType::Paypal, "PayPal"),
    (AccountType::MerchantAccount, "Merchant Account"),
    (AccountType::InvestmentAccount, "Investment Account"),
    (AccountType::Mortgage, "Mortgage"),
    (AccountType::OtherAsset, "Other Asset"),
    (AccountType::OtherLiability, "Other Liability"),
];

/// YNAB 4's selected sidebar row: navy, falling darker towards the bottom.
fn selected_band(ui: &egui::Ui, rect: egui::Rect, radius: u8) {
    let colour = theme::accents(ui.ctx()).sidebar_selection;
    theme::gloss(
        ui.painter(),
        rect,
        radius,
        colour.lerp_to_gamma(egui::Color32::WHITE, 0.04),
        theme::Shade::Fall,
    );
    // Black on near-black is easy to miss, so High Contrast outlines the row as well.
    if theme::mode() == theme::Mode::HighContrast {
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(2.0, egui::Color32::WHITE),
            egui::StrokeKind::Inside,
        );
    }
}

/// Where account names and group headings start, from the row's left edge (YNAB 4: 24 points
/// from the box's edge, which is 8 points further left).
const SIDE_INDENT: f32 = 16.0;

/// YNAB 4's count of transactions to approve: bold white on bright blue, edged in white, with a
/// thin shadow. Returns its right edge.
fn approval_badge(ui: &egui::Ui, row: egui::Rect, count: usize) -> f32 {
    let p = ui.painter();
    let galley = p.layout_no_wrap(
        count.to_string(),
        theme::bold_font(12.5),
        egui::Color32::WHITE,
    );
    let b = egui::Rect::from_min_size(
        egui::pos2(row.min.x - 2.0, row.center().y - 8.0),
        Vec2::new((galley.size().x + 7.0).max(14.0), 16.0),
    );
    p.rect_filled(
        b.translate(Vec2::new(0.0, 1.0)).expand(0.5),
        2,
        egui::Color32::from_black_alpha(60),
    );
    // YNAB 4's own blues, light to dark; the other schemes use one deep colour.
    let [top, bottom] = theme::accents(ui.ctx()).badge;
    let mut mesh = egui::Mesh::default();
    let inner = b.shrink(0.5);
    mesh.colored_vertex(inner.left_top(), top);
    mesh.colored_vertex(inner.right_top(), top);
    mesh.colored_vertex(inner.right_bottom(), bottom);
    mesh.colored_vertex(inner.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
    p.rect_stroke(
        b,
        1,
        egui::Stroke::new(1.0, egui::Color32::WHITE),
        egui::StrokeKind::Inside,
    );
    theme::shadowed(
        p,
        b.center() - galley.size() / 2.0,
        galley,
        egui::Color32::WHITE,
    );
    b.max.x
}

/// The grain inside a sidebar box (the frame's inner margin is 8 × 6).
fn box_grain(ui: &egui::Ui) {
    theme::grain(ui.painter(), ui.max_rect().expand2(Vec2::new(7.0, 5.0)), 5, 0.6);
}

/// A full-width clickable sidebar row, painted navy when selected.
fn side_row(ui: &mut egui::Ui, selected: bool, width: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let band = rect.expand2(Vec2::new(8.0, 1.0));
    if selected {
        selected_band(ui, band, 2);
    } else if resp.hovered() {
        ui.painter().rect_filled(
            band,
            2,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18),
        );
    }
    resp
}

pub fn sidebar_ui(
    ui: &mut egui::Ui,
    side: &Sidebar,
    f: &Formats,
    view: &mut View,
    st: &mut SidebarState,
    today: Date,
    actions: &mut Vec<Action>,
    regions: &mut crate::getting_started::Regions,
) {
    ui.style_mut().visuals.override_text_color = Some(theme::ink().side_text);
    ui.add_space(8.0);
    theme::side_panel(ui.ctx()).show(ui, |ui| {
        box_grain(ui);
        ui.set_width(ui.available_width());
        let w = ui.available_width();
        let items = [
            (View::Budget, theme::SideIcon::Budget, tr("Budget"), None),
            (View::Reports, theme::SideIcon::Reports, tr("Reports"), None),
            (
                View::Register(None),
                theme::SideIcon::Accounts,
                tr("All Accounts"),
                Some(f.money(side.total)),
            ),
        ];
        for (target, icon, name, amount) in items {
            let resp = side_row(ui, *view == target, w);
            let spoken = match &amount {
                Some(amount) => format!("{}: {amount}", crate::access::words(name)),
                None => crate::access::words(name),
            };
            crate::access::tab(&resp, &spoken, *view == target);
            theme::paint_side_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    resp.rect.left_center() + Vec2::new(14.0, 0.0),
                    Vec2::splat(24.0),
                ),
                icon,
            );
            paint_row(
                ui,
                resp.rect.with_min_x(resp.rect.min.x + 34.0),
                name,
                amount,
                theme::bold_font(17.0),
                theme::ink().side_text,
            );
            match target {
                View::Budget => {
                    regions.budget_nav = crate::getting_started::Regions::visible(resp.rect, ui)
                }
                View::Register(None) => {
                    regions.accounts_nav = crate::getting_started::Regions::visible(resp.rect, ui)
                }
                _ => {}
            }
            if resp.clicked() {
                *view = target;
            }
        }
    });
    ui.add_space(8.0);
    group(
        ui,
        tr("Budget Accounts"),
        Some(side.budget_total),
        &side.budget_accounts,
        &mut st.budget_collapsed,
        f,
        view,
        &mut st.dialogs,
        actions,
    );
    group(
        ui,
        tr("Off-Budget Accounts"),
        Some(side.off_budget_total),
        &side.off_budget_accounts,
        &mut st.off_budget_collapsed,
        f,
        view,
        &mut st.dialogs,
        actions,
    );
    group(
        ui,
        tr("Closed Accounts"),
        None,
        &side.closed_accounts,
        &mut st.closed_collapsed,
        f,
        view,
        &mut st.dialogs,
        actions,
    );
    ui.horizontal(|ui| {
        let add = add_account_button(ui);
        regions.add_account = crate::getting_started::Regions::visible(add.rect, ui);
        if add.clicked() {
            st.begin_add_account(today, f);
        }
    });
    if st.add.is_some() {
        add_account_window(ui.ctx(), f, st, today, actions);
    }
    if let Some(form) = &mut st.dialogs.edit {
        let mut done = false;
        let modal =
            crate::theme::modal(ui.ctx(), egui::Id::unique("edit_account")).show(ui.ctx(), |ui| {
                ui.set_width(FORM_LABEL + 10.0 + 280.0);
                theme::overlay_heading(ui, tr("Edit Account"));
                ui.style_mut().visuals.override_text_color = Some(theme::ink().text);
                egui::Grid::new("edit_account_grid")
                    .num_columns(2)
                    .min_col_width(FORM_LABEL)
                    .spacing([10.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(tr("Name"));
                        crate::mirror::text_edit(
                            ui,
                            egui::TextEdit::singleline(&mut form.name).desired_width(280.0),
                        );
                        ui.end_row();
                        ui.label(tr("Note"));
                        crate::mirror::text_edit(
                            ui,
                            egui::TextEdit::multiline(&mut form.note)
                                .desired_width(280.0)
                                .desired_rows(3),
                        );
                        ui.end_row();
                    });
                theme::dialog_footer(ui, |ui| {
                    let name = form.name.trim();
                    let changed = (name, form.note.trim())
                        != (form.original.0.as_str(), form.original.1.trim());
                    if ui
                        .add_enabled(
                            !name.is_empty() && changed,
                            theme::primary_button(ui, tr("Save")),
                        )
                        .clicked()
                    {
                        actions.push(Action::EditAccount(
                            form.id.clone(),
                            ob_format::AccountChange {
                                name: (name != form.original.0).then(|| name.to_owned()),
                                note: (form.note.trim() != form.original.1.trim()).then(|| {
                                    Some(form.note.trim().to_owned()).filter(|n| !n.is_empty())
                                }),
                            },
                        ));
                        done = true;
                    }
                    if ui.add(theme::secondary_button(tr("Cancel"))).clicked() {
                        done = true;
                    }
                });
            });
        if done || modal.should_close() {
            st.dialogs.edit = None;
        }
    }
    if let Some(account) = &st.dialogs.close {
        let mut cancel = false;
        let mut confirm = false;
        let modal =
            crate::theme::modal(ui.ctx(), egui::Id::unique("close_account")).show(ui.ctx(), |ui| {
                ui.set_width(360.0);
                theme::overlay_heading(ui, message("Close {0}?", &[account.name.as_str()]));
                ui.label(tr(
                "The account will move to Closed Accounts. Its transactions remain in the budget.",
            ));
                if !account.working.is_zero() {
                    ui.label(format!(
                        "{}: {}",
                        tr("Working Balance"),
                        f.money(account.working)
                    ));
                }
                theme::dialog_footer(ui, |ui| {
                    confirm = ui.add(theme::danger_button(tr("Close account"))).clicked();
                    cancel = ui.add(theme::secondary_button(tr("Cancel"))).clicked();
                });
            });
        if confirm {
            actions.push(Action::SetAccountClosed(account.id.clone(), true));
        }
        if confirm || cancel || modal.should_close() {
            st.dialogs.close = None;
        }
    }
}

/// Draws a sidebar row's text: the name on the left, an amount on the right.
/// YNAB 4's "Add Account": a white round plus and the words on a pale pill.
fn add_account_button(ui: &mut egui::Ui) -> egui::Response {
    let label = tr("Add Account");
    let palette = theme::accents(ui.ctx());
    let font = egui::FontId::proportional(14.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, palette.page_text);
    let size = Vec2::new(galley.size().x + 38.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    p.rect_filled(
        rect,
        12.0,
        if resp.hovered() { palette.pill_hover } else { palette.pill },
    );
    let c = egui::pos2(rect.min.x + 13.0, rect.center().y);
    p.circle_filled(c, 8.0, palette.disc);
    p.line_segment([c - Vec2::new(4.0, 0.0), c + Vec2::new(4.0, 0.0)], egui::Stroke::new(2.2, palette.plus));
    p.line_segment([c - Vec2::new(0.0, 4.0), c + Vec2::new(0.0, 4.0)], egui::Stroke::new(2.2, palette.plus));
    let at = egui::pos2(rect.min.x + 27.0, rect.center().y - galley.size().y / 2.0);
    // YNAB 4's shadow is for white text; under dark text it would only blur it.
    if palette.page_text == theme::ink().text && !theme::ink().dark {
        p.galley(at, galley, palette.page_text);
    } else {
        theme::shadowed(p, at, galley, palette.page_text);
    }
    crate::access::button(&resp, label);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn paint_row(
    ui: &egui::Ui,
    rect: egui::Rect,
    name: &str,
    amount: Option<String>,
    font: egui::FontId,
    amount_color: egui::Color32,
) {
    paint_row_styled(ui, rect, name, amount, font, amount_color, false);
}

fn paint_row_styled(
    ui: &egui::Ui,
    rect: egui::Rect,
    name: &str,
    amount: Option<String>,
    font: egui::FontId,
    amount_color: egui::Color32,
    italics: bool,
) {
    let p = ui.painter();
    let format = |font: egui::FontId, color: egui::Color32| egui::TextFormat {
        italics,
        ..egui::TextFormat::simple(font, color)
    };
    // Laid out left to right; `mirror` shows it from the right in RTL languages.
    let name_left = rect.min.x + 2.0;
    let mut name_right = rect.max.x - 2.0;
    if let Some(amount) = amount {
        let mut job = egui::text::LayoutJob::default();
        job.append(&amount, 0.0, format(theme::bold_font(14.0), amount_color));
        let galley = p.layout_job(job);
        let pos = egui::pos2(
            name_right - galley.size().x,
            rect.center().y - galley.size().y / 2.0,
        );
        theme::shadowed(p, pos, galley, amount_color);
        name_right = pos.x - 8.0;
    }
    let width = name_right - name_left;
    if width > 0.0 {
        let galley = theme::cut_short(name.to_owned(), width, |text| {
            let mut job = egui::text::LayoutJob::default();
            job.append(&text, 0.0, format(font.clone(), theme::ink().side_text));
            job.wrap.max_width = width;
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            p.layout_job(job)
        });
        theme::shadowed(
            p,
            egui::pos2(name_left, rect.center().y - galley.size().y / 2.0),
            galley,
            theme::ink().side_text,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn group(
    ui: &mut egui::Ui,
    title: &str,
    total: Option<Money>,
    rows: &[AccountRow],
    collapsed: &mut bool,
    f: &Formats,
    view: &mut View,
    dialogs: &mut AccountDialogs,
    actions: &mut Vec<Action>,
) {
    if rows.is_empty() {
        return;
    }
    theme::side_panel(ui.ctx()).show(ui, |ui| {
        box_grain(ui);
        // YNAB 4's account rows sit 25 points apart, with no gap between them.
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_width(ui.available_width());
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
        let spoken = match total {
            Some(amount) => format!("{}: {}", crate::access::words(title), f.money(amount)),
            None => crate::access::words(title),
        };
        crate::access::expander(&resp, &spoken, !*collapsed);
        let p = ui.painter();
        let tri = if *collapsed {
            theme::Icon::TriangleRight
        } else {
            theme::Icon::TriangleDown
        };
        theme::paint_icon(
            p,
            egui::Rect::from_center_size(
                egui::pos2(rect.min.x + 4.0, rect.center().y),
                Vec2::splat(11.0),
            ),
            tri,
            theme::ink().side_text,
        );
        // YNAB 4 sets the group headings, and their totals, in bold italics.
        paint_row_styled(
            ui,
            rect.with_min_x(rect.min.x + SIDE_INDENT - 2.0),
            title,
            total.map(|amount| f.money(amount)),
            theme::bold_font(15.0),
            if total.is_some_and(Money::is_negative) {
                theme::ink().side_negative
            } else {
                theme::ink().side_text
            },
            true,
        );
        let resp = resp.on_hover_text(title);
        if resp.clicked() {
            *collapsed = !*collapsed;
        }
        if *collapsed {
            return;
        }
        for a in rows {
            let selected = *view == View::Register(Some(a.id.clone()));
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 25.0), Sense::click());
            let mut spoken = format!("{}: {}", a.name, f.signed(a.working));
            if a.unapproved > 0 {
                spoken.push_str(&format!(
                    ", {} {}",
                    a.unapproved,
                    crate::access::words(tr("Needs approval"))
                ));
            }
            crate::access::tab(&resp, &spoken, selected);
            let p = ui.painter();
            if selected {
                selected_band(ui, rect.expand2(Vec2::new(8.0, 0.0)), 0);
            } else if resp.hovered() {
                p.rect_filled(
                    rect.expand2(Vec2::new(8.0, 0.0)),
                    0,
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                );
            }
            // Names line up with the group's heading; the badge hangs in the gutter before them.
            let mut x = rect.min.x + SIDE_INDENT;
            if a.unapproved > 0 {
                x = x.max(approval_badge(ui, rect, a.unapproved) + 5.0);
            }
            paint_row(
                ui,
                rect.with_min_x(x - 2.0),
                &crate::locale::ui_text(&a.name),
                Some(f.signed(a.working)),
                theme::bold_font(14.5),
                if a.working.is_negative() {
                    theme::ink().side_negative
                } else {
                    theme::ink().side_text
                },
            );
            if resp.clicked() {
                *view = View::Register(Some(a.id.clone()));
            }
            resp.on_hover_text(&a.name).context_menu(|ui| {
                if ui.button(tr("Edit Account…")).clicked() {
                    let note = a.note.clone().unwrap_or_default();
                    dialogs.edit = Some(EditAccountForm {
                        id: a.id.clone(),
                        name: a.name.clone(),
                        note: note.clone(),
                        original: (a.name.clone(), note),
                    });
                    ui.close();
                }
                if a.closed {
                    if ui.button(tr("Reopen Account")).clicked() {
                        actions.push(Action::SetAccountClosed(a.id.clone(), false));
                        ui.close();
                    }
                } else if ui.button(tr("Close Account…")).clicked() {
                    dialogs.close = Some(a.clone());
                    ui.close();
                }
                // Move within this section, as dragging in YNAB 4's sidebar does.
                let at = rows
                    .iter()
                    .position(|row| row.id == a.id)
                    .filter(|_| !a.closed);
                for (label, neighbor) in [
                    ("Move Up", at.and_then(|i| i.checked_sub(1))),
                    ("Move Down", at.map(|i| i + 1)),
                ] {
                    let neighbor = neighbor.and_then(|i| rows.get(i));
                    if ui
                        .add_enabled(neighbor.is_some(), egui::Button::new(tr(label)))
                        .clicked()
                    {
                        if let Some(neighbor) = neighbor {
                            actions.push(Action::SwapAccounts(a.id.clone(), neighbor.id.clone()));
                        }
                        ui.close();
                    }
                }
            });
        }
    });
    ui.add_space(8.0);
}

/// Label and field widths of the account forms, so fields end where the buttons do.
const FORM_LABEL: f32 = 120.0;
const FORM_FIELD: f32 = 230.0;

fn add_account_window(
    ctx: &egui::Context,
    f: &Formats,
    st: &mut SidebarState,
    today: Date,
    actions: &mut Vec<Action>,
) {
    let Some(form) = st.add.as_mut() else { return };
    let confirming = form.confirm_zero.is_some();
    let mut done = false;
    let account_modal =
        crate::theme::modal(ctx, egui::Id::unique("add-account-form")).show(ctx, |ui| {
            if confirming {
                ui.disable();
            }
            ui.set_width(392.0);
            theme::overlay_heading(ui, tr("Create a New Account"));
            ui.style_mut().visuals.override_text_color = Some(theme::ink().text);
            // YNAB 4's "Create a New Account": the name across the top, the balance and its date
            // side by side, then the type, each part ruled off from the next.
            let label = |ui: &mut egui::Ui, text: &str| {
                ui.label(theme::bold(text).size(14.0).color(theme::ink().text_weak));
            };
            label(ui, tr("Name:"));
            crate::mirror::text_edit(
                ui,
                egui::TextEdit::singleline(&mut form.name)
                    .font(theme::bold_font(16.0))
                    .margin(egui::Margin::symmetric(6, 5))
                    .desired_width(f32::INFINITY),
            );
            theme::overlay_rule(ui);
            let half = (ui.available_width() - 12.0) / 2.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.vertical(|ui| {
                    ui.set_width(half);
                    label(ui, tr("Current Balance:"));
                    crate::mirror::text_edit(
                        ui,
                        egui::TextEdit::singleline(&mut form.balance).desired_width(half),
                    );
                    ui.label(
                        theme::italic(tr("You can always change this later"))
                            .size(13.0)
                            .color(theme::ink().text_weak),
                    );
                });
                ui.vertical(|ui| {
                    ui.set_width(half);
                    label(ui, tr("Date of Current Balance:"));
                    crate::register::dialog_date_field(ui, &mut form.date, f, today, half);
                });
            });
            theme::overlay_rule(ui);
            label(ui, tr("Type:"));
            let type_label = TYPES
                .iter()
                .find(|(t, _)| Some(t) == form.account_type.as_ref())
                .map_or("Select an Account Type…", |(_, l)| *l);
            egui::ComboBox::from_id_salt("account-type")
                .selected_text(theme::bold(tr(type_label)))
                .width(FORM_FIELD - 40.0)
                .show_ui(ui, |ui| {
                    for (t, l) in &TYPES {
                        ui.selectable_value(&mut form.account_type, Some(t.clone()), tr(l));
                    }
                });
            ui.add_space(6.0);
            for (on_budget, name, meaning) in [
                (true, "Budget Account", "This account should affect my budget"),
                (false, "Off-Budget", "This account should not affect my budget"),
            ] {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let radio = ui.radio_value(&mut form.on_budget, on_budget, "");
                    crate::access::name(&radio, tr(name));
                    // One wrapping label, so a long translation hangs beside its button.
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let part = |ui: &mut egui::Ui, text: egui::RichText| {
                            ui.add(egui::Label::new(text.size(14.0)).wrap().sense(Sense::click()))
                                .clicked()
                        };
                        let clicked = if crate::mirror::active() {
                            part(ui, theme::bold(tr(name))) | part(ui, egui::RichText::new(tr(meaning)))
                        } else {
                            let mut job = egui::text::LayoutJob::default();
                            let colour = theme::ink().text;
                            job.append(
                                tr(name),
                                0.0,
                                egui::TextFormat::simple(theme::bold_font(14.0), colour),
                            );
                            job.append(
                                &format!(" - {}", tr(meaning)),
                                0.0,
                                egui::TextFormat::simple(egui::FontId::proportional(14.0), colour),
                            );
                            job.wrap.max_width = ui.available_width();
                            ui.add(egui::Label::new(job).wrap().sense(Sense::click()))
                                .clicked()
                        };
                        if clicked {
                            form.on_budget = on_budget;
                        }
                    });
                });
            }
            if let Some(e) = &form.error {
                ui.add_space(4.0);
                ui.colored_label(theme::ink().negative, e);
            }
            theme::dialog_footer(ui, |ui| {
                let create = ui.add_enabled(
                    form.account_type.is_some(),
                    theme::primary_button(ui, tr("Create Account")),
                );
                if let Some(account_type) = form.account_type.clone().filter(|_| create.clicked()) {
                    let balance: Option<Money> = form.balance.trim().replace(',', "").parse().ok();
                    let date = f.parse_date(&form.date, today);
                    let name = form.name.trim().to_owned();
                    match (name.is_empty(), balance, date) {
                        (true, _, _) => form.error = Some(tr("Give the account a name.").into()),
                        (_, None, _) => form.error = Some(tr("Enter a valid amount.").into()),
                        (_, _, None) => form.error = Some(tr("Enter a valid date.").into()),
                        (false, Some(balance), Some(date)) => {
                            let account = NewAccount {
                                name,
                                account_type,
                                on_budget: form.on_budget,
                                balance,
                                date,
                            };
                            form.error = None;
                            if balance.is_zero() && account.account_type == AccountType::Checking {
                                form.confirm_zero = Some(account);
                                ctx.request_repaint();
                            } else {
                                actions.push(Action::AddAccount(account));
                                done = true;
                            }
                        }
                    }
                }
                if ui.add(theme::secondary_button(tr("Cancel"))).clicked() {
                    done = true;
                }
            });
        });
    if confirming {
        let confirmation =
            crate::theme::modal(ctx, egui::Id::unique("confirm-zero-balance")).show(ctx, |ui| {
                ui.set_width(340.0);
                theme::overlay_heading(
                    ui,
                    message("Is {0} your starting balance?", &[&f.money(Money::ZERO)]),
                );
                ui.label(tr(
                    "You can keep this balance or go back and enter another amount.",
                ));
                theme::dialog_footer(ui, |ui| {
                    if ui
                        .add(theme::primary_button(ui, tr("Keep zero balance")))
                        .clicked()
                    {
                        return Some(true);
                    }
                    ui.add(theme::secondary_button(tr("Edit balance")))
                        .clicked()
                        .then_some(false)
                })
            });
        if confirmation.inner == Some(true) {
            if let Some(account) = form.confirm_zero.take() {
                actions.push(Action::AddAccount(account));
                done = true;
            }
        } else if confirmation.inner == Some(false) || confirmation.should_close() {
            form.confirm_zero = None;
        }
    } else if form.confirm_zero.is_none() && account_modal.should_close() {
        done = true;
    }
    if done {
        st.add = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_checking_balance_can_be_edited_or_confirmed() {
        let ctx = egui::Context::default();
        let formats = Formats::default();
        let today = crate::today();
        let mut state = SidebarState::default();
        state.begin_add_account(today, &formats);
        let form = state.add.as_mut().unwrap();
        assert!(form.account_type.is_none(), "the type is left for the user to choose");
        form.name = "Checking".into();
        form.account_type = Some(AccountType::Checking);
        let mut actions = Vec::new();

        let click = |state: &mut SidebarState, actions: &mut Vec<Action>, label| {
            let mut frame = |events| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(900.0, 560.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |_| add_account_window(&ctx, &formats, state, today, actions),
                );
                output.textures_delta.clear();
                output
            };
            for _ in 0..4 {
                frame(vec![]);
            }
            let pos = frame(vec![])
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect(label);
            frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
        };

        click(&mut state, &mut actions, "Create Account");
        assert!(actions.is_empty());
        click(&mut state, &mut actions, "Edit balance");
        let form = state.add.as_ref().unwrap();
        assert_eq!(form.name, "Checking");
        assert!(form.confirm_zero.is_none());
        assert!(actions.is_empty());

        click(&mut state, &mut actions, "Create Account");
        click(&mut state, &mut actions, "Keep zero balance");
        assert!(state.add.is_none());
        assert!(matches!(
            actions.as_slice(),
            [Action::AddAccount(account)] if account.balance.is_zero() && account.on_budget
        ));
    }
}
