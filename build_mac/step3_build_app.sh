#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=config.sh
source "$SCRIPT_DIR/config.sh"

echo "========================================================"
echo "  Step 3: 编译前端、Rust Daemon 并组装 LanMesh.app"
echo "========================================================"
echo ""

if [ ! -f "$ROOT_DIR/build-mac.sh" ]; then
    echo "[ERROR] 未找到根目录下的 build-mac.sh：$ROOT_DIR/build-mac.sh"
    exit 1
fi

bash "$ROOT_DIR/build-mac.sh" --arch "$ARCH_NAME" --edition "$EDITION" --no-pause

if [ ! -d "$APP_PATH" ]; then
    echo "[ERROR] 构建完成后未找到 App：$APP_PATH"
    exit 1
fi

if [ ! -x "$APP_PATH/Contents/MacOS/lan-mesh-daemon" ]; then
    echo "[ERROR] 未在 App 内找到可执行的核心守护进程：$APP_PATH/Contents/MacOS/lan-mesh-daemon"
    exit 1
fi

echo ""
echo "[OK] 编译与组装完成！"
echo "  目标架构: $ARCH_NAME ($EDITION)"
echo "  App 路径: $APP_PATH"
echo "下一步请执行：LANMESH_ARCH=$ARCH_NAME LANMESH_EDITION=$EDITION ./build_mac/step4_sign_app.sh"
