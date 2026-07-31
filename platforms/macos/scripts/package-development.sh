#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
APP_DIR="$REPO_ROOT/dist/macos/WireType.app"
DEVELOPMENT_ROOT="$REPO_ROOT/dist/macos/development"

if [[ ! -d "$APP_DIR" ]]; then
  echo "missing app bundle: $APP_DIR" >&2
  exit 1
fi
for command in codesign plutil unzip zip; do
  if ! command -v "$command" >/dev/null 2>&1; then
    echo "$command is required" >&2
    exit 1
  fi
done

VERSION="$(plutil -extract CFBundleShortVersionString raw -o - "$APP_DIR/Contents/Info.plist")"
BUILD="$(plutil -extract CFBundleVersion raw -o - "$APP_DIR/Contents/Info.plist")"
ARCHIVE_NAME="WireType-$VERSION-$BUILD-development-universal.zip"

PACKAGE_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/wiretype-macos-package.XXXXXX")"
cleanup() {
  rm -rf "$PACKAGE_STAGE"
}
trap cleanup EXIT

STAGED_APP="$PACKAGE_STAGE/WireType.app"
TEMP_ARCHIVE="$PACKAGE_STAGE/$ARCHIVE_NAME"
EXTRACT_ROOT="$PACKAGE_STAGE/extracted"
mkdir -p "$DEVELOPMENT_ROOT" "$EXTRACT_ROOT"

ditto --norsrc --noextattr --noqtn --noacl "$APP_DIR" "$STAGED_APP"
find "$STAGED_APP" -exec touch -t 198001010000 {} +

(
  cd "$PACKAGE_STAGE"
  find WireType.app -print \
    | LC_ALL=C sort \
    | COPYFILE_DISABLE=1 zip -q -X -y "$TEMP_ARCHIVE" -@
)
unzip -tq "$TEMP_ARCHIVE"
if unzip -Z -1 "$TEMP_ARCHIVE" | grep -Eq '(^|/)(\._|__MACOSX)'; then
  echo "development archive contains AppleDouble metadata" >&2
  exit 1
fi

unzip -q "$TEMP_ARCHIVE" -d "$EXTRACT_ROOT"
codesign --verify --deep --strict --verbose=2 "$EXTRACT_ROOT/WireType.app"

FINAL_ARCHIVE="$DEVELOPMENT_ROOT/$ARCHIVE_NAME"
mv -f "$TEMP_ARCHIVE" "$FINAL_ARCHIVE"
ARCHIVE_HASH="$(shasum -a 256 "$FINAL_ARCHIVE" | awk '{print $1}')"
printf '%s  %s\n' "$ARCHIVE_HASH" "$ARCHIVE_NAME" > "$DEVELOPMENT_ROOT/SHA256SUMS.txt"

echo "$FINAL_ARCHIVE"
echo "sha256=$ARCHIVE_HASH"
