<template>
  <div
    class="flex flex-col items-center justify-between w-full select-none overflow-hidden"
    :style="{ height: `${effectiveHeight}px` }"
    @wheel.prevent="handleCoverFlowWheel"
  >
    <!-- 1. 3D 透视主舞台：占满中间所有可用高度与宽度 -->
    <div
      class="relative flex-1 min-h-0 w-full flex items-center justify-center overflow-hidden"
    >
      <button
        v-if="files.length > 1"
        class="absolute left-4 z-30 w-11 h-11 rounded-full bg-white/85 dark:bg-slate-800/85 hover:bg-primary hover:text-white text-slate-700 dark:text-slate-200 border border-slate-200/80 dark:border-slate-700 shadow-lg flex items-center justify-center transition-all active:scale-95 cursor-pointer disabled:opacity-30"
        :disabled="coverflowIndex <= 0"
        :title="t('albumCoverflow.prevPhotoTip')"
        @click="stepCoverflow(-1)"
      >
        <ChevronLeft :size="22" />
      </button>

      <button
        v-if="files.length > 1"
        class="absolute right-4 z-30 w-11 h-11 rounded-full bg-white/85 dark:bg-slate-800/85 hover:bg-primary hover:text-white text-slate-700 dark:text-slate-200 border border-slate-200/80 dark:border-slate-700 shadow-lg flex items-center justify-center transition-all active:scale-95 cursor-pointer disabled:opacity-30"
        :disabled="coverflowIndex >= files.length - 1 && !hasMoreFiles"
        :title="t('albumCoverflow.nextPhotoTip')"
        @click="stepCoverflow(1)"
      >
        <ChevronRight :size="22" />
      </button>

      <!-- 立体卡片队列 (每张卡片按自身图片真实宽高比动态生成画板，竖图/方图/横图完整无裁剪展现) -->
      <div
        class="relative w-full h-full flex items-center justify-center"
      >
        <div
          v-for="item in visibleCoverflowItems"
          :key="item.file.path"
          class="nature-photo-tile absolute overflow-hidden transition-all duration-300 ease-out cursor-pointer"
          :style="getCoverflowCardStyle(item.file, item.offset)"
          @click="handleCoverflowCardClick(item.index, item.file)"
          @contextmenu.prevent="emit('contextmenu', $event, item.file)"
        >
          <!-- 底层：256x256 极速小缩略图打底（保证高速滚动翻页 0 延迟、不白屏） -->
          <img
            v-if="getThumbUrl(item.file) && !failedImgMap[item.file.path]"
            :src="getThumbUrl(item.file)"
            :alt="item.file.name"
            class="w-full h-full object-cover object-top select-none"
            decoding="async"
            @load="handleCardImgLoad($event, item.file)"
            @error="failedImgMap[item.file.path] = true"
          />
          <div v-else class="w-full h-full flex flex-col items-center justify-center text-slate-400">
            <ImageIcon :size="52" />
            <span class="text-xs mt-2 font-mono px-4 truncate max-w-full">{{ item.file.name }}</span>
          </div>

          <!-- 顶层：焦点及左右相邻卡片 (offset ±3) 渐进叠加上 1024x1024 高清缩略图（仅 ~60KB，高清且不爆显存） -->
          <img
            v-if="
              shouldLoadHdThumb(item.file, item.offset) &&
              getHdUrl(item.file) &&
              !failedHdMap[item.file.path]
            "
            :src="getHdUrl(item.file)"
            :alt="item.file.name"
            class="absolute inset-0 w-full h-full object-cover object-top select-none transition-opacity duration-200 pointer-events-none"
            :class="hdLoadedMap[item.file.path] ? 'opacity-100' : 'opacity-0'"
            decoding="async"
            @load="handleHdImgLoad($event, item.file)"
            @error="failedHdMap[item.file.path] = true"
          />

          <div
            v-if="item.offset !== 0"
            class="absolute inset-0 bg-black/35 transition-opacity duration-300 pointer-events-none"
          ></div>

          <div
            v-else
            class="absolute top-3.5 right-3.5 px-2.5 py-1 rounded-lg bg-black/55 backdrop-blur-md text-white text-xs font-medium flex items-center space-x-1 opacity-0 hover:opacity-100 transition-opacity"
          >
            <Maximize2 :size="12" />
            <span>{{ t('albumCoverflow.clickFullscreen') }}</span>
          </div>
        </div>
      </div>
    </div>

    <!-- 2. 沉底控制区：当前焦点照片详情铭牌 + 底部快速胶卷轨道 -->
    <div class="shrink-0 w-full flex flex-col items-center gap-2 pt-1.5 pb-0">
      <!-- 焦点照片详情与 EXIF 铭牌 -->
      <div
        v-if="activeCoverflowFile"
        class="nature-media-toolbar px-5 py-2.5 flex items-center space-x-4 max-w-3xl w-full justify-between"
      >
        <div class="min-w-0 flex-1">
          <div class="flex items-center space-x-2">
            <span class="text-xs font-mono px-2 py-0.5 rounded-md bg-primary/15 text-primary font-bold">
              {{ coverflowIndex + 1 }} / {{ Math.max(files.length, totalFiles || files.length) }}
            </span>
            <h4 class="text-sm font-bold text-slate-800 dark:text-slate-100 truncate" :title="activeCoverflowFile.name">
              {{ activeCoverflowFile.name }}
            </h4>
          </div>
          <div class="text-xs text-slate-400 dark:text-slate-500 font-mono mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5">
            <span>{{ formatBytes(activeCoverflowFile.size) }}</span>
            <span>·</span>
            <span>{{ formatDate(activeCoverflowFile.photo_meta?.taken_at || activeCoverflowFile.modified_at) }}</span>
            <template v-if="activeExifBadge">
              <span>·</span>
              <span class="text-primary font-semibold">{{ activeExifBadge }}</span>
            </template>
            <template v-if="activeGpsBadge">
              <span>·</span>
              <span class="text-emerald-600 dark:text-emerald-400 flex items-center space-x-0.5">
                <MapPin :size="11" />
                <span>{{ activeGpsBadge }}</span>
              </span>
            </template>
          </div>
        </div>

        <div class="flex items-center space-x-1.5 shrink-0">
          <button
            class="px-3.5 py-1.5 rounded-xl bg-primary hover:bg-primary-hover text-white text-xs font-semibold flex items-center space-x-1 shadow-primary-sm transition-all active:scale-95 cursor-pointer"
            @click="emit('open', activeCoverflowFile)"
          >
            <Maximize2 :size="13" />
            <span>{{ t('albumCoverflow.fullscreenEnjoy') }}</span>
          </button>
        </div>
      </div>

      <!-- 底部沉底快速胶卷轨道 (窗口虚拟化切片 + 损坏缩略图优雅降级) -->
      <div
        ref="filmstripContainerRef"
        class="flex items-center space-x-2 max-w-full overflow-x-auto py-2 px-3.5 rounded-2xl bg-slate-100/90 dark:bg-slate-800/75 border border-slate-200/70 dark:border-slate-700/70 scrollbar-none"
      >
        <div
          v-for="entry in visibleFilmstripItems"
          :key="entry.file.path"
          :data-film-index="entry.index"
          class="relative w-12 h-12 rounded-xl overflow-hidden shrink-0 cursor-pointer border-2 transition-all duration-150 bg-slate-200/70 dark:bg-slate-700/70"
          :class="
            entry.index === coverflowIndex
              ? 'border-primary scale-105 shadow-xs opacity-100'
              : 'border-transparent opacity-55 hover:opacity-95'
          "
          :title="`${entry.index + 1}. ${entry.file.name}`"
          @click="coverflowIndex = entry.index"
        >
          <img
            v-if="getThumbUrl(entry.file) && !failedImgMap[entry.file.path]"
            :src="getThumbUrl(entry.file)"
            :alt="entry.file.name"
            class="w-full h-full object-cover object-top"
            loading="lazy"
            decoding="async"
            @load="handleCardImgLoad($event, entry.file)"
            @error="failedImgMap[entry.file.path] = true"
          />
          <div
            v-else
            class="w-full h-full flex items-center justify-center text-slate-400 dark:text-slate-500"
          >
            <ImageIcon :size="16" />
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, reactive, nextTick, onMounted, onUnmounted } from "vue";
import {
  ChevronLeft,
  ChevronRight,
  Maximize2,
  Image as ImageIcon,
  MapPin,
} from "lucide-vue-next";
import type { FileItemModel } from "../../../../../core/types";
import { formatBytes, formatDate } from "../../../../../core/utils/format";
import { isVideoFile } from "../../../../../core/utils/mime";
import { useNatureI18n } from "../../i18n";

