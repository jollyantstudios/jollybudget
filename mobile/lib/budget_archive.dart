import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:ffi/ffi.dart';
import 'package:file_picker/file_picker.dart';
import 'package:path_provider/path_provider.dart';

import 'budget.dart';
import 'budget_engine.dart';

Future<Budget> readBudgetArchive(PlatformFile selected) =>
    _withArchive(selected, (directory, archivePath) async {
      final stagingPath = await _stage(directory, 'read');
      final result = await _readInWorker(archivePath, stagingPath);
      return Budget(result['budget'] as Json);
    });

Future<bool> editBudgetArchive(
  PlatformFile selected, {
  required Future<Json?> Function(Budget) chooseEdit,
  required String device,
  Future<bool> Function()? retryExport,
}) => _withArchive(selected, (directory, archivePath) async {
  final readPath = await _stage(directory, 'read');
  final result = await _readInWorker(archivePath, readPath);
  final budget = Budget(result['budget'] as Json);
  final edit = await chooseEdit(budget);
  if (edit == null) return false;
  final writePath = await _stage(directory, 'write');
  final outputPath = '${directory.path}/edited.zip';
  final request = jsonEncode({...edit, 'device': device});
  await _writeInWorker(archivePath, writePath, outputPath, request);
  final output = File(outputPath);
  if (await output.length() > 32 * 1024 * 1024) {
    throw const FormatException(
      'The edited ZIP is too large to export on mobile.',
    );
  }
  final base = selected.name.replaceFirst(
    RegExp(r'\.zip$', caseSensitive: false),
    '',
  );
  final bytes = await output.readAsBytes();
  do {
    final saved = await FilePicker.saveFile(
      fileName: '$base-edited.zip',
      mimeType: 'application/zip',
      bytes: bytes,
    );
    if (saved != null) return true;
  } while (retryExport != null && await retryExport());
  return false;
});

Future<({Budget budget, Map<String, int> knowledge})> readDropboxArchive(
  String archivePath,
  String stagingPath,
) async {
  final result = await _readInWorker(archivePath, stagingPath);
  if (result['hasConflicts'] == true) {
    throw const FormatException(
      'This Dropbox budget contains unresolved changes.',
    );
  }
  return (
    budget: Budget(result['budget'] as Json),
    knowledge: Map<String, int>.from(result['knowledge'] as Map),
  );
}

Future<String> _stage(Directory parent, String name) async =>
    (await Directory('${parent.path}/$name').create()).path;

// Materialize the picker stream in private staging so Rust can read a regular
// file. The action must finish consuming staged files before cleanup.
Future<T> _withArchive<T>(
  PlatformFile selected,
  Future<T> Function(Directory, String) action,
) async {
  final cache = await getTemporaryDirectory();
  final stage = await cache.createTemp('jolly-budget-import-');
  try {
    final source = File('${stage.path}/source.zip');
    final stream = await source.open(mode: FileMode.write);
    try {
      var length = 0;
      await for (final chunk in selected.readAsByteStream()) {
        length += chunk.length;
        if (length > 64 * 1024 * 1024) {
          throw const FormatException('Budget archive is larger than 64 MB.');
        }
        await stream.writeFrom(chunk);
      }
    } finally {
      await stream.close();
    }

    return await action(stage, source.path);
  } finally {
    await stage.delete(recursive: true);
  }
}

// Keep the worker closures outside the picker and edit callbacks. The worker
// only needs paths and JSON, while those callbacks may hold Flutter state.
Future<Json> _readInWorker(String source, String staging) =>
    Isolate.run(() => _read(source, staging));

Future<void> _writeInWorker(
  String source,
  String staging,
  String output,
  String request,
) => Isolate.run(() => _write(source, staging, output, request));

Json _read(String source, String staging) {
  final library = budgetEngineLibrary();
  final read = library
      .lookupFunction<
        Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>),
        Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>)
      >('ob_mobile_read_archive');
  final result = invokeBudgetEngine(library, [
    source,
    staging,
  ], (args) => read(args[0], args[1]));
  return result;
}

void _write(String source, String staging, String output, String request) {
  final library = budgetEngineLibrary();
  final write = library
      .lookupFunction<
        Pointer<Utf8> Function(
          Pointer<Utf8>,
          Pointer<Utf8>,
          Pointer<Utf8>,
          Pointer<Utf8>,
        ),
        Pointer<Utf8> Function(
          Pointer<Utf8>,
          Pointer<Utf8>,
          Pointer<Utf8>,
          Pointer<Utf8>,
        )
      >('ob_mobile_write_budget_edit');
  invokeBudgetEngine(library, [
    source,
    staging,
    output,
    request,
  ], (args) => write(args[0], args[1], args[2], args[3]));
}
