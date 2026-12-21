<template>
  <!-- 播放器处于开启状态 -->
  <div v-if="fn.audio.isVisible" class="select-none font-sans">
    <!-- A. 最小化浮动黑胶胶囊模式 (当用户折叠底栏时) -->
    <Transition
      enter-active-class="transition duration-250 ease-out"
      enter-from-class="scale-90 opacity-0 translate-y-3"
      enter-to-class="scale-100 opacity-100 translate-y-0"
      leave-active-class="transition duration-200 ease-in"
      leave-from-class="scale-100 opacity-100 translate-y-0"
      leave-to-class="scale-90 opacity-0 translate-y-3"
    >
      <div
        v-if="fn.audio.isMinimized"
        class="fixed left-6 bottom-5 z-45 flex items-center space-x-2 px-3 py-2 rounded-full bg-slate-950/85 dark:bg-slate-900/90 text-white backdrop-blur-xl border border-primary-500/30 shadow-2xl hover:border-primary-500/60 transition-all cursor-pointer group"
        @click="fn.audio.toggleMinimized"
      >
        <!-- 微型圆角流光方卡封面 -->
        <div
          class="w-6 h-6 rounded-lg bg-slate-900 border border-white/15 flex items-center justify-center shrink-0 relative overflow-hidden shadow-inner"
        >
          <img
            v-if="fn.audio.currentTrack?.thumbnail_url"
            :src="fn.audio.currentTrack.thumbnail_url"
            class="w-full h-full object-cover object-top select-none"
          />
          <div
            v-else
            class="w-full h-full flex items-center justify-center"
            style="background: linear-gradient(135deg, var(--theme-primary-30, rgba(94,145,66,0.35)), rgba(15,23,42,0.95));"
          >
            <span class="w-2 h-2 rounded-full bg-primary-accent" :class="{ 'animate-pulse': fn.audio.isPlaying }"></span>
          </div>
        </div>

        <!-- 歌曲名称 -->
        <span class="text-xs font-medium max-w-[140px] truncate text-slate-100 group-hover:text-primary-accent transition-colors">
          {{ fn.audio.currentTrack?.name || t('audioBar.notPlaying') }}
        </span>

        <!-- 播放/暂停快捷按钮 -->
        <button
          class="p-1 rounded-full text-slate-300 hover:text-white hover:bg-white/10 transition-colors"
          :title="fn.audio.isPlaying ? t('fullPlayer.pauseTip') : t('fullPlayer.playTip')"
          @click.stop="fn.audio.togglePlay"
        >
          <Pause v-if="fn.audio.isPlaying" :size="13" />
          <Play v-else :size="13" />
        </button>

        <!-- 展开按钮 -->
        <button
          class="p-1 rounded-full text-slate-400 hover:text-white hover:bg-white/10 transition-colors"
          :title="t('audioBar.expandConsoleTip')"
          @click.stop="fn.audio.toggleMinimized"
        >
          <Maximize2 :size="12" />
        </button>

        <!-- 关闭按钮 -->
        <button
          class="p-1 rounded-full text-slate-400 hover:text-rose-400 hover:bg-white/10 transition-colors"
          :title="t('audioBar.closePlayerTip')"
          @click.stop="fn.audio.close"
        >
          <X :size="12" />
        </button>
      </div>
    </Transition>

    <!-- B. 正常底部常驻 Dock 栏模式 -->
    <Transition
      enter-active-class="transition duration-300 ease-out"
      enter-from-class="translate-y-full opacity-0"
      enter-to-class="translate-y-0 opacity-100"
      leave-active-class="transition duration-250 ease-in"
      leave-from-class="translate-y-0 opacity-100"
      leave-to-class="translate-y-full opacity-0"
    >
      <div
        v-if="!fn.audio.isMinimized"
        class="relative w-full h-[68px] bg-white/92 dark:bg-slate-900/95 backdrop-blur-2xl border-t border-slate-200/80 dark:border-slate-800 shadow-2xl flex items-center px-4 shrink-0 z-30 transition-all"
      >
        <!-- 1. 顶部全局进度条 (极细高灵敏度，支持点击与悬浮拖动) -->
        <div
          class="absolute top-0 inset-x-0 h-1.5 -translate-y-1/2 group cursor-pointer z-40 flex items-center"
          @click="handleProgressClick"
        >
          <div class="w-full h-1 bg-slate-200/80 dark:bg-slate-750 group-hover:h-1.5 transition-all relative overflow-hidden">
            <!-- 播放进度缓冲填色 -->
            <div
              class="h-full bg-gradient-to-r from-primary to-primary-accent transition-[width] duration-100 ease-linear relative"
              :style="{ width: `${fn.audio.progressPercent}%` }"
            >
              <!-- 悬浮圆钮 -->
              <div
                class="absolute right-0 top-1/2 -translate-y-1/2 w-3 h-3 rounded-full bg-white border-2 border-primary shadow-sm opacity-0 group-hover:opacity-100 transition-opacity"
              ></div>
            </div>
          </div>
        </div>

        <!-- 2. 左侧：曲目元数据与圆角流光方卡封面 (点击封面进入全窗播放器) -->
        <div class="flex items-center space-x-3.5 min-w-0 w-1/4 max-w-[320px]">
          <!-- Apple Music 风格圆角方卡封面 -->
          <div
            class="relative shrink-0 cursor-pointer group"
            @click="fn.audio.openFullScreen"
            :title="t('audioBar.expandFullscreenTip')"
          >
            <div
              class="w-11 h-11 rounded-xl bg-gradient-to-br from-slate-900 via-slate-800 to-slate-950 border border-slate-200/60 dark:border-slate-700/80 flex items-center justify-center shadow-md transition-all duration-300 overflow-hidden relative"
              :class="fn.audio.isPlaying ? 'scale-100 shadow-primary-sm' : 'scale-95 opacity-90'"
            >
              <!-- 若有封面则显示图片，无封面则为极光渐变声波律动柱 -->
              <img
                v-if="fn.audio.currentTrack?.thumbnail_url"
                :src="fn.audio.currentTrack.thumbnail_url"
                :alt="fn.audio.currentTrack.name"
                class="w-full h-full object-cover object-top select-none"
              />
              <div
                v-else
                class="w-full h-full flex items-center justify-center space-x-0.5"
                style="background: linear-gradient(135deg, var(--theme-primary-20, rgba(94,145,66,0.22)), rgba(15,23,42,0.92));"
              >
                <span class="w-1 rounded-full bg-primary-accent transition-all" :class="fn.audio.isPlaying ? 'h-3.5 animate-pulse' : 'h-2 opacity-60'"></span>
                <span class="w-1 rounded-full bg-primary-accent transition-all" :class="fn.audio.isPlaying ? 'h-5 animate-pulse delay-75' : 'h-3 opacity-60'"></span>
                <span class="w-1 rounded-full bg-primary-accent transition-all" :class="fn.audio.isPlaying ? 'h-3 animate-pulse delay-150' : 'h-2 opacity-60'"></span>
              </div>

              <!-- 悬浮微暗罩提示可点击进入全屏 -->
              <div class="absolute inset-0 bg-black/35 opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center rounded-xl">
                <Maximize2 :size="14" class="text-white" />
              </div>
            </div>
            <!-- 加载转圈动画 -->
            <div
              v-if="fn.audio.isLoading"
              class="absolute inset-0 rounded-xl bg-black/40 flex items-center justify-center"
            >
              <Loader2 :size="16" class="text-white animate-spin" />
            </div>
          </div>

          <!-- 歌曲名、格式徽标、大小与来源设备 -->
          <div class="min-w-0 flex-1">
            <div class="flex items-center space-x-2">
              <span
                class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate"
                :title="fn.audio.currentTrack?.name"
              >
                {{ fn.audio.currentTrack?.name || t('audioBar.unknownAudio') }}
              </span>
              <span
                v-if="fn.audio.currentTrackFormat"
                class="px-1.5 py-0.5 rounded-md text-[10px] font-mono font-bold shrink-0 text-primary"
                style="background-color: var(--theme-primary-15); border: 1px solid var(--theme-primary-30);"
              >
                {{ fn.audio.currentTrackFormat }}
              </span>
            </div>

            <div class="flex items-center space-x-2 text-[11px] text-slate-400 dark:text-slate-500 mt-0.5">
              <span>{{ fn.audio.currentTrackSize }}</span>
              <span class="text-slate-300 dark:text-slate-600">·</span>
              <span class="truncate" :title="deviceSourceText">
                {{ deviceSourceText }}
              </span>
            </div>
          </div>
        </div>

        <!-- 3. 中间：播放核心控制台与时间指示 -->
        <div class="flex-1 flex items-center justify-center space-x-4">
          <!-- 当前进度时间 -->
          <span class="text-[11px] font-mono text-slate-500 dark:text-slate-400 w-10 text-right select-none">
            {{ formatAudioTime(fn.audio.currentTime) }}
          </span>

          <!-- 循环模式切换 (列表循环/单曲循环/随机播放) -->
          <button
            class="p-2 rounded-xl text-slate-400 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
            :title="loopModeTooltip"
            @click="fn.audio.cycleLoopMode"
          >
            <Repeat1 v-if="fn.audio.loopMode === 'single'" :size="16" class="text-primary" />
            <Shuffle v-else-if="fn.audio.loopMode === 'random'" :size="16" class="text-primary" />
            <Repeat v-else :size="16" />
          </button>

          <!-- 上一首 -->
          <button
            class="p-2 rounded-xl text-slate-600 dark:text-slate-300 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors active:scale-95"
            :title="t('audioBar.prevTrackLongTip')"
            @click="fn.audio.prev"
          >
            <SkipBack :size="18" />
          </button>

          <!-- 播放 / 暂停 (跟随主题强调色主按钮) -->
          <button
            class="w-10 h-10 rounded-full bg-primary hover:bg-primary-hover text-white flex items-center justify-center shadow-primary-md transition-all active:scale-95 shrink-0"
            :title="fn.audio.isPlaying ? t('fullPlayer.pauseTip') : t('fullPlayer.playTip')"
            @click="fn.audio.togglePlay"
          >
            <Pause v-if="fn.audio.isPlaying" :size="19" class="fill-current" />
            <Play v-else :size="19" class="fill-current translate-x-0.5" />
          </button>

          <!-- 下一首 -->
          <button
            class="p-2 rounded-xl text-slate-600 dark:text-slate-300 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors active:scale-95"
            :title="t('fullPlayer.nextTrackTip')"
            @click="fn.audio.next"
          >
            <SkipForward :size="18" />
          </button>

          <!-- 收藏/喜欢按钮 (♡ / ♥) -->
          <button
            class="p-2 rounded-xl transition-all active:scale-90 cursor-pointer"
            :class="
              isCurrentFavorited
                ? 'text-rose-500 hover:bg-rose-500/10'
                : 'text-slate-400 hover:text-rose-500 hover:bg-slate-100 dark:hover:bg-slate-800'
            "
            :title="isCurrentFavorited ? t('fullPlayer.unfavoriteTip') : t('fullPlayer.favoriteTip')"
            @click="handleToggleFavorite"
          >
            <Heart :size="16" :class="isCurrentFavorited ? 'fill-current' : ''" />
          </button>

          <!-- 音频总时长 -->
          <span class="text-[11px] font-mono text-slate-400 dark:text-slate-500 w-10 text-left select-none">
            {{ formatAudioTime(fn.audio.duration) }}
          </span>
        </div>

        <!-- 4. 右侧：词、详情、音量调节、播放列表展开与收起 -->
        <div class="flex items-center justify-end space-x-2 w-1/4 max-w-[340px]">
          <!-- 异常信息警告胶囊 -->
          <div
            v-if="fn.audio.errorMessage"
            class="flex items-center space-x-1 px-2 py-0.5 rounded-md bg-rose-500/10 text-rose-500 text-[11px] max-w-[120px] truncate"
            :title="fn.audio.errorMessage"
          >
            <AlertCircle :size="13" class="shrink-0" />
            <span class="truncate">{{ fn.audio.errorMessage }}</span>
          </div>

          <!-- 1. "词" 按钮: 进入全窗播放器 -->
          <button
            class="px-2.5 py-1 rounded-xl text-xs font-bold transition-all select-none border"
            :class="
              fn.audio.isFullScreenOpen
                ? 'bg-primary text-white border-primary shadow-primary-sm'
                : fn.audio.parsedLyrics.length > 0 || fn.audio.currentTrack?.has_lyrics
                ? 'text-primary border-primary-300 bg-primary-light'
                : 'text-slate-500 dark:text-slate-400 border-transparent hover:bg-slate-100 dark:hover:bg-slate-800'
            "
            :title="t('audioBar.fullscreenLyricsTip')"
            @click="fn.audio.openFullScreen"
          >
            {{ t('audioBar.lyricsChar') }}
          </button>

          <!-- 2. "详情" 按钮: 展示右侧抽屉详情内容 -->
          <button
            class="p-2 rounded-xl text-slate-500 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
            :class="{ 'text-primary bg-primary-light': fn.audio.isDetailsOpen }"
            :title="t('fullPlayer.trackDetailsTip')"
            @click="fn.audio.currentTrack && fn.audio.openDetails(fn.audio.currentTrack)"
          >
            <Info :size="17" />
          </button>

          <!-- 音量控制按钮 (点击呼出纵向调节 Popover，不触发静音) -->
          <button
            class="p-2 rounded-xl text-slate-500 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
            :title="t('audioBar.adjustVolumeTip')"
            @click="toggleVolumePopover"
          >
            <VolumeX v-if="fn.audio.isMuted || fn.audio.volume === 0" :size="17" class="text-rose-400" />
            <Volume1 v-else-if="fn.audio.volume < 0.5" :size="17" />
            <Volume2 v-else :size="17" />
          </button>

          <!-- 播放队列切换按钮 (带数量角标) -->
          <button
            class="relative p-2 rounded-xl text-slate-500 hover:text-primary transition-colors"
            :class="fn.audio.isExpanded ? 'bg-primary-light text-primary' : 'hover:bg-slate-100 dark:hover:bg-slate-800'"
            :title="t('fullPlayer.playQueueTip')"
            @click="fn.audio.toggleExpanded"
          >
            <ListMusic :size="17" />
            <span
              v-if="fn.audio.playlist.length > 0"
              class="absolute -top-0.5 -right-0.5 px-1 min-w-[15px] h-[15px] rounded-full text-[9px] font-mono font-bold bg-primary text-white flex items-center justify-center shadow-xs"
            >
              {{ fn.audio.playlist.length }}
            </span>
          </button>

          <!-- 最小化为浮动胶囊 -->
          <button
            class="p-2 rounded-xl text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
            :title="t('audioBar.minimizeCapsuleTip')"
            @click="fn.audio.toggleMinimized"
          >
            <ChevronDown :size="17" />
          </button>

          <!-- 关闭播放器 -->
          <button
            class="p-2 rounded-xl text-slate-400 hover:text-rose-500 hover:bg-rose-500/10 transition-colors"
            :title="t('audioBar.closePlayerEscTip')"
            @click="fn.audio.close"
          >
            <X :size="17" />
          </button>
        </div>
      </div>
    </Transition>

    <!-- C. 播放队列抽屉 (向上呼出浮窗，深浅自适应磨砂玻璃) -->
    <Transition
      enter-active-class="transition duration-250 ease-out"
      enter-from-class="opacity-0 translate-y-4 scale-95"
      enter-to-class="opacity-100 translate-y-0 scale-100"
      leave-active-class="transition duration-200 ease-in"
      leave-from-class="opacity-100 translate-y-0 scale-100"
      leave-to-class="opacity-0 translate-y-4 scale-95"
    >
      <div
        v-if="fn.audio.isExpanded && !fn.audio.isMinimized"
        class="fixed right-4 bottom-[76px] w-88 max-h-[420px] rounded-2xl bg-white/95 dark:bg-slate-900/95 backdrop-blur-2xl border border-slate-200 dark:border-slate-800 shadow-2xl z-40 flex flex-col overflow-hidden"
      >
        <!-- 抽屉头部 -->
        <div class="px-3.5 py-2.5 border-b border-slate-100 dark:border-slate-800 flex items-center justify-between bg-slate-50/70 dark:bg-slate-850/70">
          <div class="flex items-center space-x-1.5 text-xs font-semibold text-slate-800 dark:text-slate-100">
            <ListMusic :size="15" class="text-primary" />
            <span>{{ t('audioBar.queueTitle', { count: fn.audio.playlist.length }) }}</span>
          </div>

          <div class="flex items-center space-x-1">
            <button
              class="text-[11px] text-slate-400 hover:text-rose-500 px-2 py-0.5 rounded-md hover:bg-slate-200/50 dark:hover:bg-slate-700/50 transition-colors"
              :title="t('audioBar.clearQueueTip')"
              @click="fn.audio.clearPlaylist"
            >
              {{ t('audioBar.clearBtn') }}
            </button>
            <button
              class="p-1 rounded-lg text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 transition-colors"
              @click="fn.audio.isExpanded = false"
            >
              <X :size="14" />
            </button>
          </div>
        </div>

        <!-- 曲目列表 -->
        <div class="flex-1 overflow-y-auto p-1.5 space-y-1 divide-y divide-transparent">
          <div
            v-for="(item, index) in fn.audio.playlist"
            :key="item.path"
            class="group flex items-center justify-between p-2 rounded-xl text-xs transition-colors cursor-pointer"
            :class="[
              index === fn.audio.currentIndex
                ? 'bg-primary-light text-primary font-medium'
                : 'hover:bg-slate-100/80 dark:hover:bg-slate-800/80 text-slate-700 dark:text-slate-300'
            ]"
            @click="fn.audio.playTrackAtIndex(index)"
          >
            <!-- 左侧：播放指示器 + 歌名 -->
            <div class="flex items-center space-x-2.5 min-w-0 pr-2">
              <div class="w-4 flex items-center justify-center shrink-0">
                <span
                  v-if="index === fn.audio.currentIndex && fn.audio.isPlaying"
                  class="flex space-x-0.5 items-end h-3"
                >
                  <span class="w-0.5 h-3 bg-primary animate-pulse"></span>
                  <span class="w-0.5 h-2 bg-primary animate-pulse delay-75"></span>
                  <span class="w-0.5 h-2.5 bg-primary animate-pulse delay-150"></span>
                </span>
                <span
                  v-else-if="index === fn.audio.currentIndex"
                  class="w-1.5 h-1.5 rounded-full bg-primary"
                ></span>
                <span v-else class="text-[10px] font-mono text-slate-400">{{ index + 1 }}</span>
              </div>

              <span class="truncate" :title="item.name">{{ item.name }}</span>
            </div>

            <!-- 右侧：大小 + 移除单曲 -->
            <div class="flex items-center space-x-2 shrink-0">
              <span class="text-[10px] font-mono text-slate-400">{{ formatBytes(item.size || 0) }}</span>
              <button
                class="opacity-0 group-hover:opacity-100 p-1 rounded-md text-slate-400 hover:text-rose-500 hover:bg-rose-500/10 transition-all"
                :title="t('audioBar.removeFromQueueTip')"
                @click.stop="fn.audio.removeFromPlaylist(index)"
              >
                <Trash2 :size="12" />
              </button>
            </div>
          </div>
        </div>
      </div>
    </Transition>

    <!-- D. 音量纵向滑块调节 Popover 弹窗 (点击音量按钮唤出，不切静音) -->
    <Popover ref="volumePopover">
      <div class="flex flex-col items-center py-2 px-1 select-none w-14">
        <!-- 实时音量百分比提示 -->
        <span class="text-xs font-mono font-bold text-primary mb-3">
          {{ volumePercent }}%
        </span>

        <!-- 纵向滑块容器 -->
        <div class="h-28 flex items-center justify-center my-1">
          <Slider
            v-model="volumePercent"
            orientation="vertical"
            :min="0"
            :max="100"
            :step="1"
            class="h-28"
          />
        </div>

        <!-- 底部快速静音/取消静音按钮 -->
        <button
          class="mt-3 p-1.5 rounded-lg text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
          :title="fn.audio.isMuted ? t('fullPlayer.unmuteTip') : t('fullPlayer.quickMuteTip')"
          @click="fn.audio.toggleMute"
        >
          <VolumeX v-if="fn.audio.isMuted || fn.audio.volume === 0" :size="15" class="text-rose-400" />
          <Volume2 v-else :size="15" />
        </button>
      </div>
    </Popover>
  </div>
