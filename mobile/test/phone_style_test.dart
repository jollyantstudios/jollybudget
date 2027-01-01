import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/money_format.dart';
import 'package:jolly_budget_mobile/phone_style.dart';

void main() {
  testWidgets('headings are in capitals by the rules of each language', (
    tester,
  ) async {
    for (final (language, text, expected) in [
      ('en', 'Monthly bills', 'MONTHLY BILLS'),
      ('tr', 'Aylık gider', 'AYLIK GİDER'),
      ('el', 'Λογαριασμοί', 'ΛΟΓΑΡΙΑΣΜΟΙ'),
      ('ru', 'Счета', 'СЧЕТА'),
      ('zh', '帳戶', '帳戶'),
    ]) {
      late String shown;
      await tester.pumpWidget(
        Localizations(
          key: ValueKey(language),
          locale: Locale(language),
          delegates: const [DefaultWidgetsLocalizations.delegate],
          child: Builder(
            builder: (context) {
              shown = capitals(context, text);
              return const SizedBox();
            },
          ),
        ),
      );
      await tester.pump();
      expect(shown, expected, reason: language);
    }
  });

  test('the number pad counts in the smallest coin of the currency', () {
    Budget budget(String currency, String locale) => Budget({
      'budgetMetaData': {
        'currencyISOSymbol': currency,
        'currencyLocale': locale,
      },
    });
    expect(smallestAmount(Budget({})), 10);
    expect(smallestAmount(budget('GBP', 'en_GB')), 10);
    expect(smallestAmount(budget('JPY', 'ja_JP')), 1000);
    expect(formatMoney(budget('GBP', 'en_GB'), -12340), '-£12.34');
  });
}
