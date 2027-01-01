import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';

import '../budget.dart';
import 'cloud_provider.dart';

class CloudBackup {
  CloudBackup(this.name, this.budget, this.pending, this.sent);

  factory CloudBackup.decode(String text) {
    final data = jsonDecode(text) as Json;
    if (data['format'] != 'open-budget-recovery' || data['version'] != 1) {
      throw const FormatException('Choose a Jolly Budget recovery file.');
    }
    return CloudBackup(
      data['name'] as String,
      Budget(data['budget'] as Json),
      rows(data['pending']).map(PendingEntry.fromJson).toList(),
      (data['sent'] as List).cast<String>().toSet(),
    );
  }

  factory CloudBackup.capture(String name, BudgetStore store) =>
      CloudBackup(name, store.budget!, store.pending, store.sent);

  final String name;
  final Budget budget;
  final List<PendingEntry> pending;
  final Set<String> sent;

  List<int> encode() => utf8.encode(
    jsonEncode({
      'format': 'open-budget-recovery',
      'version': 1,
      'name': name,
      'budget': budget.source,
      'pending': pending.map((entry) => entry.toJson()).toList(),
      'sent': sent.toList(),
    }),
  );
}

/// An immutable, independently recoverable copy. Its name includes the digest
/// so retries can safely target the same file and never replace older copies.
Future<void> sendCloudBackup(
  CloudProvider provider,
  String budgetId,
  List<int> bytes,
  String digest,
) async {
  final folder = await provider.ynabFolder(create: true);
  if (folder == null) {
    throw const FormatException('Could not open the cloud backup folder.');
  }
  final name = 'Jolly Budget Recovery $budgetId $digest.json';
  final path = '$folder/$name';
  try {
    await provider.upload(path, bytes, const CreateOnly());
  } on CloudConflict {
    final stage = await Directory.systemTemp.createTemp(
      'jolly-budget-recovery-',
    );
    try {
      final file = File('${stage.path}/copy');
      await provider.download(path, file, maxBytes: bytes.length);
      if ((await sha256.bind(file.openRead()).first).toString() != digest) {
        rethrow;
      }
    } finally {
      await stage.delete(recursive: true);
    }
  }
}

Future<CloudBackup> readCloudBackup(String path) async {
  final file = File(path);
  if (await file.length() > 64 * 1024 * 1024) {
    throw const FormatException('The recovery file is too large.');
  }
  return CloudBackup.decode(await file.readAsString());
}

String cloudBackupDigest(List<int> bytes) => sha256.convert(bytes).toString();
