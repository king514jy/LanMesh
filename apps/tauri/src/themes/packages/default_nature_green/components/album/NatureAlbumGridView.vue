<template>
  <div
    class="w-full"
    :style="
      disableVirtualScroll
        ? {}
        : {
            paddingTop: `${virtualGridState.topPadding}px`,
            paddingBottom: `${virtualGridState.bottomPadding}px`,
          }
    "
  >
    <div
      class="grid gap-3"
      :style="{
        gridTemplateColumns: `repeat(${gridCols}, minmax(0, 1fr))`,
      }"
    >
      <NatureAlbumPhotoCard
        v-for="file in virtualGridState.visibleItems"
        :key="file.path"
        :file="file"
        :thumb-url="getThumbUrl(file)"
        :is-selected="selectedPaths.has(file.path)"
        :aspect-class="resolvedAspectClass"
        compact
        @open="emit('open', $event)"
        @select="emit('select', $event)"
        @toggle-select="emit('toggleSelect', $event)"
        @contextmenu="(ev, f) => emit('contextmenu', ev, f)"
        @image-load="(ev, f) => emit('imageLoad', ev, f)"
      />
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import type { FileItemModel } from "../../../../../core/types";
import NatureAlbumPhotoCard from "./NatureAlbumPhotoCard.vue";

const props = withDefaults(
  defineProps<{
    files: FileItemModel[];
    cardSize?: number;
    containerWidth: number;
    localScrollTop?: number;
    viewportHeight?: number;
    selectedPaths: Set<string>;
    getThumbUrl: (file: FileItemModel) => string;
    getAspectRatio?: (file: FileItemModel) => number;
    disableVirtualScroll?: boolean;
    aspectRatioClass?: string;
  }>(),
  {
    cardSize: 156,
    localScrollTop: 0,
    viewportHeight: 800,
    disableVirtualScroll: false,
  }
);

const emit = defineEmits<{
  (e: "open", file: FileItemModel): void;
  (e: "select", file: FileItemModel): void;
  (e: "toggleSelect", path: string): void;
  (e: "contextmenu", ev: MouseEvent, file: FileItemModel): void;
  (e: "imageLoad", ev: Event, file: FileItemModel): void;
}>();

const GRID_GAP = 12;

// 方向感知与黄金公约数自适应：
// 1. 若外部显式指定 aspectRatioClass，直接采用；
// 2. 单张图时按单图方向自适应（竖图 3:4 / 横图 4:3 / 方图 1:1）；
// 3. 少量图（<=6张）时按组主导方向自适应（全竖 3:4 / 全横 4:3 / 混合 1:1）；
// 4. 海量大图时采用 1:1 正方形黄金最大公约数（保住人物五官中心，零留白）。
const resolvedAspectClass = computed<string>(() => {
  if (props.aspectRatioClass) {
    return props.aspectRatioClass;
  }
  const files = props.files;
  if (!files || files.length === 0) return "aspect-square";

  const getRatio = props.getAspectRatio || (() => 1.0);

  // 单张图场景：还原自身构图
  if (files.length === 1) {
    const r = getRatio(files[0]);
    if (r <= 0.88) return "aspect-[3/4]";
    if (r >= 1.25) return "aspect-[4/3]";
    return "aspect-square";
  }

  // 少量图场景（例如时间轴低密度组，<= 6 张）：
  if (files.length <= 6) {
    let portraits = 0;
    let landscapes = 0;
    for (const f of files) {
      const r = getRatio(f);
      if (r <= 0.88) portraits++;
      else if (r >= 1.22) landscapes++;
    }
    if (portraits === files.length) return "aspect-[3/4]"; // 全是竖图
    if (landscapes === files.length) return "aspect-[4/3]"; // 全是横图
    return "aspect-square"; // 混合时采用 1:1 正方形，居中对焦保住主体
  }

  // 海量全量宫格：统一 1:1 正方形
  return "aspect-square";
});

const gridCols = computed<number>(() => {
  const minW = Math.max(88, Math.round(props.cardSize || 156));
  return Math.max(1, Math.floor((props.containerWidth + GRID_GAP) / (minW + GRID_GAP)));
});

const gridRowStride = computed<number>(() => {
  const cols = gridCols.value;
  const colW = (props.containerWidth - (cols - 1) * GRID_GAP) / cols;
  const aspect = resolvedAspectClass.value;

  let multiplier = 1.0;
  if (aspect === "aspect-[3/4]") multiplier = 4 / 3;
  else if (aspect === "aspect-[4/3]") multiplier = 3 / 4;
  else multiplier = 1.0;

  const cardH = colW * multiplier;
  return Math.max(60, cardH + GRID_GAP);
});

const virtualGridState = computed(() => {
  if (props.disableVirtualScroll) {
    return {
      topPadding: 0,
      bottomPadding: 0,
      visibleItems: props.files,
    };
  }

  const total = props.files.length;
  const cols = gridCols.value;
  const totalRows = Math.ceil(total / cols);
  if (totalRows <= 10) {
    return {
      topPadding: 0,
      bottomPadding: 0,
      visibleItems: props.files,
    };
  }

  const stride = gridRowStride.value;
  const overscanRows = 4;
  const startRow = Math.max(0, Math.floor(props.localScrollTop / stride) - overscanRows);
  const endRow = Math.min(
    totalRows - 1,
    Math.ceil((props.localScrollTop + props.viewportHeight) / stride) + overscanRows
  );

  const startIdx = startRow * cols;
  const endIdx = Math.min(total, (endRow + 1) * cols);
  const topPadding = Math.round(startRow * stride);
  const bottomPadding = Math.max(0, Math.round((totalRows - 1 - endRow) * stride));

  return {
    topPadding,
    bottomPadding,
    visibleItems: props.files.slice(startIdx, endIdx),
  };
});
</script>
