#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

RELEASE_DIR="${REPO_DIR}/release"
STAMP="$(date +%Y%m%d_%H%M%S)"
STAGING_DIR="${REPO_DIR}/release_staging_${STAMP}"
DMG_STAGING="${STAGING_DIR}/dmg_root"
ZIP_STAGING="${STAGING_DIR}/zip_root/DarioTiGang-mac-universal"

APP_NAME="达里奥提肛小助手.app"
BIN_NAME="dario-tigang"
DMG_VOL_NAME="达里奥提肛小助手"
DMG_PATH="${RELEASE_DIR}/DarioTiGang-mac-universal.dmg"
ZIP_PATH="${RELEASE_DIR}/DarioTiGang-mac-universal.zip"
RELEASE_APP="${RELEASE_DIR}/${APP_NAME}"

export MACOSX_DEPLOYMENT_TARGET="11.0"
CARGO_HOME_DIR="${CARGO_HOME:-${HOME}/.cargo}"
RUSTUP_HOME_DIR="${RUSTUP_HOME:-${HOME}/.rustup}"

# Remap all local filesystem paths so zero username/home paths leak into the binary.
# rustc evaluates --remap-path-prefix from last to first (last match wins).
REMAP_FLAGS=""
REMAP_FLAGS+=" --remap-path-prefix=/Users=/build"
REMAP_FLAGS+=" --remap-path-prefix=${HOME}=/build"
REMAP_FLAGS+=" --remap-path-prefix=${CARGO_HOME_DIR}=/cargo"
REMAP_FLAGS+=" --remap-path-prefix=${RUSTUP_HOME_DIR}=/rustup"
REMAP_FLAGS+=" --remap-path-prefix=${REPO_DIR}=/src"
export RUSTFLAGS="${REMAP_FLAGS} ${RUSTFLAGS:-}"

C_PREFIX_FLAGS="-ffile-prefix-map=${HOME}=/build -fdebug-prefix-map=${HOME}=/build -ffile-prefix-map=${REPO_DIR}=/src -fdebug-prefix-map=${REPO_DIR}=/src"
export CFLAGS="${C_PREFIX_FLAGS} ${CFLAGS:-}"
export CXXFLAGS="${C_PREFIX_FLAGS} ${CXXFLAGS:-}"
export OBJCFLAGS="${C_PREFIX_FLAGS} ${OBJCFLAGS:-}"

cd "${REPO_DIR}"

echo "==> Checking Rust targets..."
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    if ! rustup target list --installed | grep -qx "${target}"; then
        echo "Error: Rust target ${target} is not installed. Run: rustup target add ${target}" >&2
        exit 1
    fi
done

echo "==> Building release binary for aarch64-apple-darwin (MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET})..."
cargo build --release --target aarch64-apple-darwin

echo "==> Building release binary for x86_64-apple-darwin (MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET})..."
cargo build --release --target x86_64-apple-darwin

ARM64_BIN="${REPO_DIR}/target/aarch64-apple-darwin/release/${BIN_NAME}"
X86_64_BIN="${REPO_DIR}/target/x86_64-apple-darwin/release/${BIN_NAME}"

if [[ ! -x "${ARM64_BIN}" || ! -x "${X86_64_BIN}" ]]; then
    echo "Error: Missing compiled architecture binary." >&2
    exit 1
fi

echo "==> Creating Universal Binary in ${STAGING_DIR}..."
mkdir -p "${STAGING_DIR}" "${DMG_STAGING}" "${ZIP_STAGING}" "${RELEASE_DIR}"

UNIVERSAL_BIN="${STAGING_DIR}/${BIN_NAME}-universal"
lipo -create -output "${UNIVERSAL_BIN}" "${ARM64_BIN}" "${X86_64_BIN}"
strip -x "${UNIVERSAL_BIN}"

echo "==> Verifying Universal Binary architectures..."
LIPO_OUT="$(lipo -info "${UNIVERSAL_BIN}")"
echo "  ${LIPO_OUT}"
if [[ "${LIPO_OUT}" != *"x86_64"* || "${LIPO_OUT}" != *"arm64"* ]]; then
    echo "Error: Universal binary missing expected architecture slice." >&2
    exit 1
fi

