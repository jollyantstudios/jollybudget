import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/saved_budgets.dart';

Budget example(String id) => Budget({
  'accounts': [
    {'entityId': id, 'accountName': 'Checking'},
  ],
});

void main() {
  test(
    'keeps the original budget, queue and active selection while switching',
    () async {
      final directory = await Directory.systemTemp.createTemp('saved-budgets-');
      addTearDown(() => directory.delete(recursive: true));
      const pending = PendingEntry(
        id: 'pending',
        account: 'A',
        date: '2026-11-28',
        amount: -1000,
        payee: 'Bakery',
        memo: '',
        cleared: false,
      );
      final original = BudgetStore(File('${directory.path}/budget.json'));
      await original.commit(example('A'), [pending], {'pending'});

      final catalog = SavedBudgets(directory);
      await catalog.load();
      expect(
        (await catalog.open(catalog.activeId)).pending.single.id,
        'pending',
      );
      await catalog.renameActive('Household');
      final other = await catalog.add('Travel');
      final otherId = catalog.activeId;
      expect(other.pending, isEmpty);
      await other.install(example('B'));

      final persisted = SavedBudgets(directory);
      await persisted.load();
      expect(persisted.activeId, otherId);
      expect(persisted.activeName, 'Travel');
      expect((await persisted.open(otherId)).lastSync, other.lastSync?.toUtc());
      final household = await persisted.switchTo('legacy');
      expect(persisted.activeName, 'Household');
      expect(household.sent, {'pending'});
      expect(household.lastSync, isNull);
      await expectLater(household.install(example('B')), throwsFormatException);
      expect(household.budget!.accounts.keys, ['A']);
      expect(household.pending.single.id, 'pending');
      expect((await persisted.switchTo(otherId)).budget!.accounts.keys, ['B']);
    },
  );
}
