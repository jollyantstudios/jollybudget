import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:ffi/ffi.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/budget_engine.dart';
import 'package:jolly_budget_mobile/dropbox_sync.dart';
import 'package:jolly_budget_mobile/sync/cloud_provider.dart';
import 'package:jolly_budget_mobile/sync/cloud_sync.dart';

/// A provider backed by a folder on disk, keeping the contract real providers
/// must keep: per-file revisions, create-only and replace-revision uploads.
class FolderProvider implements CloudProvider {
  FolderProvider(this.root);

  final Directory root;
  final downloads = <String>[];
  bool failUploads = false;

  String _rev(List<int> bytes) => sha256.convert(bytes).toString();
  File _file(String path) => File('${root.path}$path');

  @override
  String get id => 'folder';
  @override
  String get name => 'Folder';
  @override
  Future<String> folderId(String folder) async => folder;
  @override
  Future<String> folderPath(String idOrPath) async => idOrPath;
  @override
  Future<String?> ynabFolder({bool create = false}) async => '/YNAB';

  @override
  Future<({List<CloudEntry> files, String cursor})> listFiles(
    String folder,
  ) async {
    final base = Directory('${root.path}$folder');
    final files = <CloudEntry>[];
    await for (final entity in base.list(recursive: true)) {
      if (entity is! File) continue;
      final bytes = await entity.readAsBytes();
      files.add(
        CloudEntry(
          entity.path.substring(base.path.length + 1),
          _rev(bytes),
          size: bytes.length,
        ),
      );
    }
    return (files: files, cursor: '');
  }

  @override
  Future<List<String>> listFolders(String folder) async {
    final base = Directory('${root.path}$folder');
    if (!await base.exists()) return [];
    final folders = <String>[];
    await for (final entity in base.list()) {
      if (entity is Directory) {
        folders.add(entity.path.substring(root.path.length));
      }
    }
    return folders;
  }

  @override
  Future<({bool changed, String cursor})> changedSince(String cursor) async =>
      (changed: true, cursor: cursor);

  @override
  Future<String> download(
    String path,
    File destination, {
    int maxBytes = 64 * 1024 * 1024,
  }) async {
    final file = _file(path);
    if (!await file.exists()) throw const DropboxFolderMissing();
    downloads.add(path);
    final bytes = await file.readAsBytes();
    await destination.writeAsBytes(bytes);
    return _rev(bytes);
  }

  @override
  Future<String> upload(String path, List<int> bytes, CloudWrite mode) async {
    if (failUploads) {
      throw const SocketException('Simulated upload interruption');
    }
    final file = _file(path);
    final exists = await file.exists();
    final refused = switch (mode) {
      CreateOnly() => exists,
      ReplaceRevision(:final rev) =>
        !exists || _rev(await file.readAsBytes()) != rev,
    };
    if (refused) throw CloudConflict(path);
    await file.parent.create(recursive: true);
    await file.writeAsBytes(bytes);
    return _rev(bytes);
  }
}

/// The native engine built for the test host, if OB_MOBILE_LIBRARY points
/// at it (`cargo build -p ob-mobile`, then target/debug/libob_mobile.dylib).
SyncCall? hostEngine() {
  final path = Platform.environment['OB_MOBILE_LIBRARY'];
  if (path == null) return null;
  final library = DynamicLibrary.open(path);
  final sync = library
      .lookupFunction<
        Pointer<Utf8> Function(Pointer<Utf8>),
        Pointer<Utf8> Function(Pointer<Utf8>)
      >('ob_mobile_sync');
  return (request) async => invokeBudgetEngine(library, [
    jsonEncode(request),
  ], (args) => sync(args.single));
}

Future<void> copyTree(Directory from, Directory to) async {
  await to.create(recursive: true);
  await for (final entity in from.list(recursive: true)) {
    final target = '${to.path}${entity.path.substring(from.path.length)}';
    if (entity is Directory) {
      await Directory(target).create(recursive: true);
    } else if (entity is File) {
      await File(target).parent.create(recursive: true);
      await entity.copy(target);
    }
  }
}

