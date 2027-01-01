import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'discard_dialog.dart';
import 'layout.dart';
import 'localizations.dart';
import 'budget.dart';
import 'amount_keypad.dart';
import 'entry_chooser.dart';
import 'payee_picker.dart';
import 'register_columns.dart';

class TransactionArchiveEditor extends StatefulWidget {
  const TransactionArchiveEditor({
    super.key,
    required this.budget,
    this.cloud = false,
    this.submit,
    this.archiveName,
  });

  final bool cloud;
  final String? archiveName;
  final Future<String?> Function(Json)? submit;

  final Budget budget;

  @override
  State<TransactionArchiveEditor> createState() =>
      _TransactionArchiveEditorState();
}

class _TransactionArchiveEditorState extends State<TransactionArchiveEditor> {
  String query = '';

  String _payee(Json row) =>
      localizedTransactionTitle(context, widget.budget, row);

  String _account(Json row) =>
      widget.budget.accounts[row['accountId']]?['accountName'] as String? ??
      'Account';

  Future<void> _chooseAction(Json row) async {
    var saved = false;
    final submit = widget.submit;
    final edit = await chooseTransactionEdit(
      context,
      widget.budget,
      row,
      cloud: widget.cloud,
      submit: submit == null
          ? null
          : (change) async {
              final failure = await submit(change);
              saved = failure == null;
              return failure;
            },
      archiveName: widget.archiveName,
    );
    if ((saved || edit != null) && mounted) Navigator.pop(context, edit);
  }

