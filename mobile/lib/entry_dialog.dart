import 'package:flutter/foundation.dart' show listEquals;
import 'package:material_ui/material_ui.dart';

import 'amount_keypad.dart';
import 'budget.dart';
import 'entry_chooser.dart';
import 'discard_dialog.dart';
import 'layout.dart';
import 'localizations.dart';
import 'money_format.dart';
import 'nearby_payees.dart';
import 'payee_picker.dart';
import 'phone_style.dart';

class EntryDialog extends StatefulWidget {
  const EntryDialog({
    super.key,
    required this.budget,
    required this.locations,
    this.account,
    this.initial,
    this.category,
    this.submit,
    this.remove,
    this.pending = const [],
  });
  final Budget budget;

  /// Queued entries, which count towards the balances beside the categories.
  final List<PendingEntry> pending;
  final PayeeLocationStore locations;
  final String? account, category;
  final PendingEntry? initial;
  final Future<bool> Function(PendingEntry)? submit;

  /// Asks whether to drop the entry being edited, and says whether it did.
  final Future<bool> Function()? remove;

  @override
  State<EntryDialog> createState() => _EntryDialogState();
}

class _EntryDialogState extends State<EntryDialog> {
  final form = GlobalKey<FormState>();
  late final TextEditingController amount, memo, checkNumber;
  late String payee;
  late final List<String> accountIds;
  late String account;
  String? category, targetAccount, flag;
  List<PendingSplit> splits = [];
  String? splitError;
  late DateTime date;
  bool cleared = false;
  bool inflow = false;
  bool confirmingDiscard = false;
  bool submitting = false;
  bool saveFailed = false;
  bool amountMissing = false;

  /// Whether the phone's number pad covers the fields. A new entry starts there.
  bool? keypadOpen;
  late final entryId = widget.initial?.id ?? PendingEntry.newId();
  late final Record startingFields;
  late final List<PendingSplit> startingSplits;

  Record get fields => (
    amount.text,
    memo.text,
    checkNumber.text,
    payee,
    account,
    category,
    targetAccount,
    flag,
    date,
    cleared,
    inflow,
  );

  Future<void> _cancel() async {
    if (confirmingDiscard || submitting) return;
    if (fields != startingFields || !listEquals(splits, startingSplits)) {
      confirmingDiscard = true;
      final discard = await confirmDiscard(
        context,
        'Discard transaction changes?',
      );
      confirmingDiscard = false;
      if (!mounted || !discard) return;
    }
    Navigator.pop(context);
  }

  @override
  void initState() {
    super.initState();
    final initial = widget.initial;
    accountIds = widget.budget.accounts.entries
        .where(
          (row) =>
              row.value['hidden'] != true ||
              row.key == initial?.account ||
              row.key == initial?.targetAccount,
        )
        .map((row) => row.key)
        .toList();
    account =
        initial?.account ??
        (accountIds.contains(widget.account)
            ? widget.account!
            : accountIds.first);
    if (widget.category != null &&
        widget.budget.accounts[account]?['onBudget'] != true) {
      account = accountIds.firstWhere(
        (id) => widget.budget.accounts[id]?['onBudget'] == true,
      );
    }
    category = initial?.category ?? widget.category;
    targetAccount = initial?.targetAccount;
    flag = initial?.flag;
    splits = [...?initial?.splits];
    amount = TextEditingController(
      text: initial == null ? '' : money(initial.amount.abs()),
    );
    payee = initial?.payee ?? '';
    memo = TextEditingController(text: initial?.memo);
    checkNumber = TextEditingController(text: initial?.checkNumber);
    date = initial == null ? DateTime.now() : DateTime.parse(initial.date);
    inflow = (initial?.amount ?? 0) > 0;
    cleared = initial?.cleared ?? false;
    startingFields = fields;
    startingSplits = List.of(splits);
  }

  @override
  void dispose() {
    amount.dispose();
    memo.dispose();
    checkNumber.dispose();
    super.dispose();
  }

