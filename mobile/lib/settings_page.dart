import 'dart:async';
import 'dart:io';

import 'package:material_ui/material_ui.dart';

import 'app_lock.dart';
import 'appearance.dart';
import 'help_page.dart';
import 'layout.dart';
import 'localizations.dart';
import 'nearby_payees.dart';
import 'sync/cloud_preferences.dart';

class AppPreferences extends InheritedWidget {
  const AppPreferences({
    super.key,
    required this.onChanged,
    required this.languageOverride,
    required this.appearance,
    required this.onAppearanceChanged,
    this.themeMode = ThemeMode.system,
    this.onThemeModeChanged,
    required super.child,
  });

  final Future<void> Function(Locale?) onChanged;
  final Locale? languageOverride;
  final BudgetAppearance appearance;
  final Future<void> Function(BudgetAppearance) onAppearanceChanged;

  /// Light, dark, or following the device.
  final ThemeMode themeMode;
  final Future<void> Function(ThemeMode)? onThemeModeChanged;

  @override
  bool updateShouldNotify(AppPreferences oldWidget) =>
      appearance.value != oldWidget.appearance.value ||
      languageOverride != oldWidget.languageOverride ||
      themeMode != oldWidget.themeMode;
}

class AppLanguageTile extends StatelessWidget {
  const AppLanguageTile({super.key});

  @override
  Widget build(BuildContext context) {
    final preferences = context
        .dependOnInheritedWidgetOfExactType<AppPreferences>();
    final strings = BudgetLocalizations.maybeOf(context);
    if (preferences == null || strings == null) return const SizedBox.shrink();
    final language = preferences.languageOverride;
    return ListTile(
      title: const LocalizedText('Language'),
      subtitle: DropdownButton<String>(
        isExpanded: true,
        // Long names, such as European Portuguese, take two lines.
        itemHeight: null,
        value: language == null
            ? 'system'
            : BudgetLocalizations.languageKey(language),
        items: [
          const DropdownMenuItem(
            value: 'system',
            child: LocalizedText('Use system language'),
          ),
          for (final option in BudgetLocalizations.supportedLocales)
            DropdownMenuItem(
              value: BudgetLocalizations.languageKey(option),
              child: Text(strings.languageName(option)),
            ),
        ],
        onChanged: (value) async {
          if (value == null) return;
          try {
            await preferences.onChanged(
              value == 'system'
                  ? null
                  : BudgetLocalizations.supportedLocales.firstWhere(
                      (locale) =>
                          BudgetLocalizations.languageKey(locale) == value,
                    ),
            );
          } on FileSystemException {
            if (context.mounted) {
              ScaffoldMessenger.of(context).showSnackBar(
                const SnackBar(
                  content: LocalizedText(
                    'Could not save the language preference.',
                  ),
                ),
              );
            }
          }
        },
      ),
    );
  }
}

class SettingsPage extends StatelessWidget {
  const SettingsPage(this.locations, {super.key, this.cloudSection});

  final Widget? cloudSection;

  final PayeeLocationStore? locations;

