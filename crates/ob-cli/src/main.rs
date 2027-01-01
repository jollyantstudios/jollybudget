//! `jb-cli`: read and edit YNAB 4 budgets from the command line.

//! Command routing lives here. Name and ID lookup is shared by edit commands,
//! report output is handled in `reports`, and `sync` manages provider operations.
//! Direct edits go through the same package editor as the desktop. Read and
//! preview operations can inspect a package without publishing a diff.

mod reports;
mod resolve;
mod sync;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use ob_engine::{UNCATEGORIZED, account_balances, compute_months, latest_data_month};
use ob_format::{
    Editor, NewAccount, NewScheduled, NewScheduledTransfer, NewSplit, NewTransaction, NewTransfer,
    PayeeRef, ScheduledChanges, TransactionChanges,
};
use ob_model::{AccountType, Budget, Date, Frequency, Money, Month, OverspendingHandling, ids};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;

/// Writes a line to stdout, returning the error instead of panicking (e.g. when piped into `head`).
macro_rules! out {
    ($($arg:tt)*) => {
        writeln!(std::io::stdout().lock(), $($arg)*)?
    };
}

#[derive(Parser)]
#[command(
    name = "jb-cli",
    version,
    about = "Read and edit YNAB 4 budgets (.ynab4)",
    after_help = "Edits are saved the way a second YNAB 4 install would save them: as this computer's own\n\
                  device, in a new diff file. Close the budget in YNAB 4 before editing it; YNAB 4 reads the\n\
                  changes the next time it opens the budget. Use --dry-run to see a diff without writing it."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum QuickBudgetPreset {
    LastMonthAllocation,
    LastMonthNetSpending,
}

