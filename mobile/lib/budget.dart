import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'budget_engine.dart';

import 'sync/cloud_preferences.dart';

typedef Json = Map<String, dynamic>;

List<Json> rows(Object? value) {
  if (value == null) return [];
  return (value as List).cast<Json>();
}

String dateKey(DateTime value) => value.toIso8601String().substring(0, 10);

int? parseAmount(String value) {
  final match = RegExp(r'^([+-]?)(\d{1,12})(?:[.,](\d{1,3}))?$')
      .firstMatch(value.trim());
  if (match == null) return null;
  final amount =
      int.parse(match[2]!) * 1000 +
      int.parse((match[3] ?? '').padRight(3, '0'));
  return match[1] == '-' ? -amount : amount;
}

int snapshotAmount(Object? value) {
  if (value == null) return 0;
  if (value is num && value.isFinite && value.abs() < 1e13) {
    return (value * 1000).round();
  }
  throw const FormatException('Invalid budget amount.');
}

String money(int amount) {
  final magnitude = amount.abs();
  final fraction = (magnitude % 1000).toString().padLeft(3, '0');
  final decimals = fraction.endsWith('0') ? fraction.substring(0, 2) : fraction;
  return '${amount < 0 ? '-' : ''}${magnitude ~/ 1000}.$decimals';
}

bool live(Json row) => row['isTombstone'] != true && row['isDeleted'] != true;

/// Imported budget JSON with indexes for labels and entity lookups.
///
/// [source] is retained for storage and native calculations. The indexes skip
/// deleted rows without dropping the original fields from that snapshot.
class Budget {
  Budget(this.source) {
    for (final account in rows(source['accounts']).where(live)) {
      accounts[account['entityId'] as String] = account;
      account['accountName'] as String;
    }
    for (final group in rows(source['masterCategories']).where(live)) {
      for (final category in rows(group['subCategories']).where(live)) {
        categoryGroupIds[category['entityId'] as String] =
            group['entityId'] as String?;
        categoryGroups[category['entityId'] as String] =
            group['name'] as String;
        categories[category['entityId'] as String] =
            '${group['name']}:${category['name']}';
        categoryNames[category['entityId'] as String] =
            category['name'] as String;
      }
    }
    for (final payee in rows(source['payees']).where(live)) {
      final id = payee['entityId'] as String;
      payees[id] = payee['name'] as String;
      sourcePayees[id] = payee;
    }
    for (final entry in transactions) {
      snapshotAmount(entry['amount']);
      final date = entry['date'] as String?;
      if (date == null || DateTime.tryParse(date) == null) {
        throw const FormatException('Invalid transaction date.');
      }
      for (final split in rows(entry['subTransactions']).where(live)) {
        snapshotAmount(split['amount']);
      }
    }
    for (final month in rows(source['monthlyBudgets']).where(live)) {
      month['month'] as String;
      for (final category in rows(
        month['monthlySubCategoryBudgets'],
      ).where(live)) {
        snapshotAmount(category['budgeted']);
      }
    }
  }

  factory Budget.decode(String payload) {
    final value = jsonDecode(payload);
    if (value is! Json ||
        value['accounts'] is! List ||
        value['transactions'] is! List ||
        value['masterCategories'] is! List ||
        value['monthlyBudgets'] is! List) {
      throw const FormatException('Expected a YNAB 4 budget snapshot.');
    }
    return Budget(value);
  }

  final Json source;
  final accounts = <String, Json>{};
  final categories = <String, String>{};
  final categoryNames = <String, String>{};
  final categoryGroupIds = <String, String?>{};
  final categoryGroups = <String, String>{};
  final payees = <String, String>{};
  final sourcePayees = <String, Json>{};
  late final transactions = rows(source['transactions']).where(live).toList();
  Json get metadata => source['budgetMetaData'] as Json? ?? {};

  String get currency => metadata['currencyISOSymbol'] as String? ?? '';
  String? get currencyLocale => metadata['currencyLocale'] as String?;

