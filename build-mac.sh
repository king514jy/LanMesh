#!/usr/bin/env bash
# ==============================================================================
# LanMesh macOS Release Package Builder (Tauri 2.0 + Rust Core)
# Builds the Rust daemon core + Tauri Vue 3 Desktop Client into a clean bundle
# ==============================================================================

set -euo pipefail

# ANSI color codes for friendly terminal output
GREEN='\033[0;32m'
CYAN='\033[0;36m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
NC='\033[0m' # No Color

# Error handler to prevent unexpected terminal closure
on_error() {
    local exit_code="$1"
    local line_no="$2"
    echo ""
    echo -e "${RED}========================================================${NC}"
    echo -e "${RED}  [BUILD FAILED] An error occurred on line ${line_no} (exit code: ${exit_code})${NC}"
    echo -e "${RED}  The terminal window remains open to inspect the errors.${NC}"
    echo -e "${RED}========================================================${NC}"
    echo ""
    if [ -t 0 ]; then
        read -n 1 -s -r -p "Press any key to close..." || true
        echo ""
    fi
    exit "$exit_code"
}
trap 'on_error $? $LINENO' ERR

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT_DIR"

EDITION="${LANMESH_EDITION:-lite}"
ARCH_RAW="${LANMESH_ARCH:-$(uname -m || echo arm64)}"
SKIP_CERT_CHECK="${LANMESH_SKIP_CERT_CHECK:-0}"
NO_PAUSE="0"
NO_DOWNLOAD="${LANMESH_NO_DOWNLOAD:-0}"
while [[ $# -gt 0 ]]; do
    case "$1" in
        --edition)
            EDITION="${2:-lite}"
            shift 2
            ;;
        --edition=*)
            EDITION="${1#*=}"
            shift
            ;;
        --arch)
            ARCH_RAW="${2:-$ARCH_RAW}"
            shift 2
            ;;
        --arch=*)
            ARCH_RAW="${1#*=}"
            shift
            ;;
        --skip-cert-check)
            SKIP_CERT_CHECK="1"
            shift
            ;;
        --no-pause)
            NO_PAUSE="1"
            shift
            ;;
        --no-download)
            NO_DOWNLOAD="1"
            shift
            ;;
        *)
            shift
            ;;
    esac
done

case "$EDITION" in
    all|lite|full) ;;
    *)
        echo -e "${RED}[ERROR] Invalid --edition '$EDITION'. Expected: all | lite | full${NC}"
        exit 1
        ;;
esac

case "$ARCH_RAW" in
    arm64|aarch64)
        ARCH_NAME="arm64"
        RUST_TARGET="aarch64-apple-darwin"
        ;;
    x86_64|x64|intel|amd64)
        ARCH_NAME="x86_64"
        RUST_TARGET="x86_64-apple-darwin"
        ;;
    *)
        echo -e "${RED}[ERROR] Invalid --arch '$ARCH_RAW'. Expected: arm64 | x86_64 (or intel)${NC}"
        exit 1
        ;;
esac

echo -e "${CYAN}========================================================${NC}"
echo -e "${CYAN}   LanMesh macOS Release Package Builder (Tauri 2.0)    ${NC}"
echo -e "${CYAN}========================================================${NC}"
echo ""

# ------------------------------------------------------------------------------
# 0. Version & Configuration Loading
# ------------------------------------------------------------------------------
APP_VERSION="1.0.0"
if [ -f "$ROOT_DIR/version.json" ]; then
    EXTRACTED_VER=$(grep -o '"version"[[:space:]]*:[[:space:]]*"[^"]*"' "$ROOT_DIR/version.json" | cut -d'"' -f4 || true)
    if [ -n "$EXTRACTED_VER" ]; then
        APP_VERSION="$EXTRACTED_VER"
    fi
fi

# Load packaging configuration from pack-config.json
if [ -f "$ROOT_DIR/pack-config.json" ]; then
    FACE_URL=$(grep -o '"download_url"[[:space:]]*:[[:space:]]*"[^"]*"' "$ROOT_DIR/pack-config.json" | cut -d'"' -f4 || true)
    if [ -n "$FACE_URL" ]; then
        export LANMESH_FACE_MODELS_URL="$FACE_URL"
        echo -e "${GREEN}[Config] Face models download URL loaded: $FACE_URL${NC}"
    fi
fi

echo -e "Target Version: ${GREEN}${APP_VERSION}${NC}"
echo -e "Target Arch   : ${GREEN}${ARCH_NAME}${NC} (${RUST_TARGET})"
echo -e "Edition Mode  : ${GREEN}${EDITION}${NC}"
echo ""

