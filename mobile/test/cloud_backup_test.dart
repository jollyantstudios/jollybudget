import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/saved_budgets.dart';
import 'package:jolly_budget_mobile/sync/cloud_backup.dart';
import 'package:jolly_budget_mobile/sync/cloud_preferences.dart';

void main() {
  test(
    'pull and push settings are independent and persist per budget',
    () async {
      final folder = await Directory.systemTemp.createTemp(
        'cloud-preferences-',
      );
      addTearDown(() => folder.delete(recursive: true));
      final file = File('${folder.path}/budget.json');
      final preferences = CloudPreferences(file, () => 'dropbox');
      expect(preferences[CloudService.dropbox], (pull: true, push: true));
      expect(preferences[CloudService.googleDrive], (pull: false, push: false));
      await preferences.change(CloudService.dropbox, (pull: true, push: false));
      await preferences.change(CloudService.googleDrive, (
        pull: false,
        push: true,
      ));
      final reopened = CloudPreferences(file, () => 'dropbox');
      await reopened.load();
      expect(reopened[CloudService.dropbox], (pull: true, push: false));
      expect(reopened[CloudService.googleDrive], (pull: false, push: true));
    },
  );

  test('recovery preserves the queue and opens as a separate budget', () async {
    final folder = await Directory.systemTemp.createTemp('cloud-recovery-');
    addTearDown(() => folder.delete(recursive: true));
    final store = BudgetStore(File('${folder.path}/source.json'));
    final pending = PendingEntry(
      id: PendingEntry.newId(),
      account: 'checking',
      date: '2026-11-30',
      amount: -12340,
      payee: 'Example',
      memo: '',
      cleared: false,
    );
    await store.commit(Budget({}), [pending], {pending.id});
    final bytes = CloudBackup.capture('Example', store).encode();
    final recovery = CloudBackup.decode(utf8.decode(bytes));
    final restored = await SavedBudgets(folder).add(
      recovery.name,
      imported: recovery.budget,
      pending: recovery.pending,
      sent: recovery.sent,
    );
    expect(restored.pending.single.toJson(), pending.toJson());
    expect(restored.sent, {pending.id});
    expect(restored.cloud, isNull);
    expect(restored.file.path, isNot(store.file.path));
  });
}
