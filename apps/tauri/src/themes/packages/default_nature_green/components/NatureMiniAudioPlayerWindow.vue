<template>
  <div
    class="relative w-full h-full text-slate-800 flex items-center justify-between pl-1.5 pr-2 select-none overflow-hidden font-sans border-none shadow-none transition-colors duration-150 cursor-move"
    :class="isDockedInTaskbar ? 'rounded-none' : 'rounded-lg'"
    :style="
      isDockedInTaskbar
        ? {
            backgroundColor: 'transparent',
            backdropFilter: 'none',
            WebkitBackdropFilter: 'none',
          }
        : {
            backgroundColor: 'rgba(248, 249, 251, 0.90)',
            backdropFilter: 'blur(20px) saturate(180%)',
            WebkitBackdropFilter: 'blur(20px) saturate(180%)',
          }
    "
    @pointerdown="handlePointerDown"
    @pointermove="handlePointerMove"
    @pointerup="handlePointerUp"
    @pointercancel="handlePointerUp"
  >
    <!-- 1. 左侧：竖条拖拽把手(|) + 30x30 圆角小封面 + 双行「上歌名 / 下实时歌词」(复刻汽水音乐任务栏条排版) -->
    <div
      class="flex items-center space-x-2 min-w-0 flex-1 pr-1.5 cursor-move"
    >
      <!-- 最左侧竖条拖拽把手 (尺寸恒定不缩放，按住可平稳拖动) -->
      <div
        class="w-2.5 h-7 flex items-center justify-center shrink-0 cursor-grab active:cursor-grabbing group/grip"
        :title="t('miniPlayer.dragHandleTip')"
      >
        <div
          class="w-[3px] h-3.5 rounded-full bg-slate-500/75 group-hover/grip:bg-primary transition-colors"
        ></div>
      </div>

      <!-- 30x30 微型圆角封面 (点击可直接回到主窗口并定位目录，无多余描边投影) -->
      <div
        data-no-drag
        class="relative w-[30px] h-[30px] rounded-md overflow-hidden shrink-0 cursor-pointer group bg-slate-200"
        :title="t('miniPlayer.openMainLocateTip')"
        @click="restoreMainAndLocateTrack"
      >
        <img
          v-if="fn.audio.currentTrack?.thumbnail_url && !imgError"
          :src="fn.audio.currentTrack.thumbnail_url"
          :alt="displayTitle"
          class="w-full h-full object-cover object-top select-none"
          @error="imgError = true"
        />
        <div
          v-else
          class="w-full h-full flex items-center justify-center"
          style="background: linear-gradient(135deg, var(--theme-primary, #5E9142), var(--theme-accent, #8CC462));"
        >
          <Music :size="15" class="text-white/90" />
        </div>

        <!-- 悬浮展开主窗遮罩 -->
        <div class="absolute inset-0 bg-black/45 opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center">
          <Maximize2 :size="13" class="text-white" />
        </div>
      </div>

      <!-- 双行文字区：第一行浅色小字歌名，第二行加粗高亮当前实时歌词 -->
      <div class="min-w-0 flex-1 leading-tight">
        <!-- 第一行：纯净歌名 -->
        <div
          class="text-[11px] text-slate-600 truncate font-medium"
          :title="displayTitle"
        >
          {{ displayTitle }}
        </div>

        <!-- 第二行：实时同步歌词（无歌词时显示歌手与播放时间） -->
        <div
          class="text-[12px] font-bold text-slate-900 truncate mt-0.5"
          :title="currentLyricOrMeta"
        >
          {{ currentLyricOrMeta }}
        </div>
      </div>
    </div>

    <!-- 2. 右侧：汽水音乐风控制区 (上一首 + 胶囊播放/暂停 + 下一首 + 喜欢爱心 + 打开主窗定位目录) -->
    <div data-no-drag class="flex items-center space-x-0.5 shrink-0 pr-1">
      <!-- 上一首 -->
      <button
        class="w-7 h-7 rounded-lg text-slate-800 hover:bg-black/10 flex items-center justify-center transition-colors active:scale-95 cursor-pointer"
        :title="t('fullPlayer.prevTrackTip')"
        @click="fn.audio.prev"
      >
        <SkipBack :size="15" class="fill-current" />
      </button>

      <!-- 汽水音乐同款圆润胶囊播放/暂停按钮 -->
      <button
        class="w-10 h-7 rounded-full text-slate-900 flex items-center justify-center transition-all active:scale-95 shrink-0 cursor-pointer mx-0.5"
        style="background-color: rgba(15, 23, 42, 0.11);"
        :title="fn.audio.isPlaying ? t('fullPlayer.pauseTip') : t('fullPlayer.playTip')"
        @click="fn.audio.togglePlay"
      >
        <Pause v-if="fn.audio.isPlaying" :size="14" class="fill-current" />
        <Play v-else :size="14" class="fill-current translate-x-0.5" />
      </button>

      <!-- 下一首 -->
      <button
        class="w-7 h-7 rounded-lg text-slate-800 hover:bg-black/10 flex items-center justify-center transition-colors active:scale-95 cursor-pointer"
        :title="t('fullPlayer.nextTrackTip')"
        @click="fn.audio.next"
      >
        <SkipForward :size="15" class="fill-current" />
      </button>

      <!-- 收藏/喜欢按钮 (♡ / ♥) -->
      <button
        class="w-7 h-7 rounded-lg flex items-center justify-center transition-all active:scale-90 cursor-pointer"
        :class="
          isCurrentFavorited
            ? 'text-rose-500 hover:bg-rose-500/15'
            : 'text-slate-700 hover:text-rose-500 hover:bg-black/10'
        "
        :title="isCurrentFavorited ? t('fullPlayer.unfavoriteTip') : t('fullPlayer.favoriteTip')"
        @click="handleToggleFavorite"
      >
        <Heart :size="15" :class="isCurrentFavorited ? 'fill-current' : ''" />
      </button>

      <!-- 打开主窗并自动路由到当前歌曲所属设备的目录 -->
      <button
        class="w-6 h-7 rounded-lg text-slate-600 hover:text-primary hover:bg-black/10 flex items-center justify-center transition-colors cursor-pointer"
        :title="t('miniPlayer.locateMainTip')"
        @click="restoreMainAndLocateTrack"
      >
        <Maximize2 :size="13" />
      </button>
    </div>

    <!-- 右上角极小悬浮关闭按钮（点击停止播放音乐并关闭小窗） -->
    <button
      data-no-drag
      class="absolute top-0.5 right-1 w-4 h-4 rounded-full text-slate-500 hover:text-rose-500 hover:bg-black/10 flex items-center justify-center opacity-75 hover:opacity-100 transition-opacity z-30 cursor-pointer"
      :title="t('miniPlayer.closeMiniTip')"
      @click.stop="hideMiniPlayer"
    >
      <X :size="10" />
    </button>

    <!-- 3. 底部边缘极细进度条 (点击任意位置可跳转进度) -->
    <div
      data-no-drag
      class="absolute bottom-0 inset-x-0 h-1.5 group cursor-pointer z-20 flex items-end"
      :title="t('miniPlayer.seekProgressTip', { current: formatAudioTime(fn.audio.currentTime), duration: formatAudioTime(fn.audio.duration) })"
      @click="handleProgressClick"
    >
      <div class="w-full h-[2px] bg-black/10 group-hover:h-[3px] transition-all overflow-hidden">
        <div
          class="h-full bg-primary transition-[width] duration-100 ease-linear"
          :style="{ width: `${fn.audio.progressPercent}%` }"
        ></div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted } from "vue";
