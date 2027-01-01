# Jolly Budget Mobile

A Flutter companion for the official YNAB 4 desktop client. The initial app reads a desktop snapshot, displays monthly category balances and account registers, and queues new transactions offline. You can edit or remove queued entries before sending them. Wi-Fi sync uses the original desktop application's manual IP and passcode dialog.

The Android and iOS builds use the shared Rust engine for synced account balances and
monthly figures, including the effect of queued transactions on category balances and Available to
Budget. Mobile adds queued edits to the synced register totals locally. Older snapshots that need
compatibility handling use Dart calculations.

## Install and pair

- Android debug APKs can be built with `flutter build apk --debug`. For a connected Android phone with USB debugging enabled, run `flutter install`.
- For iPhone, use macOS with full Xcode. Open `ios/Runner.xcworkspace`, select a signing team for Runner, and select your phone as the destination. Run from Xcode or use `flutter run -d <device-id>`. Flutter's build and signing steps are documented in its [iOS release guide](https://docs.flutter.dev/deployment/ios).

1. Put the phone and desktop on the same trusted Wi-Fi network.
2. Open the navigation drawer, select **Wi-Fi Sync** and tap **Start pairing**. On iPhone, allow Local Network access when prompted.
3. Open a disposable copy of your budget in YNAB 4 for the first test. Use **File → Sync with Mobile Device** and enter the IP address and case-sensitive passcode shown on the phone. Keep the app in the foreground.
4. After the initial snapshot loads, add a small transaction on the phone. Sync again and confirm the transaction appears once in the desktop register. The app holds transactions that have been sent but have yet to appear in an incoming desktop snapshot. If an exchange is interrupted, use **Review sent transactions** after checking the desktop register.

Pairing uses the legacy client's local HTTP protocol and expires after five minutes. Try a trusted network where the desktop can reach port 5250 on the phone. The app supports manual pairing and multiple saved budgets. Use **Saved budgets** in the drawer to name your existing budget, add another slot, or switch between them. Each slot has its own offline queue and phone-saved payee locations. Before exporting queued entries, open the matching budget on desktop because YNAB 4 requests those entries before uploading its snapshot. You can queue ordinary transactions, flagged entries, splits, and linked transfers. The editor has a dedicated amount keypad, searchable account and category choosers, and a running split remainder. The navigation drawer groups budget, off-budget, and closed accounts and links directly to their registers. The register groups entries by date and shows working, cleared, and uncleared balances. Search the register or use its filter menu to see entries that need desktop approval or are pending sync. The Wi-Fi screen shows when the active budget last received a desktop snapshot. Open **Scheduled transactions** in the drawer or use the calendar in an account register to view upcoming entries from that snapshot. Schedule edits and posting happen in YNAB 4. The budget view shows Available to Budget, collapsible category groups, and overspending carried into the next month. Category detail shows the underlying transactions and can start a new entry in that category. Choosing a known payee can fill in its saved category. The desktop protocol imports new transactions from the phone. Changes to previously synced transactions still require the desktop. Dropbox downloads are described below. Automatic LAN discovery remains pending.

## Import a budget ZIP

Make a ZIP containing one complete `.ynab4` folder from your desktop. In the drawer, open **Saved budgets → Import budget ZIP** and choose the archive. The shared Rust reader merges the snapshot and diffs into a new local budget. Wi-Fi pairing can still be used for subsequent exchanges with YNAB 4. Import creates a new local budget. To edit a budget copy, choose **Saved budgets → Edit budget ZIP** and pick the input ZIP. Choose a month and set a category allocation, move money between two categories, or change how overspending carries forward. Export the result as a new ZIP. Unzip the result to a separate folder to open it on desktop. To work on an existing transaction, open **Saved budgets → Edit transactions in ZIP**. Search the selected archive and choose approval, clearing, memo, or removal. Apply subsequent edits to the latest exported copy. The original ZIP and the active mobile budget are left intact. The APK build includes the Rust library. Install the Android NDK requested by Flutter and the Rust targets for the ABIs you build. For arm64 only, run `rustup target add aarch64-linux-android` and build with `flutter build apk --debug --target-platform android-arm64`. The default Android build also needs `armv7-linux-androideabi` and `x86_64-linux-android`.

