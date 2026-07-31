#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
DIST_ROOT="$REPO_ROOT/dist/windows"
VERSION="${1:-0.1.0}"
PACKAGE_NAME="WireType-$VERSION"
ARCHIVE_NAME="WireType-$VERSION-development-windows-x64-arm64.zip"
DEVELOPMENT_ROOT="$DIST_ROOT/development"

if [[ ! "$VERSION" =~ ^[0-9A-Za-z][0-9A-Za-z._-]*$ ]]; then
  echo "invalid version: $VERSION" >&2
  exit 1
fi

if ! command -v zip >/dev/null 2>&1 || ! command -v unzip >/dev/null 2>&1; then
  echo "zip and unzip are required" >&2
  exit 1
fi

for path in \
  x64/WireType.dll x64/WireTypeSettings.exe x64/wiretype-v1.wtd \
  arm64/WireType.dll arm64/WireTypeSettings.exe arm64/wiretype-v1.wtd \
  install.ps1 rollback.ps1 uninstall.ps1 SHA256SUMS.txt; do
  if [[ ! -f "$DIST_ROOT/$path" ]]; then
    echo "missing package file: $DIST_ROOT/$path" >&2
    exit 1
  fi
done

PACKAGE_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/wiretype-windows-package.XXXXXX")"
cleanup() {
  rm -rf "$PACKAGE_STAGE"
}
trap cleanup EXIT

PACKAGE_ROOT="$PACKAGE_STAGE/$PACKAGE_NAME"
TEMP_ARCHIVE="$PACKAGE_STAGE/$ARCHIVE_NAME"
mkdir -p "$PACKAGE_ROOT/x64" "$PACKAGE_ROOT/arm64" "$DEVELOPMENT_ROOT"

install -m 0644 "$DIST_ROOT/x64/WireType.dll" "$PACKAGE_ROOT/x64/WireType.dll"
install -m 0755 "$DIST_ROOT/x64/WireTypeSettings.exe" "$PACKAGE_ROOT/x64/WireTypeSettings.exe"
install -m 0644 "$DIST_ROOT/x64/wiretype-v1.wtd" "$PACKAGE_ROOT/x64/wiretype-v1.wtd"
install -m 0644 "$DIST_ROOT/arm64/WireType.dll" "$PACKAGE_ROOT/arm64/WireType.dll"
install -m 0755 "$DIST_ROOT/arm64/WireTypeSettings.exe" "$PACKAGE_ROOT/arm64/WireTypeSettings.exe"
install -m 0644 "$DIST_ROOT/arm64/wiretype-v1.wtd" "$PACKAGE_ROOT/arm64/wiretype-v1.wtd"
install -m 0644 "$DIST_ROOT/install.ps1" "$PACKAGE_ROOT/install.ps1"
install -m 0644 "$DIST_ROOT/rollback.ps1" "$PACKAGE_ROOT/rollback.ps1"
install -m 0644 "$DIST_ROOT/uninstall.ps1" "$PACKAGE_ROOT/uninstall.ps1"
install -m 0644 "$DIST_ROOT/SHA256SUMS.txt" "$PACKAGE_ROOT/SHA256SUMS.txt"

# ZIP stores DOS timestamps. Fix them so identical inputs produce the same
# development archive on macOS and Linux.
find "$PACKAGE_ROOT" -exec touch -t 198001010000 {} +

(
  cd "$PACKAGE_STAGE"
  find "$PACKAGE_NAME" -type f -print \
    | LC_ALL=C sort \
    | COPYFILE_DISABLE=1 zip -q -X "$TEMP_ARCHIVE" -@
)
unzip -tq "$TEMP_ARCHIVE"

FINAL_ARCHIVE="$DEVELOPMENT_ROOT/$ARCHIVE_NAME"
mv -f "$TEMP_ARCHIVE" "$FINAL_ARCHIVE"
if command -v shasum >/dev/null 2>&1; then
  ARCHIVE_HASH="$(shasum -a 256 "$FINAL_ARCHIVE" | awk '{print $1}')"
else
  ARCHIVE_HASH="$(sha256sum "$FINAL_ARCHIVE" | awk '{print $1}')"
fi
printf '%s  %s\n' "$ARCHIVE_HASH" "$ARCHIVE_NAME" > "$DEVELOPMENT_ROOT/SHA256SUMS.txt"

echo "$FINAL_ARCHIVE"
echo "sha256=$ARCHIVE_HASH"
