<template>
  <div ref="galleryRootRef" class="w-full select-none">
    <!-- 筛选后无内容提示 -->
    <div
      v-if="displayFiles.length === 0"
      class="flex flex-col items-center justify-center py-24 select-none text-center"
    >
      <div class="w-12 h-12 rounded-2xl bg-slate-100/80 dark:bg-slate-800/80 border border-slate-200/60 dark:border-slate-700/60 flex items-center justify-center text-slate-400 dark:text-slate-500 mb-2.5 shadow-xs">
        <ImageIcon :size="24" />
      </div>
      <p class="text-xs text-slate-400 dark:text-slate-500">{{ t('album.noFilteredMedia') }}</p>
    </div>

    <!-- 模式 1: 画廊宫格 (Grid) -->
    <NatureAlbumGridView
      v-else-if="layoutMode === 'grid'"
      :files="displayFiles"
      :card-size="cardSize"
      :container-width="containerWidth"
      :local-scroll-top="localScrollTop"
      :viewport-height="effectiveViewportHeight"
      :selected-paths="selectedPaths"
      :get-thumb-url="getThumbOrStreamUrl"
      :get-aspect-ratio="getFileAspectRatio"
      @open="emit('open', $event)"
      @select="emit('select', $event)"
      @toggle-select="emit('toggleSelect', $event)"
      @contextmenu="(ev, f) => handleCardContextMenu(ev, f)"
      @image-load="onImageLoad"
    />

    <!-- 模式 2: 瀑布流 (Masonry) -->
    <NatureAlbumMasonryView
      v-else-if="layoutMode === 'masonry'"
      :files="displayFiles"
      :card-size="cardSize"
      :container-width="containerWidth"
      :local-scroll-top="localScrollTop"
      :viewport-height="effectiveViewportHeight"
      :selected-paths="selectedPaths"
      :get-thumb-url="getThumbOrStreamUrl"
      :get-aspect-ratio="getFileAspectRatio"
      @open="emit('open', $event)"
      @select="emit('select', $event)"
      @toggle-select="emit('toggleSelect', $event)"
      @contextmenu="(ev, f) => handleCardContextMenu(ev, f)"
      @image-load="onImageLoad"
    />

    <!-- 模式 3: 3D CoverFlow 立体画廊 -->
    <NatureAlbumCoverflowView
      v-else-if="layoutMode === 'coverflow'"
      :files="displayFiles"
      :total-files="fn.explorer.totalFiles"
      :has-more-files="hasMoreFiles"
      :container-width="containerWidth"
      :available-height="coverflowAvailableHeight"
      :get-thumb-url="getThumbOrStreamUrl"
      :get-hd-thumb-url="getHdThumbUrl"
      :get-stream-url="getStreamUrl"
      :get-aspect-ratio="getFileAspectRatio"
      @open="emit('open', $event)"
      @contextmenu="(ev, f) => handleCardContextMenu(ev, f)"
      @image-load="onImageLoad"
      @request-load-more="handleRequestLoadMore"
    />

    <!-- 模式 4: 时间轴视图 (Timeline) -->
    <NatureAlbumTimelineView
      v-else-if="layoutMode === 'timeline'"
      :files="displayFiles"
      :card-size="cardSize"
      :container-width="containerWidth"
      :local-scroll-top="localScrollTop"
      :viewport-height="effectiveViewportHeight"
      :selected-paths="selectedPaths"
      :get-thumb-url="getThumbOrStreamUrl"
      :get-aspect-ratio="getFileAspectRatio"
      @open="emit('open', $event)"
      @select="emit('select', $event)"
      @toggle-select="emit('toggleSelect', $event)"
      @contextmenu="(ev, f) => handleCardContextMenu(ev, f)"
      @image-load="onImageLoad"
    />

    <!-- 模式 5: 地图集视图 (Map / Atlas) -->
    <NatureAlbumMapView
      v-else-if="layoutMode === 'map'"
      :fn="fn"
      :files="effectiveMapFiles"
      :selected-paths="selectedPaths"
      :get-thumb-url="getThumbOrStreamUrl"
      :available-height="coverflowAvailableHeight"
      @open="(file, contextFiles) => emit('open', file, contextFiles)"
      @toggle-select="emit('toggleSelect', $event)"
      @contextmenu="(ev, f) => handleCardContextMenu(ev, f)"
    />

    <!-- 连拍组同屏对比与换选弹窗 -->
    <NatureAlbumBurstModal
      :group="activeBurstGroup"
      :endpoint="activeEndpoint"
      @close="activeBurstGroupId = null"
      @changed="handleBurstChanged"
    />
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, provide, nextTick, onMounted, onUnmounted } from "vue";
import { Image as ImageIcon } from "lucide-vue-next";
import { useI18n } from "../../../../core/i18n";
import { ApiService } from "../../../../core/services/api";
import type { FileItemModel, AlbumLayoutMode } from "../../../../core/types";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import NatureAlbumGridView from "./album/NatureAlbumGridView.vue";
import NatureAlbumMasonryView from "./album/NatureAlbumMasonryView.vue";
import NatureAlbumCoverflowView from "./album/NatureAlbumCoverflowView.vue";
import NatureAlbumTimelineView from "./album/NatureAlbumTimelineView.vue";
import NatureAlbumMapView from "./album/NatureAlbumMapView.vue";
import NatureAlbumBurstModal, { type BurstGroupUi } from "./album/NatureAlbumBurstModal.vue";