# ------------------------------------------------------------------------------
# 0.5 macOS Signing & Notarization Preflight Check
# ------------------------------------------------------------------------------
check_mac_signing_prereqs() {
    while true; do
        local has_issue=0
        local identities=""
        local cfg_sign_identity=""
        local cfg_team_id=""
        local cfg_apple_id=""
        local cfg_notary_profile="lanmesh-notary"
        local notary_out=""

        echo -e "${YELLOW}[0/5] Checking macOS signing certificates & notarization setup...${NC}"

        # 1) Xcode Command Line Tools
        if ! xcode-select -p >/dev/null 2>&1 || ! command -v codesign >/dev/null 2>&1 || ! command -v xcrun >/dev/null 2>&1 || ! command -v security >/dev/null 2>&1; then
            has_issue=1
            echo -e "${RED}[MISSING] Xcode Command Line Tools (codesign / xcrun / security) not ready.${NC}"
            echo "  -> Run to install:"
            echo -e "     ${CYAN}xcode-select --install${NC}"
            echo ""
        else
            echo -e "${GREEN}[OK] Xcode Command Line Tools detected.${NC}"
        fi

        # 2) Developer ID Application certificate
        if command -v security >/dev/null 2>&1; then
            identities="$(security find-identity -v -p codesigning 2>/dev/null || true)"
        fi
        if ! echo "$identities" | grep -q "Developer ID Application:"; then
            has_issue=1
            echo -e "${RED}[MISSING] No valid 'Developer ID Application' certificate found in Keychain.${NC}"
            echo "  -> Check current certificates:"
            echo -e "     ${CYAN}./build_mac/step1_check_cert.sh${NC}"
            echo "  -> In Xcode -> Settings -> Accounts -> Manage Certificates, create/import 'Developer ID Application' (requires paid Apple Developer Program)."
            echo ""
        else
            echo -e "${GREEN}[OK] 'Developer ID Application' certificate found in Keychain.${NC}"
        fi

        # 3) build_mac/config.sh + build_mac/config_local.sh configuration
        if [ ! -f "$ROOT_DIR/build_mac/config.sh" ]; then
            has_issue=1
            echo -e "${RED}[MISSING] build_mac/config.sh not found.${NC}"
            echo ""
        else
            local created_local_cfg=0
            if [ ! -f "$ROOT_DIR/build_mac/config_local.sh" ]; then
                created_local_cfg=1
            fi

            eval "$(
                bash -c '
                    source "$1" >/dev/null 2>&1 || true
                    printf "cfg_sign_identity=%q\n" "${SIGN_IDENTITY:-}"
                    printf "cfg_team_id=%q\n" "${TEAM_ID:-}"
                    printf "cfg_apple_id=%q\n" "${APPLE_ID:-}"
                    printf "cfg_notary_profile=%q\n" "${NOTARY_PROFILE:-lanmesh-notary}"
                ' _ "$ROOT_DIR/build_mac/config.sh"
            )"

            if [ "$created_local_cfg" -eq 1 ] && [ -f "$ROOT_DIR/build_mac/config_local.sh" ]; then
                echo -e "${YELLOW}[INFO] Created build_mac/config_local.sh template (ignored by git). Please edit it with your signing info.${NC}"
            fi

            local config_bad=0
            if [ -z "$cfg_sign_identity" ] || [[ "$cfg_sign_identity" == *"你的"* ]] \
                || [ -z "$cfg_team_id" ] || [[ "$cfg_team_id" == *"你的"* ]] \
                || [ -z "$cfg_apple_id" ] || [[ "$cfg_apple_id" == *"你的"* ]]; then
                config_bad=1
            fi

            if [ "$config_bad" -eq 1 ]; then
                has_issue=1
                echo -e "${RED}[MISSING] build_mac/config_local.sh is not configured yet (SIGN_IDENTITY / TEAM_ID / APPLE_ID).${NC}"
                echo "  -> View certificate name & Team ID:"
                echo -e "     ${CYAN}./build_mac/step1_check_cert.sh${NC}"
                echo "  -> Then edit config_local.sh (auto-created, not tracked by git):"
                echo -e "     ${CYAN}open -e build_mac/config_local.sh${NC}  (or: ${CYAN}nano build_mac/config_local.sh${NC})"
                echo ""
            elif [ -n "$identities" ] && ! echo "$identities" | grep -Fq "$cfg_sign_identity"; then
                has_issue=1
                echo -e "${RED}[MISMATCH] SIGN_IDENTITY in build_mac/config_local.sh was not found in Keychain:${NC}"
                echo "     $cfg_sign_identity"
                echo "  -> Check exact name and update config_local.sh:"
                echo -e "     ${CYAN}./build_mac/step1_check_cert.sh && open -e build_mac/config_local.sh${NC}"
                echo ""
            else
                echo -e "${GREEN}[OK] build_mac/config_local.sh configured (${cfg_team_id}).${NC}"
            fi
        fi

        # 4) Apple Notarization credentials (notarytool keychain profile)
        if command -v xcrun >/dev/null 2>&1; then
            if notary_out="$(xcrun notarytool history --keychain-profile "$cfg_notary_profile" 2>&1)"; then
                echo -e "${GREEN}[OK] Notarization keychain profile '${cfg_notary_profile}' is ready.${NC}"
            else
                has_issue=1
                echo -e "${RED}[MISSING] Notarization keychain profile '${cfg_notary_profile}' is not configured or invalid.${NC}"
                if [ -n "$notary_out" ]; then
                    echo "     Detail: $(echo "$notary_out" | head -n 1)"
                fi
                echo "  -> Generate an App-Specific Password at https://appleid.apple.com, then run:"
                echo -e "     ${CYAN}./build_mac/step2_setup_notary.sh${NC}"
                echo ""
            fi
        fi

        if [ "$has_issue" -eq 0 ]; then
            echo -e "${GREEN}[OK] All macOS signing & notarization prerequisites are ready.${NC}"
            echo ""
            break
        fi

        echo -e "${YELLOW}========================================================${NC}"
        echo -e "${YELLOW}  Signing/Notarization prerequisites are not ready yet.${NC}"
        echo -e "${YELLOW}========================================================${NC}"
        if [ -t 0 ]; then
            echo "Please run the suggested commands in another terminal, then choose:"
            echo "  [r] Re-check and continue build (重新检查并继续编译)"
            echo "  [c] Continue local unsigned build anyway (跳过检查，仅本地测试编译)"
            echo "  [q] Quit and prepare certificates first (退出，准备好后再运行)"
            read -r -p "Select [r/c/q] (default: q): " choice
            echo ""
            case "$choice" in
                r|R)
                    continue
                    ;;
                c|C)
                    echo -e "${YELLOW}[WARN] Skipping signing/notarization check. Output will only be for local testing.${NC}"
                    echo ""
                    break
                    ;;
                *)
                    echo "Build paused. Run ./build-mac.sh again once certificates and notarization are ready."
                    trap - ERR
                    exit 2
                    ;;
            esac
        else
            echo "Non-interactive shell detected. Fix the items above, or pass --skip-cert-check for a local unsigned build."
            trap - ERR
            exit 1
        fi
    done
}

if [ "$SKIP_CERT_CHECK" != "1" ]; then
    check_mac_signing_prereqs
else
    echo -e "${YELLOW}[0/5] Skipping macOS signing/notarization preflight check (--skip-cert-check).${NC}"
    echo ""
fi

# ------------------------------------------------------------------------------
# 1. Toolchain Verification
# ------------------------------------------------------------------------------
echo -e "${YELLOW}[1/5] Checking required build tools...${NC}"

if ! command -v cargo >/dev/null 2>&1; then
    echo -e "${RED}[ERROR] 'cargo' (Rust toolchain) was not found in PATH!${NC}"
    echo "Please install Rust via: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    exit 1
fi

PACKAGE_MANAGER="pnpm"
if ! command -v pnpm >/dev/null 2>&1; then
    echo -e "${RED}[ERROR] 'pnpm' was not found in PATH!${NC}"
    echo "apps/tauri/package.json and tauri.conf.json require 'pnpm' during build."
    echo "Please install pnpm via one of:"
    echo -e "  ${CYAN}corepack enable${NC}"
    echo -e "  ${CYAN}npm install -g pnpm${NC}"
    exit 1
fi

echo -e "${GREEN}[OK] Rust (Cargo) and Node (${PACKAGE_MANAGER}) detected.${NC}"

if command -v rustup >/dev/null 2>&1; then
    if ! rustup target list --installed | grep -qx "$RUST_TARGET"; then
        echo -e "${YELLOW}[INFO] Installing missing Rust target: ${RUST_TARGET}...${NC}"
        rustup target add "$RUST_TARGET"
    fi
    echo -e "${GREEN}[OK] Rust target '${RUST_TARGET}' is ready.${NC}"
