# YNAB 4 budget package format

This is an independent interoperability specification for the legacy YNAB 4 desktop format, based on packages and fixtures read by Jolly Budget and the repository’s reader and writer. Field names and enum values are case-sensitive. Examples use synthetic data. “Observed” describes files seen in the compatibility work. “Jolly Budget” identifies implementation choices, particularly where legacy conflict resolution and recovery behavior are incompletely characterized.

## 1. Package layout

A `.ynab4` budget is a directory. macOS can present that directory as a single Finder document. A typical name is `Household~01234567.ynab4`, with a human-readable title and an opaque suffix. Use the directory containing `Budget.ymeta` as the package root. Resolve the active data directory from that file, even when several generations coexist.

```text
Household~01234567.ynab4/
  Budget.ymeta
  Backup_2026-12-06T12-00-00_A_<GUID-A>.y4backup   optional
  data1~89ABCDEF/
    devices/
      A.ydevice
      B.ydevice
    <GUID-A>/
      Budget.yfull
      A-36_A-40.ydiff
      budgetSettings.ybsettings                     optional
    <GUID-B>/
      A-40,B-0_B-2.ydiff
  data2-0123ABCD/                                   possible later generation
```

`Budget.ymeta` is a UTF-8 JSON object.

```json
{"formatVersion":"2","relativeDataFolderName":"data1~89ABCDEF"}
```

`relativeDataFolderName` is required for opening a package. Treat it as untrusted and validate that it resolves inside the package. Preserve additional metadata keys. Old data generations may be retained for recovery and must never be merged with the current one.

| File | Encoding and role |
| --- | --- |
| `Budget.ymeta` | JSON pointer to the active data generation |
| `devices/<short-id>.ydevice` | JSON device registration and knowledge advertisement |
| `<deviceGUID>/Budget.yfull` | JSON snapshot of budget entities |
| `<deviceGUID>/*.ydiff` | JSON batches of complete entity revisions |
| `<deviceGUID>/budgetSettings.ybsettings` | Optional per-device settings. Keep as opaque bytes for copy and restore. |
| `Backup_*.y4backup` | ZIP containing a snapshot and optionally device settings |
| `.ynabSettings.yroot` | Optional JSON discovery file at the Dropbox root, outside the budget package |

[Package reader](../crates/ob-format/src/package.rs) · [Package initializer](../crates/ob-app/src/package.rs)

## 2. Scalar types and identity

- **Money** is a JSON number in currency units, such as `-23.125`. Jolly Budget normalizes values to signed integer thousandths internally. Use decimal arithmetic or fixed-point storage. Budget allocations and transactions use the same units. A transaction outflow is negative and an inflow is positive.
- **Dates** are calendar dates in `YYYY-MM-DD` form. A monthly budget uses the first day of its month. Keep dates as calendar values when displaying or importing them.
- **IDs** are opaque strings. Preserve exact casing and leading zeros. Use `entityId` to identify an entity through revisions. An account name, payee name or category label can change.
- **Device identity** uses a durable `deviceGUID` and a short ID allocated within the active generation. The GUID names the device’s data directory. The short ID names the registration and identifies its counter in version strings.
- **Version stamps** take the form `A-42`, a device ID followed by a nonnegative counter. A **version vector** is a comma-separated set of stamps, such as `A-42,B-7`. An absent device contributes counter zero. A vector contains a stamp if its corresponding counter is at least that stamp’s counter. Vector dominance means this is true for every counter in the other vector. Merge vectors by taking the maximum per device. A zero counter and a missing counter are equivalent for dominance.
- **Nulls and omissions** occur in legacy data. Keep unknown fields and enum strings when rewriting records, and preserve optional nulls if their meaning is unknown. Field-specific types matter. For example, `strictBudget` is a string, and `checkNumber` can carry a raw JSON value.

[Money](../crates/ob-model/src/money.rs) · [Dates](../crates/ob-model/src/date.rs) · [Version vectors](../crates/ob-model/src/version.rs)

## 3. Device registration

| Key | Meaning |
| --- | --- |
| `deviceGUID`, `shortDeviceId` | Device directory name and generation-scoped replica ID |
| `friendlyName`, `deviceType`, `YNABVersion` | Optional identifying strings |
| `formatVersion` | Observed registration format `"1.2"` |
| `knowledge` | Latest version vector this device has incorporated |
| `knowledgeInFullBudgetFile` | Knowledge of its published snapshot, or null when absent |
| `hasFullKnowledge` | Device’s advertised completeness flag |
| `lastDataVersionFullyKnown`, `highestDataVersionImported` | Optional data schema version strings |

