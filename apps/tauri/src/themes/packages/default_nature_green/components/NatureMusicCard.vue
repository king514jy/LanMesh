<template>
  <div
    :data-selectable-path="file.path"
    class="group relative flex w-full min-w-0 cursor-pointer select-none overflow-hidden music-card"
    :class="[
      isVertical ? 'flex-col items-stretch' : 'flex-row items-stretch',
      isSelected
        ? 'music-card--selected'
        : isPlaying
          ? 'music-card--playing'
          : ''
    ]"
    :style="!isVertical ? { height: `${horizontalCoverPx}px` } : {}"
    @click="handleClick"
    @dblclick="emit('open', file)"
    @contextmenu.prevent="emit('contextmenu', $event, file)"
  >
    <!-- 1. 唱片封面区：未达阈值时在左侧随缩放放大；达到阈值 (>=140) 时转为上方 1:1 完整正方形封面 -->
    <div
      class="music-cover relative flex aspect-square shrink-0 items-center justify-center overflow-hidden"
      :class="isVertical ? 'w-full' : 'h-full'"
      :style="
        !isVertical
          ? {
              width: `${horizontalCoverPx}px`,
              minWidth: `${horizontalCoverPx}px`,
              maxWidth: `${horizontalCoverPx}px`,
            }
          : {}
      "
    >
      <img
        v-if="file.thumbnail_url && !imgError"
        :src="file.thumbnail_url"
        :alt="file.name"
        class="block h-full w-full select-none object-cover object-center"
        loading="lazy"
        @error="imgError = true"
      />
      <div
        v-else
        class="w-full h-full flex items-center justify-center music-cover-fallback"
      >
        <Music2 :size="fallbackIconSize" :stroke-width="1.5" />
      </div>

      <!-- 正在播放时的高光动态律动条 -->
      <div
        v-if="isPlaying"
        class="absolute inset-0 bg-black/55 backdrop-blur-[1px] flex items-center justify-center space-x-1 z-10"
      >
        <span class="w-1 h-3.5 rounded-full animate-pulse bg-primary-accent"></span>
        <span class="w-1 h-6 rounded-full animate-pulse delay-75 bg-primary-accent"></span>
        <span class="w-1 h-3 rounded-full animate-pulse delay-150 bg-primary-accent"></span>
        <span class="w-1 h-5 rounded-full animate-pulse delay-200 bg-primary-accent"></span>
      </div>

      <!-- 悬浮播放按钮遮罩 -->
      <div
        v-else
        class="absolute inset-0 bg-black/35 opacity-0 group-hover:opacity-100 flex items-center justify-center transition-opacity duration-200 z-10"
      >
        <div
          class="rounded-full bg-primary text-white flex items-center justify-center shadow-primary-md transform scale-90 group-hover:scale-100 active:scale-95 transition-transform duration-200"
          :class="isVertical ? 'w-11 h-11' : 'w-9 h-9'"
        >
          <Play :size="isVertical ? 19 : 16" class="fill-current translate-x-0.5" />
        </div>
      </div>
    </div>

    <!-- 2. 歌曲核心信息区：右侧（横向模式）或下方（竖向模式），字号与排版保持恒定不拉伸 -->
    <div
      class="relative flex-1 min-w-0 flex flex-col justify-between"
      :class="isVertical ? 'px-3 py-3 gap-2' : 'px-3 py-2'"
    >
      <!-- 上半部分：歌名与歌手 -->
      <div class="min-w-0">
        <div
          class="text-[14px] leading-snug font-bold text-slate-800 dark:text-slate-100 truncate group-hover:text-primary transition-colors"
          :title="file.name"
        >
          {{ displayTitle }}
        </div>
        <div class="mt-0.5 flex items-center space-x-1.5 text-xs text-slate-500 dark:text-slate-400 min-w-0">
          <span class="truncate font-medium">{{ displayArtist }}</span>
          <template v-if="file.music_meta?.album">
            <span class="text-slate-300 dark:text-slate-600 shrink-0">·</span>
            <span class="truncate text-slate-400 dark:text-slate-500">{{ file.music_meta.album }}</span>
          </template>
        </div>
      </div>

      <!-- 下半部分：歌词标签、文件大小与多选框 -->
      <div class="flex items-center justify-between gap-2 pt-1">
        <div class="flex min-w-0 items-center gap-1.5">
          <span
            class="music-format shrink-0 rounded px-1.5 py-0.5 text-xs uppercase"
            :class="{ 'music-format-lossless': isLossless }"
            :title="isLossless ? t('musicCard.losslessTip', { ext: extension }) : t('musicCard.formatTip', { ext: extension })"
          >{{ extension }}</span>
          <!-- 歌词状态徽标（跟随当前主题色） -->
          <span
            v-if="file.has_lyrics"
            class="music-format music-format-lossless shrink-0 rounded px-1.5 py-0.5 text-xs"
            :title="t('musicCard.syncedLyricsTip')"
          >
            {{ t('audioBar.lyricsChar') }}
          </span>
          <span class="truncate text-xs tabular-nums text-slate-500 dark:text-slate-400">
            {{ formatBytes(file.size) }}
          </span>
          <span
            v-if="deviceBadge"
            class="px-1.5 py-0.5 rounded text-[10px] font-medium bg-slate-100 dark:bg-slate-800 text-slate-500 dark:text-slate-400 truncate max-w-[80px]"
            :title="deviceBadge"
          >
            {{ deviceBadge }}
          </span>
        </div>

        <!-- 右下角：喜欢按钮 + 多选勾选框 -->
        <div class="flex items-center space-x-1.5 shrink-0">
          <button
            type="button"
            class="w-6 h-6 rounded-md flex items-center justify-center transition-all active:scale-90 cursor-pointer"
            :class="
              isFavorited
                ? 'text-rose-500 opacity-100 hover:bg-rose-500/10'
                : 'text-slate-400 hover:text-rose-500 hover:bg-slate-100 dark:hover:bg-slate-800'
            "
            :title="isFavorited ? t('fullPlayer.unfavoriteTip') : t('fullPlayer.favoriteTip')"
            :aria-label="`${t('sidebar.favoriteMusic')} · ${displayTitle}`"
            :aria-pressed="isFavorited"
            @click.stop="emit('toggleFavorite', file)"
            @dblclick.stop
          >
            <Heart :size="13" :class="isFavorited ? 'fill-current' : ''" />
          </button>

          <button
            type="button"
            class="shrink-0 rounded-md transition-opacity focus-visible:opacity-100"
            :class="isSelected ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'"
            :aria-label="t('common.selectNamedItem', { name: displayTitle })"
            :aria-pressed="isSelected"
            @click.stop="emit('toggleSelect', file.path)"
            @dblclick.stop
          >
            <span
              class="w-5 h-5 rounded-md flex items-center justify-center transition-all"
              :class="
                isSelected
                  ? 'bg-primary text-white shadow-primary-sm'
                  : 'border border-slate-300 dark:border-slate-600 hover:border-primary bg-white dark:bg-slate-800'
              "
            >
              <Check v-if="isSelected" :size="13" class="stroke-[3]" aria-hidden="true" />
            </span>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Play, Check, Heart, Music2 } from "lucide-vue-next";
