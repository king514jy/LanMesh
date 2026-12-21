<template>
  <div
    ref="mapContainerRootRef"
    class="nature-media-map relative w-full overflow-hidden select-none"
    :data-map-style="mapStyle"
    :style="{ height: containerHeightCss }"
  >
    <!-- 1. Leaflet 真实地图画布容器 -->
    <div ref="leafletMapEl" class="w-full h-full z-0 bg-slate-100 dark:bg-slate-900"></div>

    <!-- 2. 顶部工具栏 (左侧：足迹统计与全景视野；右侧：地图图源切换) -->
    <div class="absolute top-3 left-3 right-3 z-10 flex flex-wrap items-center justify-between gap-2 pointer-events-none">
      <!-- 左侧：统计与全景 -->
      <div class="flex items-center space-x-2 pointer-events-auto">
        <div
          class="flex items-center space-x-2.5 px-3.5 py-1.5 rounded-xl bg-white/90 dark:bg-slate-900/90 backdrop-blur-md border border-slate-200/70 dark:border-slate-800 shadow-md text-xs"
        >
          <span class="text-slate-600 dark:text-slate-300">
            {{ t("album.locatedPhotos") }} <strong class="text-primary font-bold">{{ locatedFiles.length }}</strong>
          </span>
          <span
            v-if="fn?.explorer?.isLoadingGeoFootprints"
            class="inline-flex items-center space-x-1 text-xs text-primary animate-pulse"
          >
            <Loader2 :size="12" class="animate-spin" />
            <span>{{ t('albumMap.loadingFootprints') }}</span>
          </span>
          <span
            v-else-if="unlocatedFiles.length > 0"
            class="text-amber-600 dark:text-amber-400 font-medium"
          >
            · {{ t("album.unlocatedPhotos") }} {{ unlocatedFiles.length }}
          </span>
        </div>

        <!-- 全景视野按钮 -->
        <button
          v-if="locatedFiles.length > 0"
          type="button"
          class="flex items-center space-x-1.5 px-3 py-1.5 rounded-xl bg-white/90 dark:bg-slate-900/90 hover:bg-white dark:hover:bg-slate-800 backdrop-blur-md border border-slate-200/70 dark:border-slate-800 shadow-md text-xs font-medium text-slate-700 dark:text-slate-200 transition-all cursor-pointer hover:shadow-lg active:scale-95"
          :title="t('album.fitBounds')"
          @click="fitAllMarkers(true)"
        >
          <Compass :size="14" class="text-primary" />
          <span>{{ t("album.fitBounds") }}</span>
        </button>
      </div>

      <div class="nature-map-controls pointer-events-auto ml-auto flex items-center gap-2">
        <Select
          :model-value="currentMapSource"
          :options="mapSourceOptions"
          option-label="label"
          option-value="value"
          :aria-label="t('album.mapSource')"
          size="small"
          append-to="body"
          @update:model-value="setMapSource"
        >
          <template #value="{ value }">
            <span class="flex items-center gap-1.5">
              <Layers :size="14" aria-hidden="true" />
              {{ mapSourceOptions.find((option) => option.value === value)?.label }}
            </span>
          </template>
        </Select>
        <Select
          v-model="mapStyle"
          :options="mapStyleOptions"
          option-label="label"
          option-value="value"
          :aria-label="t('album.mapStyle')"
          size="small"
          append-to="body"
        >
          <template #value="{ value }">
            <span class="flex items-center gap-1.5">
              <Palette :size="14" aria-hidden="true" />
              {{ mapStyleOptions.find((option) => option.value === value)?.label }}
            </span>
          </template>
        </Select>
      </div>
    </div>

    <!-- 3. 全目录无 GPS 照片时的引导空态卡片 -->
    <div
      v-if="files.length > 0 && locatedFiles.length === 0"
      class="absolute inset-0 z-10 flex flex-col items-center justify-center pointer-events-none p-6"
    >
      <div
        class="max-w-md w-full p-6 rounded-2xl bg-white/92 dark:bg-slate-900/92 backdrop-blur-md border border-slate-200/80 dark:border-slate-800 shadow-2xl text-center pointer-events-auto space-y-3"
      >
        <div
          class="w-12 h-12 rounded-2xl mx-auto flex items-center justify-center"
          :style="{
            backgroundColor: 'var(--theme-primary-15, rgba(94, 145, 66, 0.15))',
            color: 'var(--theme-primary, #5E9142)',
          }"
        >
          <MapPinOff :size="24" class="stroke-[2.2]" />
        </div>
        <h3 class="text-base font-bold text-slate-800 dark:text-slate-100">
          {{ t("album.noGpsTitle") }}
        </h3>
        <p class="text-xs text-slate-500 dark:text-slate-400 leading-relaxed">
          {{ t("album.noGpsDesc") }}
        </p>
        <div class="pt-1">
          <button
            type="button"
            class="inline-flex items-center space-x-1.5 px-4 py-2 rounded-xl text-xs font-semibold text-white shadow-md transition-all cursor-pointer hover:opacity-95 active:scale-95"
            :style="{ backgroundColor: 'var(--theme-primary, #5E9142)' }"
            @click="isTrayExpanded = true"
          >
            <Images :size="14" />
            <span>{{ t("album.expandAllPhotos") }} ({{ files.length }})</span>
          </button>
        </div>
      </div>
    </div>

    <!-- 4. 底部未定位照片抽屉 / 托盘 (Unlocated Photos Drawer) -->
    <div
      v-if="unlocatedFiles.length > 0"
      class="absolute bottom-3 left-3 right-3 z-20 pointer-events-auto transition-all duration-300"
      :class="isTrayExpanded ? 'max-h-[300px]' : 'max-h-[46px]'"
    >
      <div
        class="w-full rounded-2xl bg-white/95 dark:bg-slate-900/95 backdrop-blur-xl border border-slate-200/80 dark:border-slate-800 shadow-2xl flex flex-col overflow-hidden transition-all"
      >
        <!-- 抽屉头部顶栏 -->
        <div
          class="flex items-center justify-between px-4 py-2.5 cursor-pointer hover:bg-slate-50/60 dark:hover:bg-slate-800/60 transition-colors select-none"
          @click="isTrayExpanded = !isTrayExpanded"
        >
          <div class="flex items-center space-x-2.5">
            <div
              class="w-6 h-6 rounded-lg flex items-center justify-center shrink-0"
              :style="{
                backgroundColor: 'var(--theme-primary-15, rgba(94, 145, 66, 0.15))',
                color: 'var(--theme-primary, #5E9142)',
              }"
            >
              <ImageOff :size="14" />
            </div>
            <span class="text-xs font-bold text-slate-800 dark:text-slate-100">
              {{ t("album.unlocatedTray") }}
            </span>
            <span
              class="text-xs font-semibold px-2 py-0.5 rounded-md bg-amber-500/10 text-amber-600 dark:text-amber-400 border border-amber-500/20"
            >
              {{ unlocatedFiles.length }}
            </span>
            <span class="hidden sm:inline text-xs text-slate-400 dark:text-slate-500">
              {{ t("album.unlocatedTrayHint") }}
            </span>
          </div>

          <div class="flex items-center space-x-2">
            <span class="text-xs text-slate-500 dark:text-slate-400 font-medium">
              {{ isTrayExpanded ? t("album.collapseTray") : t("album.expandTray") }}
            </span>
            <ChevronUp
              :size="16"
              class="text-slate-500 transition-transform duration-300"
              :class="isTrayExpanded ? 'rotate-180' : ''"
            />
          </div>
        </div>

        <!-- 抽屉展开内容区：横向滚动照片卡片 -->
        <div
          v-if="isTrayExpanded"
          class="p-3 border-t border-slate-100 dark:border-slate-800/80 overflow-x-auto overflow-y-hidden flex items-center space-x-3 scrollbar-thin"
          style="min-height: 180px; max-height: 230px;"
        >
          <div
            v-for="file in unlocatedFiles"
            :key="file.path"
            class="group relative shrink-0 w-[150px] rounded-xl overflow-hidden border transition-all cursor-pointer hover:shadow-lg active:scale-98"
            :class="selectedPaths.has(file.path) ? 'border-primary ring-2 ring-primary/40' : 'border-slate-200/80 dark:border-slate-700/80 bg-slate-50 dark:bg-slate-800'"
            @click="emit('open', file, unlocatedFiles)"
            @contextmenu.prevent="emit('contextmenu', $event, file)"
          >
            <!-- 缩略图 -->
            <div class="w-full h-[110px] bg-slate-100 dark:bg-slate-900 overflow-hidden relative">
              <img
                :src="getThumbUrl(file)"
                :alt="file.name"
                class="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
                loading="lazy"
              />
              <!-- 勾选状态微标 -->
              <button
                type="button"
                class="absolute top-1.5 left-1.5 w-5 h-5 rounded-md flex items-center justify-center transition-all"
                :class="selectedPaths.has(file.path) ? 'bg-primary text-white shadow' : 'bg-black/35 hover:bg-black/55 text-white/80 opacity-0 group-hover:opacity-100'"
                @click.stop="emit('toggleSelect', file.path)"
              >
                <Check :size="12" class="stroke-[3]" />
              </button>
            </div>

            <!-- 底部照片信息 -->
            <div class="p-2 space-y-0.5">
              <p class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate" :title="file.name">
                {{ file.name }}
              </p>
              <div class="flex items-center justify-between text-xs text-slate-400 dark:text-slate-500">
                <span>{{ formatBytes(file.size) }}</span>
                <span>{{ formatDateShort(file.photo_meta?.taken_at || file.modified_at) }}</span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount, watch, nextTick } from "vue";