  @override
  Widget build(BuildContext context) {
    final rows =
        widget.budget.transactions
            .where(
              (row) =>
                  row['entityId'] is String &&
                  [
                    _payee(row),
                    _account(row),
                    row['date'] as String,
                    row['memo'] as String? ?? '',
                  ].any((field) => field.toLowerCase().contains(query)),
            )
            .toList()
          ..sort(
            (a, b) => (b['date'] as String).compareTo(a['date'] as String),
          );

    final tablet = MediaQuery.sizeOf(context).width >= AppLayout.listTable;
    return Scaffold(
      appBar: AppBar(
        title: LocalizedText(
          widget.cloud ? 'Edit Transactions' : 'Edit transactions in ZIP',
        ),
      ),
      body: SafeArea(
        child: Column(
          children: [
            if (widget.archiveName case final name?)
              ListTile(title: Text(name)),
            Padding(
              padding: const EdgeInsets.all(16),
              child: TextField(
                decoration: InputDecoration(
                  prefixIcon: const Icon(Icons.search),
                  labelText: localized(context, 'Search transactions'),
                ),
                onChanged: (value) =>
                    setState(() => query = value.trim().toLowerCase()),
              ),
            ),
            if (tablet && rows.isNotEmpty)
              Material(
                color: Theme.of(context).colorScheme.surfaceContainerHighest,
                child: const RegisterColumns.heading(
                  showAccount: true,
                  showCategory: true,
                ),
              ),
            Expanded(
              child: rows.isEmpty
                  ? const Center(
                      child: LocalizedText('No matching transactions'),
                    )
                  : ListView.builder(
                      itemCount: rows.length,
                      itemBuilder: (context, index) {
                        final row = rows[index];
                        if (tablet) {
                          final status = localized(
                            context,
                            row['cleared'] as String? ?? 'Uncleared',
                          );
                          return InkWell(
                            onTap: () => _chooseAction(row),
                            child: RegisterColumns(
                              date: Text(
                                MaterialLocalizations.of(context)
                                    .formatShortDate(
                                      DateTime.parse(row['date'] as String),
                                    ),
                              ),
                              payee: Text(_payee(row)),
                              account: Text(_account(row)),
                              category: Text(
                                localizedCategory(
                                  context,
                                  widget.budget,
                                  row['categoryId'] as String?,
                                ),
                              ),
                              amount: Text(
                                money(snapshotAmount(row['amount'])),
                              ),
                              clearing: Tooltip(
                                message: status,
                                child: Icon(
                                  switch (row['cleared']) {
                                    'Reconciled' => Icons.lock_outline,
                                    'Cleared' => Icons.check_circle_outline,
                                    _ => Icons.radio_button_unchecked,
                                  },
                                  size: 18,
                                  semanticLabel: status,
                                ),
                              ),
                            ),
                          );
                        }
                        return ListTile(
                          title: Text(_payee(row)),
                          subtitle: Text(
                            '${row['date']} · ${_account(row)}'
                            '${row['accepted'] == false ? ' · ${localized(context, 'Needs approval')}' : ''}',
                          ),
                          trailing: Text(money(snapshotAmount(row['amount']))),
                          onTap: () => _chooseAction(row),
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
    );
  }
}

Future<Json?> chooseTransactionEdit(
  BuildContext context,
  Budget budget,
  Json row, {
  required bool cloud,
  Future<String?> Function(Json)? submit,
  String? archiveName,
  bool registerPane = false,
}) async {
  final id = row['entityId'] as String;
  final reconciled = row['cleared'] == 'Reconciled';
  final cleared = row['cleared'] == 'Cleared';
  final originalMemo = row['memo'] as String? ?? '';
  final originalCheck = row['checkNumber']?.toString() ?? '';
  final originalFlag = row['flag'] as String?;
  final originalCategory = row['categoryId'] as String?;
  final ordinary =
      originalCategory != splitCategory &&
      row['transferTransactionId'] == null &&
      row['targetAccountId'] == null &&
      budget.sourcePayees[row['payeeId']]?['targetAccountId'] == null &&
      !rows(row['subTransactions']).any(live);
  final canRecategorize =
      ordinary && budget.accounts[row['accountId']]?['onBudget'] == true;
  final originalDate = DateUtils.dateOnly(
    DateTime.parse(row['date'] as String),
  );
  final originalAmount = snapshotAmount(row['amount']);
  final originalPayeeId = row['payeeId'] as String?;
  final originalPayeeName = budget.payees[originalPayeeId] ?? '';
  Json? payeeChange;
  String payeeName = originalPayeeName;
  var amount = originalAmount;
  var date = originalDate;
  var category = originalCategory;
  var memo = originalMemo;
  var check = originalCheck;
  var flag = originalFlag;
  bool submitting = false;
  bool confirming = false;
  String? failure;
  bool changed() =>
      memo != originalMemo ||
      check != originalCheck ||
      flag != originalFlag ||
      category != originalCategory ||
      date != originalDate ||
      amount != originalAmount ||
      payeeChange != null;

  Future<bool?> confirmDelete(BuildContext context) async {
    return showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: LocalizedText(
          cloud
              ? 'Remove this transaction from the synced budget?'
              : 'Remove transaction from the exported copy?',
        ),
        content: const LocalizedText(
          'Removing a transfer also removes its linked entry.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const LocalizedText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const LocalizedText('Remove'),
          ),
        ],
      ),
    );
  }

  final selected = await showDialog<Json>(
    context: context,
    barrierDismissible: false,
    barrierColor: registerPane ? Colors.transparent : null,
    builder: (context) => StatefulBuilder(
      builder: (context, update) {
        Future<void> choose(String action) async {
          if (submitting || confirming) return;
          if (action == 'delete') {
            confirming = true;
            final confirmed = await confirmDelete(context);
            confirming = false;
            if (!context.mounted || confirmed != true) return;
          }
          final change = <String, dynamic>{
            'action': 'transaction',
            'transaction': id,
            'change': action,
            if (action == 'details') ...{
              if (memo != originalMemo) 'memo': memo,
              if (check != originalCheck) 'checkNumber': check,
              if (flag != originalFlag) 'flag': flag,
              if (category != originalCategory) 'category': category,
              if (date != originalDate) 'date': dateKey(date),
              if (amount != originalAmount) 'milli': amount,
              if (payeeChange != null)
                'payee': payeeChange!.isEmpty ? null : payeeChange,
            },
          };
          if (submit == null) {
            Navigator.pop(context, change);
            return;
          }
          update(() {
            submitting = true;
            failure = null;
          });
          FocusManager.instance.primaryFocus?.unfocus();
          final problem = await submit(change);
          if (!context.mounted) return;
          if (problem == null) {
            Navigator.pop(context);
          } else {
            update(() {
              submitting = false;
              failure = problem;
            });
          }
        }

        Future<void> cancel() async {
          if (submitting || confirming) return;
          if (changed()) {
            confirming = true;
            final discard = await confirmDiscard(
              context,
              'Discard transaction changes?',
            );
            confirming = false;
            if (!context.mounted || !discard) return;
          }
          Navigator.pop(context);
        }

        final media = MediaQuery.of(context);
        final wide =
            registerPane && media.size.width >= AppLayout.dockedEditorWindow;
        final compact = media.size.width < AppLayout.mediumWindow;
        final dialog = PopScope<Json>(
          canPop: false,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop) cancel();
          },
          child: CallbackShortcuts(
            bindings: {
              const SingleActivator(LogicalKeyboardKey.escape): cancel,
            },
            child: AlertDialog(
              alignment: wide
                  ? AlignmentDirectional.centerEnd
                  : Alignment.center,
              insetPadding: compact
                  ? EdgeInsets.zero
                  : wide
                  ? const EdgeInsets.only(top: 56)
                  : const EdgeInsets.symmetric(horizontal: 40, vertical: 24),
              constraints: compact
                  ? BoxConstraints.tightFor(
                      width: media.size.width,
                      height: media.size.height,
                    )
                  : wide
                  ? BoxConstraints.tightFor(
                      width: AppLayout.detailPane,
                      height: media.size.height,
                    )
                  : const BoxConstraints(
                      minWidth: 280,
                      maxWidth: AppLayout.dialogWidth,
                    ),
              shape: compact || wide ? const RoundedRectangleBorder() : null,
              title: failure == null
                  ? Text(localizedTransactionTitle(context, budget, row))
                  : Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(localizedTransactionTitle(context, budget, row)),
                        Semantics(
                          liveRegion: true,
                          child: LocalizedText(failure!),
                        ),
                      ],
                    ),
              content: IgnorePointer(
                ignoring: submitting,
                child: SingleChildScrollView(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (archiveName != null) Text(archiveName),
                      Text(
                        '${MaterialLocalizations.of(context).formatShortDate(date)} · ${budget.accounts[row['accountId']]?['accountName'] ?? localized(context, 'Account')} · ${money(amount)}',
                      ),
                      if (row['accepted'] == false)
                        TextButton(
                          onPressed: () => choose('approve'),
                          child: const LocalizedText('Approve'),
                        ),
                      if (!reconciled)
                        TextButton(
                          onPressed: () =>
                              choose(cleared ? 'unclear' : 'clear'),
                          child: LocalizedText(
                            cleared ? 'Mark as Uncleared' : 'Mark as Cleared',
                          ),
                        ),
                      if (ordinary && !reconciled)
                        TextButton.icon(
                          icon: const Icon(Icons.calendar_today_outlined),
                          label: const LocalizedText('Choose date'),
                          onPressed: () async {
                            final picked = await showDatePicker(
                              context: context,
                              initialDate: date,
                              firstDate: originalDate.isBefore(DateTime(1900))
                                  ? originalDate
                                  : DateTime(1900),
                              lastDate:
                                  originalDate.isAfter(DateTime(2200, 12, 31))
                                  ? originalDate
                                  : DateTime(2200, 12, 31),
                            );
                            if (picked != null && context.mounted) {
                              update(() => date = picked);
                            }
                          },
                        ),
                      if (ordinary && !reconciled && originalAmount != 0)
                        TextButton.icon(
                          icon: const Icon(Icons.dialpad),
                          label: const LocalizedText('Calculate amount'),
                          onPressed: () async {
                            final picked = await showDialog<int>(
                              context: context,
                              builder: (_) =>
                                  AmountKeypad(initial: money(amount.abs())),
                            );
                            if (picked != null && context.mounted) {
                              update(
                                () => amount = originalAmount.isNegative
                                    ? -picked
                                    : picked,
                              );
                            }
                          },
                        ),
                      if (ordinary)
                        ListTile(
                          contentPadding: EdgeInsets.zero,
                          title: const LocalizedText('Payee'),
                          subtitle: payeeName.isEmpty
                              ? const LocalizedText('No payee')
                              : Text(payeeName),
                          trailing: const Icon(Icons.chevron_right),
                          onTap: () async {
                            final picked = await Navigator.of(context)
                                .push<Json>(
                                  MaterialPageRoute(
                                    builder: (_) => PayeePicker(
                                      budget: budget,
                                      accountId:
                                          row['accountId'] as String? ?? '',
                                      initialName: payeeName,
                                    ),
                                  ),
                                );
                            if (picked == null || !context.mounted) return;
                            final pickedId = picked['entityId'] as String?;
                            final name = picked['name'] as String;
                            update(() {
                              payeeName = name;
                              if ((pickedId != null &&
                                      pickedId == originalPayeeId) ||
                                  (name.isEmpty && originalPayeeId == null)) {
                                payeeChange = null;
                              } else if (pickedId != null) {
                                payeeChange = {'id': pickedId};
                              } else {
                                payeeChange = name.isEmpty
                                    ? {}
                                    : {'name': name};
                              }
                            });
                          },
                        ),
                      if (canRecategorize)
                        EntryChooser(
                          label: localized(context, 'Category'),
                          value: category,
                          options: {
                            null: localized(context, 'Uncategorized'),
                            if (snapshotAmount(row['amount']) > 0 ||
                                originalCategory ==
                                    'Category/__ImmediateIncome__' ||
                                originalCategory ==
                                    'Category/__DeferredIncome__') ...{
                              'Category/__ImmediateIncome__': localized(
                                context,
                                'Income for this month',
                              ),
                              'Category/__DeferredIncome__': localized(
                                context,
                                'Income for next month',
                              ),
                            },
                            for (final id in budget.categoryNames.keys)
                              if (!id.contains('/__'))
                                id: localizedCategory(
                                  context,
                                  budget,
                                  id,
                                  group: true,
                                ),
                          },
                          onChanged: (value) => update(() => category = value),
                        ),
                      TextFormField(
                        initialValue: memo,
                        decoration: InputDecoration(
                          labelText: localized(context, 'Memo'),
                        ),
                        onChanged: (value) => update(() => memo = value),
                      ),
                      TextFormField(
                        initialValue: check,
                        decoration: InputDecoration(
                          labelText: localized(context, 'Check number'),
                        ),
                        onChanged: (value) => update(() => check = value),
                      ),
                      DropdownButtonFormField<String>(
                        initialValue: flag,
                        decoration: InputDecoration(
                          labelText: localized(context, 'Flag'),
                        ),
                        items: [
                          const DropdownMenuItem(
                            value: null,
                            child: LocalizedText('No flag'),
                          ),
                          for (final color in {
                            ...transactionFlags,
                            ?originalFlag,
                          })
                            DropdownMenuItem(
                              value: color,
                              child: LocalizedText(color),
                            ),
                        ],
                        onChanged: (value) => update(() => flag = value),
                      ),
                      TextButton(
                        onPressed: submitting || !changed()
                            ? null
                            : () => choose('details'),
                        child: LocalizedText(
                          submitting
                              ? 'Syncing…'
                              : archiveName != null
                              ? 'Export edited ZIP'
                              : 'Save Changes',
                        ),
                      ),
                      if (!reconciled)
                        TextButton(
                          onPressed: () => choose('delete'),
                          child: LocalizedText(
                            cloud ? 'Remove' : 'Remove from ZIP copy',
                          ),
                        ),
                    ],
                  ),
                ),
              ),
              actions: [
                TextButton(
                  onPressed: submitting ? null : cancel,
                  child: const LocalizedText('Cancel'),
                ),
              ],
            ),
          ),
        );
        if (!registerPane || wide || compact) return dialog;
        return Stack(
          fit: StackFit.expand,
          children: [
            const ColoredBox(color: Colors.black54),
            dialog,
          ],
        );
      },
    ),
  );
  return selected;
}
