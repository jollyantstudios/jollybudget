//! Generates a ten-year demo budget (December 2016 to November 2026) for trying out reports:
//! a UK household with on- and off-budget accounts, two salaries with yearly raises, bills
//! with seasons, weekly shopping, credit card spending paid off monthly, cash, savings, an ISA
//! that moves with the market, a mortgage, a car loan and a new car, holidays and Christmas,
//! a budget set every month, and Checking and the credit card reconciled every month.
//!
//! It starts from YNAB 4's empty budget (the corpus's first snapshot) and writes everything as
//! one diff from its own device, the way `ob` writes every edit.
//!
//!     cargo run -p ob-cli --release --example demo_budget -- OUT.ynab4 [--seed N] [--until YYYY-MM-DD]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use ob_format::{
    DeviceIdentity, Editor, NewAccount, NewScheduled, NewSplit, NewTransaction, NewTransfer,
    PayeeRef,
};
use ob_model::{entities::ids, AccountType, Date, Frequency, Money, Month};

/// A small, repeatable random number generator (xorshift64*).
struct Rng(std::cell::Cell<u64>);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(std::cell::Cell::new(seed.max(1)))
    }
    fn next(&self) -> u64 {
        let mut x = self.0.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0.set(x);
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn unit(&self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    fn int(&self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn chance(&self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<'a>(&self, items: &'a [&'a str]) -> &'a str {
        items[(self.next() % items.len() as u64) as usize]
    }
    /// Roughly normal, mean 0, sd 1.
    fn normal(&self) -> f64 {
        (0..6).map(|_| self.unit()).sum::<f64>() - 3.0
    }
}

fn money(v: f64) -> Money {
    Money::from_milli((v * 100.0).round() as i64 * 10)
}

fn date(y: i32, m: u8, d: u8) -> Date {
    Date::new(y, m, d).expect("date")
}

/// The day, or the month's last day if it has fewer.
fn on_day(m: Month, d: u8) -> Date {
    let first = m.first_day();
    date(m.year, m.month, d.min(first.last_of_month()))
}

/// Pounds grown by `rate` a year since December 2016.
fn grown(base: f64, rate: f64, d: Date) -> f64 {
    let years = (d.to_days() - date(2016, 12, 1).to_days()) as f64 / 365.25;
    base * (1.0 + rate).powf(years.floor())
}

struct Gen {
    ed: Editor,
    rng: Rng,
    until: Date,
    /// Each account's balance, for reconciling.
    balances: HashMap<String, Money>,
    /// Credit card spending this month, paid off on the 15th of the next.
    card_month: Money,
    cats: HashMap<&'static str, String>,
    count: usize,
}

impl Gen {
    fn cat(&self, name: &str) -> Option<String> {
        Some(
            self.cats
                .get(name)
                .unwrap_or_else(|| panic!("no category {name}"))
                .clone(),
        )
    }

    fn cleared(&self, d: Date) -> bool {
        d.to_days() <= self.until.to_days() - 4
    }

    fn spend(
        &mut self,
        account: &str,
        d: Date,
        amount: f64,
        payee: &str,
        cat: &str,
        memo: Option<&str>,
    ) -> Result<()> {
        if d > self.until {
            return Ok(());
        }
        let amount = money(amount);
        let category_id = if cat == "income" {
            Some(ids::IMMEDIATE_INCOME.to_string())
        } else if cat.is_empty() {
            None
        } else {
            self.cat(cat)
        };
        let account_id = self
            .cats
            .get(account)
            .cloned()
            .unwrap_or_else(|| account.to_owned());
        self.ed.add_transaction(NewTransaction {
            account_id: account_id.clone(),
            date: d,
            amount,
            payee: PayeeRef::Name(payee.into()),
            category_id,
            memo: memo.map(str::to_owned),
            cleared: self.cleared(d),
            splits: vec![],
        })?;
        *self.balances.entry(account_id).or_insert(Money::ZERO) += amount;
        if account == "@card" && amount.is_negative() {
            self.card_month -= amount;
        }
        self.count += 1;
        Ok(())
    }

    fn split(
        &mut self,
        account: &str,
        d: Date,
        payee: &str,
        lines: &[(f64, &str, &str)],
    ) -> Result<()> {
        if d > self.until {
            return Ok(());
        }
        let splits: Vec<NewSplit> = lines
            .iter()
            .map(|(a, c, m)| NewSplit {
                amount: money(*a),
                category_id: self.cat(c),
                memo: (!m.is_empty()).then(|| m.to_string()),
            })
            .collect();
        let amount = splits.iter().map(|s| s.amount).sum::<Money>();
        let account_id = self.cats[account].clone();
        self.ed.add_transaction(NewTransaction {
            account_id: account_id.clone(),
            date: d,
            amount,
            payee: PayeeRef::Name(payee.into()),
            category_id: None,
            memo: None,
            cleared: self.cleared(d),
            splits,
        })?;
        *self.balances.entry(account_id).or_insert(Money::ZERO) += amount;
        if account == "@card" {
            self.card_month -= amount;
        }
        self.count += 1;
        Ok(())
    }

    fn transfer(
        &mut self,
        from: &str,
        to: &str,
        d: Date,
        amount: f64,
        cat: Option<&str>,
        memo: Option<&str>,
    ) -> Result<()> {
        if d > self.until || amount <= 0.0 {
            return Ok(());
        }
        let amount = money(amount);
        let (from_id, to_id) = (self.cats[from].clone(), self.cats[to].clone());
        self.ed.add_transfer(NewTransfer {
            from_account_id: from_id.clone(),
            to_account_id: to_id.clone(),
            date: d,
            amount,
            category_id: cat.and_then(|c| self.cat(c)),
            memo: memo.map(str::to_owned),
            cleared: self.cleared(d),
        })?;
        *self.balances.entry(from_id).or_insert(Money::ZERO) -= amount;
        *self.balances.entry(to_id).or_insert(Money::ZERO) += amount;
        self.count += 2;
        Ok(())
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut out: Option<PathBuf> = None;
    let mut seed = 20161201u64;
    let mut until = date(2026, 11, 27);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seed" => seed = args.next().context("--seed N")?.parse()?,
            "--until" => {
                until = args
                    .next()
                    .context("--until YYYY-MM-DD")?
                    .parse()
                    .map_err(|e| anyhow::anyhow!("{e:?}"))?
            }
            _ => out = Some(PathBuf::from(a)),
        }
    }
    let out = out.context("usage: demo_budget OUT.ynab4 [--seed N] [--until YYYY-MM-DD]")?;
    if out.exists() {
        bail!("{} already exists", out.display());
    }
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../corpus/01-initial-commit-with-base-budget-file/YNAB/ReverseBudget~3F76EF73.ynab4",
    );
    copy_dir(&base, &out)?;

    let device = DeviceIdentity {
        guid: "DE300000-2016-4000-8000-000000000A10".into(),
        friendly_name: "jolly-budget demo generator".into(),
    };
    let mut ed = Editor::open(&out, device)?;

    // Categories: YNAB 4's defaults plus a few this household needs.
    let budget = ed.budget()?;
    let mut cats: HashMap<&'static str, String> = HashMap::new();
    let mut masters: HashMap<String, String> = HashMap::new();
    for (m, subs) in budget.live_categories() {
        masters.insert(m.name.clone(), m.header.entity_id.clone());
        for c in subs {
            let key: &'static str = Box::leak(c.name.clone().into_boxed_str());
            cats.insert(key, c.header.entity_id.clone());
        }
    }
    for (master, name) in [
        ("Monthly Bills", "Council Tax"),
        ("Savings Goals", "Retirement"),
        ("Everyday Expenses", "Subscriptions"),
    ] {
        let id = ed.add_category(&masters[master], name)?;
        cats.insert(Box::leak(name.to_string().into_boxed_str()), id);
    }

    let start = date(2016, 12, 1);
    let mut g = Gen {
        ed,
        rng: Rng::new(seed),
        until,
        balances: HashMap::new(),
        card_month: Money::ZERO,
        cats,
        count: 0,
    };

    // Accounts.
    let accounts = [
        (
            "@checking",
            "Current Account",
            AccountType::Checking,
            true,
            2450.0,
        ),
        ("@savings", "Savings", AccountType::Savings, true, 6000.0),
        (
            "@card",
            "Credit Card",
            AccountType::CreditCard,
            true,
            -1850.0,
        ),
        ("@cash", "Cash", AccountType::Cash, true, 120.0),
        (
            "@isa",
            "Vanguard ISA",
            AccountType::InvestmentAccount,
            false,
            14500.0,
        ),
        (
            "@mortgage",
            "Mortgage",
            AccountType::Mortgage,
            false,
            -186000.0,
        ),
        ("@house", "House", AccountType::OtherAsset, false, 325000.0),
    ];
    for (key, name, kind, on_budget, balance) in accounts {
        let id = g.ed.add_account(NewAccount {
            name: name.into(),
            account_type: kind,
            on_budget,
            balance: money(balance),
            date: start,
        })?;
        g.balances.insert(id.clone(), money(balance));
        g.cats.insert(key, id);
    }
    // YNAB 4 put the card's starting debt in a Pre-YNAB Debt category named after the account.
    let debt = ids::pre_ynab_debt_category(&g.cats["@card"]);
    g.cats.insert("Credit Card", debt);

    let mut m = start.month_of();
    let mut card_debt_left: f64 = 1850.0;
    let mut savings_rate: f64 = 0.004;
    let mut isa_extra: f64 = 0.0;
    while m.first_day() <= until {
        let y = m.year;
        let mo = m.month;
        let winter = matches!(mo, 11 | 12 | 1 | 2 | 3);
        let first = m.first_day();

        // This month's pay (two salaries, raises each April, a bonus some Marches).
        let raise_years =
            |d: Date| -> f64 { (d.year - 2017 + i32::from(d.month >= 4)).max(0) as f64 };
        let pay = 2850.0 * 1.032f64.powf(raise_years(first)) + g.rng.range(-15.0, 15.0);
        let pay2 = 1950.0 * 1.028f64.powf(raise_years(first)) + g.rng.range(-10.0, 10.0);
        let bonus = if mo == 3 && g.rng.chance(0.7) {
            g.rng.range(800.0, 2600.0).round()
        } else {
            0.0
        };

        // The budget for the month: what each category usually needs, the old card debt for
        // its first six months, and whatever is left into the Emergency Fund.
        let mut budget_lines: Vec<(&str, f64)> = vec![
            ("Rent/Mortgage", 1085.0),
            ("Phone", grown(32.0, 0.03, first).round()),
            ("Internet", grown(35.0, 0.04, first).round()),
            ("Cable TV", grown(48.0, 0.03, first).round()),
            (
                "Electricity",
                if winter {
                    grown(105.0, 0.04, first).round()
                } else {
                    grown(70.0, 0.04, first).round()
                },
            ),
            ("Water", grown(38.0, 0.03, first).round()),
            (
                "Natural Gas/Propane/Oil",
                if winter {
                    grown(130.0, 0.04, first).round()
                } else {
                    grown(40.0, 0.04, first).round()
                },
            ),
            (
                "Council Tax",
                if matches!(mo, 2 | 3) {
                    0.0
                } else {
                    grown(145.0, 0.035, first).round()
                },
            ),
            ("Charitable", 10.0),
            ("Groceries", grown(400.0, 0.035, first).round()),
            ("Fuel", grown(150.0, 0.02, first).round()),
            ("Spending Money", 390.0),
            ("Restaurants", 220.0),
            ("Medical", 30.0),
            ("Clothing", 55.0),
            ("Household Goods", 135.0),
            ("Subscriptions", if y >= 2018 { 25.0 } else { 0.0 }),
            ("Emergency Fund", 100.0),
            ("Car Repairs", 50.0),
            ("Home Maintenance", 75.0),
            ("Car Insurance", 45.0),
            ("Life Insurance", 25.0),
            ("Birthdays", 30.0),
            ("Christmas", 60.0),
            ("Car Replacement", if y < 2021 { 150.0 } else { 100.0 }),
            ("Vacation", 175.0),
            ("Retirement", grown(250.0, 0.06, first).round()),
        ];
        if (2017..=2020).contains(&y) || (y == 2016) {
            budget_lines.push(("Car Payment", 199.0));
        }
        if card_debt_left > 0.0 {
            budget_lines.push(("Credit Card", card_debt_left.min(320.0)));
        }
        let planned: f64 = budget_lines.iter().map(|(_, a)| a).sum();
        let leftover = (pay + pay2 + bonus - planned - 40.0).max(0.0).floor();
        let mut emergency = 0.0;
        if let Some(line) = budget_lines
            .iter_mut()
            .find(|(c, _)| *c == "Emergency Fund")
        {
            line.1 += leftover;
            emergency = line.1;
        }
        for (cat, amount) in budget_lines {
            if amount > 0.0 {
                let id = g.cats[cat].clone();
                g.ed.set_budgeted(m, &id, money(amount))?;
            }
        }

        // Income.
        g.spend(
            "@checking",
            on_day(m, 25),
            pay,
            "Acme Ltd",
            "income",
            Some("Salary"),
        )?;
        g.spend(
            "@checking",
            on_day(m, 28),
            pay2,
            "Northwind Trading",
            "income",
            Some("Salary"),
        )?;
        if bonus > 0.0 {
            g.spend(
                "@checking",
                on_day(m, 25),
                bonus,
                "Acme Ltd",
                "income",
                Some("Annual bonus"),
            )?;
        }
        // Savings interest, at rates that rise after 2022.
        if y >= 2023 {
            savings_rate = savings_rate.max(0.032);
        } else if y == 2022 {
            savings_rate = 0.015;
        }
        let sav = g.balances[&g.cats["@savings"]].milli() as f64 / 1000.0;
        g.spend(
            "@savings",
            on_day(m, 1),
            (sav * savings_rate / 12.0).max(0.01),
            "Interest",
            "income",
            None,
        )?;

        // Bills from the current account.
        g.transfer(
            "@checking",
            "@mortgage",
            on_day(m, 1),
            1085.0,
            Some("Rent/Mortgage"),
            Some("Monthly payment"),
        )?;
        let owed = -(g.balances[&g.cats["@mortgage"]].milli() as f64) / 1000.0;
        g.spend(
            "@mortgage",
            on_day(m, 1),
            -(owed * 0.029 / 12.0),
            "Mortgage Interest",
            "",
            None,
        )?;
        g.spend(
            "@checking",
            on_day(m, 3),
            -grown(32.0, 0.03, first),
            "Vodafone",
            "Phone",
            None,
        )?;
        g.spend(
            "@checking",
            on_day(m, 5),
            -grown(35.0, 0.04, first),
            "BT Broadband",
            "Internet",
            None,
        )?;
        g.spend(
            "@checking",
            on_day(m, 7),
            -grown(48.0, 0.03, first),
            "Sky",
            "Cable TV",
            None,
        )?;
        let elec = if winter {
            g.rng.range(85.0, 125.0)
        } else {
            g.rng.range(55.0, 85.0)
        } * grown(1.0, 0.04, first);
        let gas = if winter {
            g.rng.range(90.0, 150.0)
        } else {
            g.rng.range(25.0, 50.0)
        } * grown(1.0, 0.04, first);
        g.split(
            "@checking",
            on_day(m, 10),
            "British Gas",
            &[
                (-elec, "Electricity", "Electricity"),
                (-gas, "Natural Gas/Propane/Oil", "Gas"),
            ],
        )?;
        g.spend(
            "@checking",
            on_day(m, 12),
            -grown(38.0, 0.03, first),
            "Thames Water",
            "Water",
            None,
        )?;
        if !matches!(mo, 2 | 3) {
            g.spend(
                "@checking",
                on_day(m, 1),
                -grown(145.0, 0.035, first),
                "Westminster Council",
                "Council Tax",
                None,
            )?;
        }
        g.spend(
            "@checking",
            on_day(m, 2),
            -10.0,
            "Oxfam",
            "Charitable",
            Some("Direct debit"),
        )?;
        g.spend(
            "@checking",
            on_day(m, 20),
            -25.0,
            "Aviva",
            "Life Insurance",
            None,
        )?;
        if (2017..=2020).contains(&y) {
            g.spend(
                "@checking",
                on_day(m, 18),
                -199.0,
                "Black Horse Finance",
                "Car Payment",
                None,
            )?;
        }
        if y >= 2018 {
            g.spend(
                "@card",
                on_day(m, 9),
                -grown(9.99, 0.05, first),
                "Netflix",
                "Subscriptions",
                None,
            )?;
            g.spend(
                "@card",
                on_day(m, 14),
                -grown(10.99, 0.04, first),
                "Spotify",
                "Subscriptions",
                None,
            )?;
        }

        // Pay off the credit card (last month's spending, and the old debt over six months).
        let mut payment = g.card_month.milli() as f64 / 1000.0;
        if card_debt_left > 0.0 {
            let extra = card_debt_left.min(320.0);
            payment += extra;
            card_debt_left -= extra;
        }
        g.card_month = Money::ZERO;
        g.transfer(
            "@checking",
            "@card",
            on_day(m, 15),
            (payment * 100.0).round() / 100.0,
            None,
            Some("Card payment"),
        )?;

        // Savings and the ISA.
        g.transfer(
            "@checking",
            "@savings",
            on_day(m, 26),
            g.rng.range(250.0, 600.0).round(),
            None,
            None,
        )?;
        let isa_in = grown(250.0, 0.06, first).round() + isa_extra;
        g.transfer(
            "@checking",
            "@isa",
            on_day(m, 27),
            isa_in,
            Some("Retirement"),
            Some("Monthly investment"),
        )?;
        isa_extra = 0.0;
        let isa = g.balances[&g.cats["@isa"]].milli() as f64 / 1000.0;
        let crash = (y == 2020 && mo == 3) || (y == 2022 && matches!(mo, 6 | 9));
        let r = if crash {
            -0.11
        } else {
            0.0055 + 0.032 * g.rng.normal() / 2.0
        };
        let change = isa * r;
        g.spend(
            "@isa",
            m.next().first_day().add_days(-1),
            change,
            "Market Change",
            "",
            None,
        )?;
        // The house is revalued each January.
        if mo == 1 {
            let house = g.balances[&g.cats["@house"]].milli() as f64 / 1000.0;
            let rate = match y {
                2023 => -0.02,
                2020 => 0.06,
                _ => 0.035,
            };
            g.spend(
                "@house",
                on_day(m, 15),
                house * rate,
                "Revaluation",
                "",
                None,
            )?;
        }

        // Shopping: weekly groceries, fuel, eating out, everyday spending.
        let shops = ["Tesco", "Sainsbury's", "Aldi", "Waitrose", "Lidl", "Ocado"];
        let mut day = 2 + g.rng.int(0, 3) as u8;
        while day <= first.last_of_month() {
            let shop = g.rng.pick(&shops);
            let amount = grown(g.rng.range(55.0, 135.0), 0.035, first);
            if g.rng.chance(0.25) {
                g.split(
                    "@card",
                    on_day(m, day),
                    shop,
                    &[
                        (-(amount * 0.8), "Groceries", ""),
                        (
                            -(amount * 0.2),
                            "Household Goods",
                            "Cleaning and toiletries",
                        ),
                    ],
                )?;
            } else {
                g.spend("@card", on_day(m, day), -amount, shop, "Groceries", None)?;
            }
            day += 6 + g.rng.int(0, 2) as u8;
        }
        for _ in 0..g.rng.int(2, 4) {
            let station = g.rng.pick(&["Shell", "BP", "Esso", "Tesco Petrol"]);
            let d = on_day(m, g.rng.int(1, 28) as u8);
            g.spend(
                "@card",
                d,
                -grown(g.rng.range(42.0, 72.0), 0.02, first),
                station,
                "Fuel",
                None,
            )?;
        }
        for _ in 0..g.rng.int(2, 6) {
            let place = g.rng.pick(&[
                "Pizza Express",
                "Nando's",
                "Wagamama",
                "The Red Lion",
                "Dishoom",
                "Zizzi",
                "Five Guys",
                "Deliveroo",
            ]);
            let d = on_day(m, g.rng.int(1, 28) as u8);
            g.spend(
                "@card",
                d,
                -g.rng.range(16.0, 88.0),
                place,
                "Restaurants",
                None,
            )?;
        }
        for _ in 0..g.rng.int(2, 5) {
            let shop = g.rng.pick(&[
                "Amazon",
                "Argos",
                "Waterstones",
                "Currys",
                "John Lewis",
                "eBay",
            ]);
            let d = on_day(m, g.rng.int(1, 28) as u8);
            g.spend(
                "@card",
                d,
                -g.rng.range(8.0, 95.0),
                shop,
                "Spending Money",
                None,
            )?;
        }
        // Cash: a withdrawal every fortnight, spent in small amounts.
        for wd in [4u8, 18] {
            g.transfer(
                "@checking",
                "@cash",
                on_day(m, wd),
                100.0,
                None,
                Some("Cash machine"),
            )?;
            let mut spent = 0.0;
            let target = g.rng.range(92.0, 104.0);
            while spent < target {
                let place = g.rng.pick(&[
                    "Costa Coffee",
                    "Pret A Manger",
                    "Newsagent",
                    "Greggs",
                    "Market stall",
                    "Car park",
                ]);
                let d = on_day(m, (wd + g.rng.int(0, 12) as u8).min(28));
                let amount = g.rng.range(2.2, 16.0).min(target - spent + 2.0);
                g.spend("@cash", d, -amount, place, "Spending Money", None)?;
                spent += amount;
            }
        }
        if g.rng.chance(0.55) {
            let d = on_day(m, g.rng.int(1, 28) as u8);
            g.spend(
                "@card",
                d,
                -g.rng.range(25.0, 160.0),
                g.rng
                    .pick(&["Marks & Spencer", "Next", "Uniqlo", "Clarks", "Primark"]),
                "Clothing",
                None,
            )?;
        }
        if g.rng.chance(0.5) {
            let d = on_day(m, g.rng.int(1, 28) as u8);
            g.spend(
                "@card",
                d,
                -g.rng.range(12.0, 190.0),
                g.rng
                    .pick(&["IKEA", "B&Q", "Robert Dyas", "Dunelm", "Wilko"]),
                "Household Goods",
                None,
            )?;
        }
        if g.rng.chance(0.45) {
            let d = on_day(m, g.rng.int(1, 28) as u8);
            g.spend(
                "@card",
                d,
                -g.rng.range(6.0, 38.0),
                "Boots",
                "Medical",
                None,
            )?;
        }
        if matches!(mo, 4 | 10) {
            g.spend(
                "@checking",
                on_day(m, 14),
                -g.rng.range(55.0, 220.0),
                "Bright Smile Dental",
                "Medical",
                Some("Check-up"),
            )?;
        }

        // Once a year and now and then.
        if mo == 3 {
            g.spend(
                "@checking",
                on_day(m, 8),
                -grown(495.0, 0.045, first),
                "Admiral",
                "Car Insurance",
                Some("Annual renewal"),
            )?;
        }
        if mo == 10 {
            g.spend(
                "@card",
                on_day(m, 21),
                -54.85,
                "Kwik Fit",
                "Car Repairs",
                Some("MOT"),
            )?;
        }
        if g.rng.chance(0.12) {
            let d = on_day(m, g.rng.int(1, 28) as u8);
            g.spend(
                "@card",
                d,
                -g.rng.range(140.0, 850.0),
                g.rng
                    .pick(&["Kwik Fit", "Halfords Autocentre", "Local Garage"]),
                "Car Repairs",
                None,
            )?;
        }
        if g.rng.chance(0.15) {
            let d = on_day(m, g.rng.int(1, 28) as u8);
            g.spend(
                "@checking",
                d,
                -g.rng.range(90.0, 1250.0),
                g.rng.pick(&[
                    "Pimlico Plumbers",
                    "Checkatrade Electrician",
                    "B&Q",
                    "Roofing Ltd",
                ]),
                "Home Maintenance",
                None,
            )?;
        }
        if matches!(mo, 2 | 6 | 9) {
            let d = on_day(m, g.rng.int(5, 25) as u8);
            g.spend(
                "@card",
                d,
                -g.rng.range(35.0, 140.0),
                g.rng
                    .pick(&["John Lewis", "Amazon", "Not On The High Street"]),
                "Birthdays",
                None,
            )?;
        }
        if mo == 11 || mo == 12 {
            for _ in 0..g.rng.int(2, 5) {
                let d = on_day(m, g.rng.int(5, 23) as u8);
                g.spend(
                    "@card",
                    d,
                    -g.rng.range(25.0, 220.0),
                    g.rng
                        .pick(&["John Lewis", "Amazon", "Hamleys", "Selfridges", "Argos"]),
                    "Christmas",
                    Some("Presents"),
                )?;
            }
        }
        // Holidays: summer each year (none in 2020), a short break most springs.
        if mo == 7 && y != 2020 {
            let flights = g.rng.range(380.0, 980.0);
            let hotel = g.rng.range(650.0, 1600.0);
            g.spend(
                "@card",
                on_day(m, 3),
                -flights,
                g.rng.pick(&["easyJet", "British Airways", "Jet2"]),
                "Vacation",
                Some("Flights"),
            )?;
            g.spend(
                "@card",
                on_day(m, 4),
                -hotel,
                "Booking.com",
                "Vacation",
                Some("Hotel"),
            )?;
            for _ in 0..3 {
                let d = on_day(m, g.rng.int(20, 28) as u8);
                g.spend(
                    "@card",
                    d,
                    -g.rng.range(30.0, 120.0),
                    g.rng
                        .pick(&["Restaurante Sol", "Taverna Mykonos", "Trattoria Roma"]),
                    "Vacation",
                    Some("Holiday"),
                )?;
            }
        }
        if mo == 4 && y != 2020 && g.rng.chance(0.7) {
            g.spend(
                "@card",
                on_day(m, 10),
                -g.rng.range(180.0, 520.0),
                g.rng.pick(&["Airbnb", "Center Parcs", "Premier Inn"]),
                "Vacation",
                Some("Easter break"),
            )?;
        }
        // A new car in 2021, from the car fund and savings.
        if y == 2021 && mo == 5 {
            g.transfer(
                "@savings",
                "@checking",
                on_day(m, 10),
                9000.0,
                None,
                Some("Towards the new car"),
            )?;
            g.spend(
                "@checking",
                on_day(m, 12),
                -14250.0,
                "Arnold Clark",
                "Car Replacement",
                Some("2019 Toyota Corolla"),
            )?;
            g.ed.set_budgeted(m, &g.cats["Car Replacement"].clone(), money(5600.0))?;
        }

        // Settle the month like a careful YNAB user: whatever is still to budget (or over
        // budgeted, after last month's overspending) goes into or comes out of the Emergency Fund.
        let summary = ob_engine::compute_months(&g.ed.budget()?, m);
        if let Some(last) = summary.last().filter(|s| s.month == m) {
            let available = last.available.milli() as f64 / 1000.0;
            if available.abs() >= 0.01 {
                let settled = (emergency + available).max(0.0);
                let id = g.cats["Emergency Fund"].clone();
                g.ed.set_budgeted(m, &id, money(settled))?;
            }
        }

        // Sweep anything over £3,000 in the current account into savings at the month's end.
        let end = m.next().first_day().add_days(-1);
        let current = g.balances[&g.cats["@checking"]].milli() as f64 / 1000.0;
        if current > 3500.0 {
            let sweep = ((current - 3000.0) / 50.0).floor() * 50.0;
            g.transfer(
                "@checking",
                "@savings",
                end,
                sweep,
                None,
                Some("Monthly sweep"),
            )?;
        }

        // Reconcile Checking and the credit card at the month's end, when that has passed.
        if end.to_days() < until.to_days() - 20 {
            for key in ["@checking", "@card"] {
                let id = g.cats[key].clone();
                let balance = g.balances[&id];
                g.ed.reconcile(&id, end, balance)?;
            }
        }
        eprint!("\r{}-{:02}: {} transactions", y, mo, g.count);
        m = m.next();
    }
    eprintln!();

    // What's scheduled from here on.
    let next = until.month_of().next();
    for (day, amount, payee, cat, freq) in [
        (
            25u8,
            2850.0 * 1.032f64.powi(10),
            "Acme Ltd",
            ids::IMMEDIATE_INCOME,
            Frequency::Monthly,
        ),
        (
            3,
            -grown(32.0, 0.03, until),
            "Vodafone",
            g.cats["Phone"].as_str(),
            Frequency::Monthly,
        ),
        (
            20,
            -25.0,
            "Aviva",
            g.cats["Life Insurance"].as_str(),
            Frequency::Monthly,
        ),
    ] {
        g.ed.add_scheduled(NewScheduled {
            account_id: g.cats["@checking"].clone(),
            date: on_day(next, day),
            amount: money(amount),
            payee: PayeeRef::Name(payee.into()),
            category_id: Some(cat.to_string()),
            memo: None,
            frequency: freq,
            splits: vec![],
        })?;
    }

    let report = g.ed.save()?.context("nothing was written")?;
    println!(
        "Wrote {} ({} transactions, {})",
        out.display(),
        g.count,
        report.diff_path.display()
    );
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), &target)?;
        }
    }
    Ok(())
}
