import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jolly_budget_mobile/budget.dart';
import 'package:jolly_budget_mobile/nearby_payees.dart';

void main() {
  test(
    'persists, merges, scopes and forgets locally saved locations',
    () async {
      final directory = await Directory.systemTemp.createTemp(
        'payee-locations-',
      );
      addTearDown(() => directory.delete(recursive: true));
      final file = File('${directory.path}/locations.json');
      final store = PayeeLocationStore(file);
      const location = (
        accountId: 'Account/1',
        name: 'Coffee',
        latitude: 19.0,
        longitude: -99.0,
      );
      await store.remember(location);
      await store.remember((
        accountId: 'Account/1',
        name: 'coffee',
        latitude: 19.0001,
        longitude: -99.0,
      ));
      await store.remember((
        accountId: 'Account/2',
        name: 'Other budget',
        latitude: 19.0,
        longitude: -99.0,
      ));

      final reopened = PayeeLocationStore(file);
      final saved = await reopened.load();
      expect(saved, hasLength(2));

      final budget = Budget({
        'accounts': [
          {'entityId': 'Account/1', 'accountName': 'Checking'},
        ],
        'payees': [
          {
            'entityId': 'Payee/1',
            'name': 'Coffee',
            'autoFillCategoryId': 'Category/1',
          },
        ],
      });
      final candidates = await reopened.payeesFor(budget);
      final match = nearbyPayees(candidates, 19, -99).single;
      expect(match['name'], 'Coffee');
      expect(match['autoFillCategoryId'], 'Category/1');
      expect(budget.sourcePayees['Payee/1']!['locations'], isNull);

      await reopened.forget(saved.first);
      expect(nearbyPayees(await reopened.payeesFor(budget), 19, -99), isEmpty);
      expect(await reopened.load(), hasLength(1));
    },
  );

  test(
    'ranks nearest live locations and excludes disabled and transfer payees',
    () {
      final fixtures = <Json>[
        {
          'name': 'Second',
          'locations': [
            {'latitude': 19.002, 'longitude': -99},
          ],
        },
        {
          'name': 'Disabled',
          'enabled': false,
          'locations': [
            {'latitude': 19, 'longitude': -99},
          ],
        },
        {
          'name': 'Transfer',
          'targetAccountId': 'Account/1',
          'locations': [
            {'latitude': 19, 'longitude': -99},
          ],
        },
        {
          'name': 'Far',
          'locations': [
            {'latitude': 19.01, 'longitude': -99},
          ],
        },
        {
          'name': 'First',
          'locations': [
            {'latitude': 19.1, 'longitude': -99},
            {'latitude': 19.001, 'longitude': -99},
          ],
        },
        {
          'name': 'Removed',
          'locations': [
            {'latitude': 19, 'longitude': -99, 'isTombstone': true},
            {'latitude': 19, 'longitude': 300},
          ],
        },
      ];
      expect(nearbyPayees(fixtures, 19, -99).map((row) => row['name']), [
        'First',
        'Second',
      ]);
    },
  );
}