</template>

<script setup lang="ts">
import { ref, computed } from "vue";
import Popover from "primevue/popover";
import Slider from "primevue/slider";
import {
  Play,
  Pause,
  SkipBack,
  SkipForward,
  Repeat,
  Repeat1,
  Shuffle,
  Volume2,
  Volume1,
  VolumeX,
  ListMusic,
  Info,
  X,
  ChevronDown,
  Maximize2,
  Trash2,
  AlertCircle,
  Loader2,
  Heart,
} from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { formatAudioTime } from "../../../../core/stores/audio";
import { formatBytes } from "../../../../core/utils/format";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const volumePopover = ref();

const isCurrentFavorited = computed(() => {
  const audioStore = props.fn.audio as any;
  if (typeof audioStore.isTrackFavorited === "function") {
    return audioStore.isTrackFavorited(props.fn.audio.currentTrack, props.fn.audio.targetDevice);
  }
  return false;
});

function handleToggleFavorite() {
  const audioStore = props.fn.audio as any;
  if (typeof audioStore.toggleFavorite === "function") {
    audioStore.toggleFavorite(props.fn.audio.currentTrack, props.fn.audio.targetDevice);
  }
}

function toggleVolumePopover(event: Event) {
  volumePopover.value?.toggle(event);
}

