import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/transaction_archive_editor.dart';

void main() {
  testWidgets('cloud conflict leaves the transaction draft open', (
    tester,
  ) async {
    final returnFocus = FocusNode();
    addTearDown(returnFocus.dispose);
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1280, 800);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final budget = Budget({
      'transactions': [
        {'entityId': 'T', 'date': '2026-12-01', 'amount': -5},
      ],
    });
    const conflict =
        'The synced budget changed. This transaction is outside the current filter.';
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => chooseTransactionEdit(
                context,
                budget,
                budget.transactions.single,
                cloud: true,
                registerPane: true,
                submit: (edit) async {
                  expect(edit['memo'], 'Keep my draft');
                  return conflict;
                },
              ),
              autofocus: true,
              focusNode: returnFocus,
              child: const Text('Edit a transaction'),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(returnFocus.hasFocus, isTrue);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    final memo = find.widgetWithText(TextFormField, 'Memo');
    await tester.ensureVisible(memo);
    await tester.enterText(memo, 'Keep my draft');
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(find.text('Transaction')).dx, greaterThan(900));
    tester.view.physicalSize = const Size(800, 800);
    await tester.pumpAndSettle();
    expect(find.text('Keep my draft'), findsOneWidget);
    tester.view.physicalSize = const Size(390, 800);
    await tester.pumpAndSettle();
    expect(find.text('Keep my draft'), findsOneWidget);
    expect(tester.getTopLeft(find.text('Transaction')).dx, lessThan(60));
    final save = find.widgetWithText(TextButton, 'Save Changes');
    await tester.ensureVisible(save);
    await tester.tap(save);
    await tester.pumpAndSettle();
    expect(find.text(conflict), findsOneWidget);
    expect(find.text('Keep my draft'), findsOneWidget);
    await tester.ensureVisible(memo);
    await tester.tap(memo);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Discard transaction changes?'), findsOneWidget);
    await tester.tap(find.widgetWithText(FilledButton, 'Discard'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
    expect(returnFocus.hasFocus, isTrue);
  });

  testWidgets('approval from a specific transaction returns its stable ID', (
    tester,
  ) async {
    final budget = Budget({
      'accounts': [
        {'entityId': 'A', 'accountName': 'Checking'},
      ],
      'payees': [
        {'entityId': 'P', 'name': 'Coffee shop'},
      ],
      'transactions': [
        {
          'entityId': 'T',
          'accountId': 'A',
          'payeeId': 'P',
          'date': '2026-12-01',
          'amount': -12,
          'accepted': false,
        },
      ],
    });
    Json? edit;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => FilledButton(
              onPressed: () async {
                edit = await chooseTransactionEdit(
                  context,
                  budget,
                  budget.transactions.single,
                  cloud: true,
                );
              },
              child: const Text('Edit from register'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Edit from register'));
    await tester.pumpAndSettle();
    final dialog = tester.widget<AlertDialog>(find.byType(AlertDialog));
    expect((dialog.title as Text).data, 'Coffee shop');
    await tester.tap(find.text('Approve'));
    await tester.pumpAndSettle();
    expect(edit, {
      'action': 'transaction',
      'transaction': 'T',
      'change': 'approve',
    });
    expect(find.text('Edit from register'), findsOneWidget);
  });
}