else
    echo -e "${RED}[ERROR] 'rustup' was not found in PATH; cannot verify/install target '${RUST_TARGET}'.${NC}"
    exit 1
fi
echo ""

# ------------------------------------------------------------------------------
# 1.5 Auto-download macOS Bundled Assets (ffmpeg, mpv, face models)
# ------------------------------------------------------------------------------
download_file() {
    local url="$1"
    local dst="$2"
    if ! command -v curl >/dev/null 2>&1; then
        echo -e "${RED}[ERROR] 'curl' is required for automatic download.${NC}"
        return 1
    fi
    curl -fSL --retry 3 --retry-delay 2 --connect-timeout 15 -o "$dst" "$url"
}

ensure_mac_bundled_assets() {
    local tmp_dir=""
    local cache_ffmpeg="$ROOT_DIR/bin/macos/${ARCH_NAME}/ffmpeg/ffmpeg"
    local cache_mpv_app="$ROOT_DIR/bin/macos/${ARCH_NAME}/mpv/mpv.app"
    local face_dir="$ROOT_DIR/models/face"

    tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/lanmesh-assets.XXXXXX")"

    # 1) FFmpeg (required for both lite and full)
    if [ ! -f "$cache_ffmpeg" ]; then
        local ffmpeg_url=""
        if [ "$ARCH_NAME" = "arm64" ]; then
            ffmpeg_url="${LANMESH_MAC_FFMPEG_ARM64_URL:-https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/snapshot/ffmpeg.zip}"
        else
            ffmpeg_url="${LANMESH_MAC_FFMPEG_X86_64_URL:-https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/snapshot/ffmpeg.zip}"
        fi
        echo -e "${YELLOW}[Assets] Downloading macOS (${ARCH_NAME}) ffmpeg...${NC}"
        echo "  URL: $ffmpeg_url"
        local ffmpeg_zip="$tmp_dir/ffmpeg.zip"
        if download_file "$ffmpeg_url" "$ffmpeg_zip"; then
            mkdir -p "$tmp_dir/ffmpeg_extract"
            unzip -qo "$ffmpeg_zip" -d "$tmp_dir/ffmpeg_extract"
            local extracted_ffmpeg=""
            extracted_ffmpeg="$(find "$tmp_dir/ffmpeg_extract" -type f -name "ffmpeg" | head -n 1 || true)"
            if [ -n "$extracted_ffmpeg" ] && [ -f "$extracted_ffmpeg" ]; then
                mkdir -p "$(dirname "$cache_ffmpeg")"
                cp "$extracted_ffmpeg" "$cache_ffmpeg"
                chmod +x "$cache_ffmpeg"
                xattr -cr "$cache_ffmpeg" 2>/dev/null || true
                echo -e "${GREEN}[OK] Cached ffmpeg (${ARCH_NAME}): $(file -b "$cache_ffmpeg")${NC}"
            else
                echo -e "${RED}[ERROR] Downloaded archive did not contain 'ffmpeg' binary.${NC}"
                rm -rf "$tmp_dir"
                exit 1
            fi
        else
            echo -e "${RED}[ERROR] Failed to download ffmpeg for ${ARCH_NAME}.${NC}"
            echo "  You can place it manually at: $cache_ffmpeg"
            rm -rf "$tmp_dir"
            exit 1
        fi
    else
        echo -e "${GREEN}[OK] Using cached ffmpeg (${ARCH_NAME}): $cache_ffmpeg${NC}"
    fi

    # 2) MPV + Face Models (required for full edition)
    if [ "$EDITION" = "all" ] || [ "$EDITION" = "full" ]; then
        if [ ! -d "$cache_mpv_app" ]; then
            local -a mpv_urls=()
            if [ "$ARCH_NAME" = "arm64" ]; then
                [ -n "${LANMESH_MAC_MPV_ARM64_URL:-}" ] && mpv_urls+=("$LANMESH_MAC_MPV_ARM64_URL")
                mpv_urls+=(
                    "https://ghfast.top/https://github.com/pashynskykh/mpv-macos/releases/download/v0.40.0/mpv_macos_v0.40.0_arm64.dmg"
                    "https://github.com/pashynskykh/mpv-macos/releases/download/v0.40.0/mpv_macos_v0.40.0_arm64.dmg"
                    "https://laboratory.stolendata.net/~djinn/mpv_osx/mpv-arm64-latest.tar.gz"
                )
            else
                [ -n "${LANMESH_MAC_MPV_X86_64_URL:-}" ] && mpv_urls+=("$LANMESH_MAC_MPV_X86_64_URL")
                mpv_urls+=(
                    "https://ghfast.top/https://github.com/pashynskykh/mpv-macos/releases/download/v0.40.0/mpv_macos_v0.40.0_x86_64.dmg"
                    "https://github.com/pashynskykh/mpv-macos/releases/download/v0.40.0/mpv_macos_v0.40.0_x86_64.dmg"
                    "https://laboratory.stolendata.net/~djinn/mpv_osx/mpv-latest.tar.gz"
                )
            fi

            local mpv_url=""
            local mpv_pkg="$tmp_dir/mpv_pkg"
            local downloaded_mpv=0
            echo -e "${YELLOW}[Assets] Downloading macOS (${ARCH_NAME}) mpv.app...${NC}"
            for candidate_url in "${mpv_urls[@]}"; do
                echo "  Trying: $candidate_url"
                rm -f "$mpv_pkg"
                if curl -fSL --retry 1 --connect-timeout 10 -o "$mpv_pkg" "$candidate_url"; then
                    mpv_url="$candidate_url"
                    downloaded_mpv=1
                    break
                else
                    echo -e "${YELLOW}  [WARN] Mirror failed, trying next source...${NC}"
                fi
            done

            if [ "$downloaded_mpv" -ne 1 ]; then
                echo -e "${RED}[ERROR] Failed to download mpv.app for ${ARCH_NAME} from all mirrors.${NC}"
                echo "  You can place it manually at: $cache_mpv_app"
                rm -rf "$tmp_dir"
                exit 1
            fi

            local extracted_mpv=""
            if [[ "$mpv_url" == *.dmg ]]; then
                local mpv_mnt="$tmp_dir/mpv_mnt"
                mkdir -p "$mpv_mnt"
                if hdiutil attach -nobrowse -readonly -mountpoint "$mpv_mnt" "$mpv_pkg" >/dev/null 2>&1; then
                    extracted_mpv="$(find "$mpv_mnt" -maxdepth 3 -type d -name "mpv.app" | head -n 1 || true)"
                    if [ -n "$extracted_mpv" ] && [ -d "$extracted_mpv" ]; then
                        mkdir -p "$(dirname "$cache_mpv_app")"
                        rm -rf "$cache_mpv_app"
                        cp -R "$extracted_mpv" "$cache_mpv_app"
                    fi
                    hdiutil detach "$mpv_mnt" -quiet >/dev/null 2>&1 || true
                fi
            elif [[ "$mpv_url" == *.zip ]]; then
                mkdir -p "$tmp_dir/mpv_extract"
                unzip -qo "$mpv_pkg" -d "$tmp_dir/mpv_extract"
                extracted_mpv="$(find "$tmp_dir/mpv_extract" -maxdepth 3 -type d -name "mpv.app" | head -n 1 || true)"
                if [ -n "$extracted_mpv" ] && [ -d "$extracted_mpv" ]; then
                    mkdir -p "$(dirname "$cache_mpv_app")"
                    rm -rf "$cache_mpv_app"
                    cp -R "$extracted_mpv" "$cache_mpv_app"
                fi
            else
                mkdir -p "$tmp_dir/mpv_extract"
                tar -xzf "$mpv_pkg" -C "$tmp_dir/mpv_extract"
                extracted_mpv="$(find "$tmp_dir/mpv_extract" -maxdepth 3 -type d -name "mpv.app" | head -n 1 || true)"
                if [ -n "$extracted_mpv" ] && [ -d "$extracted_mpv" ]; then
                    mkdir -p "$(dirname "$cache_mpv_app")"
                    rm -rf "$cache_mpv_app"
                    cp -R "$extracted_mpv" "$cache_mpv_app"
                fi
            fi

            if [ -d "$cache_mpv_app" ]; then
                if [ -f "$cache_mpv_app/Contents/MacOS/mpv" ]; then
                    chmod +x "$cache_mpv_app/Contents/MacOS/mpv"
                fi
                xattr -cr "$cache_mpv_app" 2>/dev/null || true
                echo -e "${GREEN}[OK] Cached mpv.app (${ARCH_NAME}): $cache_mpv_app${NC}"
            else
                echo -e "${RED}[ERROR] Downloaded archive did not contain 'mpv.app'.${NC}"
                rm -rf "$tmp_dir"
                exit 1
            fi
        else
            echo -e "${GREEN}[OK] Using cached mpv.app (${ARCH_NAME}): $cache_mpv_app${NC}"
        fi

        if [ ! -f "$face_dir/det_10g.onnx" ] || [ ! -f "$face_dir/w600k_r50.onnx" ]; then
            local face_url="${LANMESH_FACE_MODELS_URL:-https://modelscope.cn/models/hamburger110/lanmesh-face-models/resolve/master/face-models.zip}"
            echo -e "${YELLOW}[Assets] Downloading offline face models (~190MB)...${NC}"
            echo "  URL: $face_url"
            local face_zip="$tmp_dir/face-models.zip"
            if download_file "$face_url" "$face_zip"; then
                mkdir -p "$tmp_dir/face_extract" "$face_dir"
                unzip -qo "$face_zip" -d "$tmp_dir/face_extract"
                while IFS= read -r -d '' model_file; do
                    cp "$model_file" "$face_dir/"
                done < <(find "$tmp_dir/face_extract" -type f -name "*.onnx" -print0)
                if [ -f "$face_dir/det_10g.onnx" ] && [ -f "$face_dir/w600k_r50.onnx" ]; then
                    echo -e "${GREEN}[OK] Cached face models in: $face_dir${NC}"
                else
                    echo -e "${RED}[ERROR] Downloaded face-models.zip missing det_10g.onnx or w600k_r50.onnx!${NC}"
                    rm -rf "$tmp_dir"
                    exit 1
                fi
            else
                echo -e "${RED}[ERROR] Failed to download face models.${NC}"
                echo "  You can place det_10g.onnx and w600k_r50.onnx manually in: $face_dir"
                rm -rf "$tmp_dir"
                exit 1
            fi
        else
            echo -e "${GREEN}[OK] Using cached face models: $face_dir${NC}"
        fi
    fi

    # 3) ONNX Runtime for x86_64 (ort-sys 2.0.0-rc.15 has no prebuilt x86_64-apple-darwin archive)
    if [ "$ARCH_NAME" = "x86_64" ]; then
        local cache_ort_lib="$ROOT_DIR/bin/macos/x86_64/onnxruntime/lib"
        if [ ! -f "$cache_ort_lib/libonnxruntime.dylib" ] && [ ! -f "$cache_ort_lib/libonnxruntime.1.23.2.dylib" ]; then
            local -a ort_urls=()
            [ -n "${LANMESH_MAC_ORT_X86_64_URL:-}" ] && ort_urls+=("$LANMESH_MAC_ORT_X86_64_URL")
            ort_urls+=(
                "https://ghfast.top/https://github.com/microsoft/onnxruntime/releases/download/v1.23.2/onnxruntime-osx-x86_64-1.23.2.tgz"
                "https://github.com/microsoft/onnxruntime/releases/download/v1.23.2/onnxruntime-osx-x86_64-1.23.2.tgz"
            )
            local ort_tgz="$tmp_dir/onnxruntime-osx-x86_64-1.23.2.tgz"
            local downloaded_ort=0
            echo -e "${YELLOW}[Assets] Downloading macOS (x86_64) ONNX Runtime 1.23.2...${NC}"
            for candidate_url in "${ort_urls[@]}"; do
                echo "  Trying: $candidate_url"
                rm -f "$ort_tgz"
                if curl -fSL --retry 1 --connect-timeout 10 -o "$ort_tgz" "$candidate_url"; then
                    downloaded_ort=1
                    break
                else
                    echo -e "${YELLOW}  [WARN] Mirror failed, trying next source...${NC}"
                fi
            done
            if [ "$downloaded_ort" -ne 1 ]; then
                echo -e "${RED}[ERROR] Failed to download ONNX Runtime 1.23.2 for x86_64.${NC}"
                echo "  You can place libonnxruntime*.dylib manually in: $cache_ort_lib"
                rm -rf "$tmp_dir"
                exit 1
            fi
            mkdir -p "$tmp_dir/ort_extract" "$cache_ort_lib"
            tar -xzf "$ort_tgz" -C "$tmp_dir/ort_extract"
            local extracted_ort_lib=""
            extracted_ort_lib="$(find "$tmp_dir/ort_extract" -type d -name "lib" | head -n 1 || true)"
            if [ -n "$extracted_ort_lib" ] && [ -d "$extracted_ort_lib" ]; then
                cp -P "$extracted_ort_lib"/libonnxruntime*.dylib "$cache_ort_lib/"
                if [ ! -e "$cache_ort_lib/libonnxruntime.dylib" ]; then
                    local ver_dylib=""
                    ver_dylib="$(find "$cache_ort_lib" -maxdepth 1 -name "libonnxruntime.*.dylib" | head -n 1 || true)"
                    [ -n "$ver_dylib" ] && ln -sf "$(basename "$ver_dylib")" "$cache_ort_lib/libonnxruntime.dylib"
                fi
                xattr -cr "$cache_ort_lib" 2>/dev/null || true
                echo -e "${GREEN}[OK] Cached ONNX Runtime (x86_64): $cache_ort_lib${NC}"
            else
                echo -e "${RED}[ERROR] Downloaded ONNX Runtime archive did not contain 'lib/' directory.${NC}"
                rm -rf "$tmp_dir"
                exit 1
            fi
        else
            echo -e "${GREEN}[OK] Using cached ONNX Runtime (x86_64): $cache_ort_lib${NC}"
        fi
    fi

    rm -rf "$tmp_dir"
    echo ""
}

