import 'package:material_ui/material_ui.dart';

import 'localizations.dart';

class RegisterColumns extends StatelessWidget {
  const RegisterColumns({
    super.key,
    required this.date,
    required this.payee,
    this.account,
    this.category,
    required this.amount,
    required this.clearing,
  });

  const RegisterColumns.heading({
    super.key,
    required bool showAccount,
    required bool showCategory,
  }) : date = const LocalizedText('Date'),
       payee = const LocalizedText('Payee'),
       account = showAccount ? const LocalizedText('Account') : null,
       category = showCategory ? const LocalizedText('Category') : null,
       amount = const LocalizedText('Amount'),
       clearing = const LocalizedText('Cleared');

  final Widget date;
  final Widget payee;
  final Widget? account;
  final Widget? category;
  final Widget amount;
  final Widget clearing;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(minHeight: 48),
    child: Padding(
      padding: const EdgeInsetsDirectional.fromSTEB(6, 6, 6, 6),
      child: Row(
        children: [
          Expanded(flex: 2, child: _cell(date)),
          Expanded(flex: 4, child: _cell(payee)),
          if (account != null) Expanded(flex: 3, child: _cell(account!)),
          if (category != null) Expanded(flex: 3, child: _cell(category!)),
          Expanded(
            flex: 2,
            child: _cell(
              Align(
                alignment: AlignmentDirectional.centerEnd,
                child: FittedBox(fit: BoxFit.scaleDown, child: amount),
              ),
            ),
          ),
          Expanded(flex: 1, child: _cell(Center(child: clearing))),
        ],
      ),
    ),
  );

  Widget _cell(Widget child) => Padding(
    padding: const EdgeInsetsDirectional.symmetric(horizontal: 6),
    child: child,
  );
}
