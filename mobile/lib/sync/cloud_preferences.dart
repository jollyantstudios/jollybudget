import 'dart:convert';
import 'dart:io';

/// False in the Android build without Google libraries, which is made with
/// `--dart-define=GOOGLE=false`. See scripts/build-android.sh.
const googleLibraries = bool.fromEnvironment('GOOGLE', defaultValue: true);

enum CloudService {
  dropbox('dropbox', 'Dropbox'),
  googleDrive('google-drive', 'Google Drive'),
  icloud('icloud', 'iCloud Drive'),
  yandexDisk('yandex-disk', 'Yandex Disk');

  const CloudService(this.id, this.label);
  final String id;
  final String label;

  bool get available => switch (this) {
    CloudService.dropbox => Platform.isAndroid || Platform.isIOS,
    CloudService.googleDrive => Platform.isAndroid && googleLibraries,
    CloudService.icloud => Platform.isIOS,
    CloudService.yandexDisk => Platform.isAndroid || Platform.isIOS,
  };
}

typedef SyncDirections = ({bool pull, bool push});

class CloudPreferences {
  CloudPreferences(this.budgetFile, this.linkedProvider);

  final File budgetFile;
  final String? Function() linkedProvider;
  final _directions = <CloudService, SyncDirections>{};
  File get _file => File('${budgetFile.path}.cloud-preferences');

  SyncDirections operator [](CloudService provider) {
    final linked = linkedProvider() == provider.id;
    return _directions[provider] ?? (pull: linked, push: linked);
  }

  Future<void> load() async {
    if (!await _file.exists()) return;
    final data = jsonDecode(await _file.readAsString()) as Map<String, dynamic>;
    for (final provider in CloudService.values) {
      if (data[provider.id] case final Map<String, dynamic> value) {
        _directions[provider] = (
          pull: value['pull'] == true,
          push: value['push'] == true,
        );
      }
    }
  }

  Future<void> change(CloudService provider, SyncDirections directions) async {
    final next = {..._directions, provider: directions};
    final temporary = File('${_file.path}.tmp');
    await temporary.writeAsString(
      jsonEncode({
        for (final entry in next.entries)
          entry.key.id: {'pull': entry.value.pull, 'push': entry.value.push},
      }),
      flush: true,
    );
    await temporary.rename(_file.path);
    _directions[provider] = directions;
  }
}
