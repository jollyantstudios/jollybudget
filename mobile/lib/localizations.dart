import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'budget.dart';

const budgetBrandName = 'Jolly Budget';

/// Looks up labels from the generated desktop catalogs and mobile overrides.
///
/// App phrases use English source text as keys. Built-in categories use IDs
/// and their original names so localization can respect user renames.
class BudgetLocalizations {
  BudgetLocalizations(this.locale, Map<String, dynamic> data)
    : _catalog = {
        for (final entry
            in (data['catalogs'][languageKey(locale)] as Map? ?? {}).entries)
          (entry.key as String).toLowerCase(): entry.value as String,
      },
      _standardCategories = Map<String, String>.from(
        data['standardCategories'],
      ),
      _languageNames = Map<String, dynamic>.from(data['languageNames']);

  final Locale locale;
  final Map<String, String> _catalog;
  final Map<String, String> _standardCategories;
  final Map<String, dynamic> _languageNames;

  static const supportedLocales = <Locale>[
    Locale('en'),
    Locale('es'),
    Locale('fr'),
    Locale('de'),
    Locale('pt'),
    Locale('pt', 'PT'),
    Locale('it'),
    Locale('ca'),
    Locale('gl'),
    Locale('ro'),
    Locale('nl'),
    Locale('af'),
    Locale('da'),
    Locale('nb'),
    Locale('sv'),
    Locale('fi'),
    Locale('et'),
    Locale('lv'),
    Locale('lt'),
    Locale('pl'),
    Locale('cs'),
    Locale('sk'),
    Locale('sl'),
    Locale('hr'),
    Locale('sr'),
    Locale('hu'),
    Locale('bg'),
    Locale('ru'),
    Locale('uk'),
    Locale('el'),
    Locale('tr'),
    Locale('id'),
    Locale('ms'),
    Locale('fil'),
    Locale('vi'),
    Locale('th'),
    Locale('hi'),
    Locale('bn'),
    Locale('pa'),
    Locale('ar'),
    Locale('fa'),
    Locale('ur'),
    Locale('he'),
    Locale('ja'),
    Locale('ko'),
    Locale('zh'),
    Locale.fromSubtags(languageCode: 'zh', scriptCode: 'Hant'),
  ];

  static String languageKey(Locale locale) {
    if (locale.languageCode == 'zh' &&
        (locale.scriptCode == 'Hant' ||
            (locale.scriptCode == null &&
                const {'TW', 'HK', 'MO'}.contains(locale.countryCode)))) {
      return 'zh-Hant';
    }
    // Portuguese outside Brazil follows the European spelling.
    if (locale.languageCode == 'pt' &&
        const {
          'PT', 'AO', 'MZ', 'CV', 'GW', 'ST', 'TL', //
        }.contains(locale.countryCode)) {
      return 'pt-PT';
    }
    if (locale.languageCode == 'tl') return 'fil';
    return locale.languageCode;
  }

  static Locale resolveDeviceLocale(
    List<Locale>? preferred,
    Iterable<Locale> supported,
  ) {
    final languages = supported.map((locale) => locale.languageCode).toSet();
    return preferred
            ?.map(
              (locale) => switch (locale.languageCode) {
                'no' => Locale('nb', locale.countryCode),
                'tl' => Locale('fil', locale.countryCode),
                _ => locale,
              },
            )
            .where(
              (locale) =>
                  languages.contains(locale.languageCode) &&
                  (locale.languageCode != 'pa' ||
                      (locale.scriptCode != 'Arab' &&
                          (locale.scriptCode != null ||
                              locale.countryCode != 'PK'))),
            )
            .firstOrNull ??
        supported.first;
  }

  static const delegate = _BudgetLocalizationsDelegate();

  static BudgetLocalizations? maybeOf(BuildContext context) =>
      Localizations.of<BudgetLocalizations>(context, BudgetLocalizations);

  String text(String key) =>
      _catalog[key.toLowerCase()] ??
      _catalog[_aliases[key.toLowerCase()]?.toLowerCase()] ??
      key;

  String languageName(Locale option) {
    final names = _languageNames[languageKey(option)] as Map;
    return '\u2068${names[languageKey(option)]}\u2069 '
        '(\u2068${names[languageKey(locale)]}\u2069)';
  }

  String category(String? id, String original) =>
      _standardCategories[id] == original
      ? _catalog['category.${id?.toLowerCase()}'] ?? original
      : original;