const { t } = useNatureI18n();

const props = withDefaults(
  defineProps<{
    files: FileItemModel[];
    totalFiles?: number;
    hasMoreFiles?: boolean;
    containerWidth?: number;
    availableHeight?: number;
    getThumbUrl: (file: FileItemModel) => string;
    getHdThumbUrl?: (file: FileItemModel) => string;
    getStreamUrl: (file: FileItemModel) => string;
    getAspectRatio?: (file: FileItemModel) => number;
  }>(),
  {
    containerWidth: 1200,
    availableHeight: 720,
  }
);

const emit = defineEmits<{
  (e: "open", file: FileItemModel): void;
  (e: "contextmenu", ev: MouseEvent, file: FileItemModel): void;
  (e: "imageLoad", ev: Event, file: FileItemModel): void;
  (e: "requestLoadMore"): void;
}>();

const coverflowIndex = ref<number>(0);
const failedImgMap = reactive<Record<string, boolean>>({});
const failedHdMap = reactive<Record<string, boolean>>({});
const hdLoadedMap = reactive<Record<string, boolean>>({});
const localAspectMap = reactive<Record<string, number>>({});
const filmstripContainerRef = ref<HTMLElement | null>(null);
let windowGen = Date.now();
let activePrewarmImgs: HTMLImageElement[] = [];