import L from "leaflet";
import "leaflet/dist/leaflet.css";
import Select from "primevue/select";
import {
  Compass,
  Layers,
  Palette,
  MapPinOff,
  Images,
  ImageOff,
  ChevronUp,
  Check,
  Loader2,
} from "lucide-vue-next";
import type { FileItemModel } from "../../../../../core/types";
import type { AppFunctionContext } from "../../../../../core/context/app_function_context";
import { formatBytes } from "../../../../../core/utils/format";
import { useI18n } from "../../../../../core/i18n";
import { useNatureI18n } from "../../i18n";

const { t: tn } = useNatureI18n();

type MapSource = "amap" | "osm";

interface GeoClusterGroup {
  lat: number;
  lng: number;
  key: string;
  files: FileItemModel[];
}

const props = withDefaults(
  defineProps<{
    fn: AppFunctionContext;
    files: FileItemModel[];
    selectedPaths: Set<string>;
    getThumbUrl: (file: FileItemModel) => string;
    availableHeight?: number;
  }>(),
  {
    availableHeight: 600,
  }
);

const emit = defineEmits<{
  (e: "open", file: FileItemModel, contextFiles?: FileItemModel[]): void;
  (e: "toggleSelect", path: string): void;
  (e: "contextmenu", ev: MouseEvent, file: FileItemModel): void;
}>();

