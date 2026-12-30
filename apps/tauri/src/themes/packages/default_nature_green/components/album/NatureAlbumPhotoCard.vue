<template>
  <div
    :data-selectable-path="file.path"
    class="nature-photo-tile group relative overflow-hidden cursor-pointer"
    :class="[
      aspectClass,
      isSelected
        ? 'nature-photo-selected'
        : '',
    ]"
    :style="boxStyle"
    @click="handleCardClick"
    @dblclick="emit('open', file)"
    @contextmenu.prevent="emit('contextmenu', $event, file)"
  >
    <img
      v-if="effectiveThumbUrl && !imgFailed"
      :src="effectiveThumbUrl"
      :alt="file.name"
      class="w-full h-full object-cover select-none block"
      :class="objectPosition || 'object-center'"
      loading="lazy"
      decoding="async"
      @load="handleImgLoad"
      @error="handleImgError"
    />
    <div v-else class="nature-photo-placeholder flex h-full w-full flex-col items-center justify-center">
      <ImageIcon :size="28" />
      <span class="text-[10px] mt-1 font-mono uppercase">{{ extLabel }}</span>
    </div>

    <!-- 左上角：多选勾选框 -->
    <button
      type="button"
      class="absolute top-2 left-2 z-20 rounded-lg transition-opacity focus-visible:opacity-100"
      :class="isSelected ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'"
      :aria-label="t('common.selectNamedItem', { name: file.name })"
      :aria-pressed="isSelected"
      @click.stop="emit('toggleSelect', file.path)"
      @dblclick.stop
    >
      <span
        class="w-5 h-5 rounded-lg flex items-center justify-center shadow-sm transition-all"
        :class="
          isSelected
            ? 'bg-primary text-white'
            : 'bg-black/45 backdrop-blur-xs border border-white/50 text-transparent hover:border-white'
        "
      >
        <Check :size="12" stroke-width="3" aria-hidden="true" />
      </span>
    </button>

    <!-- 右上角：GPS 定位徽标 + 格式角标 (视频 / RAW / HEIC) -->
    <div class="absolute top-2 right-2 z-10 flex items-center space-x-1">
      <div
        v-if="hasGps"
        class="p-1 rounded-md bg-black/55 backdrop-blur-xs text-emerald-300 shadow-xs"
        :title="`GPS: ${file.photo_meta?.latitude?.toFixed(4)}, ${file.photo_meta?.longitude?.toFixed(4)}`"
      >
        <MapPin :size="10" />
      </div>

      <div
        v-if="isVideoItem"
        class="px-1.5 py-0.5 rounded-md bg-black/65 backdrop-blur-xs text-white text-[10px] font-mono font-semibold flex items-center space-x-1 shadow-xs"
      >
        <Play :size="9" class="fill-current" />
        <span>{{ extLabel }}</span>
      </div>
      <div
        v-else-if="isSpecialBadge"
        class="px-1.5 py-0.5 rounded-md bg-amber-500/85 backdrop-blur-xs text-white text-[10px] font-mono font-bold shadow-xs"
      >
        {{ extLabel }}
      </div>
    </div>

    <!-- 左下角：连拍组堆叠/备选角标（点击打开同屏对比弹窗） -->
    <button
      v-if="burstInfo && burstInfo.member_count >= 2"
      type="button"
      class="absolute bottom-2 left-2 z-20 px-1.5 py-0.5 rounded-md text-[10px] font-semibold shadow-sm flex items-center space-x-1 transition-transform hover:scale-105"
      :class="
        burstInfo.role === 'primary'
          ? 'bg-amber-500/90 text-white'
          : 'bg-black/65 backdrop-blur-xs text-slate-100 border border-white/25'
      "
      :title="
        burstInfo.role === 'primary'
          ? `连拍精选（共 ${burstInfo.member_count} 张，点击对比）`
          : `连拍备选${burstInfo.alt_index}（点击对比）`
      "
      @click.stop="burstContext?.openBurstModal(burstInfo.group_id)"
      @dblclick.stop
    >
      <Layers :size="10" />
      <span v-if="burstInfo.role === 'primary'">精选 ×{{ burstInfo.member_count }}</span>
      <span v-else>备选{{ burstInfo.alt_index }}</span>
    </button>

    <!-- 底部悬浮渐变遮罩：文件名、真实拍摄日期与 EXIF 摄影参数 -->
    <div
      class="absolute inset-x-0 bottom-0 p-2.5 pt-6 bg-gradient-to-t from-black/90 via-black/55 to-transparent opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 transition-opacity duration-200 flex flex-col justify-end z-10"
    >
      <div class="text-xs font-medium text-white truncate" :title="file.name">
        {{ file.name }}
      </div>
      <div
        v-if="exifSummaryLine && !compact"
        class="text-[10px] text-white/90 font-mono truncate mt-0.5"
        :title="exifSummaryLine"
      >
        {{ exifSummaryLine }}
      </div>
      <div
        v-if="!compact"
        class="text-[10px] text-white/75 font-mono flex items-center space-x-1.5 mt-0.5 truncate"
      >
        <span>{{ formatBytes(file.size) }}</span>
        <span v-if="displayDateStr">·</span>
        <span v-if="displayDateStr">{{ displayDateStr }}</span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, inject, onUnmounted } from "vue";
