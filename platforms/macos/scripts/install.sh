#!/bin/zsh
set -euo pipefail

script_dir=${0:A:h}
repo_dir=${script_dir:h:h:h}
source_app=${WIRETYPE_SOURCE_APP:-${repo_dir}/dist/macos/WireType.app}
destination_dir=${HOME}/Library/Input\ Methods
destination_app=${destination_dir}/WireType.app
product_dir=${HOME}/Library/Application\ Support/WireType
versions_dir=${product_dir}/app-versions
manifest_path=${product_dir}/app-install.plist
register_tool=${WIRETYPE_REGISTER_TOOL:-${repo_dir}/target/macos/wiretype-register}
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
stored_bundle_name=WireType.app-backup

typeset deployment_stage=""
typeset displaced_app=""
typeset manifest_stage=""

cleanup() {
  if [[ -n ${deployment_stage} && -e ${deployment_stage} ]]; then
    chmod -R u+w ${deployment_stage} 2>/dev/null || true
    rm -rf ${deployment_stage}
  fi
  [[ -z ${manifest_stage} || ! -e ${manifest_stage} ]] || rm -f ${manifest_stage}
}
trap cleanup EXIT

verify_bundle() {
  local bundle=$1
  [[ -d ${bundle} ]]
  plutil -lint ${bundle}/Contents/Info.plist >/dev/null
  codesign --verify --deep --strict ${bundle}
}

unregister_bundle() {
  local bundle=$1
  [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 ]] || return 0
  [[ -e ${bundle} ]] || return 0
  ${lsregister} -u ${bundle} >/dev/null 2>&1 || true
}

