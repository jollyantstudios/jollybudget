import 'dart:convert';
import 'dart:io';

import 'package:geolocator/geolocator.dart';

import 'budget.dart';

List<Json> nearbyPayees(
  Iterable<Json> payees,
  double latitude,
  double longitude,
) {
  final nearby = <({Json payee, double distance})>[];
  for (final payee in payees) {
    if (payee['enabled'] == false || payee['targetAccountId'] != null) continue;
    final locations = payee['locations'];
    if (locations is! List) continue;
    var closest = double.infinity;
    for (final location in locations) {
      if (location is! Json || !live(location)) continue;
      final lat = location['latitude'];
      final lon = location['longitude'];
      if (lat is! num ||
          lon is! num ||
          !lat.isFinite ||
          !lon.isFinite ||
          lat.abs() > 90 ||
          lon.abs() > 180) {
        continue;
      }
      final distance = Geolocator.distanceBetween(
        latitude,
        longitude,
        lat.toDouble(),
        lon.toDouble(),
      );
      if (distance < closest) closest = distance;
    }
    if (closest <= 500) nearby.add((payee: payee, distance: closest));
  }
  nearby.sort((a, b) => a.distance.compareTo(b.distance));
  return nearby.take(5).map((item) => item.payee).toList();
}

Future<Position> findPayeePosition() async {
  if (!await Geolocator.isLocationServiceEnabled()) {
    throw const FormatException(
      'Turn on location services to find nearby payees.',
    );
  }
  var permission = await Geolocator.checkPermission();
  if (permission == LocationPermission.denied) {
    permission = await Geolocator.requestPermission();
  }
  if (permission != LocationPermission.whileInUse &&
      permission != LocationPermission.always) {
    throw const FormatException(
      'Allow location access in your device settings to find nearby payees.',
    );
  }
  return Geolocator.getCurrentPosition(
    locationSettings: const LocationSettings(
      accuracy: LocationAccuracy.high,
      timeLimit: Duration(seconds: 12),
    ),
  );
}

typedef SavedPayeeLocation = ({
  String accountId,
  String name,
  double latitude,
  double longitude,
});

class PayeeLocationStore {
  PayeeLocationStore(this.file);

  final File file;
  bool _writing = false;

  Future<List<SavedPayeeLocation>> load() async {
    if (!await file.exists()) return [];
    return [
      for (final row in rows(jsonDecode(await file.readAsString())))
        (
          accountId: row['accountId'] as String,
          name: row['name'] as String,
          latitude: (row['latitude'] as num).toDouble(),
          longitude: (row['longitude'] as num).toDouble(),
        ),
    ];
  }

  Future<void> remember(SavedPayeeLocation location) => _change(
    (saved) => [
      ...saved.where(
        (row) =>
            row.accountId != location.accountId ||
            _payeeKey(row.name) != _payeeKey(location.name) ||
            Geolocator.distanceBetween(
                  row.latitude,
                  row.longitude,
                  location.latitude,
                  location.longitude,
                ) >
                50,
      ),
      location,
    ],
  );

  Future<void> forget(SavedPayeeLocation location) =>
      _change((saved) => saved.where((row) => row != location).toList());

  Future<void> _change(
    List<SavedPayeeLocation> Function(List<SavedPayeeLocation>) update,
  ) async {
    if (_writing) throw StateError('A location update is already in progress.');
    _writing = true;
    try {
      final next = update(await load());
      final temporary = File('${file.path}.tmp');
      await temporary.writeAsString(
        jsonEncode([
          for (final row in next)
            {
              'accountId': row.accountId,
              'name': row.name,
              'latitude': row.latitude,
              'longitude': row.longitude,
            },
        ]),
        flush: true,
      );
      await temporary.rename(file.path);
    } finally {
      _writing = false;
    }
  }

  Future<List<Json>> payeesFor(Budget budget) async {
    final saved = await load();
    final payees = <String, Json>{};
    final blocked = <String>{};
    for (final row in budget.sourcePayees.values) {
      final key = _payeeKey(row['name'] as String);
      if (row['enabled'] == false || row['targetAccountId'] != null) {
        blocked.add(key);
        continue;
      }
      final locations = row['locations'];
      final previous = payees[key];
      payees[key] = {
        ...?previous,
        ...row,
        'locations': [
          if (previous != null) ...previous['locations'] as List,
          if (locations is List) ...locations,
        ],
      };
    }
    for (final row in saved) {
      final key = _payeeKey(row.name);
      if (!budget.accounts.containsKey(row.accountId) ||
          (blocked.contains(key) && !payees.containsKey(key))) {
        continue;
      }
      final payee = payees.putIfAbsent(
        key,
        () => {'name': row.name, 'locations': []},
      );
      (payee['locations'] as List).add({
        'latitude': row.latitude,
        'longitude': row.longitude,
      });
    }
    return payees.values.toList();
  }
}

String _payeeKey(String name) => name.trim().toLowerCase();
