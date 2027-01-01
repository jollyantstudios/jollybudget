# Jolly Budget

Jolly Budget is a Rust desktop app and a Flutter mobile companion for **YNAB 4** budgets
(`.ynab4`). It is independently developed.

Desktop opens and edits YNAB 4 packages, merges changes from other devices, and saves edits as
versioned diffs. Mobile opens budget snapshots and ZIPs, shows balances, and queues transactions
offline. The apps share the Rust package reader, ZIP validation, and budget calculations.

[Read the Jolly Budget user guide](documentation/en/README.md).

[Read the YNAB 4 file format specification](documentation/ynab4-format.md).

## Layout

| Path | What it does |
| --- | --- |
| `crates/ob-model` | Entities, reserved IDs, `Money` (integer milliunits), dates, version vectors. No I/O. |
| `crates/ob-format` | Opens a `.ynab4` package (`Budget.ymeta`, devices, `Budget.yfull`, `.ydiff` files) and saves edits as this device's diffs. Reads and writes budget ZIPs. |
| `crates/ob-import` | Reads bank files: OFX/QFX (SGML or XML), QIF and CSV. No budget knowledge. |
| `crates/ob-app` | The app's state and edits, with no UI code (used by the desktop app). |
| `crates/ob-desktop` | The Jolly Budget desktop app (`jolly-budget-desktop`). |
| `crates/ob-engine` | Budget maths: category balances, carryover, overspending, Available to Budget, account balances. |
| `crates/ob-cli` | The `jb-cli` command. |
| `crates/ob-mobile` | Rust FFI bridge for Android and iOS archive operations, cloud sync and budget calculations. |
| `crates/ob-sync` | Provider-neutral cloud sync: a phone mirrors a `.ynab4` package and syncs as a YNAB device. |
| `crates/ob-cloud` | Cloud providers: Dropbox, Google Drive and Yandex Disk over their web APIs with OAuth, iCloud Drive folders, and the sync driver that runs `ob-sync` against them. |
| `mobile/` | [Flutter app and build instructions](mobile/README.md). |
| `localization/` | Shared language names and standard category mappings. |
| `test-fixtures/` | Synthetic budget fixtures used by Rust and Flutter tests. |

## Development checks

Run `cargo test --workspace --locked` from the repository root and `flutter test` from
`mobile/`. Run `python3 scripts/generate_mobile_localizations.py --check` from the root
to verify the generated mobile localization catalog.

## Desktop app

Use **File → New Budget**, **Open Recent**, **Export budget ZIP**, or **Restore budget ZIP**
to manage budget packages. Mobile syncs Dropbox budgets as a YNAB device, as YNAB
Classic's mobile app did: it imports other devices' changes and uploads its own. It also keeps
manual Wi-Fi pairing for sending queued transactions to legacy YNAB 4.

### Cloud budgets on the desktop

Choose **File → Open…** to see the cloud options.

| Open budget dialog | How it syncs |
| --- | --- |
| **Open from local Dropbox folder…** | A budget in the folder the Dropbox desktop app keeps in sync, opened in place. |
| **Open from Dropbox account…** | Dropbox's web API, with no Dropbox app needed. Approve access in the browser and it returns to Jolly Budget automatically. |
| **Open from Google Drive…** | Google Drive's web API. Sign in through the browser; budgets are in `jolly-budget` in My Drive. |
| **Open from Yandex Disk** | Yandex Disk's web API. Sign in through the browser and choose a budget from `/jolly-budget`. |
| **Open iCloud Drive budget…** (Mac) | A budget in iCloud Drive › Jolly Budget › jolly-budget (the shared iPhone and iPad folder), opened in place. |

Budgets opened through Dropbox, Google Drive or Yandex Disk sign-in are kept as a local copy under the
settings folder (`cloud/`). The computer syncs that copy as one more YNAB device through
`ob-sync`, the same engine the phone uses: when the budget opens, a few seconds after each
edit, every minute, and from **File → Sync now**. The status bar shows the last sync, and
"read-only" when another device has taken over this computer's registration. Sign-ins are
saved in `cloud-accounts.json` in the settings folder, which only you can read, and
**File → Cloud accounts** signs out.

Setup:

- **Dropbox:** the app has Jolly Budget's Dropbox app key built in (the one
  the phone uses). Set `OB_DROPBOX_APP_KEY` to use a different Dropbox app with
  `files.content.read`, `files.content.write` and `files.metadata.read`. The sign-in uses PKCE and requires the exact redirect URI
  `http://127.0.0.1:53819/dropbox/callback` in the Dropbox App Console. No app secret is needed.
- **Google Drive:** nothing to set up. The app has the Jolly Budget project's *Desktop app*
  OAuth client built in (`BUILT_IN` in `crates/ob-cloud/src/gdrive.rs`). Google allows browser
  sign-in back to the app (a loopback redirect) only for Desktop app clients, and treats an
  installed app's client secret as not confidential; the sign-in also uses PKCE. To use another
  Desktop app client, save its JSON as `google-client.json` in the settings folder, or set
  `OB_GOOGLE_CLIENT_ID` and `OB_GOOGLE_CLIENT_SECRET`. Both desktop and Android request `drive.file` and use `jolly-budget` in My Drive.
  Keep their OAuth clients in the same Google Cloud project for cross-device access. While the project's
  consent screen is in testing, only its test users can sign in.
  Android uses Google Play services to authorize Drive. Its OAuth client is registered in
  Google Cloud for `com.jollyant.jollybudget` and the SHA-1 of the certificate that signs
  the installed APK.