const volumePercent = computed({
  get: () => Math.round((props.fn.audio.volume || 0) * 100),
  set: (val: number) => {
    props.fn.audio.setVolume(val / 100);
  },
});

// 设备来源文本
const deviceSourceText = computed(() => {
  const dev = props.fn.audio.targetDevice;
  if (!dev || dev.is_local) {
    return t("audioBar.localFileSource");
  }
  return t("fullPlayer.fromNodeSource", { name: dev.name || dev.ip });
});

// 循环模式提示文案
const loopModeTooltip = computed(() => {
  switch (props.fn.audio.loopMode) {
    case "single":
      return t("fullPlayer.loopSingleTip");
    case "random":
      return t("fullPlayer.loopRandomTip");
    default:
      return t("fullPlayer.loopListTip");
  }
});

// 点击进度条跳转
function handleProgressClick(e: MouseEvent) {
  const target = e.currentTarget as HTMLElement;
  const rect = target.getBoundingClientRect();
  const clickX = e.clientX - rect.left;
  const percent = Math.max(0, Math.min(clickX / rect.width, 1));
  const targetSec = percent * (props.fn.audio.duration || 0);
  props.fn.audio.seek(targetSec);
}
</script>

<style scoped>
@keyframes spin-slow {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}

.animate-spin-slow {
  animation: spin-slow 12s linear infinite;
}
</style>