  void _selectPayee(Json option) {
    payee = option['name'] as String;
    final suggested = option['autoFillCategoryId'] as String?;
    final active = widget.budget.accounts[account]?['onBudget'] == true;
    if (active &&
        category == null &&
        splits.isEmpty &&
        suggested != null &&
        widget.budget.categoryNames.containsKey(suggested) &&
        !suggested.contains('/__')) {
      category = suggested;
    }
  }

  bool get _phone => MediaQuery.sizeOf(context).width < AppLayout.mediumWindow;

  void _setInflow(bool value) => setState(() {
    if (inflow == value) return;
    inflow = value;
    category = null;
    splits = [];
  });

  void _setAccount(String? value) {
    if (value == null || value == account) return;
    setState(() {
      account = value;
      if (targetAccount == account) targetAccount = null;
      category = null;
      splits = [];
    });
  }

  void _setTarget(String? value) {
    if (value == targetAccount) return;
    setState(() {
      targetAccount = value;
      if (value != null) inflow = false;
      category = null;
      splits = [];
    });
  }

  Future<void> _chooseDate() async {
    final selected = await showDatePicker(
      context: context,
      initialDate: date,
      firstDate: DateTime(1900),
      lastDate: DateTime(2200),
    );
    if (selected != null && mounted) setState(() => date = selected);
  }

  Future<void> _choosePayee() async {
    final picker = PayeePicker(
      budget: widget.budget,
      locations: widget.locations,
      accountId: account,
      initialName: payee,
      transferAccounts: _phone
          ? {
              for (final id in accountIds)
                if (id != account)
                  id: widget.budget.accounts[id]!['accountName'] as String,
            }
          : const {},
    );
    final selected = MediaQuery.sizeOf(context).width >= AppLayout.mediumWindow
        ? await showDialog<Json>(
            context: context,
            builder: (_) => Dialog(
              clipBehavior: Clip.antiAlias,
              child: SizedBox(
                width: AppLayout.readableWidth,
                height: 600,
                child: picker,
              ),
            ),
          )
        : await Navigator.of(context)
              .push<Json>(MaterialPageRoute(builder: (_) => picker));
    if (selected == null || !mounted) return;
    if (selected['transferTo'] case final String id) {
      _setTarget(id);
      return;
    }
    if (targetAccount != null) _setTarget(null);
    setState(() => _selectPayee(selected));
  }

  Future<void> _editSplit([int? index]) async {
    final result = await showDialog<PendingSplit>(
      context: context,
      builder: (context) => _SplitDialog(
        budget: widget.budget,
        inflow: inflow,
        initial: index == null ? null : splits[index],
      ),
    );
    if (result == null || !mounted) return;
    setState(() {
      category = null;
      splitError = null;
      if (index == null) {
        splits.add(result);
      } else {
        splits[index] = result;
      }
    });
  }

  Map<String?, String> _categoryOptions() => {
    null: localized(context, 'Uncategorized'),
    if (inflow) ...{
      'Category/__ImmediateIncome__': localized(
        context,
        'Income for this month',
      ),
      'Category/__DeferredIncome__': localized(
        context,
        'Income for next month',
      ),
    },
    // Pre-YNAB debt comes first, as it does in the budget.
    for (final debt in [true, false])
      for (final id in widget.budget.categoryNames.keys)
        if (!id.contains('/__') &&
            debt == (widget.budget.categoryGroupIds[id] == debtCategoryGroup))
          id: localizedCategory(context, widget.budget, id),
  };

  /// What is left in each category in the month of this entry.
  Map<String?, int> _categoryBalances() => {
    for (final row
        in widget.budget
            .monthSummary(dateKey(date).substring(0, 7), widget.pending)
            .categories)
      row.id: row.balance,
  };

  String? _categoryGroup(String? id) {
    if (id == null) return null;
    if (id.contains('/__')) return localized(context, 'Income');
    final group = widget.budget.categoryGroups[id];
    return group == null
        ? null
        : BudgetLocalizations.maybeOf(context)
                  ?.category(widget.budget.categoryGroupIds[id], group) ??
              group;
  }