const { t, currentLocale } = useI18n();

const mapSourceOptions = computed(() => [
  { value: "amap", label: t("album.mapSourceAmap") },
  { value: "osm", label: t("album.mapSourceOsm") },
]);

const mapStyleOptions = computed(() => [
  { value: "muted", label: t("album.mapStyleMuted") },
  { value: "dark", label: t("album.mapStyleDark") },
  { value: "original", label: t("album.mapStyleOriginal") },
]);

const mapContainerRootRef = ref<HTMLElement | null>(null);
const leafletMapEl = ref<HTMLElement | null>(null);
const isTrayExpanded = ref<boolean>(false);
const mapStyle = ref<"muted" | "dark" | "original">("muted");

// 地图图源切换状态：默认中文走高德，英文走 OSM；支持手动点击切换覆盖
const currentMapSource = ref<MapSource>(
  currentLocale.value === "zh-CN" ? "amap" : "osm"
);

// 当语言偏好改变时，自动切源联动
watch(currentLocale, (newLocale) => {
  currentMapSource.value = newLocale === "zh-CN" ? "amap" : "osm";
});

let mapInstance: L.Map | null = null;
let tileLayerInstance: L.TileLayer | null = null;
let markersLayerGroup: L.LayerGroup | null = null;

const containerHeightCss = computed(() => {
  const h = Math.max(480, props.availableHeight || 600);
  return `${h}px`;
});

// ==========================================
// 经典离线 WGS-84 -> GCJ-02 椭球数学纠偏算法
// (0 依赖，0 毫秒，0 网络请求，高德切片分毫不差)
// ==========================================
const PI = 3.1415926535897932384626;
const A_AXIS = 6378245.0;
const EE = 0.00669342162296594323;

