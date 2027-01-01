//! The account register, laid out like YNAB 4's: the approval banner, the toolbar, the grid
//! (flag, date, payee, ⓘ, category, memo, outflow, inflow, cleared), the bank and hand-entered
//! sides of matched transactions, the add bar, the balance bar and the scheduled pane.

use crate::locale::{category_name, message, tr, ui_text};
use std::collections::HashSet;

use eframe::egui::{self, Align, Layout, RichText, Vec2};
use egui_extras::{Column, TableBuilder};
use ob_app::{
    AccountRow, CategoryChoice, ClearedState, Formats, RegisterRow, ScheduledRow, Sidebar,
};
use ob_format::{
    NewScheduled, NewScheduledTransfer, NewSplit, NewTransaction, NewTransfer, PayeeRef,
    TransactionChanges,
};
use ob_model::{Date, Frequency, Money};

use crate::theme::{self, Icon};
use crate::Action;

const ROW: f32 = 24.0;

/// The register columns that can be resized, as positions in the stored widths.
const ACCOUNT: usize = 0;
const DATE: usize = 1;
const PAYEE: usize = 2;
const CATEGORY: usize = 3;
const OUTFLOW: usize = 4;
const INFLOW: usize = 5;
const MIN_WIDTHS: [f32; 6] = [60.0, 64.0, 70.0, 70.0, 60.0, 60.0];
const MIN_MEMO: f32 = 60.0;
/// The checkbox, flag, warning and cleared columns, which don't resize.
const FIXED_COLUMNS: f32 = 28.0 + 26.0 + 28.0 + 34.0;

/// Column widths before any are dragged, in YNAB 4's proportions (measured from YNAB 4 for Mac
/// at 1512 points): Account 145, Date 74, Outflow and Inflow 70, and Payee and Category sharing
/// what is left, leaving Memo narrow. They follow the window until a column is resized.
fn default_widths(available: f32, show_account: bool, show_category: bool) -> [f32; 6] {
    let (account, date, amount) = (145.0, 74.0, 70.0);
    let used = FIXED_COLUMNS + if show_account { account } else { 0.0 } + date + 2.0 * amount;
    let memo = (available * 0.04).max(MIN_MEMO);
    let room = (available - used - memo).max(0.0);
    let (payee, category) = if show_category {
        (room / 2.0, room / 2.0)
    } else {
        (room * 0.5, 0.0)
    };
    [
        account,
        date,
        payee.max(MIN_WIDTHS[PAYEE]),
        category.max(MIN_WIDTHS[CATEGORY]),
        amount,
        amount,
    ]
}

/// What the register remembers between frames.
#[derive(Default)]
pub struct RegisterState {
    /// Ticked rows, for the Edit Transactions menu.
    pub selected: HashSet<String>,
    pub search: String,
    date_range: DateRange,
    hide_reconciled: bool,
    /// "Show" in the approval banner: only transactions waiting for approval.
    pub only_unapproved: bool,
    pub show_scheduled: bool,
    /// Splits opened with ▸.
    pub expanded: HashSet<String>,
    pub entry: Option<Entry>,
    pub edit: Option<TransactionEdit>,
    grid_positioned: bool,
    pub reconcile: Option<ReconcileForm>,
    /// The account the state belongs to; switching accounts starts afresh.
    pub account: Option<Option<String>>,
    /// The column the grid is sorted by, and whether descending.
    pub sort: Option<(String, bool)>,
    /// The rows shown, as positions in the register, for the filters and sort that chose them.
    shown: Option<(ShownKey, Vec<usize>)>,
    /// The "Rename like payees" dialog, while open.
    pub rename_like: Option<RenameLike>,
    /// "Add Category" from a category list, while open: the group and the new name.
    new_category: Option<(Option<String>, String)>,
}

impl RegisterState {
    pub(crate) fn finish_entry(&mut self, add_another: bool) {
        self.grid_positioned = false;
        self.entry = self
            .entry
            .take()
            .filter(|_| add_another)
            .map(|entry| Entry {
                account_id: entry.account_id,
                date: entry.date,
                focus_date: true,
                ..Entry::default()
            });
    }
}

/// "Rename like payees": payees named like a rule become one payee.
pub struct RenameLike {
    /// The payee of the ticked transactions.
    from: String,
    operator: &'static str,
    operand: String,
    name: String,
    pub error: Option<String>,
}

/// What decides which rows the grid shows, and in what order.
#[derive(Clone, PartialEq)]
struct ShownKey {
    revision: u64,
    rows: usize,
    only_unapproved: bool,
    hide_reconciled: bool,
    dates: Option<(Date, Date)>,
    search: String,
    sort: Option<(String, bool)>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum DateRange {
    #[default]
    All,
    ThisMonth,
    LastMonth,
    LastThreeMonths,
    ThisYear,
}

impl DateRange {
    const OPTIONS: [Self; 5] = [
        Self::All,
        Self::ThisMonth,
        Self::LastMonth,
        Self::LastThreeMonths,
        Self::ThisYear,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All Dates",
            Self::ThisMonth => "This Month",
            Self::LastMonth => "Last Month",
            Self::LastThreeMonths => "Latest 3 Months",
            Self::ThisYear => "This Year",
        }
    }

    fn bounds(self, today: Date) -> Option<(Date, Date)> {
        let month = Date { day: 1, ..today };
        let next_month = month.add_months(1);
        let year = Date { month: 1, ..month };
        match self {
            Self::All => None,
            Self::ThisMonth => Some((month, next_month)),
            Self::LastMonth => Some((month.add_months(-1), month)),
            Self::LastThreeMonths => Some((month.add_months(-2), next_month)),
            Self::ThisYear => Some((year, year.add_months(12))),
        }
    }
}

/// The row being entered with tr("Add a new transaction") or tr("Make a transfer").
#[derive(Default)]
pub struct Entry {
    pub transfer: bool,
    focus_date: bool,
    /// A scheduled transaction, entered in the scheduled pane.
    pub scheduled: bool,
    pub frequency: Option<Frequency>,
    pub account_id: Option<String>,
    pub to_account_id: Option<String>,
    pub date: String,
    pub payee: String,
    pub category_id: Option<String>,
    pub memo: String,
    pub outflow: String,
    pub inflow: String,
    pub error: Option<String>,
    /// The scheduled transaction being changed, as it was.
    pub editing: Option<ScheduledRow>,
}

struct SplitEdit {
    id: Option<String>,
    category: Option<String>,
    memo: String,
    amount: String,
}

pub struct TransactionEdit {
    splits: Vec<SplitEdit>,
    original: RegisterRow,
    flag: Option<String>,
    check_number: String,
    category: Option<String>,
    cleared: ClearedState,
    date: String,
    outflow: String,
    inflow: String,
    payee: String,
    memo: String,
    focus: bool,
    /// A transfer's other account.
    transfer_to: Option<String>,
    pub error: Option<String>,
}

impl TransactionEdit {
    fn new(row: &RegisterRow, formats: &Formats) -> Self {
        Self {
            splits: row
                .splits
                .iter()
                .map(|line| SplitEdit {
                    id: Some(line.id.clone()),
                    category: line.category_id.clone(),
                    memo: line.memo.clone(),
                    amount: line.amount.to_string(),
                })
                .collect(),
            original: row.clone(),
            transfer_to: row.transfer_account_id.clone(),
            flag: row.flag.clone(),
            check_number: row.check_number.clone(),
            category: row.category_id.clone(),
            cleared: row.cleared,
            date: formats.date(row.date),
            outflow: if row.amount.is_negative() {
                (-row.amount).to_string()
            } else {
                String::new()
            },
            inflow: if row.amount.is_negative() {
                String::new()
            } else {
                row.amount.to_string()
            },
            payee: row.payee.clone(),
            memo: row.memo.clone(),
            focus: true,
            error: None,
        }
    }

    fn can_edit_date(&self) -> bool {
        self.original.cleared != ClearedState::Reconciled
            && !self.original.transfer_partner_reconciled
    }

    fn can_edit_amount(&self) -> bool {
        self.can_edit_date() && self.original.splits.is_empty()
    }

    fn changes(&self, formats: &Formats, today: Date) -> Result<TransactionChanges, String> {
        let mut changes = TransactionChanges::default();
        if self.splits.len() != self.original.splits.len()
            || self
                .splits
                .iter()
                .zip(&self.original.splits)
                .any(|(draft, original)| {
                    draft.id.as_ref() != Some(&original.id)
                        || draft.category != original.category_id
                        || draft.memo != original.memo
                        || draft.amount != original.amount.to_string()
                })
        {
            let lines = self
                .splits
                .iter()
                .map(|line| {
                    Ok(NewSplit {
                        amount: line
                            .amount
                            .trim()
                            .parse()
                            .map_err(|_| tr("Enter a signed amount on each split line."))?,
                        category_id: line.category.clone(),
                        memo: (!line.memo.is_empty()).then(|| line.memo.clone()),
                    })
                })
                .collect::<Result<Vec<_>, &str>>()?;
            let total: i128 = lines
                .iter()
                .map(|line| i128::from(line.amount.milli()))
                .sum();
            if total != i128::from(self.original.amount.milli()) {
                return Err(crate::locale::message(
                    "Split amounts must add up to {0}.",
                    &[&self.original.amount.to_string()],
                ));
            }
            changes.removed_split_ids = self
                .original
                .splits
                .iter()
                .filter(|line| {
                    !self
                        .splits
                        .iter()
                        .any(|draft| draft.id.as_ref() == Some(&line.id))
                })
                .map(|line| line.id.clone())
                .collect();
            changes.splits = Some(lines);
        }
        if self.flag != self.original.flag {
            changes.flag = Some(self.flag.clone());
        }
        let check_number = self.check_number.trim();
        if check_number != self.original.check_number.trim() {
            changes.check_number =
                Some((!check_number.is_empty()).then(|| check_number.to_owned()));
        }
        if self.category != self.original.category_id {
            changes.category_id = Some(self.category.clone());
        }
        if self.cleared != self.original.cleared {
            changes.cleared = Some(self.cleared == ClearedState::Cleared);
        }
        if self.can_edit_date() && self.date != formats.date(self.original.date) {
            let date = formats
                .parse_date(&self.date, today)
                .ok_or("Enter a valid date.")?;
            changes.date = (date != self.original.date).then_some(date);
        }
        if self.can_edit_amount() {
            let parse = |value: &str| -> Result<Money, String> {
                let value = value.trim();
                if value.is_empty() {
                    return Ok(Money::ZERO);
                }
                let amount = value
                    .parse::<Money>()
                    .map_err(|_| tr("Enter a valid amount."))?;
                if amount.is_negative() {
                    return Err(tr("Enter a positive amount.").into());
                }
                Ok(amount)
            };
            let outflow = parse(&self.outflow)?;
            let inflow = parse(&self.inflow)?;
            if outflow.is_positive() && inflow.is_positive() {
                return Err(tr("Enter an outflow or an inflow.").into());
            }
            let amount = inflow - outflow;
            changes.amount = (amount != self.original.amount).then_some(amount);
        }
        if !self.original.is_transfer && self.payee != self.original.payee {
            let payee = self.payee.trim();
            changes.payee = Some(if payee.is_empty() {
                PayeeRef::None
            } else {
                PayeeRef::Name(payee.to_owned())
            });
        }
        if self.memo != self.original.memo {
            changes.memo = Some((!self.memo.is_empty()).then(|| self.memo.clone()));
        }
        Ok(changes)
    }
}

/// tr("Reconcile Account"): the statement's date and balance.
pub struct ReconcileForm {
    pub account_id: String,
    pub date: String,
    pub balance: String,
    pub error: Option<String>,
}

/// Everything the register shows.
pub struct RegisterData<'a> {
    pub session: &'a ob_app::Session,
    pub side: &'a Sidebar,
    pub account: Option<&'a str>,
    pub rows: &'a [RegisterRow],
    pub scheduled: &'a [ScheduledRow],
    pub choices: &'a [CategoryChoice],
    pub payees: &'a [String],
    pub autofills: &'a std::collections::HashMap<String, ob_app::PayeeAutofill>,
    /// Which of a payee's details to fill in (Payee Settings' "Autocomplete (all payees)").
    pub autocomplete: crate::payees::Autocomplete,
    pub formats: &'a Formats,
    pub today: Date,
}

const FREQUENCIES: [Frequency; 13] = [
    Frequency::Once,
    Frequency::Daily,
    Frequency::Weekly,
    Frequency::EveryOtherWeek,
    Frequency::TwiceAMonth,
    Frequency::Every4Weeks,
    Frequency::Monthly,
    Frequency::EveryOtherMonth,
    Frequency::Every3Months,
    Frequency::Every4Months,
    Frequency::TwiceAYear,
    Frequency::Yearly,
    Frequency::EveryOtherYear,
];

enum Line {
    Tx(usize),
    EditActions(usize),
    Split(usize, usize),
    Bank(usize),
    Yours(usize),
}

fn all_accounts(side: &Sidebar) -> Vec<&AccountRow> {
    side.budget_accounts
        .iter()
        .chain(&side.off_budget_accounts)
        .chain(&side.closed_accounts)
        .collect()
}

/// Sorts the grid by a column, as YNAB 4 does: ties keep date order, and when sorting by category
/// every income category counts as "Income" (so "Income for October" comes before "Income for
/// November" by date) while rows without a category come first.
fn sort_rows(rows: &[RegisterRow], shown: &mut [usize], col: &str, desc: bool) {
    let category = |r: &RegisterRow| -> String {
        if r.category.starts_with("Income for ") {
            "income".into()
        } else if !r.splits.is_empty() {
            "split (multiple categories)...".into()
        } else {
            r.category.to_lowercase()
        }
    };
    let cleared = |r: &RegisterRow| match r.cleared {
        ClearedState::Uncleared => 0,
        ClearedState::Cleared => 1,
        ClearedState::Reconciled => 2,
    };
    // Text columns compare lowercased text: work it out once per row, not per comparison.
    let text = |r: &RegisterRow| match col {
        "Account" => r.account.to_lowercase(),
        "Payee" => r.payee.to_lowercase(),
        "Category" => category(r),
        "Memo" => r.memo.to_lowercase(),
        _ => String::new(),
    };
    let mut keyed: Vec<(String, usize)> = shown.iter().map(|&i| (text(&rows[i]), i)).collect();
    keyed.sort_by(|(ka, a), (kb, b)| {
        let (a, b) = (&rows[*a], &rows[*b]);
        let primary = match col {
            "Account" | "Payee" | "Category" | "Memo" => ka.cmp(kb),
            "Outflow" => (-a.amount).cmp(&-b.amount),
            "Inflow" => a.amount.cmp(&b.amount),
            "C" => cleared(a).cmp(&cleared(b)),
            _ => std::cmp::Ordering::Equal,
        };
        let primary = if desc { primary.reverse() } else { primary };
        // On the same day YNAB 4 lists the largest amount first: +100.00, -13.54, -100.00
        // (seen on every day of Test 51's register in YNAB 4 for Mac).
        let by_date = a.date.cmp(&b.date).then(b.amount.cmp(&a.amount));
        primary.then(if col == "Date" && desc {
            by_date.reverse()
        } else {
            by_date
        })
    });
    for (slot, (_, i)) in shown.iter_mut().zip(keyed) {
        *slot = i;
    }
}

