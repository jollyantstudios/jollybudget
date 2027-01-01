//! Payee Settings (YNAB 4: Go → Payee Settings, ⌘Y). On the left, every payee with a tick
//! box; on the right, the payee picked: its name (click to rename), whether it is listed and
//! offered while typing, the category it gets automatically, and the rules that rename
//! imported payees to it. Ticking several payees combines them. Along the bottom, which
//! details autocomplete fills in for every payee.
use crate::locale::{message, tr};
use crate::theme;
use crate::Action;
use eframe::egui::{self, Color32, RichText, Vec2};
use ob_app::{CategoryChoice, PayeeSetting, Session};
use ob_format::{PayeeRule, RULE_OPERATORS};
use std::collections::BTreeSet;

/// What the register fills in when a known payee is entered ("Autocomplete (all payees)").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Autocomplete {
    pub category: bool,
    pub memo: bool,
    pub amount: bool,
}

impl Default for Autocomplete {
    /// As YNAB 4 showed it: the category only.
    fn default() -> Self {
        Autocomplete {
            category: true,
            memo: false,
            amount: false,
        }
    }
}

impl Autocomplete {
    pub fn saved(self) -> String {
        [
            (self.category, "category"),
            (self.memo, "memo"),
            (self.amount, "amount"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join(",")
    }

    pub fn from_saved(value: &str) -> Self {
        let has = |name: &str| value.split(',').any(|part| part.trim() == name);
        Autocomplete {
            category: has("category"),
            memo: has("memo"),
            amount: has("amount"),
        }
    }
}

/// The rule operators as YNAB 4's menu names them.
fn operator_label(operator: &str) -> &'static str {
    match operator {
        "Is" => tr("Is"),
        "StartsWith" => tr("Starts with"),
        "EndsWith" => tr("Ends with"),
        _ => tr("Contains"),
    }
}

/// A rename rule as it is being edited.
#[derive(Clone, PartialEq)]
struct RuleDraft {
    id: Option<String>,
    operator: &'static str,
    text: String,
}

#[derive(Default)]
pub struct PayeeSettings {
    search: String,
    /// The payee shown on the right.
    current: Option<String>,
    /// Ticked payees; two or more are combined.
    ticked: BTreeSet<String>,
    /// The current payee's rules being edited, and the saved rules they were made from.
    rules: Vec<RuleDraft>,
    rules_from: Option<(String, Vec<PayeeRule>)>,
    /// A rule was changed and not saved yet.
    dirty: bool,
    /// The new name, while renaming.
    renaming: Option<String>,
    /// The name for the combined payee.
    combined_name: String,
    /// "Rename Existing Payees" was clicked: the payees it would combine, to confirm.
    confirm_existing: Option<Vec<String>>,
    /// Scroll the list to the current payee once.
    scroll_to_current: bool,
    /// Put the cursor in the rule just added.
    focus_new_rule: bool,
}

impl PayeeSettings {
    /// Opened on one payee, as the register's "Payee settings…" does.
    pub fn for_payee(id: String) -> Self {
        PayeeSettings {
            ticked: BTreeSet::from([id.clone()]),
            current: Some(id),
            scroll_to_current: true,
            ..Default::default()
        }
    }

    fn rules_to_save(&self) -> Vec<PayeeRule> {
        self.rules
            .iter()
            .map(|r| PayeeRule {
                id: r.id.clone(),
                operator: r.operator.to_owned(),
                operand: r.text.trim().to_owned(),
            })
            .collect()
    }

    /// Saves rules typed for the current payee before something else is shown.
    fn flush(&mut self, actions: &mut Vec<Action>) {
        if self.dirty {
            if let Some((id, _)) = &self.rules_from {
                actions.push(Action::SetPayeeRules(id.clone(), self.rules_to_save()));
            }
            self.dirty = false;
        }
    }

