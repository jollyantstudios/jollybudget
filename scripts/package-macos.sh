#!/usr/bin/env bash
# Builds "Jolly Budget.app" as one universal binary (Apple Silicon and Intel) and wraps it in a
# disk image, target/dist/Jolly-Budget-<version>-macos-universal.dmg.
#
#   scripts/package-macos.sh [output-directory]
#
# Generate target/jolly-budget-help.zip before packaging (see documentation/README.md).
#
# Signing is optional:
#   - With nothing set, the app is ad-hoc signed. It runs, but a downloaded copy is blocked the
#     first time it opens; people allow it once (see the README's "Installing on a Mac").
#   - MACOS_SIGNING_IDENTITY="Developer ID Application: Name (TEAMID)" signs the app and the disk
#     image with that certificate and the hardened runtime. Needs the Apple Developer Program.
#   - APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD (an app-specific password) as well also
#     notarise the disk image and staple the ticket, so it opens without a warning.
#
# SKIP_BUILD=1 packages the binaries already in target/{aarch64,x86_64}-apple-darwin/release.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
destination=${1:-"$root/target/dist"}
version=$(awk -F '"' '/^version = "/ { print $2; exit }' "$root/Cargo.toml")
build_label=${BUILD_LABEL:-$version}
name="Jolly Budget"
targets=(aarch64-apple-darwin x86_64-apple-darwin)
identity=${MACOS_SIGNING_IDENTITY:-}
help_archive="$root/target/jolly-budget-help.zip"
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-11.0}

if [[ ! -s "$help_archive" ]]; then
  printf 'Help archive missing or empty at %s. See documentation/README.md.\n' "$help_archive" >&2
  exit 1
fi

if [[ -z ${SKIP_BUILD:-} ]]; then
  for target in "${targets[@]}"; do
    cargo build --locked --release -p ob-desktop -p ob-cli --target "$target"
  done
fi
binaries=()
cli_binaries=()
for target in "${targets[@]}"; do
  binary="$root/target/$target/release/jolly-budget-desktop"
  if [[ ! -x "$binary" ]]; then
    printf 'Desktop executable not found at %s\n' "$binary" >&2
    exit 1
  fi
  binaries+=("$binary")
  cli="$root/target/$target/release/jb-cli"
  if [[ ! -x "$cli" ]]; then
    printf 'CLI executable not found at %s\n' "$cli" >&2
    exit 1
  fi
  cli_binaries+=("$cli")
done

work=$(mktemp -d "${TMPDIR:-/tmp}/jolly-budget.XXXXXX")
trap 'rm -rf "$work"' EXIT
app="$work/dmg/$name.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/$name" "${binaries[@]}"
lipo -info "$app/Contents/MacOS/$name"
lipo -create -output "$app/Contents/MacOS/jb-cli" "${cli_binaries[@]}"
cp "$help_archive" "$app/Contents/Resources/"
cp "$root/crates/ob-desktop/assets/jolly-budget.icns" "$app/Contents/Resources/JollyBudget.icns"
# The licences, including the one the app's font (OB Sans) must ship with.
cp "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$root/crates/ob-desktop/assets/fonts/OFL.txt" \
  "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleLocalizations</key>
  <array>
    <string>en</string>
    <string>es</string>
    <string>fr</string>
    <string>de</string>
    <string>pt</string>
    <string>pt-PT</string>
    <string>it</string>
    <string>ca</string>
    <string>gl</string>
    <string>ro</string>
    <string>nl</string>
    <string>af</string>
    <string>da</string>
    <string>nb</string>
    <string>sv</string>
    <string>fi</string>
    <string>et</string>
    <string>lv</string>
    <string>lt</string>
    <string>pl</string>
    <string>cs</string>
    <string>sk</string>
    <string>sl</string>
    <string>hr</string>
    <string>sr</string>
    <string>hu</string>
    <string>bg</string>
    <string>ru</string>
    <string>uk</string>
    <string>el</string>
    <string>tr</string>
    <string>id</string>
    <string>ms</string>
    <string>fil</string>
    <string>vi</string>
    <string>th</string>
    <string>hi</string>
    <string>bn</string>
    <string>pa</string>
    <string>ar</string>
    <string>fa</string>
    <string>ur</string>
    <string>he</string>
    <string>ja</string>
    <string>ko</string>
    <string>zh</string>
    <string>zh-Hant</string>
  </array>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>com.jollyant.jollybudget</string>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundleIconFile</key><string>JollyBudget.icns</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>YNAB 4 Budget</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>CFBundleTypeIconFile</key><string>JollyBudget.icns</string>
      <key>LSHandlerRank</key><string>Default</string>
      <key>LSTypeIsPackage</key><true/>
      <key>LSItemContentTypes</key><array><string>com.jollyant.ynab4-budget</string></array>
    </dict>
  </array>
  <key>UTImportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key><string>com.jollyant.ynab4-budget</string>
      <key>UTTypeDescription</key><string>YNAB 4 Budget</string>
      <key>UTTypeConformsTo</key><array><string>com.apple.package</string></array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key><array><string>ynab4</string></array>
        <key>public.mime-type</key><string>application/vnd.ynab.ynab4</string>
      </dict>
    </dict>
  </array>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.finance</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>Copyright 2026 Jolly Ant team and Jolly Budget contributors</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"

if [[ -n $identity ]]; then
  codesign --force --options runtime --timestamp --sign "$identity" "$app/Contents/MacOS/jb-cli"
  codesign --force --options runtime --timestamp --sign "$identity" "$app"
else
  # Ad-hoc: required for the arm64 slice to run, but not trusted by Gatekeeper.
  codesign --force --sign - "$app/Contents/MacOS/jb-cli"
  codesign --force --sign - "$app"
fi
codesign --verify --strict --verbose=2 "$app"

mkdir -p "$destination"
dmg="$destination/Jolly-Budget-$build_label-macos-universal.dmg"
ln -s /Applications "$work/dmg/Applications"
hdiutil create -volname "$name" -srcfolder "$work/dmg" -fs HFS+ -format UDZO -ov "$dmg"

if [[ -n $identity ]]; then
  codesign --force --timestamp --sign "$identity" "$dmg"
  if [[ -n ${APPLE_ID:-} && -n ${APPLE_TEAM_ID:-} && -n ${APPLE_APP_PASSWORD:-} ]]; then
    xcrun notarytool submit "$dmg" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
      --password "$APPLE_APP_PASSWORD" --wait
    xcrun stapler staple "$dmg"
    xcrun stapler validate "$dmg"
  fi
fi
printf '%s\n' "$dmg"
