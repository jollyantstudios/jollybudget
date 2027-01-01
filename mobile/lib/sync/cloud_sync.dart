import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../budget.dart';
import '../budget_engine.dart';
import 'cloud_provider.dart';

/// One call into the native sync engine (`ob_mobile_sync`). Tests can pass
/// their own.
typedef SyncCall = Future<Json> Function(Json request);

Future<Json> nativeSyncCall(Json request) {
  final text = jsonEncode(request);
  return Isolate.run(() => _nativeSync(text));
}

Json _nativeSync(String request) {
  final library = budgetEngineLibrary();
  final sync = library
      .lookupFunction<
        Pointer<Utf8> Function(Pointer<Utf8>),
        Pointer<Utf8> Function(Pointer<Utf8>)
      >('ob_mobile_sync');
  return invokeBudgetEngine(library, [request], (args) => sync(args.single));
}

/// How this device stands with a cloud budget after a pull.
class CloudSyncStatus {
  CloudSyncStatus.fromJson(Json json)
    : registered = json['registered'] == true,
      shortId = json['shortId'] as String?,
      pending = json['pending'] as int? ?? 0,
      readOnlyReason = (json['readOnly'] as Map?)?['reason'] as String?,
      message = json['message'] as String?;

  final bool registered;
  final String? shortId;

  /// Files from this device waiting to upload.
  final int pending;

  /// `newerFormat`, `deviceTaken`, `deviceChanged`, `deviceRemoved`,
  /// `uploadConflict` or `conflicts`; null when the budget can be edited.
  final String? readOnlyReason;
  final String? message;

  bool get readOnly => readOnlyReason != null;

  /// True when registering this device again (with a new identity) lets it
  /// edit again.
  bool get canRegisterAgain =>
      readOnly &&
      readOnlyReason != 'newerFormat' &&
      readOnlyReason != 'conflicts';
}

/// The budget is read-only on this device; [message] says why.
class CloudReadOnly implements Exception {
  const CloudReadOnly(this.message);

  final String message;

  @override
  String toString() => message;
}

typedef CloudSnapshot = ({
  Budget budget,
  Map<String, int> knowledge,
  CloudSyncStatus status,

  /// Diffs that start after what this device knows; another device may still
  /// be uploading the ones before them.
  int waiting,

  /// For [CloudProvider.changedSince].
  String cursor,
});

/// Keeps a local mirror of one cloud budget package and syncs it the way YNAB
/// Classic's mobile app does: start from a full snapshot, import other
/// devices' diffs in order, and upload only this device's own diffs and device
/// file. The provider does the network work; the native engine decides what
/// to move and when the budget must stay read-only.
class CloudBudgetSync {
  CloudBudgetSync({
    required this.provider,
    required this.folder,
    required this.mirror,
    required this.device,
    required this.deviceName,
    SyncCall? call,
  }) : _call = call ?? nativeSyncCall;

  final CloudProvider provider;

  /// The package folder in the provider, ending in `.ynab4`.
  final String folder;
  final Directory mirror;

  /// This installation's device GUID.
  final String device;
  final String deviceName;
  final SyncCall _call;

  Future<Json> _op(String op, [Json extra = const {}]) => _call({
    'op': op,
    'mirror': mirror.absolute.path,
    'device': device,
    'deviceName': deviceName,
    ...extra,
  });

  String _remote(String relative) => '$folder/$relative';

  /// Downloads what changed, imports it, advertises what this device now
  /// knows, and uploads anything still waiting.
  Future<CloudSnapshot> pull({bool advertise = true}) async {
    await mirror.create(recursive: true);
    final stage = await Directory.systemTemp.createTemp('jolly-budget-sync-');
    try {
      var waiting = 0;
      var cursor = '';
      // Metadata identifies the active folder, then device files guide snapshot
      // and diff selection. The planner needs the previous batch installed before
      // it can decide what to request next.
      for (var round = 0; ; round++) {
        if (round == 12) {
          throw const FormatException(
            'The cloud budget kept changing while it downloaded. Try again.',
          );
        }
        final listing = await provider.listFiles(folder);
        cursor = listing.cursor;
        final plan = await _op('planPull', {
          'listing': [for (final file in listing.files) file.toJson()],
        });
        final downloads = (plan['downloads'] as List).cast<String>();
        waiting = (plan['deferred'] as List).length;
        if (downloads.isEmpty) break;
        for (final (index, path) in downloads.indexed) {
          final temporary = File('${stage.path}/$round-$index');
          final rev = await provider.download(_remote(path), temporary);
          await _op('store', {
            'path': path,
            'rev': rev,
            'source': temporary.path,
          });
        }
      }

      var status = CloudSyncStatus.fromJson(await _op('status'));
      if (advertise && status.registered && !status.readOnly) {
        await _op('advertise');
        await push();
        status = CloudSyncStatus.fromJson(await _op('status'));
      }
      final read = await _op('read');
      return (
        budget: Budget(read['budget'] as Json),
        knowledge: Map<String, int>.from(read['knowledge'] as Map),
        status: status,
        waiting: waiting,
        cursor: cursor,
      );
    } finally {
      await stage.delete(recursive: true);
    }
  }