    fn show(&mut self, id: &str, actions: &mut Vec<Action>) {
        self.flush(actions);
        self.current = Some(id.to_owned());
        self.ticked = BTreeSet::from([id.to_owned()]);
        self.renaming = None;
        self.confirm_existing = None;
    }
}

/// Shows the window while `state` is set; clears it when closed.
pub fn payee_settings_window(
    ctx: &egui::Context,
    s: &Session,
    choices: &[CategoryChoice],
    autocomplete: &mut Autocomplete,
    state: &mut Option<PayeeSettings>,
    actions: &mut Vec<Action>,
) {
    let Some(st) = state.as_mut() else { return };
    let payees = s.payee_settings();
    if st
        .current
        .as_ref()
        .is_some_and(|id| !payees.iter().any(|p| &p.id == id))
    {
        // Combined away or deleted.
        st.current = None;
        st.ticked.clear();
        st.rules_from = None;
    }
    let mut open = true;
    let screen = ctx.content_rect();
    let size = Vec2::new(
        (screen.width() - 80.0).clamp(560.0, 820.0),
        (screen.height() - 80.0).clamp(380.0, 560.0),
    );
    theme::dim_behind(ctx);
    let shown = egui::Window::new(tr("Payee Settings"))
        .frame(theme::overlay_frame(ctx))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_size(size)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            theme::overlay_heading(ui, tr("Payee Settings"));
            let body = size.y - 118.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let list_width = (size.x * 0.38).clamp(220.0, 300.0);
                let down = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(Vec2::new(list_width, body), down, |ui| {
                    ui.set_min_size(Vec2::new(list_width, body));
                    ui.set_max_width(list_width);
                    list(ui, &payees, st, body, actions);
                });
                let (line, _) =
                    ui.allocate_exact_size(Vec2::new(1.0, body), egui::Sense::hover());
                ui.painter()
                    .rect_filled(line, 0.0, theme::ink().frame_edge);
                ui.add_space(20.0);
                ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), body), down, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    ui.set_min_height(body);
                    egui::ScrollArea::vertical()
                        .id_salt("payee-details")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width() - 12.0);
                            details(ui, s, &payees, choices, st, actions);
                        });
                });
            });
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::bold(tr("Autocomplete (all payees):")));
                ui.add_space(4.0);
                ui.checkbox(&mut autocomplete.category, tr("Category"));
                ui.checkbox(&mut autocomplete.memo, tr("Memo"));
                ui.checkbox(&mut autocomplete.amount, tr("Amount"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(theme::primary_button(ui, tr("Close")))
                        .clicked()
                    {
                        open = false;
                    }
                });
            });
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) && st.renaming.is_none() {
                open = false;
            }
        });
    theme::raise(ctx, &shown);
    if !open {
        st.flush(actions);
        *state = None;
    }
}