if [ "$NO_DOWNLOAD" != "1" ]; then
    ensure_mac_bundled_assets
else
    echo -e "${YELLOW}[Assets] Skipping automatic download (--no-download).${NC}"
    echo ""
fi

# ------------------------------------------------------------------------------
# 2. Synchronize Versions to Cargo & Tauri Configs
# ------------------------------------------------------------------------------
echo -e "${YELLOW}[2/5] Synchronizing version ($APP_VERSION) to project configs...${NC}"

# 1. Root Cargo.toml
if [ -f "$ROOT_DIR/Cargo.toml" ]; then
    perl -0777 -i -pe 's/(\[workspace\.package\][\s\S]*?version\s*=\s*")[^"]+(")/${1}'"$APP_VERSION"'${2}/' "$ROOT_DIR/Cargo.toml" || true
fi

# 2. apps/tauri/src-tauri/Cargo.toml
TAURI_CARGO="$ROOT_DIR/apps/tauri/src-tauri/Cargo.toml"
if [ -f "$TAURI_CARGO" ]; then
    perl -0777 -i -pe 's/(\[package\][\s\S]*?version\s*=\s*")[^"]+(")/${1}'"$APP_VERSION"'${2}/' "$TAURI_CARGO" || true
fi

# 3. apps/tauri/src-tauri/tauri.conf.json
TAURI_CONF="$ROOT_DIR/apps/tauri/src-tauri/tauri.conf.json"
if [ -f "$TAURI_CONF" ]; then
    perl -0777 -i -pe 's/("version":\s*")[^"]+(")/${1}'"$APP_VERSION"'${2}/' "$TAURI_CONF" || true
