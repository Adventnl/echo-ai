#!/bin/sh
set -eu
umask 077

runtime_dir="${EM_OWW_RUNTIME_DIR:-$HOME/.config/echo-ai/oww_runtime}"
mkdir -p "$runtime_dir"
if (cd "$runtime_dir" && printf '%s\n' '174233cf1a3f841f1eac82a4328f4f23f8819d5c62969c09e994a6b1abf498c1  libonnxruntime.so' | shasum -a 256 --check --status 2>/dev/null); then
    printf 'Wake runtime already installed at %s\n' "$runtime_dir"
    exit 0
fi
work_dir=$(mktemp -d "$runtime_dir/.install.XXXXXX")
trap 'rm -f "$work_dir/ort.aar" "$work_dir/libonnxruntime.so"; rmdir "$work_dir"' EXIT
trap 'exit 1' HUP INT TERM

# Match the ARM runtime pinned by the supported EchoMuse Dockerfile.
curl --fail --silent --show-error --max-time 45 --max-filesize 30000000 \
    --output "$work_dir/ort.aar" \
    https://repo.maven.apache.org/maven2/com/microsoft/onnxruntime/onnxruntime-android/1.19.2/onnxruntime-android-1.19.2.aar
(
    cd "$work_dir"
    printf '%s\n' '84737dd1fdb715f0ee695c0a9864f6949b66ecb4c46ca733bc9211bf0c2a7b5f  ort.aar' | shasum -a 256 --check --status
    unzip -p ort.aar jni/armeabi-v7a/libonnxruntime.so > libonnxruntime.so
)
mv "$work_dir/libonnxruntime.so" "$runtime_dir/libonnxruntime.so"
printf 'Wake runtime installed at %s\n' "$runtime_dir"
