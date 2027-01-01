# Screenshot capture plan

Capture Jolly Budget using a synthetic budget and the release build described by the guide. Use sample account and payee names. Capture in-app screens without private balances, account identifiers, notifications, live QR codes, IP addresses or passcodes. If a pairing screenshot needs a code, use a controlled demo session and capture the expired code or mask it before publication.

Store screenshots under `documentation/assets/screenshots/<locale>/<platform>/`, with `desktop`, `android`, `ios` and `tablet` as platform directories. Use task-based filenames. Link from the language guide with a relative path. PNG is preferred for text and interface controls. For each asset, record the app build, OS, viewport, locale and fixture used. Use a terminal code block for CLI examples so readers and assistive technologies can copy and read the commands.

| Guide | First captures |
| --- | --- |
| Get started | Android first launch, desktop open-budget menu, iPhone setup with iCloud option |
| Monthly budgeting | Desktop budget month, Android category details, tablet budget table with detail pane |
| Transactions | Desktop register, Android transaction editor, tablet register and details |
| Cloud and Wi-Fi | Desktop pairing dialog, Android Wi-Fi screen, mobile pull and push settings |
| Reports | Desktop Net Worth with a month selected |

Use concise alt text that describes the relevant control or result. Keep step numbers and explanations in Markdown. When translating, use a localized screenshot if readers need to match the translated labels. Capture missing screenshots before shipping illustrated help. The English guides can be used as text on their own.

## Reviewed captures

| File | Build and fixture | Crop |
| --- | --- | --- |
| `en/desktop/monthly-budget.png` | Jolly Budget Desktop 0.1.1 development build of December 30, 2026 on Linux at 2× scale, English, 1280 × 820 logical pixels, copy of ten-year demo | App content at 1440 px wide, with the menu bar cropped out. |
| `en/desktop/account-register.png` | Same build and fixture | Current Account register with balances. |
| `en/desktop/net-worth.png` | Same build and fixture | Net Worth chart for the current year. |
| `en/desktop/wifi-pairing.png` | Same build and fixture | Cropped to the pairing dialog. The QR payload, address and countdown are covered. The capture used a stand-in local address. |
| `en/desktop/spending-by-category.png`, `spending-by-payee.png`, `spending-trends.png`, `income-expense.png` | Same build and fixture | Report workspaces with the budget sidebar cropped out. |
| `en/desktop/budget-properties.png`, `payee-settings.png` | Same build and fixture | Desktop settings panels. |
| `en/desktop/add-account.png`, `transaction-entry.png`, `reconcile-account.png`, `scheduled-transactions.png` | Same build and fixture | Account setup, inline entry, reconciliation and scheduling controls. |
| `en/desktop/quick-budget.png`, `overspending-menu.png`, `fresh-start.png` | Same build and fixture | Category presets, negative balance actions and Fresh Start confirmation. |
| `en/desktop/import-preview.png` | Same build and fixture with a two-row synthetic CSV | Import preview before saving. |
| `en/desktop/file-open-budget.png` | Jolly Budget Desktop 0.1.0 macOS development build and the same fixture | Historical File menu capture. Replace with the current Open Budget dialog before using it in the guide. |
| `en/desktop/open-budget-picker.png` | Jolly Budget Desktop 0.1.0 macOS development build with Demo Budget.ynab4 selected in a demo-only folder | Machine-specific sidebar and excess empty rows removed. |
| `en/android/zip-picker.png` | Android 12, APK 0.17.0 (2019), and the Android picker filtered to a synthetic export | Only the documentation demo ZIP is visible. |
| `en/android/account-register.png`, `register-filters.png`, `budget-setup.png`, `new-budget.png`, `open-local.png`, `monthly-budget.png`, `category-detail.png`, `transaction-detail.png`, `scheduled-transactions.png`, `transaction-editor.png`, `category-picker.png`, `payee-picker.png`, `transfer-picker.png`, `transfer-entry.png`, `split-entry.png`, `saved-budgets.png`, `settings.png`, `cloud-settings.png`, `wifi-pairing.png` | Android 12, APK 0.17.1 (2020) of December 30, 2026, English, Light theme, 1,276 px wide, ten-year demo | Status and navigation bars removed. The pointer’s hover shading from the mirrored phone was evened out. Drafts were not saved. |