fi

# 4. apps/tauri/package.json
TAURI_PKG="$ROOT_DIR/apps/tauri/package.json"
if [ -f "$TAURI_PKG" ]; then
    perl -0777 -i -pe 's/("version":\s*")[^"]+(")/${1}'"$APP_VERSION"'${2}/' "$TAURI_PKG" || true
fi

echo -e "${GREEN}[OK] Version numbers synchronized.${NC}"
echo ""

# ------------------------------------------------------------------------------
# 3. Build Frontend & Rust Core Daemon
# ------------------------------------------------------------------------------
echo -e "${CYAN}========================================================${NC}"
echo -e "${YELLOW}[3/5] Building Frontend Assets & lan-mesh-daemon...     ${NC}"
echo -e "${CYAN}========================================================${NC}"

# Frontend Build
cd "$ROOT_DIR/apps/tauri"
if [ ! -d "node_modules" ]; then
    echo "Installing frontend dependencies ($PACKAGE_MANAGER install)..."
    $PACKAGE_MANAGER install
fi
echo "Building frontend production assets..."
$PACKAGE_MANAGER run build

# Daemon Build
cd "$ROOT_DIR"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
CLANG_RESOURCE_DIR="$(clang --print-resource-dir 2>/dev/null || xcrun clang --print-resource-dir 2>/dev/null || true)"
CLANG_RT_OSX="${CLANG_RESOURCE_DIR}/lib/darwin/libclang_rt.osx.a"
if [ -n "$CLANG_RESOURCE_DIR" ] && [ -f "$CLANG_RT_OSX" ]; then
    export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=${CLANG_RT_OSX}"
    echo -e "${GREEN}[Config] Linking macOS clang runtime: $CLANG_RT_OSX${NC}"
fi
if [ "$ARCH_NAME" = "x86_64" ] && [ -d "$ROOT_DIR/bin/macos/x86_64/onnxruntime/lib" ]; then
    export ORT_LIB_LOCATION="$ROOT_DIR/bin/macos/x86_64/onnxruntime/lib"
    export ORT_PREFER_DYNAMIC_LINK=1
    echo -e "${GREEN}[Config] Using x86_64 ONNX Runtime: $ORT_LIB_LOCATION${NC}"
fi
echo "Building Rust core daemon (lan-mesh-daemon for ${RUST_TARGET})..."
cargo build --release --target "$RUST_TARGET" -p mesh-daemon

DAEMON_BIN="$ROOT_DIR/target/${RUST_TARGET}/release/lan-mesh-daemon"
if [ ! -f "$DAEMON_BIN" ]; then
    echo -e "${RED}[ERROR] target/${RUST_TARGET}/release/lan-mesh-daemon not found after build!${NC}"
    exit 1
fi
chmod +x "$DAEMON_BIN"
echo -e "${GREEN}[OK] lan-mesh-daemon built successfully.${NC}"
echo ""

# Built-in Plugin: lanmesh-image-editor (supports sibling ../lan-mesh-pro; skipped cleanly in pure OSS build)
PRO_REPO_DIR="$(dirname "$ROOT_DIR")/lan-mesh-pro"
IMG_EDITOR_DIR="$ROOT_DIR/plugins/lanmesh-image-editor"
if [ ! -f "$IMG_EDITOR_DIR/Cargo.toml" ] && [ -f "$PRO_REPO_DIR/plugins/lanmesh-image-editor/Cargo.toml" ]; then
    IMG_EDITOR_DIR="$PRO_REPO_DIR/plugins/lanmesh-image-editor"
fi
IMG_EDITOR_BIN="$IMG_EDITOR_DIR/target/${RUST_TARGET}/release/lanmesh-image-editor"
if [ -f "$IMG_EDITOR_DIR/Cargo.toml" ]; then
    echo "Building built-in plugin: lanmesh-image-editor (Release for ${RUST_TARGET})..."
    cargo build --release --target "$RUST_TARGET" --manifest-path "$IMG_EDITOR_DIR/Cargo.toml"
    if [ ! -f "$IMG_EDITOR_BIN" ]; then
        echo -e "${RED}[ERROR] $IMG_EDITOR_BIN not found after build!${NC}"
        exit 1
    fi
    chmod +x "$IMG_EDITOR_BIN"
    echo -e "${GREEN}[OK] lanmesh-image-editor built successfully.${NC}"
    echo ""
