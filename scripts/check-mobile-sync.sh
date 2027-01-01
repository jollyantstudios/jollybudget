#!/usr/bin/env bash
# Builds the native engine for this Mac and runs the Rust and Flutter checks
# for mobile cloud sync. Output also goes to target/check-mobile-sync.log.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target
exec > >(tee target/check-mobile-sync.log) 2>&1
echo "== $(date)"
echo "== cargo test (ob-sync, ob-mobile, ob-format)"
cargo test -q -p ob-sync -p ob-mobile -p ob-format
echo "== cargo build -p ob-mobile (host library)"
cargo build -q -p ob-mobile
lib="$PWD/target/debug/libob_mobile.dylib"
cd mobile
echo "== flutter analyze"
flutter analyze
echo "== flutter test"
OB_MOBILE_LIBRARY="$lib" flutter test
echo "== done"
