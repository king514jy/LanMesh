<template>
  <div class="nature-explorer-toolbar">
    <!-- 左侧：面包屑层级导航 -->
    <nav ref="breadcrumbNav" class="nature-breadcrumbs" :aria-label="t('explorer.root')">
      <button
        v-if="fn.explorer.parentPath"
        class="nature-breadcrumb-back h-7 shrink-0 rounded-lg flex items-center justify-center text-slate-500 hover:text-primary hover:bg-black/[0.04] dark:hover:bg-white/[0.06] transition-all cursor-pointer"
        :title="t('explorer.backUp')"
        @click="goUp"
      >
        <ArrowUp :size="16" />
      </button>

      <!-- 面包屑根节点胶囊 (平滑通透，hover 产生轻微玉质高亮) -->
      <button
        class="nature-breadcrumb-root rounded-lg text-slate-700 dark:text-slate-200 hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-primary transition-colors cursor-pointer"
        :title="rootLabel"
        @click="goRoot"
      >
        <Server v-if="fn.explorer.activeMount" :size="15" class="text-primary shrink-0" />
        <HardDrive v-else :size="15" class="text-primary shrink-0" />
        <span class="truncate">{{ rootLabel }}</span>
      </button>

      <template v-if="hiddenCrumbItems.length">
        <span aria-hidden="true" class="nature-breadcrumb-separator">/</span>
        <button
          type="button"
          class="nature-breadcrumb-overflow flex h-7 shrink-0 items-center justify-center rounded-lg text-slate-600 hover:bg-black/[0.04] hover:text-primary dark:text-slate-300 dark:hover:bg-white/[0.06]"
          :aria-label="t('explorer.hiddenFolders')"
          :title="t('explorer.hiddenFolders')"
          aria-haspopup="menu"
          :aria-controls="crumbMenuId"
          :aria-expanded="isCrumbMenuOpen"
          @click="crumbMenu?.toggle($event)"
        >
          <Ellipsis :size="16" aria-hidden="true" />
        </button>
        <Menu
          :id="crumbMenuId"
          ref="crumbMenu"
          :model="hiddenCrumbItems"
          :aria-label="t('explorer.hiddenFolders')"
          class="nature-breadcrumb-menu"
          popup
          @show="isCrumbMenuOpen = true"
          @hide="isCrumbMenuOpen = false"
        />
      </template>

      <template v-for="crumb in visibleCrumbs" :key="crumb.path">
        <span aria-hidden="true" class="nature-breadcrumb-separator">/</span>
        <button
          class="nature-breadcrumb-item rounded-lg transition-colors truncate cursor-pointer hover:bg-black/[0.04] dark:hover:bg-white/[0.06]"
          :class="crumb === currentCrumb ? 'nature-breadcrumb-current' : 'text-slate-600 dark:text-slate-300 hover:text-primary'"
          :aria-current="crumb === currentCrumb ? 'location' : undefined"
          :title="crumb.path"
          @click="drillTo(crumb.path)"
        >
          {{ crumb.name }}
        </button>
      </template>

      <!-- 快速复制物理路径 -->
      <button
        v-if="fn.explorer.currentPath"
        class="nature-breadcrumb-copy h-7 rounded-lg flex items-center justify-center text-slate-400 hover:text-primary hover:bg-black/[0.04] dark:hover:bg-white/[0.06] transition-all shrink-0 cursor-pointer"
        :title="t('contextMenu.copyPath')"
        @click="copyCurrentPath"
      >
        <Copy :size="13" />
      </button>

      <!-- 用完整路径的固有宽度计算折叠，避免显示项变化反过来影响测量。 -->
      <div class="nature-breadcrumb-measurer" aria-hidden="true">
        <div ref="breadcrumbMeasure" class="nature-breadcrumb-measure-row">
          <span v-if="fn.explorer.parentPath" class="nature-breadcrumb-back" />
          <span class="nature-breadcrumb-root">
            <span class="w-[15px] shrink-0" />
            <span class="truncate">{{ rootLabel }}</span>
          </span>
          <span ref="breadcrumbMeasureMenu" class="nature-breadcrumb-measure-group">
            <span class="nature-breadcrumb-separator">/</span>
            <span class="nature-breadcrumb-overflow" />
          </span>
          <span v-for="crumb in crumbs" :key="crumb.path" data-crumb class="nature-breadcrumb-measure-group">
            <span class="nature-breadcrumb-separator">/</span>
            <span class="nature-breadcrumb-item" :class="{ 'nature-breadcrumb-current': crumb === currentCrumb }">
              {{ crumb.name }}
            </span>
          </span>
          <span v-if="fn.explorer.currentPath" class="nature-breadcrumb-copy" />
        </div>
      </div>
    </nav>

    <!-- 右侧：视图切换、批量操作与快捷动作 (统一字号、行高与内边距，自然对齐) -->
    <div class="nature-explorer-actions">
      <SelectButton
        v-if="fn.explorer.currentPath"
        v-model="fn.explorer.viewMode"
        :options="viewModeOptions"
        optionLabel="label"
        optionValue="value"
        :allowEmpty="false"
        size="small"
        class="shrink-0"
        :title="fn.explorer.viewMode === 'grid' ? t('explorerHeaderExt.gridViewTip', { key: zoomWheelLabel }) : t('explorer.tableView')"
      >
        <template #option="slotProps">
          <component :is="slotProps.option.icon" :size="14" />
        </template>
      </SelectButton>

      <!-- 普通目录网格缩放比例指示与一键重置 (音乐目录由表头中间专属滑块控制) -->
      <Button
        v-if="fn.explorer.currentPath && fn.explorer.viewMode === 'grid' && !(fn.explorer.isMusicFolder && fn.system.musicAutoDetect) && fn.explorer.gridSize !== 112"
        text
        severity="secondary"
        size="small"
        class="text-xs font-mono px-2 py-1 h-7 rounded-lg text-slate-500 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors flex items-center space-x-1 shrink-0"
        :title="t('explorerHeaderExt.zoomTooltip', { pct: fn.explorer.gridZoomPercent, key: zoomWheelLabel, reset: resetLabel })"
        @click="fn.explorer.resetGridSize()"
      >
        <ZoomIn :size="12" />
        <span>{{ fn.explorer.gridZoomPercent }}%</span>
      </Button>

      <!-- 知识大厅入口 -->
      <Button
        v-if="fn.devices.selectedDevice.is_local"
        size="small"
        severity="secondary"
        outlined
        class="flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium !border-[var(--theme-primary-30)] hover:!border-primary hover:!bg-[var(--theme-primary-10)] focus-visible:!outline-primary"
        :title="t('explorerHeaderExt.kbHallTip')"
        @click="emit('openKnowledgeBase')"
      >
        <Brain :size="14" class="text-primary" />
        <span class="text-primary font-medium">{{ t("explorerHeaderExt.kbHall") }}</span>
      </Button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useId, watch } from "vue";