#[derive(Subcommand)]
enum Command {
    /// Read the bundled English user guide.
    Guide,
    /// Create a new .ynab4 budget package.
    NewBudget {
        destination: PathBuf,
        #[arg(long)]
        locale: Option<String>,
    },
    /// Back up a budget to a new ZIP file.
    Backup {
        budget: PathBuf,
        destination: PathBuf,
    },
    /// Restore a budget ZIP into an existing directory.
    Restore {
        archive: PathBuf,
        directory: PathBuf,
    },
    /// Sync with the phone after choosing Start pairing on its Wi-Fi Sync screen.
    WifiSync {
        budget: PathBuf,
        phone_ip: std::net::Ipv4Addr,
    },
    /// Manage Dropbox and Google Drive budgets.
    Cloud {
        #[command(subcommand)]
        command: sync::CloudCommand,
    },
    /// Move a budgeted amount between categories in the same month.
    MoveMoney {
        budget: PathBuf,
        #[arg(long)]
        month: Month,
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        amount: Money,
        #[arg(long)]
        dry_run: bool,
    },
    /// Cover a category's shortfall from another category's available balance.
    CoverOverspending {
        budget: PathBuf,
        #[arg(long)]
        month: Month,
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Set a category's allocation from the previous month's budget or net spending.
    QuickBudget {
        budget: PathBuf,
        #[arg(long)]
        month: Month,
        #[arg(long)]
        category: String,
        #[arg(long, value_enum)]
        preset: QuickBudgetPreset,
        #[arg(long)]
        dry_run: bool,
    },
    /// Export a budget report as JSON or CSV.
    Report {
        budget: PathBuf,
        #[arg(value_enum)]
        kind: reports::ReportKind,
        #[arg(long, value_enum, default_value = "json")]
        format: reports::ReportFormat,
        /// Use one of the desktop report timeframes.
        #[arg(long, value_enum, conflicts_with_all = ["from", "to"])]
        timeframe: Option<reports::ReportTimeframe>,
        #[arg(long)]
        from: Option<Month>,
        #[arg(long)]
        to: Option<Month>,
        /// Account name or ID, or one of all, on-budget, off-budget.
        #[arg(long, default_value = "all")]
        account: String,
        /// Exclude a master category by name or ID. Repeat to exclude more.
        #[arg(long)]
        exclude_master: Vec<String>,
        /// Exclude a payee by the name shown in the report. Repeat to exclude more.
        #[arg(long)]
        exclude_payee: Vec<String>,
    },
    /// Devices, knowledge, what was merged, and entity counts.
    Info { budget: PathBuf },
    /// Cleared, uncleared and working balance per account.
    Accounts { budget: PathBuf },
    /// The monthly budget: header figures and category balances.
    Budget {
        budget: PathBuf,
        /// Month to show, e.g. 2016-09. Defaults to the last month with data.
        #[arg(long)]
        month: Option<Month>,
        /// Also list categories with nothing budgeted, spent or carried.
        #[arg(long)]
        all: bool,
    },
    /// The merged budget as JSON, shaped like Budget.yfull.
    Dump { budget: PathBuf },
    /// Transactions with their IDs, newest first.
    Transactions {
        budget: PathBuf,
        /// Only this account (name or ID).
        #[arg(long)]
        account: Option<String>,
        /// Only this month, e.g. 2016-09.
        #[arg(long)]
        month: Option<Month>,
        /// Include deleted transactions.
        #[arg(long)]
        deleted: bool,
    },
    /// Scheduled transactions and the dates they fall due.
    Scheduled {
        budget: PathBuf,
        /// List due dates through this date (default: a month from today).
        #[arg(long)]
        through: Option<Date>,
    },
    /// Set the amount budgeted for a category in a month.
    SetBudget {
        budget: PathBuf,
        #[arg(long)]
        month: Month,
        /// "Master: Category", a category name or ID.
        #[arg(long)]
        category: String,
        #[arg(long, allow_hyphen_values = true)]
        amount: Money,
        #[arg(long)]
        dry_run: bool,
    },
    /// Turn a category's overspending arrow on or off from a month on.
    SetArrow {
        budget: PathBuf,
        #[arg(long)]
        month: Month,
        #[arg(long)]
        category: String,
        /// on: carry overspending in the category; off: take it from next month's Available;
        /// inherit: same as the month before.
        #[arg(value_parser = ["on", "off", "inherit"])]
        mode: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Add a transaction (not a transfer or split).
    AddTransaction {
        budget: PathBuf,
        /// Account name or ID.
        #[arg(long)]
        account: String,
        #[arg(long)]
        date: Date,
        /// Negative for money out, e.g. -12.50.
        #[arg(long, allow_hyphen_values = true)]
        amount: Money,
        /// Existing payee name (any case) or a new one.
        #[arg(long)]
        payee: Option<String>,
        /// "Master: Category", a category name or ID, "income" (this month) or "income:next-month".
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        memo: Option<String>,
        /// Red, Orange, Yellow, Green, Blue or Purple. An empty value clears it.
        #[arg(long)]
        flag: Option<String>,
        /// Check number. An empty value clears it.
        #[arg(long)]
        check_number: Option<String>,
        #[arg(long)]
        cleared: bool,
        /// A split line, "AMOUNT|CATEGORY" or "AMOUNT|CATEGORY|MEMO"; repeat for each line.
        /// The lines must add up to --amount, and --category must be left out.
        #[arg(long = "split", allow_hyphen_values = true)]
        splits: Vec<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Add an account with a starting balance (income for this month when on budget).
    AddAccount {
        budget: PathBuf,
        #[arg(long)]
        name: String,
        /// Checking, Savings, CreditCard, Cash, LineofCredit, Paypal, MerchantAccount,
        /// InvestmentAccount, Mortgage, OtherAsset or OtherLiability.
        #[arg(long = "type", default_value = "Checking")]
        account_type: String,
        /// Track it outside the budget (like investments or a mortgage).
        #[arg(long)]
        off_budget: bool,
        #[arg(long, allow_hyphen_values = true, default_value = "0")]
        balance: Money,
        /// Date of the starting balance.
        #[arg(long)]
        date: Date,
        #[arg(long)]
        dry_run: bool,
    },
    /// Move money between two accounts.
    AddTransfer {
        budget: PathBuf,
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        date: Date,
        /// Positive amount moved.
        #[arg(long)]
        amount: Money,
        /// Needed only between an on-budget and an off-budget account: the category for the
        /// on-budget side.
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        memo: Option<String>,
        #[arg(long)]
        cleared: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Delete a transaction by ID (both sides of a transfer).
    DeleteTransaction {
        budget: PathBuf,
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Change a transaction by ID. Only the options given change. For a transfer, a new
    /// date or amount (given for this side) applies to both sides.
    EditTransaction {
        budget: PathBuf,
        id: String,
        #[arg(long)]
        date: Option<Date>,
        #[arg(long, allow_hyphen_values = true)]
        amount: Option<Money>,
        /// Payee name (existing in any case, or a new one); "" removes it.
        #[arg(long)]
        payee: Option<String>,
        /// Category as for add-transaction; "" removes it (and un-splits a split).
        #[arg(long)]
        category: Option<String>,
        /// "" removes the memo.
        #[arg(long)]
        memo: Option<String>,
        /// Red, Orange, Yellow, Green, Blue or Purple. An empty value clears it.
        #[arg(long)]
        flag: Option<String>,
        /// Check number. An empty value clears it.
        #[arg(long)]
        check_number: Option<String>,
        #[arg(long, conflicts_with = "uncleared")]
        cleared: bool,
        #[arg(long)]
        uncleared: bool,
        /// Replace the split lines, as for add-transaction.
        #[arg(long = "split", allow_hyphen_values = true)]
        splits: Vec<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Add a master category at the top of the list, as YNAB 4's "+" does.
    AddMasterCategory {
        budget: PathBuf,
        name: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Add a category at the end of a master category.
    AddCategory {
        budget: PathBuf,
        /// Master category name or ID.
        #[arg(long)]
        master: String,
        name: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Rename a category ("Master: Category", name or ID) or, with --master, a master category.
    RenameCategory {
        budget: PathBuf,
        category: String,
        new_name: String,
        #[arg(long)]
        master: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Set the note on a category (or, with --master, a master category); "" removes it.
    SetNote {
        budget: PathBuf,
        category: String,
        note: String,
        #[arg(long)]
        master: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Export the budget and register as CSV and every account as QIF, as YNAB 4's File →
    /// Export does, into DIR. The budget CSV runs through --through (default: this month).
    Export {
        budget: PathBuf,
        dir: PathBuf,
        #[arg(long)]
        through: Option<String>,
    },
    /// Set the budget's currency and date locales (e.g. en_GB, en_029), as YNAB 4's budget
    /// settings do. --iso also writes a currency ISO code, which YNAB 4 itself leaves null.
    SetLocales {
        budget: PathBuf,
        #[arg(long)]
        currency_locale: String,
        #[arg(long)]
        date_locale: String,
        #[arg(long)]
        iso: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Rename an account (its transfer payee follows) and/or set its note ("" removes it).
    EditAccount {
        budget: PathBuf,
        account: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Rename a payee; its old name becomes a rename rule, as in YNAB 4's Payee Settings.
    RenamePayee {
        budget: PathBuf,
        payee: String,
        new_name: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Merge payees into the first one (optionally renaming it): their transactions move to it
    /// and their names become its rename rules.
    MergePayees {
        budget: PathBuf,
        keep: String,
        #[arg(required = true)]
        merge: Vec<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Bring back a deleted transaction (both sides of a transfer), as YNAB 4's Undo does.
    RestoreTransaction {
        budget: PathBuf,
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Delete a category no transaction uses, or (with --master) an empty master category.
    DeleteCategory {
        budget: PathBuf,
        category: String,
        #[arg(long)]
        master: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Schedule a transaction. Repeats: Once, Daily, Weekly, EveryOtherWeek, TwiceAMonth,
    /// Every4Weeks, Monthly, EveryOtherMonth, Every3Months, Every4Months, TwiceAYear, Yearly,
    /// EveryOtherYear.
    AddScheduled {
        budget: PathBuf,
        #[arg(long)]
        account: String,
        /// Schedule a transfer to this account instead (give --amount as the amount that moves;
        /// --category only when the money leaves the budget).
        #[arg(long, conflicts_with_all = ["payee", "splits"])]
        to: Option<String>,
        /// First due date.
        #[arg(long)]
        date: Date,
        #[arg(long, allow_hyphen_values = true)]
        amount: Money,
        #[arg(long, default_value = "Monthly")]
        repeat: String,
        #[arg(long)]
        payee: Option<String>,
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        memo: Option<String>,
        #[arg(long = "split", allow_hyphen_values = true)]
        splits: Vec<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Enter scheduled transactions that are due, as YNAB 4 does when it opens a budget. They
    /// wait for approval (marked "?" by `ob transactions`).
    EnterScheduled {
        budget: PathBuf,
        /// Enter what is due on or before this date (default: today).
        #[arg(long)]
        today: Option<Date>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Approve transactions entered from a schedule, by ID, or all of them with --all.
    Approve {
        budget: PathBuf,
        ids: Vec<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Change a scheduled transaction by ID. Only the options given change.
    EditScheduled {
        budget: PathBuf,
        id: String,
        /// The next due date.
        #[arg(long)]
        date: Option<Date>,
        #[arg(long, allow_hyphen_values = true)]
        amount: Option<Money>,
        #[arg(long)]
        repeat: Option<String>,
        /// "" removes the payee.
        #[arg(long)]
        payee: Option<String>,
        /// "" removes the category (and un-splits a split).
        #[arg(long)]
        category: Option<String>,
        /// "" removes the memo.
        #[arg(long)]
        memo: Option<String>,
        #[arg(long = "split", allow_hyphen_values = true)]
        splits: Vec<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Delete a scheduled transaction by ID (`ob scheduled` lists them).
    DeleteScheduled {
        budget: PathBuf,
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Reconcile an account against a statement: cleared transactions on or before the date
    /// become reconciled, and any difference is entered as an adjustment.
    Reconcile {
        budget: PathBuf,
        account: String,
        /// The statement balance.
        #[arg(long, allow_hyphen_values = true)]
        balance: Money,
        /// The statement date (default: today).
        #[arg(long)]
        date: Option<Date>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Import a bank file (OFX/QFX, QIF or CSV) as YNAB 4 does: new transactions are cleared and
    /// wait for approval, ones entered by hand are matched, ones already imported are ignored.
    Import {
        budget: PathBuf,
        file: PathBuf,
        /// The budget account to import into; give one per account in the file, in order.
        /// Not needed for an OFX account imported before.
        #[arg(long)]
        account: Vec<String>,
        /// How the file writes dates: MM/DD/YYYY, DD/MM/YYYY or YYYY/MM/DD (QIF and CSV).
        #[arg(long)]
        date_format: Option<String>,
        /// Don't import memos.
        #[arg(long)]
        no_memos: bool,
        /// Swap payees and memos (for banks that put the payee in the memo).
        #[arg(long)]
        swap_payee_memo: bool,
        /// Also import transactions dated before the account's first transaction.
        #[arg(long)]
        include_before_start: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Close an account (YNAB 4 hides it in the sidebar).
    CloseAccount {
        budget: PathBuf,
        account: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Reopen a closed account.
    ReopenAccount {
        budget: PathBuf,
        account: String,
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() -> Result<()> {
    match run() {
        // The reader closed the pipe (`ob dump x | head`): not an error.
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe) =>
        {
            Ok(())
        }
        other => other,
    }
}

fn nonblank(value: String) -> Option<String> {
    Some(value).filter(|value| !value.trim().is_empty())
}

fn run() -> Result<()> {
    match Cli::parse().command {
        Command::Guide => {
            use std::io::Write;
            std::io::stdout().lock().write_all(include_bytes!(
                "../../../documentation/en/command-line/jolly-budget.md"
            ))?;
            Ok(())
        }
        Command::NewBudget {
            destination,
            locale,
        } => {
            if !destination
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ynab4"))
            {
                bail!("The destination must end in .ynab4.");
            }
            let (device, _, _) = ob_app::identity::load_or_create()?;
            let locale = locale.unwrap_or_else(ob_app::package::system_regional_locale);
            ob_app::package::create_budget_with_locale(&destination, &device, &locale)?;
            out!("{}", destination.display());
            Ok(())
        }
        Command::Backup {
            budget,
            destination,
        } => {
            ob_format::write_budget_zip(&budget, &destination)?;
            out!("{}", destination.display());
            Ok(())
        }
        Command::Restore { archive, directory } => {
            let path = ob_app::package::restore_budget_zip(&archive, &directory)?;
            out!("{}", path.display());
            Ok(())
        }
        Command::WifiSync { budget, phone_ip } => sync::wifi(budget, phone_ip),
        Command::Cloud { command } => sync::cloud(command),
        Command::MoveMoney {
            budget,
            month,
            from,
            to,
            amount,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let data = ed.budget()?;
            let source = resolve::category(&data, &from, false)?;
            let target = resolve::category(&data, &to, false)?;
            ed.move_budgeted(month, &source, &target, amount)?;
            Ok(format!("Moved {amount} from {from} to {to} in {month}"))
        }),
        Command::CoverOverspending {
            budget,
            month,
            from,
            to,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let data = ed.budget()?;
            let source = resolve::category(&data, &from, false)?;
            let target = resolve::category(&data, &to, false)?;
            let amount = ob_app::cover_overspending(ed, month, &source, &target)?;
            Ok(format!("Covered {amount} in {to} from {from} in {month}"))
        }),
        Command::QuickBudget {
            budget,
            month,
            category,
            preset,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let data = ed.budget()?;
            let id = resolve::category(&data, &category, false)?;
            let preset = match preset {
                QuickBudgetPreset::LastMonthAllocation => {
                    ob_engine::QuickBudgetPreset::LastMonthAllocation
                }
                QuickBudgetPreset::LastMonthNetSpending => {
                    ob_engine::QuickBudgetPreset::LastMonthNetSpending
                }
            };
            let amount = preset
                .amount(&data, month, &id)
                .context("Net spending is out of range.")?;
            ed.set_budgeted(month, &id, amount)?;
            Ok(format!("Set {category} to {amount} in {month}"))
        }),
        Command::Report {
            budget,
            kind,
            from,
            to,
            account,
            exclude_master,
            exclude_payee,
            format,
            timeframe,
        } => {
            let report = reports::generate(
                budget,
                kind,
                timeframe.map_or(
                    reports::ReportRange::Months(from, to),
                    reports::ReportRange::Preset,
                ),
                &account,
                &exclude_master,
                exclude_payee,
                format,
            )?;
            std::io::stdout().lock().write_all(report.as_bytes())?;
            Ok(())
        }
        Command::Info { budget } => info(budget),
        Command::Accounts { budget } => accounts(budget),
        Command::Budget { budget, month, all } => monthly(budget, month, all),
        Command::Dump { budget } => {
            let b = open(&budget)?;
            out!("{}", serde_json::to_string_pretty(&b.raw)?);
            Ok(())
        }
        Command::Transactions {
            budget,
            account,
            month,
            deleted,
        } => transactions(budget, account, month, deleted),
        Command::Scheduled { budget, through } => scheduled(budget, through),
        Command::SetBudget {
            budget,
            month,
            category,
            amount,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let cat = resolve::category(&ed.budget()?, &category, false)?;
            ed.set_budgeted(month, &cat, amount)?;
            Ok(format!("{category} budgeted {amount} in {month}"))
        }),
        Command::SetArrow {
            budget,
            month,
            category,
            mode,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let cat = resolve::category(&ed.budget()?, &category, false)?;
            let handling = match mode.as_str() {
                "on" => Some(OverspendingHandling::Confined),
                "off" => Some(OverspendingHandling::AffectsBuffer),
                _ => None,
            };
            ed.set_overspending_handling(month, &cat, handling)?;
            Ok(format!("{category} overspending arrow {mode} from {month}"))
        }),
        Command::AddTransaction {
            budget,
            account,
            date,
            amount,
            payee,
            category,
            memo,
            flag,
            check_number,
            cleared,
            splits,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let b = ed.budget()?;
            let account_id = resolve::account(&b, &account)?;
            let category_id = category
                .as_deref()
                .map(|c| resolve::category(&b, c, true))
                .transpose()?;
            let splits = parse_splits(&b, &splits)?;
            let id = ed.add_transaction(NewTransaction {
                account_id,
                date,
                amount,
                payee: payee.map_or(PayeeRef::None, PayeeRef::Name),
                category_id,
                memo,
                cleared,
                splits,
            })?;
            if flag.is_some() || check_number.is_some() {
                ed.edit_transaction(
                    &id,
                    TransactionChanges {
                        flag: flag.map(nonblank),
                        check_number: check_number.map(nonblank),
                        ..Default::default()
                    },
                )?;
            }
            Ok(format!(
                "added transaction {id}: {date} {amount} in {account}"
            ))
        }),
        Command::AddAccount {
            budget,
            name,
            account_type,
            off_budget,
            balance,
            date,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let account_type: AccountType =
                account_type.parse().unwrap_or_else(|never| match never {});
            if let AccountType::Other(t) = &account_type {
                anyhow::bail!("unknown account type {t:?}");
            }
            let id = ed.add_account(NewAccount {
                name: name.clone(),
                account_type,
                on_budget: !off_budget,
                balance,
                date,
            })?;
            Ok(format!(
                "added account {name} ({id}) with starting balance {balance}"
            ))
        }),
        Command::AddTransfer {
            budget,
            from,
            to,
            date,
            amount,
            category,
            memo,
            cleared,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let b = ed.budget()?;
            let from_account_id = resolve::account(&b, &from)?;
            let to_account_id = resolve::account(&b, &to)?;
            let category_id = category
                .as_deref()
                .map(|c| resolve::category(&b, c, true))
                .transpose()?;
            ed.add_transfer(NewTransfer {
                from_account_id,
                to_account_id,
                date,
                amount,
                category_id,
                memo,
                cleared,
            })?;
            Ok(format!(
                "transferred {amount} from {from} to {to} on {date}"
            ))
        }),
        Command::DeleteTransaction {
            budget,
            id,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            ed.delete_transaction(&id)?;
            Ok(format!("deleted transaction {id}"))
        }),
        Command::EditTransaction {
            budget,
            id,
            date,
            amount,
            payee,
            category,
            memo,
            flag,
            check_number,
            cleared,
            uncleared,
            splits,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let b = ed.budget()?;
            let changes = TransactionChanges {
                date,
                amount,
                payee: payee.map(|p| nonblank(p).map_or(PayeeRef::None, PayeeRef::Name)),
                category_id: category
                    .map(|c| {
                        nonblank(c)
                            .map(|c| resolve::category(&b, &c, true))
                            .transpose()
                    })
                    .transpose()?,
                memo: memo.map(nonblank),
                flag: flag.map(nonblank),
                check_number: check_number.map(nonblank),
                cleared: if cleared {
                    Some(true)
                } else if uncleared {
                    Some(false)
                } else {
                    None
                },
                splits: if splits.is_empty() {
                    None
                } else {
                    Some(parse_splits(&b, &splits)?)
                },
                ..Default::default()
            };
            if changes == TransactionChanges::default() {
                anyhow::bail!("nothing to change; give at least one option");
            }
            ed.edit_transaction(&id, changes)?;
            Ok(format!("changed transaction {id}"))
        }),
        Command::AddMasterCategory {
            budget,
            name,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let id = ed.add_master_category(&name)?;
            Ok(format!("added master category {name} ({id})"))
        }),
        Command::AddCategory {
            budget,
            master,
            name,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let master_id = resolve::master_category(&ed.budget()?, &master)?;
            let id = ed.add_category(&master_id, &name)?;
            Ok(format!("added category {master}: {name} ({id})"))
        }),
        Command::RenameCategory {
            budget,
            category,
            new_name,
            master,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let id = category_or_master(ed, &category, master)?;
            ed.rename_category(&id, &new_name)?;
            Ok(format!("renamed {category} to {new_name}"))
        }),
        Command::SetNote {
            budget,
            category,
            note,
            master,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let id = category_or_master(ed, &category, master)?;
            let note = Some(note.as_str()).filter(|n| !n.trim().is_empty());
            ed.set_category_note(&id, note)?;
            Ok(match note {
                Some(_) => format!("set the note on {category}"),
                None => format!("removed the note on {category}"),
            })
        }),
        Command::Export {
            budget,
            dir,
            through,
        } => {
            // Reading only: a throwaway identity, so nothing is registered.
            let me = ob_format::DeviceIdentity::generate("ob export");
            let s = ob_app::Session::open(&budget, me)?;
            let through = match through {
                Some(t) => t.parse::<Month>().map_err(|e| anyhow::anyhow!("{e}"))?,
                None => today().month_of(),
            };
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let stamp = ob_app::export_stamp(
                today(),
                ((secs / 3600) % 24) as u32,
                ((secs / 60) % 60) as u32,
            );
            let names = s.export_names(&stamp);
            std::fs::create_dir_all(&dir)?;
            let mut files = vec![
                (names.budget_csv, s.budget_csv(through)),
                (names.register_csv, s.register_csv()),
            ];
            for a in s.budget().live_accounts() {
                files.push((
                    s.qif_name(&a.account_name, &stamp),
                    s.account_qif(&a.header.entity_id),
                ));
            }
            for (name, text) in files {
                let path = dir.join(name.replace('/', "-"));
                std::fs::write(&path, text)?;
                println!("{}", path.display());
            }
            Ok(())
        }
        Command::SetLocales {
            budget,
            currency_locale,
            date_locale,
            iso,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            ed.set_budget_locales(iso.as_deref(), &currency_locale, &date_locale)?;
            Ok(format!("set locales {currency_locale} / {date_locale}"))
        }),
        Command::EditAccount {
            budget,
            account,
            name,
            note,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let id = resolve::account(&ed.budget()?, &account)?;
            let note = note.map(|n| Some(n).filter(|n| !n.trim().is_empty()));
            ed.edit_account(&id, ob_format::AccountChange { name, note })?;
            Ok(format!("changed account {account}"))
        }),
        Command::RenamePayee {
            budget,
            payee,
            new_name,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let id = resolve::payee(&ed.budget()?, &payee)?;
            ed.rename_payee(&id, &new_name)?;
            Ok(format!("renamed {payee} to {new_name}"))
        }),
        Command::MergePayees {
            budget,
            keep,
            merge,
            name,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let b = ed.budget()?;
            let keep_id = resolve::payee(&b, &keep)?;
            let ids = merge
                .iter()
                .map(|m| resolve::payee(&b, m))
                .collect::<Result<Vec<_>>>()?;
            let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
            ed.merge_payees(&keep_id, &refs, name.as_deref())?;
            Ok(format!("merged {} into {keep}", merge.join(", ")))
        }),
        Command::RestoreTransaction {
            budget,
            id,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            ed.restore_transaction(&id)?;
            Ok(format!("restored {id}"))
        }),
        Command::DeleteCategory {
            budget,
            category,
            master,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let id = category_or_master(ed, &category, master)?;
            ed.delete_category(&id)?;
            Ok(format!("deleted {category}"))
        }),
        Command::AddScheduled {
            budget,
            account,
            to,
            date,
            amount,
            repeat,
            payee,
            category,
            memo,
            splits,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let b = ed.budget()?;
            let frequency: Frequency = repeat.parse().unwrap_or_else(|never| match never {});
            if let Frequency::Other(f) = &frequency {
                anyhow::bail!("unknown repeat {f:?}; see `ob add-scheduled --help`");
            }
            if let Some(to) = to {
                let id = ed.add_scheduled_transfer(NewScheduledTransfer {
                    from_account_id: resolve::account(&b, &account)?,
                    to_account_id: resolve::account(&b, &to)?,
                    date,
                    amount,
                    category_id: category
                        .as_deref()
                        .map(|c| resolve::category(&b, c, false))
                        .transpose()?,
                    memo,
                    frequency: frequency.clone(),
                })?;
                return Ok(format!(
                    "scheduled a transfer of {amount} from {account} to {to} from {date}, {frequency} ({id})"
                ));
            }
            let id = ed.add_scheduled(NewScheduled {
                account_id: resolve::account(&b, &account)?,
                date,
                amount,
                payee: payee.map_or(PayeeRef::None, PayeeRef::Name),
                category_id: category
                    .as_deref()
                    .map(|c| resolve::category(&b, c, true))
                    .transpose()?,
                memo,
                frequency: frequency.clone(),
                splits: parse_splits(&b, &splits)?,
            })?;
            Ok(format!(
                "scheduled {amount} in {account} from {date}, {frequency} ({id})"
            ))
        }),
        Command::EnterScheduled {
            budget,
            today: day,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let day = day.unwrap_or_else(today);
            let r = ed.enter_due_scheduled(day)?;
            let mut lines = vec![format!(
                "entered {} scheduled transaction(s) due by {day}",
                r.entered.len()
            )];
            for (id, _, date) in &r.entered {
                lines.push(format!("  {date} {id}"));
            }
            for (id, why) in &r.skipped {
                lines.push(format!("  skipped {id}: {why}"));
            }
            Ok(lines.join("\n"))
        }),
        Command::Approve {
            budget,
            ids,
            all,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            if all {
                let n = ed.approve_all(None)?;
                if n == 0 {
                    anyhow::bail!("nothing to approve");
                }
                return Ok(format!("approved {n} transaction(s)"));
            }
            if ids.is_empty() {
                anyhow::bail!("give transaction IDs, or --all");
            }
            for id in &ids {
                ed.approve_transaction(id)?;
            }
            Ok(format!("approved {} transaction(s)", ids.len()))
        }),
        Command::EditScheduled {
            budget,
            id,
            date,
            amount,
            repeat,
            payee,
            category,
            memo,
            splits,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let b = ed.budget()?;
            let empty_to_none = |s: String| Some(s).filter(|s| !s.trim().is_empty());
            let frequency = repeat
                .map(|r| {
                    let f: Frequency = r.parse().unwrap_or_else(|never| match never {});
                    match f {
                        Frequency::Other(f) => Err(anyhow::anyhow!("unknown repeat {f:?}")),
                        f => Ok(f),
                    }
                })
                .transpose()?;
            let changes = ScheduledChanges {
                date,
                amount,
                payee: payee.map(|p| empty_to_none(p).map_or(PayeeRef::None, PayeeRef::Name)),
                category_id: category
                    .map(|c| {
                        empty_to_none(c)
                            .map(|c| resolve::category(&b, &c, true))
                            .transpose()
                    })
                    .transpose()?,
                memo: memo.map(empty_to_none),
                frequency,
                splits: if splits.is_empty() {
                    None
                } else {
                    Some(parse_splits(&b, &splits)?)
                },
            };
            ed.edit_scheduled(&id, changes)?;
            Ok(format!("changed scheduled transaction {id}"))
        }),
        Command::DeleteScheduled {
            budget,
            id,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            ed.delete_scheduled(&id)?;
            Ok(format!("deleted scheduled transaction {id}"))
        }),
        Command::Reconcile {
            budget,
            account,
            balance,
            date,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let id = resolve::account(&ed.budget()?, &account)?;
            let date = date.unwrap_or_else(today);
            let r = ed.reconcile(&id, date, balance)?;
            Ok(match r.adjustment {
                None => format!(
                    "reconciled {account} at {balance} on {date} ({} transactions)",
                    r.reconciled
                ),
                Some((_, adj)) => format!(
                    "reconciled {account} at {balance} on {date} ({} transactions); cleared balance was {}, so an adjustment of {adj} was entered",
                    r.reconciled, r.cleared_balance
                ),
            })
        }),
        Command::Import {
            budget,
            file,
            account,
            date_format,
            no_memos,
            swap_payee_memo,
            include_before_start,
            dry_run,
        } => {
            let mut bank = ob_app::Session::read_import_file(&file)
                .with_context(|| format!("reading {}", file.display()))?;
            let formats = bank.date_formats();
            if bank.kind != ob_import::Kind::Ofx {
                let format = match &date_format {
                    Some(f) => ob_import::DateFormat::from_label(f).with_context(|| {
                        format!("unknown date format {f}: use MM/DD/YYYY, DD/MM/YYYY or YYYY/MM/DD")
                    })?,
                    None if formats.len() == 1 => formats[0],
                    None if formats.is_empty() => {
                        bail!("no date format reads every date in {}", file.display())
                    }
                    None => bail!(
                        "the dates in {} could be {}: choose one with --date-format",
                        file.display(),
                        formats
                            .iter()
                            .map(|f| f.label())
                            .collect::<Vec<_>>()
                            .join(" or ")
                    ),
                };
                bank.apply_date_format(format)?;
            }
            edit(&budget, dry_run, |ed| {
                let b = ed.budget()?;
                let mut names = account.iter();
                let mut lines = Vec::new();
                for (n, acct) in bank.accounts.iter().enumerate() {
                    let label = ob_app::Session::import_label(acct, n, bank.accounts.len());
                    let target = match ed.mapped_account(acct) {
                        Some(id) => id,
                        None => {
                            let name = names.next().with_context(|| {
                                format!("which account should {label} go into? Use --account")
                            })?;
                            resolve::account(&b, name)?
                        }
                    };
                    let mut opts = ob_format::ImportOptions::into_account(target.clone());
                    opts.remember_account = true;
                    opts.import_memos = !no_memos;
                    opts.swap_payee_memo = swap_payee_memo;
                    opts.include_before_start = include_before_start;
                    let r = ed.import_transactions(acct, &opts)?;
                    let into = b
                        .account(&target)
                        .map(|a| a.account_name.clone())
                        .unwrap_or(target);
                    lines.push(format!("Import from {label} into {into}:\n{}", r.summary()));
                }
                Ok(lines.join("\n"))
            })
        }
        Command::CloseAccount {
            budget,
            account,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let id = resolve::account(&ed.budget()?, &account)?;
            ed.set_account_closed(&id, true)?;
            Ok(format!("closed {account}"))
        }),
        Command::ReopenAccount {
            budget,
            account,
            dry_run,
        } => edit(&budget, dry_run, |ed| {
            let id = resolve::account(&ed.budget()?, &account)?;
            ed.set_account_closed(&id, false)?;
            Ok(format!("reopened {account}"))
        }),
    }
}

