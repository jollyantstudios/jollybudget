use ob_engine::{account_balances, compute_months};
use ob_model::{Budget, Month, Transaction};
use serde_json::Value;

#[test]
fn shared_fixture_matches_mobile_budget_and_register_totals() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../test-fixtures/budget-parity.json")).unwrap();
    let base: Budget = serde_json::from_value(fixture["budget"].clone()).unwrap();
    let posted: Vec<Transaction> = serde_json::from_value(fixture["posted"].clone()).unwrap();

    for case in fixture["cases"].as_array().unwrap() {
        let mut budget = base.clone();
        if case["includePending"] == true {
            budget.transactions.extend(posted.iter().cloned());
        }
        let month: Month = case["month"].as_str().unwrap().parse().unwrap();
        let summaries = compute_months(&budget, month);
        let summary = summaries.last().unwrap();
        assert_eq!(summary.month, month);
        assert_eq!(
            summary.available.milli(),
            case["available"].as_i64().unwrap()
        );
        for (id, expected) in case["categoryBalances"].as_object().unwrap() {
            assert_eq!(
                summary.category(id).map_or(0, |row| row.balance.milli()),
                expected.as_i64().unwrap(),
                "{month} {id}"
            );
        }
        let accounts = account_balances(&budget);
        assert_eq!(
            accounts.len(),
            case["accountTotals"].as_object().unwrap().len()
        );
        for account in accounts {
            let expected = &case["accountTotals"][&account.account_id];
            assert_eq!(account.cleared.milli(), expected[0].as_i64().unwrap());
            assert_eq!(account.uncleared.milli(), expected[1].as_i64().unwrap());
            assert_eq!(account.working, account.cleared + account.uncleared);
            assert_eq!(
                account.reconciled.milli(),
                if account.account_id == "checking" {
                    500_000
                } else {
                    0
                }
            );
        }
    }
}
