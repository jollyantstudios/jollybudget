import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jolly_budget_mobile/budget.dart';

void main() {
  test('shared fixture matches Rust budget and register totals', () {
    final fixture = jsonDecode(
      File('../test-fixtures/budget-parity.json').readAsStringSync(),
    ) as Json;
    final budget = Budget(fixture['budget'] as Json);
    final queue = rows(fixture['pending']).map(PendingEntry.fromJson).toList();

    for (final scenario in rows(fixture['cases'])) {
      final month = scenario['month'] as String;
      final pending = scenario['includePending'] == true
          ? queue
          : const <PendingEntry>[];
      final summary = budget.monthSummary(month, pending);
      expect(summary.available, scenario['available'], reason: month);
      expect(
        {
          for (final category in summary.categories)
            category.id: category.balance,
        },
        scenario['categoryBalances'],
        reason: month,
      );
      for (final entry in (scenario['accountTotals'] as Json).entries) {
        final totals = budget.accountTotals(entry.key, pending);
        expect(
          [totals.cleared, totals.uncleared],
          entry.value,
          reason: entry.key,
        );
      }
    }
  });
}
