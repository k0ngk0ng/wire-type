#!/bin/zsh
set -euo pipefail

script_dir=${0:A:h}
repo_dir=${script_dir:h:h:h}
app_dir=${repo_dir}/dist/macos/WireType.app
release_dir=${repo_dir}/dist/macos/releases

if [[ -z ${WIRETYPE_SIGN_IDENTITY:-} || ${WIRETYPE_SIGN_IDENTITY} == - ]]; then
  echo "Set WIRETYPE_SIGN_IDENTITY to a Developer ID Application certificate SHA-1." >&2
  exit 1
fi
if [[ -z ${WIRETYPE_NOTARY_PROFILE:-} ]]; then
  echo "Set WIRETYPE_NOTARY_PROFILE to a notarytool keychain profile." >&2
  exit 1
fi
identity_line=$(security find-identity -v -p codesigning | rg ${WIRETYPE_SIGN_IDENTITY} || true)
if [[ ${identity_line} != *"Developer ID Application"* ]]; then
  echo "WIRETYPE_SIGN_IDENTITY is not an available Developer ID Application identity." >&2
  exit 1
fi

export WIRETYPE_HARDENED_RUNTIME=1
export WIRETYPE_MACOS_ARCHS="arm64 x86_64"
${script_dir}/build.sh

codesign --verify --deep --strict --verbose=2 ${app_dir}
version=$(plutil -extract CFBundleShortVersionString raw -o - ${app_dir}/Contents/Info.plist)
build=$(plutil -extract CFBundleVersion raw -o - ${app_dir}/Contents/Info.plist)
archive_name=WireType-${version}-${build}-macOS-universal.zip
archive_path=${release_dir}/${archive_name}
mkdir -p ${release_dir}

ditto -c -k --sequesterRsrc --keepParent ${app_dir} ${archive_path}
xcrun notarytool submit ${archive_path} \
  --keychain-profile ${WIRETYPE_NOTARY_PROFILE} \
  --wait
xcrun stapler staple ${app_dir}
xcrun stapler validate ${app_dir}
rm -f ${archive_path}
ditto -c -k --sequesterRsrc --keepParent ${app_dir} ${archive_path}

spctl --assess --type execute --verbose=2 ${app_dir}
(
  cd ${release_dir}
  shasum -a 256 ${archive_name} > SHA256SUMS.txt
)
echo ${archive_path}