fn matches_search(r: &RegisterRow, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let q = q.to_lowercase();
    [&r.payee, &r.category, &r.memo, &r.account]
        .iter()
        .any(|s| s.to_lowercase().contains(&q))
        || r.splits
            .iter()
            .any(|s| s.category.to_lowercase().contains(&q) || s.memo.to_lowercase().contains(&q))
}

pub fn register_ui(
    ui: &mut egui::Ui,
    d: &RegisterData,
    st: &mut RegisterState,
    actions: &mut Vec<Action>,
) {
    if st.account.as_ref().map(|a| a.as_deref()) != Some(d.account) {
        *st = RegisterState {
            show_scheduled: st.show_scheduled,
            sort: st.sort.clone(),
            account: Some(d.account.map(str::to_owned)),
            ..Default::default()
        };
    }
    let accounts = all_accounts(d.side);
    let this = d
        .account
        .and_then(|id| accounts.iter().find(|a| a.id == id).copied());
    let unapproved = d.rows.iter().filter(|r| r.unapproved).count();
    if unapproved == 0 {
        st.only_unapproved = false;
    }
    let dates = st.date_range.bounds(d.today);
    // Filter and sort only when something that decides them changes, not on every frame.
    let key = ShownKey {
        revision: d.session.revision(),
        rows: d.rows.len(),
        only_unapproved: st.only_unapproved,
        hide_reconciled: st.hide_reconciled,
        dates,
        search: st.search.trim().to_owned(),
        sort: st.sort.clone(),
    };
    if st.shown.as_ref().is_none_or(|(shown, _)| *shown != key) {
        let mut shown: Vec<usize> = (0..d.rows.len())
            .filter(|&i| {
                let r = &d.rows[i];
                (!st.only_unapproved || r.unapproved)
                    && (!st.hide_reconciled || r.cleared != ClearedState::Reconciled)
                    && dates.is_none_or(|(start, end)| (start..end).contains(&r.date))
                    && matches_search(r, &key.search)
            })
            .collect();
        // Unsorted means by date, oldest first, which still applies YNAB 4's same-day order.
        let (col, desc) = st.sort.clone().unwrap_or_else(|| ("Date".into(), false));
        sort_rows(d.rows, &mut shown, &col, desc);
        st.shown = Some((key, shown));
    }
    let rows: Vec<&RegisterRow> = st
        .shown
        .as_ref()
        .map(|(_, positions)| positions.iter().map(|&i| &d.rows[i]).collect())
        .unwrap_or_default();
    if !st.selected.is_empty() {
        let shown: HashSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        st.selected.retain(|id| shown.contains(id.as_str()));
    }

    let edit_key = st.edit.is_none()
        && st.reconcile.is_none()
        && st.entry.is_none()
        && st.new_category.is_none()
        && st.selected.len() == 1
        && !ui.ctx().egui_wants_keyboard_input();
    if edit_key && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
    {
        if let Some(row) = rows.iter().find(|row| st.selected.contains(&row.id)) {
            st.edit = Some(TransactionEdit::new(row, d.formats));
        }
    }

    // "N Transactions need to be approved  Show"
    ui.horizontal(|ui| {
        if unapproved > 0 {
            egui::Frame::new()
                .fill(theme::ink().banner)
                // YNAB 4 rims the banner in a deeper blue.
                .stroke(egui::Stroke::new(1.0, theme::accents(ui.ctx()).page.lerp_to_gamma(egui::Color32::BLACK, 0.25)))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        theme::info_icon(ui);
                        let what = crate::locale::transaction_count(unapproved, true);
                        ui.label(theme::italic(what).size(13.5).color(theme::ink().banner_text));
                        let label = if st.only_unapproved {
                            "Show all"
                        } else {
                            "Show"
                        };
                        // YNAB 4's Show is a small blue button with white text.
                        // YNAB 4's Show: white italics on a pale blue lozenge.
                        let show = egui::Button::new(
                            theme::italic(tr(label)).size(13.0).color(egui::Color32::WHITE),
                        )
                        .fill(theme::accents(ui.ctx()).button)
                        .stroke(egui::Stroke::new(1.0, theme::accents(ui.ctx()).page))
                        .corner_radius(3)
                        .min_size(egui::vec2(0.0, 18.0));
                        if ui.add(show).clicked() {
                            st.only_unapproved = !st.only_unapproved;
                            if st.only_unapproved {
                                st.date_range = DateRange::All;
                                st.hide_reconciled = false;
                                st.search.clear();
                            }
                            ui.ctx().request_repaint();
                        }
                    });
                });
        } else {
            // Keep the grid where it is whether or not the banner shows.
            ui.allocate_exact_size(Vec2::new(1.0, 30.0), egui::Sense::hover());
        }
    });
    ui.add_space(4.0);

    let sched_h = if st.show_scheduled { 270.0 } else { 0.0 };
    let main_h = (ui.available_height() - sched_h).max(260.0);
    theme::panel(ui.ctx()).show(ui, |ui| {
        ui.set_min_height(main_h - 14.0);
        ui.set_max_height(main_h - 14.0);
        toolbar(ui, d, st, actions);
        ui.add_space(4.0);
        let entering = st.entry.as_ref().is_some_and(|e| !e.scheduled);
        let entry_height = match st.entry.as_ref().filter(|_| entering) {
            Some(e) if e.transfer => 36.0,
            Some(_) => 58.0,
            None => 0.0,
        };
        let bottom = 34.0 + 76.0 + entry_height;
        let grid_h = (ui.available_height() - bottom).max(80.0);
        grid(ui, d, st, &rows, grid_h, actions);
        if entering && st.entry.as_ref().is_some_and(|e| e.transfer) {
            entry_row(ui, d, st, actions);
        }
        // The tabs hang straight off the grid, side by side, as in YNAB 4.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if theme::add_tab(ui, tr("Add a new transaction"), Icon::Plus, 0).clicked() {
                st.grid_positioned = false;
                ui.ctx().request_repaint();
                st.entry = Some(Entry {
                    account_id: this.filter(|a| !a.closed).map(|a| a.id.clone()),
                    date: d.formats.date(d.today),
                    focus_date: true,
                    ..Default::default()
                });
            }
            if theme::add_tab(ui, tr("Make a transfer"), Icon::Transfer, 0).clicked() {
                st.entry = Some(Entry {
                    transfer: true,
                    account_id: this.filter(|a| !a.closed).map(|a| a.id.clone()),
                    date: d.formats.date(d.today),
                    ..Default::default()
                });
            }
        });
        ui.add_space(6.0);
        balance_bar(ui, d, this, &accounts, st);
    });

    if st.show_scheduled {
        ui.add_space(6.0);
        scheduled_pane(ui, d, st, actions);
    }
    if st.reconcile.is_some() {
        reconcile_window(ui.ctx(), d, st, actions);
    }
    if st.rename_like.is_some() {
        rename_like_window(ui.ctx(), d, st, actions);
    }
    if st.new_category.is_some() {
        new_category_window(ui.ctx(), d, st, actions);
    }
}

fn toolbar(
    ui: &mut egui::Ui,
    d: &RegisterData,
    st: &mut RegisterState,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        let ids: Vec<String> = st.selected.iter().cloned().collect();
        let any = !ids.is_empty();
        ui.add_enabled_ui(any, |ui| {
            let label = crate::locale::transaction_count(ids.len(), false);
            let resp = theme::tool_button(ui, Some(Icon::Check), &label, true);
            egui::Popup::menu(&resp).show(|ui| transactions_menu(ui, d, st, actions));
        });
        if theme::tool_button(ui, Some(Icon::Import), tr("Import"), false)
            .on_hover_text(tr(
                "Import transactions from a bank file (OFX, QFX, QIF or CSV)",
            ))
            .clicked()
        {
            actions.push(Action::PickImport(d.account.map(str::to_owned)));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let hint = match d.account.and_then(|id| {
                all_accounts(d.side)
                    .into_iter()
                    .find(|a| a.id == id)
                    .map(|a| a.name.clone())
            }) {
                Some(name) => crate::locale::message("Search {0}", &[&name]),
                None => tr("Search All Accounts").into(),
            };
            let search_shortcut =
                egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::F);
            // YNAB 4 puts the magnifier inside the search field.
            let search = crate::mirror::text_edit(
                ui,
                egui::TextEdit::singleline(&mut st.search)
                    .hint_text(hint)
                    .margin(egui::Margin { left: 26, right: 6, top: 4, bottom: 4 })
                    .desired_width(200.0),
            );
            theme::paint_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    search.rect.left_center() + Vec2::new(14.0, 0.0),
                    Vec2::splat(16.0),
                ),
                Icon::Search,
                theme::ink().text_weak,
            );
            if ui.input_mut(|input| input.consume_shortcut(&search_shortcut)) {
                search.request_focus();
            }
            if search.changed() {
                ui.ctx().request_repaint();
            }
            if !st.search.is_empty()
                && crate::access::named(ui.small_button("×"), tr("Clear search"))
                    .on_hover_text(tr("Clear search"))
                    .clicked()
            {
                st.search.clear();
                search.request_focus();
                ui.ctx().request_repaint();
            }
            egui::ComboBox::from_id_salt("register_date_range")
                .selected_text(tr(st.date_range.label()))
                .show_ui(ui, |ui| {
                    for range in DateRange::OPTIONS {
                        if ui
                            .selectable_value(&mut st.date_range, range, tr(range.label()))
                            .changed()
                        {
                            ui.ctx().request_repaint();
                        }
                    }
                });
            // YNAB 4's padlock button shows or hides reconciled transactions.
            let tip = tr(if st.hide_reconciled { "Show reconciled" } else { "Hide reconciled" });
            let (rect, lock) = ui.allocate_exact_size(Vec2::new(34.0, 26.0), egui::Sense::click());
            let p = ui.painter();
            let fill = if st.hide_reconciled {
                theme::pressed()
            } else if lock.hovered() {
                theme::ink().control_hover
            } else {
                theme::ink().control
            };
            p.rect_filled(rect, 5, fill);
            p.rect_stroke(rect, 5, egui::Stroke::new(1.0, theme::ink().frame_edge), egui::StrokeKind::Inside);
            theme::paint_padlock(p, rect.center(), theme::ink().text);
            crate::access::toggle(&lock, tip, st.hide_reconciled);
            if lock.on_hover_text(tip).clicked() {
                st.hide_reconciled = !st.hide_reconciled;
                ui.ctx().request_repaint();
            }
        });
    });
}

