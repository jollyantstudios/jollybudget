# Create or open a budget

A YNAB 4 budget package is a folder ending in `.ynab4`. Keep the complete folder together when copying it. A ZIP can contain that folder and its history. Make a copy before experimenting with an existing budget.

> **Woz says:** Before I experiment with an old ledger, I copy it. I learned that after one experiment, one spilled honey pot and a very long afternoon.

Once your budget is open, follow the [first-budget walkthrough](first-budget.md) to add an account and plan your first month.

## Desktop on macOS, Windows or Linux

- **Start fresh.** Choose **File → New Budget…** and enter a name. Under **Sync**, keep it on this computer or choose Dropbox, Google Drive, Yandex Disk, or iCloud Drive on macOS. Choose **Personal/Family** or **Small Business**. Expand **Starting categories** and then a group to review its categories. All are checked by default. Clear the ones you want to leave out. The currency, number and date formats start with your system defaults, and you can change them before creating the budget. For Dropbox, Google Drive and Yandex Disk, choose where to save the local package, then finish cloud sign-in when prompted. If you cancel sign-in, you can still use the local budget.
- **Open an existing budget.** Choose **File → Open Budget…**. Pick a recent budget or choose **Open a budget on this device** to browse for a `.ynab4` package.
- **Restore a ZIP.** Choose **File → Open Budget… → Restore budget ZIP…** and select a destination. See [backup and restore](../sync-and-backup/backup.md).
- **Open a cloud budget.** Choose **File → Open Budget…** and select your provider under **Cloud budgets**. See [cloud sync](../sync-and-backup/cloud.md) for the available methods.

On macOS, double-click a budget package in Finder to open it when Jolly Budget is its default app. If another app is assigned, use **Open With → Jolly Budget**. The file picker varies by operating system.

![The macOS budget picker with Demo Budget.ynab4 selected and the Open button available.](../../assets/screenshots/en/desktop/open-budget-picker.png)

## Android, iPhone and iPad

The setup screen appears when there is no open budget. Use the language dropdown if you want to change the display language first.

![Android budget setup with a language dropdown and options to open, sync, restore or create a budget.](../../assets/screenshots/en/android/budget-setup.png)

| Setup choice | Use it when… |
| --- | --- |
| **Open a budget on this device** | You have a saved budget or a local budget snapshot. |
| **Sync with a computer over Wi-Fi** | The budget is open in Jolly Budget Desktop or YNAB 4 on a computer on the same network. |
| **Open from Dropbox** | The budget package already exists in Dropbox. |
| **Open from Google Drive** | You use Android and the budget is in Google Drive. The download without Google libraries doesn’t offer this. |
| **Open from iCloud Drive** | You use an Apple mobile device and the budget is in Jolly Budget’s iCloud Drive folder. |
| **Restore a budget from ZIP** | You have an archive containing a complete YNAB 4 budget. |
| **Create a new budget** | You want to start with standard categories and name your first account. |

![Android local budget picker with an existing budget and an option to browse for a snapshot.](../../assets/screenshots/en/android/open-local.png)

Open **Saved budgets** to switch or import another budget later. Each saved budget has its own offline transaction queue. Sync the queue for the matching budget.

On tablets and wide windows, a navigation rail or sidebar can replace the drawer. The budget and register can show tables, with selected details beside them when there is room. In a narrow window, select the same row to open its details separately.

![Android Create a new budget dialog with fields for the budget name and first account name.](../../assets/screenshots/en/android/new-budget.png)

![Android Saved budgets menu listing the active budget, cloud imports and ZIP tools.](../../assets/screenshots/en/android/saved-budgets.png)

## Command line

Use `jb-cli new-budget` to create a package, or pass the path to your existing package to commands such as `jb-cli info` and `jb-cli budget`. See the [command-line guide](../command-line/jolly-budget.md) for examples.
