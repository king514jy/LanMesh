#!/usr/bin/env python3
"""
LanMesh PaddleOCR v4 Server 模型下载辅助脚本
"""

import os
import sys
import urllib.request

# 彻底解决 Windows CMD/GBK 终端下的编码崩溃问题
if hasattr(sys.stdout, 'reconfigure'):
    try:
        sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    except Exception:
        pass

MODELS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "models", "ocr"))

MODELS = {
    "ppocr_keys_v1.txt": {
        "expected_size": 26249,
        "urls": [
            "https://gitee.com/paddlepaddle/PaddleOCR/raw/release/2.7/ppocr/utils/ppocr_keys_v1.txt",
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/resources/ppocr_keys_v1.txt",
        ]
    },
    "ch_PP-OCRv4_det_mobile.onnx": {
        "expected_size": 4745517,
        "urls": [
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/det/ch_PP-OCRv4_det_mobile.onnx",
        ]
    },
    "ch_PP-OCRv4_rec_mobile.onnx": {
        "expected_size": 10857958,
        "urls": [
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile.onnx",
        ]
    },
    "ch_ppocr_mobile_v2.0_cls.onnx": {
        "expected_size": 585532,
        "urls": [
            "https://modelscope.cn/models/RapidAI/RapidOCR/resolve/master/onnx/PP-OCRv4/cls/ch_ppocr_mobile_v2.0_cls_mobile.onnx",
        ]
    },
}

def download_file(url, target_path):
    print(f"[*] Downloading: {url}")
    print(f"    -> Destination: {target_path}")
    
    headers = {'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)'}
    req = urllib.request.Request(url, headers=headers)
    
    try:
        with urllib.request.urlopen(req, timeout=60) as response, open(target_path, 'wb') as out_file:
            total_size = int(response.info().get('Content-Length', -1))
            downloaded = 0
            chunk_size = 1024 * 1024 # 1MB
            
            while True:
                chunk = response.read(chunk_size)
                if not chunk:
                    break
                out_file.write(chunk)
                downloaded += len(chunk)
                if total_size > 0:
                    percent = (downloaded / total_size) * 100
                    print(f"\r    Progress: {downloaded / 1024 / 1024:.1f} MB / {total_size / 1024 / 1024:.1f} MB ({percent:.1f}%)", end="")
                else:
                    print(f"\r    Progress: {downloaded / 1024 / 1024:.1f} MB", end="")
            print("\n    [+] Download complete!")
            return True
    except Exception as e:
        print(f"\n    [-] Failed to download from {url}: {e}")
        if os.path.exists(target_path):
            try:
                os.remove(target_path)
            except Exception:
                pass
        return False

def main():
    os.makedirs(MODELS_DIR, exist_ok=True)
    print("================================================================")
    print("         LanMesh PaddleOCR v4 Server Model Downloader           ")
    print("================================================================")
    print(f"Target Directory: {MODELS_DIR}\n")

    for filename, urls in MODELS.items():
        dest = os.path.join(MODELS_DIR, filename)
        if os.path.exists(dest) and os.path.getsize(dest) > 1024:
            size_mb = os.path.getsize(dest) / 1024 / 1024
            print(f"[OK] {filename} already exists ({size_mb:.2f} MB), skipping.")
            continue

        success = False
        for url in urls:
            if download_file(url, dest):
                success = True
                break
        
        if not success:
            print(f"[WARN] Could not download {filename} automatically.")

    print("\n================================================================")
    print("Model check completed! Current files:")
    for f in os.listdir(MODELS_DIR):
        fp = os.path.join(MODELS_DIR, f)
        if os.path.isfile(fp):
            print(f" - {f:35s} {os.path.getsize(fp) / 1024 / 1024:8.2f} MB")
    print("================================================================\n")

if __name__ == "__main__":
    main()