fn grid(
    ui: &mut egui::Ui,
    d: &RegisterData,
    st: &mut RegisterState,
    rows: &[&RegisterRow],
    height: f32,
    actions: &mut Vec<Action>,
) {
    // YNAB 4 sets its register a size smaller than the rest of the window.
    ui.style_mut()
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(13.5));
    let show_account = d.account.is_none();
    let show_category = d.account.is_none_or(|id| {
        !d.side
            .off_budget_accounts
            .iter()
            .any(|account| account.id == id)
    });
    if st.edit.is_some()
        && st.new_category.is_none()
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        st.edit = None;
    }
    let mut edit_row = None;
    let mut lines = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        lines.push(Line::Tx(i));
        let editing = st
            .edit
            .as_ref()
            .is_some_and(|draft| draft.original.id == r.id);
        if editing || st.expanded.contains(&r.id) {
            let count = st
                .edit
                .as_ref()
                .filter(|_| editing)
                .map_or(r.splits.len(), |draft| draft.splits.len());
            lines.extend((0..count).map(|j| Line::Split(i, j)));
        }
        if editing {
            edit_row = Some(lines.len());
            lines.push(Line::EditActions(i));
        }
        if r.unapproved && r.matched.is_some() {
            lines.push(Line::Bank(i));
            lines.push(Line::Yours(i));
        }
    }
    let f = d.formats;
    let ticked_now = st.selected.clone();
    let selection = theme::accents(ui.ctx()).row_selection;
    let bg = |i: usize, r: &RegisterRow| {
        if ticked_now.contains(&r.id) {
            selection
        } else if i.is_multiple_of(2) {
            theme::ink().row_a
        } else {
            theme::ink().surface
        }
    };
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    // Column widths: dragged in the header, shared by every register and kept between runs.
    // Memo takes whatever width is left, so the grid always fills the panel.
    let widths_id = egui::Id::unique("register_column_widths");
    let defaults = default_widths(ui.available_width(), show_account, show_category);
    let mut widths: [f32; 6] = ui
        .ctx()
        .data_mut(|data| data.get_persisted(widths_id))
        .unwrap_or(defaults);
    let shown = |column: usize| match column {
        ACCOUNT => show_account,
        CATEGORY => show_category,
        _ => true,
    };
    let fixed = FIXED_COLUMNS + (0..widths.len()).filter(|c| shown(*c)).map(|c| widths[c]).sum::<f32>();
    let memo = (ui.available_width() - fixed).max(MIN_MEMO);
    let h_ctx = ui.ctx().clone();
    let grid_rect = ui.available_rect_before_wrap();
    // "Add Category" pressed in the edited row's category list.
    let add_category = std::cell::Cell::new(false);
    // The rows of the transaction being edited, outlined in orange once the table is drawn.
    let edit_span: std::cell::Cell<Option<(egui::Rangef, egui::Rect)>> = std::cell::Cell::new(None);
    let mut table = TableBuilder::new(ui)
        .sense(egui::Sense::click())
        .id_salt(("register", d.account))
        .max_scroll_height(height)
        .min_scrolled_height(height)
        .auto_shrink([false, false])
        .cell_layout(Layout::left_to_right(Align::Center));
    if let Some(position) = edit_row.filter(|_| st.edit.as_ref().is_some_and(|draft| draft.focus)) {
        table = table.scroll_to_row(position, None);
    } else if !st.grid_positioned && !lines.is_empty() {
        // The blank row after the last, as YNAB 4 leaves.
        table = table.scroll_to_row(lines.len(), Some(Align::BOTTOM));
        st.grid_positioned = true;
    }
    // YNAB 4's order: tick box, Account (All Accounts only), flag, Date…
    let columns = [
        Some(28.0),
        show_account.then_some(widths[ACCOUNT]),
        Some(26.0),
        Some(widths[DATE]),
        Some(widths[PAYEE]),
        Some(28.0),
        show_category.then_some(widths[CATEGORY]),
        Some(memo),
        Some(widths[OUTFLOW]),
        Some(widths[INFLOW]),
        Some(34.0),
    ];
    table = register_columns(table, &columns);
    let resized = std::cell::Cell::new(None::<(usize, f32)>);
    let mut remove_split = None;
    let all_ticked = !rows.is_empty() && rows.iter().all(|r| st.selected.contains(&r.id));
    table
        .header(ROW, |mut h| {
            let current = st.sort.clone().unwrap_or_else(|| ("Date".into(), false));
            let mut clicked: Option<String> = None;
            let mut head = |h: &mut egui_extras::TableRow, text: &str, right: bool| {
                let sorted = (current.0 == text).then_some(current.1);
                let resizable = match text {
                    "Account" => Some(ACCOUNT),
                    "Date" => Some(DATE),
                    "Payee" => Some(PAYEE),
                    "Category" => Some(CATEGORY),
                    "Outflow" => Some(OUTFLOW),
                    "Inflow" => Some(INFLOW),
                    _ => None,
                };
                h.col(|ui| {
                    theme::header_fill(ui, if sorted.is_some() { theme::ink().header_sorted } else { theme::ink().header });
                    let cell = ui.max_rect();
                    // A divider at the right edge of each header cell. Dragging it resizes the
                    // column; double-clicking it restores the column's original width.
                    ui.painter().vline(
                        cell.right() - 0.5,
                        cell.y_range().shrink(4.0),
                        egui::Stroke::new(1.0, theme::ink().header_text.gamma_multiply(0.25)),
                    );
                    if let Some(column) = resizable {
                        let grip = egui::Rect::from_x_y_ranges(cell.right() - 6.0..=cell.right(), cell.y_range());
                        let handle = ui.interact(grip, ui.scope_id().with(("resize", column)), egui::Sense::click_and_drag());
                        if handle.hovered() || handle.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                        }
                        if handle.double_clicked() {
                            resized.set(Some((column, defaults[column])));
                        } else if handle.dragged() {
                            resized.set(Some((column, cell.width() + handle.drag_delta().x)));
                        }
                    }
                    if !matches!(text, "flag" | "warn") {
                        let hit = ui.interact(ui.max_rect(), ui.scope_id().with(("sort", text)), egui::Sense::click());
                        crate::access::button(&hit, tr(text));
                        if hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            clicked = Some(text.to_owned());
                        }
                    }
                    let icon = match text {
                        "flag" => Some(Icon::Flag),
                        "warn" => Some(Icon::Warning),
                        _ => None,
                    };
                    if let Some(i) = icon {
                        ui.add_space(4.0);
                        theme::icon(ui, i, 18.0, theme::ink().header_text);
                        return;
                    }
                    let t = theme::bold(tr(text)).color(theme::ink().header_text);
                    let arrow = |ui: &mut egui::Ui| {
                        if let Some(desc) = sorted {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                            let c = r.center();
                            let pts = if desc {
                                vec![c + Vec2::new(-5.0, -3.0), c + Vec2::new(5.0, -3.0), c + Vec2::new(0.0, 4.0)]
                            } else {
                                vec![c + Vec2::new(0.0, -4.0), c + Vec2::new(5.0, 3.0), c + Vec2::new(-5.0, 3.0)]
                            };
                            ui.painter().add(egui::Shape::convex_polygon(pts, theme::ink().header_text, egui::Stroke::NONE));
                        }
                    };
                    // YNAB 4 centres every heading, with the sort arrow after it.
                    let _ = right;
                    let label = egui::WidgetText::from(t.clone()).into_galley(
                        ui,
                        Some(egui::TextWrapMode::Truncate),
                        ui.available_width(),
                        egui::TextStyle::Body,
                    );
                    let width = label.size().x + if sorted.is_some() { 16.0 } else { 0.0 };
                    ui.add_space(((ui.available_width() - width) / 2.0).max(4.0));
                    ui.add(egui::Label::new(t).truncate());
                    ui.add_space(4.0);
                    arrow(ui);
                });
            };
            h.col(|ui| {
                theme::header_fill(ui, theme::ink().header);
                ui.add_space(6.0);
                let mut ticked = all_ticked;
                let all = theme::tick_box(ui, &mut ticked);
                crate::access::name(&all, tr("Select All"));
                if all.changed() {
                    if ticked {
                        st.selected = rows.iter().map(|r| r.id.clone()).collect();
                    } else {
                        st.selected.clear();
                    }
                }
            });
            if show_account {
                head(&mut h, "Account", false);
            }
            head(&mut h, "flag", false);
            head(&mut h, "Date", false);
            head(&mut h, "Payee", false);
            head(&mut h, "warn", false);
            if show_category { head(&mut h, "Category", false); }
            head(&mut h, "Memo", false);
            head(&mut h, "Outflow", true);
            head(&mut h, "Inflow", true);
            head(&mut h, "C", false);
            if let Some(col) = clicked {
                let desc = current.0 == col && !current.1;
                st.sort = Some((col, desc));
            }
            if let Some((column, width)) = resized.take() {
                // Memo gives up width first; it never shrinks below its minimum.
                let room = memo - MIN_MEMO + widths[column];
                widths[column] = width.clamp(MIN_WIDTHS[column], room.max(MIN_WIDTHS[column]));
                h_ctx.data_mut(|data| data.insert_persisted(widths_id, widths));
                h_ctx.request_repaint();
            }
        })
        .body(|body| {
            // One blank row after the last: YNAB 4 never scrolls a row hard against the bottom.
            body.rows(ROW, lines.len() + 1, |mut row| {
                let Some(line) = lines.get(row.index()) else {
                    // White across the grid, like YNAB 4's empty space under the last row.
                    row.col(|ui| {
                        let r = ui.max_rect().expand2(Vec2::new(4.0, 2.0));
                        // The cell's own clip stops at its column, so paint past it, within the grid.
                        let cell_clip = ui.clip_rect();
                        let clip = egui::Rect::from_x_y_ranges(
                            grid_rect.x_range(),
                            cell_clip.y_range(),
                        );
                        let painter = egui::Painter::new(ui.ctx().clone(), ui.layer_id(), clip);
                        painter.rect_filled(
                            egui::Rect::from_min_max(r.min, egui::pos2(grid_rect.max.x, r.max.y)),
                            0,
                            theme::ink().surface,
                        );
                    });
                    return;
                };
                let (i, r) = match line {
                    Line::Tx(i) | Line::EditActions(i) | Line::Split(i, _) | Line::Bank(i) | Line::Yours(i) => {
                        (*i, rows[*i])
                    }
                };
                let editing = st.edit.as_ref().is_some_and(|draft| draft.original.id == r.id);
                let edit_line =
                    editing && matches!(line, Line::Tx(_) | Line::EditActions(_) | Line::Split(_, _));
                // YNAB 4 edits a transaction on white, its buttons on pale orange stripes below.
                let actions_line = edit_line && matches!(line, Line::EditActions(_));
                let colour = if edit_line { theme::ink().surface } else { bg(i, r) };
                let cell = |row: &mut egui_extras::TableRow, f: &mut dyn FnMut(&mut egui::Ui)| {
                    row.col(|ui| {
                        let r = ui.max_rect().expand2(Vec2::new(4.0, 2.0));
                        if actions_line {
                            theme::hatch(ui.painter(), r);
                        } else {
                            theme::fill_cell(ui, colour);
                        }
                        if edit_line {
                            let y = r.y_range();
                            edit_span.set(Some(match edit_span.get() {
                                Some((span, clip)) => (
                                    egui::Rangef::new(span.min.min(y.min), span.max.max(y.max)),
                                    clip,
                                ),
                                None => (y, ui.clip_rect()),
                            }));
                        }
                        ui.add_space(6.0);
                        f(ui);
                    });
                };
                let text = |t: &str| {
                    let t = crate::locale::ui_text(t);
                    if r.unapproved {
                        theme::bold(t)
                    } else {
                        RichText::new(t)
                    }
                };
                let amount_cell = |ui: &mut egui::Ui, m: Option<Money>, weak: bool| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(6.0);
                        if let Some(m) = m {
                            let t = if r.unapproved && !weak {
                                theme::bold(f.amount(m))
                            } else {
                                RichText::new(f.amount(m))
                            };
                            ui.label(if weak { t.color(theme::ink().text_weak) } else { t });
                        }
                    });
                };
                match line {
                    Line::Tx(_) => {
                        cell(&mut row, &mut |ui| {
                            let mut ticked = st.selected.contains(&r.id);
                            let tick = theme::tick_box(ui, &mut ticked);
                            crate::access::name(&tick, &format!("{} {}", f.date(r.date), r.payee));
                            if tick.changed() {
                                if ticked {
                                    st.selected.insert(r.id.clone());
                                } else {
                                    st.selected.remove(&r.id);
                                }
                            }
                        });
                        if show_account {
                            cell(&mut row, &mut |ui| {
                                ui.label(text(&r.account));
                            });
                        }
                        cell(&mut row, &mut |ui| {
                            // YNAB 4: click a flag to change it straight away, even on a cleared or
                            // reconciled transaction. A ticked row flags every ticked row.
                            let current = match st.edit.as_ref().filter(|_| editing) {
                                Some(draft) => draft.flag.clone(),
                                None => r.flag.clone(),
                            };
                            let button = theme::flag(ui, current.as_deref())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let button = crate::access::named(button, tr(current.as_deref().unwrap_or("Flag")));
                            egui::Popup::menu(&button).show(|ui| {
                                if let Some(choice) = theme::flag_menu(ui, current.as_deref()) {
                                    if let Some(draft) = st.edit.as_mut().filter(|_| editing) {
                                        draft.flag = choice;
                                    } else {
                                        let ids = if st.selected.contains(&r.id) {
                                            st.selected.iter().cloned().collect()
                                        } else {
                                            vec![r.id.clone()]
                                        };
                                        actions.push(Action::SetFlag(ids, choice));
                                    }
                                    ui.close();
                                }
                            });
                        });
                        cell(&mut row, &mut |ui| {
                            if let Some(draft) = st.edit.as_mut().filter(|draft| editing && draft.can_edit_date()) {
                                date_field(ui, &mut draft.date, f, d.today);
                            } else {
                                ui.label(text(&f.date(r.date)));
                            }
                        });
                        cell(&mut row, &mut |ui| {
                            if let Some(draft) = st.edit.as_mut().filter(|_| editing && !r.is_transfer) {
                                payee_field(ui, &mut draft.payee, d.payees, actions);
                            } else if let Some(draft) = st
                                .edit
                                .as_mut()
                                .filter(|_| editing && r.is_transfer && !r.transfer_partner_reconciled && r.splits.is_empty())
                            {
                                // YNAB 4 lets the payee of a transfer be changed to another account.
                                let accounts = all_accounts(d.side);
                                let current = draft
                                    .transfer_to
                                    .as_deref()
                                    .and_then(|id| accounts.iter().find(|a| a.id == id))
                                    .map_or_else(|| r.payee.clone(), |a| crate::locale::message("Transfer : {0}", &[&a.name]));
                                egui::ComboBox::from_id_salt(("transfer-to", &r.id))
                                    .selected_text(current)
                                    .width(ui.available_width().max(120.0))
                                    .show_ui(ui, |ui| {
                                        // Only accounts on (or off) budget like the current one keep both
                                        // sides' categories valid.
                                        let off = |id: &str| d.side.off_budget_accounts.iter().any(|a| a.id == id);
                                        let off_now = r.transfer_account_id.as_deref().is_some_and(off);
                                        for a in accounts.iter().filter(|a| !a.closed && a.id != r.account_id && off(&a.id) == off_now) {
                                            ui.selectable_value(
                                                &mut draft.transfer_to,
                                                Some(a.id.clone()),
                                                crate::locale::message("Transfer : {0}", &[&a.name]),
                                            );
                                        }
                                    });
                            } else {
                                if let Some(account) = r.payee.strip_prefix("Transfer : ").filter(|_| r.is_transfer) {
                                    ui.label(crate::locale::message("Transfer : {0}", &[account]));
                                } else {
                                    ui.label(text(&r.payee));
                                }
                            }
                        });
                        cell(&mut row, &mut |ui| {
                            if r.unapproved {
                                let resp = theme::info_icon(ui).on_hover_text(tr(if r.matched.is_some() {
                                    "Imported and matched with a transaction you entered: approve it to accept the match"
                                } else {
                                    "Entered automatically: approve it to accept it"
                                }));
                                egui::Popup::menu(&resp).show(|ui| {
                                    if ui.button(tr("Approve Transaction")).clicked() {
                                        actions.push(Action::ApproveMany(vec![r.id.clone()]));
                                        ui.close();
                                    }
                                });
                            } else if r.is_transfer {
                                // YNAB 4 marks transfers with a grey ⇄ beside the payee.
                                let icon = theme::icon(ui, Icon::Transfer, 16.0, egui::Color32::from_rgb(150, 150, 150));
                                crate::access::text(&icon, tr("Transfer"));
                                icon.on_hover_text(tr("Transfer"));
                            }
                        });
                        if show_category {
                        cell(&mut row, &mut |ui| {
                            if let Some(draft) = st.edit.as_mut().filter(|_| editing && r.category_editable && r.splits.is_empty()) {
                                let label = if draft.category == r.category_id {
                                    if r.category.is_empty() { "Choose category" } else { &r.category }
                                } else {
                                    d.choices.iter().find(|choice| Some(&choice.id) == draft.category.as_ref())
                                        .map_or("Uncategorized", |choice| choice.label.as_str())
                                };
                                let month = f.parse_date(&draft.date, d.today).unwrap_or(r.date).month_of();
                                let selected = if draft.category == r.category_id {
                                    if r.category.is_empty() { tr("Choose category").to_owned() } else {
                                        category_display(d.session, r.category_id.as_deref(), label, f.parse_date(&draft.date, d.today).unwrap_or(r.date))
                                    }
                                } else {
                                    draft.category.as_deref().map_or_else(|| tr("Uncategorized").to_owned(), |id| category_choice(d.session, id, label))
                                };
                                egui::ComboBox::from_id_salt("edit_category")
                                    .width(ui.available_width().max(1.0)).truncate()
                                    .height(f32::INFINITY)
                                    .selected_text(selected).show_ui(ui, |ui| {
                                        let budget = d.session.budget_month(month);
                                        ui.set_min_width(220.0);
                                        let add = category_list(ui, |ui| {
                                        if !r.is_transfer {
                                            ui.selectable_value(&mut draft.category, None, tr("Uncategorized"));
                                        }
                                        for choice in d.choices.iter().filter(|choice| {
                                            choice.id == ob_model::ids::IMMEDIATE_INCOME
                                                || choice.id == ob_model::ids::DEFERRED_INCOME
                                        }) {
                                            ui.selectable_value(&mut draft.category, Some(choice.id.clone()), category_choice(d.session, &choice.id, &choice.label));
                                        }
                                        for group in &budget.groups {
                                            let mut rows = group.rows.iter().filter(|row| {
                                                d.choices.iter().any(|choice| choice.id == row.id)
                                            }).peekable();
                                            if rows.peek().is_none() {
                                                continue;
                                            }
                                            ui.separator();
                                            ui.strong(ui_text(category_name(&group.id, &group.name)));
                                            for row in rows {
                                                let selected = draft.category.as_ref() == Some(&row.id);
                                                let response = ui.horizontal(|ui| {
                                                    let response = ui.selectable_label(selected, ui_text(category_name(&row.id, &row.name)));
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        ui.label(f.money(row.balance));
                                                    });
                                                    response
                                                });
                                                if response.inner.clicked() {
                                                    draft.category = Some(row.id.clone());
                                                    ui.close();
                                                }
                                            }
                                        }
                                        });
                                        if add {
                                            add_category.set(true);
                                        }
                                    });
                            } else if !r.splits.is_empty() {
                                let open = st.expanded.contains(&r.id);
                                let tri = if open { Icon::TriangleDown } else { Icon::TriangleRight };
                                let a = theme::icon(ui, tri, 12.0, theme::ink().text);
                                crate::access::toggle(&a, tr(" Split (Multiple Categories)…").trim(), open);
                                let l = ui.add(
                                    egui::Label::new(text(tr(" Split (Multiple Categories)…")))
                                        .sense(egui::Sense::click()),
                                );
                                if a.clicked() || l.clicked() {
                                    if open {
                                        st.expanded.remove(&r.id);
                                    } else {
                                        st.expanded.insert(r.id.clone());
                                    }
                                }
                            } else if r.needs_category {
                                ui.label(text(tr("This needs a category")));
                            } else {
                                ui.label(text(&category_display(d.session, r.category_id.as_deref(), &r.category, r.date)).color(theme::ink().text));
                            }
                        });
                        }
                        cell(&mut row, &mut |ui| {
                            if let Some(draft) = st.edit.as_mut().filter(|_| editing) {
                                let response = inline_field(ui, &mut draft.memo, "Memo");
                                if std::mem::take(&mut draft.focus) {
                                    response.request_focus();
                                }
                            } else {
                                ui.label(text(&r.memo)).on_hover_text(&r.memo);
                            }
                        });
                        for outflow in [true, false] {
                            cell(&mut row, &mut |ui| {
                                if let Some(draft) = st.edit.as_mut().filter(|draft|
                                    editing && draft.can_edit_amount()
                                ) {
                                    if outflow {
                                        amount_field(ui, &mut draft.outflow, &mut draft.inflow, "Outflow");
                                    } else {
                                        amount_field(ui, &mut draft.inflow, &mut draft.outflow, "Inflow");
                                    }
                                } else {
                                    amount_cell(ui, (outflow == r.amount.is_negative()).then_some(r.amount), false);
                                }
                            });
                        }
                        cell(&mut row, &mut |ui| {
                            let reconciled = r.cleared == ClearedState::Reconciled;
                            let draft = st.edit.as_mut().filter(|_| editing);
                            let cleared = draft.as_ref().map_or(r.cleared, |draft| draft.cleared) != ClearedState::Uncleared;
                            let tip = if reconciled {
                                tr("Reconciled")
                            } else if cleared {
                                tr("Cleared: click to mark uncleared")
                            } else {
                                tr("Uncleared: click to mark cleared")
                            };
                            if theme::cleared_badge(ui, cleared, reconciled)
                                .on_hover_text(tip)
                                .clicked()
                                && !reconciled
                            {
                                if let Some(draft) = draft {
                                    draft.cleared = if cleared { ClearedState::Uncleared } else { ClearedState::Cleared };
                                } else {
                                    actions.push(Action::ToggleCleared(r.id.clone()));
                                }
                            }
                        });
                    }
                    Line::EditActions(_) => {
                        let mut cancel = false;
                        let draft = st.edit.as_mut().expect("editing a visible row");
                        draft.focus = false;
                        for _ in 0..(3 + usize::from(show_account)) {
                            cell(&mut row, &mut |_| {});
                        }
                        cell(&mut row, &mut |ui| {
                            inline_field(ui, &mut draft.check_number, "Check number").on_hover_text(tr("Check number"));
                        });
                        let unchanged = r == &draft.original;
                        cell(&mut row, &mut |_| {});
                        if show_category {
                            cell(&mut row, &mut |ui| {
                                if !draft.splits.is_empty() && r.cleared != ClearedState::Reconciled {
                                    if ui.add_enabled(unchanged, theme::compact_secondary_button(tr("+ Line"))).on_hover_text(tr("Add split line")).clicked() {
                                        draft.splits.push(SplitEdit {
                                            id: None,
                                            category: None,
                                            memo: String::new(),
                                            amount: Money::ZERO.to_string(),
                                        });
                                        draft.error = None;
                                        draft.focus = true;
                                        ui.ctx().request_repaint();
                                    }

                                }
                            });
                        }
                        cell(&mut row, &mut |ui| {
                            if !unchanged {
                                ui.colored_label(theme::ink().negative, tr("This transaction has changed. Open it again to edit it."));
                            } else if let Some(error) = &draft.error {
                                ui.colored_label(theme::ink().negative, error).on_hover_text(error);
                            }
                        });
                        cell(&mut row, &mut |_| {});
                        cell(&mut row, &mut |_| {});
                        // YNAB 4 puts Done and Cancel together at the right end of the stripes,
                        // across the amount columns, so they get a strip of their own there.
                        cell(&mut row, &mut |ui| {
                            let cell_rect = ui.max_rect();
                            let strip = egui::Rect::from_min_max(
                                egui::pos2(grid_rect.max.x - 190.0, cell_rect.min.y),
                                egui::pos2(cell_rect.max.x - 2.0, cell_rect.max.y),
                            );
                            let mut ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(strip)
                                    .layout(Layout::right_to_left(Align::Center)),
                            );
                            ui.set_clip_rect(egui::Rect::from_x_y_ranges(strip.x_range(), ui.clip_rect().y_range()));
                            ui.spacing_mut().item_spacing.x = 4.0;
                            cancel |= ui
                                .add(theme::cancel_button(tr("Cancel")).icon(theme::GlassIcon::Dismiss).min_size(Vec2::new(0.0, 20.0)))
                                .clicked();
                            if ui.add_enabled(unchanged, theme::done_button(tr("Done")).min_size(Vec2::new(0.0, 20.0))).clicked() {
                                let moved = draft
                                    .transfer_to
                                    .clone()
                                    .filter(|to| r.transfer_account_id.as_ref() != Some(to));
                                match draft.changes(f, d.today) {
                                    Ok(changes) if changes == TransactionChanges::default() && moved.is_none() => cancel = true,
                                    Ok(changes) => {
                                        if let Some(to) = moved {
                                            actions.push(Action::ChangeTransferAccount(r.id.clone(), to));
                                        }
                                        if changes != TransactionChanges::default() {
                                            actions.push(Action::EditTransaction(r.id.clone(), changes));
                                        }
                                    }
                                    Err(error) => draft.error = Some(error),
                                }
                            }
                        });
                        if cancel {
                            st.edit = None;
                        }
                    }
                    Line::Split(_, j) => {
                        let original = if editing {
                            st.edit.as_ref().and_then(|draft| draft.splits.get(*j))
                                .and_then(|line| line.id.as_ref())
                                .and_then(|id| r.splits.iter().find(|line| &line.id == id))
                        } else {
                            r.splits.get(*j)
                        };
                        let removable = editing && r.cleared != ClearedState::Reconciled
                            && original.is_none_or(|line| !line.is_transfer)
                            && st.edit.as_ref().is_some_and(|draft| draft.splits.len() > 2);
                        let mut remove = false;
                        let original_amount = original.map_or(Money::ZERO, |line| line.amount);
                        let draft = st.edit.as_mut().filter(|_| editing && original.is_none_or(|line| !line.is_transfer)).and_then(|draft| draft.splits.get_mut(*j));
                        for _ in 0..(5 + usize::from(show_account)) {
                            cell(&mut row, &mut |_| {});
                        }
                        if let Some(draft) = draft {
                            if show_category {
                                cell(&mut row, &mut |ui| {
                                    let label = d.choices.iter().find(|choice| Some(&choice.id) == draft.category.as_ref())
                                        .map_or_else(|| original.map_or("", |line| line.category.as_str()), |choice| choice.label.as_str());
                                    let label = draft.category.as_deref().map_or_else(|| tr("Uncategorized").to_owned(), |id| category_choice(d.session, id, label));
                                    egui::ComboBox::from_id_salt("split_category").truncate().selected_text(label).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut draft.category, None, tr("Uncategorized"));
                                        for choice in d.choices {
                                            ui.selectable_value(&mut draft.category, Some(choice.id.clone()), category_choice(d.session, &choice.id, &choice.label));
                                        }
                                    });
                                });
                            }
                            cell(&mut row, &mut |ui| { inline_field(ui, &mut draft.memo, "Split memo"); });
                            cell(&mut row, &mut |ui| {
                                if r.cleared != ClearedState::Reconciled {
                                    inline_field(ui, &mut draft.amount, "Signed amount").on_hover_text(tr("Negative for outflow, positive for inflow"));
                                } else {
                                    amount_cell(ui, original_amount.is_negative().then_some(original_amount), true);
                                }
                            });
                            cell(&mut row, &mut |ui| {
                                if r.cleared == ClearedState::Reconciled {
                                    amount_cell(ui, (!original_amount.is_negative()).then_some(original_amount), true);
                                }
                            });
                        } else {
                            let s = original.expect("a displayed split line");
                            if show_category {
                                cell(&mut row, &mut |ui| {
                                    ui.add_space(14.0);
                                    ui.label(RichText::new(category_display(d.session, s.category_id.as_deref(), &s.category, r.date)).color(theme::ink().text_weak));
                                });
                            }
                            cell(&mut row, &mut |ui| {
                                ui.label(RichText::new(&s.memo).color(theme::ink().text_weak));
                            });
                            cell(&mut row, &mut |ui| {
                                amount_cell(ui, original_amount.is_negative().then_some(original_amount), true)
                            });
                            cell(&mut row, &mut |ui| {
                                amount_cell(ui, (!original_amount.is_negative()).then_some(original_amount), true)
                            });
                        }
                        cell(&mut row, &mut |ui| {
                            if removable {
                                remove = crate::access::named(ui.small_button("×"), tr("Remove split line"))
                                    .on_hover_text(tr("Remove split line"))
                                    .clicked();
                            }
                        });
                        if remove {
                            remove_split = Some(*j);
                        }
                    }
                    Line::Bank(_) | Line::Yours(_) => {
                        let m = r.matched.as_ref().expect("matched");
                        let (label, side) = match line {
                            Line::Bank(_) => (tr("Bank:"), &m.bank),
                            _ => (tr("Yours:"), &m.yours),
                        };
                        let weak = |t: &str| RichText::new(t).color(theme::ink().text_weak);
                        // "Bank:" and "Yours:" run across the tick and flag columns, so they are
                        // painted after both cells' backgrounds.
                        let mut left = 0.0;
                        cell(&mut row, &mut |ui| left = ui.max_rect().min.x);
                        cell(&mut row, &mut |ui| {
                            let p = egui::Painter::new(
                                ui.ctx().clone(),
                                ui.layer_id(),
                                ui.ctx().content_rect(),
                            );
                            p.text(
                                egui::pos2(left - 2.0, ui.max_rect().center().y),
                                egui::Align2::LEFT_CENTER,
                                label,
                                theme::bold_font(14.5),
                                theme::ink().text,
                            );
                        });
                        if show_account {
                            cell(&mut row, &mut |_| {});
                        }
                        cell(&mut row, &mut |ui| {
                            ui.label(weak(&f.date(side.date)));
                        });
                        cell(&mut row, &mut |ui| {
                            ui.label(weak(&side.payee));
                        });
                        cell(&mut row, &mut |_| {});
                        if show_category {
                        cell(&mut row, &mut |ui| {
                            ui.label(weak(&side.category));
                        });
                        }
                        cell(&mut row, &mut |ui| {
                            ui.label(weak(&side.memo));
                        });
                        cell(&mut row, &mut |_| {});
                        cell(&mut row, &mut |_| {});
                        cell(&mut row, &mut |_| {});
                    }
                }
                if let Line::Tx(_) = line {
                    let response = row.response();
                    if st.edit.is_none() && response.double_clicked() {
                        st.edit = Some(TransactionEdit::new(r, f));
                    }
                    // Right-clicking a row that isn't ticked ticks it alone, so the menu is
                    // about the row clicked.
                    if response.secondary_clicked() && !st.selected.contains(&r.id) {
                        st.selected.clear();
                        st.selected.insert(r.id.clone());
                    }
                    response.context_menu(|ui| {
                        if st.edit.is_none()
                            && st.selected.len() == 1
                            && st.selected.contains(&r.id)
                        {
                            if ui.button(tr("Edit Transaction…")).clicked() {
                                st.edit = Some(TransactionEdit::new(r, f));
                                ui.close();
                            }
                            ui.separator();
                        }
                        transactions_menu(ui, d, st, actions);
                    });
                }
            });
        });
    if add_category.get() {
        st.new_category = Some((None, String::new()));
    }
    if let Some((span, clip)) = edit_span.get() {
        let clip = egui::Rect::from_x_y_ranges(grid_rect.x_range(), clip.y_range());
        ui.painter().with_clip_rect(clip).rect_stroke(
            egui::Rect::from_x_y_ranges(grid_rect.x_range(), span),
            0,
            egui::Stroke::new(1.5, theme::entry_orange()),
            egui::StrokeKind::Inside,
        );
    }
    if let (Some(index), Some(draft)) = (remove_split, &mut st.edit) {
        draft.splits.remove(index);
        draft.error = None;
        ui.ctx().request_repaint();
    }
    if st.entry.as_ref().is_some_and(|e| !e.scheduled && !e.transfer) {
        aligned_entry(ui, d, st, &columns, actions);
    }
}