- **Yandex Disk:** register `http://127.0.0.1:53820/yandex/callback` for desktop and
  `https://oauth.yandex.ru/verification_code` for the mobile code-paste flow in the
  Yandex OAuth registration. Enable `cloud_api:disk.read` and `cloud_api:disk.write`.
  Both apps use the public client ID and PKCE. If Yandex expires or revokes the token,
  connect the account again.
- **iCloud Drive:** nothing to set up. macOS keeps the folder in sync.

```sh
cargo run -p ob-desktop --release -- "path/to/My Budget~1234ABCD.ynab4"
cargo run -p ob-desktop --release -- BUDGET --account Checking   # start on a register
cargo run -p ob-desktop --release -- BUDGET --import statement.ofx  # import a bank file
cargo run -p ob-desktop --release -- statement.ofx    # import into the last budget opened
```

### Packages and releases

Use **Actions → Build all platforms → Run workflow** to build every package for a branch and download the resulting artifacts. To create draft GitHub releases, push the version tags from the commit you want to build.

Manual build filenames include the version followed by the short commit SHA. Tagged release filenames use the version alone. To bump a release, run `scripts/bump-version.py`. It suggests the next version of each product, updates the version sources below, `Cargo.lock` and the mobile build number, and prints the commands to commit and tag it.

| Tag | Version source | Downloads |
| --- | --- | --- |
| `desktop-v<version>` | `Cargo.toml` | Universal macOS DMG, Windows x64 MSI and portable ZIP, Linux x86-64 DEB and RPM |
| `mobile-v<version>` | `mobile/pubspec.yaml`, before the `+` | Signed Android APKs and AAB, APKs without Google libraries, plus a signed iOS IPA or unsigned app ZIP |
| `cli-v<version>` | `crates/ob-cli/Cargo.toml` | Standalone Jolly Budget CLI archives for macOS (Apple Silicon and Intel), Linux x86-64 and Windows x64 |

Each product has its own version. For mobile 0.18.0, set the pubspec version to `0.18.0+20` or use a build number higher than the last one you distributed. Tag the committed version `mobile-v0.18.0` and push it. Review and publish the draft releases in GitHub when their checks pass. App store submission is separate.

The desktop and mobile release workflows regenerate the offline guide. Pushes and pull requests also run the Rust tests, Flutter analysis and Flutter tests.