The iOS target builds and links the reader in Xcode. Install `aarch64-apple-ios` for iPhone, `aarch64-apple-ios-sim` for Apple Silicon simulators, and `x86_64-apple-ios` if you build for Intel simulators. A full Xcode build and the iPhone file-picker flow remain unverified. [Rust iOS target guide](https://doc.rust-lang.org/rustc/platform-support/apple-ios.html)

## App lock

Enable **Settings → App lock** to require the device’s screen lock or biometrics on launch and after leaving the app. The app uses platform authentication and stores the on/off preference locally. Wi-Fi pairing still ends when the app is backgrounded.

## Nearby payees

In the transaction editor, open **Payee** to search, enter a new name, or use **Find nearby** to rank matching payees from the active budget. Enter a name and tap **Save payee location** to remember where you are. To remove a location saved on the phone, use **Settings → Saved payee locations**. Wi-Fi sync does not upload these locations. Manual payee entry works independently of location access. For iOS Swift Package Manager builds, set `BYPASS_PERMISSION_LOCATION_ALWAYS=1` when building so the location dependency uses its foreground-only configuration. [Geolocator iOS setup](https://pub.dev/packages/geolocator#ios)

## Verify changes

```sh
flutter pub get
flutter analyze
flutter test
flutter build apk --debug
```

The HTTP tests cover Basic authentication, XML export, multipart snapshot import, and interrupted exchange recovery. The desktop client fetches XML, saves imported entries, and then uploads its full snapshot. The parser also reads a real desktop-generated `Budget.yfull` fixture. The Android package builds locally. Desktop-to-phone Wi-Fi sync was verified on a physical Android phone with YNAB 4 v4.3.855 and two test budgets, including the ten-year demo. Its All Accounts balance matched the desktop total. The round-trip tests exercise transaction XML, including split lines, flags and transfer pairs, and clear the queue when the corresponding entries appear in the returned snapshot. The Jolly Budget Mobile 0.2.0 Wi-Fi round trip was also verified on a physical Android phone with YNAB 4 v4.3.855 using the ten-year demo. The Savings inflow and Credit Card-to-Mortgage transfer synced, and the Savings and Credit Card balances matched on both devices. An iOS build remains to be verified. The build host has Xcode Command Line Tools and needs full Xcode to build iOS.

## Repository layout

The Cargo workspace lives at the repository root and the Flutter app lives in `mobile/`. Run Flutter commands from `mobile/` and Cargo commands from the root. The two apps keep their own signing and release versions.

The Wi-Fi implementation currently uses a Dart projection of the snapshot because the official desktop client sends JSON and reads XML. File-package merging and the broader budgeting engine still belong in the shared Rust core.

Use **Saved budgets → Enter scheduled transactions in ZIP** to post occurrences due through today and export a separate budget ZIP. Posted occurrences appear for approval and recurring schedules advance to the next due date.

## Dropbox

On desktop, choose **File → Open Dropbox budget** to open a package already in Dropbox. To put a local budget into Dropbox, open **File → Budget Properties** and select **Copy budget to Dropbox and open it**. Jolly Budget checks the new copy before opening it and leaves the original local package in place. Dropbox syncs the files saved by Jolly Budget. Wait for Dropbox to make the full package available locally. Jolly Budget checks for newer Dropbox changes about every five seconds while the budget is open. A draft delays the refresh.

Open **Saved budgets → Import from Dropbox**. The standard build includes the project’s public Dropbox app key. The Dropbox registration uses **Full Dropbox** access and the `files.metadata.read`, `files.content.read`, and `files.content.write` permissions to sync existing budgets.

- On Android, tap **Authorize Dropbox**, then **Allow**. Dropbox's SDK returns you to Jolly Budget to select a budget. The SDK opens the Dropbox app if available or uses the system browser. If Firefox stays on a **302 Found** page, enable **Settings → Open links in apps → Ask before opening** in Firefox and start a fresh authorization. **Use a manual authorization code** is available if the browser still blocks the handoff or if you use a different app key.
- On iOS, authorize in your browser and copy the code Dropbox displays. Return to Jolly Budget and tap **Paste authorization code → Link Account**. The optional loopback flow requires registering `http://127.0.0.1:53819/dropbox/callback` in the Dropbox App Console.

Self-builds can override the public key with `--dart-define=DROPBOX_APP_KEY=<public-app-key>`. Access and refresh tokens stay in memory until the app exits.


While Jolly Budget is in the foreground, it waits for Dropbox change notifications and refreshes when Dropbox signals a change. It reconnects when you resume the app. **Refresh from Dropbox** is also available. Refresh retains pending phone transactions in the local queue. Refresh validates the folder identity and version counters. If the linked Dropbox folder disappears, automatic refresh pauses for that folder. Use **Refresh from Dropbox** after restoring the original folder, or **Import from Dropbox** to open a replacement as a separate saved budget. Pending phone transactions stay with the original saved budget. Use **Send queued transactions to Dropbox** to upload phone entries to a writable linked budget. Background Dropbox notifications are pending.

## Google Drive sync on Android

Open **Saved budgets → Import from Google Drive**, authorize the account, and select an existing `.ynab4` folder. Select **Sync Google Drive now** to download changes and upload queued transactions. Budgets imported with the earlier read-only build need to be imported again to establish a link. Finish sending any pending transactions in the previous saved copy before switching.

Enable the Drive API in Google Cloud and register an Android OAuth client with the app package and signing certificate SHA-1. If the consent screen is in testing, add your account as a test user. The app requests the `drive` scope for write access to existing packages.

Google Drive allows duplicate file names within a folder. The app checks for competing creates before and after writing and stops when names become ambiguous. Replacement writes use revision preconditions. Use **Sync Dropbox now** for a manual pull and push on a linked Dropbox budget. Dropbox continues to listen for foreground change notifications.

## Per-budget cloud sync settings

Open **Settings → Cloud sync for this budget**. The provider linked to the budget has separate **Pull changes** and **Push changes** switches. With both on, **Sync now** exchanges changes with that provider. With pull only, the phone keeps queued changes locally. Dropbox's foreground change notifications respect the pull switch.

To use Dropbox with desktop and Google Drive as a backup, open the Dropbox-linked budget, leave both Dropbox switches on, and turn on **Push changes** for Google Drive. Approve access when prompted. Jolly Budget saves recovery copies under `YNAB` in Google Drive, even if the Dropbox budget is unavailable. Each version includes the last local budget snapshot and the phone's transaction queue. Copies upload while the app is open and authorized. Use **Back up now** to retry or authorize again. Old recovery files remain in cloud storage.

Download a recovery JSON file from the provider and choose **Saved budgets → Restore cloud recovery file**. This opens a separate local budget with the saved queue. The app uses one linked provider per budget, so it never merges two independently editable cloud copies.

On first launch, choose how to set up a budget. **Open a budget on this device** opens a saved budget or a local YNAB 4 snapshot. Use **Restore a budget from ZIP** for a complete archived package. **Create a new budget** starts a local budget with the standard categories and the first account you name. Cloud options appear on supported platforms.
