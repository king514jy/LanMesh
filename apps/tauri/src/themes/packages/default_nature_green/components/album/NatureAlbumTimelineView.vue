<template>
  <div class="space-y-6 pl-5 pr-2 pt-2 pb-6 select-none">
    <div
      v-for="(group, idx) in virtualTimelineGroups"
      :key="group.dateKey"
      class="relative pl-8 space-y-3"
    >
      <!-- 时间轴纵向连接竖线 (第一组精准从首个圆环中心 19px 出发绝不露头，后续组向上延伸 24px 跨越 space-y 间隙完美无缝咬合) -->
      <div
        class="absolute left-[8px] w-[2px] pointer-events-none"
        :style="{
          backgroundColor: 'var(--theme-primary, #5E9142)',
          opacity: 0.55,
          top: idx === 0 ? '19px' : '-24px',
          bottom: idx === virtualTimelineGroups.length - 1 ? '12px' : '0px',
        }"
      ></div>

      <!-- 日期头部与按日全选 (relative 容器，节点圆环作为子元素挂载并用 top-1/2 严格垂直居中) -->
      <div
        class="nature-media-toolbar nature-album-date relative flex min-h-[38px] items-center justify-between gap-2"
      >
        <!-- 时间节点：纯单元素圆环 (绝对锁定在日期 item 垂直中心 line: top-1/2 -translate-y-1/2，与竖线 9px 严格同心) -->
        <div
          class="absolute -left-8 top-1/2 -translate-y-1/2 w-[18px] h-[18px] rounded-full border-[3.5px] bg-white dark:bg-slate-900 shadow-xs z-10 pointer-events-none"
          :style="{ borderColor: 'var(--theme-primary, #5E9142)' }"
        ></div>

        <div class="flex items-center space-x-3">
          <!-- 弱强调图标底座 -->
          <div
            class="w-7 h-7 rounded-lg flex items-center justify-center shrink-0"
            :style="{
              backgroundColor: 'var(--theme-primary-15, rgba(94, 145, 66, 0.15))',
              color: 'var(--theme-primary, #5E9142)',
            }"
          >
            <Calendar :size="15" class="stroke-[2.2]" />
          </div>

          <!-- 拍摄日期 (15px 粗体) -->
          <span class="text-[15px] font-bold text-slate-800 dark:text-slate-100 tracking-tight">
            {{ group.displayDate }}
          </span>

          <!-- 弱强调微细竖向分割条 -->
          <div
            class="h-3.5 w-px"
            :style="{ backgroundColor: 'var(--theme-primary-30, rgba(94, 145, 66, 0.3))' }"
          ></div>

          <!-- 星期几胶囊 -->
          <span class="text-xs font-medium text-slate-500 dark:text-slate-400">
            {{ group.weekday }}
          </span>

          <!-- 照片张数弱强调徽章 (自动标注当前阶段的排版模式) -->
          <span
            class="text-xs font-mono font-semibold px-2.5 py-0.5 rounded-full border flex items-center space-x-1"
            :style="{
              backgroundColor: 'var(--theme-primary-15, rgba(94, 145, 66, 0.15))',
              borderColor: 'var(--theme-primary-30, rgba(94, 145, 66, 0.25))',
              color: 'var(--theme-primary, #5E9142)',
            }"
          >
            <span>{{ t('albumTimeline.photoCount', { count: group.items.length }) }}</span>
          </span>
        </div>

        <button
          class="text-xs font-medium px-3 py-1 rounded-lg transition-all cursor-pointer flex items-center space-x-1.5 border"
          :class="
            isGroupAllSelected(group.items)
              ? 'bg-primary text-white border-primary shadow-xs font-semibold'
              : 'border-transparent text-slate-500 hover:text-primary hover:bg-white/80 dark:hover:bg-slate-800/80 dark:text-slate-400'
          "
          @click="toggleSelectGroup(group.items)"
        >
          <Check :size="13" class="stroke-[2.5]" />
          <span>{{ isGroupAllSelected(group.items) ? t('albumTimeline.unselectDay') : t('albumTimeline.selectDay') }}</span>
        </button>
      </div>

      <!-- 当日内容区占位 (若整组在视口外，使用预估算的精确物理高度进行骨架占位，避免跳动) -->
      <div
        v-if="!group.isVisible"
        :style="{ height: `${group.contentHeight}px` }"
      ></div>

      <!-- 当日内容区真实渲染 (在视口内) -->
      <div v-else>
        <!-- 阶段布局 A: 宫格模式 (<= 2 行时激活，方向感知自适应 3:4 / 1:1 / 4:3，复用全局通用宫格组件) -->
        <NatureAlbumGridView
          v-if="group.layoutType === 'grid'"
          :files="group.visibleGridItems"
          :card-size="cardSize"
          :container-width="contentWidth"
          :selected-paths="selectedPaths"
          :get-thumb-url="getThumbUrl"
          :get-aspect-ratio="getAspectRatio"
          disable-virtual-scroll
          @open="emit('open', $event)"
          @select="emit('select', $event)"
          @toggle-select="emit('toggleSelect', $event)"
          @contextmenu="(ev, f) => emit('contextmenu', ev, f)"
          @image-load="(ev, f) => emit('imageLoad', ev, f)"
        />

        <!-- 阶段布局 B: 独立瀑布流模式 (> 2 行时激活，组内闭环贪心短列优先，呈现原图自然构图) -->
        <div
          v-else
          class="relative w-full"
          :style="{
            height: `${group.contentHeight}px`,
          }"
        >
          <NatureAlbumPhotoCard
            v-for="box in group.visibleMasonryBoxes"
            :key="box.file.path"
            :file="box.file"
            :thumb-url="getThumbUrl(box.file)"
            :is-selected="selectedPaths.has(box.file.path)"
            aspect-class=""
            compact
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
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { useNatureI18n } from "../../i18n";