fn list(
    ui: &mut egui::Ui,
    payees: &[PayeeSetting],
    st: &mut PayeeSettings,
    height: f32,
    actions: &mut Vec<Action>,
) {
    ui.spacing_mut().item_spacing = Vec2::new(6.0, 0.0);
    let search = crate::mirror::text_edit(
        ui,
        egui::TextEdit::singleline(&mut st.search)
            .hint_text(tr("Search"))
            .desired_width(ui.available_width() - 12.0),
    );
    crate::access::name(&search, tr("Search"));
    ui.add_space(6.0);
    let query = st.search.to_lowercase();
    if search.changed() {
        // Nothing stays ticked out of sight.
        let visible = |id: &String| {
            payees
                .iter()
                .any(|p| &p.id == id && p.name.to_lowercase().contains(&query))
        };
        if st.ticked.iter().any(|id| !visible(id)) {
            st.flush(actions);
            st.ticked.retain(visible);
            if !st.current.as_ref().is_some_and(visible) {
                st.current = st.ticked.iter().next().cloned();
                st.renaming = None;
                st.confirm_existing = None;
            }
        }
    }
    let selection = theme::accents(ui.ctx()).row_selection;
    let row_h = 28.0;
    egui::ScrollArea::vertical()
        .id_salt("payee-list")
        .auto_shrink([false, false])
        .max_height(height - 40.0)
        .show(ui, |ui| {
            let width = ui.available_width();
            for (i, p) in payees
                .iter()
                .filter(|p| query.is_empty() || p.name.to_lowercase().contains(&query))
                .enumerate()
            {
                let current = st.current.as_deref() == Some(p.id.as_str());
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(width, row_h), egui::Sense::click());
                let fill = if current {
                    selection
                } else if resp.hovered() {
                    theme::ink().control_hover
                } else if i % 2 == 0 {
                    theme::ink().surface
                } else {
                    theme::ink().row_a
                };
                ui.painter().rect_filled(rect, 0.0, fill);
                let mut ticked = st.ticked.contains(&p.id);
                let tick_rect =
                    egui::Rect::from_min_size(rect.min + Vec2::new(8.0, 4.0), Vec2::new(22.0, 20.0));
                let tick = ui.put(tick_rect, egui::Checkbox::without_text(&mut ticked));
                crate::access::name(&tick, &p.name);
                let text = if current {
                    theme::bold(&p.name).color(theme::ink().text)
                } else {
                    RichText::new(&p.name).color(theme::ink().text)
                };
                let galley = egui::WidgetText::from(text).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    width - 48.0,
                    egui::TextStyle::Body,
                );
                ui.painter().galley(
                    egui::pos2(rect.min.x + 38.0, rect.center().y - galley.size().y / 2.0),
                    galley,
                    theme::ink().text,
                );
                if current && st.scroll_to_current {
                    resp.scroll_to_me(Some(egui::Align::Center));
                    st.scroll_to_current = false;
                }
                if tick.changed() {
                    st.flush(actions);
                    st.renaming = None;
                    st.confirm_existing = None;
                    if ticked {
                        st.ticked.insert(p.id.clone());
                    } else {
                        st.ticked.remove(&p.id);
                    }
                    st.current = match st.ticked.len() {
                        0 => None,
                        1 => st.ticked.iter().next().cloned(),
                        _ if ticked => Some(p.id.clone()),
                        _ => st.current.clone().filter(|c| st.ticked.contains(c)).or_else(|| st.ticked.iter().next().cloned()),
                    };
                    if let Some(c) = payees.iter().find(|q| Some(&q.id) == st.current.as_ref()) {
                        st.combined_name = c.name.clone();
                    }
                } else if resp.clicked() {
                    st.show(&p.id, actions);
                }
            }
        });
}

