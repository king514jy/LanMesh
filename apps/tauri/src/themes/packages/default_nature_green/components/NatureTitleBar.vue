<template>
  <header
    data-tauri-drag-region
    class="nature-title-bar z-30 flex h-12 shrink-0 select-none items-center justify-between px-4"
  >
    <!-- 左侧：品牌 Logo 与名称 (不显示主题名称) -->
    <div class="flex items-center space-x-2.5 pointer-events-none">
      <img
        src="/app-icon.png"
        class="w-6 h-6 rounded-md object-contain shadow-xs select-none"
        :alt="t('brand.name')"
      />
      <span class="font-bold text-base tracking-tight text-slate-800 dark:text-slate-100">
        {{ t("brand.name") }}
      </span>
    </div>

    <!-- 中间：投送文件快捷入口 + 搜索框 (100% 跟随当前主题强调色) -->
    <div class="flex items-center gap-2">
      <button
        @click="emit('openQuickTransfer')"
        class="nature-transfer-action flex h-[34px] cursor-pointer items-center gap-2 rounded-lg px-3.5 text-xs font-semibold transition-colors shrink-0"
        :title="t('titleBar.quickTransfer')"
      >
        <Send :size="14" />
        <span>{{ t("titleBar.quickTransfer") }}</span>
      </button>

      <!-- 手机扫码访问入口 -->
      <button
        type="button"
        @mousedown.stop
        @click="mobileQrDialogRef?.open()"
        class="flex h-[34px] w-[34px] shrink-0 cursor-pointer items-center justify-center rounded-lg border border-black/[0.06] dark:border-white/[0.08] bg-white/50 dark:bg-white/[0.05] hover:bg-white/85 dark:hover:bg-white/[0.1] text-slate-600 dark:text-slate-300 hover:text-primary transition-colors"
        title="手机扫码访问"
      >
        <QrCode :size="15" />
      </button>

      <div
        ref="searchBoxRef"
        @mousedown.stop
        class="relative w-60 sm:w-72 md:w-80"
      >
        <Search :size="13" class="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-slate-400 z-10" />
        <InputText
          v-model="globalSearchQuery"
          type="text"
          size="small"
          :placeholder="t('localSpace.titleSearchPlaceholder')"
          @focus="searchDropdownOpen = true"
          @keydown.escape="searchDropdownOpen = false"
          class="w-full !h-[34px] !pl-8 !pr-7 !text-xs !rounded-lg"
        />
        <button
          v-if="globalSearchQuery"
          type="button"
          @click="clearGlobalSearch"
          class="absolute right-2.5 top-1/2 -translate-y-1/2 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 cursor-pointer z-10"
        >
          <X :size="12" />
        </button>

        <!-- 全局快搜 + 深度解析实时下拉面板 -->
        <div
          v-if="searchDropdownOpen && globalSearchQuery.trim().length > 0"
          class="absolute left-0 top-10 z-[1200] w-[420px] max-w-[85vw] rounded-xl border border-slate-200/90 dark:border-slate-700/90 bg-white/95 dark:bg-slate-900/95 backdrop-blur-md shadow-2xl overflow-hidden"
        >
          <div class="flex items-center justify-between px-3 py-2 border-b border-slate-100 dark:border-slate-800 text-[11px] text-slate-500 dark:text-slate-400">
            <span v-if="isGlobalSearching">{{ t("localSpace.quickSearchSearching") }}</span>
            <span v-else>{{ t("localSpace.quickSearchElapsed", { count: globalHits.length, ms: globalElapsedMs }) }}</span>
            <button
              type="button"
              @click="triggerQuickRefreshFromBar"
              class="inline-flex items-center gap-1 text-primary hover:underline cursor-pointer"
              :title="t('localSpace.quickSearchRefreshNow')"
            >
              <RotateCcw :size="11" :class="{ 'animate-spin': isRefreshingQuick }" />
              <span>{{ t("localSpace.quickSearchRefreshNow") }}</span>
            </button>
          </div>

          <div class="max-h-80 overflow-y-auto divide-y divide-slate-100/80 dark:divide-slate-800/80">
            <div
              v-if="!isGlobalSearching && globalHits.length === 0"
              class="py-8 text-center text-xs text-slate-400"
            >
              {{ t("localSpace.quickSearchNoHits") }}
            </div>

            <div
              v-for="hit in globalHits"
              :key="`${hit.source_node_id}:${hit.file_path}`"
              @click="openSearchHit(hit)"
              class="flex items-center gap-2.5 px-3 py-2 hover:bg-primary/5 dark:hover:bg-white/[0.04] cursor-pointer transition-colors group"
            >
              <Folder v-if="hit.is_dir" :size="15" class="shrink-0 text-amber-500" />
              <FileText v-else :size="15" class="shrink-0 text-slate-400 group-hover:text-primary" />

              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1.5">
                  <span class="text-xs font-medium text-slate-800 dark:text-slate-100 truncate">{{ hit.file_name }}</span>
                  <span
                    class="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium leading-none"
                    :class="badgeClassForHit(hit)"
                  >
                    {{ badgeLabelForHit(hit) }}
                  </span>
                </div>
                <div class="text-[11px] text-slate-400 truncate font-mono">
                  {{ hit.file_path }}
                </div>
              </div>

              <div class="flex items-center gap-1.5 shrink-0">
                <span v-if="!hit.is_dir" class="text-[10px] text-slate-400 tabular-nums">
                  {{ formatBytes(hit.file_size) }}
                </span>
                <Button
                  v-if="hit.source_kind === 'quick_index' || hit.source_kind === 'deep_indexed'"
                  text
                  rounded
                  severity="secondary"
                  size="small"
                  class="!w-7 !h-7 !p-0 inline-flex items-center justify-center shrink-0 text-slate-500 hover:text-primary dark:text-slate-400"
                  :title="t('localSpace.quickSearchOpenDir')"
                  @click.stop="revealSearchHit(hit)"
                >
                  <FolderOpen :size="14" />
                </Button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- 右侧：快捷工具与窗口控制按钮 (对齐 Flutter 布局：深浅模式 -> 强调色选择 -> 系统设置) -->
    <div class="flex items-center space-x-1">
      <!-- 1. 深浅明暗模式切换 -->
      <Button
        text
        rounded
        severity="secondary"
        size="small"
        class="!w-7 !h-7 !p-0 inline-flex items-center justify-center text-slate-500 dark:text-slate-400"
        :title="themeManager.isDarkMode ? t('titleBarExt.switchToLight') : t('titleBarExt.switchToDark')"
        @click="themeManager.toggleDarkMode"
      >
        <Sun v-if="themeManager.isDarkMode" :size="14" />
        <Moon v-else :size="14" />
      </Button>

      <!-- 2. 强调色色块快捷选择器 (点击 Popover 弹出 12 色板) -->
      <button
        @click="toggleAccentPopover"
        class="h-7 px-2 rounded-md inline-flex items-center space-x-1.5 bg-white/40 dark:bg-white/[0.04] hover:bg-white/70 dark:hover:bg-white/[0.08] border border-black/[0.06] dark:border-white/[0.08] shadow-[inset_0_1px_0_rgba(255,255,255,0.7)] dark:shadow-none transition-all cursor-pointer"
        :title="t('titleBarExt.themeAccentColon', { name: themeManager.currentAccent.name })"
      >
        <span
          class="w-3.5 h-3.5 rounded-full inline-block shadow-xs border border-white/80 dark:border-white/40 shrink-0"
          :style="{ backgroundColor: themeManager.currentAccent.primary }"
        ></span>
        <ChevronDown :size="12" class="text-slate-400 dark:text-slate-500 shrink-0" />
      </button>

      <!-- 强调色弹出浮层 (预设色盘 + PrimeVue ColorPicker 自定义颜色取色器) -->
      <Popover ref="accentPopover">
        <div class="p-3 w-[268px] select-none">
          <div class="flex items-center justify-between mb-2 pb-1.5 border-b border-slate-100 dark:border-slate-800">
            <span class="text-xs font-medium text-slate-800 dark:text-slate-100">{{ t("titleBarExt.selectAccentColor") }}</span>
            <span class="text-xs font-semibold text-slate-500 dark:text-slate-300 flex items-center space-x-1 max-w-[130px] truncate">
              <span
                class="w-2 h-2 rounded-full inline-block shrink-0"
                :style="{ backgroundColor: themeManager.currentAccent.primary }"
              ></span>
              <span class="truncate">{{ themeManager.currentAccent.name }}</span>
            </span>
          </div>

          <!-- 预设 12 色方阵 -->
          <div class="grid grid-cols-6 gap-2 pt-1">
            <button
              v-for="preset in themeManager.accentPresets"
              :key="preset.key"
              @click="selectAccent(preset.key)"
              class="w-7 h-7 rounded-full flex items-center justify-center transition-all hover:scale-110 cursor-pointer relative"
              :style="{
                backgroundColor: preset.primary,
                boxShadow: themeManager.currentAccentKey === preset.key
                  ? `0 0 0 2px ${themeManager.isDarkMode ? '#ffffff' : '#0f172a'}, 0 3px 8px ${preset.primary}66`
                  : '0 1px 2px rgba(0,0,0,0.1)'
              }"
              :title="`${preset.name} (${preset.primary})`"
            >
              <Check
                v-if="themeManager.currentAccentKey === preset.key"
                :size="13"
                class="text-white drop-shadow stroke-[2.5]"
              />
            </button>
          </div>

          <!-- 自定义强调色区域 (PrimeVue ColorPicker) -->
          <div class="mt-3 pt-2.5 border-t border-slate-100 dark:border-slate-800 flex items-center justify-between">
            <div class="flex items-center space-x-2">
              <div
                class="relative rounded-lg p-0.5 border cursor-pointer flex items-center justify-center transition-all"
                :class="themeManager.currentAccentKey === 'custom' ? 'border-primary ring-2 ring-primary/30 shadow-xs' : 'border-slate-200 dark:border-slate-700'"
              >
                <ColorPicker
                  v-model="customColorPickerValue"
                  format="hex"
                  @change="handleCustomColorChange"
                />
              </div>
              <div class="flex flex-col">
                <span class="text-xs font-semibold text-slate-700 dark:text-slate-200">{{ t("titleBarExt.customColor") }}</span>
                <span class="text-[10px] text-slate-400 font-mono">#{{ customColorPickerValue.toUpperCase() }}</span>
              </div>
            </div>

            <button
              @click="applyCurrentCustomColor"
              class="px-2.5 py-1 rounded-lg text-xs font-semibold transition-all cursor-pointer flex items-center space-x-1"
              :class="themeManager.currentAccentKey === 'custom' ? 'bg-primary text-white shadow-xs' : 'bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:text-primary'"
            >
              <Check v-if="themeManager.currentAccentKey === 'custom'" :size="12" />
              <span>{{ t("titleBarExt.apply") }}</span>
            </button>
          </div>
        </div>
      </Popover>

      <!-- 3. 系统全局设置按钮 -->
      <Button
        text
        rounded
        severity="secondary"
        size="small"
        class="!w-7 !h-7 !p-0 inline-flex items-center justify-center text-slate-500 dark:text-slate-400"
        :title="t('titleBar.settings')"
        @click="emit('openSettings')"
      >
        <Settings :size="14" />
      </Button>

      <div class="h-3.5 w-px bg-slate-200 dark:bg-slate-700 mx-1"></div>

      <!-- 4. 窗口控制按钮 -->
      <button
        @click="fn.window.switchToMini"
        class="w-7 h-7 inline-flex items-center justify-center rounded-md hover:bg-slate-100 dark:hover:bg-slate-800 text-slate-500 dark:text-slate-400 transition-colors cursor-pointer"
        :title="t('titleBarExt.switchToMiniTransfer')"
      >
        <Minimize2 :size="13" />
      </button>

      <button
        @click="minimizeWindow"
        class="w-7 h-7 inline-flex items-center justify-center rounded-md hover:bg-slate-100 dark:hover:bg-slate-800 text-slate-500 dark:text-slate-400 transition-colors cursor-pointer"
        :title="t('titleBar.minimize')"
      >
        <Minus :size="14" />
      </button>

      <button
        @click="toggleMaximize"
        class="w-7 h-7 inline-flex items-center justify-center rounded-md hover:bg-slate-100 dark:hover:bg-slate-800 text-slate-500 dark:text-slate-400 transition-colors cursor-pointer"
        :title="t('titleBar.maximize')"
      >
        <Square :size="12" />
      </button>

      <button
        @click="closeWindow"
        class="w-7 h-7 inline-flex items-center justify-center rounded-md hover:bg-rose-500 hover:text-white text-slate-500 dark:text-slate-400 transition-colors cursor-pointer"
        :title="fn.audio.isVisible && fn.audio.currentTrack ? t('titleBar.switchToMiniPlayer') : t('titleBar.close')"
      >
        <X :size="14" />
      </button>
    </div>

    <!-- 手机扫码访问弹窗 -->
    <NatureMobileQrDialog ref="mobileQrDialogRef" :fn="fn" />
  </header>
