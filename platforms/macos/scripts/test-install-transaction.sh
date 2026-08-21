#!/bin/zsh
set -euo pipefail

script_dir=${0:A:h}
repo_dir=${script_dir:h:h:h}
source_app=${repo_dir}/dist/macos/WireType.app
transaction_root=$(mktemp -d ${TMPDIR:-/tmp}/wiretype-app-transaction.XXXXXX)
source_version=$(plutil -extract CFBundleVersion raw -o - \
  ${source_app}/Contents/Info.plist)
[[ ${source_version} == <-> ]] || { echo "CFBundleVersion must be numeric" >&2; exit 1; }
next_version=$(( source_version + 1 ))

cleanup_transaction() {
  chmod -R u+w ${transaction_root} 2>/dev/null || true
  trash ${transaction_root} 2>/dev/null || true
}
trap cleanup_transaction EXIT

mkdir -p ${transaction_root}/apps ${transaction_root}/home
ditto ${source_app} ${transaction_root}/apps/WireType-v1.app
ditto ${source_app} ${transaction_root}/apps/WireType-v2.app
plutil -replace CFBundleVersion -string ${next_version} \
  ${transaction_root}/apps/WireType-v2.app/Contents/Info.plist
codesign --force --sign - --timestamp=none \
  ${transaction_root}/apps/WireType-v2.app

HOME=${transaction_root}/home \
WIRETYPE_SKIP_BUILD=1 \
WIRETYPE_SKIP_OPEN=1 \
WIRETYPE_SKIP_PLATFORM_REGISTRATION=1 \
WIRETYPE_SOURCE_APP=${transaction_root}/apps/WireType-v1.app \
  ${script_dir}/install.sh

set +e
HOME=${transaction_root}/home \
WIRETYPE_SKIP_BUILD=1 \
WIRETYPE_SKIP_OPEN=1 \
WIRETYPE_SKIP_PROCESS_CONTROL=1 \
WIRETYPE_REGISTER_TOOL=/usr/bin/false \
WIRETYPE_SOURCE_APP=${transaction_root}/apps/WireType-v2.app \
  ${script_dir}/install.sh
failed_install_status=$?
set -e
active_after_failure=$(plutil -extract CFBundleVersion raw -o - \
  ${transaction_root}/home/Library/Input\ Methods/WireType.app/Contents/Info.plist)
[[ ${failed_install_status} != 0 && ${active_after_failure} == ${source_version} ]]

HOME=${transaction_root}/home \
WIRETYPE_SKIP_BUILD=1 \
WIRETYPE_SKIP_OPEN=1 \
WIRETYPE_SKIP_PLATFORM_REGISTRATION=1 \
WIRETYPE_SOURCE_APP=${transaction_root}/apps/WireType-v2.app \
  ${script_dir}/install.sh

active_before=$(plutil -extract CFBundleVersion raw -o - \
  ${transaction_root}/home/Library/Input\ Methods/WireType.app/Contents/Info.plist)
HOME=${transaction_root}/home \
WIRETYPE_SKIP_OPEN=1 \
WIRETYPE_SKIP_PLATFORM_REGISTRATION=1 \
  ${script_dir}/rollback.sh
active_after=$(plutil -extract CFBundleVersion raw -o - \
  ${transaction_root}/home/Library/Input\ Methods/WireType.app/Contents/Info.plist)
manifest=${transaction_root}/home/Library/Application\ Support/WireType/app-install.plist
current_id=$(plutil -extract currentId raw -o - ${manifest})
previous_id=$(plutil -extract previousId raw -o - ${manifest})

[[ ${active_before} == ${next_version} ]]
[[ ${active_after} == ${source_version} ]]
[[ -n ${current_id} && -n ${previous_id} ]]
HOME=${transaction_root}/home \
WIRETYPE_TRASH_DIR=${transaction_root}/trash \
WIRETYPE_SKIP_PLATFORM_REGISTRATION=1 \
  ${script_dir}/uninstall.sh
[[ ! -d ${transaction_root}/home/Library/Input\ Methods/WireType.app ]]
[[ -f ${manifest} ]]
echo "macOS transactional install/rollback/uninstall test passed: ${active_before} -> ${active_after}"
