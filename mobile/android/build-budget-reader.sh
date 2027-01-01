#!/usr/bin/env bash
set -euo pipefail

ndk=$1
output=$2
requested=$3
repo=$(cd "$(dirname "$0")/../.." && pwd)
cd "$repo"

toolchains=("$ndk"/toolchains/llvm/prebuilt/*/bin)
toolchain=${toolchains[0]}
IFS=, read -r -a platforms <<< "$requested"
for platform in "${platforms[@]}"; do
    case "$platform" in
        android-arm64) target=aarch64-linux-android; clang=aarch64-linux-android; abi=arm64-v8a ;;
        android-arm) target=armv7-linux-androideabi; clang=armv7a-linux-androideabi; abi=armeabi-v7a ;;
        android-x64) target=x86_64-linux-android; clang=x86_64-linux-android; abi=x86_64 ;;
        *) echo "Unsupported Android target: $platform" >&2; exit 1 ;;
    esac
    linker_var=$(printf 'CARGO_TARGET_%s_LINKER' "$target" | tr '[:lower:]-' '[:upper:]_')
    # CC and AR too, for any dependency that compiles C (the cc crate reads CC_<target>).
    cc_var="CC_${target//-/_}"
    ar_var="AR_${target//-/_}"
    env "$linker_var=$toolchain/${clang}24-clang" "$cc_var=$toolchain/${clang}24-clang" \
        "$ar_var=$toolchain/llvm-ar" \
        cargo build --locked --release -p ob-mobile --target "$target"
    mkdir -p "$output/$abi"
    cp "${CARGO_TARGET_DIR:-target}/$target/release/libob_mobile.so" "$output/$abi/"
done
