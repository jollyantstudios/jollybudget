import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:crypto/crypto.dart';

import 'budget.dart';
import 'sync/cloud_provider.dart';
import 'sync/cloud_sync.dart';

class DropboxAuthorization {
  DropboxAuthorization(this.appKey, {this.redirectUri})
    : _verifier = _base64Url(List.generate(32, (_) => _random.nextInt(256)));

  static final _random = Random.secure();
  static String _base64Url(List<int> bytes) =>
      base64UrlEncode(bytes).replaceAll('=', '');

  static final mobileRedirect = Uri.http(
    '127.0.0.1:53819',
    '/dropbox/callback',
  );

  static const scopes = [
    'files.content.read',
    'files.content.write',
    'files.metadata.read',
  ];

  final String appKey;
  final Uri? redirectUri;
  final String _state = _base64Url(
    List.generate(32, (_) => _random.nextInt(256)),
  );

  String? callbackCode(Uri uri) {
    if (redirectUri == null || uri.path != redirectUri!.path) return null;
    final parameters = uri.queryParametersAll;
    final state = parameters['state'];
    final code = parameters['code'];
    if (parameters.containsKey('error') ||
        state?.length != 1 ||
        state!.single != _state ||
        code?.length != 1 ||
        code!.single.isEmpty) {
      return null;
    }
    return code.single;
  }

  final String _verifier;

  Uri get url => Uri.https('www.dropbox.com', '/oauth2/authorize', {
    'client_id': appKey,
    'response_type': 'code',
    if (redirectUri != null) 'redirect_uri': redirectUri.toString(),
    if (redirectUri != null) 'state': _state,
    'code_challenge_method': 'S256',
    'code_challenge': _base64Url(sha256.convert(ascii.encode(_verifier)).bytes),
    // Writing lets this phone register as a YNAB device and upload its own
    // changes.
    'scope': scopes.join(' '),
    'token_access_type': 'offline',
  });

  Future<DropboxSession> exchange(String code) async {
    final token = await _tokenRequest({
      'client_id': appKey,
      'code': code.trim(),
      if (redirectUri != null) 'redirect_uri': redirectUri.toString(),
      'code_verifier': _verifier,
      'grant_type': 'authorization_code',
    });
    final refreshToken = token['refresh_token'];
    if (refreshToken is! String || refreshToken.isEmpty) {
      throw const DropboxAuthorizationRequired();
    }
    return DropboxSession._(appKey, refreshToken, token);
  }
}

class DropboxAuthorizationRequired implements CloudAuthorizationRequired {
  const DropboxAuthorizationRequired();
}

Future<Json> _tokenRequest(Map<String, String> form) async {
  final client = HttpClient()..connectionTimeout = const Duration(seconds: 15);
  try {
    final request = await client.postUrl(
      Uri.https('api.dropboxapi.com', '/oauth2/token'),
    );
    request.followRedirects = false;
    request.headers.contentType = ContentType(
      'application',
      'x-www-form-urlencoded',
      charset: 'utf-8',
    );
    request.write(Uri(queryParameters: form).query);
    final response = await request.close().timeout(const Duration(seconds: 30));
    if (response.statusCode == HttpStatus.badRequest ||
        response.statusCode == HttpStatus.unauthorized) {
      throw const DropboxAuthorizationRequired();
    }
    if (response.statusCode != HttpStatus.ok) {
      throw const FormatException(
        'Dropbox authorization is temporarily unavailable.',
      );
    }
    return jsonDecode(
      await utf8.decoder
          .bind(response)
          .join()
          .timeout(const Duration(seconds: 30)),
    ) as Json;
  } finally {
    client.close(force: true);
  }
}

class DropboxFolderMissing implements CloudNotFound {
  const DropboxFolderMissing();
}