fn register_columns<'a>(mut table: TableBuilder<'a>, columns: &[Option<f32>]) -> TableBuilder<'a> {
    for width in columns.iter().flatten() {
        table = table.column(Column::exact(*width).clip(true));
    }
    table
}

fn aligned_entry(
    ui: &mut egui::Ui,
    d: &RegisterData,
    st: &mut RegisterState,
    columns: &[Option<f32>; 11],
    actions: &mut Vec<Action>,
) {
    // Enter and Escape belong to "Add Category" while it is open.
    let naming_category = st.new_category.is_some();
    let mut add_category = false;
    let Some(e) = &mut st.entry else { return };
    // YNAB 4: the new row on white, outlined in orange, its buttons on orange stripes below.
    let colour = theme::ink().surface;
    let top = ui.cursor().min.y;
    let table = TableBuilder::new(ui)
        .id_salt("new-transaction")
        .vscroll(false)
        .cell_layout(Layout::left_to_right(Align::Center));
    register_columns(table, columns).body(|mut body| {
        body.row(ROW, |mut row| {
            let mut cell = |render: &mut dyn FnMut(&mut egui::Ui)| {
                row.col(|ui| {
                    theme::fill_cell(ui, colour);
                    render(ui);
                });
            };
            cell(&mut |_| {});
            if columns[1].is_some() {
                cell(&mut |ui| entry_account(ui, e, d, ui.available_width()));
            }
            cell(&mut |_| {});
            cell(&mut |ui| {
                let field = date_field(ui, &mut e.date, d.formats, d.today);
                if std::mem::take(&mut e.focus_date) {
                    field.request_focus();
                }
            });
            cell(&mut |ui| {
                let field = payee_field(ui, &mut e.payee, d.payees, actions);
                complete_entry_payee(ui, e, d, &field);
            });
            cell(&mut |_| {});
            if columns[6].is_some() {
                cell(&mut |ui| add_category |= entry_category(ui, e, d, ui.available_width()));
            }
            cell(&mut |ui| {
                edit_field(ui, &mut e.memo, "Memo", 0.0);
            });
            cell(&mut |ui| {
                edit_field(ui, &mut e.outflow, "Outflow", 0.0);
            });
            cell(&mut |ui| {
                edit_field(ui, &mut e.inflow, "Inflow", 0.0);
            });
            cell(&mut |_| {});
        });
    });
    let stripes = ui.painter().add(egui::Shape::Noop);
    let frame = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let keyboard = !naming_category && !egui::Popup::is_any_open(ui.ctx());
                let small = Vec2::new(0.0, 20.0);
                let cancel = ui
                    .add(theme::cancel_button(tr("Cancel")).icon(theme::GlassIcon::Dismiss).min_size(small))
                    .clicked()
                    || keyboard
                        && ui
                            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                let save = ui
                    .add(theme::done_button(tr("Save")).min_size(small))
                    .clicked()
                    || keyboard && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let another = ui
                    .add(theme::done_button(tr("Save and add another")).min_size(small))
                    .clicked();
                if cancel {
                    return true;
                }
                if save || another {
                    match build(e, d, another) {
                        Ok(action) => actions.push(action),
                        Err(error) => e.error = Some(error),
                    }
                }
                if let Some(error) = &e.error {
                    ui.colored_label(theme::ink().negative, error);
                }
                false
            })
            .inner
        });
    let band = frame.response.rect;
    ui.painter().set(stripes, egui::Shape::Vec(theme::hatch_shapes(band)));
    let outline = egui::Rect::from_min_max(egui::pos2(band.min.x, top), band.max);
    ui.painter().rect_stroke(
        outline,
        0,
        egui::Stroke::new(1.5, theme::entry_orange()),
        egui::StrokeKind::Inside,
    );
    if frame.inner {
        st.entry = None;
    }
    if add_category {
        st.new_category = Some((None, String::new()));
    }
}