const { t } = useNatureI18n();
import { Check, Calendar } from "lucide-vue-next";
import type { FileItemModel } from "../../../../../core/types";
import NatureAlbumPhotoCard from "./NatureAlbumPhotoCard.vue";
import NatureAlbumGridView from "./NatureAlbumGridView.vue";

interface TimelineGroup {
  dateKey: string;
  displayDate: string;
  weekday: string;
  items: FileItemModel[];
}

interface MasonryBox {
  file: FileItemModel;
  top: number;
  left: number;
  width: number;
  height: number;
}

interface VirtualTimelineGroup extends TimelineGroup {
  layoutType: "grid" | "masonry";
  contentHeight: number;
  isVisible: boolean;
  visibleMasonryBoxes: MasonryBox[];
  visibleGridItems: FileItemModel[];
}

const props = withDefaults(
  defineProps<{
    files: FileItemModel[];
    cardSize?: number;
    containerWidth: number;
    localScrollTop: number;
    viewportHeight: number;
    selectedPaths: Set<string>;
    getThumbUrl: (file: FileItemModel) => string;
    getAspectRatio?: (file: FileItemModel) => number;
  }>(),
  {
    cardSize: 156,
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
const getWeekday = (idx: number) => t(`albumTimeline.weekdays.${idx}`);
const HEADER_HEIGHT = 44; // 日期条约 38px + 下方 space-y-3 (12px) 约为 44px
const GROUP_MARGIN_BOTTOM = 24; // 组间纵向跨度

// 组内容区实际可用宽度 (减去左侧时间竖线边距与右侧内边距约 60px)
const contentWidth = computed<number>(() => {
  return Math.max(260, (props.containerWidth || 600) - 60);
});

// 基准列数计算：基于卡片期望尺寸测算
const gridCols = computed<number>(() => {
  const minW = Math.max(90, Math.round(props.cardSize || 156));
  return Math.max(2, Math.floor((contentWidth.value + GRID_GAP) / (minW + GRID_GAP)));
});

// 所有阶段同源的基准列宽（保证纵向对齐线一致）
const colWidth = computed<number>(() => {
  const cols = gridCols.value;
  return Math.max(60, (contentWidth.value - (cols - 1) * GRID_GAP) / cols);
});

function getEffectiveTimestamp(f: FileItemModel): number {
  const raw = f.photo_meta?.taken_at || f.modified_at || 0;
  return raw > 1e11 ? raw : raw * 1000;
}

const timelineGroups = computed<TimelineGroup[]>(() => {
  const map = new Map<string, TimelineGroup>();
  const sorted = [...props.files].sort(
    (a, b) => getEffectiveTimestamp(b) - getEffectiveTimestamp(a)
  );

  for (const f of sorted) {
    const ms = getEffectiveTimestamp(f);
    const d = ms > 0 ? new Date(ms) : null;
    const dateKey = d
      ? `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`
      : t("albumTimeline.unknownDate");
    const displayDate = d
      ? t("albumTimeline.dateFormat", { y: d.getFullYear(), m: d.getMonth() + 1, d: d.getDate() })
      : t("albumTimeline.unknownShotDate");
    const weekday = d ? getWeekday(d.getDay()) : "";

    let grp = map.get(dateKey);
    if (!grp) {
      grp = { dateKey, displayDate, weekday, items: [] };
      map.set(dateKey, grp);
    }
    grp.items.push(f);
  }

  return Array.from(map.values());
});

const virtualTimelineGroups = computed<VirtualTimelineGroup[]>(() => {
  const groups = timelineGroups.value;
  const cols = gridCols.value;
  const w = colWidth.value;
  const maxGridItems = cols * 2; // 2 行以内判定为低密度，走宫格；> 2 行走瀑布流
  const getRatio = props.getAspectRatio || (() => 1.0);

  const minY = props.localScrollTop - 800;
  const maxY = props.localScrollTop + props.viewportHeight + 800;

  let accY = 0;

  return groups.map((g) => {
    const isMasonry = g.items.length > maxGridItems;
    let contentHeight = 0;
    const masonryBoxes: MasonryBox[] = [];

    if (!isMasonry) {
      // 宫格模式 (<= 2 行)：方向感知测算精确高度
      const rows = Math.max(1, Math.ceil(g.items.length / cols));
      let multiplier = 1.0;
      if (g.items.length === 1) {
        const r = getRatio(g.items[0]);
        if (r <= 0.88) multiplier = 4 / 3;
        else if (r >= 1.25) multiplier = 3 / 4;
        else multiplier = 1.0;
      } else if (g.items.length <= 6) {
        let p = 0;
        let l = 0;
        for (const f of g.items) {
          const r = getRatio(f);
          if (r <= 0.88) p++;
          else if (r >= 1.22) l++;
        }
        if (p === g.items.length) multiplier = 4 / 3;
        else if (l === g.items.length) multiplier = 3 / 4;
        else multiplier = 1.0;
      }
      const cardH = Math.round(w * multiplier);
      contentHeight = Math.max(0, rows * cardH + (rows - 1) * GRID_GAP);
    } else {
      // 瀑布流模式 (> 2 行)：组内闭环贪心短列优先算法
      const colHeights: number[] = Array.from({ length: cols }, () => 0);
      for (const f of g.items) {
        let shortestCol = 0;
        for (let i = 1; i < cols; i++) {
          if (colHeights[i] < colHeights[shortestCol]) {
            shortestCol = i;
          }
        }
        const rawRatio = getRatio(f);
        // 限制宽高比在 0.48 (长竖图) ~ 2.2 (超宽风光图) 之间，保持卡片比例得体
        const ratio = Math.max(0.48, Math.min(2.2, rawRatio || 1.0));
        const height = Math.round(w / ratio);
        const top = Math.round(colHeights[shortestCol]);
        const left = Math.round(shortestCol * (w + GRID_GAP));

        masonryBoxes.push({
          file: f,
          top,
          left,
          width: Math.round(w),
          height,
        });

        colHeights[shortestCol] += height + GRID_GAP;
      }
      const maxColH = colHeights.length > 0 ? Math.max(...colHeights) : 0;
      contentHeight = Math.max(0, Math.round(maxColH - GRID_GAP));
    }

    const groupStartY = accY;
    const groupEndY = accY + HEADER_HEIGHT + contentHeight;
    accY = groupEndY + GROUP_MARGIN_BOTTOM;

    const isVisible = groupEndY >= minY && groupStartY <= maxY;
    if (!isVisible) {
      return {
        ...g,
        layoutType: isMasonry ? "masonry" : "grid",
        contentHeight,
        isVisible: false,
        visibleMasonryBoxes: [],
        visibleGridItems: [],
      };
    }

    // 视口内真实渲染：
    if (!isMasonry) {
      return {
        ...g,
        layoutType: "grid",
        contentHeight,
        isVisible: true,
        visibleMasonryBoxes: [],
        visibleGridItems: g.items,
      };
    } else {
      // 瀑布流组内分片：如果照片很多，做视口裁剪，只渲染可视区域及其缓冲项
      let visibleBoxes = masonryBoxes;
      if (masonryBoxes.length > 36) {
        const groupContentTopY = groupStartY + HEADER_HEIGHT;
        const relMinY = Math.max(0, minY - groupContentTopY);
        const relMaxY = maxY - groupContentTopY;
        visibleBoxes = masonryBoxes.filter(
          (b) => b.top + b.height >= relMinY && b.top <= relMaxY
        );
      }
      return {
        ...g,
        layoutType: "masonry",
        contentHeight,
        isVisible: true,
        visibleMasonryBoxes: visibleBoxes,
        visibleGridItems: [],
      };
    }
  });
});

function isGroupAllSelected(items: FileItemModel[]): boolean {
  if (items.length === 0) return false;
  return items.every((f) => props.selectedPaths.has(f.path));
}

function toggleSelectGroup(items: FileItemModel[]) {
  const allSelected = isGroupAllSelected(items);
  for (const f of items) {
    const has = props.selectedPaths.has(f.path);
    if (allSelected && has) {
      emit("toggleSelect", f.path);
    } else if (!allSelected && !has) {
      emit("toggleSelect", f.path);
    }
  }
}
</script>
