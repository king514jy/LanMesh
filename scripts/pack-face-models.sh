#!/usr/bin/env bash
# ==============================================================================
# LanMesh - 独立人脸识别组件打包脚本 (生成 face-models.zip 供分发上传)
# ==============================================================================
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
MODELS_FACE_DIR="$ROOT_DIR/models/face"
OUTPUT_DIR="${1:-$ROOT_DIR/dist}"

if [ ! -d "$MODELS_FACE_DIR" ]; then
    echo "[ERROR] 未找到本地人脸模型目录: $MODELS_FACE_DIR" >&2
    exit 1
fi

if [ ! -f "$MODELS_FACE_DIR/det_10g.onnx" ] || [ ! -f "$MODELS_FACE_DIR/w600k_r50.onnx" ]; then
    echo "[ERROR] 缺少核心模型文件 det_10g.onnx 或 w600k_r50.onnx!" >&2
    exit 1
fi

mkdir -p "$OUTPUT_DIR"
ZIP_PATH="$OUTPUT_DIR/face-models.zip"
rm -f "$ZIP_PATH"

echo "================================================================"
echo "       LanMesh - 正在压缩独立人脸识别组件包 (face-models.zip)   "
echo "================================================================"
echo "源目录: $MODELS_FACE_DIR"
echo "目标包: $ZIP_PATH"

(cd "$MODELS_FACE_DIR" && zip -q -r "$ZIP_PATH" .)

echo ""
echo "[OK] 人脸识别组件包压缩完成: $ZIP_PATH"
echo "后续分发说明:"
echo "  1. 将该 face-models.zip 上传至您的对象存储/CDN/直链平台"
echo "  2. 在根目录 pack-config.json 中填入该直链下载地址"
echo "  3. 执行 build 打包客户端即可生效！"
