//! Application services shared by Jolly Budget's desktop and command-line clients.
//!
//! [`Session`] owns a loaded budget and builds sidebar, month, and register views.
//! The format crate handles package I/O and the engine derives balances. Desktop
//! views consume plain data from this crate, and the CLI can also call the format
//! editor directly to preview or write changes. The report and export modules
//! keep presentation and file output separate from package mutation.

mod export;
pub mod format;
pub mod identity;
pub mod package;
pub mod reports;
mod session;
mod views;

pub use export::{export_stamp, ExportNames};
pub use format::Formats;
pub use ob_import::{
    parse_with as parse_date_with, DateFormat, ImportAccount, ImportFile, ImportTransaction,
    Kind as ImportKind,
};
pub use reports::{
    AccountScope, IeRow, IncomeExpense, NetWorthMonth, ReportFilter, Slice, SpendingLine,
    SpendingPick, Timeframe, TrendMonth, Trends,
};
pub use session::{cover_overspending, frequency_label, month_name, Session};
pub use views::*;
