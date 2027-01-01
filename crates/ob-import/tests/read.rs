use ob_import::{DateFormat, ImportFile, Kind};
use ob_model::Money;

type Row<'a> = (String, Money, &'a str, Option<&'a str>, Option<&'a str>);

fn read(name: &str) -> ImportFile {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    ImportFile::parse(&std::fs::read_to_string(path).unwrap(), Some(name)).unwrap()
}

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

#[test]
fn ofx_sgml() {
    let f = read("checking.ofx");
    assert_eq!(f.kind, Kind::Ofx);
    assert!(f.date_formats().is_empty(), "OFX dates need no format");
    let a = &f.accounts[0];
    assert_eq!(
        (
            a.fid.as_deref(),
            a.bank_id.as_deref(),
            a.account_id.as_deref(),
            a.account_type.as_deref()
        ),
        (
            Some("9999"),
            Some("123456"),
            Some("00112233445566"),
            Some("CHECKING")
        )
    );
    let rows: Vec<Row> = a
        .transactions
        .iter()
        .map(|t| {
            (
                t.date.unwrap().to_string(),
                t.amount,
                t.payee.as_deref().unwrap(),
                t.fitid.as_deref(),
                t.memo.as_deref(),
            )
        })
        .collect();
    assert_eq!(rows.len(), 7);
    assert_eq!(
        rows[0],
        (
            "2026-10-25".into(),
            m("-4.5"),
            "OLD COFFEE",
            Some("OB-1001"),
            None
        )
    );
    assert_eq!(
        rows[2],
        (
            "2026-11-05".into(),
            m("-60"),
            "SUPERMARKET 123",
            Some("OB-1003"),
            Some("CARD 4417")
        )
    );
    let check = a
        .transactions
        .iter()
        .find(|t| t.fitid.as_deref() == Some("OB-1007"))
        .unwrap();
    assert_eq!(check.check_number.as_deref(), Some("501"));
}

#[test]
fn ofx_xml_credit_card() {
    let f = read("creditcard-v2.ofx");
    let a = &f.accounts[0];
    assert_eq!(
        (
            a.fid.as_deref(),
            a.account_id.as_deref(),
            a.account_type.as_deref()
        ),
        (Some("4242"), Some("4111111111111111"), Some("CREDITCARD"))
    );
    assert_eq!(a.transactions[0].payee.as_deref(), Some("Tacos & Co"));
    assert_eq!(a.transactions[0].amount, m("-1250"));
    assert_eq!(a.transactions[0].date.unwrap().to_string(), "2026-11-03");
    assert_eq!(a.transactions[1].payee.as_deref(), Some("Payment"));
}

#[test]
fn qif_with_splits_and_date_formats() {
    let mut f = read("savings.qif");
    assert_eq!(f.kind, Kind::Qif);
    assert_eq!(f.date_formats(), [DateFormat::DayMonthYear]);
    f.apply_date_format(DateFormat::DayMonthYear).unwrap();
    let t = &f.accounts[0].transactions;
    assert_eq!(t.len(), 4);
    assert_eq!(
        (
            t[0].date.unwrap().to_string(),
            t[0].amount,
            t[0].payee.as_deref()
        ),
        ("2026-11-21".into(), m("500"), Some("Employer"))
    );
    assert_eq!(t[1].memo.as_deref(), Some("second shop"));
    let split = &t[3];
    assert_eq!(
        split
            .splits
            .iter()
            .map(|s| (
                s.category.as_deref().unwrap(),
                s.memo.as_deref().unwrap(),
                s.amount
            ))
            .collect::<Vec<_>>(),
        [
            ("Everyday Expenses:Household Goods", "paint", m("-30")),
            ("Everyday Expenses:Groceries", "snacks", m("-10"))
        ]
    );
}

#[test]
fn qif_accounts_and_quicken_dates() {
    let mut f = read("two-accounts.qif");
    assert_eq!(
        f.accounts
            .iter()
            .map(|a| a.name.as_deref().unwrap())
            .collect::<Vec<_>>(),
        ["Everyday", "Visa"]
    );
    // 1/ 2'26 and 01/03/26 read both ways.
    assert_eq!(
        f.date_formats(),
        [DateFormat::MonthDayYear, DateFormat::DayMonthYear]
    );
    f.apply_date_format(DateFormat::MonthDayYear).unwrap();
    assert_eq!(
        f.accounts[0].transactions[0].date.unwrap().to_string(),
        "2026-01-02"
    );
    assert!(f.accounts[0].transactions[0].cleared);
    assert_eq!(f.accounts[1].transactions[0].amount, m("-5.5"));
}

#[test]
fn csv_columns() {
    let mut f = read("card.csv");
    assert_eq!(f.kind, Kind::Csv);
    assert_eq!(f.date_formats(), [DateFormat::DayMonthYear]);
    f.apply_date_format(DateFormat::DayMonthYear).unwrap();
    let t = &f.accounts[0].transactions;
    assert_eq!(
        t.iter()
            .map(|x| (x.payee.as_deref().unwrap(), x.amount))
            .collect::<Vec<_>>(),
        [
            ("Petrol Station", m("-45")),
            ("Bookshop", m("-12")),
            ("Card Payment", m("100"))
        ]
    );
    assert_eq!(t[0].memo.as_deref(), Some("fuel"));
    let quoted = ImportFile::parse(
        "Date,Payee,Memo,Amount\n\"2026-11-01\",\"Smith, J\",\"said \"\"hi\"\"\",-1\n",
        Some("x.csv"),
    )
    .unwrap();
    let q = &quoted.accounts[0].transactions[0];
    assert_eq!(
        (q.payee.as_deref(), q.memo.as_deref(), q.amount),
        (Some("Smith, J"), Some("said \"hi\""), m("-1"))
    );
    assert!(ImportFile::parse("hello\nworld\n", Some("x.txt")).is_err());
}