bool isDropboxFolderMissing(String body) {
  try {
    final payload = jsonDecode(body);
    if (payload is! Map) return false;
    final error = payload['error'];
    if (error is! Map || error['.tag'] != 'path') return false;
    final path = error['path'];
    return path is Map && path['.tag'] == 'not_found';
  } on FormatException {
    return false;
  }
}

/// True for an upload refused because a file exists or changed revision.
bool isDropboxWriteConflict(String body) {
  try {
    final payload = jsonDecode(body);
    if (payload is! Map) return false;
    final error = payload['error'];
    if (error is! Map || error['.tag'] != 'path') return false;
    final reason = (error['path'] as Map?)?['reason'];
    return reason is Map && reason['.tag'] == 'conflict';
  } on FormatException {
    return false;
  }
}

Future<String> _body(HttpClientResponse response) =>
    utf8.decoder.bind(response).join().timeout(const Duration(seconds: 30));

/// Dropbox-API-Arg must be ASCII: escape everything else as JSON \u escapes.
String _apiArgument(Json argument) => jsonEncode(argument).replaceAllMapped(
  RegExp(r'[^\x00-\x7F]'),
  (match) => match[0]!.codeUnits
      .map((unit) => '\\u${unit.toRadixString(16).padLeft(4, '0')}')
      .join(),
);

class DropboxSession {
  DropboxSession._(this._appKey, this._refreshToken, Json token) {
    _installToken(token);
  }

  factory DropboxSession.fromNative(Json credential, String expectedAppKey) {
    final appKey = credential['appKey'];
    final refreshToken = credential['refreshToken'];
    final accessToken = credential['accessToken'];
    final expiresAt = credential['expiresAt'];
    if (appKey != expectedAppKey ||
        refreshToken is! String ||
        refreshToken.isEmpty ||
        accessToken is! String ||
        accessToken.isEmpty ||
        expiresAt is! int) {
      throw const DropboxAuthorizationRequired();
    }
    final expiresIn =
        (expiresAt - DateTime.now().millisecondsSinceEpoch) ~/ 1000;
    return DropboxSession._(expectedAppKey, refreshToken, {
      'access_token': accessToken,
      'expires_in': expiresIn > 0 ? expiresIn : 1,
    });
  }

  final String _appKey;
  final String _refreshToken;
  late String _accessToken;
  late DateTime _expiresAt;

  void _installToken(Json token) {
    final accessToken = token['access_token'];
    final expires = token['expires_in'];
    if (accessToken is! String ||
        accessToken.isEmpty ||
        expires is! int ||
        expires <= 0) {
      throw const DropboxAuthorizationRequired();
    }
    _accessToken = accessToken;
    _expiresAt = DateTime.now().add(Duration(seconds: expires));
  }

  Future<String> accessToken() async {
    if (!_expiresAt.isAfter(DateTime.now().add(const Duration(minutes: 1)))) {
      _installToken(
        await _tokenRequest({
          'client_id': _appKey,
          'refresh_token': _refreshToken,
          'grant_type': 'refresh_token',
        }),
      );
    }
    return _accessToken;
  }