import Button from "primevue/button";
import SelectButton from "primevue/selectbutton";
import Menu from "primevue/menu";
import {
  ArrowUp,
  HardDrive,
  Server,
  Copy,
  Ellipsis,
  LayoutGrid,
  List,
  ZoomIn,
  Brain,
} from "lucide-vue-next";
import { useToast } from "primevue/usetoast";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { formatHotkey } from "../../../../core/utils/platform";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const zoomWheelLabel = formatHotkey("Mod+Wheel");
const resetLabel = formatHotkey("Mod+0");

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const emit = defineEmits<{
  (e: "openShareManager"): void;
  (e: "openKnowledgeBase"): void;
}>();

const toast = useToast();
const crumbMenuId = useId();
const crumbMenu = ref<InstanceType<typeof Menu> | null>(null);
const isCrumbMenuOpen = ref(false);

const rootLabel = computed(() => {
  const device = props.fn.devices.selectedDevice;
  return props.fn.explorer.activeMount?.name
    ?? (device.is_local ? t("localShare.title") : device.remark || device.name);
});
const crumbs = computed(() => props.fn.explorer.breadcrumbs);
const currentCrumb = computed(() => crumbs.value[crumbs.value.length - 1]);
const breadcrumbNav = ref<HTMLElement | null>(null);
const breadcrumbMeasure = ref<HTMLElement | null>(null);
const breadcrumbMeasureMenu = ref<HTMLElement | null>(null);
const hiddenCrumbCount = ref(0);
const visibleCrumbs = computed(() => crumbs.value.slice(hiddenCrumbCount.value));
const hiddenCrumbItems = computed(() => {
  return crumbs.value.slice(0, hiddenCrumbCount.value).map((crumb) => ({
    key: crumb.path,
    label: crumb.name,
    command: () => drillTo(crumb.path),
  }));
});

