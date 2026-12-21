<template>
  <div
    class="relative w-full"
    :style="{
      height: `${masonryLayout.totalHeight}px`,
    }"
  >
    <NatureAlbumPhotoCard
      v-for="box in visibleMasonryBoxes"
      :key="box.file.path"
      :file="box.file"
      :thumb-url="getThumbUrl(box.file)"
      :is-selected="selectedPaths.has(box.file.path)"
      aspect-class=""
      :box-style="{
        position: 'absolute',
        top: `${box.top}px`,
        left: `${box.left}px`,
        width: `${box.width}px`,
        height: `${box.height}px`,
      }"
      @open="emit('open', $event)"
      @select="emit('select', $event)"
      @toggle-select="emit('toggleSelect', $event)"
      @contextmenu="(ev, f) => emit('contextmenu', ev, f)"
      @image-load="(ev, f) => emit('imageLoad', ev, f)"
    />
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import type { FileItemModel } from "../../../../../core/types";
import NatureAlbumPhotoCard from "./NatureAlbumPhotoCard.vue";

interface MasonryBox {
  file: FileItemModel;
  top: number;
  left: number;
  width: number;
  height: number;
}

const props = defineProps<{
  files: FileItemModel[];
  cardSize: number;
  containerWidth: number;
  localScrollTop: number;
  viewportHeight: number;
  selectedPaths: Set<string>;
  getThumbUrl: (file: FileItemModel) => string;
  getAspectRatio: (file: FileItemModel) => number;
}>();

const emit = defineEmits<{
  (e: "open", file: FileItemModel): void;
  (e: "select", file: FileItemModel): void;
  (e: "toggleSelect", path: string): void;
  (e: "contextmenu", ev: MouseEvent, file: FileItemModel): void;
  (e: "imageLoad", ev: Event, file: FileItemModel): void;
}>();

const MASONRY_GAP = 14;

const masonryColumnCount = computed<number>(() => {
  const colWidth = Math.max(110, props.cardSize || 156);
  return Math.max(2, Math.min(7, Math.floor((props.containerWidth + MASONRY_GAP) / (colWidth + MASONRY_GAP))));
});

const masonryLayout = computed<{ boxes: MasonryBox[]; totalHeight: number }>(() => {
  const colsCount = masonryColumnCount.value;
  const colWidth = Math.max(80, (props.containerWidth - (colsCount - 1) * MASONRY_GAP) / colsCount);
  const colHeights: number[] = Array.from({ length: colsCount }, () => 0);
  const boxes: MasonryBox[] = [];

  for (const f of props.files) {
    let shortestCol = 0;
    for (let i = 1; i < colsCount; i++) {
      if (colHeights[i] < colHeights[shortestCol]) {
        shortestCol = i;
      }
    }
    const ratio = props.getAspectRatio(f);
    const height = Math.round(colWidth / ratio);
    const top = Math.round(colHeights[shortestCol]);
    const left = Math.round(shortestCol * (colWidth + MASONRY_GAP));

    boxes.push({
      file: f,
      top,
      left,
      width: Math.round(colWidth),
      height,
    });

    colHeights[shortestCol] += height + MASONRY_GAP;
  }

  const maxColH = colHeights.length > 0 ? Math.max(...colHeights) : 0;
  return {
    boxes,
    totalHeight: Math.max(0, Math.round(maxColH - MASONRY_GAP)),
  };
});

const visibleMasonryBoxes = computed<MasonryBox[]>(() => {
  const all = masonryLayout.value.boxes;
  if (all.length <= 60) return all;
  const overscanPx = 900;
  const minY = props.localScrollTop - overscanPx;
  const maxY = props.localScrollTop + props.viewportHeight + overscanPx;
  return all.filter((b) => b.top + b.height >= minY && b.top <= maxY);
});
</script>