fn details(
    ui: &mut egui::Ui,
    s: &Session,
    payees: &[PayeeSetting],
    choices: &[CategoryChoice],
    st: &mut PayeeSettings,
    actions: &mut Vec<Action>,
) {
    if st.ticked.len() > 1 {
        combine(ui, payees, st, actions);
        return;
    }
    let Some(p) = st
        .current
        .as_deref()
        .and_then(|id| payees.iter().find(|p| p.id == id))
    else {
        ui.add_space(30.0);
        ui.weak(tr("Choose a payee to rename it or combine others into it."));
        return;
    };

    // The name: click it to rename (transfer payees are named after their accounts).
    ui.add_space(14.0);
    if let Some(name) = &mut st.renaming {
        let edit = crate::mirror::text_edit(
            ui,
            egui::TextEdit::singleline(name)
                .font(egui::FontId::proportional(22.0))
                .desired_width(f32::INFINITY),
        );
        edit.request_focus();
        crate::access::name(&edit, tr("Name"));
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if escape {
            st.renaming = None;
        } else if enter || edit.lost_focus() {
            let name = name.trim().to_owned();
            if !name.is_empty() && name != p.name {
                actions.push(Action::RenamePayee(p.id.clone(), name));
            }
            st.renaming = None;
        }
    } else {
        let heading = ui.add(
            egui::Label::new(RichText::new(&p.name).size(24.0).color(theme::ink().title))
                .sense(if p.transfer {
                    egui::Sense::hover()
                } else {
                    egui::Sense::click()
                }),
        );
        if !p.transfer {
            let heading = heading
                .on_hover_text(tr("Click to rename"))
                .on_hover_cursor(egui::CursorIcon::Text);
            crate::access::button(&heading, tr("Rename"));
            if heading.clicked() {
                st.flush(actions);
                st.renaming = Some(p.name.clone());
            }
        }
    }
    ui.add_space(4.0);
    ui.separator();

    // Listed and offered while typing.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut on = p.enabled;
        let check = ui.add_enabled(
            !p.transfer,
            egui::Checkbox::new(&mut on, tr("List and Autocomplete this payee")),
        );
        if check.changed() {
            actions.push(Action::SetPayeeEnabled(p.id.clone(), on));
        }
        let count = if p.transactions == 1 {
            tr("1 transaction").to_owned()
        } else {
            message("{0} transactions", &[&p.transactions.to_string()])
        };
        // "(used in N transactions)", with the count as a link to them.
        let used = message("(used in {0})", &["\u{1}"]);
        let (before, after) = used.split_once('\u{1}').unwrap_or((&used, ""));
        ui.label(before.trim_end());
        if p.transactions > 0 {
            if ui.link(count).clicked() {
                st.flush(actions);
                actions.push(Action::ShowPayeeTransactions(p.name.clone()));
            }
        } else {
            ui.label(count);
        }
        ui.label(after.trim_start());
        help(
            ui,
            tr("When this is off, the payee isn't suggested while you type. Its transactions stay as they are."),
        );
    });
    ui.separator();
    ui.add_space(6.0);

    // The category it gets.
    ui.label(tr("Automatically categorize this payee as:"));
    let label = p
        .category_id
        .as_deref()
        .and_then(|id| choices.iter().find(|c| c.id == id))
        .map_or_else(String::new, |c| {
            crate::register::category_choice(s, &c.id, &c.label)
        });
    let mut chosen = p.category_id.clone();
    ui.add_enabled_ui(!p.transfer, |ui| {
        egui::ComboBox::from_id_salt(("payee-category", &p.id))
            .selected_text(label)
            .width(ui.available_width())
            .height(320.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, None, tr("(none)"));
                for c in choices {
                    ui.selectable_value(
                        &mut chosen,
                        Some(c.id.clone()),
                        crate::register::category_choice(s, &c.id, &c.label),
                    );
                }
            })
            .response
            .on_disabled_hover_text(tr("Transfers don't get a category automatically."));
    });
    if chosen != p.category_id {
        actions.push(Action::SetPayeeCategory(p.id.clone(), chosen));
    }
    ui.add_space(12.0);

    // Rename rules for imported transactions.
    let mut job = egui::text::LayoutJob::default();
    let body = egui::TextStyle::Body.resolve(ui.style());
    let plain = egui::TextFormat::simple(body.clone(), theme::ink().text);
    let bold = egui::TextFormat::simple(theme::bold_font(body.size), theme::ink().text);
    let sentence = message("Rename imported transactions to {0} if payee:", &["\u{1}"]);
    let (before, after) = sentence.split_once('\u{1}').unwrap_or((&sentence, ""));
    job.append(before, 0.0, plain.clone());
    job.append(&p.name, 0.0, bold);
    job.append(after, 0.0, plain);
    job.wrap.max_width = ui.available_width();
    ui.label(job);
    if p.transfer {
        ui.weak(tr("Imported transactions can't be renamed to a transfer."));
        return;
    }
    sync_rules(st, p);
    rules(ui, p, st, actions);

    // Rename Existing Payees: combine the payees the rules already match.
    let saved: Vec<(String, String)> = p
        .rules
        .iter()
        .map(|r| (r.operator.clone(), r.operand.clone()))
        .collect();
    let matching = s.payees_matching(&saved, &p.id);
    ui.add_space(4.0);
    if let Some(names) = st.confirm_existing.clone() {
        let sentence = message(
            "Combine {0} into {1}? Their transactions will be renamed.",
            &[&names.join(", "), &p.name],
        );
        ui.label(sentence);
        ui.horizontal(|ui| {
            if ui
                .add(theme::compact_primary_button(ui, tr("Rename Existing Payees")))
                .clicked()
            {
                actions.push(Action::RenameExistingPayees(p.id.clone()));
                st.confirm_existing = None;
            }
            if ui.add(theme::compact_secondary_button(tr("Cancel"))).clicked() {
                st.confirm_existing = None;
            }
        });
    } else if !p.rules.is_empty() || !st.rules.is_empty() {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            let button = ui
                .add_enabled(
                    !matching.is_empty() && !st.dirty,
                    theme::secondary_button(tr("Rename Existing Payees")),
                )
                .on_hover_text(if matching.is_empty() {
                    tr("No other payee matches these rules.").to_owned()
                } else {
                    message("Matches: {0}", &[&matching.join(", ")])
                });
            if button.clicked() {
                st.confirm_existing = Some(matching.clone());
            }
        });
    }
}