/// The row being entered, under the grid.
fn entry_row(
    ui: &mut egui::Ui,
    d: &RegisterData,
    st: &mut RegisterState,
    actions: &mut Vec<Action>,
) {
    let accounts = all_accounts(d.side);
    let open: Vec<&&AccountRow> = accounts.iter().filter(|a| !a.closed).collect();
    let naming_category = st.new_category.is_some();
    let mut add_category = false;
    let Some(e) = st.entry.as_mut() else { return };
    // A copy, so the form below can still change the entry.
    let editing_transfer = e.editing.clone().filter(|row| row.transfer);
    let editing_transfer = editing_transfer.as_ref();
    let mut close = false;
    egui::Frame::new()
        .fill(theme::accents(ui.ctx()).row_selection)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let name = |id: &Option<String>, none: &str| {
                    id.as_deref()
                        .and_then(|id| accounts.iter().find(|a| a.id == id))
                        .map_or(none.to_owned(), |a| a.name.clone())
                };
                if let Some(transfer) = editing_transfer {
                    ui.label(&transfer.account);
                } else if d.account.is_none() || e.transfer {
                    entry_account(ui, e, d, 130.0);
                }
                crate::mirror::date_edit(
                    ui,
                    egui::TextEdit::singleline(&mut e.date).desired_width(76.0),
                );
                if e.scheduled {
                    let label = e.frequency.as_ref().map_or_else(
                        || tr("Frequency…").to_owned(),
                        |f| tr(&ob_app::frequency_label(&f.to_string())).to_owned(),
                    );
                    egui::ComboBox::from_id_salt("entry-frequency")
                        .selected_text(label)
                        .width(130.0)
                        .show_ui(ui, |ui| {
                            for f in FREQUENCIES {
                                ui.selectable_value(
                                    &mut e.frequency,
                                    Some(f.clone()),
                                    tr(&ob_app::frequency_label(&f.to_string())),
                                );
                            }
                        });
                }
                if let Some(transfer) = editing_transfer {
                    ui.label(&transfer.payee);
                } else if e.transfer {
                    let label = name(&e.to_account_id, tr("To account…"));
                    egui::ComboBox::from_id_salt("entry-to")
                        .selected_text(label)
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for a in open.iter().filter(|a| Some(&a.id) != e.account_id.as_ref()) {
                                ui.selectable_value(
                                    &mut e.to_account_id,
                                    Some(a.id.clone()),
                                    &a.name,
                                );
                            }
                        });
                } else {
                    let payee = crate::mirror::text_edit(
                        ui,
                        egui::TextEdit::singleline(&mut e.payee)
                            .desired_width(150.0)
                            .hint_text(tr("Payee")),
                    );
                    complete_entry_payee(ui, e, d, &payee);
                }
                if let Some(transfer) = editing_transfer {
                    if !transfer.category.is_empty() {
                        ui.label(&transfer.category);
                    }
                } else {
                    add_category |= entry_category(ui, e, d, 190.0);
                }
                crate::mirror::text_edit(
                    ui,
                    egui::TextEdit::singleline(&mut e.memo)
                        .desired_width(120.0)
                        .hint_text(tr("Memo")),
                );
                crate::mirror::text_edit(
                    ui,
                    egui::TextEdit::singleline(&mut e.outflow)
                        .desired_width(70.0)
                        .hint_text(tr("Outflow")),
                );
                if !e.transfer && editing_transfer.is_none() {
                    crate::mirror::text_edit(
                        ui,
                        egui::TextEdit::singleline(&mut e.inflow)
                            .desired_width(70.0)
                            .hint_text(tr("Inflow")),
                    );
                }
                if ui.add(theme::compact_primary_button(ui, tr("Save"))).clicked()
                    || !naming_category && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    match build(e, d, false) {
                        Ok(a) => {
                            actions.push(a);
                            close = true;
                        }
                        Err(msg) => e.error = Some(msg),
                    }
                }
                if ui.add(theme::compact_secondary_button(tr("Cancel"))).clicked()
                    || !naming_category && ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    close = true;
                }
                if let Some(err) = &e.error {
                    ui.colored_label(theme::ink().negative, err);
                }
            });
        });
    if close {
        st.entry = None;
    }
    if add_category {
        st.new_category = Some((None, String::new()));
    }
}

fn entry_account(ui: &mut egui::Ui, e: &mut Entry, d: &RegisterData, width: f32) {
    let accounts = all_accounts(d.side);
    let label = accounts
        .iter()
        .find(|a| Some(&a.id) == e.account_id.as_ref())
        .map_or_else(
            || {
                tr(if e.transfer {
                    "From account…"
                } else {
                    "Choose an account…"
                })
            },
            |a| a.name.as_str(),
        );
    egui::ComboBox::from_id_salt("entry-account")
        .selected_text(label)
        .width(width)
        .truncate()
        .show_ui(ui, |ui| {
            for a in accounts.iter().filter(|a| !a.closed) {
                ui.selectable_value(&mut e.account_id, Some(a.id.clone()), &a.name);
            }
        });
}

/// Returns whether "Add Category" was pressed.
fn entry_category(ui: &mut egui::Ui, e: &mut Entry, d: &RegisterData, width: f32) -> bool {
    let label = e
        .category_id
        .as_deref()
        .and_then(|id| d.choices.iter().find(|c| c.id == id))
        .map_or_else(
            || tr("Category…").to_owned(),
            |c| category_choice(d.session, &c.id, &c.label),
        );
    egui::ComboBox::from_id_salt("entry-category")
        .selected_text(label)
        .width(width)
        .truncate()
        .height(f32::INFINITY)
        .show_ui(ui, |ui| {
            category_list(ui, |ui| {
                ui.selectable_value(&mut e.category_id, None, tr("(none)"));
                for c in d.choices {
                    ui.selectable_value(
                        &mut e.category_id,
                        Some(c.id.clone()),
                        category_choice(d.session, &c.id, &c.label),
                    );
                }
            })
        })
        .inner
        .unwrap_or(false)
}

/// YNAB 4's category list: "Budget Categories" across the top, the choices scrolling under it
/// and "Add Category" across the bottom. Returns whether that was pressed.
fn category_list(ui: &mut egui::Ui, choices: impl FnOnce(&mut egui::Ui)) -> bool {
    theme::list_header(ui, tr("Budget Categories"));
    egui::ScrollArea::vertical().max_height(220.0).show(ui, choices);
    theme::list_footer(ui, |ui| {
        let add = theme::compact_secondary_button(tr("Add Category"))
            .icon(theme::GlassIcon::Plus)
            .min_size(Vec2::new(0.0, 20.0));
        let clicked = ui.add(add).clicked();
        if clicked {
            ui.close();
        }
        clicked
    })
}

/// "Add Category" from a category list: a group and a name.
fn new_category_window(
    ctx: &egui::Context,
    d: &RegisterData,
    st: &mut RegisterState,
    actions: &mut Vec<Action>,
) {
    let Some((master, name)) = st.new_category.as_mut() else {
        return;
    };
    let budget = d.session.budget_month(d.today.month_of());
    let groups: Vec<_> = budget
        .groups
        .iter()
        .filter(|group| !group.id.starts_with("MasterCategory/__"))
        .collect();
    let mut done = false;
    let modal = theme::modal(ctx, egui::Id::unique("register-new-category")).show(ctx, |ui| {
        ui.set_width(300.0);
        theme::overlay_heading(ui, tr("Add Category"));
        let chosen = groups.iter().find(|group| Some(&group.id) == master.as_ref());
        egui::ComboBox::from_id_salt("register-new-category-group")
            .selected_text(chosen.map_or_else(
                || tr("Master category").to_owned(),
                |group| ui_text(category_name(&group.id, &group.name)),
            ))
            .width(300.0)
            .truncate()
            .show_ui(ui, |ui| {
                for group in &groups {
                    ui.selectable_value(
                        master,
                        Some(group.id.clone()),
                        ui_text(category_name(&group.id, &group.name)),
                    );
                }
            });
        ui.add_space(8.0);
        let input = crate::mirror::text_edit(
            ui,
            egui::TextEdit::singleline(name)
                .hint_text(tr("Name"))
                .desired_width(f32::INFINITY),
        );
        let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        theme::dialog_footer(ui, |ui| {
            let ready = master.is_some() && !name.trim().is_empty();
            let add = ui.add_enabled(ready, theme::done_button(tr("Add")));
            if add.clicked() || (enter && ready) {
                if let Some(master) = master.clone() {
                    actions.push(Action::AddCategory(master, name.trim().to_owned()));
                    done = true;
                }
            }
            if ui.add(theme::cancel_button(tr("Cancel"))).clicked() {
                done = true;
            }
        });
    });
    if done || modal.should_close() {
        st.new_category = None;
    }
}

fn complete_entry_payee(
    ui: &mut egui::Ui,
    e: &mut Entry,
    d: &RegisterData,
    payee: &egui::Response,
) {
    if payee.has_focus() && !e.payee.is_empty() {
        let q = e.payee.to_lowercase();
        if let Some(m) = d
            .payees
            .iter()
            .find(|p| p.to_lowercase().starts_with(&q) && p.to_lowercase() != q)
        {
            payee.clone().on_hover_text(format!("Tab: {m}"));
            if ui.input(|i| i.key_pressed(egui::Key::Tab)) {
                e.payee = m.clone();
            }
        }
    }
    // Like YNAB 4: leaving a known payee fills in its last category, amount
    // and memo, where nothing has been entered yet.
    if payee.lost_focus() {
        if let Some(a) = d.autofills.get(&e.payee.trim().to_lowercase()) {
            let fill = d.autocomplete;
            if fill.category && e.category_id.is_none() {
                e.category_id = a.category_id.clone();
            }
            if fill.amount
                && e.outflow.trim().is_empty()
                && e.inflow.trim().is_empty()
                && !a.amount.is_zero()
            {
                let text = if a.amount.is_negative() {
                    (-a.amount).to_string()
                } else {
                    a.amount.to_string()
                };
                if a.amount.is_negative() {
                    e.outflow = text;
                } else {
                    e.inflow = text;
                }
            }
            if fill.memo && e.memo.trim().is_empty() {
                if let Some(m) = &a.memo {
                    e.memo = m.clone();
                }
            }
        }
    }
}

/// The changes to a scheduled transaction: only what differs from how it was.
fn edit_scheduled(
    e: &Entry,
    old: &ScheduledRow,
    date: Date,
    memo: Option<String>,
    parse: impl Fn(&str) -> Result<Money, String>,
) -> Result<Action, String> {
    let amount = parse(&e.inflow)? - parse(&e.outflow)?;
    if old.transfer && !amount.is_negative() {
        return Err(tr("Enter the amount to transfer as an outflow.").into());
    }
    if amount.is_zero() {
        return Err(tr("Enter an outflow or an inflow.").into());
    }
    let payee = e.payee.trim();
    let changes = ob_format::ScheduledChanges {
        date: (date != old.next).then_some(date),
        amount: (amount != old.amount).then_some(amount),
        payee: (!old.transfer && payee != old.payee.trim()).then(|| {
            if payee.is_empty() {
                PayeeRef::None
            } else {
                PayeeRef::Name(payee.to_owned())
            }
        }),
        category_id: (!old.transfer && e.category_id != old.category_id)
            .then(|| e.category_id.clone()),
        memo: (memo.as_deref().unwrap_or("") != old.memo.trim()).then_some(memo),
        frequency: (e.frequency != old.frequency)
            .then(|| e.frequency.clone())
            .flatten(),
        splits: None,
    };
    Ok(Action::EditScheduled(old.id.clone(), changes))
}

fn build(e: &Entry, d: &RegisterData, add_another: bool) -> Result<Action, String> {
    let date = d
        .formats
        .parse_date(&e.date, d.today)
        .ok_or_else(|| crate::locale::message("The date should look like {0}.", &[&d.formats.date(d.today)]))?;
    let parse = |s: &str| -> Result<Money, String> {
        let s = s.trim().replace(',', "");
        if s.is_empty() {
            Ok(Money::ZERO)
        } else {
            s.parse().map_err(|_| tr("Enter a valid amount.").to_owned())
        }
    };
    let memo = Some(e.memo.trim().to_owned()).filter(|m| !m.is_empty());
    if let Some(old) = &e.editing {
        return edit_scheduled(e, old, date, memo, parse);
    }
    let account_id = e.account_id.clone().ok_or(tr("Pick an account."))?;
    let frequency = if e.scheduled {
        Some(e.frequency.clone().ok_or(tr("Choose how often it repeats."))?)
    } else {
        None
    };
    if e.transfer {
        let to = e
            .to_account_id
            .clone()
            .ok_or(tr("Pick the account to transfer to."))?;
        let amount = parse(&e.outflow)?;
        if !amount.is_positive() {
            return Err(tr("Enter the amount to transfer as an outflow.").into());
        }
        if let Some(frequency) = frequency {
            return Ok(Action::AddScheduledTransfer(NewScheduledTransfer {
                from_account_id: account_id,
                to_account_id: to,
                date,
                amount,
                category_id: e.category_id.clone(),
                memo,
                frequency,
            }));
        }
        return Ok(Action::AddTransfer(NewTransfer {
            from_account_id: account_id,
            to_account_id: to,
            date,
            amount,
            category_id: e.category_id.clone(),
            memo,
            cleared: false,
        }));
    }
    let amount = parse(&e.inflow)? - parse(&e.outflow)?;
    if amount.is_zero() {
        return Err(tr("Enter an outflow or an inflow.").into());
    }
    let payee = e.payee.trim();
    let payee = if payee.is_empty() {
        PayeeRef::None
    } else {
        PayeeRef::Name(payee.to_owned())
    };
    if let Some(frequency) = frequency {
        return Ok(Action::AddScheduled(NewScheduled {
            account_id,
            date,
            amount,
            payee,
            category_id: e.category_id.clone(),
            memo,
            frequency,
            splits: vec![],
        }));
    }
    Ok(Action::Add(
        NewTransaction {
            account_id,
            date,
            amount,
            payee,
            category_id: e.category_id.clone(),
            memo,
            cleared: false,
            splits: vec![],
        },
        add_another,
    ))
}

