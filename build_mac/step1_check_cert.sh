#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "========================================================"
echo "  Step 1: 查看本机可用的代码签名证书"
echo "========================================================"
echo ""

security find-identity -v -p codesigning || true

echo ""
echo "========================================================"
echo "  接下来请按以下提示操作："
echo "========================================================"
echo "1. 在上方输出中找到这一行："
echo "   \"Developer ID Application: 你的名字 (XXXXXXXXXX)\""
echo "   ⚠️ 注意：如果只有 \"Apple Development\"，它是调试证书，"
echo "   打包发给别人的 Mac 依然会报拦截，必须用 Developer ID Application。"
echo ""
echo "2. 打开配置文件（首次运行打包脚本会自动生成，不提交 Git）："
echo "   $SCRIPT_DIR/config_local.sh"
echo "   把上面双引号里的完整证书名复制到 SIGN_IDENTITY，"
echo "   把括号里的 10 位 ID 复制到 TEAM_ID，并填好 APPLE_ID。"
echo ""
echo "3. 登录 https://appleid.apple.com -> 登录与安全 -> App 专用密码，"
echo "   生成一个专用密码备用，然后执行下一步："
echo "   ./build_mac/step2_setup_notary.sh"
echo ""
