import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'budget.dart';

const legacyPort = 5250;
const maxSnapshotBytes = 64 * 1024 * 1024;

class WifiPairingCode {
  const WifiPairingCode(this.ip, this.port, this.password);

  final String ip;
  final int port;
  final String password;

  static WifiPairingCode? parse(String text) {
    final uri = Uri.tryParse(text);
    if (uri == null ||
        uri.scheme != 'openbudget' ||
        uri.host != 'wifi' ||
        uri.hasPort ||
        uri.userInfo.isNotEmpty ||
        uri.path.isNotEmpty ||
        uri.hasFragment ||
        uri.queryParametersAll.length != 3 ||
        uri.queryParametersAll.values.any((values) => values.length != 1)) {
      return null;
    }
    final ip = uri.queryParameters['ip'];
    final port = int.tryParse(uri.queryParameters['port'] ?? '');
    final password = uri.queryParameters['password'];
    final address = ip == null ? null : InternetAddress.tryParse(ip);
    if (address == null ||
        address.type != InternetAddressType.IPv4 ||
        port == null ||
        port < 1 ||
        port > 65535 ||
        password == null ||
        !RegExp(r'^[0-9a-f]{32}$').hasMatch(password)) {
      return null;
    }
    final a = address.rawAddress[0];
    final b = address.rawAddress[1];
    if (!(a == 10 ||
        (a == 172 && b >= 16 && b <= 31) ||
        (a == 192 && b == 168) ||
        (a == 169 && b == 254))) {
      return null;
    }
    return WifiPairingCode(address.address, port, password);
  }

  Future<Budget> exchange(BudgetStore store) async {
    final entries = store.unsent;
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 10)
      ..findProxy = (_) => 'DIRECT';
    try {
      final request = await client
          .postUrl(Uri(scheme: 'http', host: ip, port: port, path: '/pair'))
          .timeout(const Duration(seconds: 12));
      request.followRedirects = false;
      request.headers.set(HttpHeaders.authorizationHeader, 'Bearer $password');
      request.headers.contentType = ContentType.json;
      final payload = utf8.encode(
        jsonEncode({
          'version': 1,
          'accounts': store.budget?.accounts.keys.toList() ?? [],
          'entries': entries.map((entry) => entry.toJson()).toList(),
        }),
      );
      if (payload.length > 4 * 1024 * 1024) {
        throw const FormatException(
          'The Wi-Fi transaction queue is too large.',
        );
      }
      request.contentLength = payload.length;
      request.add(payload);
      final response = await request.close().timeout(
        const Duration(seconds: 30),
      );
      if (response.statusCode != HttpStatus.ok) {
        throw const FormatException(
          'Desktop declined Wi-Fi sync. Check that the same budget is open and scan a new code.',
        );
      }
      final bytes = BytesBuilder(copy: false);
      await for (final chunk in response.timeout(const Duration(seconds: 20))) {
        if (bytes.length + chunk.length > maxSnapshotBytes) {
          throw const FormatException('The desktop snapshot exceeds 64 MB.');
        }
        bytes.add(chunk);
      }
      final body = jsonDecode(utf8.decode(bytes.takeBytes())) as Json;
      return await _installPeerSnapshot(
        store,
        body,
        entries.map((entry) => entry.id).toSet(),
      );
    } finally {
      client.close(force: true);
    }
  }
}

Future<Budget> _installPeerSnapshot(
  BudgetStore store,
  Json body,
  Set<String> offered,
) async {
  final accepted = (body['accepted'] as List).cast<String>().toSet();
  if (body['version'] != 1 ||
      accepted.length != offered.length ||
      !accepted.containsAll(offered)) {
    throw const FormatException(
      'Desktop did not confirm the transaction queue.',
    );
  }
  final snapshot = Budget.decode(jsonEncode(body['budget']));
  await store.install(snapshot, wifiAccepted: accepted);
  return snapshot;
}

Future<String> _boundedSnapshotBody(HttpRequest request) async {
  if (request.contentLength > maxSnapshotBytes) {
    throw const FormatException('The desktop snapshot exceeds 64 MB.');
  }
  final bytes = BytesBuilder(copy: false);
  await for (final chunk in request.timeout(const Duration(seconds: 30))) {
    if (bytes.length + chunk.length > maxSnapshotBytes) {
      throw const FormatException('The desktop snapshot exceeds 64 MB.');
    }
    bytes.add(chunk);
  }
  return utf8.decode(bytes.takeBytes());
}

