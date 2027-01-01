import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:uuid/uuid.dart';

import 'cloud_provider.dart';

class DriveItem {
  const DriveItem(
    this.id,
    this.name,
    this.folder,
    this.revision,
    this.size,
    this.checksum,
  );

  final String id;
  final String name;
  final bool folder;
  final String revision;
  final int size;
  final String? checksum;
}

class DriveFileMissing implements CloudNotFound {
  const DriveFileMissing();
}

/// Reads and writes existing budget packages in Google Drive.
class DriveImport implements CloudProvider {
  DriveImport(this._token);

  static const _host = 'www.googleapis.com';
  final String _token;
  final _client = HttpClient()..connectionTimeout = const Duration(seconds: 20);
  final _files = <String, DriveItem>{};

  @override
  String get id => 'google-drive';
  @override
  String get name => 'Google Drive';

  void close() => _client.close(force: true);

  Future<HttpClientResponse> _request(
    Uri uri, {
    String method = 'GET',
    List<int>? body,
    String? contentType,
    String? revision,
    String? conflictPath,
  }) async {
    if (uri.scheme != 'https' || uri.host != _host) {
      throw const FormatException('Unexpected cloud storage URL.');
    }
    final request = await _client
        .openUrl(method, uri)
        .timeout(const Duration(seconds: 25));
    request.followRedirects = false;
    request.headers.set(HttpHeaders.authorizationHeader, 'Bearer $_token');
    if (revision != null) {
      request.headers.set(HttpHeaders.ifMatchHeader, revision);
    }
    if (contentType != null) {
      request.headers.set(HttpHeaders.contentTypeHeader, contentType);
    }
    if (body != null) {
      request.contentLength = body.length;
      request.add(body);
    }
    final response = await request.close().timeout(const Duration(seconds: 30));
    if (response.statusCode >= 200 && response.statusCode < 300) {
      return response;
    }
    await response.drain<void>().timeout(const Duration(seconds: 15));
    if (conflictPath != null && [404, 409, 412].contains(response.statusCode)) {
      throw CloudConflict(conflictPath);
    }
    if (response.statusCode == 404) throw const DriveFileMissing();
    throw HttpException('Cloud storage returned HTTP ${response.statusCode}.');
  }

  Future<List<DriveItem>> children(String parent) async {
    const googleFolder = 'application/vnd.google-apps.folder';
    final items = <DriveItem>[];
    String? page;
    do {
      final uri = Uri.https(_host, '/drive/v2/files', {
        'q':
            "'${parent.replaceAll(r"\", r"\\").replaceAll("'", r"\'")}' in parents and trashed = false",
        'fields':
            'nextPageToken,items(id,title,mimeType,etag,fileSize,md5Checksum)',
        'maxResults': '1000',
        'pageToken': ?page,
      });
      final response = await _request(uri);
      final data = jsonDecode(
        await utf8.decoder
            .bind(response)
            .join()
            .timeout(const Duration(seconds: 30)),
      ) as Map<String, dynamic>;
      for (final item in (data['items'] as List? ?? const [])) {
        final mimeType = item['mimeType'] as String;
        final folder = mimeType == googleFolder;
        if (!folder && mimeType.startsWith('application/vnd.google-apps.')) {
          continue;
        }
        items.add(
          DriveItem(
            item['id'] as String,
            item['title'] as String,
            folder,
            (item['etag'] ?? '').toString(),
            int.tryParse(item['fileSize'].toString()) ?? 0,
            item['md5Checksum'] as String?,
          ),
        );
      }
      page = data['nextPageToken'] as String?;
    } while (page != null);
    return items;
  }

  @override
  Future<({List<CloudEntry> files, String cursor})> listFiles(
    String folder,
  ) async {
    final metadata = await _json(
      await _request(
        Uri(
          scheme: 'https',
          host: _host,
          pathSegments: ['drive', 'v2', 'files', folder],
          queryParameters: {'fields': 'mimeType,labels(trashed)'},
        ),
      ),
    );
    if (metadata['mimeType'] != 'application/vnd.google-apps.folder' ||
        (metadata['labels'] as Map?)?['trashed'] == true) {
      throw const DriveFileMissing();
    }
    _files.clear();
    Future<void> visit(String parent, String prefix, int depth) async {
      if (depth > 24) {
        throw const FormatException('Cloud package is nested too deeply.');
      }
      final names = <String>{};
      for (final item in await children(parent)) {
        if (item.name == '.' ||
            item.name == '..' ||
            item.name.contains('/') ||
            item.name.contains('\\') ||
            !names.add(item.name.toLowerCase())) {
          throw const FormatException(
            'Cloud package contains ambiguous file names.',
          );
        }
        final path = '$prefix${item.name}';
        if (item.folder) {
          await visit(item.id, '$path/', depth + 1);
        } else {
          _files['$folder/$path'] = item;
        }
      }
    }

    await visit(folder, '', 0);
    return (
      files: [
        for (final entry in _files.entries)
          CloudEntry(
            entry.key.substring(folder.length + 1),
            entry.value.revision,
            size: entry.value.size,
          ),
      ],
      cursor: '',
    );
  }

  @override
  Future<String> download(
    String path,
    File destination, {
    int maxBytes = 64 * 1024 * 1024,
  }) async {
    final item = _files[path];
    if (item == null) throw const DriveFileMissing();
    final uri = Uri(
      scheme: 'https',
      host: _host,
      pathSegments: ['drive', 'v2', 'files', item.id],
      queryParameters: {'alt': 'media'},
    );
    final response = await _request(uri);
    final output = destination.openWrite();
    var bytes = 0;
    try {
      await output.addStream(
        response.timeout(const Duration(seconds: 30)).map((chunk) {
          bytes += chunk.length;
          if (bytes > maxBytes) {
            throw const FormatException('Cloud budget file is too large.');
          }
          return chunk;
        }),
      );
    } finally {
      await output.close();
    }
    return item.revision;
  }