Verify mappings both ways before writing. A short ID collision between different GUIDs makes counters ambiguous. A writer must own its registration and data directory. When syncing, guard creation of a new registration against concurrent writers and re-list after a collision. The existence of a device registration alone does not prove that its advertised files have arrived. [Device registration writer](../crates/ob-format/src/edit.rs) · [Sync planner](../crates/ob-sync/src/lib.rs)

## 4. Full snapshot and entities

`Budget.yfull` is a JSON object. The header `fileMetaData` can include `entityType: "fileMetaData"`, `currentKnowledge` and `budgetDataVersion` (for example `"4.2"`). The optional singleton `budgetMetaData` is a versioned entity. Its fields include `currencyISOSymbol`, `currencyLocale`, `dateLocale`, `budgetType` (observed `Personal` or `Business`) and `strictBudget` (observed `"TRUE"`). The currency can be null, in which case the budget’s locale supplies the default.

Entities have a common envelope.

| Key | Type and meaning |
| --- | --- |
| `entityId` | String, stable identity |
| `entityType` | String, discriminator |
| `entityVersion` | Single version stamp, sometimes absent |
| `madeWithKnowledge` | Optional version vector available to the author, often null |
| `isTombstone` | Boolean deletion marker, default false |
| `isResolvedConflict` | Optional conflict-resolution marker. Preserve it. |

Keep tombstones during replication. Removing a deleted entity from the store can let an older copy resurrect it.

### Root collections

| Snapshot key | Entity type | Payload fields |
| --- | --- | --- |
| `accounts` | `account` | `accountName`, `accountType`, `onBudget`, `hidden`, `sortableIndex`, `note`, `lastReconciledDate`, `lastReconciledBalance`, `lastEnteredCheckNumber` |
| `payees` | `payee` | `name`, `enabled`, `targetAccountId`, `autoFillCategoryId`, `autoFillMemo`, `autoFillAmount`, children `renameConditions` and `locations` |
| `masterCategories` | `masterCategory` | `name`, `type`, `note`, `sortableIndex`, `deleteable`, `expanded`, child array `subCategories` |
| `monthlyBudgets` | `monthlyBudget` | `month`, `note`, child array `monthlySubCategoryBudgets` |
| `transactions` | `transaction` | `accountId`, `date`, `amount`, `payeeId`, `categoryId`, `memo`, `checkNumber`, `cleared`, `flag`, `accepted`, `source`, `importedPayee`, `FITID`, `YNABID`, `targetAccountId`, `transferTransactionId`, `dateEnteredFromSchedule`, `parentTransactionIdIfMatched`, child array `subTransactions`, raw `matchedTransactions` |
| `scheduledTransactions` | `scheduledTransaction` | Transaction fields on the same object, with `frequency` and optional `twiceAMonthStartDay` |
| `accountMappings` | `accountMapping` | `fid`, `shortenedAccountId`, `hash`, `salt`, `targetYNABAccountId`, `dateSequence`, `shouldFlipPayeesMemos`, `shouldImportMemos`, `skipImport` |

### Child collections

Snapshots nest these entities. Diffs can publish them independently, so flatten the graph for merging and rebuild the hierarchy afterwards.

| Child key | Entity type | Parent reference | Other payload |
| --- | --- | --- | --- |
| `subCategories` | `category` | `masterCategoryId` | `name`, `type`, `note`, `sortableIndex`, `cachedBalance` |
| `monthlySubCategoryBudgets` | `monthlyCategoryBudget` | `parentMonthlyBudgetId` | `categoryId`, `budgeted`, `overspendingHandling`, `note` |
| `subTransactions` | `subTransaction` | `parentTransactionId` | `amount`, `categoryId`, `memo`, `checkNumber`, `targetAccountId`, `transferTransactionId` |
| `renameConditions` | `payeeStringCondition` | `parentPayeeId` | `operator`, `operand` |
| `locations` | `location` | `parentPayeeId` | `latitude`, `longitude` |