function abortActivePrewarms() {
  for (const img of activePrewarmImgs) {
    img.onload = null;
    img.onerror = null;
    img.src = "";
  }
  activePrewarmImgs = [];
}

function prewarmSlidingWindow(centerIdx: number, isInitial = false) {
  if (!props.files || props.files.length === 0) return;

  abortActivePrewarms();
  const gen = ++windowGen;

  // 首开保持前 6 张；浏览/跳转时按距离优先处理当前及前后各 5 张
  const orderedIndices: number[] = [];
  if (isInitial && centerIdx === 0) {
    const count = Math.min(6, props.files.length);
    for (let i = 0; i < count; i++) orderedIndices.push(i);
  } else {
    orderedIndices.push(centerIdx);
    for (let d = 1; d <= 5; d++) {
      if (centerIdx + d < props.files.length) orderedIndices.push(centerIdx + d);
      if (centerIdx - d >= 0) orderedIndices.push(centerIdx - d);
    }
  }

  const localTempPaths: string[] = [];
  let localOrigin: string | null = null;
  for (const i of orderedIndices) {
    const file = props.files[i];
    if (!file || isVideoFile(file.name, file.mime_type)) continue;
    const thumbUrl = props.getThumbUrl(file);
    if (thumbUrl && thumbUrl.includes("/api/v1/local/thumbnail")) {
      localTempPaths.push(file.path);
      if (!localOrigin) {
        try {
          localOrigin = new URL(thumbUrl, window.location.origin).origin;
        } catch (_) {}
      }
    }
  }

  if (localTempPaths.length > 0 && localOrigin) {
    fetch(`${localOrigin}/api/v1/local/thumbnail/window`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ gen, paths: localTempPaths, size: 1024 }),
    }).catch(() => {});
  }

  for (const i of orderedIndices) {
    const file = props.files[i];
    if (!file || isVideoFile(file.name, file.mime_type)) continue;
    delete failedHdMap[file.path];
    if (hdLoadedMap[file.path]) continue;

    let hdUrl = getHdUrl(file);
    if (!hdUrl) continue;
    if (hdUrl.includes("/api/v1/local/thumbnail")) {
      const sep = hdUrl.includes("?") ? "&" : "?";
      hdUrl = `${hdUrl}${sep}gen=${gen}`;
    }

    const img = new Image();
    activePrewarmImgs.push(img);
    img.onload = () => {
      if (gen !== windowGen) return;
      hdLoadedMap[file.path] = true;
    };
    img.onerror = () => {
      // 预热请求可能因快速跳转被后端 409 取消或浏览器中断，绝不在此标记 failedHdMap 导致真实卡片不显示 1024 高清图
    };
    img.src = hdUrl;
  }
}

const effectiveWidth = computed<number>(() => {
  return Math.max(640, props.containerWidth || window.innerWidth - 300 || 1200);
});

const effectiveHeight = computed<number>(() => {
  return Math.max(420, props.availableHeight || window.innerHeight - 160 || 760);
});

// 除去底部详情铭牌 + 胶卷条高度（约 124px）后，中间 3D 舞台的净高度
const stageHeight = computed<number>(() => {
  return Math.max(280, effectiveHeight.value - 124);
});

