# Plan a month

For the method behind this workflow, see [the four rules of budgeting](four-rules.md).

Open **Budget** and select a month. **Available to Budget** is the amount left to assign. Assign money already available to the categories you need, starting with bills and essentials. For an annual bill of 240, an allocation of 20 each month sets aside enough over a year.

| Figure | Meaning |
| --- | --- |
| **Budgeted** | The amount assigned to this category for the selected month. |
| **Activity** or **Outflows** | Transactions that affect the category for the month. Open the amount or category details to review them. |
| **Available** or **Balance** | The amount left in the category after carryover, allocations and activity. |

![Android category detail showing the Balance, Budgeted and Activity rows.](../../assets/screenshots/en/android/category-detail.png)

![Android monthly budget showing Available to Budget and grouped category balances.](../../assets/screenshots/en/android/monthly-budget.png)

## Adjust allocations

On desktop, edit the **Budgeted** cell. Use **Move Money** to shift an allocation between categories. For a negative category balance, use **Cover Overspending** and choose which category will fund the shortfall. Review both balances after the move. Right-click a **Budgeted** cell and choose **Quick Budget** for presets based on prior allocations and spending. To fill every empty cell in a month, select the lightning icon on that month’s summary. The icon above it adds a note to the month. Check the result before budgeting the rest of the month.

On mobile, open a category and select the **Budgeted** row where editing is available. A negative balance can open **Cover Overspending** for a writable linked cloud budget. For an archived budget, use **Saved budgets → Edit budget ZIP** to set allocations, move money, cover overspending or apply a prior-month preset, then export a new ZIP. See [feature availability](../feature-availability.md) for the editing differences.

In the CLI, use `jb-cli set-budget`, `jb-cli move-money`, `jb-cli cover-overspending` and `jb-cli quick-budget`. See the [CLI examples](../command-line/jolly-budget.md).

![Desktop budget with month selectors, Available to Budget summaries, and Budgeted, Outflows and Balance columns.](../../assets/screenshots/en/desktop/monthly-budget.png)

![Desktop Quick Budget submenu with last month, average spending and scheduled outflow presets.](../../assets/screenshots/en/desktop/quick-budget.png)

![Desktop context menu for a negative category balance with Cover Overspending, Move Money and carryover options.](../../assets/screenshots/en/desktop/overspending-menu.png)

## Organize categories and review carryover

On desktop, use the **+** beside **Categories** to add a group. Point to a group and select the **+** at the end of its name to add a category. Select a group or category to edit its name and note. For a category you no longer use, choose **Hide this category**. A category in use by transactions must be kept or those transactions reassigned before deleting it.

Positive category balances carry forward. By default, overspending reduces the next month’s Available to Budget. The category’s overspending carry-forward setting instead keeps that shortfall in the category. Check the next month after changing the setting.

> **Woz says:** Seeds I don’t eat this month stay in the jar for next month. Honey I overspend is different: unless I tell it otherwise, it comes out of next month’s Available to Budget. So I cover it before the month ends.
