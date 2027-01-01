#!/usr/bin/env bash
set -euo pipefail

repository=$(cd "$(dirname "$0")/../.." && pwd)
cd "$repository"
if command -v cargo >/dev/null; then
    cargo_command=cargo
else
    cargo_command="$HOME/.cargo/bin/cargo"
fi

output="${DERIVED_FILE_DIR:?Xcode must provide DERIVED_FILE_DIR}"
export CARGO_TARGET_DIR="$output/budget-reader-rust"
archives=()
read -r -a architectures <<< "${ARCHS:?Xcode must provide ARCHS}"
for architecture in "${architectures[@]}"; do
    case "${PLATFORM_NAME:?Xcode must provide PLATFORM_NAME}:$architecture" in
        iphoneos:arm64) target=aarch64-apple-ios ;;
        iphonesimulator:arm64) target=aarch64-apple-ios-sim ;;
        iphonesimulator:x86_64) target=x86_64-apple-ios ;;
        *) echo "Unsupported iOS target: $PLATFORM_NAME $architecture" >&2; exit 1 ;;
    esac
    "$cargo_command" rustc --locked --release -p ob-mobile --lib --target "$target" --crate-type staticlib
    archives+=("$CARGO_TARGET_DIR/$target/release/libob_mobile.a")
done

if [ "${#archives[@]}" -eq 1 ]; then
    cp "${archives[0]}" "$output/libob_mobile.a"
else
    xcrun lipo -create "${archives[@]}" -output "$output/libob_mobile.a"
fi