/// [Scheduled Transactions]   Cleared Balance + Uncleared Transactions = Working Balance   [Reconcile Account]
fn balance_bar(
    ui: &mut egui::Ui,
    d: &RegisterData,
    this: Option<&AccountRow>,
    accounts: &[&AccountRow],
    st: &mut RegisterState,
) {
    let f = d.formats;
    let (cleared, uncleared, working) = match this {
        Some(a) => (a.cleared, a.uncleared, a.working),
        None => accounts
            .iter()
            .filter(|a| !a.closed)
            .fold((Money::ZERO, Money::ZERO, Money::ZERO), |acc, a| {
                (acc.0 + a.cleared, acc.1 + a.uncleared, acc.2 + a.working)
            }),
    };
    let h = 58.0;
    let width = ui.available_width();
    let (bar, _) = ui.allocate_exact_size(Vec2::new(width, h), egui::Sense::hover());

    // Scheduled Transactions, on the left.
    let sched = egui::Rect::from_min_size(bar.min, Vec2::new(190.0, h));
    let resp = ui.interact(
        sched,
        ui.scope_id().with("sched-button"),
        egui::Sense::click(),
    );
    big_button(ui, sched, &resp, st.show_scheduled);
    let p = ui.painter();
    theme::paint_icon(
        p,
        egui::Rect::from_center_size(
            sched.left_center() + Vec2::new(26.0, 0.0),
            Vec2::splat(26.0),
        ),
        Icon::Calendar,
        theme::ink().text,
    );
    if !d.scheduled.is_empty() {
        let c = sched.left_center() + Vec2::new(36.0, 10.0);
        p.circle_filled(c, 8.0, theme::ink().header);
        p.text(
            c,
            egui::Align2::CENTER_CENTER,
            d.scheduled.len().to_string(),
            egui::FontId::proportional(11.0),
            theme::ink().header_text,
        );
    }
    let label = p.layout(
        tr("Scheduled Transactions").to_owned(),
        egui::FontId::proportional(15.0),
        theme::ink().text,
        sched.width() - 58.0,
    );
    p.galley(
        sched.left_center() + Vec2::new(50.0, -label.size().y / 2.0),
        label,
        theme::ink().text,
    );
    crate::access::toggle(&resp, tr("Scheduled Transactions"), st.show_scheduled);
    if resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        st.show_scheduled = !st.show_scheduled;
    }

    // Reconcile Account, on the right (one account only).
    let right: f32;
    if let Some(a) = this {
        let rec = egui::Rect::from_min_max(egui::pos2(bar.max.x - 120.0, bar.min.y), bar.max);
        let resp = ui.interact(
            rec,
            ui.scope_id().with("reconcile-button"),
            egui::Sense::click(),
        );
        big_button(ui, rec, &resp, false);
        let label = ui.painter().layout(
            tr("Reconcile Account").to_owned(),
            egui::FontId::proportional(15.0),
            theme::ink().text,
            rec.width() - 12.0,
        );
        ui.painter()
            .galley(rec.center() - label.size() / 2.0, label, theme::ink().text);
        crate::access::button(&resp, tr("Reconcile Account"));
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            st.reconcile = Some(ReconcileForm {
                account_id: a.id.clone(),
                date: f.date(d.today),
                balance: a.cleared.to_string(),
                error: None,
            });
        }
        right = rec.min.x - 10.0;
    } else {
        // YNAB 4 keeps the button in All Accounts, greyed out.
        let rec = egui::Rect::from_min_max(egui::pos2(bar.max.x - 120.0, bar.min.y), bar.max);
        let resp = ui.interact(rec, ui.scope_id().with("reconcile-button"), egui::Sense::hover());
        big_button(ui, rec, &resp, false);
        let label = ui.painter().layout(
            tr("Reconcile Account").to_owned(),
            egui::FontId::proportional(15.0),
            theme::ink().muted,
            rec.width() - 12.0,
        );
        ui.painter().galley(rec.center() - label.size() / 2.0, label, theme::ink().muted);
        crate::access::text(&resp, tr("Reconcile Account"));
        right = rec.min.x - 10.0;
    }

    // Cleared Balance + Uncleared Transactions = Working Balance, in a white box.
    let box_w = 540.0_f32.min(right - sched.max.x - 10.0);
    let bx = egui::Rect::from_min_max(
        egui::pos2(right - box_w, bar.min.y),
        egui::pos2(right, bar.max.y),
    );
    let p = ui.painter();
    p.rect_filled(bx, 4, theme::ink().surface);
    p.rect_stroke(
        bx,
        4,
        egui::Stroke::new(1.0, theme::ink().frame_edge.lerp_to_gamma(egui::Color32::BLACK, 0.3)),
        egui::StrokeKind::Inside,
    );
    let cols = [
        (tr("Cleared Balance"), Some(cleared)),
        ("+", None),
        (tr("Uncleared Transactions"), Some(uncleared)),
        ("=", None),
        (tr("Working Balance"), Some(working)),
    ];
    let weights = [0.28, 0.06, 0.32, 0.06, 0.28];
    let mut x = bx.min.x;
    for ((title, m), w) in cols.iter().zip(weights) {
        let cw = bx.width() * w;
        let cx = x + cw / 2.0;
        match m {
            Some(m) => {
                let cell = egui::Rect::from_center_size(
                    egui::pos2(cx, bx.center().y),
                    Vec2::new(cw, bx.height()),
                );
                let resp = ui.interact(
                    cell,
                    ui.scope_id().with(("balance-box", *title)),
                    egui::Sense::hover(),
                );
                crate::access::text(
                    &resp,
                    &format!("{}: {}", crate::access::words(title), f.money(*m)),
                );
                p.text(
                    egui::pos2(cx, bx.min.y + 16.0),
                    egui::Align2::CENTER_CENTER,
                    *title,
                    egui::FontId::proportional(14.0),
                    theme::ink().text,
                );
                p.text(
                    egui::pos2(cx, bx.min.y + 39.0),
                    egui::Align2::CENTER_CENTER,
                    f.money(*m),
                    theme::bold_font(19.0),
                    if m.is_negative() {
                        theme::ink().negative
                    } else {
                        theme::ink().text
                    },
                );
            }
            None => {
                p.text(
                    egui::pos2(cx, bx.center().y),
                    egui::Align2::CENTER_CENTER,
                    *title,
                    // YNAB 4's + and = are big and heavy.
                    theme::bold_font(30.0),
                    theme::ink().text,
                );
            }
        }
        x += cw;
    }
}

/// A large grey button face, like YNAB 4's tr("Scheduled Transactions") and tr("Reconcile Account").
fn big_button(ui: &egui::Ui, rect: egui::Rect, resp: &egui::Response, on: bool) {
    let p = ui.painter();
    let ink = theme::ink();
    // YNAB 4's glass face, pressed darker while its pane is open.
    let top = if on {
        theme::pressed()
    } else {
        theme::glass_top(resp.hovered(), ui.is_enabled())
    };
    theme::gloss(p, rect, 5, top, theme::Shade::Glass);
    p.rect_stroke(
        rect,
        5,
        egui::Stroke::new(1.0, ink.frame_edge.lerp_to_gamma(egui::Color32::BLACK, 0.3)),
        egui::StrokeKind::Inside,
    );
}

/// The scheduled transactions under the register.
fn scheduled_pane(
    ui: &mut egui::Ui,
    d: &RegisterData,
    st: &mut RegisterState,
    actions: &mut Vec<Action>,
) {
    let f = d.formats;
    theme::panel(ui.ctx()).show(ui, |ui| {
        ui.set_min_height((ui.available_height() - 14.0).max(0.0));
        ui.vertical_centered(|ui| {
            ui.label(theme::italic(tr("Scheduled Transactions")).size(17.0));
        });
        ui.spacing_mut().item_spacing.x = 0.0;
        let show_account = d.account.is_none();
        let entering = st.entry.as_ref().is_some_and(|e| e.scheduled);
        let sched_h = (ui.available_height() - 66.0 - if entering { 36.0 } else { 0.0 }).max(60.0);
        let mut t = TableBuilder::new(ui)
            .cell_margin(egui::Margin {
                top: 1,
                bottom: 2,
                ..Default::default()
            })
            .edge_margin([true, false])
            .id_salt(("scheduled", d.account))
            .sense(egui::Sense::click())
            .max_scroll_height(sched_h)
            .min_scrolled_height(sched_h.min(60.0))
            .auto_shrink([false, true])
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(26.0))
            .column(Column::exact(80.0))
            .column(Column::exact(110.0));
        if show_account {
            t = t.column(Column::initial(110.0).clip(true));
        }
        t.column(Column::initial(190.0).clip(true))
            .column(Column::initial(200.0).clip(true))
            .column(Column::remainder().clip(true))
            .column(Column::exact(84.0))
            .column(Column::exact(84.0))
            .header(ROW, |mut h| {
                let mut heads = vec!["", "Date", "Frequency"];
                if show_account {
                    heads.push("Account");
                }
                heads.extend(["Payee", "Category", "Memo", "Outflow", "Inflow"]);
                for s in heads {
                    h.col(|ui| {
                        theme::fill_cell(ui, theme::ink().header);
                        if s.is_empty() {
                            ui.add_space(4.0);
                            theme::icon(ui, Icon::Flag, 18.0, theme::ink().header_text);
                        } else {
                            ui.add_space(6.0);
                            ui.label(theme::bold(tr(s)).color(theme::ink().header_text));
                        }
                    });
                }
            })
            .body(|body| {
                body.rows(ROW, d.scheduled.len(), |mut row| {
                    let i = row.index();
                    let s = &d.scheduled[i];
                    let colour = if i.is_multiple_of(2) {
                        theme::ink().row_a
                    } else {
                        theme::ink().surface
                    };
                    let cell = |row: &mut egui_extras::TableRow, text: String, right: bool| {
                        row.col(|ui| {
                            theme::fill_cell(ui, colour);
                            if right {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add_space(6.0);
                                    ui.label(text);
                                });
                            } else {
                                ui.add_space(6.0);
                                ui.label(text);
                            }
                        });
                    };
                    row.col(|ui| {
                        theme::fill_cell(ui, colour);
                        ui.add_space(4.0);
                        let _ = theme::flag(ui, None);
                    });
                    cell(&mut row, f.date(s.next), false);
                    cell(&mut row, tr(&s.repeats).to_owned(), false);
                    if show_account {
                        cell(&mut row, crate::locale::ui_text(&s.account), false);
                    }
                    cell(&mut row, crate::locale::ui_text(&s.payee), false);
                    cell(
                        &mut row,
                        category_display(d.session, s.category_id.as_deref(), &s.category, s.next),
                        false,
                    );
                    cell(&mut row, crate::locale::ui_text(&s.memo), false);
                    let out = if s.amount.is_negative() {
                        f.amount(s.amount)
                    } else {
                        String::new()
                    };
                    let inn = if s.amount.is_negative() {
                        String::new()
                    } else {
                        f.amount(s.amount)
                    };
                    cell(&mut row, out, true);
                    cell(&mut row, inn, true);
                    let resp = row.response();
                    let edit = |st: &mut RegisterState| {
                        let (outflow, inflow) = if s.amount.is_negative() {
                            (f.amount(-s.amount), String::new())
                        } else {
                            (String::new(), f.amount(s.amount))
                        };
                        st.entry = Some(Entry {
                            scheduled: true,
                            frequency: s.frequency.clone(),
                            account_id: d.account.map(str::to_owned).or_else(|| {
                                all_accounts(d.side)
                                    .iter()
                                    .find(|a| a.name == s.account)
                                    .map(|a| a.id.clone())
                            }),
                            date: f.date(s.next),
                            payee: s.payee.clone(),
                            category_id: s.category_id.clone(),
                            memo: s.memo.clone(),
                            outflow,
                            inflow,
                            editing: Some(s.clone()),
                            ..Default::default()
                        });
                    };
                    if resp.double_clicked() {
                        edit(st);
                    }
                    resp.context_menu(|ui| {
                        let label = if s.transfer {
                            "Edit Scheduled Transfer"
                        } else {
                            "Edit Scheduled Transaction"
                        };
                        if ui.button(tr(label)).clicked() {
                            edit(st);
                            ui.close();
                        }
                        if ui.button(tr("Delete Scheduled Transaction")).clicked() {
                            actions.push(Action::DeleteScheduled(s.id.clone()));
                            ui.close();
                        }
                    });
                });
            });
        if st.entry.as_ref().is_some_and(|e| e.scheduled) {
            entry_row(ui, d, st, actions);
        }
        // Under the scheduled list YNAB 4 uses separate rounded buttons, a few points apart.
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if theme::add_tab(ui, tr("Schedule a new transaction"), Icon::Plus, 4).clicked() {
                st.entry = Some(Entry {
                    scheduled: true,
                    account_id: d.account.map(str::to_owned),
                    date: f.date(d.today),
                    ..Default::default()
                });
            }
            if theme::add_tab(ui, tr("Schedule a transfer"), Icon::Transfer, 4).clicked() {
                st.entry = Some(Entry {
                    scheduled: true,
                    transfer: true,
                    account_id: d.account.map(str::to_owned),
                    date: f.date(d.today),
                    ..Default::default()
                });
            }
        });
    });
}

fn category_path(session: &ob_app::Session, id: Option<&str>, fallback: &str) -> String {
    if let Some(id) = id.filter(|_| crate::locale::language() != crate::locale::Language::English) {
        for group in &session.budget().master_categories {
            if let Some(category) = group
                .subs()
                .iter()
                .find(|category| category.header.entity_id == id)
            {
                return ui_text(&format!(
                    "{}: {}",
                    category_name(&group.header.entity_id, &group.name),
                    category_name(id, &category.name)
                ));
            }
        }
    }
    ui_text(fallback)
}

pub(crate) fn category_choice(session: &ob_app::Session, id: &str, label: &str) -> String {
    match id {
        ob_model::ids::IMMEDIATE_INCOME | ob_model::ids::DEFERRED_INCOME => tr(label).to_owned(),
        _ => category_path(session, Some(id), label),
    }
}

fn category_display(
    session: &ob_app::Session,
    id: Option<&str>,
    label: &str,
    date: Date,
) -> String {
    let month = match id {
        Some(ob_model::ids::IMMEDIATE_INCOME) => date.month_of(),
        Some(ob_model::ids::DEFERRED_INCOME) => date.month_of().next(),
        _ => return category_path(session, id, label),
    };
    crate::locale::message("Income for {0}", &[crate::locale::month_name(month, false)])
}

fn inline_field(ui: &mut egui::Ui, value: &mut String, hint: &str) -> egui::Response {
    edit_field(ui, value, hint, 0.0)
}

fn edit_field(ui: &mut egui::Ui, value: &mut String, hint: &str, reserve: f32) -> egui::Response {
    let add = if hint == "Date" {
        crate::mirror::date_edit
    } else {
        crate::mirror::text_edit
    };
    add(
        ui,
        egui::TextEdit::singleline(value)
            .desired_width((ui.available_width() - 2.0 - reserve).max(1.0))
            .margin(egui::Margin::symmetric(2, 1))
            .hint_text(tr(hint)),
    )
}

