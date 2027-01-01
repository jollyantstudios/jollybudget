import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/allocation_editor.dart';
import 'package:jolly_budget_mobile/amount_keypad.dart';
import 'package:jolly_budget_mobile/entry_chooser.dart';
import 'package:jolly_budget_mobile/entry_dialog.dart';
import 'package:jolly_budget_mobile/appearance.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/nearby_payees.dart';
import 'package:jolly_budget_mobile/main.dart';
import 'package:jolly_budget_mobile/payee_picker.dart';
import 'package:jolly_budget_mobile/register_columns.dart';
import 'package:jolly_budget_mobile/saved_budgets.dart';
import 'package:jolly_budget_mobile/transaction_archive_editor.dart';

void main() {
  testWidgets('ZIP editing preserves outflow direction and adds a payee', (
    tester,
  ) async {
    final budget = Budget({
      'transactions': [
        {'entityId': 'entry', 'date': '2026-11-19', 'amount': -6},
      ],
    });
    Json? request;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                request = await Navigator.of(context).push<Json>(
                  MaterialPageRoute(
                    builder: (_) => TransactionArchiveEditor(
                      budget: budget,
                      archiveName: 'test-budget.zip',
                    ),
                  ),
                );
              },
              child: const Text('Open ZIP register'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open ZIP register'));
    await tester.pumpAndSettle();
    expect(find.text('test-budget.zip'), findsOneWidget);
    expect(find.byType(RegisterColumns), findsWidgets);
    await tester.tap(find.text('Transaction'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Calculate amount'));
    await tester.pumpAndSettle();
    for (final digit in ['9', '.', '1', '2', '5']) {
      await tester.tap(find.text(digit));
      await tester.pump();
    }
    await tester.tap(find.text('Use amount'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.widgetWithText(ListTile, 'Payee'));
    await tester.tap(find.widgetWithText(ListTile, 'Payee'));
    await tester.pumpAndSettle();
    expect(find.text('Find nearby'), findsNothing);
    await tester.enterText(find.byType(TextField).last, 'Corner shop');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Use “Corner shop”'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Export edited ZIP'));
    await tester.tap(find.text('Export edited ZIP'));
    await tester.pumpAndSettle();
    expect(request, {
      'action': 'transaction',
      'transaction': 'entry',
      'change': 'details',
      'milli': -9125,
      'payee': {'name': 'Corner shop'},
    });
  });

  testWidgets('ZIP details send only changed fields for a reconciled entry', (
    tester,
  ) async {
    final budget = Budget({
      'accounts': [
        {'entityId': 'account', 'accountName': 'Checking', 'onBudget': true},
      ],
      'masterCategories': [
        {
          'entityId': 'group',
          'name': 'Food',
          'subCategories': [
            {'entityId': 'category', 'name': 'Groceries'},
          ],
        },
      ],
      'transactions': [
        {
          'entityId': 'entry',
          'accountId': 'account',
          'categoryId': 'category',
          'date': '2026-11-19',
          'amount': -6,
          'cleared': 'Reconciled',
          'checkNumber': 44,
          'memo': 'Original',
        },
      ],
    });
    Json? request;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                request = await Navigator.of(context).push<Json>(
                  MaterialPageRoute(
                    builder: (_) => TransactionArchiveEditor(budget: budget),
                  ),
                );
              },
              child: const Text('Open ZIP register'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open ZIP register'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Transaction'));
    await tester.pumpAndSettle();
    expect(find.text('Mark as Uncleared'), findsNothing);
    expect(find.text('Choose date'), findsNothing);
    expect(find.text('44'), findsOneWidget);
    final save = find.widgetWithText(TextButton, 'Save Changes');
    expect(tester.widget<TextButton>(save).onPressed, isNull);
    await tester.tap(find.byType(EntryChooser));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Uncategorized'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextFormField).first, 'Updated');
    await tester.pumpAndSettle();
    await tester.ensureVisible(save);
    await tester.tap(save);
    await tester.pumpAndSettle();
    expect(request, {
      'action': 'transaction',
      'transaction': 'entry',
      'change': 'details',
      'memo': 'Updated',
      'category': null,
    });
  });

  testWidgets('cover overspending drafts a move from a funded category', (
    tester,
  ) async {
    final budget = Budget({
      'accounts': [
        {'entityId': 'account', 'accountName': 'Checking', 'onBudget': true},
      ],
      'masterCategories': [
        {
          'entityId': 'group',
          'name': 'Food',
          'subCategories': [
            {'entityId': 'source', 'name': 'Groceries'},
            {'entityId': 'target', 'name': 'Restaurants'},
            {'entityId': 'empty', 'name': 'Snacks'},
          ],
        },
      ],
      'monthlyBudgets': [
        {
          'month': '2026-11-01',
          'monthlySubCategoryBudgets': [
            {'categoryId': 'source', 'budgeted': 50},
          ],
        },
      ],
      'transactions': [
        {
          'date': '2026-11-18',
          'accountId': 'account',
          'categoryId': 'target',
          'amount': -12.125,
        },
      ],
    });
    Json? draft;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                draft = await showDialog<Json>(
                  context: context,
                  builder: (_) => AllocationEditor(budget: budget),
                );
              },
              child: const Text('Open editor'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open editor'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Set allocation'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cover Overspending').last);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextFormField).first, '2026-11');

    Future<void> select(int chooser, String label) async {
      await tester.tap(find.byType(EntryChooser).at(chooser));
      await tester.pumpAndSettle();
      await tester.tap(find.text(label).last);
      await tester.pumpAndSettle();
    }

    await select(0, 'Food:Snacks');
    await select(1, 'Food:Restaurants');
    final export = find.widgetWithText(FilledButton, 'Export edited ZIP');
    expect(tester.widget<FilledButton>(export).onPressed, isNull);
    expect(
      find.text('The source category cannot cover 12.125.'),
      findsOneWidget,
    );
    await select(0, 'Food:Groceries');
    expect(find.text('Amount needed: 12.125'), findsOneWidget);
    await tester.tap(export);
    await tester.pumpAndSettle();
    expect(draft, {
      'action': 'move',
      'month': '2026-11',
      'category': 'source',
      'target': 'target',
      'milli': 12125,
    });
  });

  testWidgets(
    'use last month’s allocation and net spending across the year boundary',
    (tester) async {
      final budget = Budget({
        'accounts': [
          {'entityId': 'account', 'accountName': 'Checking', 'onBudget': true},
        ],
        'transactions': [
          {
            'date': '2026-12-10',
            'accountId': 'account',
            'categoryId': 'category',
            'amount': -21.125,
          },
          {
            'date': '2026-12-14',
            'accountId': 'account',
            'categoryId': 'category',
            'amount': 5,
          },
          {
            'date': '2027-01-15',
            'accountId': 'account',
            'categoryId': 'category',
            'amount': -100,
          },
        ],
        'masterCategories': [
          {
            'entityId': 'group',
            'name': 'Food',
            'subCategories': [
              {'entityId': 'category', 'name': 'Groceries'},
            ],
          },
        ],
        'monthlyBudgets': [
          {
            'month': '2026-12-01',
            'monthlySubCategoryBudgets': [
              {'categoryId': 'category', 'budgeted': 57.125},
            ],
          },
        ],
      });
      Json? draft;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () async {
                  draft = await showDialog<Json>(
                    context: context,
                    builder: (_) => AllocationEditor(budget: budget),
                  );
                },
                child: const Text('Open editor'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open editor'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField).first, '2027-01');
      await tester.tap(find.byType(EntryChooser));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Food:Groceries'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Use last month’s allocation'));
      await tester.pumpAndSettle();
      expect(find.text('57.125'), findsOneWidget);
      await tester.tap(find.text('Use last month’s net spending'));
      await tester.pumpAndSettle();
      expect(find.text('16.125'), findsOneWidget);
      expect(draft, isNull);
      await tester.tap(find.text('Export edited ZIP'));
      await tester.pumpAndSettle();
      expect(draft, {
        'action': 'set',
        'month': '2027-01',
        'category': 'category',
        'milli': 16125,
      });
    },
  );

  testWidgets(
    'the amount keypad replaces the original value and preserves three decimals',
    (tester) async {
      int? result;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () async {
                  result = await showDialog<int>(
                    context: context,
                    builder: (context) => const AmountKeypad(initial: '9.00'),
                  );
                },
                child: const Text('Open keypad'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open keypad'));
      await tester.pumpAndSettle();
      for (final digit in ['1', '2', '.', '3', '4', '5', '6']) {
        await tester.tap(find.text(digit));
        await tester.pump();
      }
      expect(find.text('12.345'), findsOneWidget);
      await tester.tap(find.byIcon(Icons.backspace_outlined));
      await tester.pump();
      await tester.tap(find.text('Use amount'));
      await tester.pumpAndSettle();
      expect(result, 12340);
    },
  );

  testWidgets('the phone form takes an amount, direction, payee and flag', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 800);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final saved = <PendingEntry>[];
    PendingEntry? editing;
    var removals = 0;
    final budget = Budget({
      'accounts': [
        {'entityId': 'A', 'accountName': 'Checking', 'onBudget': true},
        {'entityId': 'B', 'accountName': 'Savings', 'onBudget': true},
      ],
      'payees': [
        {'entityId': 'P', 'name': 'Bakery'},
      ],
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
                  locations: PayeeLocationStore(File('unused')),
                  initial: editing,
                  remove: editing == null
                      ? null
                      : () async {
                          removals++;
                          return true;
                        },
                  submit: (entry) async {
                    saved.add(entry);
                    return true;
                  },
                ),
              ),
              child: const Text('Open form'),
            ),
          ),
        ),
      ),
    );
    Future<void> press(Finder button) async {
      await tester.tap(button);
      await tester.pumpAndSettle();
    }

    final save = find.widgetWithText(FilledButton, 'Save');
    await press(find.text('Open form'));
    // A new entry starts on the number pad, and needs an amount.
    expect(save, findsNothing);
    await press(find.text('OK'));
    await press(save);
    expect(find.text('Enter a positive amount.'), findsOneWidget);
    expect(saved, isEmpty);

    // Figures come in from the right.
    for (final digit in ['1', '2', '3', '4']) {
      await press(find.text(digit));
    }
    expect(find.text('12.34'), findsOneWidget);
    expect(find.text('Enter a positive amount.'), findsNothing);
    await press(find.byIcon(Icons.backspace));
    expect(find.text('1.23'), findsOneWidget);
    await press(find.text('INFLOW'));
    await press(find.text('OK'));

    await press(find.text('Choose payee'));
    expect(find.text('Transfer : Savings'), findsOneWidget);
    expect(find.text('Transfer : Checking'), findsNothing);
    await press(find.text('Bakery'));
    expect(find.text('Bakery'), findsOneWidget);
    final red = find.byTooltip('Red');
    await tester.ensureVisible(red);
    await press(red);
    await press(save);
    expect(saved.single.amount, 1230);
    expect(saved.single.payee, 'Bakery');
    expect(saved.single.flag, 'Red');
    expect(find.byType(EntryDialog), findsNothing);

    // A transfer is chosen in the same list, and is always an outflow.
    await press(find.text('Open form'));
    await press(find.text('5'));
    await press(find.text('INFLOW'));
    await press(find.text('OK'));
    await press(find.text('Choose payee'));
    await press(find.text('Transfer : Savings'));
    expect(find.text('Transfer : Savings'), findsOneWidget);
    await press(save);
    expect(saved.last.targetAccount, 'B');
    expect(saved.last.amount, -50);
    expect(removals, 0);

    // An entry that is still queued can be removed from its form.
    editing = saved.last;
    await press(find.text('Open form'));
    await press(find.byTooltip('Remove'));
    expect(removals, 1);
    expect(find.byType(EntryDialog), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('category search filters and allows clearing the selection', (
    tester,
  ) async {
    String? result = 'initial';
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: EntryChooser(
            label: 'Category',
            value: 'food',
            options: const {
              null: 'Uncategorized',
              'food': 'Groceries',
              'rent': 'Rent',
            },
            onChanged: (value) => result = value,
          ),
        ),
      ),
    );
    await tester.tap(find.text('Groceries'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'uncat');
    await tester.pumpAndSettle();
    expect(find.text('Rent'), findsNothing);
    await tester.tap(find.text('Uncategorized'));
    await tester.pumpAndSettle();
    expect(result, isNull);
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 800);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    await tester.tap(find.text('Groceries'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
    final search = tester.widget<TextField>(find.byType(TextField));
    expect(search.autofocus, isTrue);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(TextField), findsNothing);
    expect(find.text('Groceries'), findsOneWidget);
  });

  testWidgets('payee picker filters transfers and creates a typed payee', (
    tester,
  ) async {
    Json? selected;
    final budget = Budget({
      'payees': [
        {'entityId': 'P', 'name': 'Corner Shop'},
        {
          'entityId': 'T',
          'name': 'Transfer to Savings',
          'targetAccountId': 'B',
        },
      ],
    });
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                selected = await Navigator.of(context).push<Json>(
                  MaterialPageRoute(
                    builder: (context) => PayeePicker(
                      budget: budget,
                      locations: PayeeLocationStore(File('unused')),
                      accountId: 'A',
                      initialName: '',
                    ),
                  ),
                );
              },
              child: const Text('Open picker'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open picker'));
    await tester.pumpAndSettle();
    expect(find.text('Corner Shop'), findsOneWidget);
    expect(find.text('Transfer to Savings'), findsNothing);
    await tester.enterText(find.byType(TextField), '  Bakery  ');
    await tester.pump();
    expect(find.text('Corner Shop'), findsNothing);
    await tester.tap(find.text('Use “Bakery”'));
    await tester.pumpAndSettle();
    expect(selected?['name'], 'Bakery');
    await tester.tap(find.text('Open picker'));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(PayeePicker), findsNothing);
    expect(selected, isNull);
  });

  testWidgets(
    'drawer, rail, and sidebar preserve register state across widths',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(590, 600);
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final locale = ValueNotifier(const Locale('en'));
      addTearDown(locale.dispose);
      final directory = Directory.systemTemp.createTempSync(
        'jolly-budget-drawer-',
      );
      addTearDown(() => directory.deleteSync(recursive: true));
      final store = BudgetStore(File('${directory.path}/budget.json'));
      final now = DateTime.now();
      final budget = Budget({
        'accounts': [
          {
            'entityId': 'B',
            'accountName': 'Savings',
            'onBudget': true,
            'sortableIndex': 2,
          },
          {
            'entityId': 'A',
            'accountName': 'Checking',
            'onBudget': true,
            'sortableIndex': 1,
          },
        ],
        'masterCategories': [
          {
            'entityId': 'giving',
            'name': 'Giving',
            'subCategories': [
              {'entityId': 'charity', 'name': 'Charitable'},
            ],
          },
          {
            'entityId': 'MasterCategory/__PreYNABDebtMaster__',
            'name': 'Pre-YNAB Debt',
            'subCategories': [
              {'entityId': 'debt', 'name': 'Card debt'},
            ],
          },
        ],
        'payees': [
          {'entityId': 'P1', 'name': 'Bakery'},
          {'entityId': 'P2', 'name': 'Market'},
        ],
        'transactions': [
          {
            'entityId': 'T1',
            'accountId': 'A',
            'payeeId': 'P1',
            'categoryId': 'charity',
            'date': dateKey(now),
            'amount': -5,
            'accepted': false,
            'checkNumber': 8241,
          },
          {
            'entityId': 'T2',
            'accountId': 'A',
            'payeeId': 'P2',
            'date': dateKey(DateTime(now.year, now.month - 1)),
            'amount': -10,
            'accepted': true,
            'cleared': 'Reconciled',
          },
          for (var index = 1; index <= 32; index++)
            {
              'entityId': 'savings-$index',
              'accountId': 'B',
              'date': dateKey(DateTime(now.year, now.month, now.day - index)),
              'amount': 0,
              'accepted': true,
              'memo': 'Savings entry $index',
            },
        ],
      });
      const storage = MethodChannel('plugins.flutter.io/path_provider');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(storage, (_) async => directory.path);
      addTearDown(() => messenger.setMockMethodCallHandler(storage, null));

      await tester.runAsync(() async {
        await store.commit(
          budget,
          [
            for (final id in ['queued', 'sent'])
              PendingEntry(
                id: id,
                account: 'B',
                date: dateKey(now),
                amount: -1000,
                payee: id == 'queued' ? 'Queued donation' : 'Sent donation',
                memo: '',
                cleared: false,
                category: 'charity',
              ),
          ],
          {'sent'},
        );
        final catalog = SavedBudgets(directory);
        await catalog.add(
          'Second budget',
          imported: Budget({
            'accounts': [
              {'entityId': 'C', 'accountName': 'Second checking'},
            ],
          }),
        );
        await catalog.switchTo('legacy');
        await tester.pumpWidget(
          ValueListenableBuilder(
            valueListenable: locale,
            builder: (context, value, _) => MaterialApp(
              locale: value,
              supportedLocales: const [Locale('en'), Locale('ar')],
              localizationsDelegates: GlobalMaterialLocalizations.delegates,
              home: const BudgetHome(),
            ),
          ),
        );
        for (
          var attempt = 0;
          attempt < 100 && find.text('Available to Budget').evaluate().isEmpty;
          attempt++
        ) {
          await Future<void>.delayed(const Duration(milliseconds: 5));
          await tester.pump();
        }
      });
      expect(find.text('Available to Budget'), findsOneWidget);
      expect(
        find.widgetWithText(FilledButton, 'Add a new transaction'),
        findsOneWidget,
      );
      expect(
        tester
            .widget<ListTile>(find.widgetWithText(ListTile, 'Card debt'))
            .subtitle,
        isNull,
      );
      expect(
        tester.getTopLeft(find.text('Card debt')).dy,
        lessThan(tester.getTopLeft(find.text('Charitable')).dy),
      );
      await tester.tap(find.text('Card debt'));
      await tester.pumpAndSettle();
      expect(find.text('Budgeted'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      final homeContext = tester.element(find.byType(BudgetHome));
      final formats = MaterialLocalizations.of(homeContext);
      final today = DateTime.now();
      final currentMonth = formats.formatMonthYear(today);
      final januaryLastYear = formats.formatMonthYear(DateTime(today.year - 1));
      await tester.tap(find.text(currentMonth));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Previous year'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(januaryLastYear));
      await tester.pumpAndSettle();
      expect(find.text(januaryLastYear), findsOneWidget);
      await tester.tap(find.text(januaryLastYear));
      await tester.pumpAndSettle();
      await tester.tap(find.text('This Month'));
      await tester.pumpAndSettle();
      expect(find.text(currentMonth), findsOneWidget);
      await tester.tap(find.byTooltip('Open navigation menu'));
      await tester.pumpAndSettle();
      final budgetTile = tester.widget<ListTile>(
        find.widgetWithText(ListTile, 'Budget'),
      );
      expect(budgetTile.selected, isTrue);
      expect(budgetTile.selectedTileColor, const Color(0xff004f66));
      expect(find.text('ON-BUDGET ACCOUNTS'), findsOneWidget);
      expect(find.text('All Accounts'), findsOneWidget);
      final checking = find.widgetWithText(ListTile, 'Checking');
      expect(
        find.descendant(
          of: checking,
          matching: find.byTooltip('Needs approval · 1'),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: find.widgetWithText(ListTile, 'Savings'),
          matching: find.byType(Badge),
        ),
        findsNothing,
      );
      expect(tester.widget<ListTile>(checking).minTileHeight, 44);
      expect(
        find.descendant(
          of: checking,
          matching: find.byWidgetPredicate(
            (widget) =>
                widget is DecoratedBox &&
                widget.decoration is ShapeDecoration &&
                (widget.decoration as ShapeDecoration).shape is StadiumBorder &&
                (widget.decoration as ShapeDecoration).color ==
                    BudgetAppearance.negativeBadge,
          ),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(of: checking, matching: find.text('-15.00')),
        findsOneWidget,
      );
      expect(
        tester.getTopLeft(find.text('Checking')).dy,
        lessThan(tester.getTopLeft(find.text('Savings')).dy),
      );
      await tester.tap(find.text('Checking'));
      await tester.pumpAndSettle();
      expect(find.widgetWithText(AppBar, 'Checking'), findsOneWidget);
      // The phone keeps its search and filters behind a button.
      expect(find.text('Search transactions'), findsNothing);
      await tester.tap(find.byTooltip('Search transactions'));
      await tester.pumpAndSettle();
      expect(find.text('Search transactions'), findsOneWidget);
      expect(
        find.descendant(
          of: find.widgetWithText(ListTile, 'Bakery'),
          matching: find.byIcon(Icons.radio_button_unchecked),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: find.widgetWithText(ListTile, 'Market'),
          matching: find.byIcon(Icons.lock_outline),
        ),
        findsOneWidget,
      );
      expect(find.text('Bakery'), findsOneWidget);
      expect(find.text('Market'), findsOneWidget);
      expect(
        tester.getTopLeft(find.text('Bakery')).dy,
        lessThan(tester.getTopLeft(find.text('Market')).dy),
      );
      await tester.tap(find.text('Newest first'));
      await tester.pumpAndSettle();
      expect(find.text('Oldest first'), findsOneWidget);
      expect(
        tester.getTopLeft(find.text('Market')).dy,
        lessThan(tester.getTopLeft(find.text('Bakery')).dy),
      );
      await tester.enterText(find.byType(TextField), '8241');
      await tester.pumpAndSettle();
      expect(find.text('Bakery'), findsOneWidget);
      expect(find.text('Market'), findsNothing);
      await tester.enterText(find.byType(TextField), '');
      await tester.pumpAndSettle();
      await tester.tap(find.text('All Dates'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Last Month'));
      await tester.pumpAndSettle();
      expect(find.text('Bakery'), findsNothing);
      expect(find.text('Market'), findsOneWidget);
      await tester.tap(find.text('Last Month'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('All Dates'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Hide reconciled'));
      await tester.pumpAndSettle();
      expect(find.text('Bakery'), findsOneWidget);
      expect(find.text('Market'), findsNothing);
      await tester.enterText(find.byType(TextField), 'Market');
      await tester.pumpAndSettle();
      expect(find.text('No matching transactions'), findsOneWidget);
      await tester.tap(find.text('Clear search and filters'));
      await tester.pumpAndSettle();
      expect(find.text('Market'), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'Market');
      await tester.pumpAndSettle();
      expect(find.text('Bakery'), findsNothing);
      expect(find.text('Needs approval · 1'), findsOneWidget);
      await tester.tap(find.widgetWithText(TextButton, 'Show'));
      await tester.pumpAndSettle();
      expect(find.text('Show all'), findsOneWidget);
      expect(find.text('Bakery'), findsOneWidget);
      expect(find.text('Market'), findsNothing);
      await tester.enterText(find.byType(TextField), 'Missing payee');
      await tester.pumpAndSettle();
      expect(find.text('No matching transactions'), findsOneWidget);
      await tester.tap(find.text('Clear search and filters'));
      await tester.pumpAndSettle();
      expect(find.text('Missing payee'), findsNothing);
      expect(find.text('Bakery'), findsOneWidget);
      expect(find.text('Market'), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'Bakery');
      await tester.pumpAndSettle();
      tester.view.physicalSize = const Size(800, 700);
      await tester.pumpAndSettle();
      expect(find.byType(NavigationRail), findsOneWidget);
      expect(find.widgetWithText(AppBar, 'Checking'), findsOneWidget);
      expect(find.text('Market'), findsNothing);

      final registerHeading = find.byType(RegisterColumns).first;
      expect(
        find.descendant(of: registerHeading, matching: find.text('Amount')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: registerHeading, matching: find.text('Category')),
        findsNothing,
      );
      expect(find.textContaining('Charitable'), findsOneWidget);
      tester.view.physicalSize = const Size(1280, 800);
      await tester.pumpAndSettle();
      expect(find.byType(NavigationRail), findsNothing);
      expect(tester.widget<ListTile>(checking).selected, isTrue);
      expect(find.text('Market'), findsNothing);
      expect(
        find.descendant(of: registerHeading, matching: find.text('Category')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: registerHeading, matching: find.text('Account')),
        findsNothing,
      );
      await tester.tap(
        find.descendant(
          of: find.byType(RegisterColumns),
          matching: find.text('Bakery'),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Check number: 8241'), findsOneWidget);
      expect(find.byType(AlertDialog), findsNothing);
      tester.view.physicalSize = const Size(800, 700);
      await tester.pumpAndSettle();
      expect(find.text('Check number: 8241'), findsNothing);
      tester.view.physicalSize = const Size(1280, 800);
      await tester.pumpAndSettle();
      expect(find.text('Check number: 8241'), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'Market');
      await tester.pumpAndSettle();
      expect(find.text('Check number: 8241'), findsNothing);
      await tester.enterText(find.byType(TextField), 'Bakery');
      await tester.pumpAndSettle();
      expect(find.text('Check number: 8241'), findsNothing);
      Future<void> switchBudget(String name, Finder opened) async {
        final saved = find.widgetWithText(ListTile, 'Saved budgets');
        await tester.ensureVisible(saved);
        await tester.tap(saved);
        await tester.pumpAndSettle();
        expect(find.widgetWithText(AppBar, 'Saved budgets'), findsOneWidget);
        await tester.runAsync(() async {
          await tester.tap(find.text(name));
          for (var i = 0; i < 100 && opened.evaluate().isEmpty; i++) {
            await Future<void>.delayed(const Duration(milliseconds: 10));
            await tester.pump(const Duration(milliseconds: 20));
          }
        });
        await tester.pumpAndSettle();
        expect(opened, findsOneWidget);
      }

      await switchBudget('Second budget', find.text('Second checking'));
      await switchBudget('My budget', find.widgetWithText(AppBar, 'Checking'));
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller?.text,
        'Bakery',
      );
      expect(find.text('Market'), findsNothing);
      await tester.tap(find.text('ON-BUDGET ACCOUNTS'));
      await tester.pumpAndSettle();
      expect(checking, findsNothing);
      await tester.tap(find.byIcon(Icons.menu_open));
      await tester.pumpAndSettle();
      expect(find.byType(NavigationRail), findsOneWidget);
      await tester.tap(
        find.descendant(
          of: find.byType(AppBar),
          matching: find.byIcon(Icons.menu),
        ),
      );
      await tester.pumpAndSettle();
      expect(checking, findsNothing);
      await tester.tap(find.text('ON-BUDGET ACCOUNTS'));
      await tester.pumpAndSettle();
      expect(tester.widget<ListTile>(checking).selected, isTrue);
      await tester.tap(find.widgetWithText(ListTile, 'Budget'));
      await tester.pumpAndSettle();
      expect(find.text('Budgeted'), findsOneWidget);
      expect(find.text('Activity'), findsOneWidget);
      expect(find.text('Available'), findsOneWidget);
      expect(
        tester.getTopLeft(find.text('Card debt')).dy,
        lessThan(tester.getTopLeft(find.text('Charitable')).dy),
      );
      await tester.tap(find.text('Giving'));
      await tester.pumpAndSettle();
      expect(find.text('Charitable'), findsNothing);
      await tester.tap(find.text('Giving'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Charitable'));
      await tester.pumpAndSettle();
      final detail = find.widgetWithText(AppBar, 'Charitable');
      expect(detail, findsOneWidget);
      expect(find.text('Bakery'), findsOneWidget);
      await tester.tap(find.widgetWithText(ListTile, 'Bakery'));
      await tester.pumpAndSettle();
      expect(find.widgetWithText(AlertDialog, 'Bakery'), findsOneWidget);
      expect(find.text('Check number: 8241'), findsOneWidget);
      await tester.tap(find.widgetWithText(TextButton, 'Close'));
      await tester.pumpAndSettle();
      expect(detail, findsOneWidget);
      await tester.tap(find.widgetWithText(ListTile, 'Queued donation'));
      await tester.pumpAndSettle();
      expect(
        find.widgetWithText(AlertDialog, 'Queued donation'),
        findsOneWidget,
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Edit'));
      await tester.pumpAndSettle();
      expect(
        tester.widget<EntryDialog>(find.byType(EntryDialog)).initial?.id,
        'queued',
      );
      await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(ListTile, 'Sent donation'));
      await tester.pumpAndSettle();
      expect(find.widgetWithText(AlertDialog, 'Sent donation'), findsOneWidget);
      expect(find.widgetWithText(FilledButton, 'Edit'), findsNothing);
      await tester.tap(find.widgetWithText(TextButton, 'Close'));
      await tester.pumpAndSettle();
      expect(detail, findsOneWidget);
      await tester.tap(find.byTooltip('Add transaction in this category'));
      await tester.pumpAndSettle();
      expect(
        tester.widget<EntryDialog>(find.byType(EntryDialog)).category,
        'charity',
      );
      final payee = find.widgetWithText(ListTile, 'Payee');
      await tester.ensureVisible(payee);
      await tester.tap(payee);
      await tester.pumpAndSettle();
      expect(
        find.ancestor(
          of: find.byType(PayeePicker),
          matching: find.byType(Dialog),
        ),
        findsOneWidget,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(PayeePicker), findsNothing);
      final memo = find.widgetWithText(TextFormField, 'Memo');
      await tester.ensureVisible(memo);
      await tester.enterText(memo, 'Tablet draft');
      tester.view.physicalSize = const Size(390, 700);
      tester.view.viewInsets = const FakeViewPadding(bottom: 250);
      await tester.pumpAndSettle();
      final save = find.widgetWithText(FilledButton, 'Save');
      expect(tester.getBottomRight(save).dy, lessThanOrEqualTo(450));
      await tester.tap(find.byTooltip('Cancel'));
      await tester.pumpAndSettle();
      expect(find.text('Discard transaction changes?'), findsOneWidget);
      await tester.tap(find.widgetWithText(TextButton, 'Keep editing'));
      await tester.pumpAndSettle();
      expect(find.text('Tablet draft'), findsOneWidget);
      tester.view.resetViewInsets();
      tester.view.physicalSize = const Size(1280, 800);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Discard'));
      await tester.pumpAndSettle();
      expect(detail, findsOneWidget);
      expect(find.text('Available to Budget'), findsOneWidget);
      await tester.tap(find.byTooltip('Next month'));
      await tester.pumpAndSettle();
      expect(detail, findsOneWidget);
      expect(find.text('No transactions this month'), findsOneWidget);
      expect(
        find.text(
          formats.formatMonthYear(DateTime(today.year, today.month + 1)),
        ),
        findsNWidgets(2),
      );

      tester.view.physicalSize = const Size(800, 700);
      await tester.pumpAndSettle();
      expect(detail, findsNothing);
      await tester.tap(find.text('Charitable'));
      await tester.pumpAndSettle();
      expect(detail, findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(detail, findsNothing);

      tester.view.physicalSize = const Size(1280, 800);
      await tester.pumpAndSettle();
      expect(detail, findsOneWidget);
      await tester.tap(find.byType(CloseButton));
      await tester.pumpAndSettle();
      expect(detail, findsNothing);
      expect(find.byType(NavigationRail), findsNothing);
      expect(find.byType(Drawer), findsOneWidget);
      await tester.scrollUntilVisible(
        find.widgetWithText(ListTile, 'Wi-Fi Sync'),
        120,
        scrollable: find.descendant(
          of: find.byType(Drawer),
          matching: find.byType(Scrollable),
        ),
      );
      await tester.tap(find.widgetWithText(ListTile, 'Wi-Fi Sync'));
      await tester.pumpAndSettle();
      expect(find.text('Start pairing'), findsOneWidget);
      final syncList = find.byKey(const PageStorageKey('wifi-sync-scroll'));
      expect(tester.getSize(syncList).width, 640);
      await tester.tap(find.text('Start pairing'));
      await tester.pumpAndSettle();
      expect(find.text('Send queued transactions?'), findsOneWidget);

      tester.view.physicalSize = const Size(590, 600);
      await tester.pumpAndSettle();
      expect(find.text('Send queued transactions?'), findsOneWidget);
      await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
      await tester.pumpAndSettle();
      expect(find.byType(NavigationRail), findsNothing);
      expect(tester.getSize(syncList).width, 590);
      expect(find.text('Start pairing'), findsOneWidget);
      await tester.tap(find.byTooltip('Open navigation menu'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(ListTile, 'Wi-Fi Sync'));
      await tester.pumpAndSettle();
      expect(find.text('Start pairing'), findsOneWidget);
      tester.view.physicalSize = const Size(1280, 800);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(ListTile, 'Savings'));
      await tester.pumpAndSettle();
      final registerList = find.byWidgetPredicate(
        (widget) =>
            widget is ListView &&
            widget.key is PageStorageKey &&
            ((widget.key! as PageStorageKey).value as Object)
                .toString()
                .contains('register-scroll'),
      );
      final registerScroll = find.descendant(
        of: registerList,
        matching: find.byType(Scrollable),
      );
      final queued = find.text('Queued donation');
      await tester.scrollUntilVisible(queued, 180, scrollable: registerScroll);
      final position = tester.state<ScrollableState>(registerScroll).position;
      final offset = position.pixels;
      expect(offset, greaterThan(0));
      final syncedRow = find
          .descendant(
            of: find.byType(RegisterColumns),
            matching: find.text('Transaction'),
          )
          .hitTestable()
          .first;
      await tester.tap(syncedRow);
      await tester.pumpAndSettle();
      expect(find.byType(CloseButton), findsOneWidget);
      expect(position.pixels, offset);
      await tester.tap(find.byType(CloseButton));
      await tester.pumpAndSettle();
      expect(position.pixels, offset);
      await tester.tap(queued);
      await tester.pumpAndSettle();
      final savedMemo = find.widgetWithText(TextFormField, 'Memo');
      await tester.ensureVisible(savedMemo);
      await tester.enterText(savedMemo, 'Saved without moving the register');
      await tester.runAsync(() async {
        await tester.tap(find.widgetWithText(FilledButton, 'Save'));
        for (var i = 0; i < 100; i++) {
          await Future<void>.delayed(const Duration(milliseconds: 10));
          await tester.pump(const Duration(milliseconds: 20));
          final reloaded = BudgetStore(File('${directory.path}/budget.json'));
          await reloaded.load();
          if (reloaded.pending.any(
            (row) => row.memo == 'Saved without moving the register',
          )) {
            return;
          }
        }
        fail('The edited queued transaction was not saved.');
      });
      await tester.pumpAndSettle();
      expect(
        tester.state<ScrollableState>(registerScroll).position.pixels,
        offset,
      );
      locale.value = const Locale('ar');
      await tester.pumpAndSettle();
      final nav = find.byKey(const PageStorageKey('budget-navigation-scroll'));
      final workspace = find.byKey(const ValueKey('budget-workspace'));
      expect(
        tester.getTopLeft(nav).dx,
        greaterThan(tester.getTopLeft(workspace).dx),
      );
      await tester.tap(find.widgetWithText(ListTile, 'Budget'));
      await tester.pumpAndSettle();
      final next = find.byWidgetPredicate(
        (widget) => widget is IconButton && widget.tooltip == 'Next month',
      );
      expect(
        (tester.widget<IconButton>(next).icon as Icon).icon,
        Icons.chevron_left,
      );
      await tester.tap(find.text('Charitable'));
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(detail).dx,
        lessThan(tester.getTopLeft(find.text('Available')).dx),
      );
    },
  );
}