</template>

<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount } from "vue";
import { Sun, Moon, Settings, Minus, Square, X, ChevronDown, Check, Minimize2, Send, QrCode, Search, Folder, FolderOpen, FileText, RotateCcw } from "lucide-vue-next";
import Popover from "primevue/popover";
import Button from "primevue/button";
import InputText from "primevue/inputtext";
import ColorPicker from "primevue/colorpicker";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { GlobalSearchHit } from "../../../../core/types";
import { ApiService } from "../../../../core/services/api";
import { formatBytes } from "../../../../core/utils/format";
import { useThemeManager } from "../../../theme_manager";
import { useNatureI18n } from "../i18n";
import NatureMobileQrDialog from "./NatureMobileQrDialog.vue";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const { t } = useNatureI18n();

const emit = defineEmits<{
  (e: "openSettings"): void;
  (e: "openQuickTransfer"): void;
}>();

const themeManager = useThemeManager();
const accentPopover = ref();
const mobileQrDialogRef = ref<InstanceType<typeof NatureMobileQrDialog> | null>(null);

const searchBoxRef = ref<HTMLElement | null>(null);
const globalSearchQuery = ref("");
const searchDropdownOpen = ref(false);
const isGlobalSearching = ref(false);
const isRefreshingQuick = ref(false);
const globalHits = ref<GlobalSearchHit[]>([]);
const globalElapsedMs = ref(0);
let searchTimer: ReturnType<typeof setTimeout> | null = null;

