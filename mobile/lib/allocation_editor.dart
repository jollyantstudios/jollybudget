import 'package:material_ui/material_ui.dart';

import 'budget.dart';
import 'discard_dialog.dart';
import 'localizations.dart';
import 'entry_chooser.dart';

enum _BudgetEdit {
  set('Set allocation'),
  move('Move money'),
  cover('Cover Overspending'),
  overspending('Overspending');

  const _BudgetEdit(this.label);
  final String label;
}

class AllocationEditor extends StatefulWidget {
  const AllocationEditor({
    super.key,
    required this.budget,
    this.cloud = false,
    this.initialMonth,
    this.initialCategory,
    this.coverOverspending = false,
    this.moveMoney = false,
    this.submit,
    this.archiveName,
  });

  final bool cloud;
  final DateTime? initialMonth;
  final String? initialCategory;
  final bool coverOverspending;
  final bool moveMoney;
  final Future<String?> Function(Json)? submit;
  final String? archiveName;

  final Budget budget;

  @override
  State<AllocationEditor> createState() => _AllocationEditorState();
}

class _AllocationEditorState extends State<AllocationEditor> {
  final form = GlobalKey<FormState>();
  late String month = dateKey(widget.initialMonth ?? DateTime.now())
      .substring(0, 7);
  static final monthPattern = RegExp(r'^\d{4}-(0[1-9]|1[0-2])$');
  final amount = TextEditingController();
  String? get _initialCategory {
    final id = widget.initialCategory;
    return id != null &&
            widget.budget.categories.containsKey(id) &&
            !id.contains('/__')
        ? id
        : null;
  }

  late String? category = widget.coverOverspending ? null : _initialCategory;
  late String? target = widget.coverOverspending ? _initialCategory : null;
  String handling = 'inherit';
  bool submitting = false;
  String? failure;
  late _BudgetEdit action = widget.coverOverspending
      ? _BudgetEdit.cover
      : widget.moveMoney
      ? _BudgetEdit.move
      : _BudgetEdit.set;

  Record get fields => (month, category, target, handling, action, amount.text);
  late final Record initialFields;

  @override
  void initState() {
    super.initState();
    initialFields = fields;
  }

  bool confirming = false;

  Future<void> _cancel() async {
    if (submitting || confirming) return;
    if (fields != initialFields) {
      confirming = true;
      final discard = await confirmDiscard(context, 'Discard budget changes?');
      confirming = false;
      if (!mounted || !discard) return;
    }
    Navigator.pop(context);
  }

  @override
  void dispose() {
    amount.dispose();
    super.dispose();
  }

  CategoryBalance _lastMonth() {
    final selected = DateTime.parse('$month-01');
    final previous = dateKey(DateTime(selected.year, selected.month - 1))
        .substring(0, 7);
    return widget.budget
        .monthSummary(previous, const [])
        .categories
        .firstWhere((row) => row.id == category);
  }