function updateCrumbOverflow() {
  const nav = breadcrumbNav.value;
  const measure = breadcrumbMeasure.value;
  const menu = breadcrumbMeasureMenu.value;
  if (!nav || !measure || !menu) return;

  const gap = Number.parseFloat(getComputedStyle(measure).columnGap);
  const availableWidth = nav.getBoundingClientRect().width;
  const fullWidthWithMenu = measure.getBoundingClientRect().width;
  const menuWidth = menu.getBoundingClientRect().width + gap;
  let hidden = 0;

  if (fullWidthWithMenu - menuWidth > availableWidth) {
    let requiredWidth = fullWidthWithMenu;
    const parents = Array.from(measure.querySelectorAll("[data-crumb]")).slice(0, -1);
    for (const parent of parents) {
      if (requiredWidth <= availableWidth) break;
      requiredWidth -= parent.getBoundingClientRect().width + gap;
      hidden++;
    }
  }

  hiddenCrumbCount.value = hidden;
}

let breadcrumbObserver: ResizeObserver | undefined;
onMounted(() => {
  breadcrumbObserver = new ResizeObserver(updateCrumbOverflow);
  if (breadcrumbNav.value) breadcrumbObserver.observe(breadcrumbNav.value);
  if (breadcrumbMeasure.value) breadcrumbObserver.observe(breadcrumbMeasure.value);
  updateCrumbOverflow();
});
watch(crumbs, updateCrumbOverflow, { flush: "post" });
onBeforeUnmount(() => breadcrumbObserver?.disconnect());

const viewModeOptions = [
  { label: t("explorerHeaderExt.grid"), value: "grid", icon: LayoutGrid },
  { label: t("explorerHeaderExt.table"), value: "table", icon: List },
];

const goRoot = () => {
  if (props.fn.explorer.activeMount) {
    props.fn.explorer.browseMount(props.fn.explorer.activeMount, "/");
    return;
  }
  props.fn.explorer.cancelPendingBrowse?.();
  props.fn.explorer.currentPath = "";
  props.fn.explorer.isLoading = false;
  props.fn.explorer.subdirectories = [];
  props.fn.explorer.files = [];
  props.fn.explorer.loadShares(props.fn.devices.selectedDevice);
};

const goUp = () => {
  if (props.fn.explorer.activeMount) {
    if (props.fn.explorer.parentPath) {
      props.fn.explorer.browseMount(props.fn.explorer.activeMount, props.fn.explorer.parentPath);
    } else {
      props.fn.explorer.browseMount(props.fn.explorer.activeMount, "/");
    }
    return;
  }
  if (props.fn.explorer.parentPath) {
    const normParent = props.fn.explorer.parentPath.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
    const matchedShare = props.fn.explorer.shares.find((s) => {
      const normS = s.path.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
      return normParent === normS || normParent.startsWith(normS + "\\");
    });
    if (matchedShare) {
      props.fn.explorer.browse(props.fn.devices.selectedDevice, props.fn.explorer.parentPath);
    } else {
      goRoot();
    }
  } else {
    goRoot();
  }
};

const drillTo = (path: string) => {
  if (props.fn.explorer.activeMount) {
    props.fn.explorer.browseMount(props.fn.explorer.activeMount, path);
    return;
  }
  props.fn.explorer.browse(props.fn.devices.selectedDevice, path);
};

const copyCurrentPath = async () => {
  if (!props.fn.explorer.currentPath) return;
  try {
    await navigator.clipboard.writeText(props.fn.explorer.currentPath);
    toast.add({
      severity: "success",
      summary: t("explorerHeaderExt.copiedPath"),
      detail: props.fn.explorer.currentPath,
      life: 2000,
    });
  } catch (_) {}
};
</script>
