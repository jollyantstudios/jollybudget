import 'package:material_ui/material_ui.dart';

import 'appearance.dart';
import 'layout.dart';
import 'localizations.dart';
import 'budget.dart';

String scheduleFrequency(String? value) => switch (value) {
  null || '' => 'Frequency unavailable',
  'EveryOtherWeek' => 'Every other week',
  'TwiceAMonth' => 'Twice a month',
  'Every4Weeks' => 'Every 4 weeks',
  'EveryOtherMonth' => 'Every other month',
  'Every3Months' => 'Every 3 months',
  'Every4Months' => 'Every 4 months',
  'TwiceAYear' => 'Twice a year',
  'EveryOtherYear' => 'Every other year',
  _ => value,
};

List<Json> scheduledTransactions(Budget budget, {String? accountId}) {
  final scheduled = budget.source['scheduledTransactions'];
  if (scheduled is! List) return [];
  return scheduled.whereType<Json>().where((row) {
      final date = row['date'];
      return live(row) &&
          date is String &&
          DateTime.tryParse(date) != null &&
          (accountId == null || row['accountId'] == accountId);
    }).toList()
    ..sort((a, b) => (a['date'] as String).compareTo(b['date'] as String));
}

class ScheduledTransactionsPage extends StatefulWidget {
  const ScheduledTransactionsPage({
    super.key,
    required this.budget,
    required this.formatAmount,
    this.accountId,
    this.archiveEntryDate,
    this.cloud = false,
    this.archiveName,
  });

  final Budget budget;
  final String Function(int) formatAmount;
  final String? accountId;
  final String? archiveEntryDate;
  final bool cloud;
  final String? archiveName;

  @override
  State<ScheduledTransactionsPage> createState() =>
      _ScheduledTransactionsPageState();
}

class _ScheduledTransactionsPageState extends State<ScheduledTransactionsPage> {
  Json? selected;

  String _accountName(BuildContext context, Object? id) =>
      widget.budget.accounts[id]?['accountName'] as String? ??
      localized(context, 'Account');