watch(globalSearchQuery, (val) => {
  const q = (val || "").trim();
  if (searchTimer) clearTimeout(searchTimer);
  if (!q) {
    globalHits.value = [];
    globalElapsedMs.value = 0;
    isGlobalSearching.value = false;
    return;
  }
  searchDropdownOpen.value = true;
  isGlobalSearching.value = true;
  searchTimer = setTimeout(async () => {
    const res = await ApiService.searchGlobal(q, 30, true);
    if (res) {
      globalHits.value = res.hits || [];
      globalElapsedMs.value = res.elapsed_ms || 0;
    } else {
      globalHits.value = [];
    }
    isGlobalSearching.value = false;
  }, 220);
});

function clearGlobalSearch() {
  globalSearchQuery.value = "";
  globalHits.value = [];
  searchDropdownOpen.value = false;
}

function badgeLabelForHit(hit: GlobalSearchHit): string {
  if (hit.source_kind === "quick_index") return t("localSpace.quickSearchBadgeQuick");
  if (hit.source_kind === "mounted") return t("localSpace.quickSearchBadgeMounted");
  if (hit.source_kind === "deep_indexed") return t("localSpace.quickSearchBadgeDeep");
  return t("localSpace.quickSearchBadgeLan");
}

function badgeClassForHit(hit: GlobalSearchHit): string {
  if (hit.source_kind === "quick_index") {
    return "bg-emerald-500/12 text-emerald-600 dark:text-emerald-400";
  }
  if (hit.source_kind === "mounted") {
    return "bg-sky-500/12 text-sky-600 dark:text-sky-400";
  }
  if (hit.source_kind === "deep_indexed") {
    return "bg-primary/12 text-primary";
  }
  return "bg-amber-500/12 text-amber-600 dark:text-amber-400";
}

