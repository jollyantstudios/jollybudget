# Plugins for the Android build without Google libraries

`scripts/build-android.sh no-google` uses these in place of two plugins from pub.dev that bring
Google's closed-source libraries into the app. The standard Android build and iOS don't use them.

- `geolocator_android` is a copy of [Baseflow's plugin](https://github.com/Baseflow/flutter-geolocator)
  5.3.1 (MIT, see its `LICENSE`) without Google Play services. `FusedLocationClient.java`, its use in
  `GeolocationManager.java` and the Gradle dependency are removed, so it always uses Android's own
  `LocationManager`, as the original does on phones without Play services. The tests are left out.
  When `geolocator` is upgraded, check that `pubspec.lock` still names 5.3.1 for
  `geolocator_android`; if not, copy the new version and remove the same parts.
- `mobile_scanner` is our own package with the few parts of
  [mobile_scanner](https://pub.dev/packages/mobile_scanner) that the app uses. It reads QR codes with
  [ZXing](https://github.com/journeyapps/zxing-android-embedded) (Apache 2.0) instead of ML Kit.
