#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=config.sh
source "$SCRIPT_DIR/config.sh"

echo "========================================================"
echo "  Step 2: 写入苹果公证凭证（每台 Mac 只需执行一次）"
echo "========================================================"
echo ""

if [[ "$APPLE_ID" == *"你的"* ]] || [ -z "$APPLE_ID" ]; then
    echo "[ERROR] 请先在 build_mac/config_local.sh 中填写 APPLE_ID！"
    exit 1
fi

if [[ "$TEAM_ID" == *"你的"* ]] || [ -z "$TEAM_ID" ]; then
    echo "[ERROR] 请先在 build_mac/config_local.sh 中填写 TEAM_ID！"
    exit 1
fi

APP_PASSWORD="${APPLE_APP_PASSWORD:-}"
if [ -z "$APP_PASSWORD" ]; then
    echo "使用账号：$APPLE_ID (Team ID: $TEAM_ID)"
    echo "提示：App 专用密码需在 https://appleid.apple.com 生成（格式类似 xxxx-xxxx-xxxx-xxxx）"
    read -s -r -p "请输入 Apple App 专用密码（输入时不会显示）: " APP_PASSWORD
    echo ""
fi

if [ -z "$APP_PASSWORD" ]; then
    echo "[ERROR] 密码不能为空！"
    exit 1
fi

echo "正在将凭证保存到钥匙串配置 \"$NOTARY_PROFILE\"..."
xcrun notarytool store-credentials "$NOTARY_PROFILE" \
    --apple-id "$APPLE_ID" \
    --team-id "$TEAM_ID" \
    --password "$APP_PASSWORD"

echo ""
echo "[OK] 公证凭证保存成功！"
echo "下一步请执行：./build_mac/step3_build_app.sh"
