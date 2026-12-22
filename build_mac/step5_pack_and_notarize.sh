#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=config.sh
source "$SCRIPT_DIR/config.sh"

echo "========================================================"
echo "  Step 5: 打包 DMG、签名、提交苹果公证并装订票据"
echo "========================================================"
echo ""

if [[ "$SIGN_IDENTITY" == *"你的"* ]] || [ -z "$SIGN_IDENTITY" ]; then
    echo "[ERROR] 请先在 build_mac/config_local.sh 中填写正确的 SIGN_IDENTITY！"
    exit 1
fi

if [ -z "$NOTARY_PROFILE" ]; then
    echo "[ERROR] NOTARY_PROFILE 不能为空！"
    exit 1
fi

if [ ! -d "$APP_PATH" ]; then
    echo "[ERROR] 未找到 $APP_PATH，请先执行 step3 和 step4！"
    exit 1
fi

STAGING_DIR="$(mktemp -d "${TMPDIR:-/tmp}/lanmesh-dmg-staging.XXXXXX")"
cleanup() {
    rm -rf "$STAGING_DIR"
}
trap cleanup EXIT

echo "[1/4] 准备 DMG 目录（LanMesh.app + Applications 快捷方式）..."
cp -R "$APP_PATH" "$STAGING_DIR/LanMesh.app"
ln -s /Applications "$STAGING_DIR/Applications"

mkdir -p "$(dirname "$DMG_PATH")"
rm -f "$DMG_PATH"

echo "[2/4] 生成 DMG 安装包：$DMG_PATH"
hdiutil create -volname "LanMesh" -srcfolder "$STAGING_DIR" -ov -format UDZO "$DMG_PATH"

echo "[3/4] 对 DMG 进行代码签名..."
codesign --force --timestamp --sign "$SIGN_IDENTITY" "$DMG_PATH"

echo "[4/4] 提交苹果服务器公证（通常需要 1~5 分钟，请耐心等待）..."
echo "提示：若公证失败，可用以下命令查看详细原因："
echo "  xcrun notarytool log <SubmissionID> --keychain-profile \"$NOTARY_PROFILE\""
echo ""
xcrun notarytool submit "$DMG_PATH" --keychain-profile "$NOTARY_PROFILE" --wait

echo "正在将公证票据装订 (Staple) 到 DMG..."
xcrun stapler staple "$DMG_PATH"

echo ""
echo "[OK] DMG 打包、公证与装订全部完成！"
echo "  DMG 路径: $DMG_PATH"
echo "下一步请执行：LANMESH_ARCH=$ARCH_NAME LANMESH_EDITION=$EDITION ./build_mac/step6_verify.sh"