fn date_field(ui: &mut egui::Ui, value: &mut String, formats: &Formats, today: Date) -> egui::Response {
    let field = edit_field(ui, value, "Date", 20.0);
    let button =
        theme::icon(ui, Icon::Calendar, 16.0, theme::ink().text).on_hover_text(tr("Choose date"));
    crate::access::button(&button, tr("Choose date"));
    calendar_popup(ui, &button, field.rect.union(button.rect), value, formats, today);
    field
}

/// A dialog's date: a field and YNAB 4's square calendar button beside it.
pub(crate) fn dialog_date_field(
    ui: &mut egui::Ui,
    value: &mut String,
    formats: &Formats,
    today: Date,
    width: f32,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let field = crate::mirror::date_edit(
            ui,
            egui::TextEdit::singleline(value).desired_width(width - 30.0),
        );
        let (rect, button) =
            ui.allocate_exact_size(Vec2::new(26.0, field.rect.height()), egui::Sense::click());
        theme::gloss(
            ui.painter(),
            rect,
            3,
            theme::glass_top(button.hovered(), true),
            theme::Shade::Glass,
        );
        ui.painter().rect_stroke(
            rect,
            3,
            egui::Stroke::new(1.0, theme::ink().frame_edge.lerp_to_gamma(egui::Color32::BLACK, 0.3)),
            egui::StrokeKind::Inside,
        );
        theme::paint_icon(ui.painter(), rect.shrink(4.0), Icon::Calendar, theme::ink().text);
        let button = button.on_hover_text(tr("Choose date"));
        crate::access::button(&button, tr("Choose date"));
        calendar_popup(ui, &button, field.rect.union(button.rect), value, formats, today);
        field
    })
    .inner
}

/// YNAB 4's date picker: glass arrows around the month, the weekdays on a pale blue band, and
/// the chosen day on dark grey.
fn calendar_popup(
    ui: &mut egui::Ui,
    button: &egui::Response,
    anchor: egui::Rect,
    value: &mut String,
    formats: &Formats,
    today: Date,
) {
    let selected = formats.parse_date(value, today).unwrap_or(today);
    let id = button.id.with("month");
    if button.clicked() {
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, selected.month_of()));
    }
    egui::Popup::menu(button)
        .anchor(anchor)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let mut month = ui
                .ctx()
                .data(|data| data.get_temp::<ob_model::Month>(id))
                .unwrap_or(selected.month_of());
            const CELL: Vec2 = Vec2::new(29.0, 23.0);
            let width = CELL.x * 7.0;
            ui.set_width(width);
            // The month, between two small glass arrows.
            let (head, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), egui::Sense::hover());
            for (back, x) in [(true, head.min.x), (false, head.max.x - 20.0)] {
                let r = egui::Rect::from_min_size(egui::pos2(x, head.min.y + 3.0), Vec2::new(20.0, 19.0));
                let resp = ui.interact(r, id.with(("arrow", back)), egui::Sense::click());
                let label = tr(if back { "Previous month" } else { "Next month" });
                crate::access::button(&resp, label);
                let p = ui.painter();
                theme::gloss(p, r, 3, theme::glass_top(resp.hovered(), true), theme::Shade::Glass);
                p.rect_stroke(
                    r,
                    3,
                    egui::Stroke::new(1.0, theme::ink().frame_edge.lerp_to_gamma(egui::Color32::BLACK, 0.3)),
                    egui::StrokeKind::Inside,
                );
                let c = r.center();
                let pts = if back != crate::mirror::active() {
                    vec![c + Vec2::new(-3.5, 0.0), c + Vec2::new(2.5, -4.5), c + Vec2::new(2.5, 4.5)]
                } else {
                    vec![c + Vec2::new(3.5, 0.0), c + Vec2::new(-2.5, -4.5), c + Vec2::new(-2.5, 4.5)]
                };
                p.add(egui::Shape::convex_polygon(pts, theme::ink().text, egui::Stroke::NONE));
                if resp.on_hover_text(label).clicked() {
                    month = month.first_day().add_months(if back { -1 } else { 1 }).month_of();
                }
            }
            ui.painter().text(
                head.center(),
                egui::Align2::CENTER_CENTER,
                crate::locale::month_year(month, false),
                theme::bold_font(14.0),
                theme::ink().text,
            );
            ui.ctx().data_mut(|data| data.insert_temp(id, month));
            ui.add_space(4.0);
            // The weekdays on a pale blue band.
            let (days, _) = ui.allocate_exact_size(Vec2::new(width, 20.0), egui::Sense::hover());
            ui.painter().rect_filled(
                days.expand2(Vec2::new(f32::from(ui.style().spacing.menu_margin.left), 0.0)),
                0,
                theme::ink().row_a,
            );
            for (i, day) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].iter().enumerate() {
                ui.painter().text(
                    egui::pos2(days.min.x + CELL.x * (i as f32 + 0.5), days.center().y),
                    egui::Align2::CENTER_CENTER,
                    tr(day),
                    egui::FontId::proportional(13.0),
                    theme::ink().text,
                );
            }
            ui.add_space(4.0);
            let first = month.first_day();
            let offset = (first.to_days() + 3).rem_euclid(7);
            let count = offset + i64::from(first.last_of_month());
            let weeks = (count + 6) / 7;
            let (grid, _) =
                ui.allocate_exact_size(Vec2::new(width, CELL.y * weeks as f32), egui::Sense::hover());
            for index in offset..count {
                let date = first.add_days(index - offset);
                let column = if crate::mirror::active() { 6 - index % 7 } else { index % 7 };
                let r = egui::Rect::from_min_size(
                    grid.min + Vec2::new(CELL.x * column as f32, CELL.y * (index / 7) as f32),
                    CELL,
                );
                let resp = ui.interact(r, id.with(("day", index)), egui::Sense::click());
                crate::access::button(&resp, &formats.date(date));
                let chosen = date == selected;
                let p = ui.painter();
                if chosen {
                    p.rect_filled(r.shrink(1.0), 2, egui::Color32::from_rgb(128, 128, 128));
                } else if resp.hovered() {
                    p.rect_filled(r.shrink(1.0), 2, theme::accents(ui.ctx()).row_selection);
                }
                p.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    date.day.to_string(),
                    if chosen { theme::bold_font(13.5) } else { egui::FontId::proportional(13.5) },
                    if chosen { egui::Color32::WHITE } else { theme::ink().text },
                );
                if resp.clicked() {
                    *value = formats.date(date);
                    ui.close();
                }
            }
        });
}

fn payee_field(
    ui: &mut egui::Ui,
    value: &mut String,
    payees: &[String],
    actions: &mut Vec<Action>,
) -> egui::Response {
    let field = edit_field(ui, value, "Payee", 23.0);
    let button = crate::access::named(ui.small_button("▾"), tr("Choose saved payee"))
        .on_hover_text(tr("Choose saved payee"));
    let id = button.id.with("search");
    if button.clicked() {
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, String::new()));
    }
    egui::Popup::menu(&button)
        .anchor(field.rect.union(button.rect))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            theme::list_header(ui, tr("Memorized Payees"));
            let mut search = ui
                .ctx()
                .data(|data| data.get_temp::<String>(id))
                .unwrap_or_default();
            crate::mirror::text_edit(
                ui,
                egui::TextEdit::singleline(&mut search)
                    .desired_width(180.0)
                    .hint_text(tr("Search payees")),
            );
            let query = search.trim().to_lowercase();
            ui.ctx().data_mut(|data| data.insert_temp(id, search));
            egui::ScrollArea::vertical()
                .max_height(190.0)
                .show(ui, |ui| {
                    for payee in payees
                        .iter()
                        .filter(|name| name.to_lowercase().contains(&query))
                    {
                        if ui.selectable_label(value == payee, payee).clicked() {
                            value.clone_from(payee);
                            ui.close();
                        }
                    }
                });
            // YNAB 4 closes the list with an "Edit Payees" button.
            theme::list_footer(ui, |ui| {
                let open = theme::compact_secondary_button(tr("Edit Payees"))
                    .min_size(Vec2::new(0.0, 20.0));
                if ui.add(open).clicked() {
                    let known = payees.iter().find(|p| *p == value).cloned();
                    actions.push(Action::OpenPayeeSettings(known));
                    ui.close();
                }
            });
        });
    field
}

#[derive(Clone)]
struct Calculator {
    value: String,
    operand: String,
    operation: Option<char>,
    error: Option<String>,
}

impl Calculator {
    fn finish(&mut self) {
        if let Some(operation) = self.operation {
            if self.operand.trim().is_empty() {
                self.error = Some("Enter a second amount.".into());
                return;
            }
            match calculate(&self.value, &self.operand, operation) {
                Ok(value) => {
                    self.value = value.to_string();
                    self.operation = None;
                    self.operand.clear();
                    self.error = None;
                }
                Err(error) => self.error = Some(error.into()),
            }
        }
    }

    fn press(&mut self, key: &str) {
        self.error = None;
        match key {
            "C" => {
                self.value.clear();
                self.operand.clear();
                self.operation = None;
            }
            "=" => self.finish(),
            "+" | "−" | "×" | "÷" => {
                if !self.operand.is_empty() {
                    self.finish();
                }
                if self.error.is_none() {
                    self.operation = key.chars().next();
                }
            }
            _ => {
                let current = if self.operation.is_some() {
                    &mut self.operand
                } else {
                    &mut self.value
                };
                match key {
                    "⌫" => {
                        current.pop();
                    }
                    "±" if current.starts_with('-') => {
                        current.remove(0);
                    }
                    "±" => current.insert(0, '-'),
                    "." if current.contains('.') => {}
                    _ => current.push_str(key),
                }
            }
        }
    }
}

fn calculate(value: &str, operand: &str, operation: char) -> Result<Money, &'static str> {
    let parse = |text: &str| {
        if text.trim().is_empty() {
            Ok(0)
        } else {
            text.trim()
                .parse::<Money>()
                .map(|money| i128::from(money.milli()))
                .map_err(|_| tr("Enter a valid amount."))
        }
    };
    let a = parse(value)?;
    let b = parse(operand)?;
    let result = match operation {
        '+' => a + b,
        '−' => a - b,
        '×' => (a * b + if (a < 0) != (b < 0) { -500 } else { 500 }) / 1000,
        '÷' if b != 0 => {
            let numerator = a * 1000;
            (numerator + numerator.signum() * (b.abs() / 2)) / b
        }
        _ => return Err("Cannot divide by zero."),
    };
    i64::try_from(result)
        .map(Money::from_milli)
        .map_err(|_| "Result is out of range.")
}

fn amount_field(ui: &mut egui::Ui, value: &mut String, opposite: &mut String, hint: &str) {
    let field = edit_field(ui, value, hint, 24.0);
    if field.changed() && !value.trim().is_empty() {
        opposite.clear();
    }
    let button = crate::access::named(ui.small_button("±"), tr("Calculate amount"))
        .on_hover_text(tr("Calculate amount"));
    let id = button.id.with("calculator");
    let initial = || Calculator {
        value: value.clone(),
        operand: String::new(),
        operation: None,
        error: None,
    };
    let mut calculator = if button.clicked() {
        initial()
    } else {
        ui.ctx()
            .data(|data| data.get_temp::<Calculator>(id))
            .unwrap_or_else(initial)
    };
    let shown = egui::Popup::menu(&button)
        .anchor(field.rect.union(button.rect))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.strong(tr("Calculator"));
            let display = if calculator.operation.is_some() {
                &mut calculator.operand
            } else {
                &mut calculator.value
            };
            crate::mirror::text_edit(
                ui,
                egui::TextEdit::singleline(display)
                    .frame(
                        egui::Frame::new()
                            .fill(theme::ink().surface)
                            .stroke(egui::Stroke::new(1.0, theme::ink().frame_edge)),
                    )
                    .align(egui::Align2::RIGHT_CENTER)
                    .desired_width(170.0)
                    .hint_text(tr("Amount")),
            );
            egui::Grid::new("calculator_keys").show(ui, |ui| {
                for keys in [
                    ["C", "±", "⌫", "÷"],
                    ["7", "8", "9", "×"],
                    ["4", "5", "6", "−"],
                    ["1", "2", "3", "+"],
                    ["0", ".", "=", ""],
                ] {
                    for key in keys.into_iter().filter(|key| !key.is_empty()) {
                        if ui
                            .add_sized(
                                [37.0, 24.0],
                                egui::Button::new(if key == "⌫" { "←" } else { key })
                                    .fill(theme::ink().row_a)
                                    .stroke(egui::Stroke::new(1.0, theme::ink().frame_edge)),
                            )
                            .clicked()
                        {
                            calculator.press(key);
                        }
                    }
                    ui.end_row();
                }
            });
            if let Some(error) = &calculator.error {
                ui.colored_label(theme::ink().negative, error);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui.add(theme::compact_primary_button(ui, tr("Use amount"))).clicked() {
                    calculator.finish();
                    match calculator.value.trim().parse::<Money>() {
                        Ok(result) if calculator.error.is_none() && !result.is_negative() => {
                            *value = result.to_string();
                            opposite.clear();
                            ui.close();
                        }
                        _ if calculator.error.is_none() => {
                            calculator.error = Some("Enter a nonnegative amount.".into())
                        }
                        _ => {}
                    }
                }
                if ui.add(theme::compact_secondary_button(tr("Cancel"))).clicked() {
                    ui.close();
                }
            });
        });
    if shown.is_some() {
        ui.ctx().data_mut(|data| data.insert_temp(id, calculator));
    }
}