fn category_or_master(ed: &Editor, query: &str, master: bool) -> Result<String> {
    let b = ed.budget()?;
    if master {
        resolve::master_category(&b, query)
    } else {
        resolve::category(&b, query, false)
    }
}

/// Parses `--split "AMOUNT|CATEGORY|MEMO"` values.
fn parse_splits(b: &Budget, lines: &[String]) -> Result<Vec<NewSplit>> {
    lines
        .iter()
        .map(|line| {
            let mut parts = line.splitn(3, '|');
            let amount: Money = parts.next().unwrap_or("").trim().parse()?;
            let category = parts.next().map(str::trim).filter(|c| !c.is_empty());
            let category_id = category
                .map(|c| resolve::category(b, c, true))
                .transpose()?;
            let memo = parts
                .next()
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty());
            Ok(NewSplit {
                amount,
                category_id,
                memo,
            })
        })
        .collect()
}

/// Opens the budget as this computer's device, applies one edit, then saves it (or prints it).
fn edit(
    path: &PathBuf,
    dry_run: bool,
    change: impl FnOnce(&mut Editor) -> Result<String>,
) -> Result<()> {
    let (device, device_file, created) = ob_app::identity::load_or_create()?;
    if created {
        out!(
            "Created this computer's device identity in {}",
            device_file.display()
        );
    }
    let mut ed =
        Editor::open(path, device).with_context(|| format!("opening {}", path.display()))?;
    let what = change(&mut ed)?;
    if dry_run {
        let p = ed.preview().context("nothing to change")?;
        out!(
            "Dry run: would write {} as device {}:",
            p.file_name,
            ed.short_device_id()
        );
        out!("{}", serde_json::to_string_pretty(&p.json)?);
        return Ok(());
    }
    let short = ed.short_device_id().to_string();
    let new_device = ed.is_new_device();
    // Messages that are already sentences keep their own full stop.
    let what = if what.ends_with('.') {
        what
    } else {
        format!("{what}.")
    };
    match ed.save()? {
        Some(r) => {
            out!("{what}");
            out!(
                "Saved {} change(s) as device {short}{} in {}",
                r.items,
                if new_device {
                    " (first save from this computer)"
                } else {
                    ""
                },
                r.diff_path.file_name().unwrap().to_string_lossy()
            );
        }
        None if what.contains('\n') => out!("{what}\nNothing changed."),
        None => out!("Nothing changed."),
    }
    Ok(())
}