import {
  Play,
  Pause,
  SkipBack,
  SkipForward,
  Maximize2,
  Music,
  Heart,
  X,
} from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { formatAudioTime } from "../../../../core/stores/audio";
import { isMac } from "../../../../core/utils/platform";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

// 任务栏固定几何常量：宽度 380px，高度 42px，任务栏左侧保留 12px 边距，在 48px 任务栏内上下各留 3px 垂直居中
const PLAYER_W = 380;
const PLAYER_H = 42;
const TASKBAR_LEFT_MARGIN = 12;
const TASKBAR_VERTICAL_OFFSET = 3; // (48 - 42) / 2 = 3px 垂直居中

const isDockedInTaskbar = ref(!isMac);
let releaseCheckTimer: number | null = null;
let cachedWinRef: any = null;
let CachedLogicalPos: any = null;

// 指针拖拽状态（全程不监听 onMoved，仅在 pointerup 松开后延迟 500ms 判定位置）
let isDragging = false;
let activePointerId: number | null = null;
let dragStartScreenX = 0;
let dragStartScreenY = 0;
let dragStartWinX = 12;
let dragStartWinY = 900;
let currentWinLogicalX = 12;
let currentWinLogicalY = 900;
let latestTargetPos: { x: number; y: number } | null = null;
let isMovingWindow = false;