  Future<Json> _call(String route, Json arguments) async {
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 15);
    try {
      final request = await client.postUrl(
        Uri.https('api.dropboxapi.com', '/2/files/$route'),
      );
      request.followRedirects = false;
      request.headers.contentType = ContentType.json;
      request.headers.set(
        HttpHeaders.authorizationHeader,
        'Bearer ${await accessToken()}',
      );
      request.write(jsonEncode(arguments));
      final response = await request.close().timeout(
        const Duration(seconds: 30),
      );
      if (response.statusCode == HttpStatus.unauthorized) {
        throw const DropboxAuthorizationRequired();
      }
      if (response.statusCode != HttpStatus.ok) {
        if (response.statusCode == HttpStatus.conflict &&
            isDropboxFolderMissing(await _body(response))) {
          throw const DropboxFolderMissing();
        }
        throw FormatException(
          'Dropbox could not read the folder (${response.statusCode}).',
        );
      }
      return jsonDecode(await _body(response)) as Json;
    } finally {
      client.close(force: true);
    }
  }

  /// Budgets in `/.ynabSettings.yroot` and the default budgets folder.
  Future<List<String>> budgets() async {
    final provider = DropboxProvider(this);
    final root = (await provider.ynabFolder(create: true))!;
    return {
      ...await provider.listFolders(root),
      ...await provider.listFolders('/YNAB4'),
      ...await findCloudBudgets(provider),
    }.where(isCloudBudgetPath).toList()..sort();
  }

  Future<String> cursor(String folderId) async {
    final result = await _call('list_folder/get_latest_cursor', {
      'path': folderId,
      'recursive': true,
    });
    return result['cursor'] as String;
  }

  Future<({String cursor, bool changed})> changes(String cursor) async {
    var page = await _call('list_folder/continue', {'cursor': cursor});
    var changed = rows(page['entries']).isNotEmpty;
    while (page['has_more'] == true) {
      page = await _call('list_folder/continue', {'cursor': page['cursor']});
      changed = changed || rows(page['entries']).isNotEmpty;
    }
    return (cursor: page['cursor'] as String, changed: changed);
  }
}

/// Dropbox holds this request until the cursor has changes or the wait expires.
Future<({bool changed, Duration backoff})> waitForDropboxChanges(
  HttpClient client,
  String cursor, {
  Uri? endpoint,
}) async {
  const waitSeconds = 120;
  final request = await client.postUrl(
    endpoint ??
        Uri.https('notify.dropboxapi.com', '/2/files/list_folder/longpoll'),
  );
  request.followRedirects = false;
  request.headers.contentType = ContentType.json;
  request.write(jsonEncode({'cursor': cursor, 'timeout': waitSeconds}));
  // Dropbox may add up to 90 seconds of server-side jitter.
  final response = await request.close().timeout(
    const Duration(seconds: waitSeconds + 100),
  );
  final body = await _body(response);
  if (response.statusCode == HttpStatus.tooManyRequests) {
    final seconds =
        int.tryParse(response.headers.value('retry-after') ?? '') ?? 30;
    return (
      changed: false,
      backoff: Duration(seconds: seconds > 0 ? seconds : 30),
    );
  }
  if (response.statusCode == HttpStatus.conflict) {
    if (isDropboxFolderMissing(body)) throw const DropboxFolderMissing();
    final result = jsonDecode(body);
    if (result is Json &&
        result['error'] is Json &&
        result['error']['.tag'] == 'reset') {
      throw const DropboxCursorExpired();
    }
  }
  if (response.statusCode != HttpStatus.ok) {
    throw HttpException(
      'Dropbox notification failed (${response.statusCode}).',
    );
  }
  final result = jsonDecode(body) as Json;
  final seconds = result['backoff'] as int? ?? 0;
  return (
    changed: result['changes'] as bool,
    backoff: Duration(seconds: seconds),
  );
}

class DropboxCursorExpired implements Exception {
  const DropboxCursorExpired();
}

/// Dropbox as a [CloudProvider], using the v2 HTTP API. Uploads use `add` and `update` modes with
/// `strict_conflict`, so a refused condition comes back as [CloudConflict]
/// rather than a renamed "conflicted copy".
class DropboxProvider implements CloudProvider {
  DropboxProvider(this.session);

  final DropboxSession session;

  @override
  String get id => 'dropbox';

  @override
  String get name => 'Dropbox';

  static const budgetRoot = '/jolly-budget';

  @override
  Future<String?> ynabFolder({bool create = false}) async {
    if (create) {
      try {
        await folderId(budgetRoot);
      } on DropboxFolderMissing {
        try {
          await session._call('create_folder_v2', {
            'path': budgetRoot,
            'autorename': false,
          });
        } on FormatException {
          // Another device may have created the root concurrently.
          await folderId(budgetRoot);
        }
      }
    }
    return budgetRoot;
  }

