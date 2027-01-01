# Jolly Budget tablet roadmap

Adapt the existing Flutter app to the available window width. Preserve the current budget workflows and keep the compact layout usable on phones and in narrow split-screen windows. The phases below follow the proposed implementation order. Check off each item after implementation and verification.

## 1. Adaptive navigation and window state

Use Flutter logical pixels and validate these initial breakpoints with large text and long translations.

| Available width | Navigation | Workspace |
| --- | --- | --- |
| Under 600 | Existing drawer | One screen at a time. Details open as pages or sheets. |
| 600–839 | Navigation rail with an expandable account drawer | One pane. Use centered dialogs for suitable forms. |
| 840–1199 | Collapsible sidebar around 240 px wide | Main pane with optional detail pane when both fit. Use a dialog or page when space is limited. |
| 1200 and above | Sidebar around 256–280 px wide | Two panes on screens with a meaningful selection. Prioritize the main table as space tightens. |

- [x] Switch layouts using available window width, including split-screen changes.
- [x] Keep the active budget, destination, account, month, filters, selected row, and draft across window changes. Restore the detail pane when width allows. The navigation test covers the active account, register search, and Wi-Fi Sync across compact, rail, and sidebar widths. Widget tests also cover category and transaction detail restoration and an open editor draft across width changes.
- [x] Show the active budget name, Budget, All Accounts, individual accounts grouped by budget status, Scheduled Transactions, Saved Budgets, Wi-Fi Sync, and Settings in tablet navigation.
- [x] Highlight the current destination. Let the sidebar scroll independently, retain expanded account groups, and show balances when space allows.
- [x] Give each app bar screen-specific actions. Keep the primary action visible and place secondary actions in overflow.
- [x] Mirror navigation, pane order, and directional controls in right-to-left locales.

## 2. Budget and category activity

Show one month at a time, with month controls and Available to Budget above the grouped category table. The table is enabled from 600 logical px when the workspace has at least 580 px. With at least 901 px of workspace, selecting a category opens a 320 px detail pane. At narrower widths the category opens as a page.

| Column | Behavior |
| --- | --- |
| Category | Pin to the leading edge if horizontal scrolling is needed. Group rows show totals and expand controls. Selecting a child category opens its details. |
| Budgeted | Right-align the amount. Selecting the cell opens the allocation editor for that category and month. Show an edit affordance on pointer hover and keyboard focus. |
| Activity | Right-align the amount. Selecting the cell opens monthly activity for the category. |
| Available | Right-align the signed balance. Apply the theme’s positive, zero, and negative styles and announce the full amount to screen readers. |

- [x] Keep column headings visible while scrolling. Scroll category names and amounts together vertically and preserve the budget’s category order.
- [x] Let users expand and collapse each group independently.
- [x] Keep the selected category when changing months if it remains available.
- [x] Show category name, month, budgeted amount, activity, available balance, and date-grouped transactions in the detail view.
- [x] Open synced transaction details from category activity. Closing the dialog retains the category and month. Preselect the category when adding a transaction from this view.
- [x] Open queued and sent transaction details from category activity. Unsent entries can open the existing editor.
- [x] Expose Set Allocation, Move Money, and Cover Overspending where supported by the current mobile workflow.
- [x] Refresh the budget table and category detail together after confirmed cloud allocation saves. Keep the form open on failure, with retry available when the write has not started.

## 3. Registers and transaction editing

Place account totals, search, and filters above the table. The register table uses the same 600 px window and 580 px workspace minimums as the budget table. Separate category and account columns require 760 px of workspace. At 901 px of workspace, selecting a synced transaction opens a 320 px detail pane. At narrower widths it opens in the existing dialog.

| Column | Behavior |
| --- | --- |
| Date | Always visible. Use the current register filters and sort order. |
| Payee or transfer | Primary row label. Preserve saved names and localize app-generated descriptions. |
| Account | Show in All Accounts. May be omitted in a single-account register. |
| Category | Show when space allows and provide the full value in detail. |
| Amount | Always visible, right-aligned, with sign and currency. |
| Status | Show clearing, reconciliation, approval, or sync state when relevant. Give the status an accessible label. |