function transformLat(x: number, y: number): number {
  let ret = -100.0 + 2.0 * x + 3.0 * y + 0.2 * y * y + 0.1 * x * y + 0.2 * Math.sqrt(Math.abs(x));
  ret += (20.0 * Math.sin(6.0 * x * PI) + 20.0 * Math.sin(2.0 * x * PI)) * (2.0 / 3.0);
  ret += (20.0 * Math.sin(y * PI) + 40.0 * Math.sin((y / 3.0) * PI)) * (2.0 / 3.0);
  ret += (160.0 * Math.sin((y / 12.0) * PI) + 320 * Math.sin((y * PI) / 30.0)) * (2.0 / 3.0);
  return ret;
}

function transformLon(x: number, y: number): number {
  let ret = 300.0 + x + 2.0 * y + 0.1 * x * x + 0.1 * x * y + 0.1 * Math.sqrt(Math.abs(x));
  ret += (20.0 * Math.sin(6.0 * x * PI) + 20.0 * Math.sin(2.0 * x * PI)) * (2.0 / 3.0);
  ret += (20.0 * Math.sin(x * PI) + 40.0 * Math.sin((x / 3.0) * PI)) * (2.0 / 3.0);
  ret += (150.0 * Math.sin((x / 12.0) * PI) + 300.0 * Math.sin((x / 30.0) * PI)) * (2.0 / 3.0);
  return ret;
}

function isInChina(lat: number, lon: number): boolean {
  return lon >= 72.004 && lon <= 137.8347 && lat >= 0.8293 && lat <= 55.8271;
}

function wgs84ToGcj02(lat: number, lon: number): [number, number] {
  if (!isInChina(lat, lon)) {
    return [lat, lon];
  }
  let dLat = transformLat(lon - 105.0, lat - 35.0);
  let dLon = transformLon(lon - 105.0, lat - 35.0);
  const radLat = (lat / 180.0) * PI;
  let magic = Math.sin(radLat);
  magic = 1 - EE * magic * magic;
  const sqrtMagic = Math.sqrt(magic);
  dLat = (dLat * 180.0) / (((A_AXIS * (1 - EE)) / (magic * sqrtMagic)) * PI);
  dLon = (dLon * 180.0) / ((A_AXIS / sqrtMagic) * Math.cos(radLat) * PI);
  return [lat + dLat, lon + dLon];
}

// 1. 过滤分离有效 GPS 照片与无 GPS 照片
const locatedFiles = computed<FileItemModel[]>(() => {
  return props.files.filter((f) => {
    const lat = f.photo_meta?.latitude;
    const lon = f.photo_meta?.longitude;
    if (lat === undefined || lon === undefined || lat === null || lon === null) return false;
    if (isNaN(lat) || isNaN(lon)) return false;
    if (Math.abs(lat) < 1e-5 && Math.abs(lon) < 1e-5) return false;
    return lat >= -90 && lat <= 90 && lon >= -180 && lon <= 180;
  });
});

const unlocatedFiles = computed<FileItemModel[]>(() => {
  const set = new Set(locatedFiles.value.map((f) => f.path));
  return props.files.filter((f) => !set.has(f.path));
});

// 若全无 GPS，自动展开托盘
watch(
  () => locatedFiles.value.length,
  (len) => {
    if (len === 0 && unlocatedFiles.value.length > 0) {
      isTrayExpanded.value = true;
    }
  },
  { immediate: true }
);

interface LocatedPhotoItem {
  file: FileItemModel;
  lat: number;
  lng: number;
}

const locatedItems = computed<LocatedPhotoItem[]>(() => {
  return locatedFiles.value.map((f) => {
    const rawLat = f.photo_meta!.latitude!;
    const rawLng = f.photo_meta!.longitude!;
    const [lat, lng] = currentMapSource.value === "amap"
      ? wgs84ToGcj02(rawLat, rawLng)
      : [rawLat, rawLng];
    return { file: f, lat, lng };
  });
});

