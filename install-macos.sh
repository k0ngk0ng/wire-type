#!/bin/zsh
set -euo pipefail
exec "$(cd "$(dirname "$0")" && pwd)/platforms/macos/scripts/install.sh" "$@"