fn reconcile_window(
    ctx: &egui::Context,
    d: &RegisterData,
    st: &mut RegisterState,
    actions: &mut Vec<Action>,
) {
    let Some(form) = st.reconcile.as_mut() else {
        return;
    };
    let mut done = false;
    // A modal, so the window behind dims as it does under YNAB 4's dialogs.
    let modal = theme::modal(ctx, egui::Id::unique("reconcile-account"))
        .show(ctx, |ui| {
            ui.set_width(380.0);
            theme::overlay_heading(ui, tr("Reconcile Account"));
            ui.label(tr("Enter the balance and date from your statement. Cleared transactions on or before that date are marked reconciled, and any difference is entered as an adjustment."));
            // YNAB 4 asks for the date, then the balance, each under a bold label.
            theme::overlay_rule(ui);
            let label = |ui: &mut egui::Ui, text: &str| {
                ui.label(theme::bold(text).size(14.0).color(theme::ink().text_weak));
            };
            label(ui, tr("What date do you want to reconcile against?"));
            dialog_date_field(ui, &mut form.date, d.formats, d.today, ui.available_width());
            ui.add_space(8.0);
            label(ui, tr("What is your account balance on that date?"));
            crate::mirror::text_edit(
                ui,
                egui::TextEdit::singleline(&mut form.balance).desired_width(f32::INFINITY),
            );
            if let Some(e) = &form.error {
                ui.colored_label(theme::ink().negative, e);
            }
            theme::dialog_footer(ui, |ui| {
                if ui.add(theme::primary_button(ui, tr("Reconcile"))).clicked() {
                    let date = d.formats.parse_date(&form.date, d.today);
                    let balance: Option<Money> = form.balance.trim().replace(',', "").parse().ok();
                    match (date, balance) {
                        (Some(date), Some(balance)) => {
                            actions.push(Action::Reconcile(form.account_id.clone(), date, balance));
                            done = true;
                        }
                        (None, _) => form.error = Some(tr("Enter a valid date.").into()),
                        (_, None) => form.error = Some(tr("Enter a valid amount.").into()),
                    }
                }
                if ui.add(theme::secondary_button(tr("Cancel"))).clicked() {
                    done = true;
                }
            });
        });
    if modal.should_close() || done {
        st.reconcile = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_and_adding_another_carries_only_account_and_date() {
        let mut state = RegisterState {
            grid_positioned: true,
            entry: Some(Entry {
                account_id: Some("checking".into()),
                date: "12/08/26".into(),
                payee: "Store".into(),
                category_id: Some("groceries".into()),
                memo: "Shopping".into(),
                outflow: "15.00".into(),
                ..Entry::default()
            }),
            ..RegisterState::default()
        };
        state.finish_entry(true);
        assert!(!state.grid_positioned);
        let next = state.entry.as_ref().unwrap();
        assert_eq!(next.account_id.as_deref(), Some("checking"));
        assert_eq!(next.date, "12/08/26");
        assert!(next.focus_date);
        assert!(next.payee.is_empty() && next.memo.is_empty());
        assert!(next.category_id.is_none());
        assert!(next.outflow.is_empty() && next.inflow.is_empty());
        state.grid_positioned = true;
        state.finish_entry(false);
        assert!(!state.grid_positioned);
        assert!(state.entry.is_none());
    }

    #[test]
    fn calculator_rounds_to_milliunits_and_rejects_division_by_zero() {
        assert_eq!(calculate("252.83", "3", '×').unwrap().milli(), 758490);
        assert_eq!(calculate("1", "6", '÷').unwrap().milli(), 167);
        assert_eq!(calculate("1", "0", '÷'), Err("Cannot divide by zero."));
        let mut keypad = Calculator {
            value: "252.83".into(),
            operand: String::new(),
            operation: None,
            error: None,
        };
        for key in ["×", "3", "="] {
            keypad.press(key);
        }
        assert_eq!(keypad.value, "758.49");
    }

    #[test]
    fn register_date_ranges_follow_calendar_boundaries() {
        let today = "2026-01-31".parse().unwrap();
        let last_month = DateRange::LastMonth.bounds(today).unwrap();
        assert_eq!(last_month.0.to_string(), "2025-12-01");
        assert_eq!(last_month.1.to_string(), "2026-01-01");
        let last_three = DateRange::LastThreeMonths.bounds(today).unwrap();
        assert_eq!(last_three.0.to_string(), "2025-11-01");
        assert_eq!(last_three.1.to_string(), "2026-02-01");
        let this_year = DateRange::ThisYear.bounds(today).unwrap();
        assert_eq!(this_year.0.to_string(), "2026-01-01");
        assert_eq!(this_year.1.to_string(), "2027-01-01");
        assert!(DateRange::All.bounds(today).is_none());
    }
}

/// YNAB 4's Edit Transactions menu for the ticked transactions, in the toolbar's
/// "Edit (N) Transactions" and when a row is right-clicked. Each item is greyed out when it
/// can't apply to any of them.
fn transactions_menu(
    ui: &mut egui::Ui,
    d: &RegisterData,
    st: &mut RegisterState,
    actions: &mut Vec<Action>,
) {
    ui.set_min_width(220.0);
    let sel: Vec<&RegisterRow> = d
        .rows
        .iter()
        .filter(|r| st.selected.contains(&r.id))
        .collect();
    if sel.is_empty() {
        return;
    }
    let ids = |keep: &dyn Fn(&RegisterRow) -> bool| -> Vec<String> {
        sel.iter()
            .filter(|r| keep(r))
            .map(|r| r.id.clone())
            .collect()
    };
    let item = |ui: &mut egui::Ui, enabled: bool, label: &str| -> bool {
        let clicked = ui.add_enabled(enabled, egui::Button::new(label)).clicked();
        if clicked {
            ui.close();
        }
        clicked
    };
    let reconciled = |r: &RegisterRow| r.cleared == ClearedState::Reconciled;

    let to_clear = ids(&|r| r.cleared == ClearedState::Uncleared);
    let to_unclear = ids(&|r| r.cleared == ClearedState::Cleared);
    if item(ui, !to_clear.is_empty(), tr("Mark as Cleared")) {
        actions.push(Action::SetCleared(to_clear, true));
    }
    if item(ui, !to_unclear.is_empty(), tr("Mark as Uncleared")) {
        actions.push(Action::SetCleared(to_unclear, false));
    }
    ui.separator();

    let waiting = ids(&|r| r.unapproved);
    if item(ui, !waiting.is_empty(), tr("Approve")) {
        actions.push(Action::ApproveMany(waiting.clone()));
    }
    if item(ui, !waiting.is_empty(), tr("Reject (Delete)")) {
        for id in &waiting {
            st.selected.remove(id);
        }
        actions.push(Action::DeleteMany(waiting));
    }
    ui.separator();

    let categorizable = ids(&|r| r.category_editable && r.splits.is_empty() && !reconciled(r));
    ui.add_enabled_ui(!categorizable.is_empty(), |ui| {
        ui.menu_button(tr("Categorize As"), |ui| {
            categorize_menu(ui, d, &categorizable, actions);
        });
    });
    ui.separator();

    let payees: std::collections::BTreeSet<&str> = sel.iter().map(|r| r.payee.as_str()).collect();
    let one_payee = (payees.len() == 1)
        .then(|| payees.iter().next().copied())
        .flatten()
        .filter(|p| !p.is_empty());
    let renamable = one_payee.filter(|_| sel.iter().all(|r| !r.is_transfer));
    if item(ui, renamable.is_some(), tr("Rename like payees…")) {
        if let Some(name) = renamable {
            st.rename_like = Some(RenameLike {
                from: name.to_owned(),
                operator: "Is",
                operand: name.to_owned(),
                name: name.to_owned(),
                error: None,
            });
        }
    }
    if item(ui, one_payee.is_some(), tr("Payee settings…")) {
        actions.push(Action::OpenPayeeSettings(one_payee.map(str::to_owned)));
    }
    ui.separator();

    let single = (sel.len() == 1).then(|| sel[0]);
    let recurring = single.filter(|r| r.splits.is_empty());
    if item(ui, recurring.is_some(), tr("Make recurring…")) {
        if let Some(r) = recurring {
            make_recurring(d, st, r);
        }
    }
    let schedulable = single.filter(|r| {
        r.date > d.today && !reconciled(r) && !r.splits.iter().any(|s| s.is_transfer)
    });
    let scheduler = ui
        .add_enabled(schedulable.is_some(), egui::Button::new(tr("Move to scheduler…")))
        .on_disabled_hover_text(tr("For one transaction dated in the future."));
    if scheduler.clicked() {
        ui.close();
        if let Some(r) = schedulable {
            actions.push(Action::MoveToScheduler(r.id.clone()));
        }
    }
    ui.separator();

    let movable = ids(&|r| !reconciled(r));
    ui.add_enabled_ui(!movable.is_empty(), |ui| {
        ui.menu_button(tr("Move to account"), |ui| {
            ui.set_min_width(170.0);
            for a in all_accounts(d.side).into_iter().filter(|a| !a.closed) {
                // As in YNAB 4, the account they are all in already isn't offered.
                if sel.iter().all(|r| r.account_id == a.id) {
                    continue;
                }
                if item(ui, true, &a.name) {
                    actions.push(Action::MoveToAccount(movable.clone(), a.id.clone()));
                }
            }
        });
    });
    ui.separator();

    let pair = (sel.len() == 2)
        .then(|| (sel[0], sel[1]))
        .filter(|(a, b)| {
            let unmatched = |r: &RegisterRow| r.matched.is_none() && !reconciled(r);
            a.account_id == b.account_id
                && a.amount == b.amount
                && unmatched(a)
                && unmatched(b)
                && a.imported != b.imported
        });
    let matching = ui
        .add_enabled(pair.is_some(), egui::Button::new(tr("Match")))
        .on_disabled_hover_text(tr(
            "Tick one imported transaction and one entered by hand, in the same account and for the same amount.",
        ));
    if matching.clicked() {
        ui.close();
        if let Some((a, b)) = pair {
            actions.push(Action::Match(a.id.clone(), b.id.clone()));
        }
    }
    let matched = single.filter(|r| r.matched.is_some() && !reconciled(r));
    if item(ui, matched.is_some(), tr("Unmatch")) {
        if let Some(r) = matched {
            actions.push(Action::Unmatch(r.id.clone()));
        }
    }
    ui.separator();

    if item(ui, true, tr("Delete")) {
        let all = ids(&|_| true);
        st.selected.clear();
        actions.push(Action::DeleteMany(all));
    }
}

/// Categorize As ▸ master category ▸ category, as in YNAB 4, with income first and
/// "(No Category)" last.
fn categorize_menu(ui: &mut egui::Ui, d: &RegisterData, ids: &[String], actions: &mut Vec<Action>) {
    ui.set_min_width(190.0);
    let mut pick = |ui: &mut egui::Ui, label: &str, category: Option<String>| {
        if ui.button(label).clicked() {
            actions.push(Action::Categorize(ids.to_vec(), category));
            ui.close();
        }
    };
    ui.menu_button(format!("{}:", tr("Income")), |ui| {
        ui.set_min_width(190.0);
        pick(ui, tr("Income for this month"), Some(ob_model::ids::IMMEDIATE_INCOME.into()));
        pick(ui, tr("Income for next month"), Some(ob_model::ids::DEFERRED_INCOME.into()));
    });
    for (m, subs) in d.session.budget().live_categories() {
        if subs.is_empty() {
            continue;
        }
        let master = category_name(&m.header.entity_id, &m.name);
        ui.menu_button(format!("{master}:"), |ui| {
            ui.set_min_width(190.0);
            for c in subs {
                pick(
                    ui,
                    category_name(&c.header.entity_id, &c.name),
                    Some(c.header.entity_id.clone()),
                );
            }
        });
    }
    pick(ui, tr("(No Category)"), None);
}

/// "Make recurring…": the scheduled pane opens with a new monthly schedule like this
/// transaction, due a month after it.
fn make_recurring(d: &RegisterData, st: &mut RegisterState, r: &RegisterRow) {
    let date = d.formats.date(r.date.add_months(1));
    let amount = if r.amount.is_negative() {
        -r.amount
    } else {
        r.amount
    };
    let entry = if r.is_transfer {
        // Scheduled transfers are entered as money leaving the first account.
        let (from, to) = if r.amount.is_negative() {
            (Some(r.account_id.clone()), r.transfer_account_id.clone())
        } else {
            (r.transfer_account_id.clone(), Some(r.account_id.clone()))
        };
        Entry {
            scheduled: true,
            transfer: true,
            frequency: Some(Frequency::Monthly),
            account_id: from,
            to_account_id: to,
            date,
            category_id: r.category_id.clone(),
            memo: r.memo.clone(),
            outflow: amount.to_string(),
            ..Default::default()
        }
    } else {
        Entry {
            scheduled: true,
            frequency: Some(Frequency::Monthly),
            account_id: Some(r.account_id.clone()),
            date,
            payee: r.payee.clone(),
            category_id: r.category_id.clone(),
            memo: r.memo.clone(),
            outflow: if r.amount.is_negative() {
                amount.to_string()
            } else {
                String::new()
            },
            inflow: if r.amount.is_negative() {
                String::new()
            } else {
                amount.to_string()
            },
            ..Default::default()
        }
    };
    st.entry = Some(entry);
    st.show_scheduled = true;
}

/// "Rename like payees": choose a rule (Is, Contains, Starts with, Ends with) and the name;
/// every payee the rule matches, and the ticked transactions' payee, become that payee.
fn rename_like_window(
    ctx: &egui::Context,
    d: &RegisterData,
    st: &mut RegisterState,
    actions: &mut Vec<Action>,
) {
    let Some(form) = st.rename_like.as_mut() else {
        return;
    };
    let mut close = false;
    theme::dim_behind(ctx);
    let shown = egui::Window::new(tr("Rename Like Payees"))
        .id(egui::Id::unique("rename-like-payees"))
        .frame(theme::overlay_frame(ctx))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
        ui.set_width(460.0);
        theme::overlay_heading(ui, tr("Rename Like Payees"));
        egui::Grid::new("rename-like-grid")
            .num_columns(2)
            .spacing([10.0, 10.0])
            .show(ui, |ui| {
                ui.label(tr("Rename payees that"));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("rename-like-operator")
                        .selected_text(rule_label(form.operator))
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for op in ob_format::RULE_OPERATORS {
                                ui.selectable_value(&mut form.operator, op, rule_label(op));
                            }
                        });
                    let text = crate::mirror::text_edit(
                        ui,
                        egui::TextEdit::singleline(&mut form.operand).desired_width(200.0),
                    );
                    crate::access::name(&text, rule_label(form.operator));
                });
                ui.end_row();
                ui.label(tr("Rename them to"));
                let name = crate::mirror::text_edit(
                    ui,
                    egui::TextEdit::singleline(&mut form.name).desired_width(330.0),
                );
                crate::access::name(&name, tr("Payee"));
                ui.end_row();
            });
        ui.add_space(8.0);
        let mut changed = d
            .session
            .payees_matching(&[(form.operator.to_owned(), form.operand.clone())], "");
        if !changed.iter().any(|n| *n == form.from) {
            changed.push(form.from.clone());
        }
        changed.retain(|n| !n.eq_ignore_ascii_case(form.name.trim()));
        if changed.is_empty() {
            ui.weak(tr("Only the rule is added; no payee changes name."));
        } else {
            ui.weak(message("Payees renamed: {0}", &[&changed.join(", ")]));
        }
        ui.weak(tr("Imported transactions named like this get this payee from now on."));
        if let Some(error) = &form.error {
            ui.colored_label(theme::ink().negative, error);
        }
        theme::dialog_footer(ui, |ui| {
            let ready = !form.name.trim().is_empty();
            if ui
                .add_enabled(ready, theme::primary_button(ui, tr("Rename")))
                .clicked()
            {
                match d
                    .session
                    .payee_settings()
                    .into_iter()
                    .find(|p| !p.transfer && p.name == form.from)
                {
                    Some(p) => actions.push(Action::RenameLikePayees(
                        p.id,
                        form.operator.to_owned(),
                        form.operand.trim().to_owned(),
                        form.name.trim().to_owned(),
                    )),
                    None => form.error = Some(tr("That payee no longer exists.").to_owned()),
                }
            }
            if ui.add(theme::secondary_button(tr("Cancel"))).clicked() {
                close = true;
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
    });
    theme::raise(ctx, &shown);
    if close {
        st.rename_like = None;
    }
}

fn rule_label(operator: &str) -> &'static str {
    match operator {
        "Is" => tr("Is"),
        "StartsWith" => tr("Starts with"),
        "EndsWith" => tr("Ends with"),
        _ => tr("Contains"),
    }
}
