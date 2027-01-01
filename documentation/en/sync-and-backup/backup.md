# Back up and restore a budget

## Export a backup ZIP

On desktop, choose **File → Export budget ZIP…** and save a copy in a folder you can find later. In the CLI, run `jb-cli backup BUDGET DESTINATION.zip`. Keep dated backups separately from your working budget.

> **Woz says:** I keep a second copy of my ledger under a different leaf. Floods happen in Antshire Holloway, and so do spilled drinks on laptops.

A complete budget ZIP is for recovery. Use **File → Export budget and register (CSV, QIF)…** on desktop, or `jb-cli export` in the CLI, when you need CSV or QIF files for another application.

## Restore a ZIP

- **Desktop.** Choose **File → Open Budget… → Restore budget ZIP…**, select the archive and choose a destination.
- **Mobile.** Choose **Restore a budget from ZIP** at setup, or use the ZIP import action under **Saved budgets**.
- **CLI.** Run `jb-cli restore ARCHIVE DIRECTORY` with an existing destination directory.

Use a separate destination when comparing a restored version with your current file. Open the restored package, then check the accounts, latest transactions and monthly balances before switching devices to it.

![Android file picker filtered to the documentation demo budget ZIP.](../../assets/screenshots/en/android/zip-picker.png)

## Restore a mobile cloud recovery file

Download the recovery JSON from its provider. On mobile, open **Saved budgets → Restore cloud recovery file** and select it. The restored copy opens as a separate saved budget with the recorded snapshot and queue. Review both before attempting to send transactions again.

## Keep ZIP edits as a separate copy

Mobile ZIP editors write a new archive. Apply additional archive edits to the latest exported ZIP. To review the result on desktop, restore that ZIP into a separate folder and open the restored budget.

## Use a desktop budget’s built-in history

Choose **File → Save a Version** to save a dated snapshot in the budget package. For a local budget, choose **File → Load Another Version**, select a timestamp, and confirm. Jolly Budget saves the current state before loading the older version. API-linked cloud budgets can save versions locally.

Use **File → Make a Fresh Start…** to retain the account, category and schedule setup while clearing budget history. Choose the date range carefully and keep the saved copy of the original. After a partial reset, compare each account with its bank balance and reconcile as needed.

![Desktop Fresh Start confirmation with the date cutoff and a summary of how the budget changes.](../../assets/screenshots/en/desktop/fresh-start.png)

## Save and load mobile budget versions

Open **Saved budgets → Save a Version** to save the current budget and its transaction queue on this device. To revisit it, choose **Saved budgets → Load Another Version**, select a timestamp, and enter a name for the copy. The original budget and its cloud link stay available in **Saved budgets**.