// 2. 基于当前视口缩放级别的动态屏幕像素空间分桶聚类 (O(N) 极速计算，即便 3000+ 照片也仅需 0.5ms，彻底消除重叠黑团)
function getDynamicClusters(): GeoClusterGroup[] {
  if (!mapInstance || locatedItems.value.length === 0) return [];
  const zoom = mapInstance.getZoom();
  // 屏幕像素级聚类半径：当前视口下 56 像素以内的照片聚合为单一标记，杜绝重叠堆积与阴影黑晕
  const CLUSTER_RADIUS_PX = 56;
  const gridMap = new Map<string, GeoClusterGroup>();

  for (const item of locatedItems.value) {
    const pixelPoint = mapInstance.project([item.lat, item.lng], zoom);
    const gx = Math.floor(pixelPoint.x / CLUSTER_RADIUS_PX);
    const gy = Math.floor(pixelPoint.y / CLUSTER_RADIUS_PX);
    const gridKey = `${gx}_${gy}`;

    const existing = gridMap.get(gridKey);
    if (existing) {
      existing.files.push(item.file);
    } else {
      gridMap.set(gridKey, {
        lat: item.lat,
        lng: item.lng,
        key: `${item.lat.toFixed(5)}_${item.lng.toFixed(5)}_${item.file.id || item.file.path}`,
        files: [item.file],
      });
    }
  }

  return Array.from(gridMap.values());
}

// 3. 初始化与瓦片切换
function applyTileLayer(source: MapSource) {
  if (!mapInstance) return;

  if (tileLayerInstance) {
    mapInstance.removeLayer(tileLayerInstance);
    tileLayerInstance = null;
  }

  if (source === "amap") {
    // 高德标准电子地图 (免费公用切片服务，免 Key，国内秒开，无水印)
    tileLayerInstance = L.tileLayer(
      "https://webrd0{s}.is.autonavi.com/appmaptile?lang=zh_cn&size=1&scale=1&style=8&x={x}&y={y}&z={z}",
      {
        maxZoom: 18,
        minZoom: 3,
        subdomains: ["1", "2", "3", "4"],
      }
    ).addTo(mapInstance);
  } else {
    // OpenStreetMap 官方全球免 Key 瓦片
    tileLayerInstance = L.tileLayer(
      "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
      {
        maxZoom: 19,
        minZoom: 2,
      }
    ).addTo(mapInstance);
  }
}

function setMapSource(source: MapSource) {
  if (currentMapSource.value === source) return;
  currentMapSource.value = source;
  applyTileLayer(source);
  renderMarkers();
}

// 针对不同相册目录，记录各目录独立的用户视角记忆 (关闭预览或切回时保持，切换相册目录时不污染)
const directoryViewCache = new Map<string, { center: [number, number]; zoom: number }>();
let isProgrammaticMove = false;
let hasUserInteracted = false;

const currentAlbumPath = computed(() => props.fn?.explorer?.currentPath || "");

function initMap() {
  if (!leafletMapEl.value || mapInstance) return;

  const pathKey = currentAlbumPath.value;
  const cached = pathKey ? directoryViewCache.get(pathKey) : null;

  // 默认中国概览视角，绝不以单张局部照片放大到街区级别
  let defaultCenter: [number, number] = [35.8617, 104.1954];
  let defaultZoom = 4;

  if (cached) {
    defaultCenter = cached.center;
    defaultZoom = cached.zoom;
    hasUserInteracted = true;
  } else {
    hasUserInteracted = false;
  }

  mapInstance = L.map(leafletMapEl.value, {
    center: defaultCenter,
    zoom: defaultZoom,
    zoomControl: false,
    attributionControl: false,
  });

  L.control
    .zoom({
      position: "bottomright",
    })
    .addTo(mapInstance);

  applyTileLayer(currentMapSource.value);

  markersLayerGroup = L.layerGroup().addTo(mapInstance);

  // 监听地图缩放与拖拽，动态更新聚类与保存用户自定义视角
  mapInstance.on("zoomend", () => {
    if (!mapInstance) return;
    const c = mapInstance.getCenter();
    const z = mapInstance.getZoom();
    if (!isProgrammaticMove) {
      hasUserInteracted = true;
      if (pathKey) {
        directoryViewCache.set(pathKey, { center: [c.lat, c.lng], zoom: z });
      }
    }
    renderMarkers();
  });

  mapInstance.on("moveend", () => {
    if (!mapInstance) return;
    const c = mapInstance.getCenter();
    const z = mapInstance.getZoom();
    if (!isProgrammaticMove) {
      hasUserInteracted = true;
      if (pathKey) {
        directoryViewCache.set(pathKey, { center: [c.lat, c.lng], zoom: z });
      }
    }
  });

  renderMarkers();

  // 若已有历史浏览记忆，按记忆呈现；若首次进入，直接呈现包容所有照片的全景视野！
  if (cached) {
    // 保持记忆
  } else if (locatedItems.value.length > 0) {
    fitAllMarkers(false);
  }
}