/// Today's date (UTC).
fn today() -> Date {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    Date::from_days(secs.div_euclid(86_400))
}

fn scheduled(path: PathBuf, through: Option<Date>) -> Result<()> {
    let b = open(&path)?;
    let bud = &b.budget;
    let names = category_names(bud);
    let category = |c: Option<&str>| match c {
        Some(ids::IMMEDIATE_INCOME) => "Income for this month".to_string(),
        Some(ids::DEFERRED_INCOME) => "Income for next month".to_string(),
        Some(ids::SPLIT) => "Split".to_string(),
        Some(c) => names.get(c).cloned().unwrap_or_else(|| c.to_string()),
        None => String::new(),
    };
    let payee = |p: Option<&str>| {
        p.and_then(|p| bud.payee(p))
            .and_then(|p| p.name.clone())
            .unwrap_or_default()
    };
    let live: Vec<_> = bud
        .scheduled_transactions
        .iter()
        .filter(|s| !s.transaction.header.is_tombstone)
        .collect();
    if live.is_empty() {
        out!("No scheduled transactions.");
        return Ok(());
    }
    out!(
        "{:<10} {:<16} {:<18} {:<26} {:>10}  {:<14} {}",
        "Next",
        "Account",
        "Payee",
        "Category",
        "Amount",
        "Repeats",
        "ID"
    );
    for s in &live {
        let t = &s.transaction;
        out!(
            "{:<10} {:<16} {:<18} {:<26} {:>10}  {:<14} {}",
            t.date,
            bud.account(&t.account_id)
                .map_or("?", |a| a.account_name.as_str()),
            payee(t.payee_id.as_deref()),
            category(t.category_id.as_deref()),
            t.amount,
            s.frequency
                .as_ref()
                .map_or("?".to_string(), |f| f.to_string()),
            t.header.entity_id
        );
    }
    let through = through.unwrap_or_else(|| today().add_months(1));
    out!("");
    out!("Due through {through}:");
    for o in ob_engine::upcoming(bud, through, 100) {
        out!(
            "  {} {:<16} {:<18} {:<26} {:>10}",
            o.date,
            bud.account(&o.account_id)
                .map_or("?", |a| a.account_name.as_str()),
            payee(o.payee_id.as_deref()),
            category(o.category_id.as_deref()),
            o.amount
        );
    }
    Ok(())
}