To build the packages yourself, [generate the desktop help archive](documentation/README.md#offline-app-help) first.

- **Linux:** `cargo build --release -p ob-desktop -p ob-cli`, then `cargo deb --no-build -p ob-desktop` and
  `cargo generate-rpm -p crates/ob-desktop` (`cargo install cargo-deb cargo-generate-rpm`).
- **macOS:** `scripts/package-macos.sh` builds both architectures, joins them with `lipo` and
  writes `target/dist/Jolly-Budget-<version>-macos-universal.dmg`. It needs both Rust targets:
  `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
- **Windows:** `scripts\package-windows.ps1` writes the `.msi` and the portable `.zip` to
  `target\dist`. It needs the WiX Toolset v6: `dotnet tool install --global wix --version 6.0.2`.

Every package includes the licences, with `OFL.txt` for the app's font.

#### Installing on a Mac

The `.dmg` is ad-hoc signed, not signed with an Apple Developer ID or notarised, so macOS blocks
it the first time. Open the disk image and drag **Jolly Budget** to Applications, then open it
once; when macOS says it cannot check the app, open **System Settings → Privacy & Security**
and choose **Open Anyway**. Alternatively, run
`xattr -dr com.apple.quarantine "/Applications/Jolly Budget.app"`.

To sign and notarise later, add the `MACOS_*` and `APPLE_*` secrets listed at the top of
`release-desktop.yml`; the script picks them up (locally, set the same environment variables).

#### Opening a budget from Finder

After installing Jolly Budget, double-click a `.ynab4` package to open it. If Finder currently sends that type to YNAB 4, select a package, choose **File → Get Info**, select **Jolly Budget** under **Open with**, then click **Change All**. To open one budget with Jolly Budget, use Finder’s **Open With** menu.

#### iOS signing

The mobile workflow always builds the iOS app. For an installable IPA, configure these GitHub Actions secrets:

- `IOS_CERTIFICATE_BASE64` and `IOS_CERTIFICATE_PASSWORD` for the Apple Distribution signing identity exported as a password-protected `.p12`.
- `IOS_PROFILE_BASE64` for the distribution provisioning profile for `com.jollyant.jollybudget`. Enable iCloud Documents and include `iCloud.com.jollyant.jollybudget` when creating the profile.
- `IOS_EXPORT_OPTIONS_BASE64` for an Xcode export options plist. Set its destination to `export` and match the team, export method, signing certificate and provisioning profile to the intended distribution channel. For an App Store Connect import, export for distribution and upload the IPA separately.

Encode each file as base64 before adding it as a secret. With no iOS signing secrets, the workflow provides a clearly labeled unsigned app ZIP for build verification.

#### Android signing

Release builds are signed with an upload key that you create once and keep safe:

```sh
keytool -genkeypair -v -keystore upload.jks -keyalg RSA -keysize 4096 -validity 10000 -alias upload
```

Locally, create `mobile/android/key.properties` (never committed) with `storeFile`,
`storePassword`, `keyAlias` and `keyPassword`. For GitHub Actions, add the repository secrets
`ANDROID_KEYSTORE_BASE64` (`base64 -i upload.jks`), `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`. Without `key.properties`, release builds use the
debug key.

#### Android without Google

`scripts/build-local.sh android-no-google` and the release workflow also build
`Jolly-Budget-<version>-android-no-google-<abi>.apk` and a `-universal.apk`, for F-Droid, Huawei AppGallery and phones
without Google. These APKs have no Google Drive and contain none of Google's closed-source libraries. Location
comes from Android's own location service and QR codes are read with ZXing. The app ID, version and
signing key are the same as the standard app's, so either can be installed over the other.

`scripts/build-android.sh no-google <output folder> <label>` makes this build. It passes
`--dart-define=GOOGLE=false`, which hides Google Drive in Dart (`googleLibraries`), compiles
`src/noGoogle` instead of `src/google` and drops the Google dependencies in Gradle. While it runs,
`mobile/pubspec_overrides.yaml` swaps two plugins for the ones in
[`packages/no-google`](packages/no-google/README.md). Gradle stops the build if a Google
library comes back through another plugin. F-Droid builds apps from source itself, so publishing
there also needs a recipe in its `fdroiddata` repository that runs the same steps.

#### Publishing to the stores

**Actions → Publish to stores** sends the files of a `mobile-v<version>` GitHub release, draft or
published, to Google Play and Huawei AppGallery. It never runs by itself. By default each store
gets a draft that you check and release in its console. The first version of the app has to be set
up by hand in both consoles.

| Store | File | Repository secrets |
| --- | --- | --- |
| Google Play | `…-android.aab` | `PLAY_SERVICE_ACCOUNT_JSON` |
| Huawei AppGallery | `…-android-no-google-universal.apk` | `HUAWEI_CLIENT_ID`, `HUAWEI_CLIENT_SECRET` |

**Each release**

1. Run `scripts/bump-version.py`, then commit and push the tag with the commands it prints. It raises
   the mobile build number too: both stores refuse one they already have.
2. When **Release mobile** has finished, install an APK from the draft release and try it.
3. Run **Publish to stores** with the tag. Choose the Google Play track, what to do on AppGallery,
   and write what's new.
4. Check the draft in Play Console and AppGallery Connect and release it there. To skip this step,
   choose **release** and **submit** in step 3.

The same from a Mac, after `scripts/build-local.sh docs android android-no-google`:

```sh
export GOOGLE_APPLICATION_CREDENTIALS=~/keys/play-service-account.json
scripts/publish-google-play.py target/local-release/Jolly-Budget-<version>-android.aab --track internal

export HUAWEI_CLIENT_ID=… HUAWEI_CLIENT_SECRET=…
scripts/publish-huawei.py target/local-release/Jolly-Budget-<version>-android-no-google-universal.apk
```

Keep both keys outside the repository.

**Google Play, once**

1. Create the app in [Play Console](https://play.google.com/console), as a free app.
2. Under **Internal testing**, create a release and upload the first `.aab` by hand. This registers
   `com.jollyant.jollybudget`.
3. Decide who holds the app signing key before the first open test or production release. Google
   makes a new one unless you provide yours on the Play app signing page. With your own key, the
   Play and GitHub downloads have the same signature. With Google's, changing from one to the other
   means uninstalling first.
4. Google Drive sign-in only works for certificates that Google Cloud knows. Copy every SHA-1 under
   **App signing key** on the Play app signing page, and add an Android OAuth client for each, with
   the package name `com.jollyant.jollybudget`, in the Google Cloud project the app already uses.
   Keep the existing client for the GitHub downloads. Test Drive with a copy installed from Play.
   The project's consent screen must also be in production, or only its test users can sign in.
5. Fill in the store listing and **App content**: privacy policy URL, data safety, content rating,
   target audience and financial features. The app uses the camera to scan the pairing code, and
   location only when someone looks for nearby payees or saves one.
6. For uploads from GitHub, enable the **Google Play Developer API** in Google Cloud, create a service
   account there and make a JSON key for it. In Play Console, open **Users and permissions**, invite
   the service account's email address and give it release permissions for this app only. Save the
   whole JSON file as the secret `PLAY_SERVICE_ACCOUNT_JSON`.
7. A personal developer account created after 13 November 2023 needs a closed test with at least 12
   testers for 14 days in a row before Google allows a production release. Internal testing does
   not count.

Until the app has been reviewed for the first time, Google Play accepts only drafts from the API.

**Huawei AppGallery, once**

1. Register and verify a developer account at
   [AppGallery Connect](https://developer.huawei.com/consumer/en/service/josp/agc/index.html).
2. Under **My apps**, create an Android app with the package name `com.jollyant.jollybudget`.
3. Fill in the app information: listing, category, privacy policy URL, content rating, and the
   countries and regions, which must be set before the first upload. Mainland China has extra legal
   requirements, so leave it out at first.
4. Under **Users and permissions → API key → Connect API**, create an API client. Choose **N/A** as
   its project, since other clients are refused with error 403, and a role that can update and
   submit apps, such as **App administrator**. Save its ID and key as `HUAWEI_CLIENT_ID` and
   `HUAWEI_CLIENT_SECRET`.
5. Upload the first `…-no-google-universal.apk` with **Publish to stores**, then finish and submit the
   version in AppGallery Connect. Explain to the reviewer that a budget can be created on the phone,
   without an account.

Unless you turn on AppGallery's App Signing service, its copy keeps our signature, so it can replace
any APK from GitHub of the same version.

A window drawn with egui (`crates/ob-desktop`) on top of `crates/ob-app`, which holds all the
state and has no UI code (so it is tested headless). It follows YNAB 4's look, with similar
colours, and dates and money in the budget's own locale (en_GB: 01/10/26,
£2,858.18):

- **Sidebar**: Budget and All Accounts with the total; Budget and Off-Budget account groups
  (collapsible, with totals), a boxed count of transactions to approve beside each account, and
  **Add Account**, plus **Close Account…** and **Reopen Account** in the account row menu.
- **Register**: the "N Transactions need to be approved — Show" banner; **Edit Transactions ▾**
  for ticked rows (approve, mark cleared or uncleared, delete), **Import**, calendar date filters,
  **Hide reconciled**, and search (**⌘F** on macOS); the grid
  (tick, flag, date, payee, ⓘ, category, memo, outflow, inflow, cleared) with unapproved rows in
  bold and an ⓘ menu to approve them, "This needs a category", splits that open with ▸, and the
  bank's and your sides ("Bank:" / "Yours:") under a matched import until it is approved;
  **Add a new transaction** and **Make a transfer** (a known payee fills in its last category,
  amount and memo); **Scheduled Transactions**, Cleared Balance + Uncleared Transactions =
  Working Balance, and **Reconcile Account**.
- **Scheduled pane**: date, frequency, payee, category, memo, outflow, inflow; **Schedule a new
  transaction** and **Schedule a transfer**; double-click (or right-click → Edit) to change a
  scheduled transaction, right-click to delete. Scheduled transfers can't be edited yet.
- **Budget**: the month strip (click a month; the current month has YNAB 4's yellow corner),
  as many months side by side as fit, each with its dark summary box ("Not Budgeted in Aug …
  = £10.00 Available to Budget") and column totals; the category list with collapsible master
  categories and **+** to add one; buttons to open and close every master category; click a
  category's (or master's) name to rename it, edit its note or delete it, as YNAB 4 does;
  Hidden Categories always last; Budgeted typed in place; balances as plain figures, red pills
  when overspent (with the arrow when overspending is carried forward; right-click a balance to
  set it) and a grey 0.00 when money moved through the category that month; "Overbudgeted"
  when Available to Budget is negative.
- **Reports**: Spending By Category and Spending By Payee (donut with labels), Spending Trends
  (stacked monthly bars), Income v. Expense (months across, rows that open) and Net Worth (debts,
  assets and the net worth line; the legend follows the mouse), with the dark list beside each
  (it scrolls, the total staying in view); a Timeframe popover (the five presets, or From and
  Through months), Categories, Payees and Accounts filters; **Export** saves the report as CSV.
- **Transfers** show YNAB 4's grey ⇄ beside the payee in the register.
- **Register columns** sort when clicked, as in YNAB 4.

Like YNAB 4, opening a budget enters scheduled transactions that have come due (by the
computer's local date), waiting for approval. **Import** in a register (or File ▸ Import
transactions…) reads an OFX/QFX, QIF or CSV file and asks, as YNAB 4 does, which account each
account in the file goes into (remembered for OFX), how the dates are written when the file
could be read more than one way, and whether to import memos or swap payees and memos, with
YNAB 4's preview and its "Include transactions dated before account start date" option, then
shows YNAB 4's "Import successful" summary. Opening a bank file with the app imports it into the
last budget. Every edit is saved at once as its own diff (ticking several rows and choosing an
action saves one diff). The last budget opened is reopened next time.

The text is set in OB Sans, a renamed subset of Adobe's Source Sans 3 (SIL Open Font License;
see `crates/ob-desktop/assets/fonts/`), since YNAB 4's Myriad Pro is not free.

**File → Export budget ZIP…** saves the open budget for import into Jolly Budget Mobile.
The ZIP contains the budget metadata, active snapshots and diffs, and device records.

In the budget grid, right-click a category balance and choose **Move Money…** to move an allocation
to another category in that month.

**Appearance** offers nine accent colors and a custom accent with a live preview.
The app remembers the applied scheme across launches.

## Build and run

```sh
cargo build --release
./target/release/jb-cli info    "path/to/My Budget~1A2B3C4D.ynab4"
./target/release/jb-cli accounts "path/to/My Budget~1A2B3C4D.ynab4"
./target/release/jb-cli budget  "path/to/My Budget~1A2B3C4D.ynab4" --month 2016-09
./target/release/jb-cli dump    "path/to/My Budget~1A2B3C4D.ynab4" > merged.json
```

### Create, back up, and sync from the CLI

```sh
jb-cli new-budget "Household~1A2B3C4D.ynab4" # optional --locale en_GB
jb-cli backup "Household~1A2B3C4D.ynab4" household.zip
jb-cli restore household.zip ./backups                   # existing destination directory
jb-cli wifi-sync "Household~1A2B3C4D.ynab4" 192.168.1.20 # phone IP
```

For Wi-Fi, put both devices on the same trusted network. On the phone, open
**Wi-Fi Sync** and choose **Start pairing**. Enter the passcode when the CLI
prompts for it. The command imports queued phone changes and returns an updated
snapshot to the phone.

```sh
jb-cli cloud sign-in dropbox
jb-cli cloud list dropbox
jb-cli cloud open dropbox REMOTE_ID
jb-cli cloud upload dropbox "Household~1A2B3C4D.ynab4"
jb-cli cloud sync LINKED_BUDGET
jb-cli cloud sign-out dropbox
```

Use `google-drive` for Google Drive. The CLI shares the desktop app's cloud
accounts and settings. Dropbox reads `OB_DROPBOX_APP_KEY`. For Google Drive,
enable the Drive API and save a Desktop app OAuth credential as
`google-client.json` in the Jolly Budget settings directory, or set
`OB_GOOGLE_CLIENT_ID` and `OB_GOOGLE_CLIENT_SECRET`.

Use the local mirror path printed by `cloud open` or `cloud upload` for edits
and `cloud sync`. Each sync pulls remote changes and pushes local changes once.
On macOS, pass a budget in iCloud Drive directly to the CLI and macOS handles
file sync.

For a large budget to try things on, `cargo run -p ob-cli --release --example demo_budget --
"Demo~3F76EF73.ynab4"` builds ten years (December 2016 to November 2026, about 8,400
transactions) of a made-up household from YNAB 4's empty budget, in about five minutes
(`--seed N` for another household, `--until YYYY-MM-DD` to stop earlier).

Use `jb-cli report BUDGET REPORT --from 2026-01 --to 2026-11` for JSON reports.
Add `--format csv` for the desktop CSV layout with ISO month labels. Use
`--timeframe last-year` or another desktop preset in place of explicit dates.
Report names are `spending-by-category`, `spending-by-payee`, `spending-trends`,
`income-expense`, and `net-worth`. Use `--account`, `--exclude-master`, or
`--exclude-payee` to narrow the report. Category and payee exclusions can be
repeated.

Edit and inspect a budget with these commands:

```sh
jb-cli transactions     BUDGET [--account NAME] [--month 2026-11]       # IDs for delete-transaction
jb-cli set-budget       BUDGET --month 2026-11 --category "Everyday Expenses: Groceries" --amount 25
jb-cli move-money       BUDGET --month 2026-11 --from Groceries --to Fuel --amount 25
jb-cli cover-overspending BUDGET --month 2026-11 --from Fuel --to Groceries
jb-cli quick-budget     BUDGET --month 2026-11 --category Groceries --preset last-month-net-spending
jb-cli set-arrow        BUDGET --month 2026-12 --category "Rent/Mortgage" on|off|inherit
jb-cli add-transaction  BUDGET --account "Checking" --date 2026-11-20 --amount -12.34 \
                    --payee "Corner Shop" --category Groceries [--memo TEXT] [--cleared]
jb-cli add-transaction  BUDGET --account "Checking" --date 2026-11-21 --amount 500 --payee Employer --category income
jb-cli add-transaction  BUDGET --account "Checking" --date 2026-11-04 --amount -60 --payee Supermarket \
                    --split "-45|Groceries|food" --split "-15|Household Goods"
jb-cli add-account      BUDGET --name "Checking" --type Checking --balance 1000 --date 2026-11-01 [--off-budget]
jb-cli add-transfer     BUDGET --from "Checking" --to "Savings" --date 2026-11-02 --amount 200 \
                    [--category NAME]   # needed only between on-budget and off-budget accounts
jb-cli delete-transaction BUDGET <transaction ID>   # both sides of a transfer; a split with its lines
jb-cli edit-transaction  BUDGET <transaction ID> [--date D] [--amount A] [--payee P] [--category C] \
                     [--memo M] [--flag Red] [--check-number 103] [--cleared|--uncleared] [--split "AMOUNT|CATEGORY|MEMO" ...]
jb-cli add-master-category BUDGET "Hobbies"
jb-cli add-category      BUDGET --master "Hobbies" "Climbing"
jb-cli rename-category   BUDGET "Hobbies: Climbing" "Bouldering"      # --master to rename a master category
jb-cli set-note          BUDGET "Monthly Bills: Rent/Mortgage" "due on the 1st"   # "" removes it
jb-cli delete-category   BUDGET "Bouldering"     # only if no transaction uses it; --master for an empty master
jb-cli close-account     BUDGET "Savings"        # reopen-account to undo
jb-cli scheduled         BUDGET [--through 2027-01-31]   # scheduled transactions and their due dates
jb-cli add-scheduled     BUDGET --account Checking --date 2026-12-01 --amount -750 --repeat Monthly \
                     --payee Landlord --category "Rent/Mortgage" [--split ...]
jb-cli add-scheduled     BUDGET --account Checking --to Savings --date 2026-12-27 --amount 100   # a transfer
jb-cli edit-scheduled    BUDGET <scheduled ID> [--date D] [--amount A] [--repeat R] [--memo M] ...
jb-cli delete-scheduled  BUDGET <scheduled ID>
jb-cli enter-scheduled   BUDGET [--today 2026-11-27]   # enter what is due, as YNAB 4 does on opening
jb-cli approve           BUDGET <transaction ID>... | --all
jb-cli reconcile         BUDGET "Savings" --balance 490 [--date 2026-11-26]
jb-cli import            BUDGET statement.ofx [--account Checking]   # OFX/QFX, QIF or CSV
jb-cli import            BUDGET export.qif --account Savings --date-format DD/MM/YYYY \
                     [--no-memos] [--swap-payee-memo] [--include-before-start]
```

`cover-overspending` moves exactly the shortfall and requires the source
category to have enough available. `quick-budget` replaces the selected
category's allocation with `last-month-allocation` or
`last-month-net-spending`. Net refunds produce a zero allocation.
Use `--dry-run` to preview an edit. To clear a transaction flag or check number,
pass an empty value to the corresponding option on `edit-transaction`.

`import` needs `--account` for each account in the file (in order) unless it is an OFX account
imported before. QIF and CSV files don't say how they write dates: if more than one of
MM/DD/YYYY, DD/MM/YYYY and YYYY/MM/DD reads every date, it asks for `--date-format`. A CSV needs
a header row naming its columns: Date, Payee, Category, Memo, and either Outflow and Inflow or
Amount (YNAB 4's own CSV layout).

Add `--dry-run` to any of them to print the diff without writing it. Categories can be given as
`"Master: Category"`, a unique category name, or an ID; income as `income` (this month) or
`income:next-month`. Payees are matched by name in any case, or created. A new account gets its
transfer payee and a cleared Starting Balance transaction (income for this month when on budget),
as in YNAB 4; an on-budget debt account with a negative balance isn't supported yet (it needs a
Pre-YNAB Debt category). Split lines are written inside their transaction, as YNAB 4 does.

`edit-transaction` changes only what it is given (`""` removes a payee, category or memo). New
split lines reuse the IDs of the old lines in order and delete any left over, and giving a
category un-splits a split, as YNAB 4 does. For a transfer, a new date or amount (given for the
side named) changes both sides; only the on-budget side of a transfer to an off-budget account
has a category. A payee's autofill (last amount and category) follows each transaction, and a
new category or master category goes at the end of its list with YNAB 4's sort-index scheme.

### How edits are saved

`jb-cli` joins the budget as one more device, exactly as a second YNAB 4 install would:

- On first use it creates this computer's identity (a GUID) in
  `~/Library/Application Support/jolly-budget/device.json` on macOS
  (`~/.config/jolly-budget/` elsewhere; `OB_CONFIG_DIR` overrides).
- In each budget it takes the next free device letter (C if YNAB has been used on A and B).
- Each save writes one `<start>_<device>-<n>.ydiff` into its own device folder, plus its
  `devices/<letter>.ydevice`. It never changes another device's files or any `Budget.yfull`.
- It refuses to save if the budget changed on disk after it was read, and re-reads the budget
  after saving to check every change landed.

**Close the budget in YNAB 4 before editing it with `jb-cli`.** YNAB 4 picks up the changes the next
time it opens the budget. Try edits on a copy first.

## Tests

```sh
# One-time: turn the reference repository's history into test snapshots.
git clone https://github.com/jackturnbull/ynab4-file-structure.git ../ynab4-file-structure
scripts/extract-corpus.sh ../ynab4-file-structure corpus

cargo test
```

`corpus/` is git-ignored. Without it, the corpus tests skip and the unit tests still run.
Set `OB_CORPUS` to point at another folder of snapshots.

`test-budgets/` (also git-ignored) holds corpus snapshots that were opened in YNAB 4 on a
second computer, so they are real two-device budgets, and copies edited by `jb-cli` and then checked
(and sometimes edited again) in YNAB 4; `EXPECTED.md` there lists what YNAB showed. Set `OB_TEST_BUDGETS` to use another
folder; the tests that need it skip when it is missing.

The reference repository records one YNAB 4 action per commit, each twice: "pt 1" just after
the action (an old `Budget.yfull` plus a new `.ydiff`) and "pt 2" after YNAB rewrote the
snapshot. The corpus tests check that:

- all 50 snapshots load with no orphaned or conflicting entities;
- every "pt 1" (snapshot + merged diffs) equals the following "pt 2" (YNAB's own rewrite), entity by entity;
- the engine gives the expected September and October 2016 figures at seven points in the history;
  at snapshots 36 and 46 these figures were confirmed in YNAB 4 itself;
- in the two-device budgets, the first device's snapshot plus the second device's diff equals the
  snapshot YNAB wrote on the second device, and the figures match what YNAB 4 showed for those files;
- edits saved by `jb-cli` read back exactly, on one- and two-device budgets, across several sessions
  (the device letter is reused and its counter continues); a stale editor refuses to save; a dry
  run writes nothing; and every diff item, new or edited, carries at least the keys YNAB writes
  for that type;
- YNAB 4's own edits of entries `jb-cli` wrote (Test 46c: a split changed, a transfer deleted) merge
  cleanly and give the balances YNAB showed;
- `jb-cli`'s edits of entries YNAB 4 saved with higher counters (Test 46d: a renamed master category,
  a category note, a reopened account, a re-split transaction) give what YNAB 4 showed;
- scheduling four transactions, reconciling and adding a credit card with `jb-cli` (on a copy of Test
  46d) writes the same entities, field for field, as YNAB 4 did for the same steps in Test 47, and
  gives the same balances and budget.

## The file format, as observed

```
My Budget~1A2B3C4D.ynab4/
├── Budget.ymeta                      {"formatVersion": "2", "relativeDataFolderName": "data1~DB3EA1D2"}
└── data1~DB3EA1D2/
    ├── devices/A.ydevice             one per device: short id, GUID, knowledge
    └── <device GUID>/
        ├── Budget.yfull              full snapshot (JSON)
        ├── A-63_A-67.ydiff           changes from version A-63 to A-67
        └── budgetSettings.ybsettings per-machine UI settings (XML)
```

- Versions are per-device counters: `A-92`, or `A-83,B-122` with several devices. A new device
  gets the next letter, and its first diff starts at its own counter 0: `A-83,B-0_B-122.ydiff`.
- On first open, YNAB creates empty monthly budgets up to about a year ahead (here `MB/2017-11`
  to `MB/2027-12`, 122 entities), so a budget opened today holds months through next year.
- Diff items are whole entities, listed flat. In the snapshot, categories sit inside master
  categories and monthly category budgets inside monthly budgets.
- IDs are short (`A8`), GUIDs, or reserved: `MB/2016-09`, `MCB/2016-09/A8`,
  `Payee/Transfer:<account>`, `Category/__DeferredIncome__`.
- Deletes are tombstones (`"isTombstone": true`); nothing is removed. Deleting a transfer in
  YNAB 4 republishes both sides as tombstones.
- `madeWithKnowledge` is always null, so a diff's `startVersion` is what tells a later edit from a
  concurrent one: an item wins over the stored entity when its diff started from knowledge of that
  entity's version, whatever the two counters are. (Comparing counters alone would let an old
  `A-76` beat a newer `C-21` edit.) Confirmed in YNAB 4 with Test 46d.
- Diff items never carry child lists (`subCategories`, `monthlySubCategoryBudgets`,
  `renameConditions`, `locations`), except a transaction's `subTransactions`. A master category
  written with `"subCategories": null` makes YNAB 4 refuse to open the budget.
- Scheduled transactions (`scheduledTransactions`) are transactions plus `frequency` and
  `twiceAMonthStartDay` (the day of the month for `TwiceAMonth`, 0 otherwise); `date` is the next
  due date. Payees created for them get no autofill. YNAB 4 enters what is due when it opens a
  budget (not while it is open): each copy has the ID `<schedule>_<due date>_0` (split lines
  `…_0_0`, `…_0_1`), its due date, `dateEnteredFromSchedule` = the day entered and
  `accepted: false` ("needs approval"); the schedule's `date` moves to the next due date.
  `jb-cli enter-scheduled` does the same, field for field (Tests 47b and 47c). Every missed copy
  is entered; a one-off schedule is deleted once entered. Monthly (and longer) steps go from
  one due date to the next, so the 31st drifts: 31 Aug, 30 Sep, 30 Oct. Twice a month is two
  days 15 apart in every month (1st/16th, 10th/25th, 5th/20th); `twiceAMonthStartDay` is the
  earlier day, and YNAB 4 rewrites it that way when it enters a copy.
- A scheduled transfer is a scheduled transaction with `targetAccountId` and the target's transfer
  payee (category only when the money leaves the budget). Entering it writes both sides, linked:
  `<schedule>_<date>_0` in the scheduled account and `<schedule>_<date>_0_T_0` in the other, the
  category on the scheduled side only (Test 48).
- Loading an older version (or compacting) makes YNAB 4 move the budget to a new data folder
  (`data2-…`), named in `Budget.ymeta`, holding a fresh snapshot and only that computer's device,
  which keeps its letter's counter going past what the knowledge already has (A-89 after A-88).
  `jb-cli` follows `Budget.ymeta`, takes a letter not in the knowledge (so its stamps can't clash), and
  refuses to save if the folder changed since it opened the budget.
- Reconciling marks cleared transactions on or before the statement date `"cleared": "Reconciled"`
  and enters any difference as a transaction with payee "Reconciliation Balance Adjustment", memo
  "Entered automatically by YNAB", reconciled, as income for the month when positive (on budget).
  The account gets `lastReconciledDate`; YNAB 4 stored only the adjustment (2.34) as
  `lastReconciledBalance`, where `jb-cli` stores the reconciled balance.
- An on-budget debt account added owing money gets a category `Category/PreYNABDebt/<account>`
  named after it, in master category `MasterCategory/__PreYNABDebtMaster__` ("Pre-YNAB Debt",
  sort index 536870911, above the rest). Its starting balance goes to that category, and its
  overspending is set to Confined in the budget's first month (here `MB/2015-08`), so the debt
  carries forward with a red arrow instead of coming out of Available to Budget.
- Accounts are sorted with the same index scheme as categories (the fourth account got 1073741824).
- YNAB 4 republishes a changed split as the whole transaction, with each changed line inside it
  carrying its own version; line IDs stay the same.
- The snapshot writer drops nulls and empty strings and adds `cachedBalance` to categories;
  diffs keep nulls. Neither difference changes meaning.
- Importing (Test 49, an OFX file and a QIF file opened with YNAB 4, replayed exactly by
  `ob-format/tests/import.rs`): each new transaction is `Transaction/YNAB:<amount>:<date>:<n>`
  with the same `YNABID` (amount as "-1,234.50"; `n` counts equal amounts on the same date in the
  file), the bank's `FITID`, its payee text as `importedPayee`, `source: "Imported"`, cleared, and
  waiting for approval. The payee is the one whose rename rule (Is, Contains, StartsWith,
  EndsWith) matches, else the one with that name, else a new one (autofill 0); its autofill
  category is used, or the QIF/CSV category. Transactions dated before the account's first
  transaction are left out, and ones whose `FITID` or `YNABID` is already in the account are
  ignored. A transaction matching one entered by hand (same amount, dated up to 10 days before or after
  it, the nearest if there are several: Test 50b; Starting Balances and transactions entered from
  schedules match too: Test 49) replaces it:
  the hand-entered one is deleted, and a merged transaction under the import's ID keeps its date,
  payee, category, memo and split lines (new line IDs), with the bank's IDs, cleared (still
  reconciled if it was) and waiting for approval (unless reconciled). Its `matchedTransactions`
  holds both originals: `MT/<id>/MatchedTransaction/<id>` (the bank's) and
  `MT/<id>/MatchedTransaction/<hand-entered id>`. The highest check number goes into the account's
  `lastEnteredCheckNumber`. An OFX import adds an `accountMapping`: FID, last four digits,
  a random 32-byte salt (base64), and `hash` = base64(SHA-256(account number + salt as base64
  text)), so the next file from that account goes to the same place; QIF imports add none.
  Opening the same OFX file again (Test 49b) imported nothing and wrote no diff; YNAB 4 said
  "Import from CHECKING: ********5566 into Checking: 0 transactions have been imported, 6
  transactions had already been imported and were ignored", leaving unmentioned the one dated
  before the account's start. `jb-cli` reports the same way. YNAB 4's Import button crashes on current
  macOS, so its own CSV import couldn't be observed; `jb-cli` imports CSV the same way as QIF, and
  YNAB 4 opened a budget with `jb-cli`'s CSV import in it (Test 49b) with the expected balances.
- Reports (Test 47 on 27/11/26, replayed by `ob-app/tests/reports.rs`): spending is every
  transaction or split line with an expense category in the chosen accounts and months, net of
  inflows, so a credit card's Starting Balance (Pre-YNAB Debt) and a categorised transfer to an
  off-budget account count; by payee, split lines count under their transaction's payee, or
  "[No Payee]"; slices are largest first. "This Year" runs from January to the current month.
  Net worth is each account's balance at month end, negative balances counting as debts.
  Income v. Expense lists "All Income Sources" (by payee) and each master category with spending,
  in budget order, expenses as negative amounts (Net Income = income + expenses).
  Test 51 (ten years, 27/11/26; `ten_year_reports_match_ynab`) showed the rest: the donut draws
  the nine largest payees and one grey "All Other Payees" slice, while the list shows every payee
  (grey dots after the ninth); the seven master categories weren't grouped. Spending Trends stacks
  and colours master categories in budget order, and marks its first month against the month
  before the timeframe; Net Worth leaves its first month unmarked. The £ axis steps by the
  smallest 1, 2 or 5 × 10ⁿ that fits in ten steps; months are labelled every ⌈n/11⌉, with a tick
  for each. A custom timeframe reads "December 2020 to November 2026". Not yet seen: Print.
- Edits seen in Test 52 (a copy of Test 47r; each diff replayed exactly by
  `ob-format/tests/manage.rs`):
  - Flags are `"Red"`, `"Orange"`, `"Yellow"`, `"Green"`, `"Blue"` (the bundle also lists
    Purple), and can be set on reconciled transactions. Only the transaction is written: the
    payee's autofill isn't touched. Clearing a flag hasn't been seen yet.
  - Renaming an account (or giving it a `note`) writes the account and, for a rename, its
    transfer payee "Transfer : <new name>" in the same diff.
  - The "+" beside Categories adds a master category first: `sortableIndex` halfway between 0
    and the first master's (268435455 above Pre-YNAB Debt's 536870911). Its note is a separate
    edit of the same entity.
  - Renaming a payee adds a `payeeStringCondition` (`parentPayeeId`, operator `Is`, operand the
    old name) so imports with the old name still find it.
  - Combining payees: each merged payee is written as a tombstone with its fields, the kept one
    renamed if a new name was given, an `Is` rule for the kept payee's old name and one for each
    merged payee's name, and the merged payees' transactions (reconciled ones too) moved to the
    kept payee. `jb-cli` also moves merged payees' schedules and rename rules; not seen in YNAB 4.
  - Undo after deleting a transfer writes both sides again with `isTombstone: false`.
  - Changing the currency writes `budgetMetaData` with the new `currencyLocale` (en_029,
    "English (Caribbean)", shown with $) and `currencyISOSymbol` still null.
- File → Export (Test 52, replayed byte for byte by `ob-app/tests/export.rs`): a UTF-8 BOM, LF
  line endings, money as "$1000.00" / "-$90.00" (no thousands separator), dates with the full
  year in the budget's order. "<budget> as of 2026-11-29 535 PM-Register.csv" has every
  account (in sidebar order), oldest first, a row per split line with "(Split 1/3) " before its
  memo and the transaction's running balance on each, payee and memo quoted only when present,
  income as "Income:Available this month" / "Available next month", cleared as U, C or R.
  "…-Budget.csv" has each month from the first transaction's to the current one: an
  "Uncategorized Transactions" row, then each visible category (Budgeted, Outflows as a positive
  amount, Category Balance), and a blank line after each month. "<budget>-<account> as of
  ….qif" is `!Type:Bank` for every account: D, T (no symbol), P, M, N, then Cc or CR when
  cleared or reconciled, L (or "Split Transaction" with S/E/$ lines), and ^.
- A budget made by File → New Budget in the desktop app before 29/11/26 (no categories, Test 53) opens in
  YNAB 4, which adds 27 monthly budget rows (14 months back, 13 forward) and `"TED"` to
  `Budget.ymeta` itself. New budgets now start with YNAB 4's own default categories, written as
  YNAB wrote them.
- Register sorting: by Category, rows with no category come first and every income category
  sorts as "Income", so ties (and the two income months) fall in date order.
- `Backup_*.y4backup` files next to `Budget.ymeta` are zip archives of whole snapshots.

## Engine rules

Checked against YNAB 4 v4.3.855 on 2026-11-26 using two corpus snapshots (36 and 46): budget
header, category balance and red arrow, account balance and September spending all matched,
including the results carried forward to November 2026. The rules:

- Category balance = carry-in + budgeted + activity. A negative balance carries in only when
  the category is set to `Confined` (the red arrow); that setting carries to later months
  until changed.
- Available = last month's Available + last month's overspending + income − budgeted.
- Deferred income counts in the month after its date.
- On-budget spending with no category goes to an Uncategorized bucket that behaves like a category.
- Not handled yet: "budgeted in future", Pre-YNAB Debt specifics, scheduled transactions.

Edits made by `jb-cli` were opened in YNAB 4 on 2026-11-26 ("Test 46b" in `test-budgets/`): YNAB
merged the new device's diffs and November 2026 matched (budget, register, account balances,
spending report). Still to confirm: December 2026 / January 2027 in 46b (the arrow turned off),
and "Test 46c" (new accounts, transfers, a split). Expected figures: `test-budgets/EXPECTED.md`.

## Licence

Jolly Budget is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

The OB Sans fonts in `crates/ob-desktop/assets/fonts/` are not covered by this licence: they are
a renamed subset of Adobe's Source Sans 3 and stay under the SIL Open Font License 1.1 (see
`OFL.txt` there).

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.


### Pair desktop and mobile with a QR code

On the same trusted Wi-Fi network, open the budget on desktop and choose **File → Pair with mobile over Wi-Fi…**. On your phone, open **Wi-Fi Sync → Scan desktop QR code** and point the camera at the desktop code. The phone uploads its queued transactions and receives the desktop snapshot. The QR code expires after five minutes or one successful exchange. To pair manually, tap **Start pairing** on the phone. Under **Enter details manually** in the desktop dialog, enter the phone’s IP address and case-sensitive passcode, and select **Sync now**. In YNAB 4 on desktop, use **File → Sync with Mobile Device** with those same phone details.
