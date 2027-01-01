import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:flutter/services.dart';

import 'cloud_provider.dart';

class ICloudMissing implements CloudNotFound {
  const ICloudMissing();
}

/// iCloud Drive is turned off or the device is not signed in to iCloud.
class ICloudUnavailable implements Exception {
  const ICloudUnavailable(this.message);

  final String message;

  @override
  String toString() => message;
}

/// iCloud Drive on iOS, through `ICloudStorage.swift`. Budgets live in the
/// app's iCloud container, which iCloud Drive shows as "Jolly Budget", under
/// `jolly-budget`. Paths are absolute within that container: `/jolly-budget/Home~1A2B.ynab4`.
///
/// iCloud has no server-side conditional writes. The native side checks
/// "create only" and "replace this revision" against this device's copy
/// while the write is coordinated; a clash between two devices ends with
/// iCloud keeping one version, and the engine sees the result on its next
/// pull. Folder paths double as IDs, so a renamed budget folder has to be
/// imported again.
class ICloudProvider implements CloudProvider {
  const ICloudProvider();

  static const _channel = MethodChannel('com.jollyant.jollybudget/icloud');

  /// True when the device is signed in to iCloud with iCloud Drive on.
  static Future<bool> available() async {
    if (!Platform.isIOS) return false;
    try {
      return await _channel.invokeMethod<bool>('available') ?? false;
    } on PlatformException {
      return false;
    } on MissingPluginException {
      return false;
    }
  }

  @override
  String get id => 'icloud';

  @override
  String get name => 'iCloud Drive';

  Future<T?> _call<T>(String method, Map<String, Object?> arguments) async {
    try {
      return await _channel.invokeMethod<T>(method, arguments);
    } on PlatformException catch (error) {
      switch (error.code) {
        case 'missing':
          throw const ICloudMissing();
        case 'conflict':
          throw CloudConflict('${arguments['path']}');
        case 'unavailable':
          throw ICloudUnavailable(
            error.message ?? 'iCloud Drive is not available.',
          );
        default:
          throw FormatException(error.message ?? 'iCloud Drive failed.');
      }
    }
  }

  @override
  Future<String> folderId(String folder) async => folder;

  @override
  Future<String> folderPath(String idOrPath) async => idOrPath;

  @override
  Future<String?> ynabFolder({bool create = false}) async {
    if (create) await _call<bool>('makeFolder', {'folder': '/jolly-budget'});
    return '/jolly-budget';
  }

  /// Budget packages (`*.ynab4` folders) in the jolly-budget folder, creating the
  /// folder so there is always a place to put one.
  Future<List<String>> budgets() async {
    final folder = (await ynabFolder(create: true))!;
    return (await listFolders(folder))
        .where((path) => path.toLowerCase().endsWith('.ynab4'))
        .toList();
  }

  @override
  Future<({List<CloudEntry> files, String cursor})> listFiles(
    String folder,
  ) async {
    final rows = await _call<List<Object?>>('list', {'folder': folder}) ?? [];
    final files = [
      for (final row in rows.cast<Map<Object?, Object?>>())
        CloudEntry(
          row['path'] as String,
          row['rev'] as String,
          size: (row['size'] as num?)?.toInt() ?? 0,
        ),
    ];
    return (files: files, cursor: _cursor(folder, files));
  }

  /// iCloud gives no change feed here, so the cursor is a digest of the
  /// listing and [changedSince] lists again to compare.
  String _cursor(String folder, List<CloudEntry> files) {
    final lines = [for (final file in files) '${file.path}\t${file.rev}']
      ..sort();
    return jsonEncode({
      'folder': folder,
      'digest': sha256.convert(utf8.encode(lines.join('\n'))).toString(),
    });
  }

  @override
  Future<({bool changed, String cursor})> changedSince(String cursor) async {
    final folder = (jsonDecode(cursor) as Map<String, dynamic>)['folder'];
    if (folder is! String) throw const FormatException('Invalid cursor.');
    final listing = await listFiles(folder);
    return (changed: listing.cursor != cursor, cursor: listing.cursor);
  }

  @override
  Future<List<String>> listFolders(String folder) async =>
      (await _call<List<Object?>>('listFolders', {'folder': folder}) ?? [])
          .cast<String>();

  @override
  Future<String> download(
    String path,
    File destination, {
    int maxBytes = 64 * 1024 * 1024,
  }) async {
    final rev = await _call<String>('download', {
      'path': path,
      'destination': destination.absolute.path,
      'maxBytes': maxBytes,
    });
    if (rev == null || rev.isEmpty) {
      throw const FormatException('iCloud Drive did not return a revision.');
    }
    return rev;
  }

  @override
  Future<String> upload(String path, List<int> bytes, CloudWrite mode) async {
    final rev = await _call<String>('upload', {
      'path': path,
      'bytes': Uint8List.fromList(bytes),
      ...switch (mode) {
        CreateOnly() => {'mode': 'add'},
        ReplaceRevision(:final rev) => {'mode': 'update', 'rev': rev},
      },
    });
    if (rev == null || rev.isEmpty) {
      throw const FormatException('iCloud Drive did not return a revision.');
    }
    return rev;
  }
}
