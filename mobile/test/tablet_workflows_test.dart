import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/budget_table.dart';
import 'package:jolly_budget_mobile/entry_dialog.dart';
import 'package:jolly_budget_mobile/main.dart';
import 'package:jolly_budget_mobile/localizations.dart';
import 'package:jolly_budget_mobile/nearby_payees.dart';
import 'package:jolly_budget_mobile/register_columns.dart';

void main() {
  testWidgets('tablet table supports keyboard focus and mixed-script amounts', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();

    final opened = <String>[];
    const first = CategoryBalance(
      'one',
      'المواصلات Transport',
      1000,
      -1200,
      -200,
      true,
    );
    const second = CategoryBalance(
      'two',
      'المقاضي Groceries',
      2000,
      0,
      2000,
      false,
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MediaQuery(
            data: const MediaQueryData(textScaler: TextScaler.linear(2)),
            child: Directionality(
              textDirection: TextDirection.rtl,
              child: BudgetTable(
                groups: [
                  const MapEntry(
                    ('expenses', 'Dépenses et charges mensuelles'),
                    [first, second],
                  ),
                ],
                collapsed: const {},
                toggleGroup: (_) {},
                categoryName: (row) => row.name,
                formatAmount: (amount) => isolateDisplayValue(money(amount)),
                openCategory: (row) => opened.add(row.id),
                selectedCategory: null,
                editAllocation: null,
              ),
            ),
          ),
        ),
      ),
    );
    expect(
      find.bySemanticsLabel(RegExp('المواصلات Transport, Activity,.*-1.20')),
      findsOneWidget,
    );
    final ink = find.widgetWithText(InkWell, first.name);
    expect(tester.getSize(ink).height, greaterThanOrEqualTo(48));
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(opened, isNotEmpty);
    expect(tester.takeException(), isNull);
    semantics.dispose();
  });

  for (final width in [390.0, 1280.0]) {
    testWidgets(
      'a failed queue write preserves the draft and retry at $width px',
      (tester) async {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = Size(width, 800);
        addTearDown(tester.view.resetDevicePixelRatio);
        addTearDown(tester.view.resetPhysicalSize);

        final directory = Directory.systemTemp.createTempSync(
          'ob-tablet-save-',
        );
        addTearDown(() => directory.deleteSync(recursive: true));
        final budget = Budget({
          'accounts': [
            {'entityId': 'A', 'accountName': 'Checking'},
          ],
        });
        final store = BudgetStore(File('${directory.path}/budget.json'));
        final temporary = Directory('${store.file.path}.tmp');
        final original = PendingEntry(
          id: 'queued',
          account: 'A',
          date: '2026-12-01',
          amount: -1200,
          payee: 'Bakery',
          memo: '',
          cleared: false,
        );
        var calls = 0;
        final gate = Completer<void>();
        await tester.runAsync(() async {
          await store.commit(budget, [original], {});
          temporary.createSync();
        });
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: Builder(
                builder: (context) => TextButton(
                  onPressed: () => showDialog<PendingEntry>(
                    context: context,
                    builder: (_) => EntryDialog(
                      budget: budget,
                      locations: PayeeLocationStore(
                        File('${directory.path}/locations'),
                      ),
                      initial: original,
                      submit: (entry) async {
                        calls++;
                        await gate.future;
                        try {
                          await store.commit(budget, [entry], {});
                          return true;
                        } on FileSystemException {
                          return false;
                        }
                      },
                    ),
                  ),
                  child: const Text('Edit queue'),
                ),
              ),
            ),
          ),
        );
        await tester.tap(find.text('Edit queue'));
        await tester.pumpAndSettle();
        final memo = find.widgetWithText(TextFormField, 'Memo');
        await tester.ensureVisible(memo);
        await tester.enterText(memo, 'Draft survives');
        final save = find.widgetWithText(FilledButton, 'Save');
        final press = tester.widget<FilledButton>(save).onPressed!;
        await tester.runAsync(() async {
          press();
          press();
          gate.complete();
          for (
            var i = 0;
            i < 100 &&
                find
                    .text('Could not save the transaction queue.')
                    .evaluate()
                    .isEmpty;
            i++
          ) {
            await Future<void>.delayed(const Duration(milliseconds: 5));
            await tester.pump();
          }
        });
        expect(
          find.text('Could not save the transaction queue.'),
          findsOneWidget,
        );
        expect(find.text('Draft survives'), findsOneWidget);
        expect(calls, 1);
        expect(store.pending.single.memo, '');
        temporary.deleteSync();
        await tester.runAsync(() async {
          await tester.tap(save);
          for (var i = 0; i < 100 && store.pending.single.memo.isEmpty; i++) {
            await Future<void>.delayed(const Duration(milliseconds: 5));
            await tester.pump();
          }
        });
        await tester.pumpAndSettle();
        expect(store.pending.single.id, original.id);
        expect(store.pending.single.memo, 'Draft survives');
        expect(calls, 2);
        expect(find.byType(EntryDialog), findsNothing);
      },
    );
  }

  final tenYearFixture = Platform.environment['OB_TABLET_TEST_BUDGET'];
  testWidgets('ten-year register builds lazily while scrolling and searching', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1280, 800);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final directory = Directory.systemTemp.createTempSync('ob-tablet-large-');
    addTearDown(() => directory.deleteSync(recursive: true));
    const storage = MethodChannel('plugins.flutter.io/path_provider');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(storage, (_) async => directory.path);
    addTearDown(() => messenger.setMockMethodCallHandler(storage, null));
    final budget = Budget(
      jsonDecode(File(tenYearFixture!).readAsStringSync()) as Json,
    );
    expect(budget.transactions.length, greaterThan(8000));
    await tester.runAsync(() async {
      await BudgetStore(File('${directory.path}/budget.json'))
          .commit(budget, [], {});
      await tester.pumpWidget(const MaterialApp(home: BudgetHome()));
      for (
        var i = 0;
        i < 100 && find.text('Available to Budget').evaluate().isEmpty;
        i++
      ) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
        await tester.pump();
      }
    });
    expect(find.text('Available to Budget'), findsOneWidget);
    final clock = Stopwatch()..start();
    await tester.tap(find.widgetWithText(ListTile, 'All Accounts'));
    await tester.pumpAndSettle();
    expect(find.byType(RegisterColumns).evaluate().length, lessThan(100));
    final register = find.byWidgetPredicate(
      (widget) =>
          widget is ListView &&
          widget.key?.toString().contains('register-scroll') == true,
    );
    await tester.drag(register, const Offset(0, -420));
    await tester.pumpAndSettle();
    expect(find.byType(RegisterColumns).evaluate().length, lessThan(100));
    await tester.enterText(find.byType(TextField), 'zzzz-ob-no-match');
    await tester.pumpAndSettle();
    expect(find.text('No matching transactions'), findsOneWidget);
    await tester.tap(find.text('Clear search and filters'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Hide reconciled'));
    await tester.pumpAndSettle();
    expect(find.byType(RegisterColumns).evaluate().length, lessThan(100));
    final row = find.byType(RegisterColumns).hitTestable().at(1);
    await tester.tap(row);
    await tester.pumpAndSettle();
    expect(find.byType(CloseButton), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'simulated-sync-marker');
    await tester.pumpAndSettle();
    expect(find.text('No matching transactions'), findsOneWidget);

    // Exercise the same store install used by sync, while the register still
    // holds its current filter and the large-snapshot row cache.
    final dynamic home = tester.state(find.byType(BudgetHome));
    final liveStore = home.store as BudgetStore;
    final snapshot = Budget({
      ...budget.source,
      'transactions': [
        ...rows(budget.source['transactions']),
        {
          'entityId': 'simulated-sync-transaction',
          'accountId': budget.accounts.keys.first,
          'date': '2026-12-01',
          'amount': -15,
          'memo': 'simulated-sync-marker',
        },
      ],
    });
    await tester.runAsync(() => liveStore.install(snapshot));
    await tester.enterText(find.byType(TextField), 'simulated-sync-marker ');
    await tester.pumpAndSettle();
    expect(find.text('No matching transactions'), findsNothing);
    expect(find.byType(RegisterColumns), findsNWidgets(2));
    await tester.tap(find.byType(RegisterColumns).hitTestable().at(1));
    await tester.pumpAndSettle();
    expect(find.text('simulated-sync-marker'), findsOneWidget);
    debugPrint(
      'Ten-year register scroll, search, filter, selection, and snapshot refresh: ${clock.elapsedMilliseconds} ms (widget test)',
    );
    expect(tester.takeException(), isNull);
  }, skip: tenYearFixture == null);
}
