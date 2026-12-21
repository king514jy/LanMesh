<template>
  <div
    class="nature-mobile-root flex flex-col h-screen w-screen overflow-hidden bg-[var(--nature-shell)] text-slate-800 dark:text-slate-100 select-none"
    :style="vantThemeVars"
  >
    <!-- 主体页面切换 -->
    <div class="flex-1 min-h-0 overflow-hidden">
      <MobileFilesTab
        v-show="activeTab === 'files'"
        :fn="fn"
        @pick-upload="triggerFilePicker"
        @play-audio="playAudioFile"
      />
      <MobileTransferTab
        v-show="activeTab === 'transfer'"
        :tasks="uploadTasks"
        :target-dir-label="uploadTargetLabel"
        @pick-upload="triggerFilePicker"
        @clear-finished="clearFinishedUploads"
      />
      <MobileClipboardTab v-show="activeTab === 'clipboard'" />
    </div>

    <!-- 轻量悬浮音频播放条（位于底部 Tabbar 上方） -->
    <div
      v-if="playingAudioFile"
      class="fixed left-3 right-3 z-30 rounded-2xl bg-[var(--nature-surface)]/95 backdrop-blur-md shadow-lg px-3.5 py-2.5 flex items-center gap-3 ring-1 ring-black/5 dark:ring-white/10"
      style="bottom: calc(58px + env(safe-area-inset-bottom));"
    >
      <div class="w-9 h-9 rounded-xl bg-[var(--nature-accent-wash)] text-primary flex items-center justify-center shrink-0">
        <Music :size="16" />
      </div>
      <div class="min-w-0 flex-1">
        <div class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate">
          {{ playingAudioFile.music_meta?.title || playingAudioFile.name }}
        </div>
        <div class="text-[11px] text-slate-400 truncate mt-0.5">
          {{ playingAudioFile.music_meta?.artist || "正在播放" }}
        </div>
      </div>
      <button
        type="button"
        class="w-8 h-8 rounded-full bg-primary text-white flex items-center justify-center shrink-0 active:opacity-80"
        @click="toggleAudioPlay"
      >
        <Pause v-if="isAudioPlaying" :size="14" />
        <Play v-else :size="14" />
      </button>
      <button
        type="button"
        class="w-7 h-7 rounded-full text-slate-400 flex items-center justify-center shrink-0 active:opacity-70"
        @click="closeAudioPlayer"
      >
        <X :size="15" />
      </button>
    </div>

    <audio
      ref="audioElRef"
      :src="playingAudioUrl"
      autoplay
      @play="isAudioPlaying = true"
      @pause="isAudioPlaying = false"
      @ended="isAudioPlaying = false"
    ></audio>

    <!-- 隐藏的文件选择器（相册媒体 / 任意文件） -->
    <input
      ref="mediaInputRef"
      type="file"
      accept="image/*,video/*"
      multiple
      class="hidden"
      @change="onFilesSelected"
    />
    <input
      ref="anyInputRef"
      type="file"
      multiple
      class="hidden"
      @change="onFilesSelected"
    />

    <!-- Vant 4 底部 3 Tab 导航 -->
    <van-tabbar v-model="activeTab" fixed safe-area-inset-bottom>
      <van-tabbar-item name="files">
        <template #icon>
          <FolderOpen :size="19" />
        </template>
        <span>文件</span>
      </van-tabbar-item>
      <van-tabbar-item name="transfer" :badge="uploadingCount > 0 ? uploadingCount : undefined">
        <template #icon>
          <ArrowUpDown :size="19" />
        </template>
        <span>传输</span>
      </van-tabbar-item>
      <van-tabbar-item name="clipboard">
        <template #icon>
          <ClipboardList :size="19" />
        </template>
        <span>快传</span>
      </van-tabbar-item>
    </van-tabbar>
  </div>
</template>

<script setup lang="ts">
import "vant/lib/index.css";
import { ref, computed, onMounted } from "vue";
import { Tabbar as VanTabbar, TabbarItem as VanTabbarItem, showToast } from "vant";
import { FolderOpen, ArrowUpDown, ClipboardList, Music, Play, Pause, X } from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { FileItemModel } from "../../../../core/types";
import { ApiService } from "../../../../core/services/api";
import { useThemeManager } from "../../../theme_manager";
import MobileFilesTab from "./MobileFilesTab.vue";
import MobileTransferTab from "./MobileTransferTab.vue";
import MobileClipboardTab from "./MobileClipboardTab.vue";
import type { MobileUploadTask } from "./types";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const themeManager = useThemeManager();
const activeTab = ref<"files" | "transfer" | "clipboard">("files");

