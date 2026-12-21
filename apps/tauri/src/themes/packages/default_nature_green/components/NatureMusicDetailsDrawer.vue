<template>
  <Transition
    enter-active-class="transition duration-300 ease-out"
    enter-from-class="translate-x-full opacity-0"
    enter-to-class="translate-x-0 opacity-100"
    leave-active-class="transition duration-200 ease-in"
    leave-from-class="translate-x-0 opacity-100"
    leave-to-class="translate-x-full opacity-0"
  >
    <div
      v-if="fn.audio.isDetailsOpen && file"
      class="fixed right-0 top-0 bottom-0 w-96 max-w-[90vw] bg-white/95 dark:bg-slate-900/95 backdrop-blur-2xl border-l border-slate-200 dark:border-slate-800 shadow-2xl z-50 flex flex-col select-none font-sans"
    >
      <!-- 1. 顶部栏 -->
      <div class="px-5 py-4 border-b border-slate-200/80 dark:border-slate-800 flex items-center justify-between">
        <div class="flex items-center space-x-2">
          <div class="w-2 h-2 rounded-full bg-primary animate-pulse"></div>
          <span class="text-sm font-bold text-slate-800 dark:text-slate-100">{{ t('musicDrawer.title') }}</span>
        </div>

        <button
          class="p-1.5 rounded-xl text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
          :title="t('mediaPreview.closeEscTip')"
          @click="fn.audio.closeDetails"
        >
          <X :size="18" />
        </button>
      </div>

      <!-- 2. 中间滚动内容区域 -->
      <div class="flex-1 overflow-y-auto p-5 space-y-5">
        <!-- 2.1 大尺寸专辑封面海报 -->
        <div class="flex flex-col items-center">
          <div class="relative w-44 h-44 rounded-2xl overflow-hidden shadow-xl border border-slate-200/80 dark:border-slate-700/80 bg-slate-100 dark:bg-slate-800 flex items-center justify-center">
            <img
              v-if="file.thumbnail_url"
              :src="file.thumbnail_url"
              :alt="file.name"
              class="w-full h-full object-cover object-top select-none"
            />
            <NatureAudioIcon
              v-else
              :name="file.name"
              :size="110"
            />

            <!-- 格式角标 -->
            <div class="absolute bottom-2 right-2 px-2 py-0.5 rounded-md text-[10px] font-mono font-bold bg-black/65 text-primary-accent backdrop-blur-xs border border-white/15">
              {{ formatTag }}
            </div>
          </div>

          <!-- 歌名与艺术家 -->
          <h3 class="text-base font-bold text-slate-900 dark:text-slate-100 mt-3.5 text-center px-2 truncate w-full" :title="file.name">
            {{ displayTitle }}
          </h3>
          <p class="text-xs text-slate-400 dark:text-slate-500 mt-0.5 text-center">
            {{ displayArtist }}
          </p>
        </div>

        <!-- 2.2 核心操作：跟随主题色【立即播放】胶囊按钮 -->
        <button
          class="w-full py-3 px-4 rounded-xl font-semibold text-sm flex items-center justify-center space-x-2 transition-all shadow-primary-md active:scale-98 bg-primary hover:bg-primary-hover text-white"
          @click="handlePlayToggle"
        >
          <Pause v-if="isCurrentPlaying" :size="18" class="fill-current" />
          <Play v-else :size="18" class="fill-current translate-x-0.5" />
          <span>{{ isCurrentPlaying ? t('musicDrawer.isPlayingBtn') : t('musicDrawer.playNowBtn') }}</span>
        </button>

        <!-- 2.3 技术参数卡片 -->
        <div class="p-3.5 rounded-xl bg-slate-50 dark:bg-slate-800/60 border border-slate-200/60 dark:border-slate-700/60 space-y-2 text-xs">
          <div class="flex items-center justify-between">
            <span class="text-slate-400">{{ t('musicDrawer.audioFormatLabel') }}</span>
            <span class="font-mono font-medium text-slate-700 dark:text-slate-200">{{ formatTag }}</span>
          </div>
          <div class="flex items-center justify-between">
            <span class="text-slate-400">{{ t('musicDrawer.fileSizeLabel') }}</span>
            <span class="font-mono text-slate-700 dark:text-slate-200">{{ formatBytes(file.size) }}</span>
          </div>
          <div class="flex items-center justify-between">
            <span class="text-slate-400">{{ t('musicDrawer.mtimeLabel') }}</span>
            <span class="font-mono text-slate-700 dark:text-slate-200">{{ formatDate(file.modified_at) }}</span>
          </div>
          <div class="flex items-center justify-between">
            <span class="text-slate-400">{{ t('musicDrawer.lyricsStatusLabel') }}</span>
            <span
              class="font-medium"
              :class="file.has_lyrics || fn.audio.currentLyricsText ? 'text-primary' : 'text-slate-400'"
            >
              {{ file.has_lyrics || fn.audio.currentLyricsText ? t('musicDrawer.lyricsLinked') : t('musicDrawer.noLocalLyrics') }}
            </span>
          </div>
        </div>

        <!-- 2.4 沉浸式歌词预览区 -->
        <div class="space-y-2">
          <div class="flex items-center justify-between">
            <span class="text-xs font-semibold text-slate-700 dark:text-slate-200">{{ t('musicDrawer.lyricsPreviewTitle') }}</span>
            <button
              v-if="!file.has_lyrics && !fn.audio.currentLyricsText"
              class="text-[11px] text-primary hover:opacity-80 flex items-center space-x-1"
              @click="fn.audio.loadLyricsForTrack(file)"
            >
              <RotateCw :size="12" :class="{ 'animate-spin': fn.audio.isLoadingLyrics }" />
              <span>{{ t('musicDrawer.searchOnlineBtn') }}</span>
            </button>
          </div>

          <!-- 歌词内容滚动容器 -->
          <div class="h-48 p-3 rounded-xl bg-slate-100/70 dark:bg-slate-850 border border-slate-200/60 dark:border-slate-700/60 overflow-y-auto text-xs font-mono leading-relaxed select-text">
            <div v-if="fn.audio.isLoadingLyrics" class="h-full flex items-center justify-center text-slate-400">
              <Loader2 :size="18" class="animate-spin text-primary mr-2" />
              <span>{{ t('musicDrawer.matchingLyrics') }}</span>
            </div>

            <div v-else-if="formattedLyricsLines.length > 0" class="space-y-1.5 text-center">
              <p
                v-for="(line, idx) in formattedLyricsLines"
                :key="idx"
                class="text-slate-600 dark:text-slate-300 py-0.5 hover:text-primary transition-colors"
              >
                {{ line }}
              </p>
            </div>

            <div v-else class="h-full flex flex-col items-center justify-center text-slate-400 text-center py-4">
              <FileQuestion :size="24" class="text-slate-400 mb-1.5" />
              <p class="text-[11px]">{{ t('musicDrawer.noLocalLyricsHint') }}</p>
              <button
                class="mt-2 px-2.5 py-1 rounded-md text-[11px] font-medium text-primary transition-colors"
                style="background-color: var(--theme-primary-15);"
                @click="fn.audio.loadLyricsForTrack(file)"
              >
                {{ t('musicDrawer.matchOnlineBtn') }}
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- 3. 底部快捷操作 -->
      <div class="px-5 py-3 border-t border-slate-200/80 dark:border-slate-800 flex items-center justify-between text-xs bg-slate-50/70 dark:bg-slate-850/70">
        <button
          v-if="isLocalDevice"
          class="flex items-center space-x-1.5 text-slate-500 hover:text-primary transition-colors"
          @click="handleOpenInFolder"
        >
          <FolderOpen :size="15" />
          <span>{{ t('mediaPreview.openFolderTip') }}</span>
        </button>
        <span v-else class="text-slate-400">{{ t('musicDrawer.lanPeerFile') }}</span>

        <button
          class="px-3 py-1.5 rounded-lg text-slate-500 hover:text-slate-800 dark:hover:text-slate-100 hover:bg-slate-200/60 dark:hover:bg-slate-700/60 transition-colors"
          @click="fn.audio.closeDetails"
        >
          {{ t('common.close') }}
        </button>
      </div>
    </div>
  </Transition>
