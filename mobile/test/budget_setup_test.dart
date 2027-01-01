import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/app_lock.dart';
import 'package:jolly_budget_mobile/appearance.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/budget_setup.dart';
import 'package:jolly_budget_mobile/main.dart';
import 'package:jolly_budget_mobile/saved_budgets.dart';
import 'package:jolly_budget_mobile/settings_page.dart';
import 'package:jolly_budget_mobile/sync/cloud_preferences.dart';

void main() {
  test(
    'budget versions preserve an earlier snapshot and stay with its budget',
    () async {
      final directory = await Directory.systemTemp.createTemp(
        'budget-versions-',
      );
      addTearDown(() => directory.delete(recursive: true));
      final catalog = SavedBudgets(directory);
      final original = await catalog.add('Household', imported: Budget({}));
      final originalId = catalog.activeId;
      final first = DateTime(2026, 12, 1);
      final second = DateTime(2026, 12, 2);
      await catalog.saveVersion(original, first);
      await original.commit(
        Budget({
          'accounts': [
            {'entityId': 'cash', 'accountName': 'Cash'},
          ],
        }),
        [],
        {},
      );
      await catalog.saveVersion(original, second);
      final versions = await catalog.versions();
      expect(versions.map((version) => version.date), [second, first]);
      final snapshot = await catalog.readVersion(versions.last.id);
      expect(snapshot.budget.accounts, isEmpty);
      await catalog.add('Earlier household', imported: snapshot.budget);
      expect(await catalog.versions(), isEmpty);
      expect((await catalog.open(originalId)).budget!.accounts.keys, ['cash']);
    },
  );

  testWidgets('each cloud account can be signed out of and back in to', (
    tester,
  ) async {
    final signedIn = {CloudService.dropbox, CloudService.googleDrive};
    final synced = <CloudService>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: CloudSyncSettings(
              preferences: CloudPreferences(File('unused'), () => 'dropbox'),
              services: const [
                CloudService.dropbox,
                CloudService.googleDrive,
                CloudService.icloud,
              ],
              change: (_, _) async {},
              backUp: (_) async {},
              signedIn: (provider) async => provider == CloudService.icloud
                  ? null
                  : signedIn.contains(provider),
              signIn: (provider) async => signedIn.add(provider),
              signOut: (provider) async => signedIn.remove(provider),
              syncNow: (provider) async => synced.add(provider),
              syncState: (_) => synced.isEmpty ? null : 'Last synced at 9:41',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Sign out of Dropbox'), findsOneWidget);
    expect(find.text('Sign out of iCloud Drive'), findsNothing);

    // Only the provider the budget is linked to can sync it.
    await tester.tap(find.text('Sync now'));
    await tester.pumpAndSettle();
    expect(synced, [CloudService.dropbox]);
    expect(find.text('Last synced at 9:41'), findsOneWidget);
    expect(find.text('Sign in to iCloud Drive…'), findsNothing);

    await tester.ensureVisible(find.text('Sign out of Google Drive'));
    await tester.tap(find.text('Sign out of Google Drive'));
    await tester.pumpAndSettle();
    expect(signedIn, {CloudService.dropbox});
    expect(find.text('Sign out of Google Drive'), findsNothing);
    expect(find.text('Sign out of Dropbox'), findsOneWidget);

    await tester.tap(find.text('Sign in to Google Drive…'));
    await tester.pumpAndSettle();
    expect(find.text('Sign out of Google Drive'), findsOneWidget);
  });

  testWidgets(
    'provider operation progress and failures stay in the affected card',
    (tester) async {
      final pending = Completer<void>();
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: CloudSyncSettings(
              preferences: CloudPreferences(File('unused'), () => 'dropbox'),
              services: const [CloudService.dropbox, CloudService.googleDrive],
              change: (provider, directions) {
                expect(provider, CloudService.dropbox);
                expect(directions, (pull: false, push: true));
                return pending.future;
              },
              backUp: (_) async {},
            ),
          ),
        ),
      );
      final dropbox = find.widgetWithText(Card, 'Dropbox');
      final drive = find.widgetWithText(Card, 'Google Drive');
      await tester.tap(
        find.descendant(of: dropbox, matching: find.text('Pull changes')),
      );
      await tester.pump();
      expect(
        find.descendant(
          of: dropbox,
          matching: find.byType(CircularProgressIndicator),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: drive,
          matching: find.byType(CircularProgressIndicator),
        ),
        findsNothing,
      );
      pending.completeError(
        const FormatException('Could not save the cloud sync preference.'),
      );
      await tester.pumpAndSettle();
      expect(
        find.descendant(
          of: dropbox,
          matching: find.text('Could not save the cloud sync preference.'),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: drive,
          matching: find.text('Could not save the cloud sync preference.'),
        ),
        findsNothing,
      );
    },
  );

  testWidgets('settings stays centered on tablets and fits compact windows', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1200, 800);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(
      AppPreferences(
        onChanged: (_) async {},
        languageOverride: null,
        appearance: BudgetAppearance.blue,
        onAppearanceChanged: (_) async {},
        child: AppLockSettings(
          enabled: false,
          busy: false,
          change: (_) async => null,
          child: MaterialApp(
            home: SettingsPage(
              null,
              cloudSection: Builder(
                builder: (context) => Padding(
                  padding: const EdgeInsets.only(top: 650),
                  child: TextButton(
                    onPressed: () => Navigator.of(context).push<void>(
                      MaterialPageRoute(
                        builder: (_) => Scaffold(
                          appBar: AppBar(title: const Text('Provider')),
                        ),
                      ),
                    ),
                    child: const Text('Provider details'),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final list = find.byKey(const PageStorageKey('settings-scroll'));
    expect(tester.getSize(list).width, 640);
    expect(tester.getTopLeft(list).dx, 280);

    await tester.drag(list, const Offset(0, -550));
    await tester.pumpAndSettle();
    final link = find.text('Provider details');
    final before = tester.getTopLeft(link).dy;
    await tester.tap(link);
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AppBar, 'Provider'), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(link).dy, before);

    tester.view.physicalSize = const Size(390, 800);
    await tester.pumpAndSettle();
    expect(tester.getSize(list).width, 390);
  });

  testWidgets(
    'setup links dispatch the selected action and hide unavailable providers',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(800, 900);
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final selected = <String>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: BudgetSetup(
              busy: false,
              googleDrive: true,
              dropbox: true,
              icloud: false,
              yandex: true,
              select: selected.add,
            ),
          ),
        ),
      );
      expect(find.text('Set up your budget'), findsOneWidget);
      for (final action in budgetSetupActions) {
        final tile = find.text(action.label);
        if (action.id == 'icloudImport') {
          expect(tile, findsNothing);
        } else {
          await tester.ensureVisible(tile);
          await tester.tap(tile);
        }
      }
      expect(selected, [
        'openLocal',
        'wifi',
        'googleDriveImport',
        'yandexImport',
        'dropboxImport',
        'import',
        'create',
      ]);
    },
  );

  testWidgets('first launch lets users change and save the app language', (
    tester,
  ) async {
    final directory = Directory.systemTemp.createTempSync('setup-language-');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    const storage = MethodChannel('plugins.flutter.io/path_provider');
    messenger.setMockMethodCallHandler(storage, (_) async => directory.path);
    addTearDown(() {
      messenger.setMockMethodCallHandler(storage, null);
      directory.deleteSync(recursive: true);
    });

    Future<void> waitFor(Finder finder) async {
      for (
        var attempt = 0;
        attempt < 100 && finder.evaluate().isEmpty;
        attempt++
      ) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
        await tester.pump();
      }
      expect(finder, findsOneWidget);
    }

    await tester.runAsync(() async {
      await tester.pumpWidget(const JollyBudgetApp());
      await waitFor(find.text('Use system language'));
      final dropdown = tester.widget<DropdownButton<String>>(
        find.byType(DropdownButton<String>),
      );
      expect(dropdown.value, 'system');
      expect(dropdown.items!.any((item) => item.value == 'ru'), isTrue);
      dropdown.onChanged!('ru');
      await waitFor(find.text('Настройте бюджет'));
      final preference = File('${directory.path}/language');
      String? savedLanguage;
      for (var attempt = 0; attempt < 100; attempt++) {
        if (await preference.exists()) {
          savedLanguage = await preference.readAsString();
          if (savedLanguage == 'ru') break;
        }
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(savedLanguage, 'ru');

      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpWidget(const JollyBudgetApp());
      await waitFor(find.text('Настройте бюджет'));
      expect(
        tester
            .widget<DropdownButton<String>>(find.byType(DropdownButton<String>))
            .value,
        'ru',
      );
    });
  });

  testWidgets('a created budget has starter categories and a usable account', (
    tester,
  ) async {
    await tester.runAsync(() async {
      final budget = await createLocalBudget(' My account ');
      expect(budget.accounts.values.single['accountName'], 'My account');
      expect(budget.accounts.values.single['onBudget'], isTrue);
      expect(budget.categoryNames['A16'], 'Groceries');
      expect(budget.transactions, isEmpty);
    });
  });
  testWidgets('first launch creates and opens a persisted budget', (
    tester,
  ) async {
    final directory = Directory.systemTemp.createTempSync('budget-setup-');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    const storage = MethodChannel('plugins.flutter.io/path_provider');
    messenger.setMockMethodCallHandler(storage, (_) async => directory.path);
    addTearDown(() async {
      messenger.setMockMethodCallHandler(storage, null);
      directory.deleteSync(recursive: true);
    });

    Future<void> waitFor(Finder finder) async {
      for (
        var attempt = 0;
        attempt < 100 && finder.evaluate().isEmpty;
        attempt++
      ) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
        await tester.pump();
      }
      expect(finder, findsOneWidget);
    }

    await tester.runAsync(() async {
      await tester.pumpWidget(const MaterialApp(home: BudgetHome()));
      await waitFor(find.text('Set up your budget'));
    });
    await tester.tap(find.text('Create a new budget'));
    await tester.pumpAndSettle();
    final fields = find.byType(TextFormField);
    await tester.enterText(fields.at(0), 'Household');
    await tester.enterText(fields.at(1), 'Daily spending');
    await tester.runAsync(() async {
      await tester.tap(find.text('Save'));
      await tester.pump();
      await waitFor(find.text('Available to Budget'));
      final catalog = SavedBudgets(directory);
      await catalog.load();
      final active = await catalog.open(catalog.activeId);
      expect(catalog.activeName, 'Household');
      expect(
        active.budget?.accounts.values.single['accountName'],
        'Daily spending',
      );
    });
    await tester.pumpAndSettle();
    expect(find.text('Set up your budget'), findsNothing);
  });
}