- [x] Show fixed register headers with date, payee, amount, and clearing status. Show category and account as separate columns when space allows.
- [x] Combine payee, category, and account in a stacked cell on narrower tablets before adding horizontal scrolling.
- [x] Select transactions by stable ID and keep keyboard focus visually distinct from selection. Preserve register scroll position when opening, closing, or saving a transaction.
- [x] Select synced transactions by budget and transaction ID. Highlight the selected row and restore its detail pane when width returns.
- [x] Close read-only detail when a filter hides the selected row.
- [x] Keep the synced transaction draft open on a save conflict. Warn when the refreshed row falls outside the register filter and prevent a stale write.
- [x] Open editing via an explicit Edit action. Use a side-aligned editor that keeps the register visible when space allows, a centered dialog at medium widths, and a full-screen form on compact widths. Preserve the draft through width changes.
- [x] Keep amount, account, payee, category, and date easy to reach. Retain memo, flags, check numbers, splits, and transfers.
- [x] Keep Save and Cancel reachable above the keyboard. Confirm before discarding an edited draft.

## 4. Setup and utility screens

- [x] **First launch and empty budgets.** Center setup in a list about 560 px wide with the language dropdown above the choices. Apply and persist language changes immediately. Preserve local open, Wi-Fi, supported cloud providers, ZIP restore, and budget creation.
- [x] **Scheduled transactions.** Show date, payee, account, recurrence, and amount from 680 logical px. At 981 px, open a side pane and restore the selected schedule after narrowing and widening the window. Medium widths use a dialog. Keep the account filter and source-specific instructions.
- [x] **Saved budgets.** Show a full-height list with an active-budget indicator and open, add, import, and restore actions. Resolve drafts before switching and update navigation and workspace together. Retain each budget’s account selection, filters, and last-viewed month during the session.
- [x] **Wi-Fi Sync layout.** Center the pairing controls and status at up to 640 logical px. Keep QR and manual pairing together, with queue counts and the last successful sync below. The widget test verifies that resizing preserves the pre-pairing confirmation.
- [ ] **Wi-Fi Sync device verification.** Verify QR camera return and resize during an active manual pairing session. Check that the same IP address and passcode remain visible and End pairing still works.
- [x] **Cloud sync settings.** Show provider cards with link status, independent Pull and Push switches, and recovery backup actions. Show progress and errors on the provider that initiated the operation. Retain the open budget and queue on backup or preference failure.
- [x] **ZIP restore and editing.** Use the system file picker and reuse register columns on tablets. Show the archive name and export action. Keep edits separate from the active budget and confirm before discarding changes, including after canceling the save picker.
- [x] **Settings layout.** Center the grouped list at up to 640 logical px. Keep provider switches with their explanations and use the existing immediate language and appearance updates.
- [x] **Settings navigation.** Returning from a subpage restores the previous scroll position in the tablet widget test.
- [x] **Payee, category, account, and date pickers.** Use searchable dialogs or in-pane pickers where appropriate and full-screen pickers in tight layouts. Focus search where available. Support keyboard navigation and Escape. Closing without a choice preserves the old value and restores focus to the invoking field.

## 5. Acceptance checks

- [ ] Verify rotation and split-screen resizing during transaction entry, category editing, and pairing. Check that drafts, filters, selections, and scroll positions survive layout changes.
- [x] Verify 48 logical px table targets, Tab and arrow-key navigation, Enter to open, and Escape with focus restoration. Covered by Flutter widget tests.
- [x] Verify large text, long labels, RTL, and mixed-script amounts in Flutter. Check that amount semantics include row and column context. VoiceOver and TalkBack playback remain part of device acceptance.
- [x] Verify lazy rows, scrolling, searching, filtering, selection, and a simulated sync snapshot install with the 8,420-transaction ten-year budget. Run the widget test with OB_TABLET_TEST_BUDGET pointing to a Jolly Budget JSON export of the fixture.
- [x] Verify compact and expanded edit failures and retry on disposable budgets. Test rapid submission, draft retention after a disk write fails, and deduplication after a simulated cloud upload interruption.
- [ ] Test Android tablets and iPad in portrait, landscape, and split-screen. Cover first launch, both tables, transaction editing, pairing, provider settings, and archive export.
- [ ] Run a phone regression pass for the same workflows.