fn transactions(
    path: PathBuf,
    account: Option<String>,
    month: Option<Month>,
    deleted: bool,
) -> Result<()> {
    let b = open(&path)?;
    let bud = &b.budget;
    let account_id = account
        .as_deref()
        .map(|a| resolve::account(bud, a))
        .transpose()?;
    let names = category_names(bud);
    let mut rows: Vec<_> = bud
        .transactions
        .iter()
        .filter(|t| deleted || !t.header.is_tombstone)
        .filter(|t| account_id.as_ref().is_none_or(|a| &t.account_id == a))
        .filter(|t| month.is_none_or(|m| t.date.month_of() == m))
        .collect();
    rows.sort_by_key(|t| std::cmp::Reverse(t.date));
    if rows.is_empty() {
        out!("No transactions.");
        return Ok(());
    }
    out!(
        "{:<10} {:<16} {:<18} {:<30} {:>10}  {:<1} {}",
        "Date",
        "Account",
        "Payee",
        "Category",
        "Amount",
        "C",
        "ID"
    );
    for t in rows {
        let acct = bud
            .account(&t.account_id)
            .map_or("?", |a| a.account_name.as_str());
        let payee = t
            .payee_id
            .as_deref()
            .and_then(|p| bud.payee(p))
            .and_then(|p| p.name.as_deref())
            .unwrap_or("");
        let cat = match t.category_id.as_deref() {
            Some(ids::IMMEDIATE_INCOME) => "Income for this month".to_string(),
            Some(ids::DEFERRED_INCOME) => "Income for next month".to_string(),
            Some(ids::SPLIT) => format!(
                "Split ({} lines)",
                t.splits().iter().filter(|s| !s.header.is_tombstone).count()
            ),
            Some(c) => names.get(c).cloned().unwrap_or_else(|| c.to_string()),
            None if t.target_account_id.is_some() => {
                let other = t
                    .target_account_id
                    .as_deref()
                    .and_then(|a| bud.account(a))
                    .map_or("?", |a| a.account_name.as_str());
                format!("Transfer: {other}")
            }
            None => String::new(),
        };
        // x deleted, r reconciled, c cleared, ? waiting for approval.
        let flag = if t.header.is_tombstone {
            "x"
        } else if t.accepted == Some(false) {
            "?"
        } else if t.cleared == Some(ob_model::Cleared::Reconciled) {
            "r"
        } else if t.is_cleared() {
            "c"
        } else {
            ""
        };
        let short = |s: &str, n: usize| {
            if s.chars().count() > n {
                format!("{}…", s.chars().take(n - 1).collect::<String>())
            } else {
                s.to_string()
            }
        };
        out!(
            "{:<10} {:<16} {:<18} {:<30} {:>10}  {:<1} {}",
            t.date,
            short(acct, 16),
            short(payee, 18),
            short(&cat, 30),
            t.amount,
            flag,
            t.header.entity_id
        );
        for line in t.splits().iter().filter(|s| !s.header.is_tombstone) {
            let cat = line
                .category_id
                .as_deref()
                .map_or(String::new(), |c| match c {
                    ids::IMMEDIATE_INCOME => "Income for this month".to_string(),
                    ids::DEFERRED_INCOME => "Income for next month".to_string(),
                    c => names.get(c).cloned().unwrap_or_else(|| c.to_string()),
                });
            let memo = line.memo.as_deref().unwrap_or("");
            out!(
                "{:<10} {:<16} {:<18} {:<30} {:>10}     {}",
                "",
                "",
                short(&format!("  {memo}"), 18),
                short(&format!("  {cat}"), 30),
                line.amount,
                ""
            );
        }
    }
    Ok(())
}