  Future<String> writableBudgetPath(String source) async {
    if (!isCloudBudgetPath(source)) throw const DropboxFolderMissing();
    if (source.toLowerCase().startsWith('$budgetRoot/')) return source;
    await ynabFolder(create: true);
    final target = '$budgetRoot/${source.split('/').last}';
    try {
      await folderId(target);
    } on DropboxFolderMissing {
      try {
        await session._call('copy_v2', {
          'from_path': source,
          'to_path': target,
          'autorename': false,
        });
      } on FormatException {
        // Reuse a concurrent copy only after checking its package identity.
        await folderId(target);
      }
    }
    final stage = await Directory.systemTemp.createTemp(
      'jolly-budget-dropbox-',
    );
    try {
      Future<String> dataFolder(String path) async {
        final metadata = File('${stage.path}/Budget.ymeta');
        await download('$path/Budget.ymeta', metadata, maxBytes: 1024 * 1024);
        return (jsonDecode(await metadata.readAsString())
                as Json)['relativeDataFolderName']
            as String;
      }

      final original = await dataFolder(source);
      if (original != await dataFolder(target)) {
        if (original.isNotEmpty &&
            original != '.' &&
            original != '..' &&
            !original.contains('/') &&
            !original.contains(r'\')) {
          try {
            await folderId('$target/$original');
            return target;
          } on DropboxFolderMissing {
            // No retained generation links the two packages.
          }
        }
        throw const FormatException(
          'A different budget with the same name already exists in /jolly-budget.',
        );
      }
      return target;
    } finally {
      await stage.delete(recursive: true);
    }
  }

  @override
  Future<String> folderId(String folder) async {
    final metadata = await session._call('get_metadata', {'path': folder});
    final id = metadata['id'];
    if (metadata['.tag'] != 'folder' || id is! String || id.isEmpty) {
      throw const DropboxFolderMissing();
    }
    return id;
  }

  @override
  Future<String> folderPath(String idOrPath) async {
    final metadata = await session._call('get_metadata', {'path': idOrPath});
    final path = metadata['path_display'];
    if (metadata['.tag'] != 'folder' || path is! String) {
      throw const DropboxFolderMissing();
    }
    return path;
  }

  @override
  Future<({List<CloudEntry> files, String cursor})> listFiles(
    String folder,
  ) async {
    final root = await folderPath(folder);
    final prefix = '${root.toLowerCase()}/';
    var page = await session._call('list_folder', {
      'path': root,
      'recursive': true,
      'include_deleted': false,
    });
    final files = <CloudEntry>[];
    while (true) {
      for (final entry in rows(page['entries'])) {
        final display = entry['path_display'];
        final lower = entry['path_lower'];
        final rev = entry['rev'];
        if (entry['.tag'] != 'file' ||
            display is! String ||
            lower is! String ||
            rev is! String ||
            !lower.startsWith(prefix)) {
          continue;
        }
        // Dropbox may report a parent's case differently from the listed
        // folder's; the lengths still match.
        files.add(
          CloudEntry(
            display.substring(prefix.length),
            rev,
            size: entry['size'] as int? ?? 0,
          ),
        );
      }
      if (page['has_more'] != true) break;
      page = await session._call('list_folder/continue', {
        'cursor': page['cursor'],
      });
    }
    return (files: files, cursor: page['cursor'] as String);
  }

  @override
  Future<List<String>> listFolders(String folder) async {
    final Json firstPage;
    try {
      firstPage = await session._call('list_folder', {'path': folder});
    } on DropboxFolderMissing {
      return [];
    }
    var page = firstPage;
    final paths = <String>[];
    while (true) {
      for (final entry in rows(page['entries'])) {
        final path = entry['path_display'];
        if (entry['.tag'] == 'folder' && path is String) paths.add(path);
      }
      if (page['has_more'] != true) break;
      page = await session._call('list_folder/continue', {
        'cursor': page['cursor'],
      });
    }
    return paths;
  }

  @override
  Future<({bool changed, String cursor})> changedSince(String cursor) async {
    final result = await session.changes(cursor);
    return (changed: result.changed, cursor: result.cursor);
  }

  Future<HttpClientResponse> _content(
    HttpClient client,
    String route,
    Json argument, {
    List<int>? body,
  }) async {
    final request = await client.postUrl(
      Uri.https('content.dropboxapi.com', '/2/files/$route'),
    );
    request.followRedirects = false;
    request.headers.set(
      HttpHeaders.authorizationHeader,
      'Bearer ${await session.accessToken()}',
    );
    request.headers.set('Dropbox-API-Arg', _apiArgument(argument));
    if (body == null) {
      request.contentLength = 0;
    } else {
      request.headers.contentType = ContentType('application', 'octet-stream');
      request.contentLength = body.length;
      request.add(body);
    }
    final response = await request.close().timeout(const Duration(seconds: 45));
    if (response.statusCode == HttpStatus.unauthorized) {
      // Includes a token linked before uploads needed the write scope.
      throw const DropboxAuthorizationRequired();
    }
    return response;
  }

  @override
  Future<String> download(
    String path,
    File destination, {
    int maxBytes = 64 * 1024 * 1024,
  }) async {
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 15);
    try {
      final response = await _content(client, 'download', {'path': path});
      if (response.statusCode != HttpStatus.ok) {
        final body = await _body(response);
        if (response.statusCode == HttpStatus.conflict &&
            isDropboxFolderMissing(body)) {
          throw const DropboxFolderMissing();
        }
        throw FormatException(
          'Could not download from Dropbox (${response.statusCode}).',
        );
      }
      final result = jsonDecode(
        response.headers.value('Dropbox-API-Result') ?? '{}',
      ) as Json;
      final rev = result['rev'];
      if (rev is! String || rev.isEmpty) {
        throw const FormatException('Dropbox did not return a file revision.');
      }
      if (response.contentLength > maxBytes) {
        throw const FormatException('The Dropbox file is too large.');
      }
      final output = await destination.open(mode: FileMode.write);
      try {
        var bytes = 0;
        await for (final chunk in response.timeout(
          const Duration(seconds: 30),
        )) {
          bytes += chunk.length;
          if (bytes > maxBytes) {
            throw const FormatException('The Dropbox file is too large.');
          }
          await output.writeFrom(chunk);
        }
      } finally {
        await output.close();
      }
      return rev;
    } finally {
      client.close(force: true);
    }
  }