  late final Map<String, AccountTotals> _syncedAccountTotals =
      _readAccountTotals();

  Map<String, AccountTotals> _readAccountTotals() {
    final native = nativeAccountTotals({
      'accounts': accounts.values.toList(),
      'transactions': transactions,
    });
    if (native != null &&
        transactions.every((row) => accounts.containsKey(row['accountId']))) {
      return native;
    }
    final totals = <String, AccountTotals>{};
    for (final row in transactions) {
      final id = row['accountId'];
      if (id is! String) continue;
      _addAccountAmount(
        totals,
        id,
        snapshotAmount(row['amount']),
        row['cleared'] == 'Cleared' || row['cleared'] == 'Reconciled',
      );
    }
    return totals;
  }

  void _addAccountAmount(
    Map<String, AccountTotals> totals,
    String account,
    int amount,
    bool cleared,
  ) {
    final current = totals[account] ?? (cleared: 0, uncleared: 0);
    totals[account] = (
      cleared: current.cleared + (cleared ? amount : 0),
      uncleared: current.uncleared + (cleared ? 0 : amount),
    );
  }

  Map<String, AccountTotals> _accountTotalsWithQueue(
    List<PendingEntry> pending,
  ) {
    if (pending.isEmpty) return _syncedAccountTotals;
    final totals = Map<String, AccountTotals>.of(_syncedAccountTotals);
    for (final entry in pending) {
      _addAccountAmount(totals, entry.account, entry.amount, entry.cleared);
      if (entry.targetAccount case final target?) {
        _addAccountAmount(totals, target, -entry.amount, false);
      }
    }
    return totals;
  }

  AccountTotals accountTotals(String? account, List<PendingEntry> pending) {
    final totals = _accountTotalsWithQueue(pending);
    if (account != null) return totals[account] ?? (cleared: 0, uncleared: 0);
    var cleared = 0;
    var uncleared = 0;
    for (final value in totals.values) {
      cleared += value.cleared;
      uncleared += value.uncleared;
    }
    return (cleared: cleared, uncleared: uncleared);
  }

  Map<String, int> accountBalances(List<PendingEntry> pending) =>
      _accountTotalsWithQueue(pending)
          .map((id, totals) => MapEntry(id, totals.cleared + totals.uncleared));

  int accountBalance(String account, List<PendingEntry> pending) {
    final totals = accountTotals(account, pending);
    return totals.cleared + totals.uncleared;
  }

  List<CategoryBalance> categoryBalances(
    String through,
    List<PendingEntry> pending,
  ) => monthSummary(through, pending).categories;

  // The snapshot never changes, so it is encoded for the engine once, not per month.
  late final String _encodedSource = jsonEncode(source);
  // Months without queued entries stay valid however the queue changes.
  final _syncedSummaries = <String, MonthSummary>{};
  final _monthlySummaries = <String, MonthSummary>{};
  List<PendingEntry> _monthlyQueue = const [];
  MonthSummary monthSummary(String through, List<PendingEntry> pending) {
    if (pending.isEmpty) {
      return _syncedSummaries.putIfAbsent(
        through,
        () => _computeMonthSummary(through, pending),
      );
    }
    if (pending.length != _monthlyQueue.length ||
        pending.asMap().entries.any(
          (entry) => !identical(entry.value, _monthlyQueue[entry.key]),
        )) {
      _monthlyQueue = List.of(pending);
      _monthlySummaries.clear();
    }
    return _monthlySummaries.putIfAbsent(
      through,
      () => _computeMonthSummary(through, pending),
    );
  }

  MonthSummary _computeMonthSummary(
    String through,
    List<PendingEntry> pending,
  ) {
    final summary = nativeMonthSummary(
      _encodedSource,
      through,
      pending.map((entry) => entry.toJson()).toList(),
    );
    if (summary == null) return _localMonthSummary(through, pending);
    final byId = summary['categories'] as Json;
    return MonthSummary(summary['available'] as int, [
      for (final id in categories.keys)
        CategoryBalance(
          id,
          categoryNames[id]!,
          byId[id]?['budgeted'] as int? ?? 0,
          byId[id]?['activity'] as int? ?? 0,
          byId[id]?['balance'] as int? ?? 0,
          byId[id]?['carriesOverspending'] == true,
        ),
    ]);
  }

