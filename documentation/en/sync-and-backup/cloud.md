# Sync through cloud storage

Open the same budget package on each device. Confirm its name and your provider account before linking. A separately restored or uploaded copy can diverge from the original.

> **Woz says:** My cousin across the meadow keeps the same ledger I do. Whatever I write at home, she sees by evening, as long as we both write in the same book and not in two copies of it.

## Desktop

Choose **File → Open Budget…** to find these cloud options in the budget chooser.

| Cloud option | Where to look |
| --- | --- |
| **Open from Dropbox account…** | Connects to Dropbox and opens an API-linked local copy. If you need to sign in, authorize Jolly Budget in your browser. The browser returns the authorization to the running app. The Dropbox desktop app is optional. |
| **Open from local Dropbox folder…** | Appears when a local Dropbox folder is found. Opens the package in place and lets the Dropbox desktop app sync it. Make the whole folder available offline first. |
| **Open from Google Drive…** | Signs in using a browser and opens a budget in the **jolly-budget** folder in My Drive. Return to Jolly Budget after authorizing. |
| **Open from Yandex Disk…** | Signs in using a browser and opens a budget in the **jolly-budget** folder of your Yandex Disk. |
| **Open iCloud Drive budget…** | On Mac, opens an iCloud Drive package in place. To share with the iPhone or iPad app, use **iCloud Drive → Jolly Budget → jolly-budget**. |

For API-linked budgets, **File → Sync now** exchanges changes on demand. The sidebar shows the current sync status, and **File → Cloud accounts** has a **Sign in to** or **Sign out of** entry for each provider. If you are signed out of the provider that syncs the open budget, the sidebar shows a sign-in button. Signing in again resumes the sync, including any edits you made while signed out. When a cloud operation fails, use the action in the dialog and expand **Details** if you need to share the error with support. If the upload reports a duplicate, choose **Find existing budget** to browse the provider’s copies. If an earlier upload stopped partway through, check that the existing folder contains a complete budget before opening it.

Dropbox uses `/jolly-budget` for new budgets and recovery copies. Jolly Budget also discovers budgets in legacy `/YNAB` and `/YNAB4` folders and in the Classic budget list. When you open a legacy Dropbox budget, Jolly Budget copies it into `/jolly-budget` and syncs subsequent edits there. The original remains available to YNAB Classic. Use the new copy on all devices before making further edits.

On a new Mac, enable iCloud Drive and open Jolly Budget on your iPhone or iPad with the same Apple Account first. The Mac’s iCloud budget chooser and new-budget setup use the shared Jolly Budget container once it appears.

When using a local Dropbox or iCloud Drive folder, check the storage provider’s own sync status and make the complete budget available offline. To make an older iCloud budget show up in the mobile picker, close it on other devices and move the complete package into **iCloud Drive → Jolly Budget → jolly-budget**.

## Mobile

1. Choose the provider at setup or import from **Saved budgets**. Dropbox and Yandex Disk are offered on Android and Apple mobile builds, Google Drive on Android, and iCloud Drive on Apple mobile builds configured for iCloud.
2. Authorize the account when prompted and select the budget. On Android, Dropbox usually returns to the app after you select **Allow**. When the manual code option is used, paste the code into Jolly Budget. On Apple mobile builds, follow the authorization instructions shown in the app.
3. In **Settings → Cloud sync for this budget**, review the switches. **Pull changes** gets updates for the linked budget. **Push changes** sends eligible local changes to that provider. Both switches are needed for two-way sync.
4. Leave the app open on the budget. Google Drive, Yandex Disk and iCloud Drive budgets sync when you open the app, about once a minute, and a few seconds after you enter a transaction. Syncing waits while you have another screen or a form open. To sync at once, select **Sync now** under the provider in **Settings**, which also shows the time of the last sync. Dropbox listens for changes while Jolly Budget is open. Use **Sync now** to send queued transactions to Dropbox.

To sign out on mobile, open **Settings → Cloud sync for this budget** and select **Sign out of** under the provider. **Sign in to** takes its place, so you can come back or use a different account. Signing out only affects this device: your saved budgets and queued transactions stay on it, and the cloud copy isn’t changed. Dropbox and Yandex Disk also ask you to sign in again after the app is closed. iCloud Drive follows the Apple Account set up on the device.

For Yandex Disk on mobile, select **Link Account**, allow access in your browser, and paste the authorization code into Jolly Budget. To open an existing budget, place its complete `.ynab4` folder inside `/jolly-budget` on Yandex Disk.

The Android download with **no-google** in its name leaves out Google Drive and Google’s libraries. Use it on phones without Google services, and sync with Dropbox, Yandex Disk or Wi-Fi.

Google Drive uses per-file access. Upload a budget from Jolly Budget on desktop and open the cloud copy on mobile with the same Google account. Moving files into `jolly-budget` in the Drive website does not grant the app access. If you previously connected with full Drive access, remove Jolly Budget’s old Google account connection and sign in again.

Existing cloud packages are not moved automatically. To migrate a budget, make a backup and stop syncing it on other devices. On Google Drive, upload a complete local copy through Jolly Budget. On Yandex Disk, put a complete copy in `/jolly-budget`. Then open the new copy on each device.

Yandex Disk checks a file’s revision immediately before replacing it. The API cannot make that check and replacement atomic. Finish a sync on one device before starting another.

![Android cloud settings. Dropbox is signed out. Google Drive syncs the open budget and has Sync now, Pull changes, Push changes and Sign out.](../../assets/screenshots/en/android/cloud-settings.png)

### Back up to a second provider

You can keep Dropbox as the linked provider and enable **Push changes** for Google Drive on Android to save recovery copies. That second provider receives the last local snapshot and the mobile transaction queue as a recovery file. Use **Back up now** to retry or authorize again. See [restore a recovery file](backup.md).

## Command line

The CLI supports manual Dropbox, Google Drive and Yandex Disk sync. Sign in, list budgets, open a local mirror, then run `jb-cli cloud sync` on that path to exchange changes. See the [command-line examples](../command-line/jolly-budget.md).

## Put a desktop budget in the cloud

Open the budget and use the provider’s **Upload to** action under **File → Cloud accounts**. Confirm where the resulting copy lives before opening it on mobile. If the budget is already linked, **Move to** switches which copy the computer syncs. Update your other devices to open the new copy so edits continue to arrive in the same place.

## Stop syncing a desktop budget

To keep a budget on this computer only:

1. Wait for the last sync to finish, so the copy has the latest changes from your other devices.
2. Select **File → Cloud accounts → Stop syncing…**. The same button is in **Budget Properties**.
3. Select **Choose folder…** and pick a folder that Dropbox or iCloud Drive doesn’t sync.

Jolly Budget saves a copy in that folder and opens it. The sidebar then says **Only on this computer**. If the folder already holds a budget with the same name, the new copy gets a number after its name. Versions you saved earlier stay with the synced copy.

The cloud copy is not deleted, and other devices linked to it keep syncing with each other. They no longer exchange changes with this computer. You don’t need to be signed in to stop syncing. To sync the budget again later, use **Upload to**, which creates a new cloud copy.
