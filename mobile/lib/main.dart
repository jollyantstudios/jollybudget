// Flutter entry point and workspace coordinator. BudgetHome opens the active
// store and connects the budget screens, editor dialogs, and sync lifecycle.
// See budget.dart for persisted state, budget_archive.dart for ZIP I/O, and
// sync/cloud_sync.dart for the native package mirror protocol.

import 'dart:async';
import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/foundation.dart' show mapEquals;
import 'package:flutter/services.dart'
    show
        Clipboard,
        ClipboardData,
        MethodChannel,
        PlatformException,
        SystemUiOverlayStyle;
import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';
import 'package:uuid/uuid.dart';

import 'layout.dart';
import 'money_format.dart';
import 'phone_style.dart';
import 'localizations.dart';
import 'allocation_editor.dart';
import 'appearance.dart';
import 'app_lock.dart';
import 'budget.dart';
import 'budget_archive.dart';
import 'budget_setup.dart';
import 'budget_table.dart';
import 'dropbox_dialog.dart';
import 'sync/cloud_provider.dart';
import 'sync/drive_import.dart';
import 'sync/icloud_provider.dart';
import 'sync/yandex_disk.dart';
import 'dropbox_sync.dart';
import 'sync/cloud_sync.dart';
import 'sync/cloud_backup.dart';
import 'sync/cloud_preferences.dart';
import 'entry_dialog.dart';
import 'nearby_payees.dart';
import 'register_columns.dart';
import 'table_keyboard_navigation.dart';
import 'saved_budgets.dart';
import 'settings_page.dart';
import 'scheduled_transactions.dart';
import 'transaction_archive_editor.dart';
import 'wifi_sync.dart';
import 'wifi_pairing_scanner.dart';

void main() => runApp(const JollyBudgetApp());

class JollyBudgetApp extends StatefulWidget {
  const JollyBudgetApp({super.key});

  @override
  State<JollyBudgetApp> createState() => _JollyBudgetAppState();
}

class _JollyBudgetAppState extends State<JollyBudgetApp> {
  Locale? locale;
  bool languageChanged = false;
  BudgetAppearance appearance = BudgetAppearance.blue;
  bool appearanceChanged = false;
  ThemeMode themeMode = ThemeMode.system;
  bool themeModeChanged = false;

  Future<File> _preferenceFile(String key) async =>
      File('${(await getApplicationSupportDirectory()).path}/$key');

  @override
  void initState() {
    super.initState();
    unawaited(_loadLanguage());
    unawaited(_loadAppearance());
    unawaited(_loadThemeMode());
  }

  Future<void> _loadLanguage() async {
    try {
      final code = await (await _preferenceFile('language')).readAsString();
      if (!mounted || languageChanged) return;
      for (final option in BudgetLocalizations.supportedLocales) {
        if (BudgetLocalizations.languageKey(option) == code.trim()) {
          setState(() => locale = option);
          break;
        }
      }
    } on FileSystemException {
      // Without a saved preference, MaterialApp follows the device.
    }
  }

  Future<void> _setLanguage(Locale? value) async {
    setState(() {
      languageChanged = true;
      locale = value;
    });
    final file = await _preferenceFile('language');
    await file.parent.create(recursive: true);
    await file.writeAsString(
      value == null ? 'system' : BudgetLocalizations.languageKey(value),
      flush: true,
    );
  }

  Future<void> _loadAppearance() async {
    try {
      final value = await (await _preferenceFile('appearance')).readAsString();
      if (mounted && !appearanceChanged) {
        setState(() => appearance = BudgetAppearance.fromSaved(value));
      }
    } on FileSystemException {
      // Use the default when the preference has not been saved yet.
    }
  }

  Future<void> _setAppearance(BudgetAppearance value) async {
    if (!mounted) return;
    setState(() {
      appearanceChanged = true;
      appearance = value;
    });
    final file = await _preferenceFile('appearance');
    await file.parent.create(recursive: true);
    await file.writeAsString(value.value, flush: true);
  }

  Future<void> _loadThemeMode() async {
    try {
      final value = await (await _preferenceFile('theme')).readAsString();
      final saved = ThemeMode.values.where((mode) => mode.name == value.trim());
      if (mounted && !themeModeChanged && saved.isNotEmpty) {
        setState(() => themeMode = saved.first);
      }
    } on FileSystemException {
      // Without a saved preference, follow the device's light or dark setting.
    }
  }

  Future<void> _setThemeMode(ThemeMode value) async {
    if (!mounted) return;
    setState(() {
      themeModeChanged = true;
      themeMode = value;
    });
    final file = await _preferenceFile('theme');
    await file.parent.create(recursive: true);
    await file.writeAsString(value.name, flush: true);
  }

  @override
  Widget build(BuildContext context) => AppPreferences(
    onChanged: _setLanguage,
    languageOverride: locale,
    appearance: appearance,
    onAppearanceChanged: _setAppearance,
    themeMode: themeMode,
    onThemeModeChanged: _setThemeMode,
    child: MaterialApp(
      title: budgetBrandName,
      debugShowCheckedModeBanner: false,
      locale: locale,
      localeListResolutionCallback: BudgetLocalizations.resolveDeviceLocale,
      supportedLocales: BudgetLocalizations.supportedLocales,
      localizationsDelegates: const [
        BudgetLocalizations.delegate,
        ...GlobalMaterialLocalizations.delegates,
      ],
      theme: appearance.buildTheme(),
      darkTheme: appearance.buildTheme(brightness: Brightness.dark),
      themeMode: themeMode,
      builder: (context, navigator) => AppLock(child: navigator!),
      home: const BudgetHome(),
    ),
  );
}

enum _RegisterFilter {
  all('All transactions'),
  approval('Needs approval'),
  pending('Pending sync');

  const _RegisterFilter(this.label);
  final String label;
}

enum _RegisterDateRange {
  all('All Dates'),
  thisMonth('This Month'),
  lastMonth('Last Month'),
  lastThreeMonths('Latest 3 Months'),
  thisYear('This Year');

  const _RegisterDateRange(this.label);
  final String label;

  (String, String)? bounds(DateTime today) {
    final year = today.year;
    final month = today.month;
    final range = switch (this) {
      all => null,
      thisMonth => (DateTime(year, month), DateTime(year, month + 1)),
      lastMonth => (DateTime(year, month - 1), DateTime(year, month)),
      lastThreeMonths => (DateTime(year, month - 2), DateTime(year, month + 1)),
      thisYear => (DateTime(year), DateTime(year + 1)),
    };
    return range == null ? null : (dateKey(range.$1), dateKey(range.$2));
  }
}

class BudgetHome extends StatefulWidget {
  const BudgetHome({super.key});

  @override
  State<BudgetHome> createState() => _BudgetHomeState();
}

typedef _RegisterRow = ({
  String date,
  String title,
  String account,
  Json? transaction,
  int amount,
  PendingEntry? pending,
});

typedef _BudgetWorkspace = ({
  int tab,
  String? account,
  DateTime month,
  String search,
  _RegisterFilter filter,
  _RegisterDateRange dates,
  bool hideReconciled,
  bool newestFirst,
});

class _BudgetHomeState extends State<BudgetHome> with WidgetsBindingObserver {
  BudgetStore? store;
  SavedBudgets? savedBudgets;
  PayeeLocationStore? locations;
  LegacySyncServer? server;
  Timer? syncDeadline;
  Timer? _dropboxRetry;
  HttpClient? _dropboxWaitClient;
  ({BudgetStore store, DropboxSession session})? _dropboxWatch;
  DateTime? _dropboxWaitAfter;
  DropboxSession? dropboxSession;
  ({String folderId, String value})? dropboxCursor;
  bool foreground = true;

  // Automatic sync of the linked budget, for every provider but Dropbox, which
  // has its own change listener.
  static const _cloudEvery = Duration(minutes: 1);
  static const _cloudAfterEntry = Duration(seconds: 3);
  Timer? _cloudTimer;
  DateTime? _cloudTimerDue;
  DateTime _cloudDue = DateTime.now();
  Future<void>? _cloudRun;
  BudgetStore? _cloudStore;
  List<PendingEntry>? _cloudPending;
  DateTime? _cloudSyncedAt;
  bool _cloudFailed = false;
  bool backingUp = false;
  final _backupAttempts = <CloudService, Object>{};
  bool dropboxBusy = false;
  String? missingDropboxFolder;
  bool startingSync = false;
  bool saving = false;
  bool syncActive = false;
  String status = '';
  String? loadError;
  int tab = 0;
  bool tabletSidebarCollapsed = false;
  (String?, String)? selectedBudgetCategory;
  (String?, String)? selectedRegisterTransaction;
  final collapsedBudgetGroups = <(String?, String)>{};
  DateTime month = DateTime.now();
  String? account;
  ({
    Budget budget,
    List<PendingEntry> pending,
    String? account,
    bool newestFirst,
    Locale locale,
  })?
  cachedRegisterKey;
  late List<_RegisterRow> cachedRegisterRows;
  final registerSearch = TextEditingController();
  final budgetWorkspaces = <String, _BudgetWorkspace>{};
  _RegisterFilter registerFilter = _RegisterFilter.all;
  _RegisterDateRange registerDates = _RegisterDateRange.all;
  bool hideReconciled = false;

