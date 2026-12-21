#!/usr/bin/env bash
# ==============================================================================
# LanMesh - Tauri v2 自动更新 Manifest 生成脚本 (生成 dist/latest.json)
# ==============================================================================
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
DIST_DIR="${1:-$ROOT_DIR/dist}"
BASE_URL="${2:-}"
NOTES="${3:-LanMesh 最新版本发布与体验优化}"

CURRENT_VER="1.0.0"
if [ -f "$ROOT_DIR/version.json" ]; then
    CURRENT_VER=$(grep -o '"version"[[:space:]]*:[[:space:]]*"[^"]*"' "$ROOT_DIR/version.json" | cut -d'"' -f4 || echo "1.0.0")
fi

if [ -z "$BASE_URL" ] && [ -f "$ROOT_DIR/pack-config.json" ]; then
    ENDPOINT=$(grep -o '"endpoint"[[:space:]]*:[[:space:]]*"[^"]*"' "$ROOT_DIR/pack-config.json" | cut -d'"' -f4 || echo "")
    if [ -n "$ENDPOINT" ]; then
        BASE_URL="${ENDPOINT%/*}"
    fi
fi

if [ -z "$BASE_URL" ]; then
    BASE_URL="https://assets.quantumcatt.com/releases"
fi

PUB_DATE=$(date -u +"%Y-%m-%dT%H:%M:%SZ")
mkdir -p "$DIST_DIR"

echo "================================================================"
echo "       LanMesh - 生成 Tauri 自动更新清单 (latest.json)          "
echo "================================================================"
echo "当前版本: $CURRENT_VER"
echo "分发基址: $BASE_URL"

WIN_SETUP_FILE=$(find "$DIST_DIR" -maxdepth 1 -name "LanMesh-Setup-$CURRENT_VER.exe" -print -quit 2>/dev/null || true)
WIN_SIG=""
if [ -n "$WIN_SETUP_FILE" ] && [ -f "${WIN_SETUP_FILE}.sig" ]; then
    WIN_SIG=$(cat "${WIN_SETUP_FILE}.sig" | tr -d '\r\n')
fi

MAC_ARM_FILE=$(find "$DIST_DIR" -maxdepth 1 -name "*${CURRENT_VER}*aarch64*.tar.gz" -print -quit 2>/dev/null || true)
MAC_ARM_SIG=""
if [ -n "$MAC_ARM_FILE" ] && [ -f "${MAC_ARM_FILE}.sig" ]; then
    MAC_ARM_SIG=$(cat "${MAC_ARM_FILE}.sig" | tr -d '\r\n')
fi

MAC_INTEL_FILE=$(find "$DIST_DIR" -maxdepth 1 -name "*${CURRENT_VER}*x86_64*.tar.gz" -print -quit 2>/dev/null || true)
MAC_INTEL_SIG=""
if [ -n "$MAC_INTEL_FILE" ] && [ -f "${MAC_INTEL_FILE}.sig" ]; then
    MAC_INTEL_SIG=$(cat "${MAC_INTEL_FILE}.sig" | tr -d '\r\n')
fi

cat <<EOF > "$DIST_DIR/latest.json"
{
  "version": "$CURRENT_VER",
  "notes": "$NOTES",
  "pub_date": "$PUB_DATE",
  "platforms": {
EOF

FIRST=1
if [ -n "$WIN_SETUP_FILE" ]; then
    WIN_BASE=$(basename "$WIN_SETUP_FILE")
    cat <<EOF >> "$DIST_DIR/latest.json"
    "windows-x86_64": {
      "signature": "$WIN_SIG",
      "url": "$BASE_URL/$WIN_BASE"
    }
EOF
    FIRST=0
fi

if [ -n "$MAC_ARM_FILE" ]; then
    if [ "$FIRST" -eq 0 ]; then echo "    ," >> "$DIST_DIR/latest.json"; fi
    MAC_ARM_BASE=$(basename "$MAC_ARM_FILE")
    cat <<EOF >> "$DIST_DIR/latest.json"
    "darwin-aarch64": {
      "signature": "$MAC_ARM_SIG",
      "url": "$BASE_URL/$MAC_ARM_BASE"
    }
EOF
    FIRST=0
fi

if [ -n "$MAC_INTEL_FILE" ]; then
    if [ "$FIRST" -eq 0 ]; then echo "    ," >> "$DIST_DIR/latest.json"; fi
    MAC_INTEL_BASE=$(basename "$MAC_INTEL_FILE")
    cat <<EOF >> "$DIST_DIR/latest.json"
    "darwin-x86_64": {
      "signature": "$MAC_INTEL_SIG",
      "url": "$BASE_URL/$MAC_INTEL_BASE"
    }
EOF
fi

cat <<EOF >> "$DIST_DIR/latest.json"
  }
}
EOF

echo ""
echo "[OK] 最新版本清单生成成功: $DIST_DIR/latest.json"