async function flushWindowMove() {
  if (isMovingWindow || !latestTargetPos || !cachedWinRef || !CachedLogicalPos) return;
  isMovingWindow = true;
  while (latestTargetPos && isDragging) {
    const target = latestTargetPos;
    latestTargetPos = null;
    try {
      await cachedWinRef.setPosition(new CachedLogicalPos(target.x, target.y));
    } catch (_) {}
  }
  isMovingWindow = false;
}

function handlePointerDown(e: PointerEvent) {
  if (e.button !== 0) return;
  const targetEl = e.target as HTMLElement | null;
  if (targetEl?.closest("button, [data-no-drag]")) return;

  if (releaseCheckTimer) {
    clearTimeout(releaseCheckTimer);
    releaseCheckTimer = null;
  }

  const container = e.currentTarget as HTMLElement | null;
  if (container) {
    try {
      container.setPointerCapture(e.pointerId);
    } catch (_) {}
  }

  isDragging = true;
  activePointerId = e.pointerId;
  dragStartScreenX = e.screenX;
  dragStartScreenY = e.screenY;
  dragStartWinX = currentWinLogicalX;
  dragStartWinY = currentWinLogicalY;
}

function handlePointerMove(e: PointerEvent) {
  if (!isDragging || e.pointerId !== activePointerId) return;
  const nextX = Math.round(dragStartWinX + (e.screenX - dragStartScreenX));
  const nextY = Math.round(dragStartWinY + (e.screenY - dragStartScreenY));
  currentWinLogicalX = nextX;
  currentWinLogicalY = nextY;
  latestTargetPos = { x: nextX, y: nextY };
  flushWindowMove();
}

function handlePointerUp(e: PointerEvent) {
  if (!isDragging || (activePointerId !== null && e.pointerId !== activePointerId)) return;
  isDragging = false;
  activePointerId = null;
  latestTargetPos = null;

  const container = e.currentTarget as HTMLElement | null;
  if (container && e.pointerId !== undefined) {
    try {
      container.releasePointerCapture(e.pointerId);
    } catch (_) {}
  }

  if (releaseCheckTimer) {
    clearTimeout(releaseCheckTimer);
  }

  // 鼠标松开事件后，等 500 毫秒再判定当前位置并决定是否归位，拖动过程不做任何干预
  releaseCheckTimer = window.setTimeout(async () => {
    releaseCheckTimer = null;
    if (isDragging || isMac || !cachedWinRef || !CachedLogicalPos) return;

    try {
      const { currentMonitor } = await import("@tauri-apps/api/window");
      const mon = await currentMonitor();
      const pos = await cachedWinRef.outerPosition();
      if (!mon || !pos) return;

      const scale = mon.scaleFactor || 1;
      const logicalX = pos.x / scale;
      const logicalY = pos.y / scale;
      currentWinLogicalX = logicalX;
      currentWinLogicalY = logicalY;

      const screenH = mon.size.height / scale;
      const originX = mon.position.x / scale;
      const originY = mon.position.y / scale;
      const taskbarYThreshold = originY + screenH - PLAYER_H - 20;

      if (logicalY >= taskbarYThreshold) {
        const fixedX = originX + TASKBAR_LEFT_MARGIN;
        const fixedY = originY + screenH - PLAYER_H - TASKBAR_VERTICAL_OFFSET;
        isDockedInTaskbar.value = true;
        currentWinLogicalX = fixedX;
        currentWinLogicalY = fixedY;
        await cachedWinRef.setPosition(new CachedLogicalPos(fixedX, fixedY));
      } else {
        isDockedInTaskbar.value = false;
      }
    } catch (_) {}
  }, 500);
}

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