  MonthSummary _localMonthSummary(String through, List<PendingEntry> pending) {
    final byMonth = <String, Map<String, int>>{};
    final allocations = <String, List<Json>>{};
    final income = <String, int>{};
    const uncategorized = 'uncategorized';
    void addIncome(String month, int value) {
      if (month.compareTo(through) <= 0) {
        income.update(month, (amount) => amount + value, ifAbsent: () => value);
      }
    }

    void add(String month, String? category, int amount) {
      if (category == 'Category/__ImmediateIncome__') {
        addIncome(month, amount);
        return;
      }
      if (category == 'Category/__DeferredIncome__') {
        final date = DateTime.parse('$month-01');
        addIncome(
          dateKey(DateTime(date.year, date.month + 1)).substring(0, 7),
          amount,
        );
        return;
      }
      if (month.compareTo(through) > 0) return;
      final amounts = byMonth.putIfAbsent(month, () => {});
      amounts.update(
        category ?? uncategorized,
        (value) => value + amount,
        ifAbsent: () => amount,
      );
    }

    for (final entry in transactions) {
      if (accounts[entry['accountId']]?['onBudget'] != true) continue;
      final month = (entry['date'] as String).substring(0, 7);
      final splits = rows(entry['subTransactions']).where(live).toList();
      for (final line in splits.isEmpty ? [entry] : splits) {
        if (line['categoryId'] == null &&
            accounts[line['targetAccountId'] ??
                    sourcePayees[line['payeeId']]?['targetAccountId']]?['onBudget'] ==
                true) {
          continue;
        }
        add(
          month,
          line['categoryId'] as String?,
          snapshotAmount(line['amount']),
        );
      }
    }
    for (final entry in pending) {
      final month = entry.date.substring(0, 7);
      final sourceOnBudget = accounts[entry.account]?['onBudget'] == true;
      if (entry.targetAccount case final target?) {
        final targetOnBudget = accounts[target]?['onBudget'] == true;
        if (sourceOnBudget != targetOnBudget) {
          add(
            month,
            entry.category,
            sourceOnBudget ? entry.amount : -entry.amount,
          );
        }
      } else if (sourceOnBudget) {
        if (entry.splits.isEmpty) add(month, entry.category, entry.amount);
        for (final split in entry.splits) {
          add(month, split.category, split.amount);
        }
      }
    }
    for (final entry in rows(source['monthlyBudgets']).where(live)) {
      final month = (entry['month'] as String).substring(0, 7);
      if (month.compareTo(through) <= 0) {
        allocations[month] = rows(entry['monthlySubCategoryBudgets'])
            .where(live)
            .toList();
      }
    }
    final months = {
      ...byMonth.keys,
      ...allocations.keys,
      ...income.keys,
      through,
    }.toList()..sort();
    final balances = <String, int>{};
    final confined = <String, bool>{};
    var budgeted = <String, int>{};
    var available = 0;
    for (final month in months) {
      for (final id in balances.keys.toList()) {
        if (balances[id]! < 0 && confined[id] != true) {
          available += balances[id]!;
          balances[id] = 0;
        }
      }
      budgeted = {};
      for (final row in allocations[month] ?? <Json>[]) {
        final id = row['categoryId'] as String;
        budgeted[id] = snapshotAmount(row['budgeted']);
        final handling = row['overspendingHandling'];
        if (handling == 'Confined' ||
            handling == 'AffectsBuffer' ||
            handling == 'General') {
          confined[id] = handling == 'Confined';
        }
      }
      available +=
          (income[month] ?? 0) -
          budgeted.values.fold(0, (sum, value) => sum + value);
      final activity = byMonth[month] ?? {};
      for (final id in {...activity.keys, ...budgeted.keys}) {
        balances[id] =
            (balances[id] ?? 0) + (activity[id] ?? 0) + (budgeted[id] ?? 0);
      }
    }
    return MonthSummary(available, [
      for (final id in categories.keys)
        CategoryBalance(
          id,
          categoryNames[id]!,
          budgeted[id] ?? 0,
          byMonth[through]?[id] ?? 0,
          balances[id] ?? 0,
          confined[id] == true && (balances[id] ?? 0) < 0,
        ),
    ]);
  }
}

