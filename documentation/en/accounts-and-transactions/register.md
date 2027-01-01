# Accounts and transactions

## Add and organize accounts

On desktop, select **Add Account**. Enter the account name, its current balance and the date of that balance, then select an account type. Budget accounts contribute to the money you plan with. Off-budget accounts track balances such as investments or mortgages outside your spending plan. Use the account’s menu to edit, close or reopen it. On mobile, a new budget starts with the first account you name. To work with accounts already in a budget, use **All Accounts** or choose an account from navigation.

![Desktop Create a New Account dialog showing the name, current balance, balance date, account type and budget status.](../../assets/screenshots/en/desktop/add-account.png)

## Enter and find transactions

1. Open an account register and choose **Add a new transaction** under the list. On a phone, the same button is at the foot of the register and the budget. You can also add one from a category.
2. Enter the amount, direction, date and payee. Choose a spending category or the appropriate income month where offered.
3. Add a memo, flag or check number as needed. For a purchase covering several categories, add split lines until their amounts equal the transaction total. If the category you need doesn’t exist yet, choose **Add Category** at the bottom of the desktop category list, then select the new category from the list.
4. For money moving between your accounts, choose a **Transfer** and the other account. On a phone, transfers are at the top of the payee list. The matching entry represents the other side of the transfer.
5. Save and check the register and category balance. Mobile keeps unsent entries in the active budget’s queue until you sync.

See [mobile transaction entry examples](mobile-entry-examples.md) for the category and payee pickers, transfer fields and split line editor.

Search the register, or press Ctrl+F (Command+F on macOS) on desktop, and narrow it by the available date and status filters. On a phone, select the search button at the top of the register to show the search box and filters. Select it again to clear and hide them. Select a transaction to view its details. On desktop, select one or more rows to use the available **Edit Transactions** actions. On mobile, select a queued entry to edit it before sending, or choose **Remove** there to delete it. An existing cloud transaction can offer **Edit** when the linked budget allows both pull and push. Use **Edit transactions in ZIP** for supported changes to an archive.

![Android transaction form showing a large amount above the payee, category, account and date, with a Save button.](../../assets/screenshots/en/android/transaction-editor.png)

![Desktop account register showing dated transactions, the approval banner, cleared markers and account balances.](../../assets/screenshots/en/desktop/account-register.png)

![Desktop register with an orange-outlined entry row for date, payee, category, memo, outflow and inflow, above the Save and add another, Save and Cancel buttons.](../../assets/screenshots/en/desktop/transaction-entry.png)

![Android Credit Card register with working, cleared and uncleared balances and recent transactions.](../../assets/screenshots/en/android/account-register.png)

![Android register filter menu with All transactions, Needs approval and Pending sync.](../../assets/screenshots/en/android/register-filters.png)

![Android transaction details showing the transfer amount, date and uncleared status.](../../assets/screenshots/en/android/transaction-detail.png)

## Understand balances and reconcile

The cleared balance includes entries confirmed by the bank. Uncleared entries include pending payments or deposits. The working balance includes both. Approval lets you review entries from imports or schedules and is separate from clearing.

On desktop, open the account register and compare the cleared balance with the bank’s balance for the same date. Check for missing entries, duplicates or entries marked cleared too early. When the balances agree, choose **Reconcile Account**, enter the date and your account balance on that date, and choose **Reconcile**. This marks the cleared transactions up to that date as reconciled. If a difference remains, it’s entered as an adjustment at the same time.

> **Woz says:** Once a month I count the seeds in the jar and compare them with my ledger. When they don’t match, it’s almost always a crumb I forgot to write down, not a thief. On mobile, use the register to review balances and clearing status. To reconcile from a terminal, run `jb-cli reconcile --help`.

![Desktop Reconcile Account dialog asking what date to reconcile against and the account balance on that date.](../../assets/screenshots/en/desktop/reconcile-account.png)

## Manage payee names

On desktop, use **Go → Go to Payee Settings** (Ctrl+Y, or Command+Y on macOS), or **Edit Payees** at the bottom of the payee list in a transaction, to rename a payee or combine duplicates into a selected payee. Review the destination before combining. The old names become rename rules that can recognize them on later imports.

![Desktop Payee Settings window with a payee search box and list.](../../assets/screenshots/en/desktop/payee-settings.png)
