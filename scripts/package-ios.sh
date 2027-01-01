#!/usr/bin/env bash
# Build an iOS release on a GitHub-hosted Mac. With signing material, export an IPA.
set -euo pipefail

destination=$1
version=$2
mkdir -p "$destination"
tmp=$(mktemp -d "${RUNNER_TEMP:-/tmp}/jolly-ios.XXXXXX")
config=ios/Flutter/Release.xcconfig
cp "$config" "$tmp/Release.xcconfig"
cleanup() {
  cp "$tmp/Release.xcconfig" "$config"
  if [[ -n ${profile_dest:-} ]]; then rm -f "$profile_dest"; fi
  if [[ -n ${keychain:-} ]]; then security delete-keychain "$keychain" || true; fi
  rm -rf "$tmp"
}
trap cleanup EXIT

flutter pub get
if [[ -z ${IOS_CERTIFICATE_BASE64:-} && -z ${IOS_CERTIFICATE_PASSWORD:-} &&
      -z ${IOS_PROFILE_BASE64:-} && -z ${IOS_EXPORT_OPTIONS_BASE64:-} ]]; then
  flutter build ios --release --no-codesign
  app=build/ios/iphoneos/Runner.app
  cmp assets/help.json "$app/Frameworks/App.framework/flutter_assets/assets/help.json"
  ditto -c -k --keepParent "$app" "$destination/Jolly-Budget-$version-ios-unsigned.zip"
  exit 0
fi

: "${IOS_CERTIFICATE_BASE64:?Configure IOS_CERTIFICATE_BASE64}"
: "${IOS_CERTIFICATE_PASSWORD:?Configure IOS_CERTIFICATE_PASSWORD}"
: "${IOS_PROFILE_BASE64:?Configure IOS_PROFILE_BASE64}"
: "${IOS_EXPORT_OPTIONS_BASE64:?Configure IOS_EXPORT_OPTIONS_BASE64}"
printf '%s' "$IOS_CERTIFICATE_BASE64" | base64 -D > "$tmp/distribution.p12"
printf '%s' "$IOS_PROFILE_BASE64" | base64 -D > "$tmp/profile.mobileprovision"
printf '%s' "$IOS_EXPORT_OPTIONS_BASE64" | base64 -D > "$tmp/ExportOptions.plist"
plutil -lint "$tmp/ExportOptions.plist"
export_destination=$(plutil -extract destination raw "$tmp/ExportOptions.plist" 2>/dev/null || printf export)
if [[ "$export_destination" != export ]]; then
  printf 'Set destination to export in the iOS export options.\n' >&2
  exit 1
fi
security cms -D -i "$tmp/profile.mobileprovision" > "$tmp/profile.plist"
uuid=$(plutil -extract UUID raw "$tmp/profile.plist")
team=$(plutil -extract TeamIdentifier.0 raw "$tmp/profile.plist")
# UUIDs and team IDs are safe to place in paths and build settings.
[[ "$uuid" =~ ^[A-Fa-f0-9-]{36}$ && "$team" =~ ^[A-Z0-9]{10}$ ]]
profiles="$HOME/Library/MobileDevice/Provisioning Profiles"
mkdir -p "$profiles"
cp "$tmp/profile.mobileprovision" "$profiles/$uuid.mobileprovision"
profile_dest="$profiles/$uuid.mobileprovision"

keychain="$tmp/signing.keychain-db"
password=$(uuidgen)
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$tmp/distribution.p12" -k "$keychain" -P "$IOS_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain"
security list-keychains -d user -s "$keychain" "$HOME/Library/Keychains/login.keychain-db"

cat >> "$config" <<CONFIG

CODE_SIGN_STYLE = Manual
DEVELOPMENT_TEAM = $team
PROVISIONING_PROFILE_SPECIFIER[sdk=iphoneos*] = $uuid
CODE_SIGN_IDENTITY[sdk=iphoneos*] = Apple Distribution
CONFIG

flutter build ipa --release --export-options-plist="$tmp/ExportOptions.plist"
shopt -s nullglob
ipas=(build/ios/ipa/*.ipa)
if [[ ${#ipas[@]} != 1 ]]; then
  printf 'Expected one exported iOS IPA, got %s\n' "${#ipas[@]}" >&2
  exit 1
fi
ditto -x -k "${ipas[0]}" "$tmp/export"
apps=("$tmp"/export/Payload/*.app)
[[ ${#apps[@]} == 1 ]]
codesign --verify --deep --strict "${apps[0]}"
cmp assets/help.json "${apps[0]}/Frameworks/App.framework/flutter_assets/assets/help.json"
cp "${ipas[0]}" "$destination/Jolly-Budget-$version-ios.ipa"