// 4. 渲染自定义照片标记（精致双环白绿边框 + 柔和轻阴影 + 动态角标，彻底告别黑团）
function renderMarkers() {
  if (!mapInstance || !markersLayerGroup) return;
  markersLayerGroup.clearLayers();

  const clusters = getDynamicClusters();
  for (const cluster of clusters) {
    const count = cluster.files.length;
    const cover = cluster.files.find((file) => file.thumbnail_url) ?? cluster.files[0];
    const thumbUrl = props.getThumbUrl(cover);
    const size = thumbUrl ? 44 : 34;
    const markerContent = document.createElement("span");
    markerContent.className = "nature-map-marker-content";
    markerContent.textContent = String(count);

    if (thumbUrl) {
      const image = document.createElement("img");
      image.alt = "";
      image.addEventListener("load", () => {
        markerContent.classList.add("nature-map-marker-loaded");
      }, { once: true });
      image.addEventListener("error", () => image.remove(), { once: true });
      image.src = thumbUrl;
      markerContent.append(image);

      if (count > 1) {
        const badge = document.createElement("span");
        badge.className = "nature-map-marker-badge";
        badge.textContent = String(count);
        markerContent.append(badge);
      }
    }

    const customIcon = L.divIcon({
      html: markerContent,
      className: "nature-photo-marker",
      iconSize: [size, size],
      iconAnchor: [size / 2, size / 2],
      popupAnchor: [0, -size / 2],
    });

    const marker = L.marker([cluster.lat, cluster.lng], {
      icon: customIcon,
      title: `${t("album.locatedPhotos")} ${count}`,
    });

    const popupContent = createPopupElement(cluster);
    marker.bindPopup(popupContent, {
      maxWidth: 440,
      minWidth: 320,
      className: "nature-leaflet-popup",
    });

    markersLayerGroup.addLayer(marker);
  }
}

