import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/budget_setup.dart';
import 'package:jolly_budget_mobile/localizations.dart';

void main() {
  test(
    'all mobile locales cover the baseline catalog keys and arguments',
    () async {
      final asset = await rootBundle.loadString('assets/localizations.json');
      final catalogs =
          (jsonDecode(asset) as Map<String, dynamic>)['catalogs']
              as Map<String, dynamic>;
      // French is the desktop baseline and also carries every mobile label;
      // a locale may hold extra desktop strings not yet translated elsewhere.
      final reference = (catalogs['fr'] as Map<String, dynamic>)
          .cast<String, String>();
      final argument = RegExp(r'\{\d+\}');
      List<String> arguments(String text) =>
          argument
              .allMatches(text)
              .map((match) => match.group(0)!)
              .toSet()
              .toList()
            ..sort();

      for (final locale in BudgetLocalizations.supportedLocales) {
        final code = BudgetLocalizations.languageKey(locale);
        if (code == 'en') continue;
        final catalog = (catalogs[code] as Map<String, dynamic>)
            .cast<String, String>();
        expect(catalog.keys, containsAll(reference.keys), reason: code);
        for (final entry in reference.entries) {
          final translation = catalog[entry.key]!;
          expect(
            translation.trim(),
            isNotEmpty,
            reason: '$code / ${entry.key}',
          );
          expect(
            arguments(translation),
            arguments(entry.value),
            reason: '$code / ${entry.key}',
          );
        }
      }
    },
  );

  test(
    'device locale resolution keeps the region of the first supported language',
    () {
      const supported = BudgetLocalizations.supportedLocales;
      expect(
        BudgetLocalizations.resolveDeviceLocale([
          const Locale('xx'),
          const Locale('es', 'MX'),
        ], supported),
        const Locale('es', 'MX'),
      );
      expect(
        BudgetLocalizations.resolveDeviceLocale([
          const Locale('en', 'GB'),
        ], supported),
        const Locale('en', 'GB'),
      );
      expect(
        BudgetLocalizations.resolveDeviceLocale([
          const Locale('no', 'NO'),
        ], supported),
        const Locale('nb', 'NO'),
      );
      expect(
        BudgetLocalizations.resolveDeviceLocale([
          const Locale('tl', 'PH'),
        ], supported),
        const Locale('fil', 'PH'),
      );
      expect(
        BudgetLocalizations.resolveDeviceLocale([
          const Locale('xx'),
        ], supported),
        const Locale('en'),
      );
    },
  );

  test('Portuguese follows the region of the device', () {
    expect(BudgetLocalizations.languageKey(const Locale('pt')), 'pt');
    expect(BudgetLocalizations.languageKey(const Locale('pt', 'BR')), 'pt');
    expect(BudgetLocalizations.languageKey(const Locale('pt', 'PT')), 'pt-PT');
    expect(BudgetLocalizations.languageKey(const Locale('pt', 'AO')), 'pt-PT');
  });

  test(
    'Chinese script selection keeps saved and regional variants distinct',
    () {
      const traditional = Locale.fromSubtags(
        languageCode: 'zh',
        scriptCode: 'Hant',
      );
      const simplified = Locale.fromSubtags(
        languageCode: 'zh',
        scriptCode: 'Hans',
        countryCode: 'TW',
      );
      expect(BudgetLocalizations.languageKey(const Locale('zh')), 'zh');
      expect(BudgetLocalizations.languageKey(traditional), 'zh-Hant');
      expect(
        BudgetLocalizations.languageKey(const Locale('zh', 'TW')),
        'zh-Hant',
      );
      expect(BudgetLocalizations.languageKey(simplified), 'zh');
    },
  );

  test('currency isolation preserves the signed value', () {
    expect(isolateDisplayValue('-£1,085.00'), '\u2066-£1,085.00\u2069');
    expect(
      isolateDisplayValue('١٠٫٠٠ ر.س.', rtl: true),
      '\u2067١٠٫٠٠ ر.س.\u2069',
    );
  });

  testWidgets(
    'Russian register localizes generated names and preserves names in the budget',
    (tester) async {
      final budget = Budget({
        'accounts': [
          {'entityId': 'A', 'accountName': 'Current Account'},
        ],
        'payees': [
          {
            'entityId': 'transfer',
            'name': 'Transfer : Current Account',
            'targetAccountId': 'A',
          },
          {'entityId': 'shop', 'name': 'Tesco'},
        ],
      });
      await tester.runAsync(() async {
        await BudgetLocalizations.delegate.load(const Locale('ru'));
      });
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('ru'),
          supportedLocales: BudgetLocalizations.supportedLocales,
          localizationsDelegates: const [
            BudgetLocalizations.delegate,
            ...GlobalMaterialLocalizations.delegates,
          ],
          home: Builder(
            builder: (context) {
              expect(
                localizedTransactionTitle(context, budget, {}),
                'Операция',
              );
              expect(
                localizedTransactionTitle(context, budget, {'payeeId': 'shop'}),
                'Tesco',
              );
              expect(
                localizedTransactionTitle(context, budget, {
                  'payeeId': 'transfer',
                }),
                'Перевод: Current Account',
              );
              final strings = BudgetLocalizations.maybeOf(context)!;
              expect(
                strings.category(
                  'MasterCategory/__PreYNABDebtMaster__',
                  'Pre-YNAB Debt',
                ),
                'Долги до начала ведения бюджета',
              );
              expect(
                strings.category('custom', 'Pre-YNAB Debt'),
                'Pre-YNAB Debt',
              );
              return const SizedBox();
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
    },
  );

  testWidgets('settings copy is translated for every non-English locale', (
    tester,
  ) async {
    await tester.runAsync(() async {
      for (final locale in BudgetLocalizations.supportedLocales) {
        if (locale.languageCode == 'en') continue;
        final strings = await BudgetLocalizations.delegate.load(locale);
        for (final label in [
          'Use your device screen lock or biometrics to reopen Jolly Budget.',
          'Cloud sync for this budget',
          'Linked budget',
          'Pull changes',
          'Push changes',
          'Push saves a recovery copy of your budget and queued transactions.',
          'Import a budget from this provider to pull its changes.',
        ]) {
          expect(strings.text(label), isNot(label), reason: '$locale: $label');
        }
      }
    });
  });

  testWidgets('desktop locales load and switch between LTR and RTL', (
    tester,
  ) async {
    await tester.runAsync(() async {
      for (final locale in BudgetLocalizations.supportedLocales) {
        final strings = await BudgetLocalizations.delegate.load(locale);
        expect(strings.languageName(locale), isNotEmpty);
        if (BudgetLocalizations.languageKey(locale) == 'zh-Hant') {
          expect(strings.text('Language'), '語言');
          expect(strings.text('Net Worth'), '淨資產');
          expect(strings.languageName(locale), contains('繁體中文'));
        }
        if (locale.languageCode == 'es') {
          expect(strings.text('New transaction'), 'Nueva transacción');
          expect(strings.text('Amount'), 'Importe');
          expect(strings.text('No transfer'), 'Sin transferencia');
        }
        if (locale.languageCode == 'ko') {
          expect(strings.text('End pairing'), '페어링 종료');
          expect(strings.text('Waiting for desktop…'), '데스크톱 앱 응답 대기 중…');
        }
        expect(strings.category('custom', 'Groceries'), 'Groceries');
        expect(strings.category('A16', 'My groceries'), 'My groceries');
        if (locale.languageCode != 'en') {
          expect(strings.text('Language'), isNot('Language'));
          for (final key in [
            'Set up your budget',
            'Browse for a budget snapshot',
            'First account name',
            for (final action in budgetSetupActions) action.label,
          ]) {
            expect(
              strings.text(key),
              isNot(key),
              reason: '${locale.languageCode}: $key',
            );
          }
          expect(strings.category('A16', 'Groceries'), isNot('Groceries'));
        }
      }
    });

    for (final code in [
      'es',
      'ar',
      'ur',
      'he',
      'fa',
      'nl',
      'it',
      'uk',
      'pl',
      'bg',
      'sr',
      'sv',
      'nb',
      'hi',
      'bn',
      'pa',
      'da',
      'hr',
      'fi',
      'cs',
      'hu',
      'el',
      'th',
      'en',
    ]) {
      final locale = Locale(code);
      await tester.pumpWidget(
        MaterialApp(
          locale: locale,
          supportedLocales: BudgetLocalizations.supportedLocales,
          localizationsDelegates: const [
            BudgetLocalizations.delegate,
            ...GlobalMaterialLocalizations.delegates,
          ],
          home: const Scaffold(body: LocalizedText('Language')),
        ),
      );
      await tester.pumpAndSettle();
      final expectedLabel = switch (code) {
        'es' => 'Idioma',
        'ar' => 'اللغة',
        'ur' => 'زبان',
        'he' => 'שפה',
        'hi' => 'भाषा',
        'bn' => 'ভাষা',
        'pa' => 'ਭਾਸ਼ਾ',
        'da' => 'Sprog',
        'hr' => 'Jezik',
        'fi' => 'Kieli',
        'cs' => 'Jazyk',
        'hu' => 'Nyelv',
        'el' => 'Γλώσσα',
        'th' => 'ภาษา',
        'fa' => 'زبان',
        'nl' => 'Taal',
        'it' => 'Lingua',
        'uk' => 'Мова',
        'pl' => 'Język',
        'bg' => 'Език',
        'sr' => 'Језик',
        'sv' || 'nb' => 'Språk',
        _ => 'Language',
      };
      final finder = find.text(expectedLabel);
      expect(finder, findsOneWidget);
      expect(
        isRtlLanguage(tester.element(finder)),
        {'ar', 'ur', 'he', 'fa'}.contains(code),
      );
      expect(
        Directionality.of(tester.element(finder)),
        {'ar', 'ur', 'he', 'fa'}.contains(code)
            ? ui.TextDirection.rtl
            : ui.TextDirection.ltr,
      );
    }
  });
}
