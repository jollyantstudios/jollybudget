import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/wifi_sync.dart';

Json snapshot({bool imported = false}) => {
  'accounts': [
    {'entityId': 'A', 'accountName': 'Checking & savings', 'onBudget': true},
  ],
  'masterCategories': [
    {
      'name': 'Everyday',
      'subCategories': [
        {'entityId': 'C', 'name': 'Épicerie'},
      ],
    },
  ],
  'monthlyBudgets': [
    {
      'month': '2026-11-01',
      'monthlySubCategoryBudgets': [
        {'categoryId': 'C', 'budgeted': 20},
      ],
    },
  ],
  'payees': [
    {'entityId': 'P', 'name': 'Shop & café'},
  ],
  'transactions': [
    if (imported)
      {
        'entityId': 'T',
        'accountId': 'A',
        'date': '2026-11-27',
        'categoryId': 'C',
        'payeeId': 'P',
        'amount': -12.345,
        'memo': '<food>',
      },
  ],
};

const entry = PendingEntry(
  id: '1',
  account: 'A',
  category: 'C',
  date: '2026-11-27',
  amount: -12345,
  payee: 'Shop & café',
  memo: '<food>',
  checkNumber: '0042',
  cleared: false,
);

void main() {
  test('phone-hosted manual pairing validates acknowledgement before clearing queue', () async {
    final folder = await Directory.systemTemp.createTemp('wifi-manual-');
    addTearDown(() => folder.delete(recursive: true));
    final store = BudgetStore(File('${folder.path}/budget.json'));
    await store.commit(Budget(snapshot()), [entry], {});
    String? lastStatus;
    final legacy = await LegacySyncServer.start(
      address: InternetAddress.loopbackIPv4,
      port: 0,
      peerStore: store,
      export: () async => fail('unexpected legacy export'),
      import: (_) async => fail('unexpected legacy import'),
      onStatus: (value) => lastStatus = value,
    );
    addTearDown(legacy.close);
    final client = HttpClient();
    addTearDown(() => client.close(force: true));
    Future<(int, String)> send(
      String method,
      String endpoint, [
      Json? body,
    ]) async {
      final request = await client.openUrl(
        method,
        Uri.http('127.0.0.1:${legacy.server.port}', '/open-budget/$endpoint'),
      );
      request.headers.set(
        HttpHeaders.authorizationHeader,
        'Bearer ${legacy.passcode}',
      );
      if (body != null) {
        final bytes = utf8.encode(jsonEncode(body));
        request.contentLength = bytes.length;
        request.add(bytes);
      }
      final response = await request.close();
      return (response.statusCode, await utf8.decoder.bind(response).join());
    }

    final (status, queue) = await send('GET', 'queue');
    expect(status, HttpStatus.ok);
    expect(jsonDecode(queue)['entries'], [entry.toJson()]);
    final response = {
      'version': 1,
      'budget': snapshot(imported: true),
      'accepted': <String>[],
    };
    expect(
      (await send('POST', 'snapshot', response)).$1,
      HttpStatus.badRequest,
    );
    expect(store.unsent.single.id, entry.id);
    response['accepted'] = [entry.id];
    expect(
      (await send('POST', 'snapshot', response)).$1,
      HttpStatus.ok,
      reason: lastStatus,
    );
    expect(store.pending, isEmpty);
    expect((await send('GET', 'queue')).$1, HttpStatus.notFound);
  });

  test('QR pairing only accepts a local IPv4 address and a valid passcode', () {
    const password = '0123456789abcdef0123456789abcdef';
    WifiPairingCode? parse(
      String ip, {
      String port = '5250',
      String suffix = '',
    }) => WifiPairingCode.parse(
      'openbudget://wifi?ip=$ip&port=$port&password=$password$suffix',
    );
    final code = parse('192.168.1.8')!;
    expect(
      (code.ip, code.port, code.password),
      ('192.168.1.8', 5250, password),
    );
    expect(parse('172.31.0.5'), isNotNull);
    expect(parse('8.8.8.8'), isNull);
    expect(parse('127.0.0.1'), isNull);
    expect(parse('localhost'), isNull);
    expect(parse('10.0.0.1', port: '0'), isNull);
    expect(parse('10.0.0.1', suffix: '&ip=192.168.1.9'), isNull);
  });

  test(
    'QR sync retains queued transactions until desktop acknowledges them',
    () async {
      final folder = await Directory.systemTemp.createTemp('wifi-qr-');
      addTearDown(() => folder.delete(recursive: true));
      final store = BudgetStore(File('${folder.path}/budget.json'));
      await store.commit(Budget(snapshot()), [entry], {});
      final desktop = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      addTearDown(() => desktop.close(force: true));
      const password = '0123456789abcdef0123456789abcdef';
      var acknowledge = false;
      desktop.listen((request) async {
        final payload =
            jsonDecode(await utf8.decoder.bind(request).join()) as Json;
        expect(
          request.headers.value(HttpHeaders.authorizationHeader),
          'Bearer $password',
        );
        expect(request.uri.path, '/pair');
        expect(payload['accounts'], ['A']);
        expect(payload['entries'], [entry.toJson()]);
        request.response.write(
          jsonEncode({
            'version': 1,
            'budget': snapshot(imported: true),
            'accepted': [if (acknowledge) entry.id],
          }),
        );
        await request.response.close();
      });
      final code = WifiPairingCode(
        desktop.address.address,
        desktop.port,
        password,
      );
      await expectLater(code.exchange(store), throwsFormatException);
      expect(store.unsent.single.id, entry.id);
      acknowledge = true;
      await code.exchange(store);
      expect(store.unsent, isEmpty);
      expect(store.budget!.transactions.single['memo'], '<food>');
    },
  );

  test(
    'rolls deferred income and unconfined overspending into the next month',
    () {
      final data = snapshot();
      data['transactions'] = [
        {
          'accountId': 'A',
          'date': '2026-11-01',
          'amount': 100,
          'cleared': 'Reconciled',
          'categoryId': 'Category/__DeferredIncome__',
        },
        {
          'accountId': 'A',
          'date': '2026-11-02',
          'amount': -30,
          'categoryId': 'C',
        },
      ];
      final budget = Budget(data);
      expect(budget.monthSummary('2026-11', []).available, -20000);
      final december = budget.monthSummary('2026-12', []);
      expect(december.available, 70000);
      expect(december.categories.single.balance, 0);
      expect(budget.accountTotals('A', []), (
        cleared: 100000,
        uncleared: -30000,
      ));

      final month = (data['monthlyBudgets'] as List).single as Json;
      final allocation =
          (month['monthlySubCategoryBudgets'] as List).single as Json;
      allocation['overspendingHandling'] = 'Confined';
      final carried = Budget(data).monthSummary('2026-12', []);
      expect(carried.available, 80000);
      expect(carried.categories.single.balance, -10000);
      expect(carried.categories.single.carriesOverspending, isTrue);
    },
  );

  test('keeps exact milliunits and writes escaped legacy XML fields', () {
    expect(parseAmount('12,345'), 12345);
    expect(parseAmount('12.3456'), isNull);
    final budget = Budget(snapshot());
    expect(budget.categoryBalances('2026-11', [entry]).single.balance, 7655);
    final xml = transactionExport(budget, [entry]);
    expect(xml, contains('<version>1.2</version>'));
    expect(xml, contains('<outflow>12.345</outflow>'));
    expect(xml, contains('<account>Checking &amp; savings</account>'));
    expect(xml, contains('<payee>Shop &amp; café</payee>'));
    expect(xml, contains('<memo>&lt;food&gt;</memo>'));
    expect(xml, contains('<checkNumber>0042</checkNumber>'));
    expect(PendingEntry.fromJson(entry.toJson()).checkNumber, '0042');
    expect(xml, contains('<category>Everyday:Épicerie</category>'));
  });

  test(
    'retains a sent entry until a new desktop transaction confirms it',
    () async {
      final directory = await Directory.systemTemp.createTemp(
        'jolly-budget-test-',
      );
      addTearDown(() => directory.delete(recursive: true));
      final store = BudgetStore(File('${directory.path}/state.json'));
      await store.commit(Budget(snapshot()), [entry], {'1'});
      await store.install(Budget(snapshot()));
      final reopened = BudgetStore(store.file);
      await reopened.load();
      expect(reopened.pending.single.id, '1');
      expect(reopened.unsent, isEmpty);
      await reopened.install(Budget(snapshot(imported: true)));
      expect(reopened.pending, isEmpty);
      expect(reopened.budget!.accountBalance('A', []), -12345);
    },
  );

  test('exports split lines, flags and linked transfer halves and confirms the returned snapshot', () async {
    final directory = await Directory.systemTemp.createTemp(
      'jolly-budget-roundtrip-',
    );
    addTearDown(() => directory.delete(recursive: true));
    const split = PendingEntry(
      id: 'split',
      account: 'A',
      date: '2026-11-27',
      amount: -10000,
      payee: 'Shop & café',
      memo: '',
      cleared: false,
      flag: 'Red',
      splits: [PendingSplit(-6000, 'C', 'food'), PendingSplit(-4000, null, '')],
    );
    const transfer = PendingEntry(
      id: 'transfer',
      account: 'A',
      targetAccount: 'B',
      date: '2026-11-27',
      amount: -5000,
      payee: '',
      memo: '',
      cleared: false,
      category: 'C',
    );
    final source = snapshot();
    (source['accounts'] as List).add({
      'entityId': 'B',
      'accountName': 'Savings',
      'onBudget': false,
    });
    final budget = Budget(source);
    final store = BudgetStore(File('${directory.path}/state.json'));
    await store.commit(budget, [split, transfer], {'split', 'transfer'});
    expect(budget.accountBalance('A', store.pending), -15000);
    expect(budget.accountBalance('B', store.pending), 5000);
    expect(
      budget.categoryBalances('2026-11', store.pending).single.balance,
      9000,
    );
    final xml = transactionExport(budget, store.pending);
    expect(xml, contains('<category>__Split__</category>'));
    expect(xml, contains('<flag>Red</flag>'));
    expect(xml, contains('<subTransactions>'));
    expect(xml, contains('<targetAccount>Savings</targetAccount>'));
    expect(xml, contains('<payee>Transfer : Savings</payee>'));
    expect(
      RegExp('<transferKey>2</transferKey>').allMatches(xml),
      hasLength(2),
    );

    final desktopRows = [
      {
        'entityId': 'T1',
        'accountId': 'A',
        'amount': -10,
        'date': split.date,
        'payeeId': 'P',
        'categoryId': splitCategory,
        'subTransactions': [
          {'amount': -4},
          {'amount': -6, 'categoryId': 'C', 'memo': 'food'},
        ],
      },
      {
        'entityId': 'T2',
        'accountId': 'A',
        'targetAccountId': 'B',
        'amount': -5,
        'date': transfer.date,
        'categoryId': 'C',
      },
      {
        'entityId': 'T3',
        'accountId': 'B',
        'targetAccountId': 'A',
        'amount': 5,
        'date': transfer.date,
      },
    ];
    final returned = Budget({...source, 'transactions': desktopRows});
    await store.install(returned);
    expect(store.pending, isEmpty);
    expect(store.sent, isEmpty);
    expect(store.budget!.accountBalance('B', store.pending), 5000);
  });

  test('challenges an unauthenticated GET and exchanges a multipart snapshot', () async {
    final directory = await Directory.systemTemp.createTemp(
      'jolly-budget-wire-',
    );
    addTearDown(() => directory.delete(recursive: true));
    final store = BudgetStore(File('${directory.path}/state.json'));
    await store.commit(Budget(snapshot()), [entry], {});
    final server = await LegacySyncServer.start(
      address: InternetAddress.loopbackIPv4,
      port: 0,
      export: () async {
        final offered = store.unsent;
        final xml = transactionExport(store.budget, offered);
        await store.commit(store.budget, store.pending, {
          ...store.sent,
          ...offered.map((row) => row.id),
        });
        return xml;
      },
      import: store.install,
      onStatus: (_) {},
    );
    addTearDown(server.close);
    final client = HttpClient();
    addTearDown(() => client.close(force: true));
    final uri = Uri.parse(
      'http://127.0.0.1:${server.server.port}/export.xml?YNABVersion=4.3.855&ExpectedXMLVersion=1.2',
    );
    final unauthorized = await (await client.getUrl(uri)).close();
    expect(unauthorized.statusCode, 401);
    await unauthorized.drain<void>();
    final credentials = base64Encode(utf8.encode('mYnab:${server.passcode}'));
    final get = await client.getUrl(uri);
    get.headers.set('authorization', 'Basic $credentials');
    final export = await get.close();
    expect(export.statusCode, 200);
    expect(await utf8.decoder.bind(export).join(), contains('Shop &amp; café'));
    expect(store.sent, {entry.id});

    final fallback = await client.getUrl(uri.replace(path: '/export.csv'));
    fallback.headers.set('authorization', 'Basic $credentials');
    final missing = await fallback.close();
    expect(missing.statusCode, 404);
    await missing.drain<void>();

    // YNAB 4.3.855 writes the advertised boundary directly in the body.
    const boundary =
        '-----------------------------012345678012345678012345678012';
    for (final delimiter in [boundary, '--$boundary']) {
      final post = await client.postUrl(uri.replace(path: '/'));
      post.headers.set('authorization', 'Basic $credentials');
      post.headers.set(
        'content-type',
        'multipart/form-data; boundary=$boundary',
      );
      final body = utf8.encode(
        '$delimiter\r\nContent-Disposition: form-data; '
        'name="file"; filename="syncFile.ynab4"\r\n'
        'Content-Type: application/octet-stream\r\n\r\n'
        '${jsonEncode(snapshot(imported: true))}\r\n'
        '$delimiter\r\nContent-Disposition: form-data; '
        'name="button"\r\n\r\nSubmit\r\n$delimiter--\r\n',
      );
      post.contentLength = body.length;
      post.add(body);
      final upload = await post.close();
      expect(upload.statusCode, 200, reason: 'multipart delimiter $delimiter');
      await upload.drain<void>();
      expect(store.budget?.categoryNames['C'], 'Épicerie');
      expect(store.pending, isEmpty);
      expect(store.sent, isEmpty);
    }
  });
}
