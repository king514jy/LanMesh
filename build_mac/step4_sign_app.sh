#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=config.sh
source "$SCRIPT_DIR/config.sh"

echo "========================================================"
echo "  Step 4: 由内向外签名 LanMesh.app（Hardened Runtime）"
echo "========================================================"
echo ""

if [[ "$SIGN_IDENTITY" == *"你的"* ]] || [ -z "$SIGN_IDENTITY" ]; then
    echo "[ERROR] 请先在 build_mac/config_local.sh 中填写正确的 SIGN_IDENTITY！"
    exit 1
fi

if [ ! -d "$APP_PATH" ]; then
    echo "[ERROR] 未找到 $APP_PATH，请先执行 ./build_mac/step3_build_app.sh"
    exit 1
fi

echo "[1/4] 清理扩展隔离属性 (xattr -cr)..."
xattr -cr "$APP_PATH"

echo "[2/4] 签名内置 lan-mesh-daemon..."
if [ -f "$APP_PATH/Contents/MacOS/lan-mesh-daemon" ]; then
    codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" \
        "$APP_PATH/Contents/MacOS/lan-mesh-daemon"
fi

echo "[3/4] 扫描并签名 Frameworks / Resources 内的 Mach-O 二进制与动态库..."
for sub_dir in "$APP_PATH/Contents/Frameworks" "$APP_PATH/Contents/Resources"; do
    if [ -d "$sub_dir" ]; then
        while IFS= read -r -d '' file_path; do
            if file -b "$file_path" | grep -q "Mach-O"; then
                echo "  Signing: ${file_path#"$APP_PATH"/}"
                codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$file_path"
            fi
        done < <(find "$sub_dir" -type f -print0)
    fi
done

if [ -d "$APP_PATH/Contents/Resources" ]; then
    while IFS= read -r -d '' nested_app; do
        echo "  Signing nested bundle: ${nested_app#"$APP_PATH"/}"
        codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$nested_app"
    done < <(find "$APP_PATH/Contents/Resources" -type d -name "*.app" -print0)
fi

echo "[4/4] 签名 LanMesh.app 本体并校验..."
codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP_PATH"
codesign --verify --deep --strict --verbose=2 "$APP_PATH"

echo ""
echo "[OK] LanMesh.app 签名并通过严格校验！"
echo "下一步请执行：LANMESH_ARCH=$ARCH_NAME LANMESH_EDITION=$EDITION ./build_mac/step5_pack_and_notarize.sh"