function getParentDirectory(filePath: string): string {
  const idx = Math.max(filePath.lastIndexOf("\\"), filePath.lastIndexOf("/"));
  if (idx <= 0) return filePath;
  const parent = filePath.slice(0, idx);
  return /^[a-zA-Z]:$/.test(parent) ? `${parent}\\` : parent;
}

async function openSearchHit(hit: GlobalSearchHit) {
  searchDropdownOpen.value = false;
  props.fn.explorer.searchQuery = "";
  if (hit.source_kind === "quick_index" || hit.source_kind === "deep_indexed") {
    const targetDir = hit.is_dir ? hit.file_path : getParentDirectory(hit.file_path);
    const localDev = props.fn.devices.localDevice;
    if (localDev) {
      props.fn.devices.selectDevice(localDev);
      await props.fn.explorer.browse(localDev, targetDir);
    }
  } else {
    const targetDir = getParentDirectory(hit.file_path);
    const peer = props.fn.devices.peers.find((p) => p.id === hit.source_node_id);
    if (peer) {
      props.fn.devices.selectDevice(peer);
      await props.fn.explorer.browse(peer, targetDir);
    }
  }
}

async function revealSearchHit(hit: GlobalSearchHit) {
  await props.fn.system.openInExplorer(hit.file_path);
}

