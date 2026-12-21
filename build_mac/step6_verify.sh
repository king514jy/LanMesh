#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=config.sh
source "$SCRIPT_DIR/config.sh"

echo "========================================================"
echo "  Step 6: 最终验收（模拟其他用户的 Mac Gatekeeper 检查）"
echo "========================================================"
echo ""

if [ ! -d "$APP_PATH" ]; then
    echo "[ERROR] 未找到 App：$APP_PATH"
    exit 1
fi

if [ ! -f "$DMG_PATH" ]; then
    echo "[ERROR] 未找到公证 DMG：$DMG_PATH"
    exit 1
fi

echo "[1/4] 校验 App 签名完整性..."
codesign --verify --deep --strict --verbose=2 "$APP_PATH"
echo ""

echo "[2/4] 检查 App 本体的 Gatekeeper 评估（注：票据装订在 DMG 上，此处仅作参考）..."
spctl -a -t exec -vvv "$APP_PATH" || true
echo ""

echo "[3/4] 校验 DMG 离线公证票据..."
xcrun stapler validate "$DMG_PATH"
echo ""

echo "[4/4] 校验 DMG 的 Gatekeeper 分发评估（关键指标）..."
spctl -a -t open --context context:primary-signature -vv "$DMG_PATH"
echo ""

echo "========================================================"
echo "  验收完成！若上方显示 accepted / source=Notarized Developer ID，"
echo "  即表示任意其他 Mac 下载此 DMG 后均可直接双击打开。"
echo "  最终分发文件：$(du -h "$DMG_PATH" | awk '{print $2 " (" $1 ")"}')"
echo "========================================================"