fi

# ------------------------------------------------------------------------------
# 4. Build Tauri Desktop Application (macOS Bundle)
# ------------------------------------------------------------------------------
echo -e "${CYAN}========================================================${NC}"
echo -e "${YELLOW}[4/5] Building Tauri macOS Application Bundle (${ARCH_NAME})...${NC}"
echo -e "${CYAN}========================================================${NC}"

cd "$ROOT_DIR/apps/tauri"
echo "Executing: $PACKAGE_MANAGER tauri build --target $RUST_TARGET (macOS resources override)"
$PACKAGE_MANAGER tauri build --target "$RUST_TARGET" --config '{"bundle":{"resources":["../../../models/ocr/**/*"]}}'

cd "$ROOT_DIR"

APP_BUNDLE=""
for candidate in \
    "$ROOT_DIR/target/${RUST_TARGET}/release/bundle/macos/LanMesh.app" \
    "$ROOT_DIR/apps/tauri/src-tauri/target/${RUST_TARGET}/release/bundle/macos/LanMesh.app" \
    "$ROOT_DIR/target/${RUST_TARGET}/release/bundle/macos/"*.app; do
    if [ -d "$candidate" ]; then
        APP_BUNDLE="$candidate"
        break
    fi
done

if [ -z "$APP_BUNDLE" ] || [ ! -d "$APP_BUNDLE" ]; then
    echo -e "${RED}[ERROR] No macOS application bundle (.app) found in release output!${NC}"
    exit 1
fi

echo -e "${GREEN}[OK] Tauri macOS App Bundle created: $(basename "$APP_BUNDLE")${NC}"
echo ""

# ------------------------------------------------------------------------------
# 5. Assemble Portable Distribution Package (dist/lite & dist/full)
# ------------------------------------------------------------------------------
echo -e "${CYAN}========================================================${NC}"
echo -e "${YELLOW}[5/5] Assembling standalone distribution packages...     ${NC}"
echo -e "${CYAN}========================================================${NC}"

DIST_LITE_ROOT="$ROOT_DIR/dist/lite"
DIST_FULL_ROOT="$ROOT_DIR/dist/full"
DIST_DIR="$DIST_LITE_ROOT/mac-${ARCH_NAME}"
rm -rf "$DIST_DIR"
mkdir -p "$DIST_DIR"

echo "Copying macOS app bundle to dist/lite/mac-${ARCH_NAME}/LanMesh.app..."
cp -R "$APP_BUNDLE" "$DIST_DIR/LanMesh.app"

# Remove any Windows binaries (.exe/.dll) accidentally copied by Tauri resource globs
if [ -d "$DIST_DIR/LanMesh.app/Contents/Resources/bin" ]; then
    find "$DIST_DIR/LanMesh.app/Contents/Resources/bin" -type f \( -name "*.exe" -o -name "*.dll" \) -delete 2>/dev/null || true
fi

echo "Embedding lan-mesh-daemon into LanMesh.app/Contents/MacOS/ and package root..."
mkdir -p "$DIST_DIR/LanMesh.app/Contents/MacOS"
cp "$DAEMON_BIN" "$DIST_DIR/LanMesh.app/Contents/MacOS/lan-mesh-daemon"
cp "$DAEMON_BIN" "$DIST_DIR/lan-mesh-daemon"
chmod +x "$DIST_DIR/LanMesh.app/Contents/MacOS/lan-mesh-daemon"
chmod +x "$DIST_DIR/lan-mesh-daemon"

# Bundle x86_64 ONNX Runtime dylib alongside lan-mesh-daemon
if [ "$ARCH_NAME" = "x86_64" ] && [ -d "$ROOT_DIR/bin/macos/x86_64/onnxruntime/lib" ]; then
    echo "Embedding x86_64 ONNX Runtime dylib into Frameworks and package root..."
    mkdir -p "$DIST_DIR/LanMesh.app/Contents/Frameworks"
    cp -P "$ROOT_DIR/bin/macos/x86_64/onnxruntime/lib"/libonnxruntime*.dylib "$DIST_DIR/LanMesh.app/Contents/Frameworks/"
    cp -P "$ROOT_DIR/bin/macos/x86_64/onnxruntime/lib"/libonnxruntime*.dylib "$DIST_DIR/"
    if command -v install_name_tool >/dev/null 2>&1; then
        install_name_tool -add_rpath "@executable_path/../Frameworks" "$DIST_DIR/LanMesh.app/Contents/MacOS/lan-mesh-daemon" 2>/dev/null || true
        install_name_tool -add_rpath "@executable_path" "$DIST_DIR/LanMesh.app/Contents/MacOS/lan-mesh-daemon" 2>/dev/null || true
        install_name_tool -add_rpath "@executable_path" "$DIST_DIR/lan-mesh-daemon" 2>/dev/null || true
    fi
fi

# Embed light-weight OCR models if present (exclude face models ~190MB)
if [ -d "$ROOT_DIR/models/ocr" ]; then
    echo "Embedding OCR models into app resources..."
    mkdir -p "$DIST_DIR/LanMesh.app/Contents/Resources/models/ocr"
    cp -R "$ROOT_DIR/models/ocr/"* "$DIST_DIR/LanMesh.app/Contents/Resources/models/ocr/" 2>/dev/null || true
fi

# Embed macOS media engine binaries if present (skip Windows .exe/.dll)
FFMPEG_SRC=""
if [ -f "$ROOT_DIR/bin/macos/${ARCH_NAME}/ffmpeg/ffmpeg" ]; then
    FFMPEG_SRC="$ROOT_DIR/bin/macos/${ARCH_NAME}/ffmpeg/ffmpeg"
elif [ -f "$ROOT_DIR/bin/ffmpeg/ffmpeg" ]; then
    FFMPEG_SRC="$ROOT_DIR/bin/ffmpeg/ffmpeg"
elif [ -f "$ROOT_DIR/bin/ffmpeg" ]; then
    FFMPEG_SRC="$ROOT_DIR/bin/ffmpeg"
fi

if [ -n "$FFMPEG_SRC" ]; then
    echo "Embedding macOS (${ARCH_NAME}) ffmpeg binary into app resources..."
    mkdir -p "$DIST_DIR/LanMesh.app/Contents/Resources/bin/ffmpeg"
    cp "$FFMPEG_SRC" "$DIST_DIR/LanMesh.app/Contents/Resources/bin/ffmpeg/ffmpeg"
    chmod +x "$DIST_DIR/LanMesh.app/Contents/Resources/bin/ffmpeg/ffmpeg"
fi

# mpv has been separated from the base installer and is downloaded on demand.