async function triggerQuickRefreshFromBar() {
  if (isRefreshingQuick.value) return;
  isRefreshingQuick.value = true;
  await ApiService.refreshQuickIndex();
  setTimeout(() => {
    isRefreshingQuick.value = false;
  }, 1000);
}

function handleOutsideClick(e: MouseEvent) {
  if (searchBoxRef.value && !searchBoxRef.value.contains(e.target as Node)) {
    searchDropdownOpen.value = false;
  }
}

onMounted(() => {
  document.addEventListener("mousedown", handleOutsideClick);
});

onBeforeUnmount(() => {
  document.removeEventListener("mousedown", handleOutsideClick);
  if (searchTimer) clearTimeout(searchTimer);
});

// PrimeVue ColorPicker 内部采用无前缀十六进制 (例如 5E9142)
const customColorPickerValue = ref<string>(
  (themeManager.customColorHex || "#5E9142").replace("#", "")
);

function toggleAccentPopover(event: Event) {
  customColorPickerValue.value = (themeManager.customColorHex || "#5E9142").replace("#", "");
  accentPopover.value.toggle(event);
}

function selectAccent(key: string) {
  themeManager.setAccentKey(key);
  accentPopover.value.hide();
}

function handleCustomColorChange(e: any) {
  const val = e.value || customColorPickerValue.value;
  if (val) {
    const hex = val.startsWith("#") ? val : `#${val}`;
    themeManager.setCustomColor(hex);
  }
}

function applyCurrentCustomColor() {
  const hex = customColorPickerValue.value.startsWith("#")
    ? customColorPickerValue.value
    : `#${customColorPickerValue.value}`;
  themeManager.setCustomColor(hex);
  accentPopover.value.hide();
}

const minimizeWindow = async () => {
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow().minimize();
  } catch (_) {}
};

const toggleMaximize = async () => {
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow().toggleMaximize();
  } catch (_) {}
};

const closeWindow = async () => {
  // 若当前正在播放音乐（播放器开启），点击关闭自动切换为桌面悬浮迷你播放条
  if (props.fn.audio.isVisible && props.fn.audio.currentTrack) {
    if (typeof props.fn.window.switchToMiniPlayer === "function") {
      await props.fn.window.switchToMiniPlayer();
      return;
    }
    // 兼容热更新期间旧 WindowStore 单例未挂载 switchToMiniPlayer 的情况
    (props.fn.window as any).mode = "mini_player";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("switch_to_mini_player");
      return;
    } catch (_) {
      try {
        const { getCurrentWindow, LogicalSize, LogicalPosition, currentMonitor } = await import("@tauri-apps/api/window");
        const win = getCurrentWindow();
        if (await win.isMaximized()) await win.unmaximize();
        const playerW = 380;
        const playerH = 48;
        const playerSize = new LogicalSize(playerW, playerH);
        await win.setResizable(false);
        await win.setAlwaysOnTop(true);
        await win.setMinSize(playerSize);
        await win.setMaxSize(playerSize);
        await win.setSize(playerSize);
        const mon = await currentMonitor();
        if (mon) {
          const scale = mon.scaleFactor;
          const screenW = mon.size.width / scale;
          const screenH = mon.size.height / scale;
          const originX = mon.position.x / scale;
          const originY = mon.position.y / scale;
          const isMac = navigator.userAgent.toLowerCase().includes("mac");
          const targetX = isMac ? originX + screenW - playerW - 16 : originX + 8;
          const targetY = isMac ? originY + 32 : originY + screenH - playerH;
          await win.setPosition(new LogicalPosition(targetX, targetY));
        }
        await win.show();
        return;
      } catch (_) {}
    }
  }
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow().hide();
  } catch (_) {}
};
</script>
