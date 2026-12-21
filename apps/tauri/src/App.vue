<template>
  <div class="h-screen w-screen overflow-hidden" style="font-family: 'Microsoft YaHei UI', 'Microsoft YaHei', 'PingFang SC', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif !important;">
    <!-- 视窗根节点在端点与核心初始化就绪后挂载，避免子组件生命周期内 API 端点未对齐的竞态条件 -->
    <template v-if="isReady">
      <!-- 0. 独立「使用教程」窗口（全局唯一，任何入口打开教程都是它） -->
      <NatureAiAssistantGuideModal
        v-if="isGuideWindow"
        :fn="fn"
        standalone
      />
      <!-- 1. 独立小窗模式 (400x600 局域网快传 或 280x72 桌面拖拽灵动胶囊) -->
      <template v-else-if="isMiniWindow">
        <component
          v-if="fn.window.isCapsule"
          :is="themeManager.activeTheme?.capsuleComponent || NatureDragCapsule"
          :fn="fn"
        />
        <NatureMiniTransferWindow
          v-else
          :fn="fn"
        />
      </template>
      <!-- 2. 主窗口内的模式 -->
      <template v-else>
        <!-- 桌面悬浮迷你音乐播放条模式 (380x42) -->
        <NatureMiniAudioPlayerWindow
          v-if="fn.window.mode === 'mini_player'"
          :fn="fn"
        />
        <!-- 手机端 Web 扫码访问视图（未实现的主题自动回退默认主题 mobile 包） -->
        <component
          v-else-if="isMobileView"
          :is="themeManager.activeTheme?.mobileRootComponent || DefaultNatureTheme.mobileRootComponent"
          :fn="fn"
        />
        <!-- 主三栏完整模式 -->
        <component
          v-else-if="themeManager.activeTheme?.rootComponent"
          :is="themeManager.activeTheme.rootComponent"
          :fn="fn"
        />
      </template>
    </template>
    <div
      v-else
      class="h-full w-full flex flex-col items-center justify-center bg-white dark:bg-slate-900 select-none space-y-3"
    >
      <div class="w-8 h-8 border-2 border-primary border-t-transparent rounded-full animate-spin"></div>
      <div class="text-xs font-medium text-slate-500">{{ t("app.connecting") }}</div>
    </div>
    <Toast position="bottom-right" />
  </div>
</template>

<script setup lang="ts">
import { ref, onMounted, watch } from "vue";
import Toast from "primevue/toast";
import { useToast } from "primevue/usetoast";
import { usePrimeVue } from "primevue/config";

import { createFunctionContext } from "./core/context/app_function_context";
import { useThemeManager } from "./themes/theme_manager";
import { DefaultNatureTheme } from "./themes/packages/default_nature_green/theme";
import NatureMiniTransferWindow from "./themes/packages/default_nature_green/components/NatureMiniTransferWindow.vue";
import NatureDragCapsule from "./themes/packages/default_nature_green/components/NatureDragCapsule.vue";
import NatureMiniAudioPlayerWindow from "./themes/packages/default_nature_green/components/NatureMiniAudioPlayerWindow.vue";
import NatureAiAssistantGuideModal from "./themes/packages/default_nature_green/components/NatureAiAssistantGuideModal.vue";
import { ApiService } from "./core/services/api";
import { formatBytes } from "./core/utils/format";
import { isModKey, isZoomWheel } from "./core/utils/platform";
import { useI18n, primeVueLocales } from "./core/i18n";

const toast = useToast();
const fn = createFunctionContext();
const themeManager = useThemeManager();
function detectMobileView(): boolean {
  if (typeof window === "undefined") return false;
  if ((window as any).__TAURI_INTERNALS__) return false;
  const viewParam = new URLSearchParams(window.location.search).get("view");
  if (viewParam === "mobile") return true;
  if (viewParam === "desktop") return false;
  if (/(Android|iPhone|iPod|Mobile|HarmonyOS)/i.test(navigator.userAgent)) return true;
  return (
    window.matchMedia("(max-width: 768px)").matches &&
    window.matchMedia("(pointer: coarse)").matches
  );
}

const isReady = ref(false);
const isMiniWindow = ref(false);
const isGuideWindow = ref(
  new URLSearchParams(window.location.search).get("view") === "guide"
);
const isMobileView = ref(detectMobileView());

const primevue = usePrimeVue();
const { currentLocale, t } = useI18n();

// 联动 PrimeVue 原生组件库的全局本地化机制与窗口标题自适应 (中文系统显示“蓝脉”，英文显示“LanMesh”)
watch(
  currentLocale,
  async (locale) => {
    if (primevue && primevue.config) {
      primevue.config.locale = (primeVueLocales as any)[locale] || primeVueLocales["zh-CN"];
    }
    try {
      const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
      const currentWin = getCurrentWebviewWindow();
      if (currentWin && currentWin.label === "main") {
        await currentWin.setTitle(t("brand.fullName"));
      } else if (currentWin && currentWin.label === "guide") {
        await currentWin.setTitle(t("app.guideWindowTitle"));
      }
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("update_tray_locale", { locale });
      } catch (_) {}
    } catch (_) {}
    try {
      const synced = await fn.plugin.syncThemeToDaemon(fn.devices.localDevice.endpoint);
      if (synced) {
        void fn.devices.fetchLocalStatus();
      }
    } catch (_) {}
  },
  { immediate: true }
);