migrate_legacy_versions() {
  local legacy version_dir stored collision
  for legacy in ${versions_dir}/*/WireType.app(N); do
    version_dir=${legacy:h}
    stored=${version_dir}/${stored_bundle_name}
    unregister_bundle ${legacy}
    chmod u+w ${version_dir}
    if [[ ! -e ${stored} ]]; then
      mv ${legacy} ${stored}
    else
      collision=${version_dir}/WireType.legacy-${$}.app-backup
      mv ${legacy} ${collision}
    fi
    chmod -R a-w ${version_dir}
  done
}

bundle_install_id() {
  local bundle=$1
  local version build executable_hash library_hash
  version=$(plutil -extract CFBundleShortVersionString raw -o - ${bundle}/Contents/Info.plist)
  build=$(plutil -extract CFBundleVersion raw -o - ${bundle}/Contents/Info.plist)
  executable_hash=$(shasum -a 256 ${bundle}/Contents/MacOS/WireType | awk '{print substr($1, 1, 12)}')
  library_hash=$(shasum -a 256 ${bundle}/Contents/Frameworks/libwiretype_ffi.dylib | awk '{print substr($1, 1, 12)}')
  echo "${version}-${build}-${executable_hash}-${library_hash}"
}

manifest_value() {
  local key=$1
  [[ -f ${manifest_path} ]] || return 0
  plutil -extract ${key} raw -o - ${manifest_path} 2>/dev/null || true
}

store_bundle() {
  local bundle=$1
  local install_id=$2
  local version_dir=${versions_dir}/${install_id}
  local stored_app=${version_dir}/${stored_bundle_name}
  if [[ ! -d ${stored_app} ]]; then
    local staging
    staging=$(mktemp -d ${versions_dir}/.app-version.XXXXXX)
    ditto ${bundle} ${staging}/${stored_bundle_name}
    verify_bundle ${staging}/${stored_bundle_name}
    mkdir -p ${version_dir}
    mv ${staging}/${stored_bundle_name} ${stored_app}
    rmdir ${staging}
    chmod -R a-w ${version_dir}
  fi
  verify_bundle ${stored_app}
  echo ${stored_app}
}

write_manifest() {
  local current_id=$1
  local previous_id=$2
  manifest_stage=$(mktemp ${product_dir}/.app-install.XXXXXX)
  plutil -create xml1 ${manifest_stage}
  plutil -insert schemaVersion -integer 1 ${manifest_stage}
  plutil -insert currentId -string ${current_id} ${manifest_stage}
  if [[ -n ${previous_id} ]]; then
    plutil -insert previousId -string ${previous_id} ${manifest_stage}
  fi
  plutil -insert installedAtUtc -string "$(date -u +%Y-%m-%dT%H:%M:%SZ)" ${manifest_stage}
  mv ${manifest_stage} ${manifest_path}
  manifest_stage=""
}

if [[ ${WIRETYPE_SKIP_BUILD:-0} != 1 ]]; then
  ${script_dir}/build.sh
fi
verify_bundle ${source_app}

mkdir -p ${destination_dir} ${product_dir} ${versions_dir} ${repo_dir}/target/macos
migrate_legacy_versions
unregister_bundle ${source_app}
if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 && ! -x ${register_tool} ]]; then
  clang \
    -std=c11 \
    -Wall -Wextra -Werror \
    -framework Carbon \
    ${repo_dir}/platforms/macos/Tools/register_input_source.c \
    -o ${register_tool}
fi

new_id=$(bundle_install_id ${source_app})
new_stored_app=$(store_bundle ${source_app} ${new_id})
current_id=$(manifest_value currentId)
previous_id=$(manifest_value previousId)

if [[ -d ${destination_app} ]]; then
  verify_bundle ${destination_app}
  active_id=$(bundle_install_id ${destination_app})
  store_bundle ${destination_app} ${active_id} >/dev/null
  current_id=${active_id}
fi

if [[ ${current_id} != ${new_id} ]]; then
  previous_id=${current_id}
fi

deployment_stage=$(mktemp -d ${destination_dir}/.WireType-install.XXXXXX)
ditto ${new_stored_app} ${deployment_stage}/WireType.app
chmod -R u+w ${deployment_stage}/WireType.app
verify_bundle ${deployment_stage}/WireType.app

if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 && ${WIRETYPE_SKIP_PROCESS_CONTROL:-0} != 1 ]]; then
  pkill -x WireType 2>/dev/null || true
fi
if [[ -d ${destination_app} ]]; then
  displaced_app=${destination_dir}/.WireType-displaced-${$}.app
  mv ${destination_app} ${displaced_app}
fi

if ! mv ${deployment_stage}/WireType.app ${destination_app}; then
  [[ -z ${displaced_app} || ! -d ${displaced_app} ]] || mv ${displaced_app} ${destination_app}
  exit 1
fi
rm -rf ${deployment_stage}
deployment_stage=""

if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 ]] && ! ${register_tool} \
    ${destination_app} \
    com.k0ngk0ng.inputmethod.WireType.Hans \
    enable
then
  failed_app=${product_dir}/failed-install-${new_id}-${$}.app-failed
  mv ${destination_app} ${failed_app}
  if [[ -n ${displaced_app} && -d ${displaced_app} ]]; then
    mv ${displaced_app} ${destination_app}
    if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 ]]; then
      ${register_tool} \
        ${destination_app} \
        com.k0ngk0ng.inputmethod.WireType.Hans \
        enable || true
    fi
  fi
  echo "Installation failed; the previous app was restored. Failed bundle: ${failed_app}" >&2
  exit 1
fi

[[ -z ${displaced_app} || ! -d ${displaced_app} ]] || rm -rf ${displaced_app}
write_manifest "${new_id}" "${previous_id}"
if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 ]]; then
  ${lsregister} -f ${destination_app}
fi

if [[ ${WIRETYPE_SKIP_OPEN:-0} != 1 ]]; then
  open ${destination_app}
fi

echo "WireType ${new_id} installed at ${destination_app}"
if [[ -n ${previous_id} ]]; then
  echo "Previous immutable version retained as ${previous_id}; run rollback.sh to restore it."
fi
echo "Enable it in System Settings > Keyboard > Text Input > Edit."
echo "Then select WireType once from the menu bar; Control-Space chooses the previous input source."
echo "If WireType is dimmed in the input menu, log out and back in once; do not repeatedly enable or remove it."
