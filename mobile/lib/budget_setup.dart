import 'dart:convert';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'budget.dart';
import 'help_page.dart';
import 'layout.dart';
import 'localizations.dart';
import 'settings_page.dart';

const budgetSetupActions = [
  (
    id: 'openLocal',
    icon: Icons.folder_open,
    label: 'Open a budget on this device',
  ),
  (id: 'wifi', icon: Icons.wifi, label: 'Sync with a computer over Wi-Fi'),
  (
    id: 'googleDriveImport',
    icon: Icons.cloud_outlined,
    label: 'Open from Google Drive',
  ),
  (
    id: 'yandexImport',
    icon: Icons.cloud_outlined,
    label: 'Open from Yandex Disk',
  ),
  (id: 'dropboxImport', icon: Icons.cloud_outlined, label: 'Open from Dropbox'),
  (
    id: 'icloudImport',
    icon: Icons.cloud_outlined,
    label: 'Open from iCloud Drive',
  ),
  (
    id: 'import',
    icon: Icons.folder_zip_outlined,
    label: 'Restore a budget from ZIP',
  ),
  (id: 'create', icon: Icons.add_circle_outline, label: 'Create a new budget'),
];

class BudgetSetup extends StatelessWidget {
  const BudgetSetup({
    super.key,
    required this.busy,
    required this.googleDrive,
    required this.dropbox,
    required this.icloud,
    this.yandex = false,
    required this.select,
  });

  final bool busy;
  final bool googleDrive;
  final bool dropbox;
  final bool icloud;
  final bool yandex;
  final ValueChanged<String> select;

  @override
  Widget build(BuildContext context) => Center(
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: AppLayout.dialogWidth),
      child: ListView(
        padding: const EdgeInsets.fromLTRB(16, 20, 16, 24),
        children: [
          Padding(
            padding: const EdgeInsetsDirectional.fromSTEB(12, 0, 12, 12),
            child: Text(
              localized(context, 'Set up your budget'),
              style: Theme.of(context).textTheme.headlineSmall,
            ),
          ),
          const AppLanguageTile(),
          const HelpTile(),
          if (busy) const LinearProgressIndicator(),
          for (final action in budgetSetupActions)
            if (switch (action.id) {
              'googleDriveImport' => googleDrive,
              'dropboxImport' => dropbox,
              'icloudImport' => icloud,
              'yandexImport' => yandex,
              _ => true,
            })
              ListTile(
                leading: Icon(action.icon),
                title: LocalizedText(action.label),
                trailing: Icon(
                  isRtlLanguage(context)
                      ? Icons.chevron_left
                      : Icons.chevron_right,
                ),
                onTap: busy ? null : () => select(action.id),
              ),
        ],
      ),
    ),
  );
}

Future<Budget> readLocalBudgetSnapshot(PlatformFile file) async {
  final bytes = <int>[];
  await for (final chunk in file.readAsByteStream()) {
    if (bytes.length + chunk.length > 64 * 1024 * 1024) {
      throw const FormatException('The budget file is larger than 64 MB.');
    }
    bytes.addAll(chunk);
  }
  return Budget.decode(utf8.decode(bytes));
}

Future<Budget> createLocalBudget(
  String accountName, {
  Locale? regionalLocale,
}) async {
  final categories = await rootBundle.loadString(
    'assets/new_budget_categories.json',
  );
  return Budget({
    if (regionalLocale != null)
      'budgetMetaData': {
        'currencyLocale': regionalLocale.toString(),
        'dateLocale': regionalLocale.toString(),
      },
    'accounts': [
      {
        'entityType': 'account',
        'entityId': 'Account/${PendingEntry.newId()}',
        'accountName': accountName.trim(),
        'onBudget': true,
        'accountType': 'Checking',
        'hidden': false,
        'closed': false,
      },
    ],
    'masterCategories': jsonDecode(categories),
    'payees': [],
    'transactions': [],
    'monthlyBudgets': [],
    'scheduledTransactions': [],
  });
}