# Embed built-in default plugin: com.lanmesh.image-editor
if [ -f "$IMG_EDITOR_BIN" ]; then
    echo "Embedding built-in plugin com.lanmesh.image-editor into app resources..."
    IMG_PLUGIN_DST="$DIST_DIR/LanMesh.app/Contents/Resources/plugins/com.lanmesh.image-editor"
    rm -rf "$IMG_PLUGIN_DST"
    mkdir -p "$IMG_PLUGIN_DST/bin"
    cp "$IMG_EDITOR_DIR/manifest.toml" "$IMG_PLUGIN_DST/manifest.toml"
    [ -f "$IMG_EDITOR_DIR/AGENT_MANUAL.md" ] && cp "$IMG_EDITOR_DIR/AGENT_MANUAL.md" "$IMG_PLUGIN_DST/AGENT_MANUAL.md"
    [ -f "$IMG_EDITOR_DIR/README.md" ] && cp "$IMG_EDITOR_DIR/README.md" "$IMG_PLUGIN_DST/README.md"
    if [ -d "$IMG_EDITOR_DIR/ui" ]; then
        cp -R "$IMG_EDITOR_DIR/ui" "$IMG_PLUGIN_DST/ui"
    fi
    if [ -d "$IMG_EDITOR_DIR/luts" ]; then
        cp -R "$IMG_EDITOR_DIR/luts" "$IMG_PLUGIN_DST/luts"
    fi
    cp "$IMG_EDITOR_BIN" "$IMG_PLUGIN_DST/bin/lanmesh-image-editor"
    chmod +x "$IMG_PLUGIN_DST/bin/lanmesh-image-editor"
fi

# Copy pack-config.json
if [ -f "$ROOT_DIR/pack-config.json" ]; then
    cp "$ROOT_DIR/pack-config.json" "$DIST_DIR/pack-config.json"
    cp "$ROOT_DIR/pack-config.json" "$DIST_DIR/LanMesh.app/Contents/Resources/pack-config.json" 2>/dev/null || true
fi

# Multi-language macOS App Name (中文系统显示“蓝脉”，英文系统显示“LanMesh”)
echo "Configuring multi-language bundle names (zh: 蓝脉, en: LanMesh)..."
mkdir -p "$DIST_DIR/LanMesh.app/Contents/Resources/zh-Hans.lproj"
mkdir -p "$DIST_DIR/LanMesh.app/Contents/Resources/zh_CN.lproj"
mkdir -p "$DIST_DIR/LanMesh.app/Contents/Resources/en.lproj"

cat << 'EOF' > "$DIST_DIR/LanMesh.app/Contents/Resources/zh-Hans.lproj/InfoPlist.strings"
CFBundleDisplayName = "蓝脉";
CFBundleName = "蓝脉";
EOF
cp "$DIST_DIR/LanMesh.app/Contents/Resources/zh-Hans.lproj/InfoPlist.strings" "$DIST_DIR/LanMesh.app/Contents/Resources/zh_CN.lproj/InfoPlist.strings"

cat << 'EOF' > "$DIST_DIR/LanMesh.app/Contents/Resources/en.lproj/InfoPlist.strings"
CFBundleDisplayName = "LanMesh";
CFBundleName = "LanMesh";
EOF

# Create a convenient start.sh launcher
cat << 'EOF' > "$DIST_DIR/start.sh"
#!/usr/bin/env bash
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$DIR"

# Launch daemon in background if not already active
if ! pgrep -x "lan-mesh-daemon" > /dev/null 2>&1; then
    echo "Starting LanMesh Core Daemon in background..."
    if [ -x "./LanMesh.app/Contents/MacOS/lan-mesh-daemon" ]; then
        ./LanMesh.app/Contents/MacOS/lan-mesh-daemon > /dev/null 2>&1 &
    elif [ -x "./lan-mesh-daemon" ]; then
        ./lan-mesh-daemon > /dev/null 2>&1 &
    fi
    sleep 1
fi

echo "Opening LanMesh.app..."
open "./LanMesh.app"
EOF
chmod +x "$DIST_DIR/start.sh"

# Create README.txt with macOS security hints (Gatekeeper / xattr)
cat << EOF > "$DIST_DIR/README.txt"
================================================================================
  LanMesh 局域网分布式空间与算力协同平台 (版本: ${APP_VERSION})
================================================================================

【运行方式】
- 直接双击运行 "LanMesh.app" 或终端执行 "./start.sh" 即可开启。
- 局域网互联需允许局域网网络连接。

【macOS 安全提示 (若提示“已损坏”或无法打开)】
由于本安装包为独立开源打包构建，若 macOS Gatekeeper 阻止运行，可在终端中执行以下命令解除隔离属性：
  xattr -cr /Applications/LanMesh.app
或对本目录下的应用执行：
  xattr -cr LanMesh.app
EOF

pack_mac_edition() {
    local edition_tag="$1"
    local edition_out_dir="$2"
    local edition_app_dir="$3"
    local dmg_name="LanMesh-${APP_VERSION}-${ARCH_NAME}-${edition_tag}.dmg"
    local dmg_path="${edition_out_dir}/${dmg_name}"
    local zip_name="LanMesh-${APP_VERSION}-${ARCH_NAME}-${edition_tag}.zip"
    local zip_path="${edition_out_dir}/${zip_name}"

    mkdir -p "$edition_out_dir"

    # Always build DMG from the post-assembled LanMesh.app (includes lan-mesh-daemon, OCR, ffmpeg, pack-config)
    if command -v hdiutil >/dev/null 2>&1; then
        echo "Creating [$edition_tag] DMG disk image with hdiutil..."
        rm -f "$dmg_path"
        local dmg_staging
        dmg_staging="$(mktemp -d "${TMPDIR:-/tmp}/lanmesh-dmg-${edition_tag}.XXXXXX")"
        cp -R "${edition_app_dir}/LanMesh.app" "${dmg_staging}/LanMesh.app"
        ln -s /Applications "${dmg_staging}/Applications"
        if hdiutil create -volname "LanMesh" -srcfolder "$dmg_staging" -ov -format UDZO "$dmg_path" > /dev/null 2>&1; then
            echo -e "${GREEN}[OK] [$edition_tag] DMG package created: $dmg_path${NC}"
        else
            echo -e "${YELLOW}[WARNING] Failed to generate [$edition_tag] DMG image automatically.${NC}"
        fi
        rm -rf "$dmg_staging"
    fi

    echo "Packaging [$edition_tag] standalone macOS bundle into $zip_path..."
    rm -f "$zip_path"
    if command -v zip >/dev/null 2>&1; then
        (cd "$edition_app_dir" && zip -qry "$zip_path" .)
        if [ -f "$zip_path" ]; then
            echo -e "${GREEN}[OK] [$edition_tag] ZIP package created: $zip_path${NC}"
        fi
    fi
}

