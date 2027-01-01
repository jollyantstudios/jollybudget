import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/dropbox_sync.dart';
import 'package:jolly_budget_mobile/saved_budgets.dart';

Budget _budget(String name) => Budget({
  'accounts': [
    {'entityId': 'account', 'accountName': name},
  ],
});

class _MigratingDropbox extends DropboxProvider {
  _MigratingDropbox()
    : super(
        DropboxSession.fromNative({
          'appKey': 'test',
          'refreshToken': 'test',
          'accessToken': 'test',
          'expiresAt': DateTime.now().millisecondsSinceEpoch + 3600000,
        }, 'test'),
      );

  final paths = {
    'id:legacy': '/YNAB/Household.ynab4',
    'id:copy': '/jolly-budget/Household.ynab4',
  };

  @override
  Future<String> folderPath(String idOrPath) async =>
      paths[idOrPath] ?? (throw const DropboxFolderMissing());

  @override
  Future<String> folderId(String folder) async =>
      paths.entries.singleWhere((entry) => entry.value == folder).key;

  @override
  Future<String> writableBudgetPath(String source) async => paths['id:copy']!;
}

void main() {
  test('migrated Dropbox folder survives loss of the legacy folder', () async {
    final provider = _MigratingDropbox();
    final mirror = await Directory.systemTemp.createTemp(
      'jb-dropbox-migration-',
    );
    addTearDown(() => mirror.delete(recursive: true));
    final pending = File('${mirror.path}/pending-edit');
    await pending.writeAsString('draft');

    expect(
      await resolveDropboxWriteFolder(provider, 'id:legacy', mirror),
      '/jolly-budget/Household.ynab4',
    );
    provider.paths.remove('id:legacy');
    expect(
      await resolveDropboxWriteFolder(provider, 'id:legacy', mirror),
      '/jolly-budget/Household.ynab4',
    );
    expect(await pending.readAsString(), 'draft');

    provider.paths['id:copy'] = '/YNAB/Household.ynab4';
    await expectLater(
      resolveDropboxWriteFolder(provider, 'id:legacy', mirror),
      throwsA(isA<DropboxFolderMissing>()),
    );
  });

  test(
    'Android OAuth credential is accepted only for the requested app',
    () async {
      final credential = <String, dynamic>{
        'appKey': 'test-app',
        'accessToken': 'test-access',
        'refreshToken': 'test-refresh',
        'expiresAt': DateTime.now()
            .add(const Duration(hours: 1))
            .millisecondsSinceEpoch,
      };
      expect(
        await DropboxSession.fromNative(credential, 'test-app').accessToken(),
        'test-access',
      );
      expect(
        () => DropboxSession.fromNative(credential, 'other-app'),
        throwsA(isA<DropboxAuthorizationRequired>()),
      );
    },
  );

  test('notification waits for Dropbox and honors its backoff', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final client = HttpClient();
    addTearDown(() async {
      client.close(force: true);
      await server.close(force: true);
    });
    final endpoint = Uri.http(
      '127.0.0.1:${server.port}',
      '/2/files/list_folder/longpoll',
    );
    final captured = Completer<HttpRequest>();
    server.listen(captured.complete);
    var completed = false;
    final result =
        waitForDropboxChanges(
          client,
          'example-cursor',
          endpoint: endpoint,
        ).then((value) {
          completed = true;
          return value;
        });
    final request = await captured.future;
    expect(request.method, 'POST');
    expect(request.headers.value(HttpHeaders.authorizationHeader), isNull);
    expect(jsonDecode(await utf8.decoder.bind(request).join()), {
      'cursor': 'example-cursor',
      'timeout': 120,
    });
    expect(completed, isFalse);
    request.response.write('{"changes":true,"backoff":12}');
    await request.response.close();
    expect(await result, (changed: true, backoff: const Duration(seconds: 12)));
  });

  test('notification translates an expired cursor into a reset', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final client = HttpClient();
    addTearDown(() async {
      client.close(force: true);
      await server.close(force: true);
    });
    server.listen((request) async {
      await request.drain<void>();
      request.response.statusCode = HttpStatus.conflict;
      request.response.write('{"error":{".tag":"reset"}}');
      await request.response.close();
    });
    await expectLater(
      waitForDropboxChanges(
        client,
        'expired',
        endpoint: Uri.http('127.0.0.1:${server.port}'),
      ),
      throwsA(isA<DropboxCursorExpired>()),
    );
  });

  test('OAuth callback requires the current state and exact path', () {
    final redirect = DropboxAuthorization.mobileRedirect;
    final flow = DropboxAuthorization('test-key', redirectUri: redirect);
    final state = flow.url.queryParameters['state'];
    expect(flow.url.queryParameters['redirect_uri'], redirect.toString());
    expect(
      flow.callbackCode(
        redirect.replace(queryParameters: {'state': state, 'code': 'code'}),
      ),
      'code',
    );
    expect(
      flow.callbackCode(
        redirect.replace(queryParameters: {'state': 'wrong', 'code': 'code'}),
      ),
      isNull,
    );
    expect(
      flow.callbackCode(
        redirect.replace(
          path: '/wrong',
          queryParameters: {'state': state, 'code': 'code'},
        ),
      ),
      isNull,
    );
  });

  test('only Dropbox path/not_found indicates a missing folder', () {
    expect(
      isDropboxFolderMissing(
        '{"error":{".tag":"path","path":{".tag":"not_found"}}}',
      ),
      isTrue,
    );
    for (final body in [
      '{"error":{".tag":"reset"}}',
      '{"error":{".tag":"path","path":{".tag":"restricted_content"}}}',
      'invalid JSON',
    ]) {
      expect(isDropboxFolderMissing(body), isFalse);
    }
  });

  test(
    'Dropbox uses separate S256 authorization challenges and write scope',
    () {
      final first = DropboxAuthorization('test-key').url;
      final second = DropboxAuthorization('test-key').url;
      expect(first.host, 'www.dropbox.com');
      expect(first.queryParameters['client_id'], 'test-key');
      expect(first.queryParameters['code_challenge_method'], 'S256');
      expect(
        first.queryParameters['scope'],
        'files.content.read files.content.write files.metadata.read',
      );
      expect(first.queryParameters['token_access_type'], 'offline');
      final challenge = first.queryParameters['code_challenge'];
      expect(challenge, matches(r'^[A-Za-z0-9_-]{43}$'));
      expect(challenge, isNot(second.queryParameters['code_challenge']));
      expect(isDropboxBudgetPath('/YNAB/Presupuesto 家族.ynab4'), isTrue);
      for (final path in [
        'YNAB/Home.ynab4',
        '/../Home.ynab4',
        '/YNAB/archive.zip',
      ]) {
        expect(isDropboxBudgetPath(path), isFalse);
      }
    },
  );

  test(
    'refresh preserves queued edits and rejects older or different folders',
    () async {
      final directory = await Directory.systemTemp.createTemp(
        'dropbox-budget-',
      );
      addTearDown(() => directory.delete(recursive: true));
      final catalog = SavedBudgets(directory);
      const original = DropboxBudgetLink('/YNAB/Home.ynab4', 'folder', {
        'A': 2,
      });
      final store = await catalog.add(
        'Home',
        imported: _budget('Before'),
        dropboxLink: original,
      );
      const pending = PendingEntry(
        id: 'pending',
        account: 'account',
        date: '2026-11-28',
        amount: -1000,
        payee: 'Bakery',
        memo: '',
        cleared: false,
      );
      final wifiTime = DateTime.utc(2026, 11, 28);
      await store.commit(store.budget, [pending], {}, syncedAt: wifiTime);
      expect(store.dropbox!.downloadedAt, isNull);
      for (final rejected in [
        const DropboxBudgetLink('/YNAB/Home.ynab4', 'different-folder', {
          'A': 9,
        }),
        const DropboxBudgetLink('/YNAB/Home.ynab4', 'folder', {'A': 1, 'B': 9}),
      ]) {
        await expectLater(
          store.install(_budget('Rejected'), dropboxLink: rejected),
          throwsFormatException,
        );
      }
      expect(store.budget!.accounts['account']!['accountName'], 'Before');
      final updated = DropboxBudgetLink('/YNAB/Home.ynab4', 'folder', {
        'A': 3,
        'B': 1,
      }, downloadedAt: DateTime.utc(2026, 11, 29));
      await store.install(_budget('After'), dropboxLink: updated);
      final loaded = await catalog.open(catalog.activeId);
      expect(loaded.budget!.accounts['account']!['accountName'], 'After');
      expect(loaded.pending.single.id, 'pending');
      expect(loaded.dropbox!.knowledge, updated.knowledge);
      expect(loaded.dropbox!.downloadedAt, updated.downloadedAt);
      expect(loaded.lastSync, wifiTime);
      await loaded.commit(loaded.budget, [pending], {'pending'});
      await expectLater(
        loaded.install(_budget('Hold'), dropboxLink: updated),
        throwsFormatException,
      );
      expect(loaded.sent, {'pending'});
    },
  );
}
