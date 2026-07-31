#!/bin/zsh
set -euo pipefail

script_dir=${0:A:h}
repo_dir=${script_dir:h:h:h}
destination_dir=${HOME}/Library/Input\ Methods
destination_app=${destination_dir}/WireType.app
product_dir=${HOME}/Library/Application\ Support/WireType
versions_dir=${product_dir}/app-versions
manifest_path=${product_dir}/app-install.plist
register_tool=${WIRETYPE_REGISTER_TOOL:-${repo_dir}/target/macos/wiretype-register}
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
stored_bundle_name=WireType.app-backup

[[ -f ${manifest_path} ]] || { echo "WireType app install history is unavailable" >&2; exit 1; }
current_id=$(plutil -extract currentId raw -o - ${manifest_path})
previous_id=$(plutil -extract previousId raw -o - ${manifest_path} 2>/dev/null || true)
[[ -n ${previous_id} ]] || { echo "No previous WireType app version is available" >&2; exit 1; }
previous_app=${versions_dir}/${previous_id}/${stored_bundle_name}
legacy_previous_app=${versions_dir}/${previous_id}/WireType.app
if [[ ! -d ${previous_app} && -d ${legacy_previous_app} ]]; then
  ${lsregister} -u ${legacy_previous_app} >/dev/null 2>&1 || true
  chmod u+w ${legacy_previous_app:h}
  mv ${legacy_previous_app} ${previous_app}
  chmod -R a-w ${legacy_previous_app:h}
fi
[[ -d ${previous_app} ]] || { echo "Stored version ${previous_id} is missing" >&2; exit 1; }
codesign --verify --deep --strict ${previous_app}

mkdir -p ${destination_dir} ${repo_dir}/target/macos
if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 && ! -x ${register_tool} ]]; then
  clang \
    -std=c11 \
    -Wall -Wextra -Werror \
    -framework Carbon \
    ${repo_dir}/platforms/macos/Tools/register_input_source.c \
    -o ${register_tool}
fi

deployment_stage=$(mktemp -d ${destination_dir}/.WireType-rollback.XXXXXX)
displaced_app=${destination_dir}/.WireType-rollback-displaced-${$}.app
manifest_stage=$(mktemp ${product_dir}/.app-install.XXXXXX)
cleanup() {
  if [[ -e ${deployment_stage} ]]; then
    chmod -R u+w ${deployment_stage} 2>/dev/null || true
    rm -rf ${deployment_stage}
  fi
  [[ ! -e ${manifest_stage} ]] || rm -f ${manifest_stage}
}
trap cleanup EXIT

ditto ${previous_app} ${deployment_stage}/WireType.app
chmod -R u+w ${deployment_stage}/WireType.app
codesign --verify --deep --strict ${deployment_stage}/WireType.app
if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 && ${WIRETYPE_SKIP_PROCESS_CONTROL:-0} != 1 ]]; then
  pkill -x WireType 2>/dev/null || true
fi
if [[ -d ${destination_app} ]]; then
  mv ${destination_app} ${displaced_app}
fi
if ! mv ${deployment_stage}/WireType.app ${destination_app}; then
  [[ ! -d ${displaced_app} ]] || mv ${displaced_app} ${destination_app}
  exit 1
fi
rm -rf ${deployment_stage}

if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 ]] && ! ${register_tool} \
    ${destination_app} \
    com.k0ngk0ng.inputmethod.WireType.Hans \
    enable
then
  failed_app=${product_dir}/failed-rollback-${previous_id}-${$}.app-failed
  mv ${destination_app} ${failed_app}
  if [[ -d ${displaced_app} ]]; then
    mv ${displaced_app} ${destination_app}
    if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 ]]; then
      ${register_tool} \
        ${destination_app} \
        com.k0ngk0ng.inputmethod.WireType.Hans \
        enable || true
    fi
  fi
  echo "Rollback failed; the active app was restored. Failed bundle: ${failed_app}" >&2
  exit 1
fi

[[ ! -d ${displaced_app} ]] || rm -rf ${displaced_app}
plutil -create xml1 ${manifest_stage}
plutil -insert schemaVersion -integer 1 ${manifest_stage}
plutil -insert currentId -string ${previous_id} ${manifest_stage}
plutil -insert previousId -string ${current_id} ${manifest_stage}
plutil -insert installedAtUtc -string "$(date -u +%Y-%m-%dT%H:%M:%SZ)" ${manifest_stage}
mv ${manifest_stage} ${manifest_path}
if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 ]]; then
  ${lsregister} -f ${destination_app}
fi

if [[ ${WIRETYPE_SKIP_OPEN:-0} != 1 ]]; then
  open ${destination_app}
fi
echo "WireType rolled back from ${current_id} to ${previous_id}."