  Future<String?> _alreadyUploaded(String path, List<int> bytes) async {
    final stage = await Directory.systemTemp.createTemp('jolly-budget-upload-');
    try {
      final file = File('${stage.path}/remote');
      final revision = await download(path, file, maxBytes: bytes.length);
      final checksum = await sha256.bind(file.openRead()).first;
      return checksum == sha256.convert(bytes) ? revision : null;
    } on CloudNotFound {
      return null;
    } on FormatException {
      // The conflicting file may be larger than the expected upload.
      return null;
    } finally {
      await stage.delete(recursive: true);
    }
  }

  @override
  Future<String> upload(String path, List<int> bytes, CloudWrite mode) async {
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 15);
    try {
      final response = await _content(client, 'upload', {
        'path': path,
        'mode': switch (mode) {
          CreateOnly() => {'.tag': 'add'},
          ReplaceRevision(:final rev) => {'.tag': 'update', 'update': rev},
        },
        'autorename': false,
        'mute': true,
        'strict_conflict': true,
      }, body: bytes);
      final body = await _body(response);
      if (response.statusCode == HttpStatus.conflict &&
          isDropboxWriteConflict(body)) {
        final replayed = await _alreadyUploaded(path, bytes);
        if (replayed != null) return replayed;
        throw CloudConflict(path);
      }
      if (response.statusCode != HttpStatus.ok) {
        throw FormatException(
          'Could not upload to Dropbox (${response.statusCode}).',
        );
      }
      final rev = (jsonDecode(body) as Json)['rev'];
      if (rev is! String || rev.isEmpty) {
        throw const FormatException('Dropbox did not return a file revision.');
      }
      return rev;
    } finally {
      client.close(force: true);
    }
  }
}