// 组件挂载时校准为 380x42 (左侧保留 12px 边距，在 48px 任务栏内上下各留 3px 垂直居中)
onMounted(async () => {
  try {
    const { getCurrentWindow, LogicalSize, LogicalPosition, currentMonitor } = await import("@tauri-apps/api/window");
    const win = getCurrentWindow();
    cachedWinRef = win;
    CachedLogicalPos = LogicalPosition;

    const playerSize = new LogicalSize(PLAYER_W, PLAYER_H);
    try {
      await win.setShadow(false);
    } catch (_) {}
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
      const targetX = isMac ? originX + screenW - PLAYER_W - 16 : originX + TASKBAR_LEFT_MARGIN;
      const targetY = isMac ? originY + 32 : originY + screenH - PLAYER_H - TASKBAR_VERTICAL_OFFSET;
      currentWinLogicalX = targetX;
      currentWinLogicalY = targetY;

      await win.setPosition(new LogicalPosition(targetX, targetY));
      isDockedInTaskbar.value = !isMac;
    }
  } catch (_) {}
});

onUnmounted(() => {
  isDragging = false;
  if (releaseCheckTimer) {
    clearTimeout(releaseCheckTimer);
    releaseCheckTimer = null;
  }
});

const imgError = ref(false);
watch(
  () => props.fn.audio.currentTrack?.thumbnail_url,
  () => {
    imgError.value = false;
  }
);

// 清洗后缀与前导序号的纯净歌名
const displayTitle = computed(() => {
  const track = props.fn.audio.currentTrack;
  if (!track) return t("audioBar.notPlaying");
  if (track.music_meta?.title) {
    const artist = track.music_meta?.artist;
    return artist ? `${track.music_meta.title} - ${artist}` : track.music_meta.title;
  }
  const stem = track.name.replace(/\.[^/.]+$/, "");
  return stem.replace(/^(\d+[\.\s\-_]+)/, "");
});

// 第二行优先展示当前实时同步歌词；若无歌词则展示艺术家与播放时间
const currentLyricOrMeta = computed(() => {
  const lyrics = props.fn.audio.parsedLyrics;
  const idx = props.fn.audio.currentLyricIndex;
  if (lyrics.length > 0 && idx >= 0 && lyrics[idx]?.text) {
    return lyrics[idx].text;
  }
  if (lyrics.length > 0 && lyrics[0]?.text) {
    return lyrics[0].text;
  }
  const artist = props.fn.audio.currentTrack?.music_meta?.artist;
  const timeStr = `${formatAudioTime(props.fn.audio.currentTime)} / ${formatAudioTime(props.fn.audio.duration)}`;
  return artist ? `${artist} · ${timeStr}` : timeStr;
});

function handleProgressClick(e: MouseEvent) {
  const target = e.currentTarget as HTMLElement;
  const rect = target.getBoundingClientRect();
  const clickX = e.clientX - rect.left;
  const percent = Math.max(0, Math.min(clickX / rect.width, 1));
  const targetSec = percent * (props.fn.audio.duration || 0);
  props.fn.audio.seek(targetSec);
}

async function restoreMainAndLocateTrack() {
  const track = props.fn.audio.currentTrack;
  const targetDev = props.fn.audio.targetDevice || props.fn.devices.localDevice;
  const parentDir =
    props.fn.audio.sourceDirectoryPath ||
    (track?.path ? track.path.replace(/[\\/][^\\/]+$/, "") : "");

  // 退出全屏歌词页并展开底栏播放器
  props.fn.audio.closeFullScreen();
  props.fn.audio.isMinimized = false;

  // 恢复主窗口尺寸与位置（关闭桌面 mini 窗模式）
  await props.fn.window.switchToMain();

  // 路由到歌曲所属设备的对应目录
  if (parentDir) {
    await props.fn.selectDeviceAndBrowse(targetDev, parentDir);
  } else {
    await props.fn.selectDeviceAndBrowse(targetDev);
  }
}

async function hideMiniPlayer() {
  // 点击右上角 ×：停止并关闭音乐播放，随后隐藏窗口到系统托盘
  props.fn.audio.pause();
  props.fn.audio.close();
  await props.fn.window.hideWindow();
}
</script>