fn open(path: &PathBuf) -> Result<ob_format::LoadedBudget> {
    ob_format::open(path).with_context(|| format!("opening {}", path.display()))
}

fn info(path: PathBuf) -> Result<()> {
    let b = open(&path)?;
    let r = &b.report;
    out!("Budget:      {}", b.name());
    out!("Package:     {}", b.path.display());
    out!("Data folder: {}", b.meta.relative_data_folder_name);
    out!("Knowledge:   {}", b.knowledge);
    if let Some(meta) = &b.budget.budget_meta_data {
        out!(
            "Settings:    {} budget, currency locale {}, date locale {}",
            meta.budget_type.as_deref().unwrap_or("?"),
            meta.currency_locale.as_deref().unwrap_or("?"),
            meta.date_locale.as_deref().unwrap_or("?")
        );
    }
    out!("Devices:");
    for d in &b.devices {
        out!(
            "  {}  {:<12} knows {:<10} {}",
            d.short_device_id,
            d.friendly_name.as_deref().unwrap_or("?"),
            d.knowledge
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
            d.device_type.as_deref().unwrap_or("")
        );
    }
    let snap = r
        .snapshot
        .as_ref()
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned());
    out!(
        "Snapshot:    {} (knowledge {})",
        snap.as_deref().unwrap_or("none"),
        r.snapshot_knowledge
    );
    out!(
        "Diffs:       {} merged, {} already in the snapshot",
        r.diffs_applied.len(),
        r.diffs_already_known
    );
    for d in &r.diffs_applied {
        out!(
            "  {}  {} items",
            d.path.file_name().unwrap().to_string_lossy(),
            d.item_count
        );
    }
    if !r.conflicts.is_empty() {
        out!("Conflicts:   {}", r.conflicts.len());
        for c in &r.conflicts {
            out!("  {} kept {} over {}", c.entity_id, c.kept, c.dropped);
        }
    }
    if !r.orphans.is_empty() {
        out!("Orphans:     {:?}", r.orphans);
    }
    let bud = &b.budget;
    let live = |n: usize, total: usize| format!("{n} live / {total} total");
    out!("Entities:");
    out!(
        "  accounts       {}",
        live(bud.live_accounts().count(), bud.accounts.len())
    );
    out!(
        "  transactions   {}",
        live(bud.live_transactions().count(), bud.transactions.len())
    );
    out!(
        "  payees         {}",
        live(
            bud.payees.iter().filter(|p| !p.header.is_tombstone).count(),
            bud.payees.len()
        )
    );
    let cats: usize = bud.live_categories().iter().map(|(_, s)| s.len()).sum();
    out!(
        "  categories     {} live in {} master categories",
        cats,
        bud.live_categories().len()
    );
    out!("  monthly budgets {}", bud.monthly_budgets.len());
    out!("  scheduled      {}", bud.scheduled_transactions.len());
    Ok(())
}