  Widget _columns(List<Widget> children) => Row(
    children: [
      for (final (index, child) in children.indexed)
        Expanded(
          flex: index == 1 ? 3 : 2,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6),
            child: index == 4
                ? Align(alignment: AlignmentDirectional.centerEnd, child: child)
                : child,
          ),
        ),
    ],
  );

  String _title(BuildContext context, Json row) {
    final budget = widget.budget;
    final target =
        row['targetAccountId'] ??
        budget.sourcePayees[row['payeeId']]?['targetAccountId'];
    return target == null
        ? budget.payees[row['payeeId']] ??
              localized(context, 'Scheduled transaction')
        : localizedMessage(context, 'Transfer to {0}', [
            _accountName(context, target),
          ]);
  }

  List<Widget> _details(
    BuildContext context,
    Json row, {
    bool showSummary = false,
  }) {
    final budget = widget.budget;
    final category = row['categoryId'] as String?;
    return [
      if (showSummary)
        ListTile(
          title: Text(widget.formatAmount(snapshotAmount(row['amount']))),
          subtitle: Text(
            '${MaterialLocalizations.of(context).formatShortDate(DateTime.parse(row['date'] as String))} · '
            '${localized(context, scheduleFrequency(row['frequency'] as String?))}',
          ),
        ),
      ListTile(
        dense: true,
        title: Text(_accountName(context, row['accountId'])),
        subtitle: category == null
            ? null
            : Text(localizedCategory(context, budget, category)),
      ),
      if (row['memo'] case final String memo when memo.isNotEmpty)
        ListTile(dense: true, title: Text(memo)),
      for (final line in rows(row['subTransactions']).where(live))
        ListTile(
          dense: true,
          title: Text(
            localizedCategory(context, budget, line['categoryId'] as String?),
          ),
          trailing: Text(widget.formatAmount(snapshotAmount(line['amount']))),
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final ScheduledTransactionsPage(
      :budget,
      :accountId,
      :archiveEntryDate,
      :cloud,
      :formatAmount,
    ) = widget;
    final schedules = scheduledTransactions(budget, accountId: accountId);
    final today = archiveEntryDate;
    final hasDue =
        today != null &&
        schedules.any((row) => (row['date'] as String).compareTo(today) <= 0);
    final localizations = MaterialLocalizations.of(context);
    return Scaffold(
      appBar: AppBar(title: const LocalizedText('Scheduled transactions')),
      bottomNavigationBar: today == null
          ? null
          : SafeArea(
              minimum: const EdgeInsets.all(16),
              child: FilledButton(
                onPressed: hasDue
                    ? () => Navigator.pop(context, <String, dynamic>{
                        'action': 'enterScheduled',
                        'today': today,
                      })
                    : null,
                child: LocalizedText(
                  !hasDue
                      ? 'None due'
                      : cloud
                      ? 'Enter due transactions'
                      : 'Enter due transactions and export ZIP',
                ),
              ),
            ),
      body: SafeArea(
        child: schedules.isEmpty
            ? const Center(
                child: LocalizedText(
                  'No scheduled transactions in the latest snapshot.',
                ),
              )
            : LayoutBuilder(
                builder: (context, constraints) {
                  final tablet = constraints.maxWidth >= AppLayout.listTable;
                  final sideBySide =
                      constraints.maxWidth >= AppLayout.listWithDetail;
                  final detail = sideBySide && schedules.contains(selected)
                      ? selected
                      : null;
                  final contextTile = ListTile(
                    title: Text(
                      accountId == null
                          ? localized(context, 'All accounts')
                          : _accountName(context, accountId),
                    ),
                    subtitle: today == null
                        ? const LocalizedText(
                            'From the last desktop snapshot. Manage schedules in the desktop application.',
                          )
                        : Text(
                            localizedMessage(
                              context,
                              'The exported copy will include all occurrences due through {0}.',
                              [today],
                            ),
                          ),
                  );
                  final list = ListView.builder(
                    key: const PageStorageKey('scheduled-transactions'),
                    itemCount: schedules.length,
                    itemBuilder: (context, index) {
                      final row = schedules[index];
                      final title = _title(context, row);
                      final date = localizations.formatShortDate(
                        DateTime.parse(row['date'] as String),
                      );
                      final frequency = localized(
                        context,
                        scheduleFrequency(row['frequency'] as String?),
                      );
                      final amount = formatAmount(
                        snapshotAmount(row['amount']),
                      );
                      if (!tablet) {
                        return ExpansionTile(
                          title: Text(title),
                          subtitle: Text('$date · $frequency'),
                          trailing: Text(
                            amount,
                            style: TextStyle(
                              fontSize: 17,
                              fontWeight: FontWeight.w700,
                              color: BudgetAppearance.amount(
                                Theme.of(context).colorScheme,
                                snapshotAmount(row['amount']),
                              ),
                            ),
                          ),
                          children: _details(context, row),
                        );
                      }
                      final isSelected = identical(detail, row);
                      return Material(
                        color: isSelected
                            ? BudgetAppearance.selection(context)
                            : Colors.transparent,
                        child: Semantics(
                          selected: isSelected,
                          child: InkWell(
                            onTap: () {
                              if (sideBySide) {
                                setState(() => selected = row);
                                return;
                              }
                              showDialog<void>(
                                context: context,
                                builder: (context) => AlertDialog(
                                  title: Text(title),
                                  content: SingleChildScrollView(
                                    child: Column(
                                      mainAxisSize: MainAxisSize.min,
                                      children: _details(
                                        context,
                                        row,
                                        showSummary: true,
                                      ),
                                    ),
                                  ),
                                  actions: [
                                    TextButton(
                                      onPressed: () => Navigator.pop(context),
                                      child: const LocalizedText('Close'),
                                    ),
                                  ],
                                ),
                              );
                            },
                            child: ConstrainedBox(
                              constraints: const BoxConstraints(minHeight: 48),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(
                                  vertical: 8,
                                ),
                                child: _columns([
                                  Text(date),
                                  Text(title),
                                  Text(_accountName(context, row['accountId'])),
                                  Text(frequency),
                                  FittedBox(
                                    fit: BoxFit.scaleDown,
                                    child: Text(amount),
                                  ),
                                ]),
                              ),
                            ),
                          ),
                        ),
                      );
                    },
                  );
                  return Row(
                    children: [
                      Expanded(
                        child: Column(
                          children: [
                            if (widget.archiveName case final name?)
                              ListTile(title: Text(name)),
                            contextTile,
                            if (tablet)
                              Material(
                                color: Theme.of(context)
                                    .colorScheme
                                    .surfaceContainerHighest,
                                child: Padding(
                                  padding: const EdgeInsets.symmetric(
                                    vertical: 12,
                                  ),
                                  child: _columns(const [
                                    LocalizedText('Date'),
                                    LocalizedText('Payee'),
                                    LocalizedText('Account'),
                                    LocalizedText('Frequency'),
                                    LocalizedText('Amount'),
                                  ]),
                                ),
                              ),
                            Expanded(
                              key: const ValueKey('schedule-list'),
                              child: list,
                            ),
                          ],
                        ),
                      ),
                      if (detail != null) ...[
                        const VerticalDivider(width: 1),
                        SizedBox(
                          width: AppLayout.scheduleDetailPane,
                          child: ListView(
                            primary: false,
                            children: [
                              ListTile(
                                title: Text(_title(context, detail)),
                                trailing: CloseButton(
                                  onPressed: () =>
                                      setState(() => selected = null),
                                ),
                              ),
                              ..._details(context, detail, showSummary: true),
                            ],
                          ),
                        ),
                      ],
                    ],
                  );
                },
              ),
      ),
    );
  }
}
