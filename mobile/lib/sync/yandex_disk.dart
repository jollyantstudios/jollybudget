import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:crypto/crypto.dart';

import 'cloud_provider.dart';

class YandexAuthorization {
  YandexAuthorization() : _verifier = _makeVerifier();

  static const clientId = 'e83f0a89fb514ef4a6070d0992870e30';
  final String _verifier;

  static String _makeVerifier() {
    final random = Random.secure();
    return base64UrlEncode(List.generate(32, (_) => random.nextInt(256)))
        .replaceAll('=', '');
  }

  Uri get url => Uri.https('oauth.yandex.com', '/authorize', {
    'client_id': clientId,
    'response_type': 'code',
    'redirect_uri': 'https://oauth.yandex.ru/verification_code',
    'scope': 'cloud_api:disk.read cloud_api:disk.write',
    'code_challenge_method': 'S256',
    'code_challenge': base64UrlEncode(
      sha256.convert(ascii.encode(_verifier)).bytes,
    ).replaceAll('=', ''),
  });

  Future<YandexDisk> exchange(String code) async {
    final http = HttpClient();
    try {
      final request = await http.postUrl(
        Uri.https('oauth.yandex.com', '/token'),
      );
      request.headers.contentType = ContentType(
        'application',
        'x-www-form-urlencoded',
      );
      request.write(
        Uri(
          queryParameters: {
            'client_id': clientId,
            'grant_type': 'authorization_code',
            'code': code.trim(),
            'code_verifier': _verifier,
          },
        ).query,
      );
      final reply = await request.close();
      if (reply.statusCode != 200) throw const YandexSignInRequired();
      final json =
          jsonDecode(await _read(reply, 65536)) as Map<String, dynamic>;
      return YandexDisk(json['access_token'] as String);
    } finally {
      http.close(force: true);
    }
  }
}

Future<List<int>> _bytes(HttpClientResponse reply, int limit) async {
  final bytes = <int>[];
  await for (final chunk in reply.timeout(const Duration(seconds: 90))) {
    if (chunk.length > limit - bytes.length) {
      throw const FormatException('Cloud budget file is too large.');
    }
    bytes.addAll(chunk);
  }
  return bytes;
}

Future<String> _read(HttpClientResponse reply, int limit) async =>
    utf8.decode(await _bytes(reply, limit));

class YandexMissing implements CloudNotFound {
  const YandexMissing();
}

class YandexSignInRequired implements CloudAuthorizationRequired {
  const YandexSignInRequired();
}

class YandexDisk implements CloudProvider {
  YandexDisk(this._token);

  static const root = '/jolly-budget';
  final String _token;
  final _http = HttpClient()..connectionTimeout = const Duration(seconds: 20);

  @override
  String get id => 'yandex-disk';
  @override
  String get name => 'Yandex Disk';

  void close() => _http.close(force: true);

  Future<HttpClientResponse> _request(
    String method,
    Uri uri, {
    List<int>? bytes,
    bool authorize = false,
  }) async {
    final request = await _http.openUrl(method, uri);
    request.followRedirects = !authorize;
    if (authorize) request.headers.set('Authorization', 'OAuth $_token');
    if (bytes != null) {
      request.contentLength = bytes.length;
      request.add(bytes);
    }
    return request.close().timeout(const Duration(seconds: 90));
  }

  Future<Map<String, dynamic>?> _api(
    String method,
    String path, {
    String suffix = '',
    Map<String, String> query = const {},
    bool allowExistingFolder = false,
  }) async {
    final response = await _request(
      method,
      Uri.https('cloud-api.yandex.net', '/v1/disk/resources$suffix', {
        'path': path,
        ...query,
      }),
      authorize: true,
    );
    if (response.statusCode == 200) {
      return jsonDecode(await _read(response, 16 * 1024 * 1024))
          as Map<String, dynamic>;
    }
    await response.drain<void>();
    switch (response.statusCode) {
      case 201:
        return {};
      case 401:
        throw const YandexSignInRequired();
      case 404:
        return null;
      case 409:
        if (allowExistingFolder &&
            (await _api('GET', path))?['type'] == 'dir') {
          return {};
        }
        throw CloudConflict(path);
      default:
        throw HttpException(name);
    }
  }