String transactionExport(Budget? budget, List<PendingEntry> entries) {
  final xml = StringBuffer(
    '<?xml version="1.0" encoding="UTF-8"?>\n'
    '<transactionExport><version>1.2</version><transactions>\n',
  );
  void field(String name, String value) {
    if (value.isNotEmpty) {
      xml.writeln('<$name>${const HtmlEscape().convert(value)}</$name>');
    }
  }

  void amount(int value) =>
      field(value < 0 ? 'outflow' : 'inflow', money(value.abs()));

  String categoryName(String? id) => switch (id) {
    'Category/__ImmediateIncome__' => '__SupplementalIncome__',
    'Category/__DeferredIncome__' => '__PrimaryIncome__',
    splitCategory => '__Split__',
    _ => budget?.categories[id] ?? '',
  };

  String name(String id) =>
      budget?.accounts[id]?['accountName'] as String? ??
      (throw StateError('A queued transaction has no matching account.'));

  void transaction(
    PendingEntry entry, {
    required String account,
    required int value,
    required String? category,
    String? target,
    String? transferKey,
    bool reverse = false,
  }) {
    xml.writeln('<transaction>');
    amount(value);
    field('date', entry.date);
    field('memo', entry.memo);
    if (!reverse) field('checkNumber', entry.checkNumber);
    field('cleared', !reverse && entry.cleared ? 'Cleared' : 'Uncleared');
    field('flag', reverse ? '' : entry.flag ?? '');
    field('account', name(account));
    field('payee', target == null ? entry.payee : 'Transfer : ${name(target)}');
    field('category', categoryName(category));
    if (target != null) {
      field('targetAccount', name(target));
      field('transferKey', transferKey!);
    }
    if (entry.splits.isNotEmpty) {
      xml.writeln('<subTransactions>');
      for (final split in entry.splits) {
        xml.writeln('<subTransaction>');
        amount(split.amount);
        field('memo', split.memo);
        field('category', categoryName(split.category));
        xml.writeln('</subTransaction>');
      }
      xml.writeln('</subTransactions>');
    }
    xml.writeln('</transaction>');
  }

  for (final (index, entry) in entries.indexed) {
    final target = entry.targetAccount;
    final sourceOnBudget = budget?.accounts[entry.account]?['onBudget'] == true;
    transaction(
      entry,
      account: entry.account,
      value: entry.amount,
      category: entry.splits.isNotEmpty
          ? splitCategory
          : target == null || sourceOnBudget
          ? entry.category
          : null,
      target: target,
      transferKey: '${index + 1}',
    );
    if (target != null) {
      transaction(
        entry,
        account: target,
        value: -entry.amount,
        category: sourceOnBudget ? null : entry.category,
        target: entry.account,
        transferKey: '${index + 1}',
        reverse: true,
      );
    }
  }
  return (xml..write('</transactions></transactionExport>')).toString();
}

/// Hosts a passcode-protected Wi-Fi pairing session on the selected address.
///
/// Legacy clients exchange transaction XML and a budget snapshot. A Jolly
/// Budget peer can also use the optional store for its queue-aware exchange.
class LegacySyncServer {
  LegacySyncServer._(this.server, this.passcode, this._peerStore);
  final BudgetStore? _peerStore;
  Set<String>? _offered;
  bool _peerComplete = false;
  final HttpServer server;
  final String passcode;

  static Future<LegacySyncServer> start({
    required InternetAddress address,
    required Future<String> Function() export,
    required Future<void> Function(Budget) import,
    required void Function(String) onStatus,
    int port = legacyPort,
    BudgetStore? peerStore,
  }) async {
    final random = Random.secure();
    const alphabet =
        'abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789';
    final passcode = List.generate(
      8,
      (_) => alphabet[random.nextInt(alphabet.length)],
    ).join();
    final server = await HttpServer.bind(address, port);
    server.idleTimeout = const Duration(seconds: 20);
    final session = LegacySyncServer._(server, passcode, peerStore);
    server.listen(
      (request) => session._handle(request, export, import, onStatus),
      onError: (Object _) => onStatus('Wi-Fi connection interrupted.'),
    );
    return session;
  }

  Future<void> close() async => server.close(force: true);
  bool _busy = false;

