#!/bin/zsh
set -euo pipefail

script_dir=${0:A:h}
platform_dir=${script_dir:h}
repo_dir=${platform_dir:h:h}
app_dir=${repo_dir}/dist/macos/WireType.app
contents_dir=${app_dir}/Contents
macos_dir=${contents_dir}/MacOS
frameworks_dir=${contents_dir}/Frameworks
resources_dir=${contents_dir}/Resources
build_dir=${repo_dir}/target/macos
sdk_path=$(xcrun --sdk macosx --show-sdk-path)
signing_identity=${WIRETYPE_SIGN_IDENTITY:--}
typeset -a codesign_options
codesign_options=(--force --sign ${signing_identity})
if [[ ${WIRETYPE_HARDENED_RUNTIME:-0} == 1 ]]; then
  if [[ ${signing_identity} == - ]]; then
    echo "WIRETYPE_HARDENED_RUNTIME=1 requires a real signing identity" >&2
    exit 1
  fi
  codesign_options+=(--options runtime --timestamp)
else
  codesign_options+=(--timestamp=none)
fi
typeset -a build_archs
if [[ -n ${WIRETYPE_MACOS_ARCHS:-} ]]; then
  build_archs=(${=WIRETYPE_MACOS_ARCHS})
else
  build_archs=(arm64 x86_64)
fi

make -C ${repo_dir} ensure-runtime-dictionary

mkdir -p ${build_dir} ${macos_dir} ${frameworks_dir} ${resources_dir}
rm -f ${macos_dir}/WireType ${frameworks_dir}/libwiretype_ffi.dylib

typeset -a swift_binaries ffi_libraries
for architecture in ${build_archs}; do
  case ${architecture} in
    arm64)
      rust_target=aarch64-apple-darwin
      swift_target=arm64-apple-macosx13.0
      ;;
    x86_64)
      rust_target=x86_64-apple-darwin
      swift_target=x86_64-apple-macosx13.0
      ;;
    *)
      echo "unsupported macOS architecture: ${architecture}" >&2
      exit 1
      ;;
  esac
  if ! rustup target list --installed | grep -qx ${rust_target}; then
    echo "missing Rust target ${rust_target}; run: rustup target add ${rust_target}" >&2
    exit 1
  fi

  cargo build \
    --release \
    --target ${rust_target} \
    -p wiretype-ffi \
    --manifest-path ${repo_dir}/Cargo.toml

  architecture_dir=${build_dir}/${architecture}
  mkdir -p ${architecture_dir}
  architecture_ffi=${architecture_dir}/libwiretype_ffi.dylib
  architecture_app=${architecture_dir}/WireType
  cp ${repo_dir}/target/${rust_target}/release/libwiretype_ffi.dylib ${architecture_ffi}
  install_name_tool -id @rpath/libwiretype_ffi.dylib ${architecture_ffi}

  swiftc \
    -O \
    -whole-module-optimization \
    -target ${swift_target} \
    -sdk ${sdk_path} \
    -import-objc-header ${repo_dir}/crates/wiretype-ffi/include/wiretype.h \
    -framework AppKit \
    -framework Carbon \
    -framework InputMethodKit \
    -L ${architecture_dir} \
    -lwiretype_ffi \
    -Xlinker -rpath \
    -Xlinker @executable_path/../Frameworks \
    ${platform_dir}/Sources/WireType/*.swift \
    -o ${architecture_app}

  swift_binaries+=(${architecture_app})
  ffi_libraries+=(${architecture_ffi})
done

if (( ${#build_archs} == 1 )); then
  cp ${swift_binaries[1]} ${macos_dir}/WireType
  cp ${ffi_libraries[1]} ${frameworks_dir}/libwiretype_ffi.dylib
else
  lipo -create ${swift_binaries} -output ${macos_dir}/WireType
  lipo -create ${ffi_libraries} -output ${frameworks_dir}/libwiretype_ffi.dylib
fi
lipo ${macos_dir}/WireType -verify_arch ${build_archs}
lipo ${frameworks_dir}/libwiretype_ffi.dylib -verify_arch ${build_archs}

clang \
  -std=c11 \
  -Wall -Wextra -Werror \
  -framework Carbon \
  ${platform_dir}/Tools/register_input_source.c \
  -o ${build_dir}/wiretype-register

cp ${repo_dir}/data/wiretype-v1.wtd ${resources_dir}/
cp ${platform_dir}/Resources/Info.plist ${contents_dir}/Info.plist
ditto ${platform_dir}/Resources/en.lproj ${resources_dir}/en.lproj
ditto ${platform_dir}/Resources/zh-Hans.lproj ${resources_dir}/zh-Hans.lproj
codesign ${codesign_options} ${frameworks_dir}/libwiretype_ffi.dylib
codesign ${codesign_options} ${app_dir}
codesign --verify --deep --strict --verbose=2 ${app_dir}
plutil -lint ${contents_dir}/Info.plist

echo ${app_dir}