class MonthSummary {
  const MonthSummary(this.available, this.categories);
  final int available;
  final List<CategoryBalance> categories;
}

class CategoryBalance {
  const CategoryBalance(
    this.id,
    this.name,
    this.budgeted,
    this.activity,
    this.balance,
    this.carriesOverspending,
  );
  final String id, name;
  final int budgeted;
  final int activity;
  final int balance;
  final bool carriesOverspending;
}

const splitCategory = 'Category/__Split__';
const immediateIncome = 'Category/__ImmediateIncome__';
const deferredIncome = 'Category/__DeferredIncome__';
const debtCategoryGroup = 'MasterCategory/__PreYNABDebtMaster__';
const transactionFlags = ['Red', 'Orange', 'Yellow', 'Green', 'Blue', 'Purple'];

class PendingSplit {
  const PendingSplit(this.amount, this.category, this.memo);

  factory PendingSplit.fromJson(Json row) => PendingSplit(
    row['amount'] as int,
    row['category'] as String?,
    row['memo'] as String,
  );

  final int amount;
  final String? category;
  final String memo;

  Json toJson() => {'amount': amount, 'category': category, 'memo': memo};

  bool matches(Json row) =>
      snapshotAmount(row['amount']) == amount &&
      row['categoryId'] == category &&
      (row['memo'] ?? '') == memo;
}

class PendingEntry {
  const PendingEntry({
    required this.id,
    required this.account,
    required this.date,
    required this.amount,
    required this.payee,
    required this.memo,
    required this.cleared,
    this.category,
    this.targetAccount,
    this.flag,
    this.checkNumber = '',
    this.splits = const [],
  });

  factory PendingEntry.fromJson(Json row) => PendingEntry(
    id: row['id'] as String,
    account: row['account'] as String,
    date: row['date'] as String,
    amount: row['amount'] as int,
    payee: row['payee'] as String,
    memo: row['memo'] as String,
    cleared: row['cleared'] as bool,
    category: row['category'] as String?,
    targetAccount: row['targetAccount'] as String?,
    flag: row['flag'] as String?,
    checkNumber: row['checkNumber'] as String? ?? '',
    splits: rows(row['splits']).map(PendingSplit.fromJson).toList(),
  );

  final String id, account, date, payee, memo, checkNumber;
  final String? category, targetAccount, flag;
  final List<PendingSplit> splits;
  final int amount;
  final bool cleared;

  Json toJson() => {
    'id': id,
    'account': account,
    'date': date,
    'amount': amount,
    'payee': payee,
    'memo': memo,
    'cleared': cleared,
    'category': category,
    'targetAccount': targetAccount,
    'flag': flag,
    'checkNumber': checkNumber,
    'splits': splits.map((split) => split.toJson()).toList(),
  };

  static String newId() {
    final random = Random.secure();
    return List.generate(
      24,
      (_) => random.nextInt(16).toRadixString(16),
    ).join();
  }
}

class DropboxBudgetLink {
  const DropboxBudgetLink(
    this.path,
    this.folderId,
    this.knowledge, {
    this.downloadedAt,
    this.provider = 'dropbox',
  });

  DropboxBudgetLink.fromJson(Json json)
    : this(
        json['path'] as String,
        json['folderId'] as String,
        Map<String, int>.from(json['knowledge'] as Map),
        downloadedAt: DateTime.tryParse(json['downloadedAt'] as String? ?? ''),
        provider: json['provider'] as String? ?? 'dropbox',
      );