  String categoryLabel(Budget budget, String? id, {bool group = false}) {
    // Income has categories of its own, outside the budget's list.
    if (id == immediateIncome) return text('Income for this month');
    if (id == deferredIncome) return text('Income for next month');
    final name = budget.categoryNames[id];
    if (name == null) return text('Uncategorized');
    final child = category(id, name);
    final parent = budget.categoryGroups[id];
    return group && parent != null
        ? '${category(budget.categoryGroupIds[id], parent)}: $child'
        : child;
  }

  static const _aliases = {
    'activity': 'Spending',
    'available': 'Balance',
    'on-budget accounts': 'Budget Accounts',
    'enter amount': 'Amount',
    'add budget': 'Add',
    'add split': 'Add split line',
    'choose payee': 'Choose saved payee',
    'edit transactions in zip': 'Edit Transactions',
    'filter transactions': 'Show',
    'import budget zip': 'Import',
    'no payee': '(none)',
    'remove split': 'Remove split line',
    'saved budgets': 'Budget',
    'search transactions': 'Search',
    'settings': 'Budget Properties',
    'transaction': 'Edit Transaction…',
    'transfer to': 'Choose destination',
  };
}

class _BudgetLocalizationsDelegate
    extends LocalizationsDelegate<BudgetLocalizations> {
  const _BudgetLocalizationsDelegate();

  static Map<String, dynamic>? _data;
  static Future<Map<String, dynamic>>? _loading;

  @override
  bool isSupported(Locale locale) => BudgetLocalizations.supportedLocales.any(
    (option) => option.languageCode == locale.languageCode,
  );

  @override
  Future<BudgetLocalizations> load(Locale locale) {
    if (_data case final data?) {
      return SynchronousFuture(BudgetLocalizations(locale, data));
    }
    return (_loading ??= rootBundle.loadStructuredData(
      'assets/localizations.json',
      (source) => SynchronousFuture(jsonDecode(source) as Map<String, dynamic>),
    )).then((data) => BudgetLocalizations(locale, _data = data));
  }

  @override
  bool shouldReload(_BudgetLocalizationsDelegate old) => false;
}

bool isRtlLanguage(BuildContext context) => const {
  'ar',
  'ur',
  'he',
  'fa',
}.contains(Localizations.localeOf(context).languageCode);

String localized(BuildContext context, String key) =>
    BudgetLocalizations.maybeOf(context)?.text(key) ?? key;

String localizedMessage(
  BuildContext context,
  String key,
  List<String> values,
) => localized(context, key).replaceAllMapped(
  RegExp(r'\{(\d+)\}'),
  (match) => values[int.parse(match[1]!)],
);

/// Preserve the order of signs, digits and currency symbols within mixed text.
String isolateDisplayValue(String value, {bool rtl = false}) =>
    '${rtl ? '\u2067' : '\u2066'}$value\u2069';

String localizedCategory(
  BuildContext context,
  Budget budget,
  String? id, {
  bool group = false,
}) =>
    BudgetLocalizations.maybeOf(context)
        ?.categoryLabel(budget, id, group: group) ??
    (group ? budget.categories[id] : budget.categoryNames[id]) ??
    'Uncategorized';

String localizedTransactionTitle(
  BuildContext context,
  Budget budget,
  Json row,
) {
  final payee = budget.payees[row['payeeId']];
  final targetId =
      row['targetAccountId'] ??
      budget.sourcePayees[row['payeeId']]?['targetAccountId'];
  final target = budget.accounts[targetId]?['accountName'] as String?;
  if (target != null) {
    return localizedMessage(context, 'Transfer : {0}', [target]);
  }
  // Older snapshots may give the transfer payee its generated name only.
  if (payee != null && payee.startsWith('Transfer : ')) {
    final account = payee.substring('Transfer : '.length);
    if (row['transferTransactionId'] != null ||
        budget.accounts.values.any((row) => row['accountName'] == account)) {
      return localizedMessage(context, 'Transfer : {0}', [account]);
    }
  }
  return payee == null || payee.isEmpty
      ? localized(context, 'Transaction')
      : payee;
}

/// A saved budget's name. The first budget has a built-in name until it is renamed.
String localizedBudgetName(BuildContext context, String name) =>
    name == 'My budget' ? localized(context, name) : name;

class LocalizedText extends StatelessWidget {
  const LocalizedText(this.label, {super.key, this.style});

  final String label;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) =>
      Text(localized(context, label), style: style);
}