echo "==> Assembling ${APP_NAME}..."
STAGED_APP="${DMG_STAGING}/${APP_NAME}"
mkdir -p "${STAGED_APP}/Contents/MacOS" "${STAGED_APP}/Contents/Resources"

cp "${REPO_DIR}/macos/Info.plist" "${STAGED_APP}/Contents/Info.plist"
cp "${UNIVERSAL_BIN}" "${STAGED_APP}/Contents/MacOS/${BIN_NAME}"
chmod 755 "${STAGED_APP}/Contents/MacOS/${BIN_NAME}"

REQUIRED_ICONS=(
    "AppIcon.icns"
    "AppIcon-dario.icns"
    "AppIcon-dario.png"
    "AppIcon-altman.icns"
    "AppIcon-altman.png"
)
for icon_file in "${REQUIRED_ICONS[@]}"; do
    src_icon="${REPO_DIR}/macos/${icon_file}"
    if [[ ! -f "${src_icon}" ]]; then
        echo "Error: Required icon asset missing: ${src_icon}" >&2
        exit 1
    fi
    cp "${src_icon}" "${STAGED_APP}/Contents/Resources/${icon_file}"
done

# Strip any local filesystem extended attributes before signing
xattr -cr "${STAGED_APP}"

CODESIGN_IDENTITY="${CODESIGN_IDENTITY:--}"
echo "==> Signing ${STAGED_APP} with identity: ${CODESIGN_IDENTITY}..."
if [[ "${CODESIGN_IDENTITY}" == "-" ]]; then
    codesign --force --deep --sign - "${STAGED_APP}"
else
    codesign --force --deep --options runtime --timestamp --sign "${CODESIGN_IDENTITY}" "${STAGED_APP}"
fi

echo "==> Verifying code signature..."
codesign --verify --deep --strict --verbose=2 "${STAGED_APP}"

echo "==> Writing 首次打开说明.txt..."
README_FILE="${DMG_STAGING}/首次打开说明.txt"
cat <<'EOF' > "${README_FILE}"
达里奥提肛小助手（DarioTiGang）macOS 通用版（Apple Silicon + Intel，macOS 11.0+）首次打开说明

1. 安装方法
   将「达里奥提肛小助手.app」拖入「Applications（应用程序）」文件夹即可完成安装。

2. 首次打开若提示「无法验证开发者」或「已损坏」
   由于经微信、浏览器或网盘下载到其他 Mac 时，macOS 会为应用附加隔离属性，可任选以下方式放行：
   - 方法一：在「系统设置 → 隐私与安全性」底部点击「仍要打开」；
   - 方法二：打开「终端」执行以下命令后再打开应用：
     xattr -cr /Applications/达里奥提肛小助手.app

3. 使用说明
   - 全局快捷键：⌥⇧T（Option + Shift + T），随时开始或停止一组提肛训练。
   - 点击顶部菜单栏图标支持：开启演示模式 / 切换北美御三家 AI 皮肤 / 切换毛绒 App 图标 / 开启 AI 运行联动 / 导出透明 GIF。
EOF

echo "==> Creating Applications symlink in DMG staging..."
ln -s /Applications "${DMG_STAGING}/Applications"

echo "==> Copying signed ${APP_NAME} to ${RELEASE_APP}..."
ditto "${STAGED_APP}" "${RELEASE_APP}"
codesign --verify --deep --strict --verbose=2 "${RELEASE_APP}"

echo "==> Creating DMG at ${DMG_PATH}..."
hdiutil create -volname "${DMG_VOL_NAME}" -srcfolder "${DMG_STAGING}" -ov -format UDZO "${DMG_PATH}"

echo "==> Creating ZIP at ${ZIP_PATH}..."
ditto "${STAGED_APP}" "${ZIP_STAGING}/${APP_NAME}"
cp "${README_FILE}" "${ZIP_STAGING}/首次打开说明.txt"
ditto -c -k --sequesterRsrc --keepParent "${ZIP_STAGING}" "${ZIP_PATH}"

echo "==> Release build complete!"
echo "  App: ${RELEASE_APP}"
echo "  DMG: ${DMG_PATH}"
echo "  ZIP: ${ZIP_PATH}"
echo "  Staging dir: ${STAGING_DIR}"
