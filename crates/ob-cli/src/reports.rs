use std::path::PathBuf;

use anyhow::{bail, Result};
use clap::ValueEnum;
use ob_app::reports::{report_csv, ReportKind as SharedReportKind};
use ob_app::{AccountScope, IeRow, ReportFilter, Session, Slice, Timeframe};
use ob_format::DeviceIdentity;
use ob_model::Month;
use serde_json::{json, Value};

#[derive(Clone, Copy, ValueEnum)]
pub enum ReportKind {
    SpendingByCategory,
    SpendingByPayee,
    SpendingTrends,
    IncomeExpense,
    NetWorth,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum ReportFormat {
    Json,
    Csv,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum ReportTimeframe {
    ThisMonth,
    LatestThreeMonths,
    ThisYear,
    LastYear,
    AllDates,
}

impl From<ReportTimeframe> for Timeframe {
    fn from(value: ReportTimeframe) -> Self {
        match value {
            ReportTimeframe::ThisMonth => Self::ThisMonth,
            ReportTimeframe::LatestThreeMonths => Self::LatestThreeMonths,
            ReportTimeframe::ThisYear => Self::ThisYear,
            ReportTimeframe::LastYear => Self::LastYear,
            ReportTimeframe::AllDates => Self::AllDates,
        }
    }
}

pub enum ReportRange {
    Months(Option<Month>, Option<Month>),
    Preset(ReportTimeframe),
}

fn slices(rows: Vec<Slice>) -> Vec<Value> {
    rows.into_iter()
        .map(|row| json!({"id": row.id, "name": row.name, "amount": row.amount}))
        .collect()
}

fn income_expense_row(row: &IeRow) -> Value {
    json!({
        "categoryId": row.category_id,
        "name": row.name,
        "amounts": row.amounts,
        "children": row.children.iter().map(income_expense_row).collect::<Vec<_>>(),
    })
}

pub fn generate(
    budget: PathBuf,
    kind: ReportKind,
    range: ReportRange,
    account: &str,
    exclude_master: &[String],
    exclude_payee: Vec<String>,
    format: ReportFormat,
) -> Result<String> {
    let session = Session::open(budget, DeviceIdentity::generate("Report"))?;
    let data = &session.loaded().budget;
    let accounts = match account {
        "all" => AccountScope::All,
        "on-budget" => AccountScope::Budget,
        "off-budget" => AccountScope::OffBudget,
        name => AccountScope::One(super::resolve::account(data, name)?),
    };
    let first = session.first_month();
    let (from, to) = match range {
        ReportRange::Months(from, to) => {
            let from = from.unwrap_or(first);
            let to =
                to.unwrap_or_else(|| ob_engine::latest_data_month(data).unwrap_or(from).max(from));
            (from, to)
        }
        ReportRange::Preset(preset) => Timeframe::from(preset).months(super::today(), first),
    };
    if from > to {
        bail!("The start month must be on or before the end month.");
    }
    let filter = ReportFilter {
        from,
        to,
        accounts,
        hidden_masters: exclude_master
            .iter()
            .map(|master| super::resolve::master_category(data, master))
            .collect::<Result<_>>()?,
        hidden_payees: exclude_payee.into_iter().collect(),
    };
    if matches!(format, ReportFormat::Csv) {
        let shared_kind = match kind {
            ReportKind::SpendingByCategory => SharedReportKind::SpendingByCategory,
            ReportKind::SpendingByPayee => SharedReportKind::SpendingByPayee,
            ReportKind::SpendingTrends => SharedReportKind::SpendingTrends,
            ReportKind::IncomeExpense => SharedReportKind::IncomeExpense,
            ReportKind::NetWorth => SharedReportKind::NetWorth,
        };
        return Ok(report_csv(&session, shared_kind, &filter, |month, _| {
            month.to_string()
        }));
    }
    let report = match kind {
        ReportKind::SpendingByCategory => json!(slices(session.spending_by_category(&filter))),
        ReportKind::SpendingByPayee => json!(slices(session.spending_by_payee(&filter))),
        ReportKind::SpendingTrends => {
            let trends = session.spending_trends(&filter);
            let months: Vec<_> = trends.months.iter().map(|month| json!({
                "month": month.month.to_string(), "amounts": month.amounts, "total": month.total,
            })).collect();
            json!({"categories": slices(trends.categories), "months": months})
        }
        ReportKind::IncomeExpense => {
            let report = session.income_expense(&filter);
            json!({
                "months": report.months.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "income": income_expense_row(&report.income),
                "expenses": report.expenses.iter().map(income_expense_row).collect::<Vec<_>>(),
                "totalIncome": report.total_income,
                "totalExpenses": report.total_expenses,
                "net": report.net,
            })
        }
        ReportKind::NetWorth => {
            let months: Vec<_> = session.net_worth(&filter).iter().map(|month| json!({
                "month": month.month.to_string(), "assets": month.assets, "debts": month.debts,
                "net": month.net(),
            })).collect();
            json!(months)
        }
    };
    Ok(serde_json::to_string_pretty(&report)? + "\n")
}