  List<Widget> _splitEditor() => [
    if (splits.isNotEmpty)
      ValueListenableBuilder<TextEditingValue>(
        valueListenable: amount,
        builder: (context, value, child) {
          final total = (parseAmount(value.text) ?? 0) * (inflow ? 1 : -1);
          final allocated = splits.fold(0, (sum, split) => sum + split.amount);
          final remaining = (total - allocated) * (inflow ? 1 : -1);
          return ListTile(
            contentPadding: EdgeInsets.zero,
            title: LocalizedText(
              remaining < 0 ? 'Over-allocated' : 'Left to allocate',
            ),
            trailing: Text(money(remaining.abs())),
          );
        },
      ),
    for (final (index, split) in splits.indexed)
      ListTile(
        title: Text(localizedCategory(context, widget.budget, split.category)),
        subtitle: Text(
          split.amount < 0
              ? '${localized(context, 'Outflow')} ${money(-split.amount)}'
              : '${localized(context, 'Inflow')} ${money(split.amount)}',
        ),
        onTap: () => _editSplit(index),
        trailing: IconButton(
          tooltip: localized(context, 'Remove split'),
          icon: const Icon(Icons.close),
          onPressed: () => setState(() => splits.removeAt(index)),
        ),
      ),
    TextButton.icon(
      onPressed: () => _editSplit(),
      icon: const Icon(Icons.call_split),
      label: const LocalizedText('Add split'),
    ),
    if (splitError != null) LocalizedText(splitError!),
  ];

  Future<void> _remove() async {
    if (submitting) return;
    final removed = await widget.remove!();
    if (removed && mounted) Navigator.pop(context);
  }

  Future<void> _save() async {
    if (submitting) return;
    final valid = form.currentState!.validate();
    if ((parseAmount(amount.text) ?? 0) <= 0) {
      // The phone's amount is not a form field, so it says this itself.
      setState(() {
        amountMissing = true;
        keypadOpen = true;
      });
      return;
    }
    if (!valid) return;
    final active = widget.budget.accounts[account]?['onBudget'] == true;
    final targetOnBudget =
        widget.budget.accounts[targetAccount]?['onBudget'] == true;
    final needsCategory = targetAccount == null
        ? active
        : active != targetOnBudget;
    final total = parseAmount(amount.text)! * (inflow ? 1 : -1);
    if (splits.isNotEmpty &&
        (splits.length < 2 ||
            splits.fold(0, (sum, line) => sum + line.amount) != total)) {
      setState(
        () => splitError =
            'Enter at least two splits that add up to the transaction amount.',
      );
      return;
    }
    final entry = PendingEntry(
      id: entryId,
      account: account,
      date: dateKey(date),
      amount: total,
      payee: payee.trim(),
      memo: memo.text.trim(),
      cleared: cleared,
      category: needsCategory && splits.isEmpty ? category : null,
      targetAccount: targetAccount,
      flag: flag,
      checkNumber: checkNumber.text.trim(),
      splits: List.of(splits),
    );
    final submit = widget.submit;
    if (submit == null) {
      Navigator.pop(context, entry);
      return;
    }
    setState(() {
      submitting = true;
      saveFailed = false;
    });
    FocusManager.instance.primaryFocus?.unfocus();
    final saved = await submit(entry);
    if (!mounted) return;
    if (saved) {
      Navigator.pop(context);
    } else {
      setState(() {
        submitting = false;
        saveFailed = true;
      });
    }
  }

