# LanMesh macOS 打包、签名与公证使用指南（Apple Silicon + Intel）

本目录将 macOS 打包、代码签名、苹果公证与最终验收拆成了 6 个独立脚本，支持在一台 Mac（包括 M 系列芯片 Mac）上分别打包 **Apple Silicon (`arm64`)** 与 **Intel (`x86_64`)** 的精简版（`lite`）和全量版（`full`）。

---

## 一、首次使用准备（每台 Mac 只需做一次）

### 1. 确保脚本权限与 `pnpm` 就绪
```bash
chmod +x build-mac.sh build_mac/*.sh
sudo corepack enable   # 若提示找不到 corepack，改用: sudo npm install -g pnpm
```

### 2. 查看本机签名证书
```bash
./build_mac/step1_check_cert.sh
```
从输出中找到 **`Developer ID Application: 你的名字 (你的10位TeamID)`**。

### 3. 写入个人配置到 `build_mac/config_local.sh`（推荐，不会污染 Git）
`build_mac/config.sh` 会自动加载同目录下的 `config_local.sh`（若不存在会自动生成模板，且已在 `.gitignore` 中忽略，以后 `git pull` 不会冲突）：
```bash
cat << 'EOF' > build_mac/config_local.sh
SIGN_IDENTITY="Developer ID Application: 你的名字 (你的10位TeamID)"
TEAM_ID="你的10位TeamID"
APPLE_ID="你的AppleID邮箱"
EOF
```

### 4. 保存苹果公证凭证到钥匙串
先去 [appleid.apple.com](https://appleid.apple.com) → **登录与安全** → **App 专用密码** 生成一个专用密码，然后运行：
```bash
./build_mac/step2_setup_notary.sh
```
按提示粘贴 App 专用密码回车即可。

---

## 二、日常一键打包命令（编译 + 签名 + 公证 + 验收）

> 以下所有命令均在**项目根目录**执行；同一台 Apple Silicon Mac 可直接交叉编译 Intel (`x86_64`) 版本。

### 1. 打 Apple Silicon（M1/M2/M3/M4，`arm64`）包

**全量版（`full`，含 `mpv` 与离线人脸模型）：**
```bash
LANMESH_ARCH=arm64 LANMESH_EDITION=full ./build_mac/step3_build_app.sh && \
LANMESH_ARCH=arm64 LANMESH_EDITION=full ./build_mac/step4_sign_app.sh && \
LANMESH_ARCH=arm64 LANMESH_EDITION=full ./build_mac/step5_pack_and_notarize.sh && \
LANMESH_ARCH=arm64 LANMESH_EDITION=full ./build_mac/step6_verify.sh
```

**精简版（`lite`）：**
```bash
LANMESH_ARCH=arm64 LANMESH_EDITION=lite ./build_mac/step3_build_app.sh && \
LANMESH_ARCH=arm64 LANMESH_EDITION=lite ./build_mac/step4_sign_app.sh && \
LANMESH_ARCH=arm64 LANMESH_EDITION=lite ./build_mac/step5_pack_and_notarize.sh && \
LANMESH_ARCH=arm64 LANMESH_EDITION=lite ./build_mac/step6_verify.sh
```

### 2. 打 Intel（`x86_64`）包

**全量版（`full`，含 `mpv` 与离线人脸模型）：**
```bash
LANMESH_ARCH=x86_64 LANMESH_EDITION=full ./build_mac/step3_build_app.sh && \
LANMESH_ARCH=x86_64 LANMESH_EDITION=full ./build_mac/step4_sign_app.sh && \
LANMESH_ARCH=x86_64 LANMESH_EDITION=full ./build_mac/step5_pack_and_notarize.sh && \
LANMESH_ARCH=x86_64 LANMESH_EDITION=full ./build_mac/step6_verify.sh
```

**精简版（`lite`）：**
```bash
LANMESH_ARCH=x86_64 LANMESH_EDITION=lite ./build_mac/step3_build_app.sh && \
LANMESH_ARCH=x86_64 LANMESH_EDITION=lite ./build_mac/step4_sign_app.sh && \
LANMESH_ARCH=x86_64 LANMESH_EDITION=lite ./build_mac/step5_pack_and_notarize.sh && \
LANMESH_ARCH=x86_64 LANMESH_EDITION=lite ./build_mac/step6_verify.sh
```

### 3. 仅本机快速测试编译（不做签名与公证）
```bash
# 本机 Apple Silicon 全量版
./build-mac.sh --arch arm64 --edition full --skip-cert-check

# Intel 全量版
./build-mac.sh --arch intel --edition full --skip-cert-check
```

---

## 三、最终分发产物位置

验收输出看到 `accepted` 与 `source=Notarized Developer ID` 后，即可分发对应的公证 DMG（其他 Mac 下载后可直接双击安装）：

| 芯片架构 | 版本 | 最终分发文件 |
| --- | --- | --- |
| Apple Silicon (`arm64`) | 全量版 (`full`) | `dist/full/LanMesh-<版本号>-arm64-full-notarized.dmg` |
| Apple Silicon (`arm64`) | 精简版 (`lite`) | `dist/lite/LanMesh-<版本号>-arm64-lite-notarized.dmg` |
| Intel (`x86_64`) | 全量版 (`full`) | `dist/full/LanMesh-<版本号>-x86_64-full-notarized.dmg` |
| Intel (`x86_64`) | 精简版 (`lite`) | `dist/lite/LanMesh-<版本号>-x86_64-lite-notarized.dmg` |

---

## 四、自动资源下载与缓存说明

运行 `step3_build_app.sh` / `build-mac.sh` 时，脚本会自动检测以下依赖，缺失时自动下载并缓存（已有缓存则直接复用）：

- **Rust 交叉编译目标**：自动检测并执行 `rustup target add aarch64-apple-darwin` / `x86_64-apple-darwin`
- **`ffmpeg`**（按架构区分）：缓存于 `bin/macos/<arm64|x86_64>/ffmpeg/ffmpeg`
- **`mpv.app`**（`full` 版，按架构区分）：缓存于 `bin/macos/<arm64|x86_64>/mpv/mpv.app`
- **人脸离线模型**（`full` 版，跨架构通用）：缓存于 `models/face/`（`det_10g.onnx`、`w600k_r50.onnx`）

> 如需禁用自动下载，可在 `build-mac.sh` 后加 `--no-download`（或设置环境变量 `LANMESH_NO_DOWNLOAD=1`）。

---

## 五、分步脚本说明

| 脚本 | 作用 |
| --- | --- |
| `step1_check_cert.sh` | 查看本机钥匙串中的代码签名证书 |
| `step2_setup_notary.sh` | 将 Apple ID、Team ID 与 App 专用密码写入钥匙串（`lanmesh-notary`） |
| `step3_build_app.sh` | 调用根目录 `build-mac.sh` 编译前端、Daemon、插件并组装 `LanMesh.app` |
| `step4_sign_app.sh` | 清理隔离属性，由内向外对 Daemon、Mach-O 动态库、嵌套 `.app` 与主 App 签名 |
| `step5_pack_and_notarize.sh` | 生成带 `Applications` 快捷方式的 DMG，签名后提交苹果公证并装订（Staple）票据 |
| `step6_verify.sh` | 使用 `codesign`、`stapler`、`spctl` 模拟其他 Mac 进行最终 Gatekeeper 验收 |