  Future<void> _chooseAppearance(
    BuildContext context,
    AppPreferences preferences,
    String? value,
  ) async {
    if (value == null) return;
    final next = value == 'Custom'
        ? await showDialog<BudgetAppearance>(
            context: context,
            builder: (_) => _CustomAppearanceDialog(preferences.appearance),
          )
        : BudgetAppearance.fromSaved(value);
    if (next == null || !context.mounted) return;
    try {
      await preferences.onAppearanceChanged(next);
    } on FileSystemException {
      if (context.mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: LocalizedText('Could not save the appearance preference.'),
          ),
        );
      }
    }
  }

  Future<void> _chooseThemeMode(
    BuildContext context,
    AppPreferences preferences,
    ThemeMode? value,
  ) async {
    final change = preferences.onThemeModeChanged;
    if (value == null || change == null) return;
    try {
      await change(value);
    } on FileSystemException {
      if (context.mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: LocalizedText('Could not save the appearance preference.'),
          ),
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final lock = AppLock.settingsOf(context);
    final language = context
        .dependOnInheritedWidgetOfExactType<AppPreferences>()!;
    return Scaffold(
      appBar: AppBar(title: const LocalizedText('Settings')),
      body: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: AppLayout.readableWidth),
          child: ListView(
            key: const PageStorageKey('settings-scroll'),
            children: [
              const AppLanguageTile(),
              const HelpTile(),
              ListTile(
                title: const LocalizedText('Appearance'),
                subtitle: DropdownButton<String>(
                  isExpanded: true,
                  value: language.appearance.value.startsWith('#')
                      ? 'Custom'
                      : language.appearance.value,
                  items: [
                    for (final preset in [
                      ...BudgetAppearance.presets,
                      BudgetAppearance.lightSidebar,
                    ])
                      DropdownMenuItem(
                        value: preset.value,
                        child: LocalizedText(preset.value),
                      ),
                    DropdownMenuItem(
                      value: 'Custom',
                      child: Text(
                        language.appearance.value.startsWith('#')
                            ? '${localized(context, 'Custom accent')} · ${language.appearance.value}'
                            : localized(context, 'Custom accent…'),
                      ),
                    ),
                  ],
                  onChanged: (value) =>
                      _chooseAppearance(context, language, value),
                ),
              ),
              if (language.onThemeModeChanged != null)
                ListTile(
                  title: const LocalizedText('Theme'),
                  subtitle: DropdownButton<ThemeMode>(
                    isExpanded: true,
                    value: language.themeMode,
                    items: const [
                      DropdownMenuItem(
                        value: ThemeMode.system,
                        child: LocalizedText('System default'),
                      ),
                      DropdownMenuItem(
                        value: ThemeMode.light,
                        child: LocalizedText('Light'),
                      ),
                      DropdownMenuItem(
                        value: ThemeMode.dark,
                        child: LocalizedText('Dark'),
                      ),
                    ],
                    onChanged: (value) =>
                        _chooseThemeMode(context, language, value),
                  ),
                ),
              SwitchListTile(
                title: const LocalizedText('App lock'),
                subtitle: const LocalizedText(
                  'Use your device screen lock or biometrics to reopen Jolly Budget.',
                ),
                value: lock.enabled,
                onChanged: lock.busy
                    ? null
                    : (value) async {
                        final failure = await lock.change(value);
                        if (failure != null && context.mounted) {
                          ScaffoldMessenger.of(context).showSnackBar(
                            SnackBar(content: LocalizedText(failure)),
                          );
                        }
                      },
              ),
              if (cloudSection case final section?) ...[
                const Divider(),
                section,
              ],
              if (locations case final storage?) ...[
                const Divider(),
                ListTile(
                  leading: const Icon(Icons.location_on_outlined),
                  title: const LocalizedText('Saved payee locations'),
                  subtitle: const LocalizedText(
                    'Manage locations saved on this device',
                  ),
                  onTap: () => Navigator.of(context).push<void>(
                    MaterialPageRoute(
                      builder: (context) => _PayeeLocationsPage(storage),
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _CustomAppearanceDialog extends StatefulWidget {
  const _CustomAppearanceDialog(this.initial);

  final BudgetAppearance initial;

  @override
  State<_CustomAppearanceDialog> createState() =>
      _CustomAppearanceDialogState();
}

class _CustomAppearanceDialogState extends State<_CustomAppearanceDialog> {
  late String input = widget.initial.value.startsWith('#')
      ? widget.initial.value
      : '#${widget.initial.seed.toARGB32().toRadixString(16).substring(2).toUpperCase()}';

  @override
  Widget build(BuildContext context) {
    final preview = BudgetAppearance.parseCustom(input);
    final previewColors = preview
        ?.buildTheme(brightness: Theme.of(context).brightness)
        .colorScheme;
    return AlertDialog(
      title: const LocalizedText('Custom accent'),
      content: TextFormField(
        initialValue: input,
        textCapitalization: TextCapitalization.characters,
        autocorrect: false,
        onChanged: (value) => setState(() => input = value),
        decoration: InputDecoration(
          labelText: '#RRGGBB',
          errorText: preview == null
              ? localized(context, 'Enter a six-digit hex color.')
              : null,
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const LocalizedText('Cancel'),
        ),
        FilledButton(
          style: preview == null
              ? null
              : FilledButton.styleFrom(
                  backgroundColor: previewColors?.primary,
                  foregroundColor: previewColors?.onPrimary,
                ),
          onPressed: preview == null
              ? null
              : () => Navigator.pop(context, preview),
          child: const LocalizedText('Save'),
        ),
      ],
    );
  }
}

class _PayeeLocationsPage extends StatefulWidget {
  const _PayeeLocationsPage(this.storage);
  final PayeeLocationStore storage;

  @override
  State<_PayeeLocationsPage> createState() => _PayeeLocationsPageState();
}

class _PayeeLocationsPageState extends State<_PayeeLocationsPage> {
  late Future<List<SavedPayeeLocation>> locations = widget.storage.load();
  bool removing = false;

  Future<void> _forget(SavedPayeeLocation location) async {
    if (removing) return;
    final remove = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(
          localizedMessage(context, 'Forget this location for {0}?', [
            location.name,
          ]),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const LocalizedText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const LocalizedText('Forget'),
          ),
        ],
      ),
    );
    if (remove != true || !mounted) return;
    setState(() => removing = true);
    try {
      await widget.storage.forget(location);
      if (mounted) setState(() => locations = widget.storage.load());
    } catch (_) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: LocalizedText('Could not remove the saved location.'),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => removing = false);
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const LocalizedText('Saved payee locations')),
    body: FutureBuilder<List<SavedPayeeLocation>>(
      future: locations,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return const Center(
            child: LocalizedText('Could not read saved locations.'),
          );
        }
        final saved = snapshot.data;
        if (saved == null) {
          return const Center(child: CircularProgressIndicator());
        }
        if (saved.isEmpty) {
          return const Center(
            child: LocalizedText('No locations saved on this device.'),
          );
        }
        return ListView.builder(
          itemCount: saved.length,
          itemBuilder: (context, index) {
            final location = saved[index];
            return ListTile(
              title: Text(location.name),
              subtitle: Text(
                '${location.latitude.toStringAsFixed(5)}, ${location.longitude.toStringAsFixed(5)}',
              ),
              trailing: IconButton(
                tooltip: localized(context, 'Forget this location'),
                icon: const Icon(Icons.delete_outline),
                onPressed: removing ? null : () => _forget(location),
              ),
            );
          },
        );
      },
    ),
  );
}

class CloudSyncSettings extends StatefulWidget {
  const CloudSyncSettings({
    super.key,
    required this.preferences,
    required this.change,
    required this.backUp,
    this.services,
    this.signedIn,
    this.signIn,
    this.signOut,
    this.syncNow,
    this.syncState,
  });

  final CloudPreferences preferences;
  final Iterable<CloudService>? services;
  final Future<void> Function(CloudService, SyncDirections) change;
  final Future<void> Function(CloudService) backUp;

  /// Whether this device can use the provider's account; null when signing in
  /// isn't up to the app, as with iCloud Drive.
  final Future<bool?> Function(CloudService)? signedIn;
  final Future<void> Function(CloudService)? signIn;
  final Future<void> Function(CloudService)? signOut;
  final Future<void> Function(CloudService)? syncNow;

  /// When the linked budget last synced, or that it failed; already localized.
  final String? Function(CloudService)? syncState;

  @override
  State<CloudSyncSettings> createState() => _CloudSyncSettingsState();
}

class _CloudSyncSettingsState extends State<CloudSyncSettings> {
  CloudService? working;
  final failures = <CloudService, String>{};
  final accounts = <CloudService, bool>{};
  bool get busy => working != null;
  late final List<CloudService> services = [
    ...widget.services ??
        CloudService.values.where((provider) => provider.available),
  ];

  @override
  void initState() {
    super.initState();
    unawaited(_checkAccounts());
  }

  Future<void> _checkAccounts() async {
    for (final provider in services) {
      final signedIn = await widget.signedIn?.call(provider);
      if (!mounted) return;
      if (signedIn != null) setState(() => accounts[provider] = signedIn);
    }
  }

  Future<void> _run(CloudService provider, Future<void> Function() work) async {
    if (busy) return;
    setState(() {
      working = provider;
      failures.remove(provider);
    });
    try {
      await work();
    } on FormatException catch (error) {
      if (mounted) setState(() => failures[provider] = error.message);
    } catch (_) {
      if (mounted) {
        setState(
          () =>
              failures[provider] = 'Could not save the cloud sync preference.',
        );
      }
    } finally {
      if (mounted) setState(() => working = null);
    }
    // Backing up can sign in, and a refused account is signed out.
    await _checkAccounts();
  }

  @override
  Widget build(BuildContext context) => Column(
    children: [
      const ListTile(title: LocalizedText('Cloud sync for this budget')),
      for (final provider in services) _provider(provider),
    ],
  );

  Widget _provider(CloudService provider) {
    final directions = widget.preferences[provider];
    final linked = widget.preferences.linkedProvider() == provider.id;
    return Card(
      child: Column(
        children: [
          ListTile(
            title: Text(provider.label),
            trailing: working == provider
                ? SizedBox.square(
                    dimension: 20,
                    child: CircularProgressIndicator(
                      strokeWidth: 2,
                      semanticsLabel: localized(context, 'Syncing…'),
                    ),
                  )
                : null,
            subtitle: LocalizedText(
              linked ? 'Linked budget' : 'Push saves a recovery copy of your budget and queued transactions.',
            ),
          ),
          if (linked && directions.pull && widget.syncNow != null)
            ListTile(
              leading: const Icon(Icons.sync),
              title: const LocalizedText('Sync now'),
              subtitle: switch (widget.syncState?.call(provider)) {
                final state? => Text(state),
                null => null,
              },
              enabled: !busy,
              onTap: () => _run(provider, () => widget.syncNow!(provider)),
            ),
          if (failures[provider] case final failure?)
            ListTile(
              leading: const Icon(Icons.error_outline),
              title: LocalizedText(failure),
            ),
          SwitchListTile(
            title: const LocalizedText('Pull changes'),
            subtitle: linked
                ? null
                : const LocalizedText(
                    'Import a budget from this provider to pull its changes.',
                  ),
            value: directions.pull,
            onChanged: busy || !linked
                ? null
                : (value) => _run(
                    provider,
                    () => widget.change(provider, (
                      pull: value,
                      push: directions.push,
                    )),
                  ),
          ),
          SwitchListTile(
            title: const LocalizedText('Push changes'),
            value: directions.push,
            onChanged: busy
                ? null
                : (value) => _run(
                    provider,
                    () => widget.change(provider, (
                      pull: directions.pull,
                      push: value,
                    )),
                  ),
          ),
          if (directions.push && (!linked || !directions.pull))
            ListTile(
              leading: const Icon(Icons.cloud_upload_outlined),
              title: const LocalizedText('Back up now'),
              enabled: !busy,
              onTap: () => _run(provider, () => widget.backUp(provider)),
            ),
          if (accounts[provider] case final signedIn?)
            ListTile(
              leading: Icon(signedIn ? Icons.logout : Icons.login),
              title: Text(
                signedIn
                    ? '${localized(context, 'Sign out of')} ${provider.label}'
                    : localizedMessage(context, 'Sign in to {0}…', [
                        provider.label,
                      ]),
              ),
              enabled: !busy,
              onTap: () => _run(provider, () async {
                await (signedIn ? widget.signOut : widget.signIn)?.call(
                  provider,
                );
              }),
            ),
        ],
      ),
    );
  }
}