</template>

<script setup lang="ts">
import { computed } from "vue";
import {
  X,
  Play,
  Pause,
  FolderOpen,
  Loader2,
  FileQuestion,
  RotateCw,
} from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { FileItemModel } from "../../../../core/types";
import { formatBytes, formatDate } from "../../../../core/utils/format";
import NatureAudioIcon from "../icons/NatureAudioIcon.vue";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const file = computed<FileItemModel | null>(() => props.fn.audio.detailsTrack);

const formatTag = computed(() => {
  return file.value?.name.split(".").pop()?.toUpperCase() || "AUDIO";
});

const displayTitle = computed(() => {
  if (!file.value) return "";
  const stem = file.value.name.replace(/\.[^/.]+$/, "");
  return stem.replace(/^(\d+[\.\s\-_]+)/, "");
});

const displayArtist = computed(() => {
  if (!file.value) return "";
  if (file.value.music_meta?.artist) {
    return file.value.music_meta.artist;
  }
  const stem = file.value.name.replace(/\.[^/.]+$/, "");
  if (stem.includes(" - ")) {
    return stem.split(" - ")[0].trim();
  }
  return t("fullPlayer.unknownArtist");
});

const isCurrentPlaying = computed(() => {
  return (
    props.fn.audio.isPlaying &&
    props.fn.audio.currentTrack?.path === file.value?.path
  );
});

const isLocalDevice = computed(() => {
  const dev = props.fn.devices.selectedDevice;
  return !dev || dev.is_local;
});

// 格式化解析 LRC 文本（去除时间轴标签，或者逐行呈现）
const formattedLyricsLines = computed(() => {
  const text = props.fn.audio.currentLyricsText;
  if (!text) return [];
  const lines = text.split("\n");
  const result: string[] = [];
  for (const line of lines) {
    const cleaned = line.replace(/\[\d{2}:\d{2}\.\d{2,3}\]/g, "").trim();
    if (cleaned && !cleaned.startsWith("[ti:") && !cleaned.startsWith("[ar:") && !cleaned.startsWith("[al:")) {
      result.push(cleaned);
    }
  }
  return result;
});

function handlePlayToggle() {
  if (!file.value) return;
  if (isCurrentPlaying.value) {
    props.fn.audio.pause();
  } else {
    const audioCandidates = (props.fn.explorer.filteredFiles.length > 0 ? props.fn.explorer.filteredFiles : props.fn.explorer.files)
      .filter((f: any) => f.name.toLowerCase().match(/\.(mp3|flac|wav|aac|ogg|m4a|ape|wma)$/));
    props.fn.audio.playFile(file.value, audioCandidates, props.fn.devices.selectedDevice);
  }
}

function handleOpenInFolder() {
  if (file.value) {
    props.fn.explorer.openInExplorer(file.value.path);
  }
}
</script>