  final String provider;
  final String path;
  final String folderId;
  final Map<String, int> knowledge;

  final DateTime? downloadedAt;

  Json toJson() => {
    'path': path,
    'folderId': folderId,
    if (provider != 'dropbox') 'provider': provider,
    'knowledge': knowledge,
    if (downloadedAt != null)
      'downloadedAt': downloadedAt!.toUtc().toIso8601String(),
  };
}

/// Durable app state for one saved budget slot.
///
/// Keep the imported snapshot, transaction queue, and sent IDs together across
/// restarts. A linked budget can also have a native package mirror, which tracks
/// provider revisions and device diffs independently of this screen state.
class BudgetStore {
  BudgetStore(this.file);
  final File file;
  late final cloudPreferences = CloudPreferences(file, () => cloud?.provider);
  Budget? budget;
  List<PendingEntry> pending = [];
  Set<String> sent = {};
  DateTime? lastSync;
  DropboxBudgetLink? cloud;
  DropboxBudgetLink? get dropbox => cloud?.provider == 'dropbox' ? cloud : null;
  DropboxBudgetLink? get googleDrive =>
      cloud?.provider == 'google-drive' ? cloud : null;
  DropboxBudgetLink? get icloud => cloud?.provider == 'icloud' ? cloud : null;
  bool _writing = false;

  List<PendingEntry> get unsent =>
      pending.where((entry) => !sent.contains(entry.id)).toList();

  Future<void> load() async {
    await cloudPreferences.load();
    if (!await file.exists()) return;
    final state = jsonDecode(await file.readAsString()) as Json;
    budget = state['budget'] == null ? null : Budget(state['budget'] as Json);
    pending = rows(state['pending']).map(PendingEntry.fromJson).toList();
    sent = (state['sent'] as List).cast<String>().toSet();
    lastSync = DateTime.tryParse(state['lastSync'] as String? ?? '');
    if (state['dropbox'] case final Json link) {
      cloud = DropboxBudgetLink.fromJson(link);
    }
  }

  Future<void> commit(
    Budget? nextBudget,
    List<PendingEntry> nextPending,
    Set<String> nextSent, {
    DateTime? syncedAt,
    DropboxBudgetLink? dropboxLink,
  }) async {
    if (_writing) throw StateError('A budget write is already in progress.');
    _writing = true;
    try {
      final temporary = File('${file.path}.tmp');
      await temporary.writeAsString(
        jsonEncode({
          'budget': nextBudget?.source,
          'pending': nextPending.map((entry) => entry.toJson()).toList(),
          'sent': nextSent.toList(),
          'lastSync': (syncedAt ?? lastSync)?.toUtc().toIso8601String(),
          'dropbox': (dropboxLink ?? cloud)?.toJson(),
        }),
        flush: true,
      );
      // Publish persisted state before changing the version shown by widgets.
      await temporary.rename(file.path);
      budget = nextBudget;
      pending = nextPending;
      sent = nextSent;
      lastSync = syncedAt ?? lastSync;
      cloud = dropboxLink ?? cloud;
    } finally {
      _writing = false;
    }
  }

  void validateCloudLink(DropboxBudgetLink dropboxLink) {
    if (sent.isNotEmpty) {
      throw const FormatException(
        'Finish reviewing the sent Wi-Fi batch before refreshing from cloud storage.',
      );
    }
    final previous = cloud;
    if (previous == null ||
        previous.provider != dropboxLink.provider ||
        previous.folderId != dropboxLink.folderId) {
      throw const FormatException('This is a different cloud budget folder.');
    }
    if (previous.knowledge.entries.any(
      (entry) => (dropboxLink.knowledge[entry.key] ?? 0) < entry.value,
    )) {
      throw const FormatException(
        'The cloud budget is older or incomplete. Wait for it to finish syncing.',
      );
    }
  }