const props = withDefaults(
  defineProps<{
    fn: AppFunctionContext;
    files: FileItemModel[];
    layoutMode: AlbumLayoutMode;
    cardSize?: number;
    selectedPaths: Set<string>;
    scrollTop?: number;
    viewportHeight?: number;
    stackBursts?: boolean;
  }>(),
  {
    cardSize: 156,
    scrollTop: 0,
    viewportHeight: 800,
    stackBursts: true,
  }
);

const emit = defineEmits<{
  (e: "open", file: FileItemModel, contextFiles?: FileItemModel[]): void;
  (e: "select", file: FileItemModel): void;
  (e: "toggleSelect", path: string): void;
  (e: "contextmenu", ev: MouseEvent, file: FileItemModel, burstGroupFiles?: FileItemModel[]): void;
}>();

const { t } = useI18n();

const burstByHash = ref<
  Record<
    string,
    {
      group_id: string;
      role: "primary" | "alternate";
      alt_index: number;
      primary_hash: string;
      member_count: number;
      diff_note?: string | null;
    }
  >
>({});
const burstGroupsById = ref<Record<string, BurstGroupUi>>({});
const activeBurstGroupId = ref<string | null>(null);

const activeEndpoint = computed<string | undefined>(() => {
  return props.fn.devices.selectedDevice?.endpoint;
});

const activeBurstGroup = computed<BurstGroupUi | null>(() => {
  if (!activeBurstGroupId.value) return null;
  return burstGroupsById.value[activeBurstGroupId.value] || null;
});

async function refreshBurstGroups() {
  const hashes = Array.from(
    new Set(props.files.map((f) => f.hash).filter((h): h is string => !!h))
  );
  if (hashes.length === 0) {
    burstByHash.value = {};
    burstGroupsById.value = {};
    return;
  }
  const res = await ApiService.queryBurstGroups(hashes, activeEndpoint.value);
  if (res) {
    burstByHash.value = res.groups_by_hash || {};
    burstGroupsById.value = res.groups || {};
  }
}

watch(
  () => [props.files.map((f) => f.hash).join(","), activeEndpoint.value],
  () => {
    refreshBurstGroups();
  },
  { immediate: true }
);

const presentHashSet = computed(() => new Set(props.files.map((f) => f.hash).filter(Boolean)));

const displayFiles = computed<FileItemModel[]>(() => {
  if (!props.stackBursts) return props.files;
  return props.files.filter((f) => {
    if (!f.hash) return true;
    const info = burstByHash.value[f.hash];
    if (info && info.role === "alternate" && presentHashSet.value.has(info.primary_hash)) {
      return false;
    }
    return true;
  });
});