import { Check, Play, Image as ImageIcon, MapPin, Layers } from "lucide-vue-next";
import { t } from "../../../../../core/i18n";
import type { FileItemModel } from "../../../../../core/types";
import { formatBytes } from "../../../../../core/utils/format";
import { isVideoFile } from "../../../../../core/utils/mime";
import { isModKey } from "../../../../../core/utils/platform";

const props = withDefaults(
  defineProps<{
    file: FileItemModel;
    thumbUrl: string;
    isSelected: boolean;
    aspectClass?: string;
    objectPosition?: string;
    boxStyle?: Record<string, string>;
    compact?: boolean;
  }>(),
  {
    aspectClass: "aspect-[4/3]",
    objectPosition: "object-center",
    compact: false,
  }
);

const emit = defineEmits<{
  (e: "open", file: FileItemModel): void;
  (e: "select", file: FileItemModel, ev: MouseEvent): void;
  (e: "toggleSelect", path: string): void;
  (e: "contextmenu", ev: MouseEvent, file: FileItemModel): void;
  (e: "imageLoad", ev: Event, file: FileItemModel): void;
}>();

const burstContext = inject<{
  getBurstInfo: (hash?: string) => {
    group_id: string;
    role: "primary" | "alternate";
    alt_index: number;
    primary_hash: string;
    member_count: number;
  } | null;
  openBurstModal: (groupId: string) => void;
} | null>("albumBurstContext", null);

const burstInfo = computed(() => burstContext?.getBurstInfo(props.file.hash) || null);

const imgFailed = ref(false);
const retryCount = ref(0);
let retryTimer: ReturnType<typeof setTimeout> | null = null;

const effectiveThumbUrl = computed(() => {
  if (!props.thumbUrl) return "";
  const ver = (props.file as any)?.thumbnail_version || retryCount.value;
  if (!ver) return props.thumbUrl;
  const sep = props.thumbUrl.includes("?") ? "&" : "?";
  return `${props.thumbUrl}${sep}v=${ver}`;
});

watch(
  () => [props.thumbUrl, props.file.path, props.file.hash, (props.file as any)?.thumbnail_version],
  () => {
    imgFailed.value = false;
    if (retryTimer) {
      clearTimeout(retryTimer);
      retryTimer = null;
    }
  }
);

function handleImgError() {
  imgFailed.value = true;
  // 若为视频或特殊媒体，初期多并发时可能正在后端生成缩略图，在 2.5 秒后自动重试
  if ((isVideoItem.value || isSpecialBadge.value) && retryCount.value < 3) {
    if (retryTimer) clearTimeout(retryTimer);
    retryTimer = setTimeout(() => {
      retryCount.value++;
      imgFailed.value = false;
    }, 2500);
  }
}

onUnmounted(() => {
  if (retryTimer) {
    clearTimeout(retryTimer);
    retryTimer = null;
  }
});

const extLabel = computed(() => {
  return (props.file.name.split(".").pop() || "").toUpperCase();
});

const isVideoItem = computed(() => {
  return isVideoFile(props.file.name, props.file.mime_type);
});

const isSpecialBadge = computed(() => {
  return ["RAW", "CR2", "CR3", "NEF", "ARW", "DNG", "GIF", "HEIC", "AVIF"].includes(extLabel.value);
});

const hasGps = computed(() => {
  const pm = props.file.photo_meta;
  return typeof pm?.latitude === "number" && typeof pm?.longitude === "number";
});

const exifSummaryLine = computed(() => {
  const pm = props.file.photo_meta;
  if (!pm) return "";
  const parts: string[] = [];
  if (pm.camera_model) {
    parts.push(pm.camera_model);
  } else if (pm.camera_make) {
    parts.push(pm.camera_make);
  }
  if (pm.focal_length) parts.push(pm.focal_length);
  if (pm.aperture) parts.push(pm.aperture);
  if (pm.shutter_speed) parts.push(pm.shutter_speed);
  if (pm.iso) parts.push(`ISO${pm.iso}`);
  return parts.join(" · ");
});

const displayDateStr = computed(() => {
  const rawMs = props.file.photo_meta?.taken_at || props.file.modified_at;
  if (!rawMs) return "";
  const ms = rawMs > 1e11 ? rawMs : rawMs * 1000;
  const d = new Date(ms);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
});

function handleImgLoad(ev: Event) {
  emit("imageLoad", ev, props.file);
}

function handleCardClick(ev: MouseEvent) {
  if (isModKey(ev) || ev.shiftKey) {
    emit("toggleSelect", props.file.path);
    return;
  }
  emit("select", props.file, ev);
}
</script>