When a nested child omits its parent reference, the enclosing entity supplies it in Jolly Budget. A child with an unresolved parent is reported as an orphan. Preserve transfer linkage across the paired account entries and split transactions. Preserve cached and derived fields for round trips, but compute balances from live entities and the budgeting rules. Treat matched bank-side records as raw data unless you implement their reconciliation semantics.

### Reserved and derived IDs

References to reserved IDs can be valid even when no corresponding category or payee entity exists in the snapshot.

| ID or pattern | Purpose |
| --- | --- |
| `Category/__ImmediateIncome__`, `Category/__DeferredIncome__` | Income available this month or deferred to next month |
| `Category/__Split__` | Parent transaction whose categories are assigned on its split rows |
| `Payee/Transfer:<accountId>` | Transfer payee for a target account |
| `MasterCategory/__Hidden__` | Hidden category group |
| `MasterCategory/__PreYNABDebtMaster__`, `Category/PreYNABDebt/<accountId>` | Pre-YNAB debt group and account-specific category |
| `MB/YYYY-MM`, `MCB/YYYY-MM/<categoryId>` | Monthly budget and monthly category budget IDs used by the writer |

### Known enumeration strings

- **Account type:** `Checking`, `Savings`, `CreditCard`, `Cash`, `LineofCredit`, `Paypal`, `MerchantAccount`, `InvestmentAccount`, `Mortgage`, `OtherAsset`, `OtherLiability`.
- **Clearing:** `Uncleared`, `Cleared`, `Reconciled`.
- **Category type:** `INFLOW`, `OUTFLOW`.
- **Overspending:** `AffectsBuffer` takes overspending out of the next month’s available money. `Confined` carries the negative balance in the category. Missing handling inherits the prior setting.
- **Schedule frequency:** `Once`, `Daily`, `Weekly`, `EveryOtherWeek`, `TwiceAMonth`, `Every4Weeks`, `Monthly`, `EveryOtherMonth`, `Every3Months`, `Every4Months`, `TwiceAYear`, `Yearly`, `EveryOtherYear`.
- **Payee string condition:** `Is`, `Contains`, `StartsWith`, `EndsWith`.

[Entity definitions and field types](../crates/ob-model/src/entities.rs) · [Enums](../crates/ob-model/src/enums.rs) · [Schedule calculations](../crates/ob-model/src/schedule.rs) · [Budget engine](../crates/ob-engine/src/lib.rs)

## 5. Change files

A `.ydiff` filename contains a start vector and an end suffix separated by an underscore. The end suffix can contain only the writing device’s final counter even though the JSON header holds the complete vector. For example, `A-40,B-7_B-8.ydiff` can contain the following synthetic diff.

```json
{
  "shortDeviceId": "B",
  "deviceGUID": "00000000-0000-0000-0000-000000000002",
  "startVersion": "A-40,B-7",
  "endVersion": "A-40,B-8",
  "publishTime": "Sun Dec 06 12:00:00 GMT+0000 2026",
  "budgetDataGUID": null,
  "formatVersion": null,
  "dataVersion": "4.2",
  "items": [
    {
      "entityId": "EXAMPLE-TRANSACTION",
      "entityType": "transaction",
      "entityVersion": "B-8",
      "madeWithKnowledge": null,
      "accountId": "EXAMPLE-ACCOUNT",
      "date": "2026-12-06",
      "amount": -23.125,
      "cleared": "Uncleared"
    }
  ]
}
```

`items` contains entity versions, not JSON Patch operations. Carry unrelated fields forward when writing a replacement revision. The example assumes the account already exists in the base snapshot. The JSON vectors take precedence in Jolly Budget, with filename vectors as a fallback for absent or empty headers. The writer emits publish time as an English weekday and month, two-digit day, time, GMT offset and year. Publish time is metadata and cannot establish ordering across devices.

### Reading and merging

1. Open one active generation. Inspect snapshots from each device and select a snapshot that dominates the others if one exists. For incomparable snapshots, Jolly Budget uses a deterministic fallback based on the largest sum of counters. A larger sum never proves causal dominance.
2. Flatten snapshot entities and record the snapshot’s knowledge. Gather diffs from all device directories. Ignore diffs whose end vectors are already covered by the snapshot. Jolly Budget uses start-counter sum, end-counter sum and path as deterministic replay sort keys. Validate causal prerequisites separately before advancing a sync mirror.
3. Merge revisions by entity ID. On the same device, the larger counter wins (Jolly Budget accepts the incoming item on equality). Across devices, an edit made with knowledge of the competing revision supersedes it. Use `madeWithKnowledge` when present, otherwise the author’s diff start vector or the base snapshot’s knowledge as applicable.
4. For concurrent edits, Jolly Budget compares the counter and then the device ID, and reports the kept and dropped revisions. This is a Jolly Budget reconciliation rule. Preserve conflict evidence and verify compatibility before treating it as a guarantee about the legacy client.
5. Merge applied end vectors into the snapshot’s knowledge. Rebuild children beneath their parents and update `fileMetaData.currentKnowledge`. Report gaps, conflicts and orphans. A decoded view and a safe-to-write view have different requirements.

