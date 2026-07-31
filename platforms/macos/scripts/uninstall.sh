#!/bin/zsh
set -euo pipefail

remove_user_data=0
purge_app_history=0
for argument in "$@"; do
  case ${argument} in
    --remove-user-data) remove_user_data=1 ;;
    --purge-app-history) purge_app_history=1 ;;
    *) echo "Unknown option: ${argument}" >&2; exit 64 ;;
  esac
done

script_dir=${0:A:h}
repo_dir=${script_dir:h:h:h}
input_method=${HOME}/Library/Input\ Methods/WireType.app
product_dir=${HOME}/Library/Application\ Support/WireType
trash_dir=${WIRETYPE_TRASH_DIR:-${HOME}/.Trash}
timestamp=$(date +%Y%m%d-%H%M%S)
register_tool=${repo_dir}/target/macos/wiretype-register

mkdir -p ${trash_dir}
if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 ]]; then
  pkill -x WireType 2>/dev/null || true
fi
if [[ -d ${input_method} ]]; then
  if [[ ${WIRETYPE_SKIP_PLATFORM_REGISTRATION:-0} != 1 && -x ${register_tool} ]]; then
    ${register_tool} \
      ${input_method} \
      com.k0ngk0ng.inputmethod.WireType.Hans \
      disable || true
  fi
  trash_target=${trash_dir}/WireType-InputMethod-${timestamp}.app
  mv ${input_method} ${trash_target}
  echo "Moved WireType app to ${trash_target}"
else
  echo "WireType is not installed for this user."
fi

if (( remove_user_data )); then
  if [[ -d ${product_dir} ]]; then
    chmod -R u+w ${product_dir} 2>/dev/null || true
    data_target=${trash_dir}/WireType-Application-Support-${timestamp}
    mv ${product_dir} ${data_target}
    echo "Moved all WireType personal data and version history to ${data_target}"
  fi
elif (( purge_app_history )); then
  history_target=${trash_dir}/WireType-App-History-${timestamp}
  mkdir -p ${history_target}
  if [[ -d ${product_dir}/app-versions ]]; then
    chmod -R u+w ${product_dir}/app-versions 2>/dev/null || true
    mv ${product_dir}/app-versions ${history_target}/
  fi
  if [[ -f ${product_dir}/app-install.plist ]]; then
    mv ${product_dir}/app-install.plist ${history_target}/
  fi
  echo "Moved WireType app version history to ${history_target}; user settings and dictionary were preserved."
else
  echo "User settings, dictionary, learning data, and rollback history were preserved."
fi