  @override
  Widget build(BuildContext context) {
    final options = <String?, String>{
      for (final row in widget.budget.categories.entries)
        if (!row.key.contains('/__'))
          row.key: localizedCategory(
            context,
            widget.budget,
            row.key,
            group: true,
          ),
    };
    final covering = action == _BudgetEdit.cover;
    final moving = action == _BudgetEdit.move || covering;
    final monthBalances = covering && monthPattern.hasMatch(month)
        ? {
            for (final row
                in widget.budget.monthSummary(month, const []).categories)
              row.id: row.balance,
          }
        : const <String, int>{};
    final shortfall = -(monthBalances[target] ?? 0);
    final canCover =
        shortfall > 0 && (monthBalances[category] ?? 0) >= shortfall;
    final overspending = action == _BudgetEdit.overspending;
    return PopScope<Json>(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _cancel();
      },
      child: AlertDialog(
        title: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            LocalizedText(widget.cloud ? 'Edit budget' : 'Edit budget ZIP'),
            if (failure case final message?)
              Semantics(liveRegion: true, child: LocalizedText(message)),
          ],
        ),
        content: IgnorePointer(
          ignoring: submitting,
          child: SizedBox(
            width: 350,
            child: SingleChildScrollView(
              child: Form(
                key: form,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (widget.archiveName case final name?) Text(name),
                    DropdownButtonFormField<_BudgetEdit>(
                      initialValue: action,
                      decoration: InputDecoration(
                        labelText: localized(context, 'Action'),
                      ),
                      items: [
                        for (final option in _BudgetEdit.values)
                          DropdownMenuItem(
                            value: option,
                            child: LocalizedText(option.label),
                          ),
                      ],
                      onChanged: (value) => setState(() {
                        action = value!;
                        if (action != _BudgetEdit.move &&
                            action != _BudgetEdit.cover) {
                          category ??= target;
                          target = null;
                        }
                        amount.clear();
                      }),
                    ),
                    TextFormField(
                      initialValue: month,
                      decoration: InputDecoration(
                        labelText: localized(context, 'Month (YYYY-MM)'),
                      ),
                      onChanged: (value) =>
                          setState(() => month = value.trim()),
                      validator: (_) => monthPattern.hasMatch(month)
                          ? null
                          : localized(
                              context,
                              'Enter a month in YYYY-MM format',
                            ),
                    ),
                    const SizedBox(height: 8),
                    EntryChooser(
                      label: localized(
                        context,
                        moving ? 'From category' : 'Category',
                      ),
                      value: category,
                      options: {...options}..remove(target),
                      onChanged: (value) => setState(() {
                        category = value;
                        if (category == target) target = null;
                      }),
                    ),
                    if (moving)
                      EntryChooser(
                        label: localized(context, 'To category'),
                        value: target,
                        options: {...options}..remove(category),
                        onChanged: (value) => setState(() => target = value),
                      ),
                    if (covering &&
                        target != null &&
                        monthPattern.hasMatch(month))
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 12),
                        child: shortfall <= 0
                            ? const LocalizedText(
                                'This category has no overspending.',
                              )
                            : Text(
                                localizedMessage(
                                  context,
                                  canCover || category == null
                                      ? 'Amount needed: {0}'
                                      : 'The source category cannot cover {0}.',
                                  [money(shortfall)],
                                ),
                              ),
                      ),
                    if (overspending)
                      DropdownButtonFormField<String>(
                        initialValue: handling,
                        decoration: InputDecoration(
                          labelText: localized(
                            context,
                            'Overspending treatment',
                          ),
                        ),
                        items: const [
                          DropdownMenuItem(
                            value: 'inherit',
                            child: LocalizedText(
                              'Use previous month’s setting',
                            ),
                          ),
                          DropdownMenuItem(
                            value: 'confined',
                            child: LocalizedText('Carry in this category'),
                          ),
                          DropdownMenuItem(
                            value: 'available',
                            child: LocalizedText(
                              'Deduct from Available to Budget',
                            ),
                          ),
                        ],
                        isExpanded: true,
                        onChanged: (value) => setState(() => handling = value!),
                      )
                    else if (!covering)
                      TextFormField(
                        controller: amount,
                        decoration: InputDecoration(
                          labelText: localized(
                            context,
                            moving ? 'Amount to move' : 'New total budgeted',
                          ),
                        ),
                        keyboardType: TextInputType.numberWithOptions(
                          decimal: true,
                          signed: !moving,
                        ),
                        validator: (_) {
                          final milli = parseAmount(amount.text);
                          if (moving) {
                            return milli == null || milli <= 0
                                ? localized(context, 'Enter a positive amount.')
                                : null;
                          }
                          return milli == null
                              ? localized(
                                  context,
                                  'Enter a valid amount, including zero',
                                )
                              : null;
                        },
                      ),
                    if (action == _BudgetEdit.set) ...[
                      TextButton(
                        onPressed:
                            category == null || !monthPattern.hasMatch(month)
                            ? null
                            : () => amount.text = money(_lastMonth().budgeted),
                        child: const LocalizedText(
                          'Use last month’s allocation',
                        ),
                      ),
                      TextButton(
                        onPressed:
                            category == null || !monthPattern.hasMatch(month)
                            ? null
                            : () {
                                final activity = _lastMonth().activity;
                                amount.text = money(
                                  activity < 0 ? -activity : 0,
                                );
                              },
                        child: const LocalizedText(
                          'Use last month’s net spending',
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
        actions: [
          TextButton(
            onPressed: submitting ? null : _cancel,
            child: const LocalizedText('Cancel'),
          ),
          FilledButton(
            onPressed:
                submitting ||
                    category == null ||
                    (moving && target == null) ||
                    (covering && !canCover)
                ? null
                : () async {
                    if (submitting || !form.currentState!.validate()) return;
                    final change = <String, dynamic>{
                      'action': covering ? _BudgetEdit.move.name : action.name,
                      'month': month,
                      'category': category!,
                      if (moving) 'target': target!,
                      if (overspending)
                        'handling': handling
                      else
                        'milli': covering
                            ? shortfall
                            : parseAmount(amount.text)!,
                    };
                    final submit = widget.submit;
                    if (submit == null) {
                      Navigator.pop(context, change);
                      return;
                    }
                    setState(() {
                      submitting = true;
                      failure = null;
                    });
                    FocusManager.instance.primaryFocus?.unfocus();
                    final problem = await submit(change);
                    if (!context.mounted) return;
                    if (problem == null) {
                      Navigator.pop(context);
                    } else {
                      setState(() {
                        submitting = false;
                        failure = problem;
                      });
                    }
                  },
            child: LocalizedText(
              submitting
                  ? 'Syncing…'
                  : widget.cloud
                  ? 'Save Changes'
                  : 'Export edited ZIP',
            ),
          ),
        ],
      ),
    );
  }
}