  /// `jolly-budget` in My Drive, matched without regard to case. Drive allows
  /// several folders with one name, so more than one is an error rather than
  /// a guess.
  Future<DriveItem?> _budgetRoot({bool create = false}) async {
    final found = (await children('root'))
        .where(
          (item) => item.folder && item.name.toLowerCase() == 'jolly-budget',
        )
        .toList();
    if (found.length > 1) {
      throw const FormatException(
        'My Drive has more than one jolly-budget folder. Keep one and try again.',
      );
    }
    if (found.isNotEmpty || !create) return found.singleOrNull;
    // Use the created folder directly: a listing straight after the create
    // may not include it yet.
    final made = await _create('jolly-budget', 'root', null);
    return DriveItem(
      made['id'] as String,
      (made['title'] ?? 'jolly-budget') as String,
      true,
      (made['etag'] ?? '').toString(),
      0,
      null,
    );
  }

  @override
  Future<String?> ynabFolder({bool create = false}) async =>
      (await _budgetRoot(create: create))?.id;

  /// Budget packages (`*.ynab4` folders) in the jolly-budget folder, by name.
  Future<List<DriveItem>> budgets() async {
    final folder = await _budgetRoot(create: true);
    if (folder == null) return [];
    return (await children(folder.id))
        .where(
          (item) => item.folder && item.name.toLowerCase().endsWith('.ynab4'),
        )
        .toList()
      ..sort((a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase()));
  }

  @override
  Future<String> folderId(String folder) async => folder;

  @override
  Future<String> folderPath(String idOrPath) async => idOrPath;

  @override
  Future<List<String>> listFolders(String folder) async => [
    for (final item in await children(folder))
      if (item.folder) item.id,
  ];

  @override
  Future<({bool changed, String cursor})> changedSince(String cursor) async =>
      throw UnsupportedError('Drive imports do not subscribe to changes.');

  Future<Map<String, dynamic>> _json(HttpClientResponse response) async =>
      jsonDecode(
        await utf8.decoder
            .bind(response)
            .join()
            .timeout(const Duration(seconds: 30)),
      ) as Map<String, dynamic>;

  Future<DriveItem?> _child(String parent, String name) async {
    final matches = (await children(parent))
        .where((item) => item.name.toLowerCase() == name.toLowerCase())
        .toList();
    if (matches.length > 1 ||
        (matches.isNotEmpty && matches.single.name != name)) {
      throw const FormatException(
        'Google Drive contains duplicate budget file names.',
      );
    }
    return matches.singleOrNull;
  }

  Future<Map<String, dynamic>> _create(
    String name,
    String parent,
    List<int>? bytes,
  ) async {
    final metadata = jsonEncode({
      'title': name,
      'parents': [
        {'id': parent},
      ],
      'mimeType': bytes == null
          ? 'application/vnd.google-apps.folder'
          : 'application/octet-stream',
    });
    if (bytes == null) {
      return _json(
        await _request(
          Uri.https(_host, '/drive/v2/files'),
          method: 'POST',
          body: utf8.encode(metadata),
          contentType: 'application/json',
        ),
      );
    }
    final boundary = 'jolly-budget-${const Uuid().v4()}';
    return _json(
      await _request(
        Uri.https(_host, '/upload/drive/v2/files', {'uploadType': 'multipart'}),
        method: 'POST',
        body: [
          ...utf8.encode(
            '--$boundary\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n$metadata\r\n'
            '--$boundary\r\nContent-Type: application/octet-stream\r\n\r\n',
          ),
          ...bytes,
          ...utf8.encode('\r\n--$boundary--\r\n'),
        ],
        contentType: 'multipart/related; boundary=$boundary',
      ),
    );
  }

  @override
  Future<String> upload(String path, List<int> bytes, CloudWrite mode) async {
    final parts = path.split('/');
    var parent = parts.first;
    for (final name in parts.skip(1).take(parts.length - 2)) {
      var folder = await _child(parent, name);
      if (folder == null && mode is CreateOnly) {
        await _create(name, parent, null);
        folder = await _child(parent, name);
      }
      if (folder == null || !folder.folder) throw CloudConflict(path);
      parent = folder.id;
    }
    final name = parts.last;
    final existing = await _child(parent, name);
    final checksum = md5.convert(bytes).toString();
    switch (mode) {
      case CreateOnly():
        if (existing != null) {
          if (!existing.folder && existing.checksum == checksum) {
            return existing.revision;
          }
          throw CloudConflict(path);
        }
        final result = await _create(name, parent, bytes);
        // Drive permits duplicate titles. Refuse to proceed if a competing
        // create made this path ambiguous.
        final created = await _child(parent, name);
        if (created == null || created.id != result['id']) {
          throw CloudConflict(path);
        }
        return created.revision;
      case ReplaceRevision(:final rev):
        if (existing == null || existing.folder || rev.isEmpty) {
          throw CloudConflict(path);
        }
        if (existing.checksum == checksum) return existing.revision;
        if (existing.revision != rev) throw CloudConflict(path);
        final response = await _request(
          Uri(
            scheme: 'https',
            host: _host,
            pathSegments: ['upload', 'drive', 'v2', 'files', existing.id],
            queryParameters: {'uploadType': 'media'},
          ),
          method: 'PUT',
          body: bytes,
          contentType: 'application/octet-stream',
          revision: rev,
          conflictPath: path,
        );
        final updated = await _json(response);
        return updated['etag'] as String;
    }
  }
}
