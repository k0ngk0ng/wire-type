#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
DIST_ROOT="$REPO_ROOT/dist/windows"
LLVM_BIN="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | awk '/host:/ {print $2}')/bin"
TOOL_SHIMS="$REPO_ROOT/target/tool-shims"

if ! command -v cargo-xwin >/dev/null 2>&1; then
  echo "cargo-xwin is required: cargo install cargo-xwin --version 0.19.2 --locked" >&2
  exit 1
fi
if [[ ! -x "$LLVM_BIN/llvm-ar" ]]; then
  echo "llvm-tools-preview is required: rustup component add llvm-tools-preview" >&2
  exit 1
fi

make -C "$REPO_ROOT" ensure-runtime-dictionary

mkdir -p "$TOOL_SHIMS" "$DIST_ROOT/x64" "$DIST_ROOT/arm64"
ln -sf "$LLVM_BIN/llvm-ar" "$TOOL_SHIMS/llvm-lib"

build_target() {
  local target="$1"
  local output_name="$2"
  PATH="$TOOL_SHIMS:$PATH" cargo xwin build \
    --manifest-path "$REPO_ROOT/Cargo.toml" \
    --release \
    --target "$target" \
    -p wiretype-windows \
    -p wiretype-windows-settings

  install -m 0644 \
    "$REPO_ROOT/target/$target/release/wiretype_windows.dll" \
    "$DIST_ROOT/$output_name/WireType.dll"
  install -m 0755 \
    "$REPO_ROOT/target/$target/release/WireTypeSettings.exe" \
    "$DIST_ROOT/$output_name/WireTypeSettings.exe"
  install -m 0644 \
    "$REPO_ROOT/data/wiretype-v1.wtd" \
    "$DIST_ROOT/$output_name/wiretype-v1.wtd"
}

cd "$REPO_ROOT"
build_target x86_64-pc-windows-msvc x64
build_target aarch64-pc-windows-msvc arm64

install -m 0644 "$SCRIPT_DIR/install.ps1" "$DIST_ROOT/install.ps1"
install -m 0644 "$SCRIPT_DIR/uninstall.ps1" "$DIST_ROOT/uninstall.ps1"
install -m 0644 "$SCRIPT_DIR/rollback.ps1" "$DIST_ROOT/rollback.ps1"
install -m 0644 "$SCRIPT_DIR/sign.ps1" "$DIST_ROOT/sign.ps1"
install -m 0644 "$SCRIPT_DIR/package.ps1" "$DIST_ROOT/package.ps1"

(
  cd "$DIST_ROOT"
  shasum -a 256 \
    x64/WireType.dll x64/WireTypeSettings.exe x64/wiretype-v1.wtd \
    arm64/WireType.dll arm64/WireTypeSettings.exe arm64/wiretype-v1.wtd \
    install.ps1 rollback.ps1 uninstall.ps1 \
    > SHA256SUMS.txt
)

echo "Windows packages written to $DIST_ROOT"