void main() {
  test('upload modes come from the engine plan', () {
    expect(CloudWrite.fromJson({'mode': 'add'}), isA<CreateOnly>());
    final update = CloudWrite.fromJson({'mode': 'update', 'rev': 'r1'});
    expect((update as ReplaceRevision).rev, 'r1');
    expect(() => CloudWrite.fromJson({'mode': 'x'}), throwsFormatException);
  });

  test('Dropbox write conflicts are told apart from other errors', () {
    expect(
      isDropboxWriteConflict(
        '{"error":{".tag":"path","path":{"reason":{".tag":"conflict","conflict":{".tag":"file"}}}}}',
      ),
      isTrue,
    );
    expect(
      isDropboxWriteConflict(
        '{"error":{".tag":"path","path":{"reason":{".tag":"insufficient_space"}}}}',
      ),
      isFalse,
    );
  });

  test(
    'budgets come from .ynabSettings.yroot and the default folder',
    () async {
      final root = await Directory.systemTemp.createTemp('cloud-find-');
      addTearDown(() => root.delete(recursive: true));
      await Directory('${root.path}/Budgets/Home~1.ynab4')
          .create(recursive: true);
      await Directory('${root.path}/Budgets/notes').create(recursive: true);
      await File('${root.path}/.ynabSettings.yroot').writeAsString('{}');
      final found = await findCloudBudgets(
        FolderProvider(root),
        call: (request) async => {
          'knownBudgets': ['Elsewhere/Trip~2.ynab4', 'budgets/home~1.ynab4'],
          'defaultFolder': 'Budgets',
        },
      );
      expect(found, ['/Budgets/Home~1.ynab4', '/Elsewhere/Trip~2.ynab4']);
    },
  );

  test('import can read a registered package without advertising', () async {
    final root = await Directory.systemTemp.createTemp('cloud-import-');
    addTearDown(() => root.delete(recursive: true));
    await Directory('${root.path}/budget').create();
    final operations = <String>[];
    final snapshot = await CloudBudgetSync(
      provider: FolderProvider(root),
      folder: '/budget',
      mirror: Directory('${root.path}/mirror'),
      device: '6e9a3f57-2b4c-4d8e-9f10-112233445566',
      deviceName: 'Test phone',
      call: (request) async {
        final operation = request['op'] as String;
        operations.add(operation);
        return switch (operation) {
          'planPull' => {'downloads': [], 'deferred': []},
          'status' => {'registered': true},
          'read' => {
            'budget': <String, dynamic>{},
            'knowledge': {'A': 1},
          },
          _ => throw StateError('Unexpected import operation: $operation'),
        };
      },
    ).pull(advertise: false);
    expect(snapshot.knowledge, {'A': 1});
    expect(operations, ['planPull', 'status', 'read']);
  });

  final engine = hostEngine();
  test(
    'a second phone sees the queue and allocation uploaded to Test 52',
    () async {
      final source = Directory(
        '${Platform.environment['OB_TEST_BUDGETS'] ?? '../test-budgets'}/'
        'Test 52 - Flags, categories, payees~3F76EF73.ynab4',
      );
      if (!await source.exists()) return;
      final root = await Directory.systemTemp.createTemp('cloud-sync-');
      addTearDown(() => root.delete(recursive: true));
      const folder = '/YNAB/Test 52~3F76EF73.ynab4';
      await copyTree(source, Directory('${root.path}$folder'));
      final provider = FolderProvider(root);
      CloudBudgetSync sync() => CloudBudgetSync(
        provider: provider,
        folder: folder,
        mirror: Directory('${root.path}-mirror'),
        device: '6e9a3f57-2b4c-4d8e-9f10-112233445566',
        deviceName: 'Test phone',
        call: engine,
      );
      addTearDown(
        () => Directory('${root.path}-mirror').delete(recursive: true),
      );

      final first = await sync().pull();
      expect(first.status.readOnly, isFalse);
      expect(first.status.registered, isFalse);
      expect(first.knowledge, {'A': 88, 'B': 180, 'C': 35, 'D': 8});
      expect(provider.downloads.where((p) => p.endsWith('.ydiff')), isEmpty);

      final checking = first.budget.accounts.entries
          .firstWhere((entry) => entry.value['accountName'] == 'Checking')
          .key;
      final batch = [
        PendingEntry(
          id: PendingEntry.newId(),
          account: checking,
          date: '2026-11-29',
          amount: -12340,
          payee: 'Corner Shop',
          memo: 'milk',
          cleared: false,
        ),
      ];
      await sync().register();
      provider.failUploads = true;
      await expectLater(
        sync().sendQueued(batch),
        throwsA(isA<SocketException>()),
      );
      expect(batch.single.memo, 'milk');
      provider.failUploads = false;
      await sync().sendQueued(batch);
      await sync().sendQueued(batch);
      final device = File(
        '${root.path}$folder/data1~DB3EA1D2/devices/E.ydevice',
      );
      final registered = jsonDecode(await device.readAsString()) as Json;
      expect(registered['deviceGUID'], '6E9A3F57-2B4C-4D8E-9F10-112233445566');
      expect(registered['friendlyName'], 'Test phone');
      expect(registered['knowledge'], startsWith('A-88,B-180,C-35,D-8,E-'));

      final before = provider.downloads.length;
      final second = await sync().pull();
      expect(provider.downloads.length, before);
      expect(second.status.pending, 0);
      expect(
        rows(
          second.budget.source['transactions'],
        ).where((row) => row['memo'] == 'milk' && row['isTombstone'] != true),
        hasLength(1),
      );
      const month = '2026-11';
      final category = second.budget
          .monthSummary(month, [])
          .categories
          .first
          .id;
      await sync().edit({
        'action': 'set',
        'month': month,
        'category': category,
        'milli': 123450,
      });
      final transaction = second.budget.transactions.singleWhere(
        (row) => row['memo'] == 'milk',
      );
      await sync().edit({
        'action': 'transaction',
        'transaction': transaction['entityId'],
        'change': 'memo',
        'memo': 'milk and bread',
      });
      final uploaded = await CloudBudgetSync(
        provider: provider,
        folder: folder,
        mirror: Directory('${root.path}/second-device'),
        device: '7e9a3f57-2b4c-4d8e-9f10-112233445566',
        deviceName: 'Second phone',
        call: engine,
      ).pull();
      expect(
        uploaded.budget
            .monthSummary(month, [])
            .categories
            .singleWhere((row) => row.id == category)
            .budgeted,
        123450,
      );
      expect(
        uploaded.budget.transactions.singleWhere(
          (row) => row['entityId'] == transaction['entityId'],
        )['memo'],
        'milk and bread',
      );
    },
    skip: engine == null
        ? 'Set OB_MOBILE_LIBRARY to the host build of libob_mobile.'
        : false,
  );
}