### Writing and syncing

- Allocate a stable GUID and a free short ID. Start from a validated, up-to-date package and serialize edits per device. Never reuse a published stamp for a different revision.
- Publish a complete replacement entity for each edited entity or a tombstone for deletion. Increase the author’s counter, preserve the other devices’ counters in the full vector, and atomically publish the diff via temporary file and rename. Advertise new knowledge only after the corresponding files are safely written.
- Keep device files and published changes owned by the replica that wrote them. An upload should use create-if-absent or replace-if-revision-matches semantics. If a provider cannot enforce the condition, treat a preliminary revision check as weaker than an atomic write.
- Never treat remote listing order, mtime, or a changed device advertisement as evidence that all referenced diffs have arrived. Keep a recoverable mirror until prerequisites arrive. Recheck `Budget.ymeta` for generation changes before applying or pushing edits.
- Keep app-specific caches and bookkeeping out of a portable package and out of the legacy sync protocol. Keep sufficient history to support lagging devices. Deleting older changes requires a separately verified compaction strategy.

[Snapshot and diff reader](../crates/ob-format/src/package.rs) · [Entity merge implementation](../crates/ob-format/src/store.rs) · [Writer](../crates/ob-format/src/edit.rs) · [Cloud sync checks](../crates/ob-sync/src/lib.rs)

## 6. Backups, archives and discovery

**Version backups.** The observed filename is `Backup_<UTC YYYY-MM-DDTHH-MM-SS>_<shortDeviceId>_<deviceGUID>.y4backup`. It is a ZIP whose root contains one snapshot-shaped JSON entry named `<knowledge>.ynab4`, for example `A-40,B-8.ynab4`. It may also include `budgetSettings.ybsettings`. The inner `.ynab4` entry is a JSON file. This differs from a normal budget package, which is a directory. When restoring, save the current budget, prepare a new data generation, and update `Budget.ymeta` after the replacement is complete. Keep the old directory for recovery. [Backup and generation replacement](../crates/ob-format/src/versions.rs)

**Portable ZIP.** Jolly Budget exports a standard ZIP containing a package directory. Import into staging and validate the package before moving it to its destination. Reject traversal, absolute paths, special files and archives with ambiguous package roots. Cap entry count and expanded size. Jolly Budget limits input and aggregate extracted bytes to 64 MiB and ZIP entries to 20,000. These are implementation safeguards. Its importer extracts live budget files and device settings, leaving historical backup ZIPs outside the imported package. [ZIP reader and writer](../crates/ob-format/src/archive.rs)

**Dropbox discovery.** The optional `/.ynabSettings.yroot` uses `relativeKnownBudgets` (array of budget paths) and `relativeDefaultBudgetsFolder` (string). Paths are relative to the Dropbox root. The `/YNAB` folder convention belongs to cloud discovery and does not change the package structure. [Discovery parser](../crates/ob-sync/src/lib.rs)

## 7. Interoperability checklist

- Open a copy in read-only mode first. Check the active generation and the merged result.
- Test a full snapshot, diffs from multiple devices, an already-covered diff, concurrent revisions, a tombstone, and a parent and child arriving in separate batches.
- Validate transfers, split totals, negative amounts, third decimal places, check numbers, unknown enum values and distinct category IDs with the same name.
- Test registration collisions, retries, missing uploads, and a generation switch while another replica is working. Establish a recovery path before enabling writes.
- Round-trip on copies in the exact legacy client versions you intend to support. The implementation and fixtures cover a useful subset of observed YNAB 4 behavior. Unmodeled fields, older schema variants, and precise legacy conflict handling still require independent verification.

[Compatibility tests](../crates/ob-format/tests) · [Synthetic budget fixture](../test-fixtures/budget-parity.json)