function buildBurstGroupFiles(hash?: string): FileItemModel[] | undefined {
  if (!hash) return undefined;
  const info = burstByHash.value[hash];
  if (!info) return undefined;
  const grp = burstGroupsById.value[info.group_id];
  if (!grp || grp.members.length < 2) return undefined;

  const existingByHash = new Map<string, FileItemModel>();
  for (const f of props.files) {
    if (f.hash) existingByHash.set(f.hash, f);
  }

  return grp.members.map((m) => {
    const existing = existingByHash.get(m.file_hash);
    if (existing) return existing;
    return {
      id: m.file_hash,
      name: m.file_name || m.file_hash.slice(0, 12),
      path: m.file_path,
      size: m.size_bytes || 0,
      mime_type: "image/jpeg",
      hash: m.file_hash,
      modified_at: m.taken_at || 0,
      mount_id: m.mount_id || undefined,
      thumbnail_url:
        m.mount_id && m.file_path
          ? ApiService.getMountThumbnailUrl(m.mount_id, m.file_path)
          : ApiService.getFileThumbnailUrl(m.file_hash, activeEndpoint.value),
    };
  });
}

function handleCardContextMenu(ev: MouseEvent, file: FileItemModel) {
  emit("contextmenu", ev, file, buildBurstGroupFiles(file.hash));
}

async function handleBurstChanged() {
  await refreshBurstGroups();
  await props.fn.explorer.refreshSilently?.(props.fn.devices.selectedDevice);
}

provide("albumBurstContext", {
  getBurstInfo: (hash?: string) => (hash ? burstByHash.value[hash] || null : null),
  openBurstModal: (groupId: string) => {
    activeBurstGroupId.value = groupId;
  },
});

const galleryRootRef = ref<HTMLElement | null>(null);
const containerWidth = ref<number>(Math.max(480, window.innerWidth - 320));
const galleryOffsetTop = ref<number>(0);
const measuredViewportHeight = ref<number>(0);
const coverflowAvailableHeight = ref<number>(Math.max(520, window.innerHeight - 160));

// 地图集专属：全量空间点阵（突破单页瀑布流数量限制，将整个相册 GPS 点阵完整呈现在地图上）
const effectiveMapFiles = computed<FileItemModel[]>(() => {
  const geoPoints = props.fn.explorer.albumGeoFootprints;
  if (!geoPoints || geoPoints.length === 0) {
    return props.files;
  }
  const geoPathSet = new Set(geoPoints.map((p: any) => p.path));
  const unlocatedInCurrent = props.files.filter((f) => {
    const lat = f.photo_meta?.latitude;
    const lon = f.photo_meta?.longitude;
    const hasGps = lat != null && lon != null && (Math.abs(lat) > 1e-5 || Math.abs(lon) > 1e-5);
    return !hasGps && !geoPathSet.has(f.path);
  });
  return [...geoPoints, ...unlocatedInCurrent];
});

watch(
  () => props.layoutMode,
  (mode) => {
    if (mode === "map" && props.fn.explorer.albumGeoFootprints.length === 0) {
      props.fn.explorer.fetchAlbumGeoFootprints();
    }
  },
  { immediate: true }
);

let resizeObserver: ResizeObserver | null = null;

function measureContainer() {
  const el = galleryRootRef.value;
  if (el) {
    if (el.clientWidth > 0) {
      containerWidth.value = el.clientWidth;
    }
    galleryOffsetTop.value = el.offsetTop || 0;

    const parentEl = el.parentElement;
    if (parentEl && parentEl.clientHeight > 100) {
      measuredViewportHeight.value = parentEl.clientHeight;
      coverflowAvailableHeight.value = Math.max(360, parentEl.clientHeight - 6);
    } else {
      const scrollEl = el.closest(".overflow-y-auto") as HTMLElement | null;
      if (scrollEl && scrollEl.clientHeight > 0) {
        if (props.layoutMode === "coverflow" && scrollEl.scrollTop > 0) {
          scrollEl.scrollTop = 0;
        }
        measuredViewportHeight.value = scrollEl.clientHeight;
        const scrollRect = scrollEl.getBoundingClientRect();
        const elRect = el.getBoundingClientRect();
        const topFromScrollOrigin = Math.max(0, elRect.top - scrollRect.top + scrollEl.scrollTop);
        coverflowAvailableHeight.value = Math.max(
          380,
          Math.floor(scrollEl.clientHeight - topFromScrollOrigin - 10)
        );
      } else {
        const rect = el.getBoundingClientRect();
        coverflowAvailableHeight.value = Math.max(
          420,
          Math.floor(window.innerHeight - rect.top - 16)
        );
      }
    }
  } else {
    containerWidth.value = Math.max(480, window.innerWidth - 320);
  }
}