fn accounts(path: PathBuf) -> Result<()> {
    let b = open(&path)?;
    let rows = account_balances(&b.budget);
    if rows.is_empty() {
        out!("No open accounts.");
        return Ok(());
    }
    out!(
        "{:<28} {:>9} {:>12} {:>12} {:>12}",
        "Account",
        "Budget",
        "Cleared",
        "Uncleared",
        "Working"
    );
    for a in rows {
        let name = if a.hidden {
            format!("{} (closed)", a.name)
        } else {
            a.name
        };
        let kind = if a.on_budget { "on" } else { "off" };
        out!(
            "{:<28} {:>9} {:>12} {:>12} {:>12}",
            name,
            kind,
            a.cleared,
            a.uncleared,
            a.working
        );
    }
    Ok(())
}

fn category_names(budget: &Budget) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for m in &budget.master_categories {
        for c in m.subs() {
            let mut name = format!("{}: {}", m.name, c.name);
            if c.header.is_tombstone || m.header.is_tombstone {
                name.push_str(" (deleted)");
            }
            names.insert(c.header.entity_id.clone(), name);
        }
    }
    names.insert(UNCATEGORIZED.into(), "Uncategorized".into());
    names.insert(ids::SPLIT.into(), "Split".into());
    names
}

fn monthly(path: PathBuf, month: Option<Month>, all: bool) -> Result<()> {
    let b = open(&path)?;
    let Some(month) = month.or_else(|| latest_data_month(&b.budget)) else {
        out!("This budget has no budgeted amounts or on-budget transactions yet.");
        return Ok(());
    };
    let months = compute_months(&b.budget, month);
    let Some(s) = months.last() else {
        out!("No data on or before {month}.");
        return Ok(());
    };
    let prev = month.prev();
    out!("{} \u{2014} {month}", b.name());
    let header = [
        // YNAB 4's wording: a negative carry-in reads "Overbudgeted in", not "Not budgeted in".
        (
            if s.not_budgeted_last_month.is_negative() {
                format!("Overbudgeted in {prev}")
            } else {
                format!("Not budgeted in {prev}")
            },
            s.not_budgeted_last_month,
        ),
        (format!("Overspent in {prev}"), s.overspent_last_month),
        (format!("Income for {month}"), s.income()),
        (format!("Budgeted in {month}"), -s.budgeted),
        (
            if s.available.is_negative() {
                "Overbudgeted"
            } else {
                "Available to budget"
            }
            .to_string(),
            s.available,
        ),
    ];
    for (label, amount) in header {
        out!("  {label:<27} {amount:>12}");
    }
    out!();
    out!(
        "{:<44} {:>11} {:>11} {:>11}",
        "Category",
        "Budgeted",
        "Activity",
        "Balance"
    );
    let names = category_names(&b.budget);
    let shown: HashMap<&str, &ob_engine::CategoryMonth> = s
        .categories
        .iter()
        .map(|c| (c.category_id.as_str(), c))
        .collect();
    let print = |id: &str, label: &str| -> std::io::Result<()> {
        let row = shown.get(id);
        if row.is_none() && !all {
            return Ok(());
        }
        let (bud, act, bal, confined) = row.map_or(Default::default(), |c| {
            (
                c.budgeted,
                c.activity,
                c.balance,
                c.overspending == ob_model::OverspendingHandling::Confined
                    && c.balance.is_negative(),
            )
        });
        let arrow = if confined { " \u{2192}" } else { "" };
        out!("{:<44} {:>11} {:>11} {:>11}{arrow}", label, bud, act, bal);
        Ok(())
    };
    let mut listed = std::collections::HashSet::new();
    for (master, subs) in b.budget.live_categories() {
        for c in subs {
            listed.insert(c.header.entity_id.clone());
            print(&c.header.entity_id, &format!("{}: {}", master.name, c.name))?;
        }
    }
    for c in &s.categories {
        if !listed.contains(&c.category_id) {
            let label = names
                .get(&c.category_id)
                .cloned()
                .unwrap_or_else(|| c.category_id.clone());
            print(&c.category_id, &label)?;
        }
    }
    Ok(())
}
