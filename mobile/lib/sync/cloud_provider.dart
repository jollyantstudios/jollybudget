import 'dart:io';

/// One file below a synced folder. [path] is relative to that folder and
/// separated by `/`; [rev] is the provider's opaque revision of the content.
class CloudEntry {
  const CloudEntry(this.path, this.rev, {this.size = 0});

  final String path;
  final String rev;
  final int size;

  Map<String, Object> toJson() => {'path': path, 'rev': rev, 'size': size};
}

/// What an upload may replace.
sealed class CloudWrite {
  const CloudWrite();

  /// The `mode` and `rev` fields of an upload planned by the sync engine.
  factory CloudWrite.fromJson(Map<String, dynamic> json) =>
      switch (json['mode']) {
        'add' => const CreateOnly(),
        'update' => ReplaceRevision(json['rev'] as String),
        _ => throw const FormatException('Unknown upload mode.'),
      };
}

/// Fails with [CloudConflict] if a file already exists at the path.
final class CreateOnly extends CloudWrite {
  const CreateOnly();
}

/// Fails with [CloudConflict] unless the file is still at [rev].
final class ReplaceRevision extends CloudWrite {
  const ReplaceRevision(this.rev);

  final String rev;
}

/// The provider refused an upload because its condition was not met.
class CloudConflict implements Exception {
  const CloudConflict(this.path);

  final String path;
}

/// The account must be linked again.
abstract interface class CloudAuthorizationRequired implements Exception {}

/// A file or folder does not exist.
abstract interface class CloudNotFound implements Exception {}

/// File storage that can hold YNAB 4 budget packages.
///
/// The sync engine needs only these operations. Paths are absolute in the
/// provider's own namespace (`/YNAB/My Budget~1A2B3C4D.ynab4` on Dropbox).
/// Conditional uploads are what keep two devices from overwriting each other's
/// registration; a provider without them must emulate them (read the current
/// revision immediately before writing) and say so in its documentation.
abstract interface class CloudProvider {
  /// Short lowercase name used for this provider's local cache: `dropbox`.
  String get id;

  /// Name shown to the person: `Dropbox`.
  String get name;

  /// An identifier for [folder] that survives renames and moves, if the
  /// provider has one; otherwise the path itself.
  Future<String> folderId(String folder);

  /// The current path of a folder given by path or by [folderId].
  Future<String> folderPath(String idOrPath);

  /// The provider’s default folder for budgets and recovery copies. Returns a
  /// path or ID usable as a folder in the other calls, or null when it is
  /// missing and [create] is false.
  Future<String?> ynabFolder({bool create = false});

  /// Every file below [folder] at any depth, and a cursor for [changedSince].
  Future<({List<CloudEntry> files, String cursor})> listFiles(String folder);

  /// Immediate subfolders of [folder], as full paths. Empty if it is missing.
  Future<List<String>> listFolders(String folder);

  /// Whether anything below the listed folder changed since [cursor].
  Future<({bool changed, String cursor})> changedSince(String cursor);

  /// Writes a file's content to [destination] and returns its revision.
  /// Throws [CloudNotFound] for a missing file.
  Future<String> download(
    String path,
    File destination, {
    int maxBytes = 64 * 1024 * 1024,
  });

  /// Uploads [bytes] and returns the new revision. Throws [CloudConflict]
  /// when [mode]'s condition is not met.
  Future<String> upload(String path, List<int> bytes, CloudWrite mode);
}
