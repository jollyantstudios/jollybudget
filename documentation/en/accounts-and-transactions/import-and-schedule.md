# Import and scheduled transactions

## Import a statement on desktop or CLI

Download an OFX, QFX, QIF or CSV statement from your bank. On desktop, choose **File → Import transactions…**, select the file and verify the destination account before importing. For CSV, review the mapping offered by the import dialog. In the terminal, run `jb-cli import --help` for the import options.

Review imported entries in the register. Check matches against manually entered transactions, assign missing categories and approve entries after reviewing them. If you use more than one device, confirm which budget and account received the import before importing the same statement again.

![Desktop import preview showing two example transactions, the account selector and the Import and Cancel buttons.](../../assets/screenshots/en/desktop/import-preview.png)

## Schedule recurring transactions

On desktop, use the register’s scheduled transaction controls to enter a payee, amount, account, date and recurrence. Check the upcoming date when you change a schedule. Entered occurrences appear in the register for review.

> **Woz says:** The honey merchant visits on the first of every month. I scheduled him once, and now his visit is in my plan before he knocks.

On mobile, open **Scheduled transactions** from navigation or the calendar button in a register. Use the all-accounts schedule view to enter due transactions when offered for a writable linked cloud budget. For an archive, use **Saved budgets → Enter scheduled transactions in ZIP** and export the result as a separate ZIP. Check the resulting register for entries awaiting approval.

In the CLI, use `jb-cli scheduled` to list upcoming transactions, `jb-cli add-scheduled` to create a schedule, `jb-cli enter-scheduled` to post due occurrences, and `jb-cli approve` to review the resulting entries. Use each command’s `--help` for options.

![Desktop scheduled transactions panel showing the date, frequency, payee and amount, with buttons to schedule a transaction or transfer.](../../assets/screenshots/en/desktop/scheduled-transactions.png)

![Android Scheduled transactions screen showing three upcoming monthly transactions.](../../assets/screenshots/en/android/scheduled-transactions.png)