  Future<void> _mkdir(String path) async {
    if (await _api('PUT', path, allowExistingFolder: true) == null) {
      throw const YandexMissing();
    }
  }

  Future<List<Map<String, dynamic>>> _children(String folder) async {
    final items = <Map<String, dynamic>>[];
    while (items.length < 100000) {
      final page = await _api(
        'GET',
        folder,
        query: {'limit': '100', 'offset': '${items.length}'},
      );
      if (page == null) throw const YandexMissing();
      final embedded = page['_embedded'] as Map<String, dynamic>;
      final children = (embedded['items'] as List).cast<Map<String, dynamic>>();
      items.addAll(children);
      if (children.isEmpty || items.length >= (embedded['total'] as int)) {
        return items;
      }
    }
    throw HttpException(name);
  }

  @override
  Future<String> folderId(String folder) => folderPath(folder);

  @override
  Future<String> folderPath(String idOrPath) async {
    if ((await _api('GET', idOrPath))?['type'] != 'dir') {
      throw const YandexMissing();
    }
    return idOrPath;
  }

  @override
  Future<String?> ynabFolder({bool create = false}) async {
    if ((await _api('GET', root))?['type'] == 'dir') return root;
    if (!create) return null;
    await _mkdir(root);
    return root;
  }

  @override
  Future<List<String>> listFolders(String folder) async {
    if (folder == root && await ynabFolder() == null) return [];
    return [
      for (final item in await _children(folder))
        if (item['type'] == 'dir') '$folder/${item['name']}',
    ];
  }

  @override
  Future<({List<CloudEntry> files, String cursor})> listFiles(
    String folder,
  ) async {
    final files = <CloudEntry>[];
    Future<void> walk(String prefix, int depth) async {
      if (depth > 32) throw HttpException(name);
      for (final item in await _children('$folder$prefix')) {
        final relative = '$prefix/${item['name']}';
        if (item['type'] == 'dir') {
          await walk(relative, depth + 1);
        } else {
          files.add(
            CloudEntry(
              relative.substring(1),
              item['md5'] as String,
              size: item['size'] as int,
            ),
          );
        }
      }
    }

    await walk('', 0);
    return (files: files, cursor: folder);
  }

  @override
  Future<({bool changed, String cursor})> changedSince(String cursor) async =>
      (changed: true, cursor: cursor);

  Future<Uri> _transfer(
    String operation,
    String path, [
    Map<String, String> query = const {},
  ]) async {
    final link = await _api('GET', path, suffix: '/$operation', query: query);
    if (link == null) throw const YandexMissing();
    final uri = Uri.parse(link['href'] as String);
    if (uri.scheme != 'https' || uri.host.isEmpty) throw HttpException(name);
    return uri;
  }

  @override
  Future<String> download(
    String path,
    File destination, {
    int maxBytes = 64 * 1024 * 1024,
  }) async {
    final response = await _request('GET', await _transfer('download', path));
    if (response.statusCode != 200) {
      await response.drain<void>();
      if (response.statusCode == 404) throw const YandexMissing();
      throw HttpException(name);
    }
    final bytes = await _bytes(response, maxBytes);
    await destination.writeAsBytes(bytes);
    return md5.convert(bytes).toString();
  }

  @override
  Future<String> upload(String path, List<int> bytes, CloudWrite mode) async {
    final parts = path.split('/').where((part) => part.isNotEmpty).toList();
    var parent = '';
    for (final part in parts.take(parts.length - 1)) {
      parent = '$parent/$part';
      await _mkdir(parent);
    }
    final url = await _transfer('upload', path, {
      'overwrite': (mode is ReplaceRevision).toString(),
    });
    if (mode is ReplaceRevision &&
        (await _api('GET', path))?['md5'] != mode.rev) {
      throw CloudConflict(path);
    }
    final response = await _request('PUT', url, bytes: bytes);
    await response.drain<void>();
    switch (response.statusCode) {
      case 201:
      case 202:
        return md5.convert(bytes).toString();
      case 409:
      case 412:
        throw CloudConflict(path);
      default:
        throw HttpException(name);
    }
  }
}