  /// The entry form as a page of its own: a large amount, then a row for each
  /// field, with the number pad over them while the amount is being entered.
  Widget _phoneForm({required bool active, required bool needsCategory}) {
    final colors = Theme.of(context).colorScheme;
    final formats = MaterialLocalizations.of(context);
    // The number pad gives way to the keyboard if both would show.
    final keypad =
        (keypadOpen ?? false) && MediaQuery.viewInsetsOf(context).bottom == 0;
    final target =
        widget.budget.accounts[targetAccount]?['accountName'] as String?;
    final fields = SingleChildScrollView(
      child: Form(
        key: form,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            FieldRow(
              label: localized(context, 'Payee'),
              value: target != null
                  ? localizedMessage(context, 'Transfer : {0}', [target])
                  : payee.isEmpty
                  ? localized(context, 'Choose payee')
                  : payee,
              placeholder: target == null && payee.isEmpty,
              onTap: _choosePayee,
            ),
            if (needsCategory && splits.isEmpty)
              EntryChooser(
                asRow: true,
                label: localized(context, 'Category'),
                value: category,
                options: _categoryOptions(),
                group: _categoryGroup,
                balances: _categoryBalances,
                formatAmount: (value) => formatMoney(widget.budget, value),
                onChanged: (value) => setState(() => category = value),
              ),
            if (active && targetAccount == null)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [..._splitEditor(), const Divider(height: 1)],
                ),
              ),
            EntryChooser(
              asRow: true,
              label: localized(context, 'Account'),
              value: account,
              options: {
                for (final id in accountIds)
                  id: widget.budget.accounts[id]!['accountName'] as String,
              },
              onChanged: _setAccount,
            ),
            FieldRow(
              label: localized(context, 'Date'),
              value: formats.formatShortDate(date),
              onTap: _chooseDate,
            ),
            ColoredBox(
              color: colors.surfaceContainerHighest,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 20, 16, 8),
                child: CapitalsText(
                  localized(context, 'Details'),
                  style: TextStyle(
                    fontSize: 15,
                    fontWeight: FontWeight.w700,
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
              child: Column(
                children: [
                  TextFormField(
                    controller: memo,
                    decoration: InputDecoration(
                      labelText: localized(context, 'Memo'),
                    ),
                  ),
                  TextFormField(
                    controller: checkNumber,
                    decoration: InputDecoration(
                      labelText: localized(context, 'Check number (optional)'),
                    ),
                  ),
                ],
              ),
            ),
            FieldRow(
              label: localized(context, 'Flag'),
              child: Wrap(
                alignment: WrapAlignment.end,
                children: [
                  for (final color in [null, ...transactionFlags])
                    _flagButton(color),
                ],
              ),
            ),
            SwitchListTile(
              title: const LocalizedText(
                'Cleared',
                style: TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
              ),
              value: cleared,
              onChanged: (value) => setState(() => cleared = value),
            ),
          ],
        ),
      ),
    );
    return Dialog.fullscreen(
      child: Scaffold(
        appBar: AppBar(
          leading: IconButton(
            tooltip: localized(context, 'Cancel'),
            icon: const BackButtonIcon(),
            onPressed: submitting ? null : _cancel,
          ),
          titleSpacing: 0,
          title: LocalizedText(
            widget.initial == null
                ? 'New transaction'
                : 'Edit queued transaction',
          ),
          actions: [
            if (widget.remove != null)
              IconButton(
                tooltip: localized(context, 'Remove'),
                icon: const Icon(Icons.delete_outline),
                onPressed: submitting ? null : _remove,
              ),
          ],
        ),
        body: SafeArea(
          top: false,
          child: IgnorePointer(
            ignoring: submitting,
            child: Column(
              children: [
                if (saveFailed)
                  Semantics(
                    liveRegion: true,
                    child: Padding(
                      padding: const EdgeInsets.all(12),
                      child: LocalizedText(
                        'Could not save the transaction queue.',
                        style: TextStyle(color: colors.error),
                      ),
                    ),
                  ),
                AmountPanel(
                  controller: amount,
                  inflow: inflow,
                  format: (value) => formatMoney(widget.budget, value),
                  tall: keypad,
                  error: amountMissing
                      ? localized(context, 'Enter a positive amount.')
                      : null,
                  onTap: () {
                    FocusManager.instance.primaryFocus?.unfocus();
                    setState(() => keypadOpen = true);
                  },
                ),
                Expanded(
                  child: keypad
                      ? AmountPad(
                          controller: amount,
                          smallest: smallestAmount(widget.budget),
                          inflow: inflow,
                          onDirection: targetAccount != null
                              ? null
                              : _setInflow,
                          onChanged: () {
                            if (amountMissing) {
                              setState(() => amountMissing = false);
                            }
                          },
                          onDone: () => setState(() => keypadOpen = false),
                        )
                      : fields,
                ),
                if (!keypad)
                  Padding(
                    padding: const EdgeInsets.all(8),
                    child: WideActionButton(
                      icon: Icons.check_circle_outline,
                      label: submitting ? 'Saving…' : 'Save',
                      onPressed: submitting ? null : _save,
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _flagButton(String? color) {
    final colors = Theme.of(context).colorScheme;
    final selected = flag == color;
    final name = localized(context, color ?? 'No flag');
    return Semantics(
      button: true,
      selected: selected,
      label: name,
      excludeSemantics: true,
      child: Tooltip(
        message: name,
        child: InkResponse(
          radius: 22,
          onTap: () => setState(() => flag = color),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 3, vertical: 8),
            child: Container(
              width: 28,
              height: 28,
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: flagColors[color],
                border: color == null
                    ? Border.all(color: colors.onSurfaceVariant, width: 2)
                    : null,
              ),
              child: selected
                  ? Icon(
                      Icons.check,
                      size: 20,
                      color: color == null
                          ? colors.onSurfaceVariant
                          : Colors.white,
                    )
                  : null,
            ),
          ),
        ),
      ),
    );
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    keypadOpen ??= widget.initial == null && _phone;
  }

  @override
  Widget build(BuildContext context) {
    final active = widget.budget.accounts[account]?['onBudget'] == true;
    final targetOnBudget =
        widget.budget.accounts[targetAccount]?['onBudget'] == true;
    final needsCategory = targetAccount == null
        ? active
        : active != targetOnBudget;
    return PopScope<PendingEntry>(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _cancel();
      },
      child: _phone
          ? _phoneForm(active: active, needsCategory: needsCategory)
          : AlertDialog(
              title: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  LocalizedText(
                    widget.initial == null
                        ? 'New transaction'
                        : 'Edit queued transaction',
                  ),
                  if (saveFailed)
                    Semantics(
                      liveRegion: true,
                      child: LocalizedText(
                        'Could not save the transaction queue.',
                      ),
                    ),
                ],
              ),
              content: IgnorePointer(
                ignoring: submitting,
                child: SizedBox(
                  width: 430,
                  child: SingleChildScrollView(
                    child: Form(
                      key: form,
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          SegmentedButton<bool>(
                            segments: const [
                              ButtonSegment(
                                value: false,
                                label: LocalizedText('Outflow'),
                              ),
                              ButtonSegment(
                                value: true,
                                label: LocalizedText('Inflow'),
                              ),
                            ],
                            selected: {inflow},
                            onSelectionChanged: targetAccount != null
                                ? null
                                : (value) => _setInflow(value.single),
                          ),
                          AmountField(controller: amount),
                          EntryChooser(
                            label: localized(context, 'Account'),
                            value: account,
                            options: {
                              for (final id in accountIds)
                                id:
                                    widget.budget.accounts[id]!['accountName']
                                        as String,
                            },
                            onChanged: _setAccount,
                          ),
                          if (accountIds.length > 1)
                            EntryChooser(
                              label: localized(context, 'Transfer to'),
                              value: targetAccount,
                              options: {
                                null: localized(context, 'No transfer'),
                                for (final id in accountIds)
                                  if (id != account)
                                    id:
                                        widget
                                                .budget
                                                .accounts[id]!['accountName']
                                            as String,
                              },
                              onChanged: _setTarget,
                            ),
                          if (needsCategory && splits.isEmpty)
                            EntryChooser(
                              label: localized(context, 'Category'),
                              value: category,
                              options: _categoryOptions(),
                              onChanged: (value) =>
                                  setState(() => category = value),
                            ),
                          if (active && targetAccount == null)
                            ..._splitEditor(),
                          if (targetAccount == null)
                            ListTile(
                              contentPadding: EdgeInsets.zero,
                              title: const LocalizedText('Payee'),
                              subtitle: Text(
                                payee.isEmpty
                                    ? localized(context, 'Choose payee')
                                    : payee,
                              ),
                              trailing: const Icon(Icons.chevron_right),
                              onTap: _choosePayee,
                            ),
                          TextFormField(
                            controller: checkNumber,
                            decoration: InputDecoration(
                              labelText: localized(
                                context,
                                'Check number (optional)',
                              ),
                            ),
                          ),
                          TextFormField(
                            controller: memo,
                            decoration: InputDecoration(
                              labelText: localized(context, 'Memo'),
                            ),
                          ),
                          ListTile(
                            contentPadding: EdgeInsets.zero,
                            title: Text(
                              MaterialLocalizations.of(context)
                                  .formatShortDate(date),
                            ),
                            trailing: const Icon(Icons.calendar_today),
                            onTap: _chooseDate,
                          ),
                          DropdownButtonFormField<String>(
                            initialValue: flag,
                            decoration: InputDecoration(
                              labelText: localized(context, 'Flag'),
                            ),
                            hint: const LocalizedText('No flag'),
                            items: [
                              const DropdownMenuItem(
                                value: null,
                                child: LocalizedText('No flag'),
                              ),
                              for (final color in transactionFlags)
                                DropdownMenuItem(
                                  value: color,
                                  child: LocalizedText(color),
                                ),
                            ],
                            onChanged: (value) => setState(() => flag = value),
                          ),
                          SwitchListTile(
                            contentPadding: EdgeInsets.zero,
                            title: const LocalizedText('Cleared'),
                            value: cleared,
                            onChanged: (value) =>
                                setState(() => cleared = value),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
              actions: [
                if (widget.remove != null)
                  TextButton(
                    onPressed: submitting ? null : _remove,
                    child: const LocalizedText('Remove'),
                  ),
                TextButton(
                  onPressed: submitting ? null : _cancel,
                  child: const LocalizedText('Cancel'),
                ),
                FilledButton(
                  onPressed: submitting ? null : _save,
                  child: LocalizedText(submitting ? 'Saving…' : 'Save'),
                ),
              ],
            ),
    );
  }
}

class _SplitDialog extends StatefulWidget {
  const _SplitDialog({
    required this.budget,
    required this.inflow,
    this.initial,
  });
  final Budget budget;
  final bool inflow;
  final PendingSplit? initial;

  @override
  State<_SplitDialog> createState() => _SplitDialogState();
}

class _SplitDialogState extends State<_SplitDialog> {
  late final amount = TextEditingController(
    text: widget.initial == null ? '' : money(widget.initial!.amount.abs()),
  );
  late final memo = TextEditingController(text: widget.initial?.memo);
  late String? category = widget.initial?.category;
  late bool inflow = widget.initial == null
      ? widget.inflow
      : widget.initial!.amount > 0;
  final form = GlobalKey<FormState>();

  @override
  void dispose() {
    amount.dispose();
    memo.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const LocalizedText('Split line'),
    content: SingleChildScrollView(
      child: Form(
        key: form,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            SegmentedButton<bool>(
              segments: const [
                ButtonSegment(value: false, label: LocalizedText('Outflow')),
                ButtonSegment(value: true, label: LocalizedText('Inflow')),
              ],
              selected: {inflow},
              onSelectionChanged: (value) =>
                  setState(() => inflow = value.single),
            ),
            AmountField(controller: amount),
            EntryChooser(
              label: localized(context, 'Category'),
              value: category,
              options: {
                null: localized(context, 'Uncategorized'),
                for (final option in widget.budget.categoryNames.entries)
                  if (!option.key.contains('/__'))
                    option.key: localizedCategory(
                      context,
                      widget.budget,
                      option.key,
                    ),
              },
              onChanged: (value) => setState(() => category = value),
            ),
            TextField(
              controller: memo,
              decoration: InputDecoration(
                labelText: localized(context, 'Memo'),
              ),
            ),
          ],
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const LocalizedText('Cancel'),
      ),
      FilledButton(
        onPressed: () {
          if (!form.currentState!.validate()) return;
          Navigator.pop(
            context,
            PendingSplit(
              parseAmount(amount.text)! * (inflow ? 1 : -1),
              category,
              memo.text.trim(),
            ),
          );
        },
        child: const LocalizedText('Save line'),
      ),
    ],
  );
}
