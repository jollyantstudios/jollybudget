import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/allocation_editor.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/entry_chooser.dart';

void main() {
  testWidgets(
    'allocation keeps the entered amount when cloud submission fails',
    (tester) async {
      final budget = Budget({
        'masterCategories': [
          {
            'name': 'Living',
            'subCategories': [
              {'entityId': 'food', 'name': 'Food'},
            ],
          },
        ],
      });
      var attempts = 0;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () => showDialog<Json>(
                  context: context,
                  builder: (_) => AllocationEditor(
                    budget: budget,
                    cloud: true,
                    initialCategory: 'food',
                    submit: (edit) async {
                      expect(edit['milli'], 12000);
                      return ++attempts == 1
                          ? 'Sync failed. Your last saved budget is still available.'
                          : null;
                    },
                  ),
                ),
                child: const Text('Open allocation'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open allocation'));
      await tester.pumpAndSettle();
      final amount = find.widgetWithText(TextFormField, 'New total budgeted');
      await tester.ensureVisible(amount);
      await tester.enterText(amount, '12');
      await tester.tap(find.widgetWithText(FilledButton, 'Save Changes'));
      await tester.pumpAndSettle();
      expect(
        find.text('Sync failed. Your last saved budget is still available.'),
        findsOneWidget,
      );
      expect(tester.widget<TextFormField>(amount).controller?.text, '12');
      await tester.tap(find.widgetWithText(FilledButton, 'Save Changes'));
      await tester.pumpAndSettle();
      expect(find.byType(AllocationEditor), findsNothing);
      expect(attempts, 2);
    },
  );

  testWidgets('opens Cover Overspending with the destination selected', (
    tester,
  ) async {
    final budget = Budget({
      'masterCategories': [
        {
          'name': 'Living',
          'subCategories': [
            {'entityId': 'food', 'name': 'Food'},
            {'entityId': 'fuel', 'name': 'Fuel'},
          ],
        },
      ],
      'monthlyBudgets': [
        {
          'month': '2026-11-01',
          'monthlySubCategoryBudgets': [
            {'categoryId': 'food', 'budgeted': -12},
            {'categoryId': 'fuel', 'budgeted': 30},
          ],
        },
      ],
    });
    Json? result;
    var move = false;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                result = await showDialog<Json>(
                  context: context,
                  builder: (_) => AllocationEditor(
                    budget: budget,
                    cloud: true,
                    initialCategory: 'food',
                    initialMonth: DateTime(2026, 11),
                    coverOverspending: !move,
                    moveMoney: move,
                  ),
                );
              },
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();

    final from = find.widgetWithText(EntryChooser, 'From category');
    final to = find.widgetWithText(EntryChooser, 'To category');
    expect(tester.widget<EntryChooser>(from).value, isNull);
    expect(tester.widget<EntryChooser>(from).options, isNot(contains('food')));
    expect(tester.widget<EntryChooser>(to).value, 'food');
    expect(find.textContaining('12.00'), findsOneWidget);
    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNull,
    );

    tester.widget<EntryChooser>(from).onChanged('fuel');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save Changes'));
    await tester.pumpAndSettle();
    expect(result, {
      'action': 'move',
      'category': 'fuel',
      'target': 'food',
      'month': '2026-11',
      'milli': 12000,
    });

    move = true;
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(tester.widget<EntryChooser>(from).value, 'food');
    expect(tester.widget<EntryChooser>(to).value, isNull);
    expect(find.text('Move money'), findsOneWidget);
  });
}