// 舞台允许的最大卡片高度与最大卡片宽度（随窗口拉高完全自适应放大，最高可达 1200px）
const maxCardHeight = computed<number>(() => {
  return Math.round(Math.max(240, Math.min(stageHeight.value * 0.92, 1200)));
});

const maxCardWidth = computed<number>(() => {
  return Math.round(Math.max(340, Math.min(effectiveWidth.value * 0.62, maxCardHeight.value * 1.75)));
});

function handleCardImgLoad(ev: Event, file: FileItemModel) {
  const img = ev.target as HTMLImageElement;
  if (img && img.naturalWidth > 0 && img.naturalHeight > 0) {
    localAspectMap[file.path] = img.naturalWidth / img.naturalHeight;
  }
  emit("imageLoad", ev, file);
}

function resolveFileAspectRatio(file: FileItemModel | null | undefined): number {
  if (!file) return 1.0;
  // 1. 优先使用浏览器 <img> 真实解码后的自然宽高比（已自动包含 EXIF 旋转校正）
  const localAr = localAspectMap[file.path];
  if (localAr && localAr > 0) {
    return Math.max(0.35, Math.min(2.6, localAr));
  }
  // 2. 其次使用父组件 Store 缓存或后端 SQLite 返回的宽高比
  if (props.getAspectRatio) {
    const ar = props.getAspectRatio(file);
    if (ar && ar > 0) {
      return Math.max(0.35, Math.min(2.6, ar));
    }
  }
  if (file.image_width && file.image_height && file.image_height > 0) {
    return Math.max(0.35, Math.min(2.6, file.image_width / file.image_height));
  }
  return 1.0;
}

/**
 * 根据单张图片的真实宽高比计算自适应画板尺寸 (w, h)：
 * - 竖版照片（如 3:4, 9:16）：高度撑满舞台 maxCardHeight，宽度按比例收缩为竖版画框，全身/人像完整呈现不裁头不裁身；
 * - 方图（1:1）：生成正方形大画框；
 * - 横版照片（如 4:3, 16:9）：自动展宽为大气宽幅画框，受 maxCardWidth 保护不溢出舞台。
 */
function getCardDimensions(file: FileItemModel | null | undefined): { w: number; h: number } {
  const ar = resolveFileAspectRatio(file);
  const maxH = maxCardHeight.value;
  const maxW = maxCardWidth.value;

  let h = maxH;
  let w = Math.round(h * ar);

  if (w > maxW) {
    w = maxW;
    h = Math.round(w / ar);
  }

  return {
    w: Math.max(180, w),
    h: Math.max(200, h),
  };
}

watch(
  () => props.files.length,
  (newLen) => {
    if (coverflowIndex.value >= newLen) {
      coverflowIndex.value = Math.max(0, newLen - 1);
    }
    prewarmSlidingWindow(coverflowIndex.value);
  }
);

watch(coverflowIndex, (idx) => {
  prewarmSlidingWindow(idx);
  if (idx >= props.files.length - 15 && props.hasMoreFiles) {
    emit("requestLoadMore");
  }
  nextTick(() => {
    const strip = filmstripContainerRef.value;
    if (!strip) return;
    const activeThumb = strip.querySelector(`[data-film-index="${idx}"]`) as HTMLElement | null;
    if (activeThumb) {
      activeThumb.scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
    }
  });
});

const activeCoverflowFile = computed<FileItemModel | null>(() => {
  return props.files[coverflowIndex.value] || null;
});

const activeExifBadge = computed(() => {
  const pm = activeCoverflowFile.value?.photo_meta;
  if (!pm) return "";
  const parts: string[] = [];
  if (pm.camera_model) parts.push(pm.camera_model);
  if (pm.lens_model) parts.push(pm.lens_model);
  if (pm.focal_length) parts.push(pm.focal_length);
  if (pm.aperture) parts.push(pm.aperture);
  if (pm.shutter_speed) parts.push(pm.shutter_speed);
  if (pm.iso) parts.push(`ISO ${pm.iso}`);
  return parts.join(" · ");
});

const activeGpsBadge = computed(() => {
  const pm = activeCoverflowFile.value?.photo_meta;
  if (typeof pm?.latitude === "number" && typeof pm?.longitude === "number") {
    return `${pm.latitude.toFixed(4)}, ${pm.longitude.toFixed(4)}`;
  }
  return "";
});

