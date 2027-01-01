import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/scheduled_transactions.dart';

void main() {
  testWidgets('shows live schedules for the selected account by next date', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 800);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final budget = Budget({
      'accounts': [
        {'entityId': 'A', 'accountName': 'Checking'},
        {'entityId': 'B', 'accountName': 'Savings'},
      ],
      'payees': [
        {'entityId': 'P1', 'name': 'Salary'},
        {'entityId': 'P2', 'name': 'Water bill'},
        {'entityId': 'P3', 'name': 'Deleted schedule'},
      ],
      'scheduledTransactions': [
        {
          'accountId': 'A',
          'payeeId': 'P1',
          'date': '2026-12-25',
          'amount': 1000,
          'frequency': 'Monthly',
          'memo': 'December payroll',
        },
        {
          'accountId': 'A',
          'payeeId': 'P2',
          'date': '2026-12-03',
          'amount': -18,
          'frequency': 'EveryOtherMonth',
        },
        {
          'accountId': 'A',
          'payeeId': 'P3',
          'date': '2026-12-01',
          'amount': -20,
          'isTombstone': true,
        },
        {
          'accountId': 'B',
          'targetAccountId': 'A',
          'date': '2026-12-02',
          'amount': -10,
        },
      ],
    });
    await tester.pumpWidget(
      MaterialApp(
        home: ScheduledTransactionsPage(
          budget: budget,
          formatAmount: money,
          accountId: 'A',
        ),
      ),
    );
    expect(find.text('Deleted schedule'), findsNothing);
    expect(find.text('Transfer to Checking'), findsNothing);
    expect(find.textContaining('Every other month'), findsOneWidget);
    expect(
      tester.getTopLeft(find.text('Water bill')).dy,
      lessThan(tester.getTopLeft(find.text('Salary')).dy),
    );
    await tester.tap(find.text('Salary'));
    await tester.pumpAndSettle();
    expect(find.text('December payroll'), findsOneWidget);
    expect(find.text('1000.00'), findsOneWidget);

    tester.view.physicalSize = const Size(1200, 800);
    await tester.pumpAndSettle();
    expect(find.text('Frequency'), findsOneWidget);
    expect(find.text('Transfer to Checking'), findsNothing);
    await tester.tap(find.text('Salary'));
    await tester.pumpAndSettle();
    expect(find.text('December payroll'), findsOneWidget);
    expect(find.byType(AlertDialog), findsNothing);
    tester.view.physicalSize = const Size(800, 800);
    await tester.pumpAndSettle();
    expect(find.text('December payroll'), findsNothing);
    await tester.tap(find.text('Salary'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AlertDialog, 'Salary'), findsOneWidget);
    await tester.tap(find.widgetWithText(TextButton, 'Close'));
    await tester.pumpAndSettle();
    tester.view.physicalSize = const Size(1200, 800);
    await tester.pumpAndSettle();
    expect(find.text('December payroll'), findsOneWidget);
  });
}