import { useNatureI18n } from "../i18n";
import type { FileItemModel } from "../../../../core/types";
import { formatBytes } from "../../../../core/utils/format";
import { isModKey } from "../../../../core/utils/platform";

const { t } = useNatureI18n();

const props = withDefaults(
  defineProps<{
    file: FileItemModel;
    cardSize?: number;
    isSelected?: boolean;
    isPlaying?: boolean;
    isFavorited?: boolean;
    deviceBadge?: string;
  }>(),
  {
    cardSize: 112,
  }
);

const emit = defineEmits<{
  (e: "open", file: FileItemModel): void;
  (e: "click", file: FileItemModel): void;
  (e: "toggleSelect", path: string): void;
  (e: "toggleFavorite", file: FileItemModel): void;
  (e: "contextmenu", event: MouseEvent, file: FileItemModel): void;
}>();

// 当网格尺寸放大至阈值 (>= 140px) 时，右侧横向文字空间不足，自动切换为「上封面 + 下信息」的竖向卡片布局
const isVertical = computed(() => (props.cardSize || 112) >= 140);

// 横向模式下（< 140px）：卡片总宽保持不变，仅左侧 1:1 正方形封面随缩放放大 (72px ~ 118px，100% 默认时为 96px)
const horizontalCoverPx = computed(() => {
  const size = props.cardSize || 112;
  return Math.max(72, Math.min(120, Math.round((size / 112) * 96)));
});

// 无封面兜底纯音符图标尺寸随封面大小自适应
const fallbackIconSize = computed(() => {
  if (isVertical.value) {
    return Math.round((props.cardSize || 140) * 0.42);
  }
  return Math.round(horizontalCoverPx.value * 0.44);
});

const imgError = ref(false);
watch(
  () => props.file.thumbnail_url,
  () => {
    imgError.value = false;
  }
);

const extension = computed(() => {
  return props.file.name.split(".").pop()?.toUpperCase() || "AUDIO";
});

const isLossless = computed(() => {
  return ["FLAC", "WAV", "APE", "ALAC", "DSD", "DFF", "DSF"].includes(extension.value);
});

// 清洗前导编号与后缀得到的纯净歌名
const displayTitle = computed(() => {
  if (props.file.music_meta?.title) {
    return props.file.music_meta.title;
  }
  const stem = props.file.name.replace(/\.[^/.]+$/, "");
  const cleaned = stem.replace(/^(\d+[\.\s\-_]+)/, "");
  if (cleaned.includes(" - ")) {
    return cleaned.split(" - ")[1]?.trim() || cleaned;
  }
  if (cleaned.includes("-")) {
    const parts = cleaned.split("-");
    if (parts.length >= 2 && parts[0].trim()) {
      return parts[0].trim();
    }
  }
  return cleaned;
});

// 提取艺术家信息（优先使用后端元数据，回退解析文件名）
const displayArtist = computed(() => {
  if (props.file.music_meta?.artist) {
    return props.file.music_meta.artist;
  }
  const stem = props.file.name.replace(/\.[^/.]+$/, "");
  const cleaned = stem.replace(/^(\d+[\.\s\-_]+)/, "");
  if (cleaned.includes(" - ")) {
    return cleaned.split(" - ")[0].trim();
  }
  if (cleaned.includes("-")) {
    const parts = cleaned.split("-");
    if (parts.length >= 2 && parts[1].trim()) {
      return parts[1].trim();
    }
  }
  return t("fullPlayer.unknownArtist");
});

function handleClick(e: MouseEvent) {
  if (isModKey(e)) {
    emit("toggleSelect", props.file.path);
  } else {
    emit("click", props.file);
  }
}
</script>
