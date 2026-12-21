#!/usr/bin/env bash
# ==============================================================================
# LanMesh macOS 签名与公证配置（只需填写上方 3 个变量）
# ==============================================================================

# 1. 从 step1_check_cert.sh 输出中复制完整证书名（必须是 Developer ID Application）
SIGN_IDENTITY="Developer ID Application: 你的名字 (你的10位TeamID)"

# 2. 证书括号里的 10 位 Team ID（例如 A1B2C3D4E5）
TEAM_ID="你的10位TeamID"

# 3. 你的 Apple 开发者账号邮箱
APPLE_ID="你的AppleID邮箱"

# 4. 存在本机钥匙串里的公证配置名称（一般不用改）
NOTARY_PROFILE="lanmesh-notary"

# ==============================================================================
# 以下路径与版本会自动推导，无需修改；若存在 config.local.sh 会自动覆盖上方配置
# ==============================================================================
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

if [ -f "$SCRIPT_DIR/config.local.sh" ]; then
    # shellcheck source=/dev/null
    source "$SCRIPT_DIR/config.local.sh"
fi

APP_VERSION="1.0.0"
if [ -f "$ROOT_DIR/version.json" ]; then
    EXTRACTED_VER="$(grep -o '"version"[[:space:]]*:[[:space:]]*"[^"]*"' "$ROOT_DIR/version.json" | head -n 1 | cut -d'"' -f4 || true)"
    if [ -n "$EXTRACTED_VER" ]; then
        APP_VERSION="$EXTRACTED_VER"
    fi
fi

ARCH_RAW="${LANMESH_ARCH:-$(uname -m || echo arm64)}"
case "$ARCH_RAW" in
    arm64|aarch64) ARCH_NAME="arm64" ;;
    x86_64|x64|intel|amd64) ARCH_NAME="x86_64" ;;
    *)
        echo "[ERROR] Invalid LANMESH_ARCH '$ARCH_RAW'. Expected: arm64 | x86_64 (or intel)" >&2
        exit 1
        ;;
esac
EDITION="${LANMESH_EDITION:-lite}"
DIST_DIR="$ROOT_DIR/dist/${EDITION}/mac-${ARCH_NAME}"
APP_PATH="$DIST_DIR/LanMesh.app"
DMG_PATH="$ROOT_DIR/dist/${EDITION}/LanMesh-${APP_VERSION}-${ARCH_NAME}-${EDITION}-notarized.dmg"
