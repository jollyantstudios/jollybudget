# Use the Jolly Budget CLI

Run `jb-cli guide` to read the bundled English command-line guide. Run `jb-cli --version` to check the installed version and `jb-cli --help` for its commands. Run `jb-cli COMMAND --help` for the options for that command. Quote paths and names containing spaces. The examples use ISO dates and a period for decimal amounts. On Windows, substitute your own path and shell quoting.

Close the budget in YNAB 4 before editing it with `jb-cli`. Make a backup before bulk changes. Commands that offer `--dry-run` can show the proposed write first.

## Create, inspect and back up

Use an unused destination for the new budget and an existing directory for restore.

```sh
jb-cli new-budget "Household.ynab4" --locale en_GB
jb-cli add-account "Household.ynab4" --name Checking --date 2026-12-01 --balance 250
jb-cli info "Household.ynab4"
jb-cli accounts "Household.ynab4"
jb-cli budget "Household.ynab4" --month 2026-12
jb-cli backup "Household.ynab4" "Household-backup.zip"
jb-cli restore "Household-backup.zip" "restored-budgets"
```

## Edit transactions and allocations

List transactions to find their IDs. In the examples, replace `TRANSACTION_ID` with a real ID, and use category names from your budget.

```sh
jb-cli transactions "Household.ynab4"
jb-cli edit-transaction "Household.ynab4" TRANSACTION_ID --flag Blue --check-number 105 --dry-run
jb-cli move-money "Household.ynab4" --month 2026-12 --from Restaurants --to Groceries --amount 25 --dry-run
jb-cli cover-overspending "Household.ynab4" --month 2026-12 --from Restaurants --to Groceries --dry-run
jb-cli quick-budget "Household.ynab4" --month 2026-12 --category Groceries --preset last-month-allocation --dry-run
```

If the preview is correct, rerun without `--dry-run`. Use `last-month-net-spending` to base a Quick Budget allocation on prior net spending. For transaction entry, use `add-transaction` or `add-transfer`. An outflow is a negative amount. Use `add-scheduled`, `enter-scheduled` and `approve` to manage scheduled transactions. Use `reconcile` for statement reconciliation.

## Manage accounts, categories and payees

| Command | What it does |
| --- | --- |
| `edit-account` | Rename an account or set its note. Its transfer payee follows the new name. |
| `close-account`, `reopen-account` | Close an account, hiding it in the sidebar, or reopen it. |
| `add-master-category`, `add-category` | Add a category group at the top of the list, or a category at the end of a group. |
| `rename-category`, `set-note` | Rename a category or group, or set its note. |
| `delete-category` | Delete a category no transaction uses, or an empty group with `--master`. |
| `set-arrow` | Turn a category’s overspending carry-forward on or off from a month onward. |
| `set-budget` | Set a category’s budgeted amount for a month. |
| `rename-payee`, `merge-payees` | Rename a payee, or merge payees into one. Old names become rename rules. |
| `edit-scheduled`, `delete-scheduled` | Change or delete a scheduled transaction by the ID that `jb-cli scheduled` lists. |
| `delete-transaction`, `restore-transaction` | Delete a transaction, or bring a deleted one back. Both sides of a transfer change together. |

Run `jb-cli COMMAND --help` for each command’s arguments.

## Export reports

```sh
jb-cli report "Household.ynab4" net-worth --timeframe this-year --format csv > "net-worth.csv"
```

Other report kinds are `spending-by-category`, `spending-by-payee`, `spending-trends` and `income-expense`. The default output format is JSON. Use `jb-cli report --help` for date and filter options. For budget and register exports, use `jb-cli export --help`.

## Sync manually

```sh
jb-cli cloud sign-in dropbox
jb-cli cloud list dropbox
jb-cli cloud open dropbox REMOTE_ID
jb-cli cloud sync "PATH_PRINTED_BY_CLOUD_OPEN"
```

Use the remote ID returned by `cloud list` or the exact package name. Substitute `google-drive` for `dropbox` to use Google Drive. Use `jb-cli cloud upload --help` to put a local package into a provider. For Wi-Fi, start manual pairing on mobile and run `jb-cli wifi-sync "Household.ynab4" PHONE_IP`. See [Wi-Fi sync](../sync-and-backup/wifi.md) for the full exchange.
