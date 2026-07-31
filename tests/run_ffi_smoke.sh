#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
BUILD_DIR="$REPO_ROOT/target/debug"
TEMP_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/wiretype-ffi-smoke.XXXXXX")"
trap 'rm -rf "$TEMP_ROOT"' EXIT

cargo build --manifest-path "$REPO_ROOT/Cargo.toml" -p wiretype-ffi

case "$(uname -s)" in
  Darwin)
    export DYLD_LIBRARY_PATH="$BUILD_DIR${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}"
    ;;
  Linux)
    export LD_LIBRARY_PATH="$BUILD_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    ;;
  *)
    echo "unsupported C ABI smoke-test host: $(uname -s)" >&2
    exit 1
    ;;
esac

for source in ffi_smoke.c ffi_extended_smoke.c; do
  clang \
    -std=c11 \
    -Wall -Wextra -Werror \
    -I "$REPO_ROOT/crates/wiretype-ffi/include" \
    "$SCRIPT_DIR/$source" \
    -L "$BUILD_DIR" \
    -lwiretype_ffi \
    -o "$TEMP_ROOT/${source%.c}"
done

"$TEMP_ROOT/ffi_smoke" "$REPO_ROOT/data/wiretype-v1.wtd"
"$TEMP_ROOT/ffi_extended_smoke" \
  "$REPO_ROOT/data/wiretype-v1.wtd" \
  "$TEMP_ROOT/dictionary-store"
