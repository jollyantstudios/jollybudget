import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/app_lock.dart';

void main() {
  testWidgets(
    'covers existing routes until authentication and relocks on resume',
    (tester) async {
      final directory = Directory.systemTemp.createTempSync(
        'jolly-budget-lock-',
      );
      addTearDown(() => directory.deleteSync(recursive: true));
      File('${directory.path}/app-lock').createSync();

      const storageChannel = MethodChannel('plugins.flutter.io/path_provider');
      const authChannel = MethodChannel('plugins.flutter.io/local_auth');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(
        storageChannel,
        (_) async => directory.path,
      );
      var verified = false;
      messenger.setMockMethodCallHandler(authChannel, (call) async {
        if (call.method == 'isDeviceSupported') return true;
        if (verified) {
          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.inactive,
          );
        }
        return verified;
      });
      addTearDown(() {
        messenger.setMockMethodCallHandler(storageChannel, null);
        messenger.setMockMethodCallHandler(authChannel, null);
      });

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.runAsync(() async {
        await tester.pumpWidget(
          MaterialApp(
            builder: (context, child) => AppLock(child: child!),
            home: Scaffold(
              body: Builder(
                builder: (context) => TextButton(
                  onPressed: () => showDialog<void>(
                    context: context,
                    builder: (context) =>
                        const AlertDialog(title: Text('Transaction details')),
                  ),
                  child: const Text('Open register'),
                ),
              ),
            ),
          ),
        );
        // Give the real test directory's asynchronous reads a chance to finish.
        for (
          var attempt = 0;
          attempt < 100 && find.text('Unlock Jolly Budget').evaluate().isEmpty;
          attempt++
        ) {
          await Future<void>.delayed(const Duration(milliseconds: 5));
          await tester.pump();
        }
      });
      await tester.pump();
      final unlock = find.text('Unlock Jolly Budget');
      expect(unlock, findsOneWidget);
      expect(find.text('Open register'), findsNothing);
      await tester.tap(unlock);
      await tester.pumpAndSettle();
      expect(find.text('Open register'), findsNothing);

      verified = true;
      await tester.tap(unlock);
      await tester.pumpAndSettle();
      expect(find.text('Open register'), findsNothing);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Open register'));
      await tester.pumpAndSettle();
      expect(find.text('Transaction details'), findsOneWidget);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pumpAndSettle();
      expect(unlock, findsOneWidget);
      expect(find.text('Transaction details'), findsNothing);
    },
  );
}