  /// Uploads this device's waiting files: diffs first, then its device file.
  Future<void> push() async {
    for (var attempt = 0; attempt < 2; attempt++) {
      final uploads = rows((await _op('planPush'))['uploads']);
      var retry = false;
      for (final upload in uploads) {
        final path = upload['path'] as String;
        final bytes = await File('${mirror.path}/$path').readAsBytes();
        try {
          final rev = await provider.upload(
            _remote(path),
            bytes,
            CloudWrite.fromJson(upload),
          );
          await _op('uploaded', {'path': path, 'rev': rev});
        } on CloudConflict {
          final result = await _op('conflict', {'path': path});
          if (result['retry'] != true) {
            throw CloudReadOnly(result['message'] as String);
          }
          retry = true;
          break;
        }
      }
      if (!retry) return;
      // Another device registered the same short ID first. Fetch its file
      // and register as the next free one.
      await pull();
      await _op('register');
    }
    throw const FormatException('Could not register this device. Try again.');
  }

  /// Registers this device if needed and makes sure the registration has
  /// reached the cloud: an edit is only stamped with a short ID this device
  /// has claimed.
  Future<void> _ensureRegistered() async {
    final status = CloudSyncStatus.fromJson(await _op('status'));
    if (status.readOnly) {
      throw CloudReadOnly(status.message ?? 'This budget is read-only.');
    }
    if (!status.registered) await _op('register');
    await push();
  }

  /// Applies one edit (the requests the ZIP editor accepts) and uploads it.
  Future<void> edit(Json request) async {
    await _ensureRegistered();
    await _op('edit', {'edit': request});
    await push();
  }

  /// Enters queued phone transactions as one change and uploads it. If upload
  /// fails, the mirror retains the change and a retry skips entries already
  /// in the budget.
  Future<void> sendQueued(List<PendingEntry> entries) async {
    await _ensureRegistered();
    await _op('enterQueued', {
      'entries': [for (final entry in entries) entry.toJson()],
    });
    await push();
  }

  /// Registers this device without editing, as YNAB's app does when it links
  /// a budget.
  Future<void> register() => _ensureRegistered();

  /// Gives up a registration another device took over. Unsent changes are
  /// kept in the budget's `lost+found` folder. Pull again with a new device
  /// GUID afterwards.
  Future<void> resetRegistration() => _op('resetRegistration');
}

/// True for a `.ynab4` folder path without empty, `.` or `..` parts.
bool isCloudBudgetPath(String path) =>
    path.startsWith('/') &&
    path.toLowerCase().endsWith('.ynab4') &&
    path
        .substring(1)
        .split('/')
        .every((part) => part.isNotEmpty && part != '.' && part != '..') &&
    !path.runes.any((rune) => rune < 32 || rune == 127);

/// Finds budgets the way YNAB Classic does: the ones listed in
/// `/.ynabSettings.yroot`, plus any in its default budgets folder (`/YNAB`).
Future<List<String>> findCloudBudgets(
  CloudProvider provider, {
  SyncCall? call,
}) async {
  final engine = call ?? nativeSyncCall;
  final found = <String, String>{};
  var folder = '/YNAB';
  final stage = await Directory.systemTemp.createTemp('jolly-budget-yroot-');
  try {
    final settings = File('${stage.path}/yroot');
    await provider.download(
      '/.ynabSettings.yroot',
      settings,
      maxBytes: 1024 * 1024,
    );
    final roots = await engine({
      'op': 'yroot',
      'text': await settings.readAsString(),
    });
    for (final path in (roots['knownBudgets'] as List).cast<String>()) {
      found['/${path.toLowerCase()}'] = '/$path';
    }
    if (roots['defaultFolder'] case final String name when name.isNotEmpty) {
      folder = '/$name';
    }
  } on CloudNotFound {
    // Older desktops did not write the settings file.
  } on FormatException {
    // A damaged settings file still leaves the default folder to look in.
  } finally {
    await stage.delete(recursive: true);
  }
  for (final path in await provider.listFolders(folder)) {
    found[path.toLowerCase()] = path;
  }
  return found.values.where(isCloudBudgetPath).toList()..sort();
}