// 注册当前系统内置主题包
themeManager.registerTheme(DefaultNatureTheme);

onMounted(async () => {
  try {
    try {
      const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
      const currentWin = getCurrentWebviewWindow();
      isMiniWindow.value = currentWin.label === "mini";
      if (currentWin.label === "guide") {
        isGuideWindow.value = true;
      }
    } catch (_) {
      isMiniWindow.value = false;
    }

    // 独立教程窗口：只做最小初始化（端口、主题、教程定位通道），不启动文件浏览 / 设备轮询 / WS 监听 / 全局拖拽
    if (isGuideWindow.value) {
      await ApiService.init();
      fn.devices.updateLocalPort(ApiService.getPort());
      themeManager.init(fn);
      await fn.ai.initGuideWindowChannel();
      isReady.value = true;
      void fn.ai.loadAll(fn.devices.localDevice.endpoint);
      return;
    }

    // 0. 初始化窗口模式监听与初始状态
    await fn.window.init();

    // 1. 初始化动态 Daemon 端点 (通过 Tauri 核心解析实际端口)
    await ApiService.init();
    const actualPort = ApiService.getPort();
    fn.devices.updateLocalPort(actualPort);

    // 2. 初始化网络与 WebSocket 监听
    fn.ws.init(actualPort);

    // 3. 初始化当前激活的主题，并在拉取本机设备状态前同步界面语言到 Daemon（确保自动生成的初始名称语言一致）
    themeManager.init(fn);
    await fn.plugin.syncThemeToDaemon(fn.devices.localDevice.endpoint).catch(() => {});

    // 4. 注册文件接收 WebSocket 广播感知
    fn.ws.on("FileReceived", (payload) => {
      const fileName = payload?.file_name || t("app.newFile");
      const sender = payload?.sender_name || t("app.lanDevice");
      const size = payload?.file_size || 0;
      const savedPath = payload?.saved_path || "";

      toast.add({
        severity: "success",
        summary: t("app.fileReceivedSummary", { sender }),
        detail: `${fileName} · ${formatBytes(size)}${savedPath ? ` (${savedPath})` : ''}`,
        life: 8000,
      });

      // 静默刷新当前目录视图或共享列表
      if (fn.explorer.currentPath) {
        fn.explorer.browse(fn.devices.selectedDevice, fn.explorer.currentPath);
      } else {
        fn.explorer.loadShares(fn.devices.selectedDevice);
      }
    });

    // 5. 秒开渲染策略：仅并发拉取首屏最核心状态，立即进入主界面；其余重型探活（防火墙/AI/Ollama/外部挂载）全部后台异步补齐
    await Promise.allSettled([
      fn.devices.fetchLocalStatus(),
      fn.explorer.loadShares(fn.devices.localDevice),
    ]);

    // 立即解锁主界面挂载，杜绝长时间停留在“正在连接局域网核心引擎...”
    isReady.value = true;

    // 后台并发补齐设备心跳、系统配置、外部挂载（手机端跳过重型插件与 AI 控制台拉取）
    if (isMobileView.value) {
      void Promise.allSettled([
        fn.devices.init(),
        fn.system.fetchConfig(fn.devices.localDevice.endpoint),
        fn.mounts.loadMounts(),
      ]);
    } else {
      void Promise.allSettled([
        fn.devices.init(),
        fn.system.fetchConfig(fn.devices.localDevice.endpoint),
        fn.mounts.loadMounts(),
        fn.plugin.fetchPlugins(fn.devices.localDevice.endpoint),
        fn.ai.loadAll(fn.devices.localDevice.endpoint),
      ]);
    }

    // 6. 启动自适应后台任务探测（在最小化到托盘时自动挂起，零 CPU 功耗）
    fn.tasks.startSmartPolling();

    // 7. 桌面端全局拦截 WebView 默认整页缩放（手机浏览器保留原生双指缩放/滚动）
    if (!isMobileView.value) {
      window.addEventListener(
        "wheel",
        (e) => {
          if (isZoomWheel(e)) {
            e.preventDefault();
          }
        },
        { passive: false }
      );

      window.addEventListener("keydown", (e) => {
        if (!isModKey(e) || e.altKey) return;
        if (e.key === "=" || e.key === "+") {
          e.preventDefault();
          fn.explorer.zoomIn();
        } else if (e.key === "-" || e.key === "_") {
          e.preventDefault();
          fn.explorer.zoomOut();
        } else if (e.key === "0") {
          e.preventDefault();
          fn.explorer.resetGridSize();
        }
      });
    }
  } catch (err) {
    console.error("[App] Init error:", err);
  } finally {
    isReady.value = true;
  }
});
</script>
