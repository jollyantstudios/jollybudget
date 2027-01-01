import 'dart:convert';
import 'dart:io';

import 'budget.dart';
import 'nearby_payees.dart';
import 'sync/cloud_backup.dart';

typedef SavedBudget = ({String id, String name});

/// Catalog of named slots and the active slot ID.
///
/// Each slot has its own [BudgetStore] and payee location file. The reserved
/// legacy ID keeps the original single-budget filenames readable.
class SavedBudgets {
  SavedBudgets(this.directory);

  final Directory directory;
  List<SavedBudget> entries = const [(id: 'legacy', name: 'My budget')];
  String activeId = 'legacy';

  File get _file => File('${directory.path}/budgets.json');

  String get activeName =>
      entries.singleWhere((entry) => entry.id == activeId).name;

  Future<void> load() async {
    if (!await _file.exists()) return;
    final state = jsonDecode(await _file.readAsString()) as Json;
    entries = [
      for (final row in rows(state['budgets']))
        (id: row['id'] as String, name: row['name'] as String),
    ];
    activeId = state['activeId'] as String;
    if (!entries.any((entry) => entry.id == activeId)) {
      throw const FormatException('The active saved budget is missing.');
    }
  }

  File _budgetFile(String id, String name) {
    if (id == 'legacy') return File('${directory.path}/$name.json');
    if (!RegExp(r'^[0-9a-f]{24}$').hasMatch(id)) {
      throw const FormatException('Invalid saved budget identifier.');
    }
    return File('${directory.path}/$name-$id.json');
  }

  PayeeLocationStore get locations =>
      PayeeLocationStore(_budgetFile(activeId, 'payee-locations'));

  Future<BudgetStore> open(String id) async {
    final store = BudgetStore(_budgetFile(id, 'budget'));
    await store.load();
    return store;
  }

  Future<BudgetStore> switchTo(String id) async {
    if (!entries.any((entry) => entry.id == id)) {
      throw const FormatException('Saved budget is missing.');
    }
    final store = await open(id);
    await _save(entries, id);
    return store;
  }

  Future<BudgetStore> add(
    String name, {
    Budget? imported,
    List<PendingEntry> pending = const [],
    Set<String> sent = const {},
    DropboxBudgetLink? dropboxLink,
  }) async {
    final label = name.trim();
    _verifyName(label);
    final id = PendingEntry.newId();
    final store = await open(id);
    if (imported != null) {
      await store.commit(
        imported,
        pending,
        sent,
        syncedAt: dropboxLink == null ? null : DateTime.now(),
        dropboxLink: dropboxLink,
      );
    }
    await _save([...entries, (id: id, name: label)], id);
    return store;
  }

  Directory get _versions =>
      Directory('${_budgetFile(activeId, 'budget').path}.versions');

  Future<void> saveVersion(BudgetStore store, DateTime now) async {
    final directory = _versions;
    final bytes = CloudBackup.capture(activeName, store).encode();
    await directory.create(recursive: true);
    final id = '${now.millisecondsSinceEpoch}-${PendingEntry.newId()}';
    final temporary = File('${directory.path}/$id.tmp');
    try {
      await temporary.writeAsBytes(bytes, flush: true);
      await temporary.rename('${directory.path}/$id.json');
    } finally {
      if (await temporary.exists()) await temporary.delete();
    }
  }

  Future<List<({String id, DateTime date})>> versions() async {
    final directory = _versions;
    if (!await directory.exists()) return [];
    final versions = <({String id, DateTime date})>[];
    await for (final file in directory.list(followLinks: false)) {
      if (file is! File) continue;
      final id = file.uri.pathSegments.last;
      final match = _versionName.firstMatch(id);
      if (match == null) continue;
      versions.add((
        id: id,
        date: DateTime.fromMillisecondsSinceEpoch(int.parse(match[1]!)),
      ));
    }
    return versions..sort((a, b) => b.date.compareTo(a.date));
  }

  static final _versionName = RegExp(r'^(\d{1,15})-[0-9a-f]{24}\.json$');

  Future<CloudBackup> readVersion(String id) async {
    if (!_versionName.hasMatch(id)) {
      throw const FormatException('Could not open or save that budget.');
    }
    return CloudBackup.decode(
      await File('${_versions.path}/$id').readAsString(),
    );
  }

  Future<void> renameActive(String name) async {
    final label = name.trim();
    if (label == activeName) return;
    _verifyName(label);
    await _save([
      for (final entry in entries)
        entry.id == activeId ? (id: entry.id, name: label) : entry,
    ], activeId);
  }

  void _verifyName(String label) {
    if (label.isEmpty ||
        entries.any(
          (entry) => entry.name.toLowerCase() == label.toLowerCase(),
        )) {
      throw const FormatException('Enter a unique budget name.');
    }
  }

  Future<void> _save(List<SavedBudget> next, String id) async {
    final temporary = File('${_file.path}.tmp');
    await temporary.writeAsString(
      jsonEncode({
        'activeId': id,
        'budgets': [
          for (final entry in next) {'id': entry.id, 'name': entry.name},
        ],
      }),
      flush: true,
    );
    await temporary.rename(_file.path);
    entries = next;
    activeId = id;
  }
}
