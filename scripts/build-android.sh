#!/usr/bin/env bash
# Builds the signed Android downloads. The release workflow and scripts/build-local.sh both use it.
#
#   scripts/build-android.sh google|no-google <output folder> <label>
#
#   google     the standard app: three APKs and the .aab for Google Play
#   no-google  three APKs without Google Drive or any Google library, for F-Droid, Huawei
#              AppGallery and phones without Google. Location comes from Android itself and QR
#              codes are read with ZXing (packages/no-google). Also one universal APK with both
#              phone ABIs, which is what AppGallery gets.
#
# Generate the offline help first (scripts/build-documentation.py --mobile-asset).
set -euo pipefail

variant=${1:-}
[[ $# == 3 && ( $variant == google || $variant == no-google ) ]] || {
  sed -n '2,12p' "$0" >&2
  exit 2
}
mkdir -p "$2"
out=$(cd "$2" && pwd)
label=$3
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root/mobile"

defines=(--dart-define=GOOGLE=true)
name="Jolly-Budget-$label-android"
if [[ $variant == no-google ]]; then
  defines=(--dart-define=GOOGLE=false)
  name="$name-no-google"
  [[ ! -e pubspec_overrides.yaml ]] || {
    echo "mobile/pubspec_overrides.yaml already exists. Remove it, then try again." >&2
    exit 1
  }
  # The replacement plugins are only for this build: put the project back however it ends.
  lock=$(mktemp)
  cp pubspec.lock "$lock"
  restore() {
    rm -f pubspec_overrides.yaml
    cp "$lock" pubspec.lock
    rm -f "$lock"
    flutter pub get >/dev/null || true
  }
  trap restore EXIT
  cp ../packages/no-google/pubspec_overrides.yaml pubspec_overrides.yaml
fi

flutter pub get
flutter build apk --release --split-per-abi "${defines[@]}"
if [[ $variant == google ]]; then flutter build appbundle --release "${defines[@]}"; fi

python3 - "$variant" <<'PYTEST'
import sys
from pathlib import Path
from zipfile import ZipFile

variant = sys.argv[1]
out = Path("build/app/outputs")
expected = Path("assets/help.json").read_bytes()
for abi in ("arm64-v8a", "armeabi-v7a", "x86_64"):
    with ZipFile(out / f"flutter-apk/app-{abi}-release.apk") as package:
        assert package.read("assets/flutter_assets/assets/help.json") == expected, abi
        # ML Kit's barcode reader: in the standard app, and never in the other one.
        mlkit = any("libbarhopper" in name for name in package.namelist())
        assert mlkit == (variant == "google"), f"{abi}: ML Kit included: {mlkit}"
if variant == "google":
    with ZipFile(out / "bundle/release/app-release.aab") as package:
        assert package.read("base/assets/flutter_assets/assets/help.json") == expected, "aab"
print("Checked the offline help and Google libraries in every Android package.")
PYTEST

for abi in arm64-v8a armeabi-v7a x86_64; do
  cp "build/app/outputs/flutter-apk/app-$abi-release.apk" "$out/$name-$abi.apk"
done
if [[ $variant == google ]]; then
  cp build/app/outputs/bundle/release/app-release.aab "$out/$name.aab"
else
  # The APKs above add 1000 to 4000 to the build number, one for each ABI. This adds 5000, so
  # AppGallery can update a copy that was installed from any of them.
  build=$(awk -F '+' '/^version:/ { print $2; exit }' pubspec.yaml)
  flutter build apk --release --target-platform android-arm,android-arm64 \
    --build-number "$((build + 5000))" "${defines[@]}"
  python3 - <<'PYTEST'
from zipfile import ZipFile

with ZipFile("build/app/outputs/flutter-apk/app-release.apk") as package:
    names = package.namelist()
abis = {name.split("/")[1] for name in names if name.startswith("lib/") and name.endswith("/libapp.so")}
assert abis == {"arm64-v8a", "armeabi-v7a"}, abis
assert not any("libbarhopper" in name for name in names), "ML Kit is included"
print("Checked the universal APK.")
PYTEST
  cp build/app/outputs/flutter-apk/app-release.apk "$out/$name-universal.apk"
fi
