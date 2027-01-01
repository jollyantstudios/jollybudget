#!/usr/bin/env bash
# Runs the GitHub Actions checks and release builds on a Mac, with the same commands and the
# same file names, into target/local-release/.
#
#   scripts/build-local.sh [step ...]
#
# Steps (default: check docs desktop cli android android-no-google ios):
#   check    ci.yml: translation check, cargo test, Flutter analyze and tests
#   docs     the offline help: target/jolly-budget-help.zip and the mobile help
#   desktop  release-desktop.yml macOS job: universal .dmg (ad-hoc signed unless the MACOS_* and
#            APPLE_* variables are set; see scripts/package-macos.sh)
#   cli      release-cli.yml macOS job: universal jb-cli .tar.gz
#   android  release-mobile.yml Android job: three APKs and the .aab, signed with
#            mobile/android/key.properties
#   android-no-google
#            the same job's APKs without Google Drive or any Google library, for F-Droid,
#            Huawei AppGallery and phones without Google
#   ios      release-mobile.yml iOS job: unsigned .app ZIP (or a signed IPA with the IOS_* variables)
#   linux    release-desktop.yml Linux job and the CLI's linux-x64 build, in Docker (slow on Apple
#            Silicon: it runs an x86-64 Ubuntu 22.04 under emulation; later runs reuse its cache)
#   all      every step above
#
# Windows (.msi and portable .zip) can't be built on a Mac: WiX runs only on Windows. Run
# scripts/package-windows.ps1 on a Windows PC, or start "Release desktop" on GitHub.
#
# File names use the version (0.1.1) when HEAD carries the matching release tag, otherwise the
# version and commit (0.1.1-9092785a), as a manual GitHub run does. LABEL=... overrides both.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
out="$root/target/local-release"
steps=("$@")
if [[ ${#steps[@]} == 0 ]]; then steps=(check docs desktop cli android android-no-google ios); fi
if [[ " ${steps[*]} " == *" all "* ]]; then steps=(check docs desktop cli android android-no-google ios linux); fi

say() { printf '\n\033[1m== %s\033[0m\n' "$*"; }
fail() { printf '\033[31m%s\033[0m\n' "$*" >&2; exit 1; }
need() {
  for tool in "$@"; do
    command -v "$tool" >/dev/null || fail "Missing $tool (needed for: ${steps[*]})."
  done
}
has_step() { [[ " ${steps[*]} " == *" $1 "* ]]; }
label_for() { # label_for <tag-prefix> <version>
  if [[ -n ${LABEL:-} ]]; then printf '%s' "$LABEL"; return; fi
  if git tag --points-at HEAD 2>/dev/null | grep -qx "$1$2"; then printf '%s' "$2"
  else printf '%s-%s' "$2" "$(git rev-parse --short=8 HEAD)"; fi
}

[[ $(uname) == Darwin ]] || fail "This script builds the macOS, iOS and Android downloads on a Mac."
desktop_version=$(awk -F '"' '/^version = "/ { print $2; exit }' Cargo.toml)
cli_version=$(awk -F '"' '/^version = "/ { print $2; exit }' crates/ob-cli/Cargo.toml)
mobile_version=$(awk '/^version:/ { print $2; exit }' mobile/pubspec.yaml)
mobile_version=${mobile_version%%+*}
desktop_label=$(label_for desktop-v "$desktop_version")
cli_label=$(label_for cli-v "$cli_version")
mobile_label=$(label_for mobile-v "$mobile_version")
mkdir -p "$out"

# The release jobs regenerate mobile/assets/help.json with the release version. Put the committed
# copy back afterwards so a local build leaves the working tree as it was.
help_backup=$(mktemp)
cp mobile/assets/help.json "$help_backup"
trap 'cp "$help_backup" mobile/assets/help.json; rm -f "$help_backup"' EXIT

need cargo rustup python3 git
if has_step check || has_step android || has_step android-no-google || has_step ios; then
  need flutter
fi
if has_step docs || has_step desktop || has_step android || has_step android-no-google ||
  has_step ios || has_step linux; then
  need pandoc
fi

if has_step check; then
  say "Translations are generated from the catalogs"
  python3 scripts/generate_mobile_localizations.py --check
  say "Offline documentation builds"
  rm -rf target/help-check
  python3 scripts/build-documentation.py target/help-check --version "dev-$(git rev-parse HEAD)"
  say "cargo test --workspace --locked"
  cargo test --workspace --locked
  say "Flutter analyze and tests against a host build of the engine"
  cargo build --locked -p ob-mobile
  (cd mobile && flutter pub get && flutter analyze &&
    OB_MOBILE_LIBRARY="$root/target/debug/libob_mobile.dylib" flutter test)
fi

if has_step docs || has_step desktop || has_step linux; then
  say "Desktop help (desktop-v$desktop_label)"
  rm -rf target/help
  python3 scripts/build-documentation.py target/help --version "desktop-v$desktop_label" \
    --archive target/jolly-budget-help.zip
fi
if has_step docs || has_step android || has_step android-no-google || has_step ios; then
  say "Mobile help (mobile-v$mobile_label)"
  rm -rf target/help-mobile
  python3 scripts/build-documentation.py target/help-mobile --version "mobile-v$mobile_label" \
    --mobile-asset mobile/assets/help.json
fi

if has_step desktop || has_step cli; then
  rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null
fi

if has_step desktop; then
  say "macOS desktop .dmg"
  BUILD_LABEL="$desktop_label" bash scripts/package-macos.sh "$out"
fi

if has_step cli; then
  say "macOS universal CLI"
  for target in aarch64-apple-darwin x86_64-apple-darwin; do
    MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --locked --release -p ob-cli --target "$target"
  done
  package=$(mktemp -d)
  cp LICENSE-MIT LICENSE-APACHE "$package/"
  lipo -create -output "$package/jb-cli" \
    target/aarch64-apple-darwin/release/jb-cli target/x86_64-apple-darwin/release/jb-cli
  lipo "$package/jb-cli" -verify_arch arm64 x86_64
  codesign --force --sign - "$package/jb-cli"
  "$package/jb-cli" guide > "$package/USER-GUIDE.md"
  grep -qF 'Use the Jolly Budget CLI' "$package/USER-GUIDE.md"
  tar -czf "$out/jolly-budget-cli-$cli_label-macos-universal.tar.gz" -C "$package" \
    jb-cli USER-GUIDE.md LICENSE-MIT LICENSE-APACHE
  rm -rf "$package"
  echo "$out/jolly-budget-cli-$cli_label-macos-universal.tar.gz"
fi

if has_step android || has_step android-no-google; then
  [[ -s mobile/android/key.properties ]] ||
    fail "mobile/android/key.properties is missing: the release must be signed with the upload key."
  rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android >/dev/null
fi
if has_step android; then
  say "Android APKs and App Bundle"
  scripts/build-android.sh google "$out" "$mobile_label"
fi
if has_step android-no-google; then
  say "Android APKs without Google libraries"
  scripts/build-android.sh no-google "$out" "$mobile_label"
fi

if has_step ios; then
  say "iOS"
  rustup target add aarch64-apple-ios >/dev/null
  (cd mobile && bash ../scripts/package-ios.sh "$out" "$mobile_label")
fi

if has_step linux; then
  say "Linux .deb, .rpm and CLI in Docker (Ubuntu 22.04, x86-64)"
  need docker
  docker info >/dev/null 2>&1 || fail "Docker isn't running. Start Docker Desktop and try again."
  docker run --rm --platform linux/amd64 \
    -v "$root:/repo:ro" -v "$out:/out" \
    -v jolly-budget-rustup:/root/.rustup -v jolly-budget-cargo:/root/.cargo \
    -v jolly-budget-linux-target:/src/target \
    -e DESKTOP_LABEL="$desktop_label" -e CLI_LABEL="$cli_label" \
    ubuntu:22.04 bash -euo pipefail -c '
      export DEBIAN_FRONTEND=noninteractive PATH="/root/.cargo/bin:$PATH"
      apt-get update -qq
      apt-get install -y -qq build-essential pkg-config curl ca-certificates >/dev/null
      command -v cargo >/dev/null ||
        curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --no-modify-path
      rustup update stable --no-self-update >/dev/null
      command -v cargo-deb >/dev/null || cargo install --locked cargo-deb
      command -v cargo-generate-rpm >/dev/null || cargo install --locked cargo-generate-rpm
      cd /repo
      tar --exclude=./target --exclude=./mobile --exclude=./.git --exclude=./test-budgets \
        -cf - . | tar -xf - -C /src
      cp /repo/target/jolly-budget-help.zip /src/target/
      cd /src
      cargo build --locked --release -p ob-desktop -p ob-cli
      cargo deb --no-build -p ob-desktop -o "/out/jolly-budget_${DESKTOP_LABEL}_amd64.deb"
      cargo generate-rpm -p crates/ob-desktop -o "/out/jolly-budget-${DESKTOP_LABEL}-1.x86_64.rpm"
      dpkg-deb --contents "/out/jolly-budget_${DESKTOP_LABEL}_amd64.deb" |
        grep -qF ./usr/share/jolly-budget/jolly-budget-help.zip
      package=$(mktemp -d)
      cp LICENSE-MIT LICENSE-APACHE target/release/jb-cli "$package/"
      "$package/jb-cli" guide > "$package/USER-GUIDE.md"
      grep -qF "Use the Jolly Budget CLI" "$package/USER-GUIDE.md"
      tar -czf "/out/jolly-budget-cli-${CLI_LABEL}-linux-x64.tar.gz" -C "$package" \
        jb-cli USER-GUIDE.md LICENSE-MIT LICENSE-APACHE
    '
fi

say "Checksums"
(cd "$out" && find . -maxdepth 1 -type f ! -name SHA256SUMS.txt -exec basename {} \; | sort |
  xargs shasum -a 256 > SHA256SUMS.txt && cat SHA256SUMS.txt)
printf '\nDownloads are in %s\n' "$out"
printf 'Windows (.msi, portable .zip): run scripts/package-windows.ps1 on Windows, or "Release desktop" on GitHub.\n'