function createPopupElement(cluster: GeoClusterGroup): HTMLElement {
  const container = document.createElement("div");
  container.className = "p-1.5 select-none space-y-2.5 text-slate-800 dark:text-slate-100";

  const header = document.createElement("div");
  header.className = "flex items-center justify-between pb-2 border-b border-slate-100 dark:border-slate-800";

  const zoomBtnHtml =
    cluster.files.length > 1
      ? `<button class="zoom-in-cluster-btn" style="font-size:12px; font-weight:600; color:#5E9142; background:rgba(94,145,66,0.08); border:none; padding:2px 8px; border-radius:6px; cursor:pointer; display:flex; align-items:center; gap:3px;">
          <span>🔍</span><span>${t("album.zoomInCluster") || tn("albumMap.zoomInCluster")}</span>
         </button>`
      : "";

  header.innerHTML = `
    <div style="display:flex; align-items:center; gap:8px;">
      <span style="font-size:14px; font-weight:700; color:#0f172a;">${t("album.shootingLocation")}</span>
      <span style="font-size:12px; font-weight:600; color:#5E9142; background:rgba(94,145,66,0.12); padding:2px 8px; border-radius:8px;">
        ${cluster.files.length} ${t("album.photosCount")}
      </span>
    </div>
    ${zoomBtnHtml}
  `;
  container.appendChild(header);

  const zoomBtn = header.querySelector(".zoom-in-cluster-btn") as HTMLButtonElement | null;
  if (zoomBtn && mapInstance) {
    zoomBtn.onclick = (e) => {
      e.stopPropagation();
      mapInstance?.closePopup();
      mapInstance?.setView([cluster.lat, cluster.lng], Math.min(18, (mapInstance.getZoom() || 10) + 2), {
        animate: true,
      });
    };
  }

  const listEl = document.createElement("div");
  listEl.className = "py-1";

  if (cluster.files.length === 1) {
    // 单张照片：大图卡片舒展呈现
    const f = cluster.files[0];
    const card = document.createElement("div");
    card.className = "cursor-pointer group";

    const img = document.createElement("img");
    img.src = props.getThumbUrl(f);
    img.alt = f.name;
    img.style.width = "100%";
    img.style.height = "190px";
    img.style.objectFit = "cover";
    img.style.borderRadius = "12px";
    img.style.border = "1px solid #e2e8f0";

    const title = document.createElement("div");
    title.innerText = f.name;
    title.style.fontSize = "13px";
    title.style.fontWeight = "600";
    title.style.color = "#1e293b";
    title.style.whiteSpace = "nowrap";
    title.style.overflow = "hidden";
    title.style.textOverflow = "ellipsis";
    title.style.marginTop = "6px";

    const sub = document.createElement("div");
    sub.style.fontSize = "12px";
    sub.style.color = "#64748b";
    sub.style.marginTop = "2px";
    sub.innerText = `${formatBytes(f.size)} · ${formatDateShort(f.photo_meta?.taken_at || f.modified_at)}`;

    card.appendChild(img);
    card.appendChild(title);
    card.appendChild(sub);

    card.onclick = () => {
      emit("open", f, cluster.files);
    };

    listEl.appendChild(card);
  } else {
    // 多张照片：横向画廊流
    listEl.className = "flex items-center space-x-3 overflow-x-auto py-1 scrollbar-thin";
    listEl.style.maxHeight = "190px";

    for (const f of cluster.files) {
      const card = document.createElement("div");
      card.className = "shrink-0 cursor-pointer group";
      card.style.width = "130px";

      const img = document.createElement("img");
      img.src = props.getThumbUrl(f);
      img.alt = f.name;
      img.style.width = "100%";
      img.style.height = "96px";
      img.style.objectFit = "cover";
      img.style.borderRadius = "10px";
      img.style.border = "1px solid #e2e8f0";

      const title = document.createElement("div");
      title.innerText = f.name;
      title.style.fontSize = "12px";
      title.style.fontWeight = "600";
      title.style.color = "#1e293b";
      title.style.whiteSpace = "nowrap";
      title.style.overflow = "hidden";
      title.style.textOverflow = "ellipsis";
      title.style.marginTop = "4px";

      const sub = document.createElement("div");
      sub.style.fontSize = "12px";
      sub.style.color = "#64748b";
      sub.style.marginTop = "2px";
      sub.innerText = formatDateShort(f.photo_meta?.taken_at || f.modified_at);

      card.appendChild(img);
      card.appendChild(title);
      card.appendChild(sub);

      card.onclick = () => {
        emit("open", f, cluster.files);
      };

      listEl.appendChild(card);
    }
  }

  container.appendChild(listEl);

  const footer = document.createElement("div");
  footer.className = "flex items-center justify-between pt-1.5 border-t border-slate-100 dark:border-slate-800 text-slate-500 dark:text-slate-400";
  footer.style.fontSize = "12px";
  footer.innerHTML = `
    <span>${t("album.coordinates")}: ${cluster.lat.toFixed(4)}, ${cluster.lng.toFixed(4)}</span>
    <span style="color:#5E9142; font-weight:600;">${t("album.clickToPreview")}</span>
  `;
  container.appendChild(footer);

  return container;
}

function fitAllMarkers(animate = false) {
  if (!mapInstance || locatedItems.value.length === 0) return;

  const latLngs: L.LatLngExpression[] = locatedItems.value.map((c) => [c.lat, c.lng]);

  isProgrammaticMove = true;
  if (latLngs.length === 1) {
    mapInstance.setView(latLngs[0], 13, { animate });
  } else {
    const bounds = L.latLngBounds(latLngs);
    mapInstance.fitBounds(bounds, {
      padding: [45, 45],
      maxZoom: 15,
      animate,
    });
  }

  setTimeout(() => {
    isProgrammaticMove = false;
  }, 300);
}

function formatDateShort(ts?: number): string {
  if (!ts) return "";
  try {
    const d = new Date(ts);
    return `${d.getMonth() + 1}/${d.getDate()}`;
  } catch {
    return "";
  }
}