function handleHdImgLoad(ev: Event, file: FileItemModel) {
  hdLoadedMap[file.path] = true;
  handleCardImgLoad(ev, file);
}

function shouldLoadHdThumb(file: FileItemModel, offset: number): boolean {
  if (isVideoFile(file.name, file.mime_type)) return false;
  return Math.abs(offset) <= 3 || !!hdLoadedMap[file.path];
}

function getHdUrl(file: FileItemModel): string {
  if (props.getHdThumbUrl) {
    return props.getHdThumbUrl(file);
  }
  return props.getThumbUrl(file);
}

const visibleCoverflowItems = computed(() => {
  const center = coverflowIndex.value;
  const result: { file: FileItemModel; index: number; offset: number }[] = [];
  const wingCount = 6;
  const start = Math.max(0, center - wingCount);
  const end = Math.min(props.files.length - 1, center + wingCount);
  for (let i = start; i <= end; i++) {
    result.push({
      file: props.files[i],
      index: i,
      offset: i - center,
    });
  }
  return result;
});

const visibleFilmstripItems = computed(() => {
  const center = coverflowIndex.value;
  const windowRadius = 45;
  const start = Math.max(0, center - windowRadius);
  const end = Math.min(props.files.length - 1, center + windowRadius);
  const list: { file: FileItemModel; index: number }[] = [];
  for (let i = start; i <= end; i++) {
    list.push({ file: props.files[i], index: i });
  }
  return list;
});

function getCoverflowCardStyle(file: FileItemModel, offset: number) {
  const { w, h } = getCardDimensions(file);

  if (offset === 0) {
    return {
      width: `${w}px`,
      height: `${h}px`,
      transform: "perspective(1600px) translateX(0px) translateZ(75px) rotateY(0deg) scale(1.02)",
      zIndex: 30,
      opacity: 1,
    };
  }

  const centerDims = getCardDimensions(activeCoverflowFile.value);
  const sign = offset > 0 ? 1 : -1;
  const abs = Math.abs(offset);
  const halfContainer = effectiveWidth.value / 2;

  // 第一张侧翼卡片紧贴当前焦点画板外侧展开，后续侧翼自动按容器剩余半宽均匀铺满
  const baseOffset = Math.round(centerDims.w * 0.46 + 44);
  const remainingSpan = Math.max(260, halfContainer - baseOffset - 36);
  const stepOffset = Math.max(66, Math.round(remainingSpan / 5.0));

  const translateX = sign * (baseOffset + (abs - 1) * stepOffset);
  const translateZ = -abs * 52;
  const rotateY = -sign * 42;
  const scale = Math.max(0.68, 0.91 - (abs - 1) * 0.045);
  const opacity = Math.max(0.22, 0.94 - (abs - 1) * 0.14);

  return {
    width: `${w}px`,
    height: `${h}px`,
    transform: `perspective(1600px) translateX(${translateX}px) translateZ(${translateZ}px) rotateY(${rotateY}deg) scale(${scale})`,
    zIndex: 30 - abs,
    opacity,
  };
}

function stepCoverflow(delta: number) {
  const next = Math.max(0, Math.min(props.files.length - 1, coverflowIndex.value + delta));
  coverflowIndex.value = next;
}

let lastWheelTime = 0;
function handleCoverFlowWheel(e: WheelEvent) {
  const now = Date.now();
  if (now - lastWheelTime < 75) return;
  lastWheelTime = now;
  const delta = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
  if (delta > 6) {
    stepCoverflow(1);
  } else if (delta < -6) {
    stepCoverflow(-1);
  }
}

function handleCoverflowKeydown(e: KeyboardEvent) {
  const tag = (e.target as HTMLElement)?.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA") return;
  if (e.key === "ArrowLeft") {
    e.preventDefault();
    stepCoverflow(-1);
  } else if (e.key === "ArrowRight") {
    e.preventDefault();
    stepCoverflow(1);
  }
}

function handleCoverflowCardClick(idx: number, file: FileItemModel) {
  if (idx === coverflowIndex.value) {
    emit("open", file);
  } else {
    coverflowIndex.value = idx;
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleCoverflowKeydown);
  prewarmSlidingWindow(coverflowIndex.value, true);
});

onUnmounted(() => {
  abortActivePrewarms();
  window.removeEventListener("keydown", handleCoverflowKeydown);
});
</script>