  /// Whether the phone shows the search field and filters above the register.
  bool registerToolsOpen = false;
  bool get _showRegisterTools =>
      registerToolsOpen ||
      hideReconciled ||
      registerSearch.text.isNotEmpty ||
      registerDates != _RegisterDateRange.all ||
      registerFilter == _RegisterFilter.pending;
  bool newestTransactionsFirst = true;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final directory = await getApplicationSupportDirectory();
      await directory.create(recursive: true);
      final catalog = SavedBudgets(directory);
      await catalog.load();
      final loaded = await catalog.open(catalog.activeId);
      if (mounted) {
        setState(() {
          savedBudgets = catalog;
          store = loaded;
          locations = catalog.locations;
        });
      }
    } catch (_) {
      if (mounted) {
        setState(() => loadError = 'The saved budget could not be opened.');
      }
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    foreground = state == AppLifecycleState.resumed;
    _updateDropboxWatch();
    if (foreground) {
      _backupAttempts.clear();
      _scheduleCloudBackup();
      _cloudDue = DateTime.now();
      _scheduleCloudSync();
    }
    if (state == AppLifecycleState.paused ||
        state == AppLifecycleState.detached) {
      unawaited(_stopSync());
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _cloudTimer?.cancel();
    _dropboxRetry?.cancel();
    _dropboxWaitClient?.close(force: true);
    _clearYandexSession();
    registerSearch.dispose();
    syncDeadline?.cancel();
    unawaited(server?.close());
    super.dispose();
  }

  void _status(String message) {
    if (mounted) setState(() => status = message);
  }

  Future<void> _stopSync() async {
    syncDeadline?.cancel();
    final current = server;
    if (current == null) return;
    await current.close();
    if (mounted && identical(server, current)) {
      setState(() => server = null);
    }
  }

  Future<void> _scanDesktopPairing() async {
    final current = store;
    if (current == null || saving || startingSync || server != null) return;
    if (current.sent.isNotEmpty) {
      _budgetError(
        'Review sent transactions before starting another Wi-Fi sync.',
      );
      return;
    }
    final code = await Navigator.of(context).push<WifiPairingCode>(
      MaterialPageRoute(builder: (_) => const WifiPairingScanner()),
    );
    if (code == null ||
        !mounted ||
        !identical(store, current) ||
        saving ||
        startingSync ||
        server != null ||
        current.sent.isNotEmpty) {
      return;
    }
    setState(() => saving = true);
    try {
      final snapshot = await code.exchange(current);
      if (!mounted || !identical(store, current)) return;
      setState(() {
        if (!snapshot.accounts.containsKey(account)) account = null;
        tab = 0;
      });
      _budgetError('Desktop budget received.');
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError(
        'Could not connect to Jolly Budget on your computer. Check Wi-Fi and scan a new code.',
      );
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  Future<void> _startSync() async {
    if (startingSync || server != null || saving) return;
    if (store!.unsent.isNotEmpty) {
      final proceed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const LocalizedText('Send queued transactions?'),
          content: Text(
            localizedMessage(
              context,
              'In YNAB 4, open “{0}” before syncing. The legacy desktop client requests your queued transactions before uploading its snapshot.',
              [savedBudgets!.activeName],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const LocalizedText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const LocalizedText('Start pairing'),
            ),
          ],
        ),
      );
      if (proceed != true || !mounted) return;
    }
    setState(() {
      startingSync = true;
      status = '';
    });
    try {
      final interfaces = await NetworkInterface.list(
        type: InternetAddressType.IPv4,
      );
      final addresses = [
        for (final interface in interfaces)
          for (final address in interface.addresses)
            if (!address.isLoopback && !address.isLinkLocal) address,
      ];
      if (addresses.isEmpty) {
        _status('Connect this phone to Wi-Fi first.');
        return;
      }
      if (!mounted) return;
      final address = addresses.length == 1
          ? addresses.single
          : await showDialog<InternetAddress>(
              context: context,
              builder: (context) => SimpleDialog(
                title: const LocalizedText('Choose the phone’s Wi-Fi address'),
                children: [
                  for (final address in addresses)
                    SimpleDialogOption(
                      onPressed: () => Navigator.pop(context, address),
                      child: Text(address.address),
                    ),
                ],
              ),
            );
      if (address == null || !mounted) return;
      final data = store!;
      final next = await LegacySyncServer.start(
        address: address,
        peerStore: data,
        export: () async {
          final entries = data.unsent;
          final xml = transactionExport(data.budget, entries);
          final offered = entries.map((entry) => entry.id).toSet();
          // Hold the offered batch before sending so an interrupted exchange
          // can be resolved without silently exporting it twice.
          await data.commit(data.budget, data.pending, {
            ...data.sent,
            ...offered,
          });
          return xml;
        },
        import: (snapshot) async {
          await data.install(snapshot);
          if (mounted && identical(store, data)) {
            setState(() {
              if (!snapshot.accounts.containsKey(account)) account = null;
            });
          }
        },
        onStatus: _status,
      );
      if (!mounted) {
        await next.close();
        return;
      }
      setState(() {
        server = next;
        syncActive = true;
        tab = 2;
      });
      syncDeadline = Timer(const Duration(minutes: 5), () {
        _status('Pairing session ended.');
        unawaited(_stopSync());
      });
    } on SocketException {
      if (mounted) {
        _status(
          localizedMessage(context, 'Could not listen on Wi-Fi port {0}.', [
            '$legacyPort',
          ]),
        );
      }
    } finally {
      if (mounted) setState(() => startingSync = false);
    }
  }

  /// Asks, then drops an entry that has not been synced yet.
  Future<bool> _removeQueued(PendingEntry entry) async {
    final data = store;
    final remove = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const LocalizedText('Remove queued transaction?'),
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
    // It may have been sent, or the budget closed, while the question was up.
    if (remove != true ||
        !mounted ||
        data == null ||
        !identical(store, data) ||
        startingSync ||
        !data.pending.any((row) => row.id == entry.id) ||
        data.sent.contains(entry.id)) {
      return false;
    }
    return _changeQueue(
      data.pending.where((row) => row.id != entry.id).toList(),
      data.sent,
    );
  }

  Future<void> _saveEntry({PendingEntry? original, String? category}) async {
    final data = store!;
    final budget = data.budget!;
    await showDialog<PendingEntry>(
      context: context,
      barrierDismissible: false,
      // On a phone the form is a page, with a bar behind the status icons.
      useSafeArea: MediaQuery.sizeOf(context).width >= AppLayout.mediumWindow,
      builder: (context) => EntryDialog(
        budget: budget,
        pending: data.pending,
        initial: original,
        account: account,
        category: category,
        locations: locations!,
        remove: original == null ? null : () => _removeQueued(original),
        submit: (entry) {
          if (!mounted ||
              !identical(store, data) ||
              startingSync ||
              data.budget?.accounts.containsKey(entry.account) != true ||
              (entry.targetAccount != null &&
                  data.budget?.accounts.containsKey(entry.targetAccount) !=
                      true) ||
              (original != null &&
                  (!data.pending.contains(original) ||
                      data.sent.contains(entry.id)))) {
            return Future.value(false);
          }
          return _changeQueue(
            [...data.pending.where((row) => row.id != entry.id), entry],
            data.sent,
            reportFailure: false,
          );
        },
      ),
    );
  }

  Future<bool> _changeQueue(
    List<PendingEntry> next,
    Set<String> sent, {
    bool reportFailure = true,
  }) async {
    if (saving || server != null) return false;
    setState(() => saving = true);
    try {
      await store!.commit(store!.budget, next, sent);
      return true;
    } catch (_) {
      if (mounted && reportFailure) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: LocalizedText('Could not save the transaction queue.'),
          ),
        );
      }
      return false;
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  Future<void> _resolveBatch() async {
    final data = store!;
    final action = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: const LocalizedText('Check the desktop register'),
        content: const LocalizedText(
          'If none of the sent transactions arrived, queue them again. '
          'If all of them arrived and the latest snapshot already shows them, '
          'clear the sent batch. Otherwise leave it pending.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const LocalizedText('Close'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, 'clear'),
            child: const LocalizedText('Clear sent batch'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, 'retry'),
            child: const LocalizedText('Queue again'),
          ),
        ],
      ),
    );
    if (!mounted) return;
    if (action == 'retry') await _changeQueue(data.pending, {});
    if (action == 'clear') await _changeQueue(data.unsent, {});
  }

  @override
  Widget build(BuildContext context) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _updateDropboxWatch();
        _scheduleCloudBackup();
        _scheduleCloudSync();
      }
    });
    final data = store;
    final budget = data?.budget;
    final editing =
        budget != null &&
        budget.accounts.values.any((row) => row['hidden'] != true) &&
        !saving &&
        !startingSync &&
        server == null;
    final showBudgetMonth = tab == 0 && budget != null;
    final appBarForeground =
        Theme.of(context).appBarTheme.foregroundColor ??
        Theme.of(context).colorScheme.onSurface;
    final width = MediaQuery.sizeOf(context).width;
    final showSidebar =
        width >= AppLayout.expandedWindow && !tabletSidebarCollapsed;
    final showRail = width >= AppLayout.mediumWindow && !showSidebar;
    final content = loadError != null
        ? Center(child: LocalizedText(loadError!))
        : data == null
        ? const Center(child: CircularProgressIndicator())
        : switch (tab) {
            0 => budget == null ? _welcome() : _budget(budget, data.pending),
            1 => budget == null ? _welcome() : _register(budget, data),
            _ => _sync(data),
          };
    return Scaffold(
      appBar: AppBar(
        leading: showSidebar
            ? IconButton(
                tooltip: MaterialLocalizations.of(context).closeButtonTooltip,
                icon: const Icon(Icons.menu_open),
                onPressed: () => setState(() => tabletSidebarCollapsed = true),
              )
            : width >= AppLayout.expandedWindow
            ? IconButton(
                tooltip: MaterialLocalizations.of(context).openAppDrawerTooltip,
                icon: const Icon(Icons.menu),
                onPressed: () => setState(() => tabletSidebarCollapsed = false),
              )
            : null,
        titleSpacing: showBudgetMonth ? 0 : null,
        title: showBudgetMonth
            ? TextButton(
                style: TextButton.styleFrom(
                  foregroundColor: appBarForeground,
                  textStyle: Theme.of(context).textTheme.titleLarge,
                ),
                onPressed: _chooseBudgetMonth,
                child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(
                    MaterialLocalizations.of(context).formatMonthYear(month),
                    maxLines: 1,
                  ),
                ),
              )
            : Text(switch (tab) {
                0 => budgetBrandName,
                1 =>
                  budget?.accounts[account]?['accountName'] as String? ??
                      localized(context, 'All accounts'),
                _ => localized(context, 'Wi-Fi Sync'),
              }),
        actions: [
          if (width >= AppLayout.mediumWindow && tab == 0 && editing)
            IconButton(
              tooltip: localized(context, 'Add a new transaction'),
              onPressed: _saveEntry,
              icon: const Icon(Icons.add),
            ),
          if (showBudgetMonth) ...[
            for (final step in [-1, 1])
              IconButton(
                tooltip: localized(
                  context,
                  step < 0 ? 'Previous month' : 'Next month',
                ),
                icon: Icon(
                  (step < 0) != isRtlLanguage(context)
                      ? Icons.chevron_left
                      : Icons.chevron_right,
                ),
                onPressed: () => setState(
                  () => month = DateTime(month.year, month.month + step),
                ),
              ),
          ],
          if (data != null && _canEditCloud(data) && (tab == 0 || tab == 1))
            PopupMenuButton<String>(
              tooltip: localized(context, 'Edit synced budget'),
              onSelected: _editCloudBudget,
              itemBuilder: (_) => const [
                PopupMenuItem(
                  value: 'allocation',
                  child: LocalizedText('Edit budget'),
                ),
                PopupMenuItem(
                  value: 'editTransactions',
                  child: LocalizedText('Edit Transactions'),
                ),
                PopupMenuItem(
                  value: 'enterScheduled',
                  child: LocalizedText('Enter due transactions'),
                ),
              ],
            ),
          if (tab == 1 && budget != null && width < AppLayout.mediumWindow)
            IconButton(
              tooltip: localized(context, 'Search transactions'),
              isSelected: _showRegisterTools,
              icon: const Icon(Icons.search),
              selectedIcon: const Icon(Icons.search_off),
              onPressed: () => setState(() {
                if (_showRegisterTools) {
                  // Put away, the tools must not go on hiding transactions.
                  registerSearch.clear();
                  registerDates = _RegisterDateRange.all;
                  hideReconciled = false;
                  registerFilter = _RegisterFilter.all;
                  registerToolsOpen = false;
                } else {
                  registerToolsOpen = true;
                }
              }),
            ),
          if (tab == 1 && budget != null)
            IconButton(
              tooltip: localized(context, 'Scheduled transactions'),
              icon: const Icon(Icons.event_repeat),
              onPressed: () => _openSchedules(budget, accountId: account),
            ),
        ],
      ),
      drawer: showSidebar ? null : _navigationDrawer(budget),
      body: SafeArea(
        child: Row(
          children: [
            if (showSidebar)
              SizedBox(
                width: width >= AppLayout.largeWindow
                    ? AppLayout.wideSidebar
                    : AppLayout.sidebar,
                child: _navigationDrawer(budget, embedded: true),
              ),
            if (showRail)
              NavigationRail(
                scrollable: true,
                selectedIndex: tab,
                onDestinationSelected: _navigate,
                destinations: const [
                  NavigationRailDestination(
                    icon: Icon(Icons.pie_chart_outline),
                    label: LocalizedText('Budget'),
                  ),
                  NavigationRailDestination(
                    icon: Icon(Icons.account_balance_outlined),
                    label: LocalizedText('All Accounts'),
                  ),
                  NavigationRailDestination(
                    icon: Icon(Icons.sync),
                    label: LocalizedText('Wi-Fi Sync'),
                  ),
                ],
                trailing: width < AppLayout.expandedWindow
                    ? null
                    : Builder(
                        builder: (context) => IconButton(
                          tooltip: MaterialLocalizations.of(context)
                              .openAppDrawerTooltip,
                          icon: const Icon(Icons.menu),
                          onPressed: () => Scaffold.of(context).openDrawer(),
                        ),
                      ),
              ),
            if (showRail || showSidebar) const VerticalDivider(width: 1),
            Expanded(key: const ValueKey('budget-workspace'), child: content),
          ],
        ),
      ),
      floatingActionButtonLocation: width < AppLayout.mediumWindow
          ? FloatingActionButtonLocation.centerFloat
          : null,
      floatingActionButton: !editing || tab > 1
          ? null
          : width < AppLayout.mediumWindow
          ? SizedBox(
              width: width - 16,
              child: WideActionButton(
                icon: Icons.add_circle_outline,
                label: 'Add a new transaction',
                onPressed: _saveEntry,
              ),
            )
          : tab == 1
          ? FloatingActionButton.extended(
              onPressed: _saveEntry,
              icon: const Icon(Icons.add),
              label: const LocalizedText('Transaction'),
            )
          : null,
    );
  }

  void _navigate(int next, [String? selectedAccount]) {
    setState(() {
      if (next != tab || account != selectedAccount) {
        registerSearch.clear();
        registerFilter = _RegisterFilter.all;
        registerDates = _RegisterDateRange.all;
        hideReconciled = false;
      }
      tab = next;
      if (next == 1) account = selectedAccount;
    });
  }

  void _rememberBudgetWorkspace(String id) {
    budgetWorkspaces[id] = (
      tab: tab,
      account: account,
      month: month,
      search: registerSearch.text,
      filter: registerFilter,
      dates: registerDates,
      hideReconciled: hideReconciled,
      newestFirst: newestTransactionsFirst,
    );
  }

  // Workspace preferences are scoped to each saved slot. Restore the account
  // selection only if it still exists in the newly loaded snapshot.
  void _activateBudget(SavedBudgets catalog, BudgetStore next) {
    final workspace = budgetWorkspaces[catalog.activeId];
    setState(() {
      store = next;
      locations = catalog.locations;
      final previousAccount = workspace?.account;
      account = next.budget?.accounts.containsKey(previousAccount) == true
          ? previousAccount
          : null;
      registerSearch.text = workspace?.search ?? '';
      registerFilter = workspace?.filter ?? _RegisterFilter.all;
      registerDates = workspace?.dates ?? _RegisterDateRange.all;
      hideReconciled = workspace?.hideReconciled ?? false;
      newestTransactionsFirst =
          workspace?.newestFirst ?? newestTransactionsFirst;
      month = workspace?.month ?? DateTime.now();
      status = '';
      syncActive = false;
      tab = next.budget == null ? 2 : workspace?.tab ?? 0;
    });
  }

  Future<void> _chooseBudget() async {
    final catalog = savedBudgets!;
    List<Widget> options(BuildContext context) => [
      for (final entry in catalog.entries)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'switch', id: entry.id)),
          child: Text(
            entry.id == catalog.activeId
                ? localizedMessage(context, '{0} (active)', [
                    localizedBudgetName(context, entry.name),
                  ])
                : localizedBudgetName(context, entry.name),
          ),
        ),
      SimpleDialogOption(
        onPressed: () => Navigator.pop(context, (action: 'add', id: null)),
        child: const LocalizedText('Add budget'),
      ),
      if (store?.budget != null) ...[
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'saveVersion', id: null)),
          child: const LocalizedText('Save a Version'),
        ),
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'versions', id: null)),
          child: const LocalizedText('Load Another Version'),
        ),
      ],
      if (CloudService.googleDrive.available)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'googleDriveImport', id: null)),
          child: const LocalizedText('Import from Google Drive'),
        ),
      if (CloudService.googleDrive.available && store?.googleDrive != null)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'googleDriveSync', id: null)),
          child: const LocalizedText('Sync Google Drive now'),
        ),
      if (CloudService.yandexDisk.available)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'yandexImport', id: null)),
          child: const LocalizedText('Open from Yandex Disk'),
        ),
      if (store?.cloud?.provider == CloudService.yandexDisk.id)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'yandexSync', id: null)),
          child: const LocalizedText('Sync Yandex Disk now'),
        ),
      if (Platform.isIOS)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'icloudImport', id: null)),
          child: const LocalizedText('Import from iCloud Drive'),
        ),
      if (Platform.isIOS && store?.icloud != null)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'icloudSync', id: null)),
          child: const LocalizedText('Sync iCloud Drive now'),
        ),
      if (Platform.isAndroid || Platform.isIOS) ...[
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'dropboxImport', id: null)),
          child: const LocalizedText('Import from Dropbox'),
        ),
        if (store?.dropbox != null)
          SimpleDialogOption(
            onPressed: () =>
                Navigator.pop(context, (action: 'dropboxRefresh', id: null)),
            child: const LocalizedText('Refresh from Dropbox'),
          ),
        if (store?.dropbox != null && (store?.sent.isEmpty ?? false))
          SimpleDialogOption(
            onPressed: () =>
                Navigator.pop(context, (action: 'dropboxSend', id: null)),
            child: const LocalizedText('Sync Dropbox now'),
          ),
        if (dropboxSession != null)
          SimpleDialogOption(
            onPressed: () =>
                Navigator.pop(context, (action: 'dropboxDisconnect', id: null)),
            child: const LocalizedText('Disconnect Dropbox for this session'),
          ),
      ],
      if (Platform.isAndroid || Platform.isIOS)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'restoreCloud', id: null)),
          child: const LocalizedText('Restore cloud recovery file'),
        ),
      if (Platform.isAndroid || Platform.isIOS)
        SimpleDialogOption(
          onPressed: () => Navigator.pop(context, (action: 'import', id: null)),
          child: const LocalizedText('Import budget ZIP'),
        ),
      if (Platform.isAndroid || Platform.isIOS)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'editArchive', id: null)),
          child: const LocalizedText('Edit budget ZIP'),
        ),
      if (Platform.isAndroid || Platform.isIOS)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'editTransactions', id: null)),
          child: const LocalizedText('Edit transactions in ZIP'),
        ),
      if (Platform.isAndroid || Platform.isIOS)
        SimpleDialogOption(
          onPressed: () =>
              Navigator.pop(context, (action: 'enterScheduled', id: null)),
          child: const LocalizedText('Enter scheduled transactions in ZIP'),
        ),
      SimpleDialogOption(
        onPressed: () => Navigator.pop(context, (action: 'rename', id: null)),
        child: const LocalizedText('Rename active budget'),
      ),
    ];

    final ({String action, String? id})? selection;
    if (MediaQuery.sizeOf(context).width >= AppLayout.mediumWindow) {
      selection = await Navigator.of(context)
          .push<({String action, String? id})>(
            MaterialPageRoute(
              builder: (context) => Scaffold(
                appBar: AppBar(title: const LocalizedText('Saved budgets')),
                body: SafeArea(
                  child: Center(
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxWidth: AppLayout.readableWidth,
                      ),
                      child: ListView(children: options(context)),
                    ),
                  ),
                ),
              ),
            ),
          );
    } else {
      selection = await showDialog<({String action, String? id})>(
        context: context,
        builder: (context) => SimpleDialog(
          title: const LocalizedText('Saved budgets'),
          children: options(context),
        ),
      );
    }
    if (selection != null) await _handleBudgetAction(selection);
  }

  Future<void> _handleBudgetAction(
    ({String action, String? id}) selection,
  ) async {
    final catalog = savedBudgets!;
    if (!mounted || server != null || startingSync || saving) {
      return;
    }
    if (selection.action == 'saveVersion') {
      final current = store;
      if (current?.budget == null) return;
      setState(() => saving = true);
      try {
        await catalog.saveVersion(current!, DateTime.now());
        if (mounted) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(content: LocalizedText('Version saved.')),
          );
        }
      } catch (_) {
        _budgetError('Could not open or save that budget.');
      } finally {
        if (mounted) setState(() => saving = false);
      }
      return;
    }
    if (selection.action == 'versions') {
      String? version;
      try {
        final versions = await catalog.versions();
        if (!mounted) return;
        version = await showDialog<String>(
          context: context,
          builder: (context) {
            final locale = MaterialLocalizations.of(context);
            return SimpleDialog(
              title: const LocalizedText('Load Another Version'),
              children: [
                if (versions.isEmpty)
                  const Padding(
                    padding: EdgeInsets.all(16),
                    child: LocalizedText('There are no backups available yet'),
                  ),
                for (final version in versions)
                  SimpleDialogOption(
                    onPressed: () => Navigator.pop(context, version.id),
                    child: Text(
                      '${locale.formatCompactDate(version.date)} · '
                      '${locale.formatTimeOfDay(TimeOfDay.fromDateTime(version.date), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context))}',
                    ),
                  ),
              ],
            );
          },
        );
      } catch (_) {
        _budgetError('Could not open or save that budget.');
      }
      if (version != null && mounted) {
        await _handleBudgetAction((action: 'restoreVersion', id: version));
      }
      return;
    }
    if (selection.action == 'wifi') {
      setState(() => tab = 2);
      return;
    }
    if (selection.action == 'openLocal') {
      await _openLocalBudget();
      return;
    }
    if (selection.action == 'yandexImport') {
      await _importYandexDisk();
      return;
    }
    if (selection.action == 'yandexSync') {
      await _syncNow(CloudService.yandexDisk);
      return;
    }
    if (selection.action == 'googleDriveSync') {
      await _syncGoogleDrive();
      return;
    }
    if (selection.action == 'googleDriveImport') {
      await _importGoogleDrive();
      return;
    }
    if (selection.action == 'icloudSync') {
      await _syncICloud();
      return;
    }
    if (selection.action == 'icloudImport') {
      await _importICloud();
      return;
    }
    if (selection.action == 'dropboxDisconnect') {
      setState(() {
        dropboxSession = null;
        dropboxCursor = null;
        missingDropboxFolder = null;
      });
      return;
    }
    if (selection.action == 'dropboxSend') {
      await _pullDropbox(refresh: true, send: true);
      return;
    }
    if (selection.action == 'dropboxImport' ||
        selection.action == 'dropboxRefresh') {
      await _pullDropbox(refresh: selection.action == 'dropboxRefresh');
      return;
    }
    if (selection.action == 'editArchive' ||
        selection.action == 'editTransactions' ||
        selection.action == 'enterScheduled') {
      await _editArchive(selection.action);
      return;
    }
    PlatformFile? archive;
    CloudBackup? recovery;
    if (selection.action == 'restoreVersion') {
      try {
        recovery = await catalog.readVersion(selection.id!);
      } catch (_) {
        _budgetError('Could not open or save that budget.');
        return;
      }
      if (!mounted) return;
    }
    if (['import', 'restoreCloud', 'openSnapshot'].contains(selection.action)) {
      try {
        final restoringZip = selection.action == 'import';
        archive = await FilePicker.pickFile(
          type: restoringZip ? FileType.custom : FileType.any,
          allowedExtensions: restoringZip ? const ['zip'] : null,
        );
        if (selection.action == 'restoreCloud' && archive?.path != null) {
          recovery = await readCloudBackup(archive!.path!);
        }
      } catch (_) {
        _budgetError('Could not select a budget archive.');
        return;
      }
      if (archive == null ||
          !mounted ||
          (selection.action == 'restoreCloud' && recovery == null)) {
        return;
      }
    }
    var firstAccount = '';
    final String? name;
    if (selection.action != 'switch') {
      name = await showDialog<String>(
        context: context,
        builder: (context) {
          var draft = selection.action == 'rename'
              ? catalog.activeName
              : recovery != null
              ? '${recovery.name} (recovered)'
              : archive?.name.replaceFirst(
                      RegExp(r'\.(zip|json|yfull)$', caseSensitive: false),
                      '',
                    ) ??
                    '';
          final creating = selection.action == 'create';
          final form = GlobalKey<FormState>();
          return AlertDialog(
            title: LocalizedText(switch (selection.action) {
              'create' => 'Create a new budget',
              'rename' => 'Rename budget',
              'import' => 'Restore a budget from ZIP',
              'openSnapshot' => 'Open a budget on this device',
              'restoreVersion' => 'Open as a copy',
              _ => 'Add budget',
            }),
            content: SingleChildScrollView(
              child: Form(
                key: form,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    TextFormField(
                      autofocus: true,
                      initialValue: draft,
                      decoration: InputDecoration(
                        labelText: localized(context, 'Budget name'),
                      ),
                      validator: (value) => (value ?? '').trim().isEmpty
                          ? localized(context, 'Enter a budget name.')
                          : null,
                      onChanged: (value) => draft = value,
                    ),
                    if (creating)
                      TextFormField(
                        decoration: InputDecoration(
                          labelText: localized(context, 'First account name'),
                        ),
                        validator: (value) => (value ?? '').trim().isEmpty
                            ? localized(
                                context,
                                'Enter a name for your first account.',
                              )
                            : null,
                        onChanged: (value) => firstAccount = value,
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
                  if (form.currentState!.validate()) {
                    Navigator.pop(context, draft.trim());
                  }
                },
                child: const LocalizedText('Save'),
              ),
            ],
          );
        },
      );
      if (!mounted || name == null) return;
    } else {
      name = null;
      if (selection.id == catalog.activeId) return;
    }

    setState(() => saving = true);
    try {
      if (selection.action == 'rename') {
        await catalog.renameActive(name!);
      } else {
        _rememberBudgetWorkspace(catalog.activeId);
        final next = switch (selection.action) {
          'add' => await catalog.add(name!),
          'create' => await catalog.add(
            name!,
            imported: await createLocalBudget(
              firstAccount,
              regionalLocale: WidgetsBinding.instance.platformDispatcher.locale,
            ),
          ),
          'openSnapshot' => await catalog.add(
            name!,
            imported: await readLocalBudgetSnapshot(archive!),
          ),
          'restoreCloud' || 'restoreVersion' => await catalog.add(
            name!,
            imported: recovery!.budget,
            pending: recovery.pending,
            sent: recovery.sent,
          ),
          'import' => await catalog.add(
            name!,
            imported: await readBudgetArchive(archive!),
          ),
          _ => await catalog.switchTo(selection.id!),
        };
        if (!mounted) return;
        _activateBudget(catalog, next);
      }
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError('Could not open or save that budget.');
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  /// Whether this device can use the provider's account without asking.
  /// iCloud Drive follows the device's own account, so it has no answer.
  Future<bool?> _signedIn(CloudService service) async {
    switch (service) {
      case CloudService.dropbox:
        return dropboxSession != null;
      case CloudService.yandexDisk:
        return _yandexSession != null;
      case CloudService.icloud:
        return null;
      case CloudService.googleDrive:
        try {
          return await _driveAccount.invokeMethod<String>('googleSilently') !=
              null;
        } on PlatformException {
          return false;
        }
    }
  }

  static const _driveAccount = MethodChannel('com.jollyant.jollybudget/drive');

  Future<void> _signIn(CloudService service) async {
    try {
      switch (service) {
        case CloudService.dropbox:
          final request = await showDialog<DropboxRequest>(
            context: context,
            builder: (_) => const DropboxConnectDialog(),
          );
          if (request == null || !mounted) return;
          final session = await request();
          if (!mounted) return;
          setState(() {
            dropboxSession = session;
            dropboxCursor = null;
            missingDropboxFolder = null;
          });
          _updateDropboxWatch();
        case CloudService.yandexDisk:
          await _connectYandexDisk();
        case CloudService.googleDrive:
          await _driveAccount.invokeMethod<String>('googleSelect');
        case CloudService.icloud:
          return;
      }
    } catch (_) {
      if (!mounted) return;
      throw FormatException(
        localizedMessage(context, 'Cloud sync failed: {0}', [service.label]),
      );
    }
    // A provider that can save recovery copies again may have one waiting.
    if (!mounted) return;
    _backupAttempts.remove(service);
    _scheduleCloudBackup();
    _cloudDue = DateTime.now();
    _scheduleCloudSync();
  }

  /// Forgets the account on this device. Budgets and queued transactions stay.
  Future<void> _signOut(CloudService service) async {
    switch (service) {
      case CloudService.dropbox:
        setState(() {
          dropboxSession = null;
          dropboxCursor = null;
          missingDropboxFolder = null;
        });
        _updateDropboxWatch();
      case CloudService.yandexDisk:
        _clearYandexSession();
      case CloudService.googleDrive:
        await _driveAccount.invokeMethod<void>('signOut');
      case CloudService.icloud:
        return;
    }
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: Text(
          localizedMessage(context, 'Signed out of {0}.', [service.label]),
        ),
      ),
    );
  }

  YandexDisk? _yandexSession;

  Future<YandexDisk?> _connectYandexDisk() async {
    if (_yandexSession case final session?) return session;
    final flow = YandexAuthorization();
    const browser = MethodChannel('com.jollyant.jollybudget/dropbox');
    final code = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Yandex Disk'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const LocalizedText(
              'Finish signing in to Yandex Disk in your web browser.',
            ),
            TextField(
              decoration: InputDecoration(
                labelText: localized(context, 'Authorization code'),
              ),
              autocorrect: false,
              enableSuggestions: false,
              onSubmitted: (value) {
                if (value.trim().isNotEmpty) Navigator.pop(context, value);
              },
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () async {
              final opened = await browser.invokeMethod<bool>(
                'openAuthorization',
                flow.url.toString(),
              );
              if (opened != true) {
                await Clipboard.setData(
                  ClipboardData(text: flow.url.toString()),
                );
              }
            },
            child: const LocalizedText('Link Account'),
          ),
          TextButton(
            onPressed: () =>
                Clipboard.setData(ClipboardData(text: flow.url.toString())),
            child: const LocalizedText('Copy authorization link'),
          ),
          TextButton(
            onPressed: () async {
              final value = (await Clipboard.getData(Clipboard.kTextPlain))
                  ?.text;
              if (context.mounted && value != null && value.trim().isNotEmpty) {
                Navigator.pop(context, value);
              }
            },
            child: const LocalizedText('Paste authorization code'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const LocalizedText('Cancel'),
          ),
        ],
      ),
    );
    if (code == null || !mounted) return null;
    final provider = await flow.exchange(code);
    if (!mounted) {
      provider.close();
      return null;
    }
    return _yandexSession = provider;
  }

  void _clearYandexSession() {
    _yandexSession?.close();
    _yandexSession = null;
  }

  Future<void> _importYandexDisk() async {
    setState(() => saving = true);
    try {
      final provider = await _connectYandexDisk();
      if (!mounted || provider == null) return;
      final folder = await _selectCloudBudget(
        title: 'Open from Yandex Disk',
        emptyTitle: 'No YNAB budgets were found in Yandex Disk /jolly-budget.',
        emptyBody: 'Put your budget’s .ynab4 folder in Yandex Disk /jolly-budget, wait for it to finish uploading, and try again.',
        find: () async => [
          for (final path in await provider.listFolders(
            (await provider.ynabFolder(create: true))!,
          ))
            if (path.toLowerCase().endsWith('.ynab4'))
              (id: path, name: path.split('/').last),
        ],
      );
      if (folder == null || !mounted) return;
      await _importCloudBudget(provider, folder);
    } on YandexSignInRequired {
      _clearYandexSession();
      _budgetError('Could not import the cloud budget.');
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError('Could not import the cloud budget.');
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  Future<void> _importGoogleDrive() async {
    setState(() => saving = true);
    DriveImport? drive;
    try {
      final token = await const MethodChannel('com.jollyant.jollybudget/drive')
          .invokeMethod<String>('google');
      if (!mounted || token == null) return;
      final provider = drive = DriveImport(token);
      final folder = await _selectCloudBudget(
        title: 'Select a Google Drive budget',
        emptyTitle: 'No YNAB budgets were found in Google Drive /jolly-budget.',
        emptyBody: 'Upload the budget to Google Drive from Jolly Budget on desktop, then try again with the same Google account.',
        find: () async => [
          for (final budget in await provider.budgets())
            (id: budget.id, name: budget.name),
        ],
      );
      if (folder == null || !mounted) return;
      await _importCloudBudget(provider, folder);
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError('Could not import the cloud budget.');
    } finally {
      drive?.close();
      if (mounted) setState(() => saving = false);
    }
  }

  Future<void> _importICloud() async {
    const provider = ICloudProvider();
    setState(() => saving = true);
    try {
      if (!await ICloudProvider.available()) {
        throw const ICloudUnavailable(
          'iCloud Drive is not available. Sign in to iCloud and turn on iCloud Drive for Jolly Budget in Settings.',
        );
      }
      if (!mounted) return;
      final folder = await _selectCloudBudget(
        title: 'Select an iCloud Drive budget',
        emptyTitle: 'No YNAB budgets were found in iCloud Drive /jolly-budget.',
        emptyBody: 'Put your budget’s .ynab4 folder in iCloud Drive › Jolly Budget › jolly-budget, wait for it to finish uploading, and try again.',
        find: () async => [
          for (final path in await provider.budgets())
            (id: path, name: path.split('/').last),
        ],
      );
      if (folder == null || !mounted) return;
      await _importCloudBudget(provider, folder);
    } on ICloudUnavailable catch (error) {
      _budgetError(error.message);
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError('Could not import the cloud budget.');
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  /// Lists budgets in the provider's default folder.
  Future<({String id, String name})?> _selectCloudBudget({
    required String title,
    required String emptyTitle,
    required String emptyBody,
    required Future<List<({String id, String name})>> Function() find,
  }) async {
    while (mounted) {
      final budgets = await find()
        ..sort((a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase()));
      if (!mounted) return null;
      if (budgets.isNotEmpty) {
        return showDialog<({String id, String name})>(
          context: context,
          builder: (context) => SimpleDialog(
            title: LocalizedText(title),
            children: [
              for (final budget in budgets)
                SimpleDialogOption(
                  onPressed: () => Navigator.pop(context, budget),
                  child: Text(_dropboxBudgetName(budget.name)),
                ),
            ],
          ),
        );
      }
      final retry = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: LocalizedText(emptyTitle),
          content: LocalizedText(emptyBody),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const LocalizedText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const LocalizedText('Try again'),
            ),
          ],
        ),
      );
      if (retry != true) return null;
    }
    return null;
  }

  /// Pulls a cloud budget into a new saved budget linked to it.
  Future<void> _importCloudBudget(
    CloudProvider provider,
    ({String id, String name}) folder,
  ) async {
    final catalog = savedBudgets!;
    await _cloudRun;
    final sync = await _cloudSync(provider, folder.id);
    final snapshot = await sync.pull(advertise: false);
    if (!mounted) return;
    final base = _dropboxBudgetName(folder.name);
    var name = base;
    final used = catalog.entries.map((item) => item.name.toLowerCase()).toSet();
    for (var suffix = 2; used.contains(name.toLowerCase()); suffix++) {
      name = '$base ($suffix)';
    }
    _rememberBudgetWorkspace(catalog.activeId);
    final next = await catalog.add(
      name,
      imported: snapshot.budget,
      dropboxLink: DropboxBudgetLink(
        folder.name,
        folder.id,
        snapshot.knowledge,
        downloadedAt: DateTime.now(),
        provider: provider.id,
      ),
    );
    if (!mounted) return;
    _activateBudget(catalog, next);
  }

  Future<CloudBudgetSync> _cloudSync(CloudProvider provider, String id) async =>
      CloudBudgetSync(
        provider: provider,
        folder: id,
        mirror: dropboxMirror(
          Directory('${_syncMirrors.path}/${provider.id}'),
          id,
        ),
        device: await _deviceIdentity(),
        deviceName: _deviceName,
      );

  Future<void> _syncGoogleDrive() async {
    final link = store?.googleDrive;
    if (link == null) return;
    DriveImport? drive;
    await _syncCloudNow(
      link,
      'Google Drive budget synced.',
      localizedMessage(context, 'Cloud sync failed: {0}', ['Google Drive']),
      () async {
        final token = await const MethodChannel(
          'com.jollyant.jollybudget/drive',
        ).invokeMethod<String>('google');
        return token == null ? null : drive = DriveImport(token);
      },
    );
    drive?.close();
  }

  Future<void> _syncICloud() async {
    final link = store?.icloud;
    if (link == null) return;
    await _syncCloudNow(
      link,
      'iCloud Drive budget synced.',
      localizedMessage(context, 'Cloud sync failed: {0}', ['iCloud Drive']),
      () async {
        if (!await ICloudProvider.available()) {
          throw const ICloudUnavailable(
            'iCloud Drive is not available. Sign in to iCloud and turn on iCloud Drive for Jolly Budget in Settings.',
          );
        }
        return const ICloudProvider();
      },
    );
  }

  /// Sends queued transactions to a linked cloud budget and pulls its
  /// changes. [connect] returns null when the person cancels signing in.
  Future<void> _syncCloudNow(
    DropboxBudgetLink link,
    String done,
    String failed,
    Future<CloudProvider?> Function() connect,
  ) async {
    final current = store;
    if (current == null || current.sent.isNotEmpty) return;
    // Both would work on the same local mirror.
    await _cloudRun;
    if (!mounted || !identical(store, current) || saving) return;
    setState(() => saving = true);
    try {
      final provider = await connect();
      if (!mounted || provider == null) return;
      final sync = await _cloudSync(provider, link.folderId);
      await _syncCloudQueue(current, link, sync);
      _cloudFailed = false;
      _cloudSyncedAt = DateTime.now();
      _cloudDue = DateTime.now().add(_cloudEvery);
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: LocalizedText(done)));
      }
    } on YandexSignInRequired {
      _clearYandexSession();
      _budgetError(failed);
    } on CloudReadOnly catch (error) {
      _budgetError(error.message);
    } on ICloudUnavailable catch (error) {
      _budgetError(error.message);
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError(failed);
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  /// The provider that keeps [current] in sync by itself, if any.
  CloudService? _autoSyncService(BudgetStore? current) {
    final service = CloudService.values
        .where((service) => service.id == current?.cloud?.provider)
        .singleOrNull;
    return service == null ||
            service == CloudService.dropbox ||
            !service.available ||
            current?.budget == null ||
            !current!.cloudPreferences[service].pull
        ? null
        : service;
  }

  /// Nothing is open or running that new budget data could disturb.
  bool _cloudIdle(BudgetStore current) =>
      mounted &&
      foreground &&
      identical(store, current) &&
      !saving &&
      !startingSync &&
      !backingUp &&
      server == null &&
      current.sent.isEmpty &&
      (ModalRoute.of(context)?.isCurrent ?? true);

  void _scheduleCloudSync() {
    if (!mounted || _cloudRun != null) return;
    final current = store;
    if (!foreground || _autoSyncService(current) == null) {
      _cloudTimer?.cancel();
      return;
    }
    if (!identical(_cloudStore, current)) {
      _cloudStore = current;
      _cloudPending = null;
      _cloudSyncedAt = null;
      _cloudFailed = false;
      _cloudDue = DateTime.now();
    }
    if (!identical(_cloudPending, current!.pending)) {
      _cloudPending = current.pending;
      final soon = DateTime.now().add(_cloudAfterEntry);
      if (current.unsent.isNotEmpty && _cloudDue.isAfter(soon)) {
        _cloudDue = soon;
      }
    }
    if (_cloudTimer?.isActive == true && _cloudTimerDue == _cloudDue) return;
    _cloudTimer?.cancel();
    _cloudTimerDue = _cloudDue;
    final wait = _cloudDue.difference(DateTime.now());
    _cloudTimer = Timer(
      wait.isNegative ? Duration.zero : wait,
      _startCloudSync,
    );
  }

  void _startCloudSync() {
    final current = store;
    final service = _autoSyncService(current);
    if (!mounted || current == null || service == null || _cloudRun != null) {
      return;
    }
    if (!_cloudIdle(current)) {
      _cloudDue = DateTime.now().add(_cloudAfterEntry);
      _scheduleCloudSync();
      return;
    }
    _cloudRun = _autoSync(current, service).then((next) {
      _cloudRun = null;
      _cloudDue = DateTime.now().add(next);
      _scheduleCloudSync();
    });
  }

  /// One quiet round: brings in other devices' changes and sends the queue.
  /// Returns how long to wait before the next one. Never asks to sign in.
  Future<Duration> _autoSync(BudgetStore current, CloudService service) async {
    DriveImport? drive;
    var writing = false;
    try {
      final CloudProvider provider;
      switch (service) {
        case CloudService.googleDrive:
          final token = await _driveAccount.invokeMethod<String>(
            'googleSilently',
          );
          if (token == null) return _cloudEvery;
          provider = drive = DriveImport(token);
        case CloudService.yandexDisk:
          final session = _yandexSession;
          if (session == null) return _cloudEvery;
          provider = session;
        case CloudService.icloud:
          if (!await ICloudProvider.available()) return _cloudEvery;
          provider = const ICloudProvider();
        case CloudService.dropbox:
          return _cloudEvery;
      }
      final link = current.cloud!;
      final sync = await _cloudSync(provider, link.folderId);
      final before = await sync.pull(advertise: false);
      // Something was opened while this downloaded: leave it alone for now.
      if (!_cloudIdle(current)) return _cloudAfterEntry;
      final sends =
          current.cloudPreferences[service].push &&
          (current.unsent.isNotEmpty || before.status.pending != 0);
      if (sends || !mapEquals(before.knowledge, link.knowledge)) {
        writing = true;
        setState(() => saving = true);
        await _syncCloudQueue(current, link, sync, pulled: before);
      }
      _cloudSyncedAt = DateTime.now();
      _cloudFailed = false;
    } catch (error) {
      if (error is YandexSignInRequired) _clearYandexSession();
      // Said once, not every minute; Settings keeps showing it.
      if (!_cloudFailed && mounted && identical(store, current)) {
        _cloudFailed = true;
        _budgetError(
          error is CloudReadOnly
              ? error.message
              : error is FormatException
              ? error.message
              : localizedMessage(context, 'Cloud sync failed: {0}', [
                  service.label,
                ]),
        );
      }
    } finally {
      drive?.close();
      if (mounted && writing) setState(() => saving = false);
    }
    return _cloudEvery;
  }

  /// Settings › Sync now, for the provider this budget is linked to.
  Future<void> _syncNow(CloudService service) async {
    switch (service) {
      case CloudService.dropbox:
        await _pullDropbox(refresh: true, send: true);
      case CloudService.googleDrive:
        await _syncGoogleDrive();
      case CloudService.icloud:
        await _syncICloud();
      case CloudService.yandexDisk:
        final link = store?.cloud;
        if (link == null) return;
        await _syncCloudNow(
          link,
          'Changes synced.',
          localizedMessage(context, 'Cloud sync failed: {0}', ['Yandex Disk']),
          _connectYandexDisk,
        );
    }
  }

  /// How the linked budget stands, for Settings; null before the first sync.
  String? _syncState(CloudService service) {
    final link = store?.cloud;
    if (link?.provider != service.id) return null;
    final watched = identical(_cloudStore, store);
    if (watched && _cloudFailed) {
      return localizedMessage(context, 'Cloud sync failed: {0}', [
        service.label,
      ]);
    }
    final at = (watched ? _cloudSyncedAt : null) ?? link!.downloadedAt;
    return at == null
        ? null
        : '${localized(context, 'Last synced at')} ${_syncTimestamp(at)}';
  }

  bool _backupEnabled(BudgetStore budget, CloudService provider) {
    final directions = budget.cloudPreferences[provider];
    return provider.available &&
        directions.push &&
        (budget.cloud?.provider != provider.id || !directions.pull);
  }

  Object _backupVersion(BudgetStore budget) => (
    budget.file.path,
    budget.budget,
    budget.pending,
    budget.sent,
    savedBudgets!.activeName,
  );

  void _scheduleCloudBackup() {
    final budget = store;
    if (!mounted ||
        !foreground ||
        saving ||
        backingUp ||
        budget?.budget == null) {
      return;
    }
    final version = _backupVersion(budget!);
    for (final provider in CloudService.values) {
      if (_backupEnabled(budget, provider) &&
          _backupAttempts[provider] != version) {
        _backupAttempts[provider] = version;
        unawaited(_backUp(budget, provider));
        break;
      }
    }
  }

  Future<void> _backUp(
    BudgetStore budget,
    CloudService service, {
    bool interactive = false,
    bool reportFailure = false,
  }) async {
    if (backingUp ||
        budget.budget == null ||
        !_backupEnabled(budget, service)) {
      return;
    }
    backingUp = true;
    final catalog = savedBudgets!;
    final backup = CloudBackup.capture(catalog.activeName, budget);
    final budgetId = catalog.activeId;
    DriveImport? drive;
    try {
      final CloudProvider provider;
      switch (service) {
        case CloudService.googleDrive:
          final token = await const MethodChannel(
            'com.jollyant.jollybudget/drive',
          ).invokeMethod<String>(interactive ? 'google' : 'googleSilently');
          if (token == null) return;
          provider = drive = DriveImport(token);
        case CloudService.yandexDisk:
          final yandex = interactive
              ? await _connectYandexDisk()
              : _yandexSession;
          if (yandex == null) return;
          provider = yandex;
        case CloudService.icloud:
          if (!await ICloudProvider.available()) return;
          provider = const ICloudProvider();
        case CloudService.dropbox:
          var session = dropboxSession;
          if (session == null && interactive && mounted) {
            final request = await showDialog<DropboxRequest>(
              context: context,
              builder: (_) => const DropboxConnectDialog(),
            );
            if (request == null || !mounted) return;
            session = await request();
            dropboxSession = session;
          }
          if (session == null) return;
          provider = DropboxProvider(session);
      }
      if (!mounted ||
          !identical(store, budget) ||
          !_backupEnabled(budget, service)) {
        return;
      }
      final bytes = backup.encode();
      await sendCloudBackup(
        provider,
        budgetId,
        bytes,
        cloudBackupDigest(bytes),
      );
      if (interactive && mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: LocalizedText('Cloud recovery copy saved.')),
        );
      }
    } catch (error) {
      if (error is YandexSignInRequired) _clearYandexSession();
      const failure =
          'Could not save the cloud recovery copy. Try Back up now in Settings.';
      if (reportFailure) throw const FormatException(failure);
      _budgetError(failure);
    } finally {
      backingUp = false;
      drive?.close();
      if (mounted && foreground) _scheduleCloudBackup();
    }
  }

  Future<void> _syncCloudQueue(
    BudgetStore current,
    DropboxBudgetLink link,
    CloudBudgetSync sync, {
    CloudSnapshot? pulled,
  }) async {
    final service = CloudService.values
        .where((service) => service.id == link.provider)
        .singleOrNull;
    final directions = service == null
        ? (pull: true, push: true)
        : current.cloudPreferences[service];
    if (!directions.pull) {
      if (directions.push && service != null) {
        await _backUp(current, service, interactive: true);
      }
      return;
    }
    final before = pulled ?? await sync.pull(advertise: false);
    if (!mounted || !identical(store, current)) return;
    DropboxBudgetLink updated(CloudSnapshot snapshot) => DropboxBudgetLink(
      link.path,
      link.folderId,
      snapshot.knowledge,
      provider: link.provider,
      downloadedAt: DateTime.now(),
    );
    current.validateCloudLink(updated(before));
    final entries = current.unsent;
    if (!directions.push || (entries.isEmpty && before.status.pending == 0)) {
      await current.install(before.budget, dropboxLink: updated(before));
      return;
    }
    if (before.status.readOnly) {
      throw CloudReadOnly(before.status.message ?? 'This budget is read-only.');
    }
    if (entries.isNotEmpty) await sync.sendQueued(entries);
    final after = await sync.pull();
    if (!mounted || !identical(store, current)) return;
    if (after.status.pending != 0 || after.status.readOnly) {
      throw CloudReadOnly(
        after.status.message ?? 'The cloud upload is still pending.',
      );
    }
    final uploaded = {for (final entry in entries) entry.id};
    await current.commit(
      after.budget,
      current.pending.where((entry) => !uploaded.contains(entry.id)).toList(),
      current.sent,
      dropboxLink: updated(after),
    );
  }

  bool _canWatchDropbox(BudgetStore? current, DropboxSession? session) =>
      mounted &&
      foreground &&
      current?.dropbox != null &&
      current!.cloudPreferences[CloudService.dropbox].pull &&
      current.dropbox!.folderId != missingDropboxFolder &&
      session != null &&
      !saving &&
      !startingSync &&
      server == null &&
      current.sent.isEmpty &&
      !dropboxBusy;

  // A long poll belongs to one store and authorization session. Close the
  // waiting client when either changes. The handler also checks both
  // identities after awaiting before it can apply a result.
  void _updateDropboxWatch() {
    final current = store;
    final session = dropboxSession;
    final active = _dropboxWatch;
    if (!_canWatchDropbox(current, session) ||
        (active != null &&
            (!identical(active.store, current) ||
                !identical(active.session, session)))) {
      _dropboxWaitClient?.close(force: true);
      _dropboxWaitClient = null;
      return;
    }
    if (active != null || _dropboxRetry?.isActive == true) return;
    final delay = _dropboxWaitAfter?.difference(DateTime.now());
    if (delay != null && delay > Duration.zero) {
      _dropboxRetry = Timer(delay, _updateDropboxWatch);
      return;
    }
    _dropboxWatch = (store: current!, session: session!);
    unawaited(_watchDropbox(current, session));
  }

  Future<void> _watchDropbox(
    BudgetStore current,
    DropboxSession session,
  ) async {
    final folderId = current.dropbox!.folderId;
    final previous = dropboxCursor;
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 15);
    bool stillCurrent() =>
        _canWatchDropbox(current, session) &&
        identical(store, current) &&
        identical(dropboxSession, session);
    void backoff(Duration delay) {
      final until = DateTime.now().add(delay);
      if (_dropboxWaitAfter == null || until.isAfter(_dropboxWaitAfter!)) {
        _dropboxWaitAfter = until;
      }
    }

    try {
      if (previous?.folderId != folderId) {
        await _refreshDropbox(current, session, automatic: true);
        if (dropboxCursor?.folderId != folderId) {
          backoff(const Duration(seconds: 5));
        }
        return;
      }
      _dropboxWaitClient = client;
      final notification = await waitForDropboxChanges(client, previous!.value);
      backoff(notification.backoff);
      if (!stillCurrent() ||
          !identical(_dropboxWaitClient, client) ||
          dropboxCursor != previous ||
          !notification.changed) {
        return;
      }
      _dropboxWaitClient = null;
      await _refreshDropbox(current, session, automatic: true);
      if (dropboxCursor == previous || dropboxCursor == null) {
        backoff(const Duration(seconds: 5));
      }
    } on DropboxCursorExpired {
      if (stillCurrent() && dropboxCursor == previous) dropboxCursor = null;
    } on DropboxFolderMissing {
      if (stillCurrent() && dropboxCursor == previous) {
        setState(() {
          missingDropboxFolder = folderId;
          dropboxCursor = null;
        });
        _budgetError('The linked Dropbox folder is missing.');
      }
    } catch (_) {
      if (identical(_dropboxWaitClient, client)) {
        backoff(const Duration(seconds: 5));
      }
    } finally {
      client.close(force: true);
      _dropboxWaitClient = null;
      _dropboxWatch = null;
      if (mounted) _updateDropboxWatch();
    }
  }

  Future<void> _refreshDropbox(
    BudgetStore current,
    DropboxSession session, {
    required bool automatic,
  }) async {
    final link = current.dropbox!;
    if (dropboxBusy || !current.cloudPreferences[CloudService.dropbox].pull) {
      return;
    }
    dropboxBusy = true;
    var writing = !automatic;
    setState(() {
      if (writing) saving = true;
    });
    try {
      final previous = dropboxCursor;
      final String next;
      if (automatic && previous?.folderId == link.folderId) {
        final changes = await session.changes(previous!.value);
        next = changes.cursor;
        if (!changes.changed) {
          if (identical(dropboxSession, session)) {
            dropboxCursor = (folderId: link.folderId, value: next);
          }
          return;
        }
      } else {
        final provider = DropboxProvider(session);
        final folder = await resolveDropboxWriteFolder(
          provider,
          link.folderId,
          dropboxMirror(_syncMirrors, link.folderId),
        );
        next = await session.cursor(folder);
      }
      final snapshot = await _syncDropbox(
        link.folderId,
        session,
        advertise: current.cloudPreferences[CloudService.dropbox].push,
      );
      if (!mounted ||
          !identical(store, current) ||
          !identical(dropboxSession, session)) {
        return;
      }
      if (automatic) {
        if (!foreground || saving || startingSync || server != null) return;
        writing = true;
        setState(() => saving = true);
      }
      await current.install(
        snapshot.budget,
        dropboxLink: DropboxBudgetLink(
          link.path,
          link.folderId,
          snapshot.knowledge,
          downloadedAt: DateTime.now(),
        ),
      );
      dropboxCursor = (folderId: link.folderId, value: next);
      if (missingDropboxFolder == link.folderId) missingDropboxFolder = null;
      if (mounted) {
        setState(() {
          if (!snapshot.budget.accounts.containsKey(account)) account = null;
        });
        if (!automatic) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(
              content: LocalizedText('Dropbox budget downloaded.'),
            ),
          );
          _showSyncStatus(snapshot);
        }
      }
    } on DropboxFolderMissing {
      if (mounted &&
          identical(store, current) &&
          identical(dropboxSession, session)) {
        dropboxCursor = null;
        missingDropboxFolder = link.folderId;
        _budgetError(
          'The linked Dropbox folder is missing. Open Saved budgets and choose Import from Dropbox to select a replacement. Your saved budget and pending transactions are still on this device.',
        );
      }
    } on DropboxAuthorizationRequired {
      dropboxSession = null;
      dropboxCursor = null;
      _budgetError('Link your Dropbox account again.');
    } on FormatException catch (error) {
      if (automatic) {
        // Rebuild an expired cursor on the next attempt without skipping changes.
        dropboxCursor = null;
      } else {
        _budgetError(error.message);
      }
    } catch (_) {
      if (!automatic) {
        _budgetError('Could not refresh the budget from Dropbox.');
      }
    } finally {
      dropboxBusy = false;
      if (mounted) {
        setState(() {
          if (writing) saving = false;
        });
      }
    }
  }

  Future<void> _pullDropbox({required bool refresh, bool send = false}) async {
    final current = store;
    final catalog = savedBudgets;
    if (current == null ||
        catalog == null ||
        (refresh && current.dropbox == null) ||
        dropboxBusy) {
      return;
    }
    if (dropboxSession == null) {
      final request = await showDialog<DropboxRequest>(
        context: context,
        builder: (_) => const DropboxConnectDialog(),
      );
      if (request == null ||
          !mounted ||
          !identical(store, current) ||
          saving ||
          startingSync ||
          server != null ||
          dropboxBusy) {
        return;
      }
      setState(() => saving = true);
      try {
        dropboxSession = await request();
        dropboxCursor = null;
        missingDropboxFolder = null;
      } on DropboxAuthorizationRequired {
        _budgetError(
          'Dropbox did not accept the authorization code. Start authorization again.',
        );
        return;
      } catch (_) {
        _budgetError('Could not link your Dropbox account.');
        return;
      } finally {
        if (mounted) setState(() => saving = false);
      }
    }
    if (!mounted ||
        !identical(store, current) ||
        saving ||
        startingSync ||
        server != null ||
        dropboxBusy) {
      return;
    }
    final session = dropboxSession!;
    if (refresh) {
      if (send) {
        await _sendQueueToDropbox();
      } else {
        await _refreshDropbox(current, session, automatic: false);
      }
      return;
    }
    setState(() => saving = true);
    try {
      final path = await _selectDropboxBudget(session);
      if (path == null || !mounted || !identical(store, current)) return;
      final provider = DropboxProvider(session);
      final target = await provider.writableBudgetPath(path);
      final cursor = await session.cursor(target);
      final snapshot = await _syncDropbox(target, session);
      if (!mounted) return;
      final link = DropboxBudgetLink(
        target,
        snapshot.folderId,
        snapshot.knowledge,
        downloadedAt: DateTime.now(),
      );
      final base = _dropboxBudgetName(path);
      var name = base;
      final used = catalog.entries
          .map((item) => item.name.toLowerCase())
          .toSet();
      for (var suffix = 2; used.contains(name.toLowerCase()); suffix++) {
        name = '$base ($suffix)';
      }
      _rememberBudgetWorkspace(catalog.activeId);
      final next = await catalog.add(
        name,
        imported: snapshot.budget,
        dropboxLink: link,
      );
      dropboxCursor = (folderId: snapshot.folderId, value: cursor);
      if (!mounted) return;
      _showSyncStatus(snapshot);
      _activateBudget(catalog, next);
    } on DropboxFolderMissing {
      _budgetError(
        'That Dropbox budget is no longer available. Open Import from Dropbox to refresh the list.',
      );
    } on DropboxAuthorizationRequired {
      dropboxSession = null;
      dropboxCursor = null;
      _budgetError('Link your Dropbox account again.');
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError('Could not open the budget from Dropbox.');
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  Future<String?> _selectDropboxBudget(DropboxSession session) async {
    while (mounted && identical(dropboxSession, session)) {
      final paths = await session.budgets();
      if (!mounted || !identical(dropboxSession, session)) return null;
      if (paths.isNotEmpty) {
        return showDialog<String>(
          context: context,
          builder: (context) => SimpleDialog(
            title: const LocalizedText('Select a Dropbox budget'),
            children: [
              for (final path in paths)
                SimpleDialogOption(
                  onPressed: () => Navigator.pop(context, path),
                  child: Text(_dropboxBudgetName(path)),
                ),
            ],
          ),
        );
      }

      final action = await showDialog<_EmptyDropboxAction>(
        context: context,
        builder: (context) => AlertDialog(
          title: const LocalizedText(
            'No YNAB budgets were found in Dropbox /jolly-budget.',
          ),
          content: const LocalizedText(
            'Copy your budget to Dropbox from the desktop app, wait for Dropbox to sync, and check that both devices use the same Dropbox account.',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: const LocalizedText('Cancel'),
            ),
            TextButton(
              onPressed: () =>
                  Navigator.pop(context, _EmptyDropboxAction.disconnect),
              child: const LocalizedText('Disconnect Dropbox for this session'),
            ),
            FilledButton(
              onPressed: () =>
                  Navigator.pop(context, _EmptyDropboxAction.retry),
              child: const LocalizedText('Try again'),
            ),
          ],
        ),
      );
      if (action == _EmptyDropboxAction.retry) continue;
      if (action == _EmptyDropboxAction.disconnect &&
          mounted &&
          identical(dropboxSession, session)) {
        setState(() {
          dropboxSession = null;
          dropboxCursor = null;
          missingDropboxFolder = null;
        });
      }
      return null;
    }
    return null;
  }

  String _dropboxBudgetName(String path) => path
      .split('/')
      .last
      .replaceFirst(
        RegExp(r'(?:~[0-9a-f]+)?\.ynab4$', caseSensitive: false),
        '',
      );

  /// This installation's YNAB device GUID, shared by ZIP edits and cloud
  /// sync.
  Future<String> _deviceIdentity({bool renew = false}) async {
    final directory = savedBudgets!.directory;
    final identity = File('${directory.path}/archive-editor-device');
    if (renew || !await identity.exists()) {
      final temporary = File('${identity.path}.tmp');
      await temporary.writeAsString(const Uuid().v4(), flush: true);
      await temporary.rename(identity.path);
    }
    return (await identity.readAsString()).trim();
  }

  Directory get _syncMirrors =>
      Directory('${savedBudgets!.directory.path}/sync');

  String get _deviceName {
    final name = Platform.localHostname.trim();
    return name.isEmpty ? '$budgetBrandName Mobile' : name;
  }

  Future<DropboxSnapshot> _syncDropbox(
    String pathOrId,
    DropboxSession session, {
    bool advertise = false,
  }) async => downloadDropboxBudget(
    pathOrId,
    session,
    mirrors: _syncMirrors,
    device: await _deviceIdentity(),
    deviceName: _deviceName,
    advertise: advertise,
  );

  void _showSyncStatus(DropboxSnapshot snapshot) {
    if (!mounted) return;
    final message = snapshot.status.message;
    if (message != null) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: LocalizedText(message),
          duration: const Duration(seconds: 8),
          action: snapshot.status.canRegisterAgain
              ? SnackBarAction(
                  label: localized(context, 'Register again'),
                  onPressed: () => unawaited(_registerDropboxAgain()),
                )
              : null,
        ),
      );
    } else if (snapshot.waiting > 0) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: LocalizedText(
            'Some changes from other devices are still uploading. They will be imported on the next refresh.',
          ),
        ),
      );
    }
  }

  /// Sends queued transactions to the linked Dropbox budget as this phone's
  /// own YNAB change, then refreshes from the merged budget.
  Future<void> _sendQueueToDropbox() async {
    final current = store;
    final link = current?.dropbox;
    final session = dropboxSession;
    if (current == null ||
        link == null ||
        session == null ||
        dropboxBusy ||
        current.sent.isNotEmpty) {
      return;
    }
    dropboxBusy = true;
    setState(() => saving = true);
    try {
      final sync = await dropboxBudgetSync(
        link.folderId,
        session,
        mirrors: _syncMirrors,
        device: await _deviceIdentity(),
        deviceName: _deviceName,
      );
      await _syncCloudQueue(current, link, sync);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: LocalizedText('Dropbox budget synced.')),
        );
      }
    } on CloudReadOnly catch (error) {
      _budgetError(error.message);
    } on DropboxFolderMissing {
      _budgetError('The linked Dropbox folder is missing.');
    } on DropboxAuthorizationRequired {
      dropboxSession = null;
      dropboxCursor = null;
      _budgetError(
        'Link your Dropbox account again. Sending changes needs permission to write to Dropbox.',
      );
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError('Could not send the queued transactions to Dropbox.');
    } finally {
      dropboxBusy = false;
      if (mounted) setState(() => saving = false);
    }
  }

  /// After another device took over this phone's registration: start again
  /// with a new device identity, keeping unsent changes in lost+found.
  Future<void> _registerDropboxAgain() async {
    final current = store;
    final link = current?.dropbox;
    final session = dropboxSession;
    if (current == null || link == null || session == null || dropboxBusy) {
      return;
    }
    dropboxBusy = true;
    try {
      final old = await dropboxBudgetSync(
        link.folderId,
        session,
        mirrors: _syncMirrors,
        device: await _deviceIdentity(),
        deviceName: _deviceName,
      );
      await old.resetRegistration();
      final fresh = await dropboxBudgetSync(
        link.folderId,
        session,
        mirrors: _syncMirrors,
        device: await _deviceIdentity(renew: true),
        deviceName: _deviceName,
      );
      await fresh.pull();
      await fresh.register();
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: LocalizedText(
              'This phone is registered with the budget again.',
            ),
          ),
        );
      }
    } on CloudReadOnly catch (error) {
      _budgetError(error.message);
    } on DropboxAuthorizationRequired {
      dropboxSession = null;
      dropboxCursor = null;
      _budgetError('Link your Dropbox account again.');
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError('Could not register this phone with the Dropbox budget.');
    } finally {
      dropboxBusy = false;
      if (mounted) _updateDropboxWatch();
    }
  }

  bool _canEditCloud(BudgetStore current) {
    if (current.budget == null ||
        current.sent.isNotEmpty ||
        saving ||
        startingSync ||
        server != null ||
        dropboxBusy) {
      return false;
    }
    final service = CloudService.values
        .where((service) => service.id == current.cloud?.provider)
        .singleOrNull;
    if (service == null || !service.available) return false;
    final directions = current.cloudPreferences[service];
    return directions.pull && directions.push;
  }

  Future<void> _editCloudBudget(
    String action, {
    String? categoryId,
    String? transactionId,
    DateTime? editMonth,
    bool registerPane = false,
  }) async {
    final current = store;
    if (current == null) return;
    // Both would work on the same local mirror.
    await _cloudRun;
    if (!mounted || !identical(store, current) || !_canEditCloud(current)) {
      return;
    }
    final link = current.cloud!;
    setState(() => saving = true);
    DriveImport? drive;
    try {
      final CloudBudgetSync sync;
      if (link.provider == 'dropbox') {
        var session = dropboxSession;
        if (session == null) {
          final request = await showDialog<DropboxRequest>(
            context: context,
            builder: (_) => const DropboxConnectDialog(),
          );
          if (!mounted || request == null) return;
          session = await request();
          dropboxSession = session;
          dropboxCursor = null;
          missingDropboxFolder = null;
        }
        sync = await dropboxBudgetSync(
          link.folderId,
          session,
          mirrors: _syncMirrors,
          device: await _deviceIdentity(),
          deviceName: _deviceName,
        );
      } else if (link.provider == CloudService.yandexDisk.id) {
        final provider = await _connectYandexDisk();
        if (provider == null) return;
        sync = await _cloudSync(provider, link.folderId);
      } else if (link.provider == 'google-drive') {
        final token = await const MethodChannel(
          'com.jollyant.jollybudget/drive',
        ).invokeMethod<String>('google');
        if (token == null) return;
        drive = DriveImport(token);
        sync = await _cloudSync(drive, link.folderId);
      } else {
        if (!await ICloudProvider.available()) {
          _budgetError(
            'iCloud Drive is not available. Sign in to iCloud and turn on iCloud Drive for Jolly Budget in Settings.',
          );
          return;
        }
        sync = await _cloudSync(const ICloudProvider(), link.folderId);
      }

      DropboxBudgetLink updated(CloudSnapshot snapshot) => DropboxBudgetLink(
        link.path,
        link.folderId,
        snapshot.knowledge,
        provider: link.provider,
        downloadedAt: DateTime.now(),
      );
      final before = await sync.pull();
      if (!mounted || !identical(store, current)) return;
      await current.install(before.budget, dropboxLink: updated(before));
      if (before.waiting != 0) {
        _budgetError(
          'Some changes from other devices are still uploading. They will be imported on the next refresh.',
        );
        return;
      }
      if (before.status.readOnly || before.status.pending != 0) {
        throw CloudReadOnly(
          before.status.message ?? 'The cloud upload is still pending.',
        );
      }
      var writeStarted = false;
      Future<String?> submit(Json edit) async {
        const uncertain =
            'Could not confirm the cloud edit. Sync before trying again.';
        if (writeStarted || !mounted || !identical(store, current)) {
          return uncertain;
        }
        try {
          final latest = await sync.pull(advertise: false);
          if (!mounted || !identical(store, current)) return uncertain;
          current.validateCloudLink(updated(latest));
          if (!mapEquals(before.knowledge, latest.knowledge) ||
              latest.waiting != 0 ||
              latest.status.readOnly) {
            await current.install(latest.budget, dropboxLink: updated(latest));
            if (!mounted) return uncertain;
            setState(() {});
            final id = edit['transaction'];
            if (tab == 1 && id != null) {
              final row = latest.budget.transactions
                  .where((row) => row['entityId'] == id)
                  .firstOrNull;
              if (row != null &&
                  !_registerFilterFor(latest.budget)(
                    _snapshotRegisterRow(latest.budget, row),
                  )) {
                return 'The synced budget changed. This transaction is outside the current filter.';
              }
            }
            return 'The synced budget changed. Reopen the editor and try again.';
          }
          writeStarted = true;
          await sync.edit(edit);
          final after = await sync.pull();
          if (!mounted || !identical(store, current)) return uncertain;
          if (after.status.pending != 0 || after.status.readOnly) {
            return after.status.message ?? 'The cloud upload is still pending.';
          }
          await current.install(after.budget, dropboxLink: updated(after));
          if (mounted) setState(() {});
          _budgetError('Changes synced.');
          return null;
        } on CloudReadOnly catch (error) {
          return error.message;
        } on FormatException catch (error) {
          return error.message;
        } catch (_) {
          return writeStarted
              ? uncertain
              : 'Sync failed. Your last saved budget is still available.';
        }
      }

      final edit = await _chooseBudgetEdit(
        before.budget,
        action,
        cloud: true,
        categoryId: categoryId,
        transactionId: transactionId,
        editMonth: editMonth,
        submit: submit,
        registerPane: registerPane,
      );
      if (!mounted || edit == null) return;
      final failure = await submit(edit);
      if (failure != null) _budgetError(failure);
    } on CloudReadOnly catch (error) {
      _budgetError(error.message);
    } on DropboxAuthorizationRequired {
      dropboxSession = null;
      dropboxCursor = null;
      _budgetError('Link your Dropbox account again.');
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (_) {
      _budgetError(
        'Could not confirm the cloud edit. Sync before trying again.',
      );
    } finally {
      drive?.close();
      if (mounted) setState(() => saving = false);
    }
  }

  Future<Json?> _chooseBudgetEdit(
    Budget budget,
    String action, {
    required bool cloud,
    String? categoryId,
    String? transactionId,
    DateTime? editMonth,
    bool registerPane = false,
    Future<String?> Function(Json)? submit,
    String? archiveName,
  }) {
    if (action == 'enterScheduled') {
      return Navigator.of(context).push<Json>(
        MaterialPageRoute(
          builder: (_) => ScheduledTransactionsPage(
            budget: budget,
            formatAmount: cloud ? (value) => _money(budget, value) : money,
            archiveEntryDate: dateKey(DateTime.now()),
            cloud: cloud,
            archiveName: archiveName,
          ),
        ),
      );
    }
    if (transactionId != null) {
      final row = budget.transactions
          .where((row) => row['entityId'] == transactionId)
          .singleOrNull;
      if (row == null) {
        _budgetError(
          'The synced budget changed. Reopen the editor and try again.',
        );
        return Future.value(null);
      }
      return chooseTransactionEdit(
        context,
        budget,
        row,
        cloud: cloud,
        submit: submit,
        registerPane: registerPane,
      );
    }
    if (action == 'editTransactions') {
      return Navigator.of(context).push<Json>(
        MaterialPageRoute(
          builder: (_) => TransactionArchiveEditor(
            budget: budget,
            cloud: cloud,
            submit: submit,
            archiveName: archiveName,
          ),
        ),
      );
    }
    return showDialog<Json>(
      context: context,
      barrierDismissible: false,
      builder: (_) => AllocationEditor(
        budget: budget,
        cloud: cloud,
        initialMonth: cloud ? (editMonth ?? month) : null,
        initialCategory: categoryId,
        coverOverspending: action == 'coverOverspending',
        moveMoney: action == 'moveMoney',
        submit: submit,
        archiveName: archiveName,
      ),
    );
  }

  Future<void> _editArchive(String action) async {
    setState(() => saving = true);
    try {
      final archive = await FilePicker.pickFile();
      if (archive == null || !mounted) return;
      final exported = await editBudgetArchive(
        archive,
        device: await _deviceIdentity(),
        retryExport: () async {
          if (!mounted) return false;
          return await showDialog<bool>(
                context: context,
                barrierDismissible: false,
                builder: (context) => PopScope<bool>(
                  canPop: false,
                  child: AlertDialog(
                    title: const LocalizedText('Discard budget changes?'),
                    actions: [
                      TextButton(
                        onPressed: () => Navigator.pop(context, true),
                        child: const LocalizedText('Export edited ZIP'),
                      ),
                      FilledButton(
                        onPressed: () => Navigator.pop(context, false),
                        child: const LocalizedText('Discard'),
                      ),
                    ],
                  ),
                ),
              ) ??
              false;
        },
        chooseEdit: (budget) async => mounted
            ? _chooseBudgetEdit(
                budget,
                action,
                cloud: false,
                archiveName: archive.name,
              )
            : null,
      );
      if (exported && mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: LocalizedText('Edited budget ZIP exported.')),
        );
      }
    } on FormatException catch (error) {
      _budgetError(error.message);
    } catch (error, stack) {
      assert(() {
        debugPrint('Budget ZIP export failed: $error\n$stack');
        return true;
      }());
      _budgetError('Could not export the edited budget ZIP.');
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  void _budgetError(String message) {
    if (mounted) {
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: LocalizedText(message)));
    }
  }

  Widget _navigationDrawer(Budget? budget, {bool embedded = false}) {
    void navigate(int next, [String? selectedAccount]) {
      if (!embedded) Navigator.of(context).pop();
      _navigate(next, selectedAccount);
    }

    final appearance =
        context
            .dependOnInheritedWidgetOfExactType<AppPreferences>()
            ?.appearance ??
        BudgetAppearance.blue;
    final theme = appearance.drawerTheme(Theme.of(context));
    final balances = budget?.accountBalances(store?.pending ?? const []) ?? {};
    final approvals = <String, int>{};
    for (final transaction in budget?.transactions ?? const <Json>[]) {
      final id = transaction['accountId'];
      if (transaction['accepted'] == false && id is String) {
        approvals.update(id, (count) => count + 1, ifAbsent: () => 1);
      }
    }
    final groups = <String, List<MapEntry<String, Json>>>{};
    final entries = budget?.accounts.entries.toList() ?? [];
    final order = {for (final (i, row) in entries.indexed) row.key: i};
    entries.sort((a, b) {
      final compare = ((a.value['sortableIndex'] as num?) ?? 0).compareTo(
        (b.value['sortableIndex'] as num?) ?? 0,
      );
      return compare == 0 ? order[a.key]!.compareTo(order[b.key]!) : compare;
    });
    for (final row in entries) {
      final label = row.value['hidden'] == true
          ? 'Closed Accounts'
          : row.value['onBudget'] == true
          ? 'On-Budget Accounts'
          : 'Off-Budget Accounts';
      groups.putIfAbsent(label, () => []).add(row);
    }
    int balance(List<MapEntry<String, Json>> accounts) =>
        accounts.fold(0, (sum, row) => sum + (balances[row.key] ?? 0));
    const amountStyle = TextStyle(
      fontSize: 15,
      letterSpacing: 0,
      fontWeight: FontWeight.w500,
      fontFeatures: [FontFeature.tabularFigures()],
    );
    Widget amount(int value) {
      final text = Text(
        _money(budget!, value),
        textAlign: TextAlign.end,
        softWrap: false,
        style: amountStyle.copyWith(
          color: value < 0
              ? BudgetAppearance.negativeText
              : theme.colorScheme.onSurface,
        ),
      );
      if (value >= 0) return text;
      return DecoratedBox(
        decoration: const ShapeDecoration(
          color: BudgetAppearance.negativeBadge,
          shape: StadiumBorder(),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
          child: text,
        ),
      );
    }

    Widget balanceLine(Widget label, int value) => LayoutBuilder(
      builder: (context, constraints) {
        final painter = TextPainter(
          text: TextSpan(text: _money(budget!, value), style: amountStyle),
          textDirection: Directionality.of(context),
          textScaler: MediaQuery.textScalerOf(context),
        )..layout();
        final amountWidth = painter.width + (value < 0 ? 16 : 0);
        painter.dispose();
        // At high text scales, keep the full amount together on its own line.
        if (amountWidth > constraints.maxWidth * .59) {
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              label,
              Align(
                alignment: AlignmentDirectional.centerEnd,
                child: FittedBox(fit: BoxFit.scaleDown, child: amount(value)),
              ),
            ],
          );
        }
        return Row(
          children: [
            Expanded(child: label),
            const SizedBox(width: 8),
            amount(value),
          ],
        );
      },
    );

    Widget accountLabel(MapEntry<String, Json> row) {
      final label = Text(
        row.value['accountName'] as String,
        style: const TextStyle(fontSize: 17),
      );
      final count = approvals[row.key];
      if (count == null) return label;
      final number = MaterialLocalizations.of(context).formatDecimal(count);
      return Row(
        children: [
          Tooltip(
            message: '${localized(context, 'Needs approval')} · $number',
            child: Badge(label: Text(number)),
          ),
          const SizedBox(width: 6),
          Expanded(child: label),
        ],
      );
    }

    final groupLine = Border(
      top: BorderSide(
        color: theme.listTileTheme.selectedTileColor ?? theme.dividerColor,
        width: 1.5,
      ),
    );
    // Set the drawer tile colors directly. The Material defaults can otherwise
    // inherit the scaffold’s light selection colors for these rows.
    final tiles = theme.listTileTheme;
    return Theme(
      data: theme,
      child: AnnotatedRegion<SystemUiOverlayStyle>(
        value: appearance.paleDrawer(theme.brightness)
            ? SystemUiOverlayStyle.dark
            : SystemUiOverlayStyle.light,
        child: Drawer(
          elevation: embedded ? 0 : null,
          width: embedded
              ? null
              : (MediaQuery.sizeOf(context).width * .86).clamp(0.0, 330.0),
          // Square, like the pages it opens.
          shape: const RoundedRectangleBorder(),
          child: DecoratedBox(
            decoration: BoxDecoration(
              gradient: appearance.drawerGradient(theme.brightness),
            ),
            // The rows paint their highlights on the nearest Material, which
            // has to be above the gradient.
            child: Material(
              type: MaterialType.transparency,
              child: SafeArea(
                child: ListView(
                  key: const PageStorageKey('budget-navigation-scroll'),
                  primary: false,
                  padding: const EdgeInsets.only(top: 8),
                  children: [
                    ListTile(
                      textColor: theme.colorScheme.onSurface,
                      iconColor: tiles.iconColor,
                      selectedColor: tiles.selectedColor,
                      selectedTileColor: tiles.selectedTileColor,
                      leading: const Icon(Icons.pie_chart_outline),
                      title: const LocalizedText('Budget'),
                      titleTextStyle: theme.textTheme.titleLarge,
                      minTileHeight: 56,
                      selected: tab == 0,
                      onTap: () => navigate(0),
                    ),
                    ListTile(
                      textColor: theme.colorScheme.onSurface,
                      iconColor: tiles.iconColor,
                      selectedColor: tiles.selectedColor,
                      selectedTileColor: tiles.selectedTileColor,
                      leading: const Icon(Icons.account_balance_outlined),
                      titleTextStyle: theme.textTheme.titleLarge,
                      minTileHeight: 56,
                      // The phone keeps this on one line, as the groups below
                      // have totals of their own.
                      title: budget == null || !embedded
                          ? const LocalizedText('All Accounts')
                          : balanceLine(
                              const LocalizedText('All Accounts'),
                              balance(entries),
                            ),
                      selected: tab == 1 && account == null,
                      onTap: () => navigate(1),
                    ),
                    for (final label in [
                      'On-Budget Accounts',
                      'Off-Budget Accounts',
                      'Closed Accounts',
                    ])
                      if (groups[label] case final group?)
                        ExpansionTile(
                          key: PageStorageKey(label),
                          tilePadding: const EdgeInsetsDirectional.only(
                            start: 14,
                            end: 10,
                          ),
                          title: balanceLine(
                            CapitalsText(
                              localized(context, label),
                              style: const TextStyle(
                                fontSize: 13,
                                letterSpacing: 0,
                                fontWeight: FontWeight.w500,
                              ),
                            ),
                            balance(group),
                          ),
                          minTileHeight: 48,
                          shape: groupLine,
                          collapsedShape: groupLine,
                          // Closed accounts start folded away, so they show how
                          // to unfold them.
                          showTrailingIcon: label == 'Closed Accounts',
                          initiallyExpanded:
                              label != 'Closed Accounts' ||
                              group.any((row) => row.key == account),
                          children: [
                            for (final row in group)
                              ListTile(
                                textColor: theme.colorScheme.onSurface,
                                iconColor: tiles.iconColor,
                                selectedColor: tiles.selectedColor,
                                selectedTileColor: tiles.selectedTileColor,
                                contentPadding:
                                    const EdgeInsetsDirectional.only(
                                      start: 14,
                                      end: 14,
                                    ),
                                minTileHeight: 44,
                                minVerticalPadding: 4,
                                title: balanceLine(
                                  accountLabel(row),
                                  balances[row.key] ?? 0,
                                ),
                                selected: tab == 1 && account == row.key,
                                onTap: () => navigate(1, row.key),
                              ),
                          ],
                        ),
                    if (savedBudgets case final catalog?)
                      ListTile(
                        textColor: theme.colorScheme.onSurface,
                        iconColor: tiles.iconColor,
                        selectedColor: tiles.selectedColor,
                        selectedTileColor: tiles.selectedTileColor,
                        leading: const Icon(Icons.folder_open),
                        title: const LocalizedText('Saved budgets'),
                        subtitle: Text(catalog.activeName),
                        enabled: server == null && !startingSync && !saving,
                        onTap: () {
                          if (!embedded) Navigator.of(context).pop();
                          _chooseBudget();
                        },
                      ),
                    if (budget != null)
                      ListTile(
                        textColor: theme.colorScheme.onSurface,
                        iconColor: tiles.iconColor,
                        selectedColor: tiles.selectedColor,
                        selectedTileColor: tiles.selectedTileColor,
                        leading: const Icon(Icons.event_repeat),
                        title: const LocalizedText('Scheduled transactions'),
                        onTap: () {
                          if (!embedded) Navigator.of(context).pop();
                          _openSchedules(budget);
                        },
                      ),
                    const Divider(),
                    ListTile(
                      textColor: theme.colorScheme.onSurface,
                      iconColor: tiles.iconColor,
                      selectedColor: tiles.selectedColor,
                      selectedTileColor: tiles.selectedTileColor,
                      leading: const Icon(Icons.sync),
                      title: const LocalizedText('Wi-Fi Sync'),
                      selected: tab == 2,
                      onTap: () => navigate(2),
                    ),
                    ListTile(
                      textColor: theme.colorScheme.onSurface,
                      iconColor: tiles.iconColor,
                      selectedColor: tiles.selectedColor,
                      selectedTileColor: tiles.selectedTileColor,
                      leading: const Icon(Icons.settings_outlined),
                      title: const LocalizedText('Settings'),
                      enabled: server == null && !startingSync,
                      onTap: () {
                        if (!embedded) Navigator.of(context).pop();
                        final budget = store;
                        Navigator.of(context).push<void>(
                          MaterialPageRoute(
                            builder: (context) => SettingsPage(
                              locations,
                              cloudSection: budget != null
                                  ? CloudSyncSettings(
                                      signedIn: _signedIn,
                                      signIn: _signIn,
                                      signOut: _signOut,
                                      syncNow: _syncNow,
                                      syncState: _syncState,
                                      preferences: budget.cloudPreferences,
                                      change: (provider, directions) async {
                                        await budget.cloudPreferences.change(
                                          provider,
                                          directions,
                                        );
                                        _backupAttempts.remove(provider);
                                        if (mounted) setState(() {});
                                        _updateDropboxWatch();
                                        if (_backupEnabled(budget, provider) &&
                                            budget.budget != null &&
                                            !backingUp) {
                                          _backupAttempts[provider] =
                                              _backupVersion(budget);
                                          await _backUp(
                                            budget,
                                            provider,
                                            interactive: true,
                                            reportFailure: true,
                                          );
                                        }
                                      },
                                      backUp: (provider) async {
                                        _backupAttempts[provider] =
                                            _backupVersion(budget);
                                        await _backUp(
                                          budget,
                                          provider,
                                          interactive: true,
                                          reportFailure: true,
                                        );
                                      },
                                    )
                                  : null,
                            ),
                          ),
                        );
                      },
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  void _openSchedules(Budget budget, {String? accountId}) {
    final current = store;
    if (accountId == null && current != null && _canEditCloud(current)) {
      unawaited(_editCloudBudget('enterScheduled'));
      return;
    }
    Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (context) => ScheduledTransactionsPage(
          budget: budget,
          formatAmount: (amount) => _money(budget, amount),
          accountId: accountId,
        ),
      ),
    );
  }

  Widget _welcome() => BudgetSetup(
    busy: saving || startingSync || dropboxBusy,
    googleDrive: CloudService.googleDrive.available,
    yandex: CloudService.yandexDisk.available,
    dropbox: Platform.isAndroid || Platform.isIOS,
    icloud: Platform.isIOS,
    select: (action) => _handleBudgetAction((action: action, id: null)),
  );

  Future<void> _openLocalBudget() async {
    final catalog = savedBudgets!;
    final id = await showDialog<String>(
      context: context,
      builder: (dialog) => SimpleDialog(
        title: const LocalizedText('Open a budget on this device'),
        children: [
          for (final saved in catalog.entries)
            if (saved.id != catalog.activeId)
              SimpleDialogOption(
                onPressed: () => Navigator.pop(dialog, saved.id),
                child: Text(localizedBudgetName(context, saved.name)),
              ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(dialog, ''),
            child: const LocalizedText('Browse for a budget snapshot'),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(dialog),
            child: const LocalizedText('Cancel'),
          ),
        ],
      ),
    );
    if (!mounted || id == null) return;
    await _handleBudgetAction(
      id.isEmpty
          ? (action: 'openSnapshot', id: null)
          : (action: 'switch', id: id),
    );
  }

  String _money(Budget budget, int amount) => formatMoney(budget, amount);

  String _inlineMoney(Budget budget, int amount) {
    final language = budget.currencyLocale?.split(RegExp('[-_]')).first;
    return isolateDisplayValue(
      _money(budget, amount),
      rtl: const {'ar', 'fa', 'he', 'ps', 'sd', 'ur'}.contains(language),
    );
  }

  Future<void> _chooseBudgetMonth() async {
    final today = DateTime.now();
    final selected = month;
    var year = selected.year;
    final picked = await showDialog<DateTime>(
      context: context,
      builder: (context) => StatefulBuilder(
        builder: (context, update) {
          final formats = MaterialLocalizations.of(context);
          final rtl = isRtlLanguage(context);
          return AlertDialog(
            title: const LocalizedText('Choose budget month'),
            content: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      IconButton(
                        tooltip: localized(context, 'Previous year'),
                        onPressed: () => update(() => year--),
                        icon: Icon(
                          rtl ? Icons.chevron_right : Icons.chevron_left,
                        ),
                      ),
                      Text(formats.formatYear(DateTime(year))),
                      IconButton(
                        tooltip: localized(context, 'Next year'),
                        onPressed: () => update(() => year++),
                        icon: Icon(
                          rtl ? Icons.chevron_left : Icons.chevron_right,
                        ),
                      ),
                    ],
                  ),
                  for (var number = 1; number <= 12; number++)
                    ListTile(
                      selected:
                          year == selected.year && number == selected.month,
                      title: Text(
                        formats.formatMonthYear(DateTime(year, number)),
                      ),
                      onTap: () =>
                          Navigator.pop(context, DateTime(year, number)),
                    ),
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const LocalizedText('Cancel'),
              ),
              TextButton(
                onPressed: () =>
                    Navigator.pop(context, DateTime(today.year, today.month)),
                child: const LocalizedText('This Month'),
              ),
            ],
          );
        },
      ),
    );
    if (mounted && picked != null) setState(() => month = picked);
  }

  Widget _budget(Budget budget, List<PendingEntry> pending) {
    final key = dateKey(month).substring(0, 7);
    final summary = budget.monthSummary(key, pending);
    final groups = <(String?, String), List<CategoryBalance>>{};
    for (final category in summary.categories) {
      groups
          .putIfAbsent((
            budget.categoryGroupIds[category.id],
            budget.categoryGroups[category.id]!,
          ), () => [])
          .add(category);
    }
    final colors = Theme.of(context).colorScheme;
    final orderedGroups = [
      ...groups.entries.where((group) => group.key.$1 == debtCategoryGroup),
      ...groups.entries.where((group) => group.key.$1 != debtCategoryGroup),
    ];
    return Column(
      children: [
        ListTile(
          dense: true,
          contentPadding: const EdgeInsets.symmetric(horizontal: 20),
          title: const LocalizedText('Available to Budget'),
          trailing: Text(
            _money(budget, summary.available),
            style: TextStyle(
              fontSize: 18,
              fontWeight: FontWeight.w700,
              color: BudgetAppearance.amount(colors, summary.available),
            ),
          ),
        ),
        const Divider(height: 1),
        Expanded(
          child: LayoutBuilder(
            builder: (context, constraints) {
              if (MediaQuery.sizeOf(context).width >= AppLayout.mediumWindow &&
                  constraints.maxWidth >= AppLayout.table) {
                final current = store;
                final canShowDetail =
                    constraints.maxWidth >= AppLayout.tableWithDetail;
                final budgetId = savedBudgets?.activeId;
                final selection = canShowDetail
                    ? summary.categories
                          .where(
                            (row) =>
                                selectedBudgetCategory == (budgetId, row.id),
                          )
                          .firstOrNull
                    : null;
                final table = BudgetTable(
                  groups: orderedGroups,
                  collapsed: collapsedBudgetGroups,
                  toggleGroup: (group) => setState(() {
                    if (!collapsedBudgetGroups.remove(group)) {
                      collapsedBudgetGroups.add(group);
                    }
                  }),
                  categoryName: (row) =>
                      localizedCategory(context, budget, row.id),
                  selectedCategory: selection?.id,
                  dismiss: selection == null
                      ? null
                      : () => setState(() => selectedBudgetCategory = null),
                  formatAmount: (amount) => _money(budget, amount),
                  openCategory: (row) {
                    if (canShowDetail) {
                      setState(
                        () => selectedBudgetCategory = (budgetId, row.id),
                      );
                    } else {
                      _showCategory(budget, row, key, pending);
                    }
                  },
                  editAllocation: current != null && _canEditCloud(current)
                      ? (row) => _editCloudBudget(
                          'allocation',
                          categoryId: row.id,
                          editMonth: DateTime.parse('$key-01'),
                        )
                      : null,
                );
                return Row(
                  children: [
                    Expanded(child: table),
                    if (selection != null) ...[
                      const VerticalDivider(width: 1),
                      SizedBox(
                        width: AppLayout.detailPane,
                        child: _categoryDetail(
                          context,
                          budget,
                          selection,
                          key,
                          pending,
                          close: () =>
                              setState(() => selectedBudgetCategory = null),
                          embedded: true,
                        ),
                      ),
                    ],
                  ],
                );
              }
              return ListView(
                // Room to scroll the last row clear of the button.
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 88),
                children: [
                  for (final group in orderedGroups)
                    ExpansionTile(
                      key: PageStorageKey(group.key),
                      tilePadding: const EdgeInsets.symmetric(horizontal: 4),
                      shape: const Border(),
                      collapsedShape: const Border(),
                      textColor: colors.primary,
                      collapsedTextColor: colors.primary,
                      minTileHeight: 48,
                      showTrailingIcon: false,
                      title: SectionTitle(
                        BudgetLocalizations.maybeOf(context)
                                ?.category(group.key.$1, group.key.$2) ??
                            group.key.$2,
                      ),
                      initiallyExpanded: true,
                      children: [
                        const SectionRule(),
                        for (final row in group.value) ...[
                          LayoutBuilder(
                            builder: (context, constraints) => ListTile(
                              minTileHeight: 56,
                              contentPadding: const EdgeInsets.symmetric(
                                horizontal: 4,
                              ),
                              title: Text(
                                localizedCategory(context, budget, row.id),
                                style: const TextStyle(fontSize: 18),
                              ),
                              onTap: () =>
                                  _showCategory(budget, row, key, pending),
                              trailing: ConstrainedBox(
                                constraints: BoxConstraints(
                                  maxWidth: constraints.maxWidth * .45,
                                ),
                                child: Text(
                                  '${_money(budget, row.balance)}${row.carriesOverspending ? (Directionality.of(context) == TextDirection.rtl ? ' ←' : ' →') : ''}',
                                  textAlign: TextAlign.end,
                                  semanticsLabel: row.carriesOverspending
                                      ? localizedMessage(
                                          context,
                                          '{0} carries into next month',
                                          [_money(budget, row.balance)],
                                        )
                                      : null,
                                  style: TextStyle(
                                    fontSize: 18,
                                    fontWeight: FontWeight.w700,
                                    fontFeatures: const [
                                      FontFeature.tabularFigures(),
                                    ],
                                    color: BudgetAppearance.amount(
                                      colors,
                                      row.balance,
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ),
                          const Divider(height: 1),
                        ],
                      ],
                    ),
                ],
              );
            },
          ),
        ),
      ],
    );
  }

  Future<void> _showCategory(
    Budget budget,
    CategoryBalance category,
    String month,
    List<PendingEntry> pending,
  ) => Navigator.of(context).push<void>(
    MaterialPageRoute(
      builder: (context) => _categoryDetail(
        context,
        budget,
        category,
        month,
        pending,
        close: () => Navigator.of(context).pop(),
      ),
    ),
  );

  Widget _detailAmount(Budget budget, int amount) => Text(
    _money(budget, amount),
    style: TextStyle(
      fontSize: 17,
      fontWeight: FontWeight.w700,
      fontFeatures: const [FontFeature.tabularFigures()],
      color: BudgetAppearance.amount(Theme.of(context).colorScheme, amount),
    ),
  );

  Widget _categoryDetail(
    BuildContext context,
    Budget budget,
    CategoryBalance category,
    String month,
    List<PendingEntry> pending, {
    required VoidCallback close,
    bool embedded = false,
  }) {
    final items =
        <({String date, String title, int amount, VoidCallback open})>[];
    for (final row in budget.transactions) {
      final date = row['date'] as String;
      if (!date.startsWith(month) ||
          budget.accounts[row['accountId']]?['onBudget'] != true) {
        continue;
      }
      final lines = rows(row['subTransactions']).where(live).toList();
      for (final line in lines.isEmpty ? [row] : lines) {
        if (line['categoryId'] == category.id) {
          items.add((
            date: date,
            title: localizedTransactionTitle(context, budget, row),
            amount: snapshotAmount(line['amount']),
            open: () => _showTransaction(
              budget,
              row,
              localizedTransactionTitle(context, budget, row),
            ),
          ));
        }
      }
    }
    for (final entry in pending.where((row) => row.date.startsWith(month))) {
      final onBudget = budget.accounts[entry.account]?['onBudget'] == true;
      final target = entry.targetAccount;
      if (entry.category == category.id &&
          (onBudget ||
              (target != null &&
                  budget.accounts[target]?['onBudget'] == true))) {
        items.add((
          date: entry.date,
          title: target == null ? entry.payee : localized(context, 'Transfer'),
          amount: onBudget ? entry.amount : -entry.amount,
          open: () => _showPendingCategoryEntry(budget, entry),
        ));
      }
      if (!onBudget) continue;
      for (final split in entry.splits.where(
        (line) => line.category == category.id,
      )) {
        items.add((
          date: entry.date,
          title: entry.payee,
          amount: split.amount,
          open: () => _showPendingCategoryEntry(budget, entry),
        ));
      }
    }
    items.sort((a, b) => b.date.compareTo(a.date));
    final current = store;
    final canEdit =
        current != null &&
        _canEditCloud(current) &&
        !category.id.contains('/__');
    return Scaffold(
      appBar: AppBar(
        automaticallyImplyLeading: !embedded,
        title: Text(
          localizedCategory(context, budget, category.id),
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
        ),
        actions: [
          if (embedded) CloseButton(onPressed: close),
          if (server == null &&
              !saving &&
              !startingSync &&
              budget.accounts.values.any(
                (row) => row['hidden'] != true && row['onBudget'] == true,
              ))
            IconButton(
              tooltip: localized(context, 'Add transaction in this category'),
              icon: const Icon(Icons.add),
              onPressed: () {
                if (!embedded) close();
                unawaited(_saveEntry(category: category.id));
              },
            ),
        ],
      ),
      body: ListView(
        key: ValueKey((category.id, month)),
        primary: !embedded,
        children: [
          if (embedded)
            ListTile(
              dense: true,
              title: Text(
                MaterialLocalizations.of(context)
                    .formatMonthYear(DateTime.parse('$month-01')),
              ),
            ),
          ListTile(
            title: const LocalizedText('Balance'),
            trailing: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                _detailAmount(budget, category.balance),
                if (canEdit && category.balance < 0) ...[
                  const SizedBox(width: 8),
                  Tooltip(
                    message: localized(context, 'Cover Overspending'),
                    child: const Icon(Icons.swap_horiz, size: 18),
                  ),
                ],
              ],
            ),
            onTap: canEdit && category.balance < 0
                ? () {
                    if (!embedded) close();
                    unawaited(
                      _editCloudBudget(
                        'coverOverspending',
                        categoryId: category.id,
                        editMonth: DateTime.parse('$month-01'),
                      ),
                    );
                  }
                : null,
          ),
          ListTile(
            title: const LocalizedText('Budgeted'),
            trailing: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                _detailAmount(budget, category.budgeted),
                if (canEdit) ...[
                  const SizedBox(width: 8),
                  Tooltip(
                    message: localized(context, 'Set allocation'),
                    child: const Icon(Icons.edit_outlined, size: 18),
                  ),
                ],
              ],
            ),
            onTap: canEdit
                ? () {
                    if (!embedded) close();
                    unawaited(
                      _editCloudBudget(
                        'allocation',
                        categoryId: category.id,
                        editMonth: DateTime.parse('$month-01'),
                      ),
                    );
                  }
                : null,
          ),
          ListTile(
            title: const LocalizedText('Activity'),
            trailing: _detailAmount(budget, category.activity),
          ),
          if (canEdit)
            ListTile(
              leading: const Icon(Icons.swap_horiz),
              title: const LocalizedText('Move money'),
              onTap: () {
                if (!embedded) close();
                unawaited(
                  _editCloudBudget(
                    'moveMoney',
                    categoryId: category.id,
                    editMonth: DateTime.parse('$month-01'),
                  ),
                );
              },
            ),
          const Divider(),
          if (items.isEmpty)
            const ListTile(title: LocalizedText('No transactions this month')),
          for (final (index, item) in items.indexed) ...[
            if (embedded && (index == 0 || items[index - 1].date != item.date))
              ListTile(
                dense: true,
                title: Text(
                  MaterialLocalizations.of(context)
                      .formatShortDate(DateTime.parse(item.date)),
                ),
              ),
            ListTile(
              title: Text(
                item.title.isEmpty
                    ? localized(context, 'Transaction')
                    : item.title,
              ),
              subtitle: embedded
                  ? null
                  : Text(
                      MaterialLocalizations.of(context)
                          .formatShortDate(DateTime.parse(item.date)),
                    ),
              trailing: _detailAmount(budget, item.amount),
              onTap: item.open,
            ),
          ],
        ],
      ),
    );
  }

  Future<void> _showPendingCategoryEntry(
    Budget budget,
    PendingEntry entry,
  ) async {
    final current = store;
    final latest = current?.pending
        .where((row) => row.id == entry.id)
        .firstOrNull;
    if (current == null || latest == null) return;
    final sent = current.sent.contains(latest.id);
    final target = latest.targetAccount;
    String accountName(String id) =>
        budget.accounts[id]?['accountName'] as String? ??
        localized(context, 'Account');
    final edit = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(
          target != null
              ? localizedMessage(context, 'Transfer : {0}', [
                  accountName(target),
                ])
              : latest.payee.isEmpty
              ? localized(context, 'Transaction')
              : latest.payee,
        ),
        content: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(_money(budget, latest.amount)),
              Text(
                MaterialLocalizations.of(context)
                    .formatShortDate(DateTime.parse(latest.date)),
              ),
              Text(accountName(latest.account)),
              LocalizedText(sent ? 'Sent' : 'Queued'),
              LocalizedText(latest.cleared ? 'Cleared' : 'Uncleared'),
              if (latest.flag case final String flag)
                Text(
                  localizedMessage(context, '{0} flag', [
                    localized(context, flag),
                  ]),
                ),
              if (latest.checkNumber.isNotEmpty)
                Text(
                  '${localized(context, 'Check number')}: ${latest.checkNumber}',
                ),
              if (latest.category case final String category)
                Text(localizedCategory(context, budget, category)),
              if (latest.memo.isNotEmpty) Text(latest.memo),
              for (final split in latest.splits)
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(
                    localizedCategory(context, budget, split.category),
                  ),
                  subtitle: split.memo.isEmpty ? null : Text(split.memo),
                  trailing: Text(_money(budget, split.amount)),
                ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const LocalizedText('Close'),
          ),
          if (!sent && !saving && !startingSync && server == null)
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const LocalizedText('Edit'),
            ),
        ],
      ),
    );
    if (edit != true ||
        !mounted ||
        !identical(store, current) ||
        current.sent.contains(latest.id) ||
        saving ||
        startingSync ||
        server != null) {
      return;
    }
    final editable = current.pending
        .where((row) => row.id == latest.id)
        .firstOrNull;
    if (editable != null) await _saveEntry(original: editable);
  }

  _RegisterRow _snapshotRegisterRow(Budget budget, Json row) => (
    date: row['date'] as String,
    title: localizedTransactionTitle(context, budget, row),
    account: row['accountId'] as String,
    amount: snapshotAmount(row['amount']),
    pending: null,
    transaction: row,
  );

  bool Function(_RegisterRow) _registerFilterFor(Budget budget) {
    final query = registerSearch.text.trim().toLowerCase();
    final formats = MaterialLocalizations.of(context);
    final bounds = registerDates.bounds(DateTime.now());
    return (row) {
      if (account != null && row.account != account ||
          hideReconciled && row.transaction?['cleared'] == 'Reconciled' ||
          bounds != null &&
              (row.date.compareTo(bounds.$1) < 0 ||
                  row.date.compareTo(bounds.$2) >= 0) ||
          registerFilter == _RegisterFilter.approval &&
              row.transaction?['accepted'] != false ||
          registerFilter == _RegisterFilter.pending && row.pending == null) {
        return false;
      }
      if (query.isEmpty) return true;
      final pending = row.pending;
      final transaction = row.transaction;
      String categoryLabel(Object? id) =>
          id is String ? localizedCategory(context, budget, id) : '';
      final fields = [
        row.title,
        row.date,
        formats.formatShortDate(DateTime.parse(row.date)),
        money(row.amount),
        _money(budget, row.amount),
        budget.accounts[row.account]?['accountName'],
        pending?.memo ?? transaction?['memo'],
        pending?.checkNumber ?? transaction?['checkNumber'],
        categoryLabel(pending?.category ?? transaction?['categoryId']),
        budget.categoryNames[pending?.category ?? transaction?['categoryId']],
        for (final split in pending?.splits ?? const <PendingSplit>[]) ...[
          split.memo,
          categoryLabel(split.category),
        ],
        for (final split in rows(
          transaction?['subTransactions'],
        ).where(live)) ...[split['memo'], categoryLabel(split['categoryId'])],
      ];
      return fields.any(
        (field) => field?.toString().toLowerCase().contains(query) ?? false,
      );
    };
  }

  List<_RegisterRow> _registerRows(Budget budget, BudgetStore data) {
    final key = (
      budget: budget,
      pending: data.pending,
      account: account,
      newestFirst: newestTransactionsFirst,
      locale: Localizations.localeOf(context),
    );
    if (key == cachedRegisterKey) return cachedRegisterRows;

    final entries =
        <_RegisterRow>[
          for (final row in budget.transactions)
            if (account == null || row['accountId'] == account)
              _snapshotRegisterRow(budget, row),
          for (final row in data.pending)
            if (account == null || row.account == account)
              (
                date: row.date,
                title: row.targetAccount != null
                    ? localizedMessage(context, 'Transfer : {0}', [
                        budget.accounts[row.targetAccount]?['accountName']
                                as String? ??
                            localized(context, 'Account'),
                      ])
                    : row.payee.isEmpty
                    ? localized(context, 'Transaction')
                    : row.payee,
                account: row.account,
                amount: row.amount,
                pending: row,
                transaction: null,
              ),
          for (final row in data.pending)
            if (row.targetAccount != null &&
                (account == null || row.targetAccount == account))
              (
                date: row.date,
                title: localizedMessage(context, 'Transfer : {0}', [
                  budget.accounts[row.account]?['accountName'] as String? ??
                      localized(context, 'Account'),
                ]),
                account: row.targetAccount!,
                amount: -row.amount,
                pending: row,
                transaction: null,
              ),
        ]..sort(
          (a, b) => newestTransactionsFirst
              ? b.date.compareTo(a.date)
              : a.date.compareTo(b.date),
        );
    cachedRegisterKey = key;
    return cachedRegisterRows = entries;
  }

  /// A transaction on the phone: payee and memo, then amount and category.
  Widget _phoneRegisterRow(
    Budget budget,
    _RegisterRow row, {
    required String? status,
    required Widget? flag,
    required Widget clearing,
    required VoidCallback? onTap,
    required VoidCallback? onLongPress,
  }) {
    final colors = Theme.of(context).colorScheme;
    final pending = row.pending;
    final synced = row.transaction;
    final memo = (pending?.memo ?? synced?['memo'] as String? ?? '').trim();
    final categoryId = pending?.category ?? synced?['categoryId'] as String?;
    final transfer =
        pending?.targetAccount != null || synced?['targetAccountId'] != null;
    final category =
        (pending?.splits.isNotEmpty ?? false) || categoryId == splitCategory
        ? localized(context, 'Split')
        : categoryId == null &&
              (transfer || budget.accounts[row.account]?['onBudget'] != true)
        ? ''
        : localizedCategory(context, budget, categoryId);
    final details = [
      if (account == null)
        budget.accounts[row.account]?['accountName'] as String? ??
            localized(context, 'Account'),
      ?status,
      if (memo.isNotEmpty) memo,
    ].join(' · ');
    final small = TextStyle(fontSize: 14, color: colors.onSurfaceVariant);
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        ListTile(
          contentPadding: const EdgeInsetsDirectional.only(start: 14, end: 20),
          minLeadingWidth: 18,
          horizontalTitleGap: 10,
          minTileHeight: 64,
          leading: clearing,
          title: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  if (flag != null) ...[flag, const SizedBox(width: 4)],
                  Expanded(
                    child: Text(
                      row.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 18),
                    ),
                  ),
                  const SizedBox(width: 8),
                  ConstrainedBox(
                    constraints: BoxConstraints(
                      maxWidth: MediaQuery.sizeOf(context).width * .42,
                    ),
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(
                        _money(budget, row.amount),
                        style: TextStyle(
                          fontSize: 18,
                          fontWeight: FontWeight.w700,
                          fontFeatures: const [FontFeature.tabularFigures()],
                          color: BudgetAppearance.amount(colors, row.amount),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
              // The category sits under the amount and the memo has the rest.
              if (details.isNotEmpty || category.isNotEmpty)
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        details,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: small,
                      ),
                    ),
                    if (category.isNotEmpty) ...[
                      const SizedBox(width: 8),
                      ConstrainedBox(
                        constraints: BoxConstraints(
                          maxWidth:
                              MediaQuery.sizeOf(context).width *
                              (details.isEmpty ? .7 : .5),
                        ),
                        child: Text(
                          category,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          textAlign: TextAlign.end,
                          style: small,
                        ),
                      ),
                    ],
                  ],
                ),
            ],
          ),
          onTap: onTap,
          onLongPress: onLongPress,
        ),
        const Divider(height: 1, indent: 16, endIndent: 16),
      ],
    );
  }

  /// The account's balances in two bands across the top of the phone.
  Widget _balanceBands(Budget budget, int cleared, int uncleared) {
    final bands = BudgetAppearance.balanceBands(context);
    final working = cleared + uncleared;
    Widget balance(String label, int value) => Expanded(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8),
        child: MergeSemantics(
          child: Column(
            children: [
              FittedBox(
                fit: BoxFit.scaleDown,
                child: CapitalsText(
                  localized(context, label),
                  style: const TextStyle(color: Colors.white, fontSize: 15),
                ),
              ),
              FittedBox(
                fit: BoxFit.scaleDown,
                child: Text(
                  _money(budget, value),
                  style: TextStyle(
                    fontSize: 16,
                    fontWeight: FontWeight.w700,
                    color: value < 0
                        ? BudgetAppearance.negativeOnBand
                        : value > 0
                        ? BudgetAppearance.positiveOnBand
                        : Colors.white,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
    return Column(
      children: [
        ColoredBox(
          color: bands.cleared,
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 8),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                balance('Cleared Balance', cleared),
                balance('Uncleared Transactions', uncleared),
              ],
            ),
          ),
        ),
        ColoredBox(
          color: working < 0 ? bands.negative : bands.positive,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
            child: MergeSemantics(
              child: Row(
                children: [
                  Expanded(
                    child: FittedBox(
                      alignment: AlignmentDirectional.centerStart,
                      fit: BoxFit.scaleDown,
                      child: CapitalsText(
                        localized(context, 'Working Balance'),
                        suffix: ':',
                        style: const TextStyle(
                          color: Colors.white,
                          fontSize: 16,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                    ),
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: FittedBox(
                      alignment: AlignmentDirectional.centerEnd,
                      fit: BoxFit.scaleDown,
                      child: Text(
                        _money(budget, working),
                        style: const TextStyle(
                          color: Colors.white,
                          fontSize: 36,
                          fontWeight: FontWeight.w400,
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }

  /// The register's date range, order and filters.
  Widget _registerTools(bool phone) {
    // Smaller on a phone, where they share one line.
    final small = phone ? const TextStyle(fontSize: 13) : null;
    final tools = <Widget>[
      PopupMenuButton<_RegisterDateRange>(
        initialValue: registerDates,
        onSelected: (value) => setState(() => registerDates = value),
        itemBuilder: (context) => [
          for (final option in _RegisterDateRange.values)
            PopupMenuItem(
              value: option,
              child: LocalizedText(option.label),
            ),
        ],
        child: Padding(
          padding: EdgeInsets.symmetric(
            horizontal: phone ? 4 : 8,
            vertical: 12,
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              LocalizedText(registerDates.label, style: small),
              const Icon(Icons.arrow_drop_down),
            ],
          ),
        ),
      ),
      TextButton.icon(
        style: phone
            ? TextButton.styleFrom(
                padding: const EdgeInsets.symmetric(horizontal: 6),
              )
            : null,
        icon: Icon(
          newestTransactionsFirst
              ? Icons.arrow_downward
              : Icons.arrow_upward,
        ),
        label: LocalizedText(
          newestTransactionsFirst ? 'Newest first' : 'Oldest first',
          style: small,
        ),
        onPressed: () => setState(
          () => newestTransactionsFirst = !newestTransactionsFirst,
        ),
      ),
      FilterChip(
        label: LocalizedText('Hide reconciled', style: small),
        labelPadding: phone
            ? const EdgeInsets.symmetric(horizontal: 2)
            : null,
        padding: phone ? const EdgeInsets.all(6) : null,
        selected: hideReconciled,
        onSelected: (value) => setState(() => hideReconciled = value),
      ),
      if (registerFilter != _RegisterFilter.all)
        TextButton.icon(
          onPressed: () =>
              setState(() => registerFilter = _RegisterFilter.all),
          icon: const Icon(Icons.close),
          label: LocalizedText(registerFilter.label),
        ),
    ];
    if (!phone) {
      return Wrap(
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: 8,
        children: tools,
      );
    }
    // Longer translations scroll sideways rather than taking a second line.
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.symmetric(horizontal: 12),
        child: Row(children: tools),
      ),
    );
  }

  Widget _register(Budget budget, BudgetStore data) {
    final entries = _registerRows(budget, data);
    final approvalCount = entries
        .where((row) => row.transaction?['accepted'] == false)
        .length;
    final query = registerSearch.text.trim().toLowerCase();
    final formats = MaterialLocalizations.of(context);
    final visible = entries.where(_registerFilterFor(budget)).toList();
    final budgetId = savedBudgets?.activeId;
    final selection = selectedRegisterTransaction;
    final selected = visible.where((row) {
      final id = row.transaction?['entityId'];
      return id is String && selection == (budgetId, id);
    }).firstOrNull;
    if (selection != null && selected == null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && selectedRegisterTransaction == selection) {
          setState(() => selectedRegisterTransaction = null);
        }
      });
    }
    final totals = budget.accountTotals(account, data.pending);
    final working = totals.cleared + totals.uncleared;
    final accountGroups = <String, List<MapEntry<String, Json>>>{};
    for (final row in budget.accounts.entries) {
      final label = row.value['hidden'] == true
          ? 'Closed accounts'
          : row.value['onBudget'] == true
          ? 'Budget accounts'
          : 'Off-budget accounts';
      accountGroups.putIfAbsent(label, () => []).add(row);
    }
    final phone = MediaQuery.sizeOf(context).width < AppLayout.mediumWindow;
    return Column(
      children: [
        // The phone's drawer lists the accounts, and its bar names this one.
        if (phone)
          _balanceBands(budget, totals.cleared, totals.uncleared)
        else ...[
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: DropdownButton<String>(
              isExpanded: true,
              value: account,
              hint: const LocalizedText('All accounts'),
              items: [
                const DropdownMenuItem(
                  value: null,
                  child: LocalizedText('All accounts'),
                ),
                for (final label in [
                  'Budget accounts',
                  'Off-budget accounts',
                  'Closed accounts',
                ])
                  if (accountGroups[label] case final group?) ...[
                    DropdownMenuItem(
                      value: label,
                      enabled: false,
                      child: Text(
                        localized(context, label),
                        style: Theme.of(context).textTheme.labelMedium,
                      ),
                    ),
                    for (final row in group)
                      DropdownMenuItem(
                        value: row.key,
                        child: Text(row.value['accountName'] as String),
                      ),
                  ],
              ],
              onChanged: (next) => setState(() => account = next),
            ),
          ),
          Text(
            _money(budget, working),
            style: Theme.of(context).textTheme.headlineSmall,
          ),
          Wrap(
            alignment: WrapAlignment.center,
            spacing: 16,
            children: [
              Text(
                '${localized(context, 'Cleared Balance')} ${_inlineMoney(budget, totals.cleared)}',
              ),
              Text(
                '${localized(context, 'Uncleared Transactions')} ${_inlineMoney(budget, totals.uncleared)}',
              ),
            ],
          ),
        ],
        if (approvalCount > 0)
          ListTile(
            dense: true,
            leading: const Icon(Icons.info_outline),
            title: Text(
              '${localized(context, 'Needs approval')} · ${formats.formatDecimal(approvalCount)}',
            ),
            trailing: TextButton(
              onPressed: () => setState(() {
                if (registerFilter == _RegisterFilter.approval) {
                  registerFilter = _RegisterFilter.all;
                } else {
                  registerSearch.clear();
                  registerDates = _RegisterDateRange.all;
                  hideReconciled = false;
                  registerFilter = _RegisterFilter.approval;
                }
              }),
              child: LocalizedText(
                registerFilter == _RegisterFilter.approval
                    ? 'Show all'
                    : 'Show',
              ),
            ),
          ),
        if (!phone || _showRegisterTools) ...[
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: TextField(
              controller: registerSearch,
              decoration: InputDecoration(
                prefixIcon: const Icon(Icons.search),
                hintText: localized(context, 'Search transactions'),
                suffixIcon: PopupMenuButton<_RegisterFilter>(
                  tooltip: localized(context, 'Filter transactions'),
                  initialValue: registerFilter,
                  icon: const Icon(Icons.filter_list),
                  onSelected: (value) => setState(() => registerFilter = value),
                  itemBuilder: (context) => [
                    for (final option in _RegisterFilter.values)
                      PopupMenuItem(
                        value: option,
                        child: LocalizedText(option.label),
                      ),
                  ],
                ),
              ),
              onChanged: (_) => setState(() {}),
            ),
          ),
          _registerTools(phone),
        ],
        Expanded(
          child: visible.isEmpty
              ? Center(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      LocalizedText(
                        entries.isEmpty
                            ? 'No transactions'
                            : 'No matching transactions',
                      ),
                      if (query.isNotEmpty ||
                          registerFilter != _RegisterFilter.all ||
                          registerDates != _RegisterDateRange.all ||
                          hideReconciled)
                        TextButton(
                          onPressed: () => setState(() {
                            registerSearch.clear();
                            registerFilter = _RegisterFilter.all;
                            registerDates = _RegisterDateRange.all;
                            hideReconciled = false;
                          }),
                          child: const LocalizedText(
                            'Clear search and filters',
                          ),
                        ),
                    ],
                  ),
                )
              : LayoutBuilder(
                  builder: (context, constraints) {
                    final supportsDetail =
                        constraints.maxWidth >= AppLayout.tableWithDetail;
                    final showDetail = supportsDetail && selected != null;
                    final tableWidth =
                        constraints.maxWidth -
                        (showDetail
                            ? AppLayout.divider + AppLayout.detailPane
                            : 0.0);
                    final tablet =
                        MediaQuery.sizeOf(context).width >=
                            AppLayout.mediumWindow &&
                        tableWidth >= AppLayout.table;
                    final separateCategory =
                        tablet && tableWidth >= AppLayout.tableWithCategory;
                    final separateAccount = separateCategory && account == null;
                    final rowKeys = [
                      for (final row in visible)
                        if (row.transaction?['entityId'] case final String id)
                          ValueKey(('synced', id, row.account))
                        else if (row.pending case final pending?)
                          ValueKey(('pending', pending.id, row.account))
                        else
                          null,
                    ];
                    final rowIndexes = {
                      for (final (index, key) in rowKeys.indexed) ?key: index,
                    };
                    final register = ListView.builder(
                      key: PageStorageKey((
                        'register-scroll',
                        budgetId,
                        account,
                      )),
                      padding: const EdgeInsets.only(bottom: 96),
                      itemCount: visible.length,
                      findChildIndexCallback: (key) => rowIndexes[key],
                      itemBuilder: (context, index) {
                        final row = visible[index];
                        final pending = row.pending;
                        final sent = data.sent.contains(pending?.id);
                        final flag = pending?.flag ?? row.transaction?['flag'];
                        final pendingStatus = pending != null
                            ? localized(context, sent ? 'Sent' : 'Queued')
                            : row.transaction?['accepted'] == false
                            ? localized(context, 'Needs approval')
                            : null;
                        final clearing = switch (row.transaction?['cleared']) {
                          'Reconciled' => ('Reconciled', Icons.lock_outline),
                          'Cleared' => ('Cleared', Icons.check_circle_outline),
                          _
                              when pending?.cleared == true &&
                                  pending?.account == row.account =>
                            ('Cleared', Icons.check_circle_outline),
                          _ => ('Uncleared', Icons.radio_button_unchecked),
                        };
                        final clearingLabel = localized(context, clearing.$1);
                        final flagIcon = flag == null
                            ? null
                            : Icon(
                                Icons.flag,
                                color: flagColors[flag],
                                semanticLabel: localizedMessage(
                                  context,
                                  '{0} flag',
                                  [localized(context, flag.toString())],
                                ),
                              );
                        final clearingIcon = Tooltip(
                          message: clearingLabel,
                          excludeFromSemantics: true,
                          child: Icon(
                            clearing.$2,
                            size: 18,
                            color: clearing.$1 == 'Uncleared'
                                ? null
                                : BudgetAppearance.positive(
                                    Theme.of(context).colorScheme,
                                  ),
                            semanticLabel: clearingLabel,
                          ),
                        );
                        final transactionId =
                            row.transaction?['entityId'] as String?;
                        final isSelected =
                            showDetail &&
                            transactionId != null &&
                            selection == (budgetId, transactionId);
                        final VoidCallback? onTap =
                            pending != null &&
                                !sent &&
                                !saving &&
                                server == null
                            ? () => _saveEntry(original: pending)
                            : row.transaction == null
                            ? null
                            : supportsDetail && transactionId != null
                            ? () => setState(
                                () => selectedRegisterTransaction = (
                                  budgetId,
                                  transactionId,
                                ),
                              )
                            : () => _showTransaction(
                                budget,
                                row.transaction!,
                                row.title,
                              );
                        final VoidCallback? onLongPress =
                            pending != null &&
                                !sent &&
                                !saving &&
                                server == null
                            ? () => _removeQueued(pending)
                            : null;
                        if (tablet) {
                          final accountName =
                              budget.accounts[row.account]?['accountName']
                                  as String? ??
                              localized(context, 'Account');
                          final categoryId =
                              pending?.category ??
                              row.transaction?['categoryId'] as String?;
                          final categoryName =
                              (pending?.splits.isNotEmpty ?? false) ||
                                  categoryId == splitCategory
                              ? localized(context, 'Split')
                              : localizedCategory(context, budget, categoryId);
                          final metadata = [
                            if (!separateAccount && account == null)
                              accountName,
                            if (!separateCategory) categoryName,
                            ?pendingStatus,
                          ];
                          return Material(
                            key: rowKeys[index],
                            color: isSelected
                                ? BudgetAppearance.selection(context)
                                : Colors.transparent,
                            child: Semantics(
                              selected: isSelected,
                              child: InkWell(
                                focusColor: Theme.of(context)
                                    .colorScheme
                                    .primary
                                    .withValues(alpha: .18),
                                onTap: onTap,
                                onLongPress: onLongPress,
                                child: Column(
                                  children: [
                                    RegisterColumns(
                                      date: Text(
                                        formats.formatShortDate(
                                          DateTime.parse(row.date),
                                        ),
                                      ),
                                      payee: Column(
                                        crossAxisAlignment:
                                            CrossAxisAlignment.start,
                                        children: [
                                          Row(
                                            children: [
                                              if (flagIcon != null) ...[
                                                flagIcon,
                                                const SizedBox(width: 4),
                                              ],
                                              Expanded(child: Text(row.title)),
                                            ],
                                          ),
                                          if (metadata.isNotEmpty)
                                            Text(
                                              metadata.join(' · '),
                                              style: Theme.of(context)
                                                  .textTheme
                                                  .bodySmall,
                                            ),
                                        ],
                                      ),
                                      account: separateAccount
                                          ? Text(accountName)
                                          : null,
                                      category: separateCategory
                                          ? Text(categoryName)
                                          : null,
                                      amount: Text(
                                        _money(budget, row.amount),
                                        semanticsLabel:
                                            '${row.title}, ${localized(context, 'Amount')}, ${_money(budget, row.amount)}',
                                      ),
                                      clearing: clearingIcon,
                                    ),
                                    const Divider(height: 1),
                                  ],
                                ),
                              ),
                            ),
                          );
                        }
                        final tile = _phoneRegisterRow(
                          budget,
                          row,
                          status: pendingStatus,
                          flag: flagIcon,
                          clearing: clearingIcon,
                          onTap: onTap,
                          onLongPress: onLongPress,
                        );
                        final day = row.date.substring(0, 10);
                        if (index > 0 &&
                            visible[index - 1].date.startsWith(day)) {
                          return KeyedSubtree(key: rowKeys[index], child: tile);
                        }
                        return Column(
                          key: rowKeys[index],
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            SectionHeading(
                              formats.formatShortDate(DateTime.parse(day)),
                            ),
                            tile,
                          ],
                        );
                      },
                    );
                    final theme = Theme.of(context);
                    final registerPane = Column(
                      children: [
                        if (tablet)
                          Material(
                            color: theme.colorScheme.surfaceContainerHighest,
                            child: DefaultTextStyle(
                              style: theme.textTheme.labelLarge!,
                              child: RegisterColumns.heading(
                                showAccount: separateAccount,
                                showCategory: separateCategory,
                              ),
                            ),
                          ),
                        Expanded(
                          key: const ValueKey('register-rows'),
                          child: TableKeyboardNavigation(
                            dismiss: showDetail
                                ? () => setState(
                                    () => selectedRegisterTransaction = null,
                                  )
                                : null,
                            child: register,
                          ),
                        ),
                      ],
                    );
                    return Row(
                      children: [
                        Expanded(child: registerPane),
                        if (showDetail) ...[
                          const VerticalDivider(width: 1),
                          SizedBox(
                            width: AppLayout.detailPane,
                            child: _registerDetailPane(
                              budget,
                              data,
                              selected.transaction!,
                              selected.title,
                            ),
                          ),
                        ],
                      ],
                    );
                  },
                ),
        ),
      ],
    );
  }

  Future<void> _showTransaction(Budget budget, Json row, String title) async {
    final current = store;
    final transactionId = row['entityId'] as String?;
    final canEdit =
        transactionId != null && current != null && _canEditCloud(current);
    final edit = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: SingleChildScrollView(
          child: _transactionDetails(context, budget, row, canEdit: canEdit),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const LocalizedText('Close'),
          ),
          if (canEdit)
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const LocalizedText('Edit'),
            ),
        ],
      ),
    );
    if (edit == true && mounted && identical(store, current)) {
      await _editCloudBudget('editTransactions', transactionId: transactionId);
    }
  }

  Widget _transactionDetails(
    BuildContext context,
    Budget budget,
    Json row, {
    required bool canEdit,
  }) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        _detailAmount(budget, snapshotAmount(row['amount'])),
        Text(
          MaterialLocalizations.of(context)
              .formatShortDate(DateTime.parse(row['date'] as String)),
        ),
        if (row['cleared'] case final String status)
          Text(localized(context, status)),
        if (row['checkNumber'] case final number?)
          Text('${localized(context, 'Check number')}: $number'),
        if (row['accepted'] == false)
          LocalizedText(canEdit ? 'Needs approval' : 'Needs desktop approval'),
        if (budget.categoryNames.containsKey(row['categoryId']) ||
            row['categoryId'] == immediateIncome ||
            row['categoryId'] == deferredIncome)
          Text(
            localizedCategory(context, budget, row['categoryId'] as String?),
          ),
        if (row['memo'] case final String memo when memo.isNotEmpty) Text(memo),
        for (final line in rows(row['subTransactions']).where(live))
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: Text(
              localizedCategory(context, budget, line['categoryId'] as String?),
            ),
            trailing: Text(_money(budget, snapshotAmount(line['amount']))),
          ),
      ],
    );
  }

  Widget _registerDetailPane(
    Budget budget,
    BudgetStore data,
    Json row,
    String title,
  ) {
    final id = row['entityId'] as String;
    final canEdit = _canEditCloud(data);
    return Column(
      children: [
        ListTile(
          title: Text(title, style: Theme.of(context).textTheme.titleLarge),
          trailing: CloseButton(
            onPressed: () => setState(() => selectedRegisterTransaction = null),
          ),
        ),
        Expanded(
          child: ListView(
            key: ValueKey(id),
            primary: false,
            padding: const EdgeInsets.symmetric(horizontal: 16),
            children: [
              if (budget.accounts[row['accountId']]?['accountName']
                  case final String name)
                Text(name),
              if (row['flag'] case final String flag)
                Text(
                  localizedMessage(context, '{0} flag', [
                    localized(context, flag),
                  ]),
                ),
              _transactionDetails(context, budget, row, canEdit: canEdit),
            ],
          ),
        ),
        if (canEdit)
          Padding(
            padding: const EdgeInsets.all(12),
            child: FilledButton(
              onPressed: () => _editCloudBudget(
                'editTransactions',
                transactionId: id,
                registerPane: true,
              ),
              child: const LocalizedText('Edit'),
            ),
          ),
      ],
    );
  }

  String _syncTimestamp(DateTime timestamp) {
    final local = timestamp.toLocal();
    final formats = MaterialLocalizations.of(context);
    return '${formats.formatMediumDate(local)} · '
        '${formats.formatTimeOfDay(TimeOfDay.fromDateTime(local))}';
  }

  Widget _sync(BudgetStore data) {
    final panel = ListView(
      key: const PageStorageKey('wifi-sync-scroll'),
      padding: const EdgeInsets.all(24),
      children: [
        if (data.budget == null && server == null)
          TextButton.icon(
            onPressed: saving || startingSync
                ? null
                : () => setState(() => tab = 0),
            icon: const BackButtonIcon(),
            label: const LocalizedText('Set up your budget'),
          ),
        ListTile(
          contentPadding: EdgeInsets.zero,
          title: Text(savedBudgets!.activeName),
          subtitle: const LocalizedText('Active budget'),
        ),
        Card(
          margin: const EdgeInsets.symmetric(vertical: 12),
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (server == null &&
                    (Platform.isAndroid || Platform.isIOS)) ...[
                  FilledButton.icon(
                    onPressed: saving || startingSync
                        ? null
                        : _scanDesktopPairing,
                    icon: const Icon(Icons.qr_code_scanner),
                    label: const LocalizedText('Scan desktop QR code'),
                  ),
                  const Divider(height: 28),
                ],
                Text(
                  localized(context, 'Pair manually'),
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const SizedBox(height: 6),
                const LocalizedText(
                  'Start pairing to show the phone’s IP address and passcode. Enter them in Jolly Budget or YNAB 4 on your computer.',
                ),
                const SizedBox(height: 12),
                if (server case final active?) ...[
                  SelectableText(
                    '${localized(context, 'IP address')}  ${isolateDisplayValue(active.server.address.address)}',
                  ),
                  SelectableText(
                    '${localized(context, 'Passcode')}  ${isolateDisplayValue(active.passcode)}',
                  ),
                  const SizedBox(height: 8),
                  OutlinedButton(
                    onPressed: _stopSync,
                    child: const LocalizedText('End pairing'),
                  ),
                ] else
                  OutlinedButton(
                    onPressed: startingSync || saving ? null : _startSync,
                    child: LocalizedText(
                      startingSync ? 'Starting…' : 'Start pairing',
                    ),
                  ),
              ],
            ),
          ),
        ),
        if (data.lastSync case final timestamp?)
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: const LocalizedText('Last Wi-Fi sync'),
            subtitle: Text(_syncTimestamp(timestamp)),
          ),
        const SizedBox(height: 8),
        Text(
          localizedMessage(
            context,
            '{0} queued · {1} awaiting desktop snapshot',
            [data.unsent.length.toString(), data.sent.length.toString()],
          ),
        ),
        if (server == null && data.sent.isNotEmpty)
          TextButton(
            onPressed: saving ? null : _resolveBatch,
            child: const LocalizedText('Review sent transactions'),
          ),
        if (syncActive && status.isEmpty)
          const LocalizedText('Waiting for desktop…'),
        if (status.isNotEmpty) LocalizedText(status),
        const SizedBox(height: 24),
        Text(
          localized(context, 'Dropbox Sync'),
          style: Theme.of(context).textTheme.headlineSmall,
        ),
        if (data.dropbox case final link?) ...[
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: Text(_dropboxBudgetName(link.path)),
            subtitle: LocalizedText(
              dropboxBusy
                  ? 'Checking Dropbox…'
                  : link.folderId == missingDropboxFolder
                  ? 'The linked Dropbox folder is missing.'
                  : dropboxSession == null
                  ? 'Link your Dropbox account again.'
                  : 'Connected to Dropbox',
            ),
          ),
          if (link.downloadedAt case final timestamp?)
            ListTile(
              contentPadding: EdgeInsets.zero,
              title: const LocalizedText('Last Dropbox download'),
              subtitle: Text(_syncTimestamp(timestamp)),
            ),
          if (data.sent.isNotEmpty)
            const LocalizedText(
              'Finish reviewing the sent Wi-Fi batch before refreshing from Dropbox.',
            ),
        ],
        OutlinedButton(
          onPressed:
              saving ||
                  startingSync ||
                  server != null ||
                  dropboxBusy ||
                  (data.dropbox != null && data.sent.isNotEmpty)
              ? null
              : () => _pullDropbox(refresh: data.dropbox != null),
          child: LocalizedText(
            data.dropbox == null
                ? 'Import from Dropbox'
                : 'Refresh from Dropbox',
          ),
        ),
      ],
    );
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: AppLayout.readableWidth),
        child: panel,
      ),
    );
  }
}

enum _EmptyDropboxAction { retry, disconnect }