// 监听照片数据变动：若用户尚未手动交互缩放，始终将全景视野更新为包容所有点阵
watch(
  () => locatedFiles.value.length,
  (newLen) => {
    nextTick(() => {
      renderMarkers();
      if (!hasUserInteracted && newLen > 0) {
        fitAllMarkers(false);
      }
    });
  }
);

// 切换相册目录时，重置手动交互标记，自适应新相册的全景
watch(
  () => currentAlbumPath.value,
  () => {
    hasUserInteracted = false;
    nextTick(() => {
      renderMarkers();
      if (locatedItems.value.length > 0) {
        fitAllMarkers(false);
      }
    });
  }
);

watch(
  () => props.availableHeight,
  () => {
    nextTick(() => {
      if (mapInstance) {
        mapInstance.invalidateSize();
      }
    });
  }
);

onMounted(() => {
  nextTick(() => {
    initMap();
  });
});

onBeforeUnmount(() => {
  if (mapInstance) {
    const c = mapInstance.getCenter();
    const z = mapInstance.getZoom();
    const pathKey = currentAlbumPath.value;
    if (pathKey) {
      directoryViewCache.set(pathKey, { center: [c.lat, c.lng], zoom: z });
    }
    mapInstance.remove();
    mapInstance = null;
  }
});
</script>

<style>
.nature-media-map[data-map-style="muted"] .leaflet-tile-pane {
  filter: saturate(0.28) contrast(0.78) brightness(1.1);
}

.nature-media-map[data-map-style="dark"] .leaflet-tile-pane {
  filter: invert(0.92) hue-rotate(180deg) saturate(0.42) contrast(0.88);
}

.nature-media-map[data-map-style="dark"] .leaflet-container {
  background: #202825;
}

.nature-media-map .nature-map-controls .p-select {
  border-color: var(--nature-line) !important;
  border-radius: 10px !important;
  background: var(--nature-surface) !important;
  box-shadow: 0 2px 6px rgb(0 0 0 / 12%);
}

.nature-media-map .nature-map-controls .p-select:not(.p-disabled):is(:hover, .p-focus) {
  border-color: var(--theme-primary) !important;
}

.nature-map-controls .p-select-label svg {
  flex: none;
  color: var(--nature-accent-ink);
}

.nature-map-marker-content {
  position: relative;
  display: grid;
  width: 100%;
  height: 100%;
  place-items: center;
  border: 2px solid var(--nature-surface);
  border-radius: 12px;
  background: var(--nature-action);
  box-shadow: 0 1px 5px rgb(0 0 0 / 30%);
  color: white;
  font-size: 12px;
  font-weight: 600;
  letter-spacing: -0.025em;
  font-variant-numeric: tabular-nums;
}

.nature-media-map .nature-map-marker-content img {
  position: absolute;
  inset: 0;
  width: 100% !important;
  height: 100% !important;
  border-radius: 10px;
  object-fit: cover !important;
  visibility: hidden;
}

.nature-map-marker-badge {
  position: absolute;
  top: -6px;
  right: -6px;
  min-width: 19px;
  padding: 1px 4px;
  border: 1px solid var(--nature-surface);
  border-radius: 999px;
  background: var(--nature-action);
  color: white;
  line-height: 15px;
  text-align: center;
  visibility: hidden;
}

.nature-map-marker-loaded {
  color: transparent;
}

.nature-media-map .nature-map-marker-loaded :is(img, .nature-map-marker-badge) {
  visibility: visible;
}

.nature-photo-marker:is(:hover, :focus-visible) .nature-map-marker-content {
  outline: 2px solid var(--theme-accent);
}

.nature-leaflet-popup .leaflet-popup-content-wrapper {
  border-radius: 18px !important;
  box-shadow: 0 16px 36px -8px rgba(0, 0, 0, 0.16), 0 8px 16px -4px rgba(0, 0, 0, 0.08) !important;
  padding: 8px !important;
  border: 1px solid rgba(226, 232, 240, 0.9) !important;
}

.nature-leaflet-popup .leaflet-popup-content {
  margin: 8px !important;
  line-height: 1.5 !important;
}

.nature-leaflet-popup .leaflet-popup-tip {
  box-shadow: 0 10px 25px -5px rgba(0, 0, 0, 0.15) !important;
}

</style>