typedef DropboxSnapshot = ({
  Budget budget,
  String folderId,
  Map<String, int> knowledge,
  CloudSyncStatus status,
  int waiting,
});

bool isDropboxBudgetPath(String path) => isCloudBudgetPath(path);

/// The local mirror for a Dropbox budget, named by its folder ID so it
/// survives the folder being renamed or moved.
Directory dropboxMirror(Directory root, String folderId) => Directory(
  '${root.path}/dropbox/'
  '${sha256.convert(utf8.encode(folderId)).toString().substring(0, 24)}',
);

/// Syncs a Dropbox budget (by path or folder ID) into its local mirror, as a
/// YNAB device would, and returns the merged budget.
Future<DropboxSnapshot> downloadDropboxBudget(
  String path,
  DropboxSession session, {
  required Directory mirrors,
  required String device,
  required String deviceName,
  bool advertise = true,
}) async {
  final sync = await dropboxBudgetSync(
    path,
    session,
    mirrors: mirrors,
    device: device,
    deviceName: deviceName,
  );
  final snapshot = await sync.pull(advertise: advertise);
  return (
    budget: snapshot.budget,
    folderId: sync.folderIdentifier,
    knowledge: snapshot.knowledge,
    status: snapshot.status,
    waiting: snapshot.waiting,
  );
}

/// A [CloudBudgetSync] for a Dropbox budget, resolved to its current path.
Future<DropboxBudgetSync> dropboxBudgetSync(
  String pathOrId,
  DropboxSession session, {
  required Directory mirrors,
  required String device,
  required String deviceName,
}) async {
  final provider = DropboxProvider(session);
  final id = pathOrId.startsWith('id:')
      ? pathOrId
      : await provider.folderId(pathOrId);
  final mirror = dropboxMirror(mirrors, id);
  final folder = await resolveDropboxWriteFolder(provider, id, mirror);
  return DropboxBudgetSync._(
    id,
    provider: provider,
    folder: folder,
    mirror: mirror,
    device: device,
    deviceName: deviceName,
  );
}

/// Keeps the original mirror and queue while persisting the new Dropbox folder ID.
Future<String> resolveDropboxWriteFolder(
  DropboxProvider provider,
  String sourceId,
  Directory mirror,
) async {
  final pointer = File('${mirror.path}/.dropbox-write-folder');
  if (await pointer.exists()) {
    final id = (await pointer.readAsString()).trim();
    if (!id.startsWith('id:')) throw const DropboxFolderMissing();
    final path = await provider.folderPath(id);
    if (!isCloudBudgetPath(path) ||
        !path.toLowerCase().startsWith('${DropboxProvider.budgetRoot}/')) {
      throw const DropboxFolderMissing();
    }
    return path;
  }

  final source = await provider.folderPath(sourceId);
  final destination = await provider.writableBudgetPath(source);
  if (destination != source) {
    final id = await provider.folderId(destination);
    await mirror.create(recursive: true);
    final stage = await mirror.createTemp('.dropbox-link-');
    try {
      final file = File('${stage.path}/folder');
      await file.writeAsString(id, flush: true);
      await file.rename(pointer.path);
    } finally {
      await stage.delete(recursive: true);
    }
  }
  return destination;
}

class DropboxBudgetSync extends CloudBudgetSync {
  DropboxBudgetSync._(
    this.folderIdentifier, {
    required super.provider,
    required super.folder,
    required super.mirror,
    required super.device,
    required super.deviceName,
  });

  final String folderIdentifier;
}