FULL_DIR="$DIST_FULL_ROOT/mac-${ARCH_NAME}"

# 1) Assemble Full edition (clone lite base, then inject mpv & face models)
if [ "$EDITION" = "all" ] || [ "$EDITION" = "full" ]; then
    echo ""
    echo "Assembling [full] edition (${ARCH_NAME}, with mpv + offline face models)..."
    rm -rf "$FULL_DIR"
    mkdir -p "$FULL_DIR"
    cp -R "$DIST_DIR/"* "$FULL_DIR/"

    MPV_APP_SRC=""
    MPV_BIN_SRC=""
    if [ -d "$ROOT_DIR/bin/macos/${ARCH_NAME}/mpv/mpv.app" ]; then
        MPV_APP_SRC="$ROOT_DIR/bin/macos/${ARCH_NAME}/mpv/mpv.app"
    elif [ -d "$ROOT_DIR/bin/mpv/mpv.app" ]; then
        MPV_APP_SRC="$ROOT_DIR/bin/mpv/mpv.app"
    elif [ -f "$ROOT_DIR/bin/mpv/mpv" ]; then
        MPV_BIN_SRC="$ROOT_DIR/bin/mpv/mpv"
    fi

    if [ -n "$MPV_APP_SRC" ]; then
        echo "  Embedding macOS (${ARCH_NAME}) mpv.app bundle into [full] resources..."
        mkdir -p "$FULL_DIR/LanMesh.app/Contents/Resources/bin/mpv"
        cp -R "$MPV_APP_SRC" "$FULL_DIR/LanMesh.app/Contents/Resources/bin/mpv/mpv.app"
        if [ -f "$FULL_DIR/LanMesh.app/Contents/Resources/bin/mpv/mpv.app/Contents/MacOS/mpv" ]; then
            chmod +x "$FULL_DIR/LanMesh.app/Contents/Resources/bin/mpv/mpv.app/Contents/MacOS/mpv"
        fi
    elif [ -n "$MPV_BIN_SRC" ]; then
        echo "  Embedding macOS mpv binary into [full] resources..."
        mkdir -p "$FULL_DIR/LanMesh.app/Contents/Resources/bin/mpv"
        cp "$MPV_BIN_SRC" "$FULL_DIR/LanMesh.app/Contents/Resources/bin/mpv/mpv"
        chmod +x "$FULL_DIR/LanMesh.app/Contents/Resources/bin/mpv/mpv"
    else
        echo -e "${YELLOW}  [WARN] mpv not found; [full] will not include bundled mpv.${NC}"
    fi

    if [ -d "$ROOT_DIR/models/face" ]; then
        echo "  Embedding offline face models into [full] resources..."
        mkdir -p "$FULL_DIR/LanMesh.app/Contents/Resources/models/face"
        cp -R "$ROOT_DIR/models/face/"* "$FULL_DIR/LanMesh.app/Contents/Resources/models/face/" 2>/dev/null || true
    else
        echo -e "${YELLOW}  [WARN] models/face not found; [full] will not include bundled face models.${NC}"
    fi

    pack_mac_edition "full" "$DIST_FULL_ROOT" "$FULL_DIR"
fi

# 2) Package Lite edition
if [ "$EDITION" = "all" ] || [ "$EDITION" = "lite" ]; then
    echo ""
    pack_mac_edition "lite" "$DIST_LITE_ROOT" "$DIST_DIR"
else
    rm -rf "$DIST_DIR"
fi

# Also update latest.json if manifest script exists
if [ -f "$ROOT_DIR/scripts/generate-update-manifest.sh" ]; then
    bash "$ROOT_DIR/scripts/generate-update-manifest.sh" "$ROOT_DIR/dist" "" "LanMesh $APP_VERSION macOS 发布" || true
fi

echo ""
echo -e "${GREEN}========================================================${NC}"
echo -e "${GREEN}             BUILD COMPLETED SUCCESSFULLY!              ${NC}"
echo -e "${GREEN}========================================================${NC}"
echo "Target Arch : $ARCH_NAME ($RUST_TARGET)"
echo "Edition Mode: $EDITION"
echo ""
if [ "$EDITION" = "all" ] || [ "$EDITION" = "lite" ]; then
    echo " [Lite Edition - dist/lite/]"
    echo "   - App Bundle : dist/lite/mac-${ARCH_NAME}/LanMesh.app"
    [ -f "$DIST_LITE_ROOT/LanMesh-${APP_VERSION}-${ARCH_NAME}-lite.dmg" ] && echo "   - DMG        : dist/lite/LanMesh-${APP_VERSION}-${ARCH_NAME}-lite.dmg"
    [ -f "$DIST_LITE_ROOT/LanMesh-${APP_VERSION}-${ARCH_NAME}-lite.zip" ] && echo "   - ZIP        : dist/lite/LanMesh-${APP_VERSION}-${ARCH_NAME}-lite.zip"
fi
if [ "$EDITION" = "all" ] || [ "$EDITION" = "full" ]; then
    echo " [Full Edition - dist/full/]"
    echo "   - App Bundle : dist/full/mac-${ARCH_NAME}/LanMesh.app"
    [ -f "$DIST_FULL_ROOT/LanMesh-${APP_VERSION}-${ARCH_NAME}-full.dmg" ] && echo "   - DMG        : dist/full/LanMesh-${APP_VERSION}-${ARCH_NAME}-full.dmg"
    [ -f "$DIST_FULL_ROOT/LanMesh-${APP_VERSION}-${ARCH_NAME}-full.zip" ] && echo "   - ZIP        : dist/full/LanMesh-${APP_VERSION}-${ARCH_NAME}-full.zip"
fi
echo -e "${CYAN}========================================================${NC}"
NEXT_EDITION="$EDITION"
[ "$NEXT_EDITION" = "all" ] && NEXT_EDITION="full"
echo "Next steps for distribution (signing & notarization):"
echo "  1. LANMESH_ARCH=${ARCH_NAME} LANMESH_EDITION=${NEXT_EDITION} ./build_mac/step4_sign_app.sh"
echo "  2. LANMESH_ARCH=${ARCH_NAME} LANMESH_EDITION=${NEXT_EDITION} ./build_mac/step5_pack_and_notarize.sh"
echo "  3. LANMESH_ARCH=${ARCH_NAME} LANMESH_EDITION=${NEXT_EDITION} ./build_mac/step6_verify.sh"
echo ""

if [ -t 0 ] && [ "$NO_PAUSE" != "1" ]; then
    read -n 1 -s -r -p "Build complete. Press any key to close..." || true
    echo ""
fi
