# Troubleshooting

> **Woz says:** Most mysteries in my ledger turn out to be a crumb counted twice, or not at all. Check the simple things first.

## The cloud budget list is empty

Confirm that the expected budget is in the provider’s **YNAB** folder and that the phone and computer use the account that can access it. Check that the folder contains the complete `.ynab4` package. If you have separate Dropbox accounts for the two apps, check which account owns the package before authorizing again.

## Dropbox authorization stays in the browser

Start a fresh authorization from Jolly Budget. If Firefox on Android shows **302 Found** after **Allow**, check Firefox’s **Open links in apps** setting or choose **Use a manual authorization code** in Jolly Budget. When using a manual code, return to the app and paste the new code into its authorization field.

## Wi-Fi pairing times out

Keep Jolly Budget open on the phone and verify that both devices use the same trusted Wi-Fi network. Begin a new pairing if the passcode expired. For manual pairing, copy the phone’s current IP and case-sensitive passcode. On iPhone or iPad, check Local Network permission. Guest networks can block devices from reaching each other. If a transaction was sent before the timeout, check the desktop register before using **Review sent transactions**.

## A linked budget is missing or read-only

Check the original folder and the linked account. If a provider folder was removed, restore that folder and retry the refresh. If you deliberately replaced it, import the replacement as a separate saved budget. Review queued changes in the original saved budget before switching.

## The register balance differs from the bank

Check the account, date and filters first. Compare the bank’s balance with the cleared balance for the same date. The working balance also includes uncleared entries. Look for missing transactions, duplicates and entries that cleared after the statement date.

## A ZIP fails to restore

Use a complete archive containing one `.ynab4` package. If the original budget is available, use **File → Export budget ZIP…** on desktop to make a fresh archive. Restore into a separate destination and compare it with your working budget.

## Google blocks or warns about Google Drive sign-in

Jolly Budget asks for access to your Google Drive so that it can open and save files it creates or is authorized to use. New budgets and recovery files go in **jolly-budget**. While the OAuth app is in testing, Google can show **Google hasn’t verified this app**, or allow only accounts the project has added as testers. In that state, Google may also ask you to sign in again after about a week. On desktop, choose **File → Open Budget… → Open from Google Drive…** again. On Android, open the budget from Google Drive again or use **Back up now** in **Settings → Cloud sync for this budget**. If your account cannot sign in, use Dropbox, iCloud Drive or [Wi-Fi sync](../sync-and-backup/wifi.md) instead.

## macOS says it cannot check Jolly Budget

The downloadable DMG is not notarized by Apple. After dragging Jolly Budget to Applications and trying to open it once, open **System Settings → Privacy & Security** and choose **Open Anyway**. See [installation](../getting-started/install.md#macos).

## Android will not install an update

An update must be signed with the same key as the app already installed. Sync or export anything you need, then uninstall the old app and install the new APK. If the installer says the app is not compatible, check that you chose the APK for your phone’s processor. See [installation](../getting-started/install.md#android).
