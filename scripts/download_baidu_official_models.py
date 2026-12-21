#!/usr/bin/env python3
"""
直接从百度官方 PaddleOCR (bj.bcebos.com) 下载原生模型，并用官方 paddle2onnx 导出为 ONNX 格式
"""

import os
import sys
import tarfile
import urllib.request
import subprocess

if hasattr(sys.stdout, 'reconfigure'):
    try:
        sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    except Exception:
        pass

MODELS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "models", "ocr"))
os.makedirs(MODELS_DIR, exist_ok=True)

BAIDU_MODELS = [
    {
        "name": "ch_PP-OCRv4_det_server",
        "tar_url": "https://paddleocr.bj.bcebos.com/PP-OCRv4/chinese/ch_PP-OCRv4_det_server_infer.tar",
        "output_onnx": os.path.join(MODELS_DIR, "ch_PP-OCRv4_det_server.onnx"),
    },
    {
        "name": "ch_PP-OCRv4_rec_server",
        "tar_url": "https://paddleocr.bj.bcebos.com/PP-OCRv4/chinese/ch_PP-OCRv4_rec_server_infer.tar",
        "output_onnx": os.path.join(MODELS_DIR, "ch_PP-OCRv4_rec_server.onnx"),
    }
]

def download_with_progress(url, dest_path):
    print(f"[*] 从百度官方下载: {url}")
    headers = {'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)'}
    req = urllib.request.Request(url, headers=headers)
    
    with urllib.request.urlopen(req, timeout=120) as resp, open(dest_path, 'wb') as out_f:
        total = int(resp.headers.get('Content-Length', -1))
        downloaded = 0
        chunk_size = 1024 * 1024
        while True:
            chunk = resp.read(chunk_size)
            if not chunk:
                break
            out_f.write(chunk)
            downloaded += len(chunk)
            if total > 0:
                percent = (downloaded / total) * 100
                print(f"\r    进度: {downloaded/1024/1024:.1f}/{total/1024/1024:.1f} MB ({percent:.1f}%)", end="")
            else:
                print(f"\r    已下载: {downloaded/1024/1024:.1f} MB", end="")
        print("\n    [+] 下载完成!")

def process_model(item):
    name = item["name"]
    output_onnx = item["output_onnx"]
    
    if os.path.exists(output_onnx) and os.path.getsize(output_onnx) > 10 * 1024 * 1024:
        # 如果已经有了且有效（>10MB），检查是否正常
        print(f"[OK] {os.path.basename(output_onnx)} 已就绪 ({os.path.getsize(output_onnx)/1024/1024:.2f} MB)")
        return True

    tar_path = os.path.join(MODELS_DIR, f"{name}_infer.tar")
    extract_dir = os.path.join(MODELS_DIR, f"{name}_infer")
    
    # 1. 下载 tar 包
    if not os.path.exists(tar_path) or os.path.getsize(tar_path) < 1024:
        download_with_progress(item["tar_url"], tar_path)
    else:
        print(f"[✓] {name}_infer.tar 已存在，直接使用")

    # 2. 解压 tar 包
    print(f"[*] 正在解压 {name}_infer.tar ...")
    with tarfile.open(tar_path, "r:*") as tar:
        tar.extractall(path=MODELS_DIR)

    # 3. 官方 paddle2onnx 导出为 ONNX
    print(f"[*] 正在调用官方 paddle2onnx 转换为标准 ONNX 格式...")
    model_dir = extract_dir
    cmd = [
        "paddle2onnx",
        f"--model_dir={model_dir}",
        "--model_filename=inference.pdmodel",
        "--params_filename=inference.pdiparams",
        f"--save_file={output_onnx}",
        "--opset_version=11",
        "--enable_onnx_checker=True"
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode == 0:
        print(f"[+] 转换成功: {output_onnx} ({os.path.getsize(output_onnx)/1024/1024:.2f} MB)")
        # 清理临时 tar 和解压目录以节省空间
        try:
            os.remove(tar_path)
            import shutil
            shutil.rmtree(extract_dir, ignore_errors=True)
        except Exception:
            pass
        return True
    else:
        print(f"[-] 转换失败: {res.stderr}")
        return False

def main():
    print("================================================================")
    print("      百度官方 PaddleOCR v4 原生模型下载与导出助手              ")
    print("================================================================\n")
    
    # 1. 字典文件
    dict_path = os.path.join(MODELS_DIR, "ppocr_keys_v1.txt")
    if not os.path.exists(dict_path) or os.path.getsize(dict_path) < 1024:
        download_with_progress(
            "https://gitee.com/paddlepaddle/PaddleOCR/raw/release/2.7/ppocr/utils/ppocr_keys_v1.txt",
            dict_path
        )
    else:
        print(f"[OK] ppocr_keys_v1.txt 字典已存在")

    # 2. 依次处理 det 和 rec
    for item in BAIDU_MODELS:
        process_model(item)

    print("\n================================================================")
    print("百度官方模型全部转换完成！当前有效模型文件：")
    for f in sorted(os.listdir(MODELS_DIR)):
        fp = os.path.join(MODELS_DIR, f)
        if os.path.isfile(fp):
            print(f" - {f:35s} {os.path.getsize(fp)/1024/1024:8.2f} MB")
    print("================================================================\n")

if __name__ == "__main__":
    main()