  Future<void> install(
    Budget snapshot, {
    DropboxBudgetLink? dropboxLink,
    Set<String> wifiAccepted = const {},
  }) async {
    if (dropboxLink != null) validateCloudLink(dropboxLink);

    final current = budget;
    if (current != null &&
        current.accounts.isNotEmpty &&
        snapshot.accounts.isNotEmpty &&
        !current.accounts.keys.any(snapshot.accounts.containsKey)) {
      throw const FormatException(
        'This snapshot appears to belong to a different budget. Switch budgets on the phone before syncing.',
      );
    }

    final existingIds =
        budget?.transactions.map((row) => row['entityId']).toSet() ?? {};
    final newRows = snapshot.transactions
        .where((row) => !existingIds.contains(row['entityId']))
        .toList();
    final remaining = <PendingEntry>[];
    for (final entry in pending) {
      if (wifiAccepted.contains(entry.id)) continue;
      bool hasCategory(String? id) =>
          id == null ||
          snapshot.categories.containsKey(id) ||
          incomeIds.contains(id);
      if (!snapshot.accounts.containsKey(entry.account) ||
          (entry.targetAccount != null &&
              !snapshot.accounts.containsKey(entry.targetAccount)) ||
          !hasCategory(entry.category) ||
          entry.splits.any((split) => !hasCategory(split.category))) {
        throw const FormatException(
          'The incoming budget is missing an account or category used by a queued transaction.',
        );
      }

      final target = entry.targetAccount;
      final sourceOnBudget =
          snapshot.accounts[entry.account]?['onBudget'] == true;
      final match = dropboxLink == null && sent.contains(entry.id)
          ? newRows.indexWhere(
              (row) =>
                  row['accountId'] == entry.account &&
                  (row['date'] as String).startsWith(entry.date) &&
                  snapshotAmount(row['amount']) == entry.amount &&
                  (row['memo'] ?? '') == entry.memo &&
                  (target == null
                      ? _matchesPurchase(snapshot, entry, row)
                      : (row['targetAccountId'] ??
                                    snapshot
                                        .sourcePayees[row['payeeId']]?['targetAccountId']) ==
                                target &&
                            row['categoryId'] ==
                                (sourceOnBudget ? entry.category : null)),
            )
          : -1;
      final counterpart = match >= 0 && target != null
          ? newRows.indexWhere(
              (row) =>
                  row['accountId'] == target &&
                  (row['targetAccountId'] ??
                          snapshot
                              .sourcePayees[row['payeeId']]?['targetAccountId']) ==
                      entry.account &&
                  (row['date'] as String).startsWith(entry.date) &&
                  snapshotAmount(row['amount']) == -entry.amount &&
                  row['categoryId'] == (sourceOnBudget ? null : entry.category),
            )
          : -1;
      if (match >= 0 && (target == null || counterpart >= 0)) {
        if (counterpart >= 0) newRows.removeAt(counterpart);
        newRows.removeAt(
          match - (counterpart >= 0 && counterpart < match ? 1 : 0),
        );
      } else {
        remaining.add(entry);
      }
    }
    await commit(
      snapshot,
      remaining,
      sent.intersection(remaining.map((entry) => entry.id).toSet()),
      syncedAt: dropboxLink == null ? DateTime.now() : null,
      dropboxLink: dropboxLink,
    );
  }
}

const incomeIds = {
  'Category/__ImmediateIncome__',
  'Category/__DeferredIncome__',
};

bool _matchesPurchase(Budget budget, PendingEntry entry, Json row) {
  if ((row['importedPayee'] ?? budget.payees[row['payeeId']] ?? '') !=
          entry.payee &&
      (budget.payees[row['payeeId']] ?? '') != entry.payee) {
    return false;
  }
  if (row['categoryId'] !=
      (entry.splits.isEmpty ? entry.category : splitCategory)) {
    return false;
  }
  final lines = rows(row['subTransactions']).where(live).toList();
  if (lines.length != entry.splits.length) return false;
  for (final split in entry.splits) {
    final match = lines.indexWhere(split.matches);
    if (match < 0) return false;
    lines.removeAt(match);
  }
  return true;
}
