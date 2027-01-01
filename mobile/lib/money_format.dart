import 'package:intl/intl.dart' show NumberFormat;

import 'budget.dart';

NumberFormat? _format(Budget budget, {int? decimals}) {
  final locale = budget.currencyLocale;
  if ((locale == null || locale.isEmpty) && budget.currency.isEmpty) {
    return null;
  }
  try {
    return NumberFormat.simpleCurrency(
      locale: locale,
      name: budget.currency.isEmpty ? null : budget.currency,
      decimalDigits: decimals,
    );
  } on ArgumentError {
    return null;
  }
}

/// [amount] thousandths in the budget's currency.
String formatMoney(Budget budget, int amount) =>
    _format(
      budget,
      decimals: amount % 10 != 0 ? 3 : null,
    )?.format(amount / 1000) ??
    money(amount);

/// How many thousandths the last digit of the budget's currency stands for:
/// 10 for a cent, 1000 where there are no cents.
int smallestAmount(Budget budget) =>
    switch (_format(budget)?.maximumFractionDigits ?? 2) {
      0 => 1000,
      1 => 100,
      2 => 10,
      _ => 1,
    };
