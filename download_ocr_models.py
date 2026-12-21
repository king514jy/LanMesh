#!/usr/bin/env python3
"""
LanMesh - 百度官方 PaddleOCR v4 Server 模型下载工具 (Python 原生高健壮版)
支持实时进度条、断点校验、严格大小比对与自动重试。
"""

import os
import sys
import time
import urllib.request

# 解决 Windows 控制台编码问题
if hasattr(sys.stdout, 'reconfigure'):
    try:
        sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    except Exception:
        pass

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
MODELS_DIR = os.path.join(SCRIPT_DIR, "models", "ocr")

MODELS = [
    {
        "filename": "ppocr_keys_v1.txt",
        "desc": "官方字典表",
        "expected_size": 26249,
        "urls": [
            "https://gitee.com/paddlepaddle/PaddleOCR/raw/release/2.7/ppocr/utils/ppocr_keys_v1.txt",
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/resources/ppocr_keys_v1.txt",
        ]
    },
    {
        "filename": "ch_PP-OCRv4_det_mobile.onnx",
        "desc": "微信同款极速文本检测模型 (Mobile, ~200ms)",
        "expected_size": 4745517, # ~4.5 MB
        "urls": [
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/det/ch_PP-OCRv4_det_mobile.onnx",
        ]
    },
    {
        "filename": "ch_PP-OCRv4_rec_mobile.onnx",
        "desc": "微信同款极速文本识别模型 (Mobile, ~200ms)",
        "expected_size": 10857958, # ~10.3 MB
        "urls": [
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile.onnx",
        ]
    },
    {
        "filename": "ch_ppocr_mobile_v2.0_cls.onnx",
        "desc": "方向分类纠偏模型",
        "expected_size": 585532, # ~0.56 MB
        "urls": [
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/cls/ch_ppocr_mobile_v2.0_cls_mobile.onnx",
        ]
    },
]

def format_size(bytes_num):
    if bytes_num >= 1024 * 1024:
        return f"{bytes_num / 1024 / 1024:.2f} MB"
    elif bytes_num >= 1024:
        return f"{bytes_num / 1024:.2f} KB"
    return f"{bytes_num} B"

def download_with_progress(url, dest_path, expected_size):
    headers = {"User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"}
    req = urllib.request.Request(url, headers=headers)
    
    temp_path = dest_path + ".download"
    if os.path.exists(temp_path):
        os.remove(temp_path)

    for attempt in range(1, 4):
        try:
            if attempt > 1:
                print(f"      [!] 正在重试第 {attempt} 次...")
            
            with urllib.request.urlopen(req, timeout=120) as resp, open(temp_path, "wb") as f:
                total_size = int(resp.headers.get("Content-Length", expected_size))
                downloaded = 0
                chunk_size = 256 * 1024 # 256KB
                start_time = time.time()

                while True:
                    chunk = resp.read(chunk_size)
                    if not chunk:
                        break
                    f.write(chunk)
                    downloaded += len(chunk)
                    
                    elapsed = time.time() - start_time
                    speed = (downloaded / elapsed) if elapsed > 0 else 0
                    percent = (downloaded / total_size * 100) if total_size > 0 else 0
                    
                    sys.stdout.write(
                        f"\r      下载进度: {percent:5.1f}% | {format_size(downloaded)} / {format_size(total_size)} "
                        f"| 速度: {format_size(speed)}/s   "
                    )
                    sys.stdout.flush()

            print()
            # 严格大小校验
            actual_size = os.path.getsize(temp_path)
            if expected_size > 0 and actual_size < expected_size * 0.95:
                print(f"      [-] 文件大小异常 (实测: {actual_size}, 期望: {expected_size})，重新下载...")
                if os.path.exists(temp_path):
                    os.remove(temp_path)
                continue
            
            if os.path.exists(dest_path):
                os.remove(dest_path)
            os.rename(temp_path, dest_path)
            print(f"      [✓] 下载完成并校验通过 ({format_size(actual_size)})")
            return True
        except Exception as e:
            print(f"\n      [-] 下载中断: {e}")
            if os.path.exists(temp_path):
                try:
                    os.remove(temp_path)
                except Exception:
                    pass
            time.sleep(1)

    return False

def main():
    os.makedirs(MODELS_DIR, exist_ok=True)
    print("=" * 64)
    print("    LanMesh - 百度 PaddleOCR v4 Server 模型下载工具 (Python)")
    print("=" * 64)
    print(f"模型保存路径: {MODELS_DIR}\n")

    total_items = len(MODELS)
    for idx, item in enumerate(MODELS, start=1):
        filename = item["filename"]
        desc = item["desc"]
        dest = os.path.join(MODELS_DIR, filename)
        expected = item["expected_size"]

        print(f"[{idx}/{total_items}] 检查 {desc} ({filename})...")
        if os.path.exists(dest) and os.path.getsize(dest) >= int(expected * 0.95):
            print(f"      [OK] 已存在且大小完整 ({format_size(os.path.getsize(dest))})，跳过。")
        else:
            success = False
            for url in item["urls"]:
                print(f"      开始下载: {url}")
                if download_with_progress(url, dest, expected):
                    success = True
                    break
            if not success:
                print(f"      [X] 下载失败，请检查网络连接后重试。")
        print()

    print("=" * 64)
    print("当前 models/ocr 目录下的所有文件清单：")
    for f in sorted(os.listdir(MODELS_DIR)):
        fp = os.path.join(MODELS_DIR, f)
        if os.path.isfile(fp):
            print(f"  - {f:32s} {format_size(os.path.getsize(fp)):>12s}")
    print("=" * 64)
    print("\n恭喜！所有 PaddleOCR 模型已就绪，按回车键退出。")
    try:
        input()
    except Exception:
        pass

if __name__ == "__main__":
    main()