/// Rebuilds the rule drafts when the saved rules change (or another payee is shown), keeping
/// any empty rule just added.
fn sync_rules(st: &mut PayeeSettings, p: &PayeeSetting) {
    let fresh = st
        .rules_from
        .as_ref()
        .is_some_and(|(id, rules)| *id == p.id && *rules == p.rules);
    if fresh {
        return;
    }
    let same_payee = st.rules_from.as_ref().is_some_and(|(id, _)| *id == p.id);
    let mut drafts: Vec<RuleDraft> = p
        .rules
        .iter()
        .map(|r| RuleDraft {
            id: r.id.clone(),
            operator: RULE_OPERATORS
                .iter()
                .copied()
                .find(|o| *o == r.operator)
                .unwrap_or("Contains"),
            text: r.operand.clone(),
        })
        .collect();
    if same_payee {
        drafts.extend(
            st.rules
                .iter()
                .filter(|r| r.id.is_none() && r.text.trim().is_empty())
                .cloned(),
        );
    }
    st.rules = drafts;
    st.rules_from = Some((p.id.clone(), p.rules.clone()));
    st.dirty = false;
}

fn rules(ui: &mut egui::Ui, p: &PayeeSetting, st: &mut PayeeSettings, actions: &mut Vec<Action>) {
    if st.rules.is_empty() {
        ui.add_space(4.0);
        if theme::add_button(ui, tr("Add a New Rename Rule"), theme::Icon::Plus).clicked() {
            st.rules.push(RuleDraft {
                id: None,
                operator: "Contains",
                text: String::new(),
            });
            st.focus_new_rule = true;
        }
        ui.add_space(4.0);
        ui.separator();
        return;
    }
    let mut save = false;
    let mut remove = None;
    let mut add = false;
    let count = st.rules.len();
    for (i, rule) in st.rules.iter_mut().enumerate() {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let before = rule.operator;
            egui::ComboBox::from_id_salt(("rule-operator", &p.id, i))
                .selected_text(operator_label(rule.operator))
                .width(130.0)
                .show_ui(ui, |ui| {
                    for op in RULE_OPERATORS {
                        ui.selectable_value(&mut rule.operator, op, operator_label(op));
                    }
                });
            if rule.operator != before {
                save = true;
            }
            let buttons = if i + 1 == count { 2.0 } else { 1.0 };
            let text = crate::mirror::text_edit(
                ui,
                egui::TextEdit::singleline(&mut rule.text)
                    .desired_width((ui.available_width() - buttons * 36.0).max(80.0)),
            );
            crate::access::name(&text, operator_label(rule.operator));
            if i + 1 == count && st.focus_new_rule {
                text.request_focus();
                st.focus_new_rule = false;
            }
            if text.changed() {
                st.dirty = true;
            }
            if text.lost_focus() {
                save = true;
            }
            if circle_button(ui, false, tr("Remove this rule")).clicked() {
                remove = Some(i);
            }
            if i + 1 == count && circle_button(ui, true, tr("Add a New Rename Rule")).clicked() {
                add = true;
            }
        });
        ui.add_space(2.0);
        ui.separator();
    }
    if let Some(i) = remove {
        let gone = st.rules.remove(i);
        if gone.id.is_some() || !gone.text.trim().is_empty() {
            save = true;
        }
    }
    if add {
        st.rules.push(RuleDraft {
            id: None,
            operator: "Contains",
            text: String::new(),
        });
        st.focus_new_rule = true;
    }
    if save {
        st.dirty = true;
        st.flush(actions);
    }
}

