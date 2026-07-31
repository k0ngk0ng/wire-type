#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
DIST_ROOT="$REPO_ROOT/dist/windows"
HOST_TARGET="$(rustc -vV | awk '/host:/ {print $2}')"
LLVM_BIN="$(rustc --print sysroot)/lib/rustlib/$HOST_TARGET/bin"
READOBJ="$LLVM_BIN/llvm-readobj"

if [[ ! -x "$READOBJ" ]]; then
  echo "llvm-readobj is required: rustup component add llvm-tools-preview" >&2
  exit 1
fi

verify_architecture() {
  local path="$1"
  local machine="$2"
  "$READOBJ" --file-headers "$path" | rg -q "Machine: $machine"
}

verify_no_dynamic_msvc_runtime() {
  local path="$1"
  local imports
  imports="$($READOBJ --coff-imports "$path")"
  if rg -i -q 'Name: (vcruntime|msvcp|ucrtbase)[^ ]*\.dll' <<<"$imports"; then
    echo "unexpected dynamic MSVC runtime dependency in $path" >&2
    exit 1
  fi
}

verify_exports() {
  local path="$1"
  local exports
  exports="$($READOBJ --coff-exports "$path")"
  for symbol in \
    DllCanUnloadNow \
    DllGetClassObject \
    DllMain \
    DllRegisterServer \
    DllUnregisterServer
  do
    rg -q "Name: $symbol$" <<<"$exports"
  done
}

for architecture in x64 arm64; do
  dll="$DIST_ROOT/$architecture/WireType.dll"
  settings="$DIST_ROOT/$architecture/WireTypeSettings.exe"
  dictionary="$DIST_ROOT/$architecture/wiretype-v1.wtd"
  [[ -f "$dll" && -f "$settings" && -f "$dictionary" ]]
  verify_no_dynamic_msvc_runtime "$dll"
  verify_no_dynamic_msvc_runtime "$settings"
  verify_exports "$dll"
  cmp "$dictionary" "$REPO_ROOT/data/wiretype-v1.wtd"
done

verify_architecture "$DIST_ROOT/x64/WireType.dll" IMAGE_FILE_MACHINE_AMD64
verify_architecture "$DIST_ROOT/x64/WireTypeSettings.exe" IMAGE_FILE_MACHINE_AMD64
verify_architecture "$DIST_ROOT/arm64/WireType.dll" IMAGE_FILE_MACHINE_ARM64
verify_architecture "$DIST_ROOT/arm64/WireTypeSettings.exe" IMAGE_FILE_MACHINE_ARM64

(
  cd "$DIST_ROOT"
  shasum -a 256 -c SHA256SUMS.txt
)

echo "Windows cross-built artifacts passed static verification"