onMounted(() => {
  measureContainer();
  nextTick(() => {
    measureContainer();
  });
  if (typeof ResizeObserver !== "undefined" && galleryRootRef.value) {
    resizeObserver = new ResizeObserver(() => {
      measureContainer();
    });
    resizeObserver.observe(galleryRootRef.value);
    if (galleryRootRef.value.parentElement) {
      resizeObserver.observe(galleryRootRef.value.parentElement);
    }
    const scrollEl = galleryRootRef.value.closest(".overflow-y-auto");
    if (scrollEl) {
      resizeObserver.observe(scrollEl);
    }
  }
  window.addEventListener("resize", measureContainer);
});

onUnmounted(() => {
  resizeObserver?.disconnect();
  window.removeEventListener("resize", measureContainer);
});

const hasMoreFiles = computed<boolean>(() => {
  return !!(props.fn.explorer as any).hasMoreFiles;
});

const localScrollTop = computed<number>(() => {
  const offset = galleryRootRef.value?.offsetTop ?? galleryOffsetTop.value;
  return Math.max(0, (props.scrollTop || 0) - offset);
});

const effectiveViewportHeight = computed<number>(() => {
  if (measuredViewportHeight.value > 0) {
    return measuredViewportHeight.value;
  }
  return Math.max(560, props.viewportHeight || window.innerHeight - 140 || 800);
});

watch(
  () => [
    props.layoutMode,
    props.files.length,
    props.viewportHeight,
    props.fn.explorer.filteredSubdirectories.length,
  ],
  () => {
    nextTick(() => {
      measureContainer();
    });
  }
);

function getStreamUrl(file: FileItemModel): string {
  return props.fn.explorer.getFileStreamUrl(file, props.fn.devices.selectedDevice);
}

function getThumbOrStreamUrl(file: FileItemModel): string {
  if (file.thumbnail_url) return file.thumbnail_url;
  return getStreamUrl(file);
}

function getHdThumbUrl(file: FileItemModel): string {
  const thumb = file.thumbnail_url;
  if (thumb) {
    const urlObj = thumb.split("?");
    const pathPart = urlObj[0];
    const queryPart = urlObj[1] ? `?${urlObj[1]}` : "";
    if (pathPart.endsWith("_1024.webp")) {
      return thumb;
    }
    if (pathPart.endsWith(".webp")) {
      return `${pathPart.slice(0, -5)}_1024.webp${queryPart}`;
    }
    if (pathPart.endsWith("/thumbnail")) {
      const sep = thumb.includes("?") ? "&" : "?";
      return `${thumb}${sep}size=1024`;
    }
  }
  return getThumbOrStreamUrl(file);
}

function onImageLoad(ev: Event, file: FileItemModel) {
  const img = ev.target as HTMLImageElement;
  if (img && img.naturalWidth > 0 && img.naturalHeight > 0) {
    const key = file.hash || file.path;
    props.fn.explorer.recordImageAspectRatio?.(key, img.naturalWidth, img.naturalHeight);
  }
}

function getFileAspectRatio(file: FileItemModel): number {
  const key = file.hash || file.path;
  const cached = props.fn.explorer.imageAspectRatios?.[key];
  if (cached && cached > 0) return Math.max(0.45, Math.min(2.4, cached));
  if (file.image_width && file.image_height && file.image_height > 0) {
    return Math.max(0.45, Math.min(2.4, file.image_width / file.image_height));
  }
  return 1.0;
}

function handleRequestLoadMore() {
  (props.fn.explorer as any).loadMoreFiles?.(props.fn.devices.selectedDevice);
}
</script>