  Future<void> _handle(
    HttpRequest request,
    Future<String> Function() export,
    Future<void> Function(Budget) import,
    void Function(String) onStatus,
  ) async {
    final response = request.response..persistentConnection = false;
    final authorization = request.headers.value(
      HttpHeaders.authorizationHeader,
    );
    final peerQueue =
        request.method == 'GET' && request.uri.path == '/open-budget/queue';
    final peerSnapshot =
        request.method == 'POST' && request.uri.path == '/open-budget/snapshot';
    final peer = peerQueue || peerSnapshot;
    if (authorization !=
        (peer
            ? 'Bearer $passcode'
            : 'Basic ${base64Encode(utf8.encode('mYnab:$passcode'))}')) {
      response.statusCode = HttpStatus.unauthorized;
      response.headers.set(
        HttpHeaders.wwwAuthenticateHeader,
        'Basic realm="Jolly Budget Mobile"',
      );
      await response.close();
      return;
    }
    final isExport =
        request.method == 'GET' && request.uri.path == '/export.xml';
    final isUpload = request.method == 'POST' && request.uri.path == '/';
    if ((!isExport && !isUpload && !peer) ||
        (peer && (_peerStore == null || _peerComplete))) {
      response.statusCode = HttpStatus.notFound;
      await response.close();
      return;
    }
    if (_busy) {
      response.statusCode = HttpStatus.serviceUnavailable;
      await response.close();
      return;
    }
    _busy = true;
    try {
      if (peerQueue) {
        final store = _peerStore!;
        if (store.sent.isNotEmpty) {
          throw const FormatException(
            'Review sent transactions before starting another Wi-Fi sync.',
          );
        }
        final entries = store.unsent;
        final payload = utf8.encode(
          jsonEncode({
            'version': 1,
            'accounts': store.budget?.accounts.keys.toList() ?? [],
            'entries': entries.map((entry) => entry.toJson()).toList(),
          }),
        );
        if (payload.length > 4 * 1024 * 1024) {
          throw const FormatException(
            'The Wi-Fi transaction queue is too large.',
          );
        }
        _offered = entries.map((entry) => entry.id).toSet();
        response.headers.contentType = ContentType.json;
        response.add(payload);
      } else if (peerSnapshot) {
        final offered = _offered;
        if (offered == null || _peerStore!.sent.isNotEmpty) {
          throw const FormatException(
            'Desktop did not request the transaction queue.',
          );
        }
        final body = jsonDecode(await _boundedSnapshotBody(request)) as Json;
        await _installPeerSnapshot(_peerStore, body, offered);
        _peerComplete = true;
        onStatus('Desktop budget received.');
      } else if (isExport) {
        final xml = await export();
        response.headers.contentType = ContentType(
          'text',
          'xml',
          charset: 'utf-8',
        );
        response.write(xml);
        onStatus('Transaction export requested by desktop.');
      } else {
        onStatus('Receiving desktop budget…');
        final snapshot = Budget.decode(await _snapshotPayload(request));
        await import(snapshot);
        response.headers.contentType = ContentType.html;
        response.write('<html><body>Budget received</body></html>');
        onStatus('Desktop budget received.');
      }
    } on FormatException catch (error) {
      response.statusCode = HttpStatus.badRequest;
      onStatus(error.message);
    } on TimeoutException {
      response.statusCode = HttpStatus.requestTimeout;
      onStatus('Desktop upload timed out.');
    } catch (_) {
      response.statusCode = HttpStatus.internalServerError;
      onStatus('Sync failed. Your last saved budget is still available.');
    } finally {
      try {
        await response.close();
      } on IOException {
        onStatus('Desktop disconnected before receiving the response.');
      } finally {
        _busy = false;
      }
    }
  }
}

Future<String> _snapshotPayload(HttpRequest request) async {
  final type = request.headers.contentType;
  final boundary = type?.parameters['boundary'];
  if (type?.mimeType != 'multipart/form-data' ||
      boundary == null ||
      boundary.isEmpty ||
      boundary.length > 70) {
    throw const FormatException('Expected a multipart YNAB 4 upload.');
  }
  if (request.contentLength > maxSnapshotBytes) {
    throw const FormatException('The desktop snapshot exceeds 64 MB.');
  }

  // The desktop sends one multipart file. Decode the entire bounded body as
  // UTF-8 so accented payees and categories survive the exchange.
  final bytes = BytesBuilder(copy: false);
  await for (final chunk in request.timeout(const Duration(seconds: 30))) {
    if (bytes.length + chunk.length > maxSnapshotBytes) {
      throw const FormatException('The desktop snapshot exceeds 64 MB.');
    }
    bytes.add(chunk);
  }
  final body = utf8.decode(bytes.takeBytes());
  // YNAB 4's desktop uploader writes the advertised boundary verbatim.
  // Standard multipart adds two hyphens before that same boundary value.
  final delimiter = body.startsWith('$boundary\r\n') ? boundary : '--$boundary';
  final opening = '$delimiter\r\n';
  if (!body.startsWith(opening)) {
    throw const FormatException('The desktop upload has an invalid boundary.');
  }
  final parts = body.substring(opening.length).split('\r\n$delimiter');
  if (parts.length < 2 || (parts.last != '--\r\n' && parts.last != '--')) {
    throw const FormatException('The desktop upload was incomplete.');
  }
  for (var part in parts.take(parts.length - 1)) {
    if (part.startsWith('\r\n')) part = part.substring(2);
    final separator = part.indexOf('\r\n\r\n');
    if (separator < 0) continue;
    final headers = part.substring(0, separator);
    if (RegExp(
      r'^content-disposition:.*filename="?syncFile\.ynab4"?(?:[;\r]|$)',
      caseSensitive: false,
      multiLine: true,
    ).hasMatch(headers)) {
      return part.substring(separator + 4);
    }
  }
  throw const FormatException('The upload did not contain syncFile.ynab4.');
}