const vantThemeVars = computed(() => ({
  "--van-primary-color": themeManager.currentAccent.primary,
  "--van-background": "var(--nature-shell)",
  "--van-background-2": "var(--nature-surface)",
  "--van-background-3": "var(--nature-surface-muted)",
  "--van-border-color": "var(--nature-line)",
  "--van-cell-background": "var(--nature-surface)",
  "--van-cell-group-background": "var(--nature-surface)",
  "--van-tabbar-background": "var(--nature-surface)",
  "--van-popup-background": "var(--nature-surface)",
  "--van-search-content-background": "var(--nature-surface-muted)",
}));

// 音频迷你播放状态
const audioElRef = ref<HTMLAudioElement | null>(null);
const playingAudioFile = ref<FileItemModel | null>(null);
const playingAudioUrl = ref("");
const isAudioPlaying = ref(false);

function playAudioFile(file: FileItemModel) {
  playingAudioFile.value = file;
  playingAudioUrl.value = props.fn.explorer.getFileStreamUrl(file, props.fn.devices.selectedDevice);
}

function toggleAudioPlay() {
  const el = audioElRef.value;
  if (!el) return;
  if (el.paused) {
    void el.play();
  } else {
    el.pause();
  }
}

function closeAudioPlayer() {
  audioElRef.value?.pause();
  playingAudioFile.value = null;
  playingAudioUrl.value = "";
  isAudioPlaying.value = false;
}

// 上传队列管理
const mediaInputRef = ref<HTMLInputElement | null>(null);
const anyInputRef = ref<HTMLInputElement | null>(null);
const uploadTasks = ref<MobileUploadTask[]>([]);

const uploadingCount = computed(() => uploadTasks.value.filter((t) => t.status === "uploading").length);

const uploadTargetDir = computed(() => {
  if (!props.fn.explorer.activeMount && props.fn.explorer.currentPath && props.fn.explorer.isWritable) {
    return props.fn.explorer.currentPath;
  }
  return undefined;
});

const uploadTargetLabel = computed(() => {
  if (uploadTargetDir.value) return uploadTargetDir.value;
  return `${props.fn.devices.localDevice.name} · 默认接收目录`;
});

function triggerFilePicker(mode: "media" | "any") {
  if (mode === "media") {
    mediaInputRef.value?.click();
  } else {
    anyInputRef.value?.click();
  }
}

async function onFilesSelected(e: Event) {
  const input = e.target as HTMLInputElement;
  const files = input.files ? Array.from(input.files) : [];
  if (files.length === 0) return;
  input.value = "";

  const targetDir = uploadTargetDir.value;
  const targetLabel = uploadTargetLabel.value;
  activeTab.value = "transfer";
  showToast(`开始上传 ${files.length} 个文件`);

  for (const file of files) {
    const task: MobileUploadTask = {
      id: `${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
      name: file.name,
      size: file.size,
      sent: 0,
      progress: 0,
      speed: 0,
      targetLabel,
      status: "uploading",
    };
    uploadTasks.value.unshift(task);
    const reactiveTask = uploadTasks.value[0];

    try {
      const ok = await ApiService.uploadChunkedFile(
        file,
        targetDir,
        ApiService.getBaseUrl(),
        (sent, total, speed) => {
          reactiveTask.sent = sent;
          reactiveTask.speed = speed;
          reactiveTask.progress = total > 0 ? Math.min(100, Math.round((sent / total) * 100)) : 100;
        }
      );
      reactiveTask.status = ok ? "done" : "error";
      reactiveTask.progress = ok ? 100 : reactiveTask.progress;
      if (!ok) reactiveTask.error = "上传未确认完成";
    } catch (err: any) {
      reactiveTask.status = "error";
      reactiveTask.error = err?.message || "上传失败";
    }
  }

  if (props.fn.explorer.currentPath) {
    void props.fn.explorer.browse(props.fn.devices.selectedDevice, props.fn.explorer.currentPath);
  }
}

function clearFinishedUploads() {
  uploadTasks.value = uploadTasks.value.filter((t) => t.status === "uploading");
}

onMounted(() => {
  void props.fn.explorer.loadLocalDrives(props.fn.devices.localDevice);
});
</script>

<style>
.nature-mobile-root {
  --nature-shell: #f5f6f8;
  --nature-surface: #ffffff;
  --nature-surface-muted: #eef0f4;
  --nature-line: rgba(15, 23, 42, 0.08);
  --nature-hover: rgba(15, 23, 42, 0.04);
  --nature-accent-wash: color-mix(in srgb, var(--van-primary-color, #0055fb) 12%, transparent);
}

.dark .nature-mobile-root {
  --nature-shell: #0f1115;
  --nature-surface: #1a1d24;
  --nature-surface-muted: #252934;
  --nature-line: rgba(255, 255, 255, 0.08);
  --nature-hover: rgba(255, 255, 255, 0.06);
  --nature-accent-wash: color-mix(in srgb, var(--van-primary-color, #0055fb) 22%, transparent);
}

.nature-mobile-root .van-icon {
  font-family: vant-icon !important;
}

.nature-mobile-root .van-cell-group--inset {
  box-shadow: 0 1px 2px rgba(15, 23, 42, 0.04);
}
</style>