fn combine(ui: &mut egui::Ui, payees: &[PayeeSetting], st: &mut PayeeSettings, actions: &mut Vec<Action>) {
    let ticked: Vec<&PayeeSetting> = payees.iter().filter(|p| st.ticked.contains(&p.id)).collect();
    ui.add_space(14.0);
    ui.label(RichText::new(tr("Combine payees")).size(24.0).color(theme::ink().title));
    ui.add_space(4.0);
    ui.separator();
    ui.label(message("{0} payees will become one:", &[&ticked.len().to_string()]));
    for p in &ticked {
        ui.label(format!("•  {}", p.name));
    }
    ui.add_space(8.0);
    if ticked.iter().any(|p| p.transfer) {
        ui.weak(tr("Transfer payees can't be combined."));
        return;
    }
    ui.label(tr("Name"));
    let name = crate::mirror::text_edit(
        ui,
        egui::TextEdit::singleline(&mut st.combined_name).desired_width(f32::INFINITY),
    );
    crate::access::name(&name, tr("Name"));
    ui.weak(tr("Their old names become rename rules."));
    ui.add_space(8.0);
    let keep = st
        .current
        .clone()
        .filter(|c| st.ticked.contains(c))
        .unwrap_or_else(|| ticked[0].id.clone());
    let new_name = st.combined_name.trim().to_owned();
    if ui
        .add_enabled(!new_name.is_empty(), theme::primary_button(ui, tr("Combine payees")))
        .clicked()
    {
        let old = payees.iter().find(|p| p.id == keep).map(|p| p.name.clone());
        let rename = (Some(&new_name) != old.as_ref()).then_some(new_name);
        actions.push(Action::MergePayees(
            keep.clone(),
            st.ticked.iter().filter(|id| **id != keep).cloned().collect(),
            rename,
        ));
        st.ticked = BTreeSet::from([keep.clone()]);
        st.current = Some(keep);
    }
}

/// A "?" that explains on hover.
fn help(ui: &mut egui::Ui, text: &str) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
    let p = ui.painter();
    p.circle_filled(rect.center(), 9.0, theme::ink().muted);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "?",
        theme::bold_font(13.0),
        Color32::WHITE,
    );
    crate::access::name(&resp, text);
    resp.on_hover_text(text);
}

/// YNAB 4's round − (red) and + (green) buttons beside a rename rule.
fn circle_button(ui: &mut egui::Ui, plus: bool, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::click());
    let p = ui.painter();
    let fill = if resp.hovered() {
        theme::ink().control_hover
    } else {
        theme::ink().control
    };
    p.rect_filled(rect, 6.0, fill);
    p.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0, theme::ink().frame_edge),
        egui::StrokeKind::Inside,
    );
    let colour = if plus {
        theme::ink().button_green
    } else {
        Color32::from_rgb(214, 54, 45)
    };
    let c = rect.center();
    p.circle_filled(c, 8.0, colour);
    let s = egui::Stroke::new(2.4, Color32::WHITE);
    p.line_segment([c - Vec2::new(4.0, 0.0), c + Vec2::new(4.0, 0.0)], s);
    if plus {
        p.line_segment([c - Vec2::new(0.0, 4.0), c + Vec2::new(0.0, 4.0)], s);
    }
    crate::access::button(&resp, label);
    resp.on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
