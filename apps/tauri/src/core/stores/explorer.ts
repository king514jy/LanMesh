import { defineStore, acceptHMRUpdate } from "pinia";
import { ref, computed } from "vue";
import { t } from "../i18n";
import type {
  SubdirectoryModel,
  FileItemModel,
  ShareFolderModel,
  ShareFilterConfig,
  SubdirTreeNode,
  DeviceModel,
  MusicFolderSummary,
  DiscoveredMediaDirItem,
  AlbumLayoutMode,
  StorageMountDto,
  MovieMetadataDto,
  LocalDriveModel,
} from "../types";
import { ApiService } from "../services/api";
import { WsService } from "../services/ws";
import { isAudioFile, isPhotoFile, isVideoFile, isAlbumMediaFile } from "../utils/mime";
import { useSystemStore } from "./system";
import { useDeviceStore } from "./device";
import { useTaskStore } from "./task";
import { useMountStore } from "./mount";

export const useExplorerStore = defineStore("explorer", () => {
  const currentPath = ref<string>("");
  const isShareRoot = ref<boolean>(true);
  const parentPath = ref<string | null>(null);
  const isWritable = ref<boolean>(true);
  const subdirectories = ref<SubdirectoryModel[]>([]);
  const files = ref<FileItemModel[]>([]);
  const shares = ref<ShareFolderModel[]>([]);
  const localDrives = ref<LocalDriveModel[]>([]);
  const currentIndexStatus = ref<"shared" | "local_indexed" | "unindexed" | null>(null);
  const currentManagedRoot = ref<string | null>(null);
  const lastActionError = ref<string | null>(null);
  const activeMount = ref<StorageMountDto | null>(null);

  const sharedDirs = computed(() => shares.value.filter((s) => s.is_shared !== false));
  const localIndexedDirs = computed(() => shares.value.filter((s) => s.is_shared === false));
  const shareFileCounts = ref<Record<string, number>>({});
  const totalFiles = ref<number>(0);
  const hasMoreFiles = ref<boolean>(false);
  const isLoadingMore = ref<boolean>(false);
  const rawFetchedCount = ref<number>(0);
  const lastBrowsedDevice = ref<DeviceModel | undefined>(undefined);
  const BROWSE_PAGE_SIZE = 250;
  const isLoading = ref<boolean>(false);
  const browseError = ref<string | null>(null);
  const viewMode = ref<"grid" | "table">("grid");
  const searchQuery = ref<string>("");
  const selectedItemPaths = ref<Set<string>>(new Set());
  const isExternalPlayerRunning = ref<boolean>(false);
  const externalPlayerTitle = ref<string>("");
  const externalPlayerName = ref<string>("");
  const isMusicFolder = ref<boolean>(false);
  const isAlbumFolder = ref<boolean>(false);
  const isVideoFolder = ref<boolean>(false);
  const isMovieFolder = ref<boolean>(false);
  const albumGeoFootprints = ref<FileItemModel[]>([]);
  const isLoadingGeoFootprints = ref<boolean>(false);
  const musicSummary = ref<MusicFolderSummary | null>(null);
  let autoRefreshTimer: number | null = null;

  // 1. 普通目录网格缩放控制 (支持 76px ~ 220px，基准默认 112px，持久化至 localStorage)
  const SAVED_GRID_SIZE_KEY = "lanmesh_explorer_grid_size";
  const getInitialGridSize = () => {
    try {
      const saved = Number(localStorage.getItem(SAVED_GRID_SIZE_KEY));
      if (!isNaN(saved) && saved >= 76 && saved <= 220) return saved;
    } catch (_) {}
    return 112;
  };
  const gridSize = ref<number>(getInitialGridSize());
  const gridZoomPercent = computed(() => Math.round((gridSize.value / 112) * 100));

  // 2. 音乐目录独立网格缩放控制 (与普通目录互不干扰，基准默认 112px，独立持久化至 localStorage)
  const SAVED_MUSIC_GRID_SIZE_KEY = "lanmesh_music_grid_size";
  const getInitialMusicGridSize = () => {
    try {
      const saved = Number(localStorage.getItem(SAVED_MUSIC_GRID_SIZE_KEY));
      if (!isNaN(saved) && saved >= 76 && saved <= 220) return saved;
    } catch (_) {}
    return 112;
  };
  const musicGridSize = ref<number>(getInitialMusicGridSize());
  const musicGridZoomPercent = computed(() => Math.round((musicGridSize.value / 112) * 100));

  // 2.5 相册目录独立网格缩放控制与排版模式 (基准默认 156px，支持 88px ~ 260px，独立持久化)
  const SAVED_ALBUM_GRID_SIZE_KEY = "lanmesh_album_grid_size";
  const DEFAULT_ALBUM_GRID_SIZE = 156;
  const getInitialAlbumGridSize = () => {
    try {
      const saved = Number(localStorage.getItem(SAVED_ALBUM_GRID_SIZE_KEY));
      if (!isNaN(saved) && saved >= 88 && saved <= 260) return saved;
    } catch (_) {}
    return DEFAULT_ALBUM_GRID_SIZE;
  };
  const albumGridSize = ref<number>(getInitialAlbumGridSize());
  const albumGridZoomPercent = computed(() => Math.round((albumGridSize.value / DEFAULT_ALBUM_GRID_SIZE) * 100));

  const SAVED_ALBUM_LAYOUT_KEY = "lanmesh_album_layout_mode";
  const getInitialAlbumLayoutMode = (): AlbumLayoutMode => {
    try {
      const saved = localStorage.getItem(SAVED_ALBUM_LAYOUT_KEY) as AlbumLayoutMode;
      if (["grid", "masonry", "coverflow", "timeline", "map", "normal"].includes(saved)) return saved;
    } catch (_) {}
    return "grid";
  };
  const albumLayoutMode = ref<AlbumLayoutMode>(getInitialAlbumLayoutMode());
  // 相册类型过滤（照片、视频，默认全选）
  const albumFilterPhotos = ref<boolean>(true);
  const albumFilterVideos = ref<boolean>(true);
  // 内存级图片宽高比缓存 (file.hash || file.path -> width / height)，确保瀑布流与时间轴零闪烁
  const imageAspectRatios = ref<Record<string, number>>({});

  function setAlbumLayoutMode(mode: AlbumLayoutMode) {
    albumLayoutMode.value = mode;
    try {
      localStorage.setItem(SAVED_ALBUM_LAYOUT_KEY, mode);
    } catch (_) {}
    if (mode === "map" && albumGeoFootprints.value.length === 0) {
      fetchAlbumGeoFootprints().catch(() => {});
    }
  }

  async function fetchAlbumGeoFootprints(
    dirPath?: string,
    mount?: StorageMountDto,
    targetDevice?: DeviceModel
  ): Promise<FileItemModel[]> {
    const effectiveDirPath = dirPath ?? currentPath.value;
    const effectiveMount = mount || activeMount.value || undefined;
    if (!effectiveDirPath) return [];

    isLoadingGeoFootprints.value = true;
    try {
      if (effectiveMount) {
        const rawPoints = await ApiService.getMountGeoFootprints(effectiveMount.mount_id, effectiveDirPath);
        const mapped: FileItemModel[] = (rawPoints || []).map((pt) => ({
          id: pt.hash,
          name: pt.name,
          path: pt.path,
          size: pt.size,
          mime_type: "image/jpeg",
          hash: pt.hash,
          modified_at: pt.taken_at ? Math.floor(pt.taken_at / 1000) : 0,
          thumbnail_url: ApiService.getMountThumbnailUrl(effectiveMount.mount_id, pt.path, pt.thumbnail_file),
          thumbnail_file: pt.thumbnail_file,
          image_width: pt.width,
          image_height: pt.height,
          photo_meta: {
            latitude: pt.latitude,
            longitude: pt.longitude,
            taken_at: pt.taken_at,
            width: pt.width,
            height: pt.height,
            orientation: 1,
          },
          mount_id: effectiveMount.mount_id,
        }));
        albumGeoFootprints.value = mapped;
        return mapped;
      } else {
        const resolvedDev = targetDevice || lastBrowsedDevice.value;
        const endpoint = resolvedDev && !resolvedDev.is_local ? `http://${resolvedDev.ip}:${resolvedDev.port}` : ApiService.getBaseUrl();
        const rawPoints = await ApiService.getLocalGeoFootprints(effectiveDirPath, endpoint);
        const mapped: FileItemModel[] = (rawPoints || []).map((pt) => ({
          id: pt.hash,
          name: pt.name,
          path: pt.path,
          size: pt.size,
          mime_type: "image/jpeg",
          hash: pt.hash,
          modified_at: pt.taken_at ? Math.floor(pt.taken_at / 1000) : 0,
          thumbnail_url: `${endpoint}/api/v1/files/${pt.hash}/thumbnail`,
          thumbnail_file: pt.thumbnail_file,
          image_width: pt.width,
          image_height: pt.height,
          photo_meta: {
            latitude: pt.latitude,
            longitude: pt.longitude,
            taken_at: pt.taken_at,
            width: pt.width,
            height: pt.height,
            orientation: 1,
          },
        }));
        albumGeoFootprints.value = mapped;
        return mapped;
      }
    } catch (e) {
      console.error("fetchAlbumGeoFootprints error:", e);
      return [];
    } finally {
      isLoadingGeoFootprints.value = false;
    }
  }

  function recordImageAspectRatio(key: string, width: number, height: number) {
    if (!key || !width || !height || height <= 0) return;
    const ratio = Number((width / height).toFixed(3));
    if (ratio > 0.15 && ratio < 8 && imageAspectRatios.value[key] !== ratio) {
      imageAspectRatios.value[key] = ratio;
    }
  }

  const DEFAULT_GRID_SIZE = 112;
  // 100% 吸附磁滞容差：当缩放接近或跨越 100% (112px) 时，直接吸附置为 100%
  const SNAP_THRESHOLD = 7;

  function setGridSize(size: number) {
    const clamped = Math.min(220, Math.max(76, Math.round(size)));
    gridSize.value = clamped;
    try {
      localStorage.setItem(SAVED_GRID_SIZE_KEY, String(clamped));
    } catch (_) {}
  }

  function setMusicGridSize(size: number) {
    const clamped = Math.min(220, Math.max(76, Math.round(size)));
    musicGridSize.value = clamped;
    try {
      localStorage.setItem(SAVED_MUSIC_GRID_SIZE_KEY, String(clamped));
    } catch (_) {}
  }

  function resetMusicGridSize() {
    setMusicGridSize(DEFAULT_GRID_SIZE);
  }

  function setAlbumGridSize(size: number) {
    const clamped = Math.min(260, Math.max(88, Math.round(size)));
    albumGridSize.value = clamped;
    try {
      localStorage.setItem(SAVED_ALBUM_GRID_SIZE_KEY, String(clamped));
    } catch (_) {}
  }

  function resetAlbumGridSize() {
    setAlbumGridSize(DEFAULT_ALBUM_GRID_SIZE);
  }

  function isMusicViewActive(): boolean {
    const systemStore = useSystemStore();
    return activeMediaView.value === "favorites" || (isMusicFolder.value && systemStore.musicAutoDetect);
  }

  function isAlbumViewActive(): boolean {
    const systemStore = useSystemStore();
    return activeMediaView.value === "none" && isAlbumFolder.value && systemStore.albumAutoDetect && albumLayoutMode.value !== "normal";
  }

  // 3. 媒体中心状态（左侧一级切换 Tab + 已发现的音乐/相册目录 + 收藏列表视图）
  const sidebarTab = ref<"devices" | "media">("devices");
  const activeMediaView = ref<"none" | "favorites">("none");

  const DISCOVERED_MEDIA_DIRS_CACHE_KEY = "lanmesh_discovered_media_dirs_v1";
  const getInitialDiscoveredDirs = (): DiscoveredMediaDirItem[] => {
    try {
      const raw = localStorage.getItem(DISCOVERED_MEDIA_DIRS_CACHE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed)) return parsed;
      }
    } catch (_) {}
    return [];
  };
  const discoveredMediaDirs = ref<DiscoveredMediaDirItem[]>(getInitialDiscoveredDirs());

  const discoveredMusicDirs = computed(() =>
    discoveredMediaDirs.value.filter((d) => d.media_type === "music" && !d.is_excluded)
  );
  const discoveredAlbumDirs = computed(() =>
    discoveredMediaDirs.value.filter((d) => d.media_type === "album" && !d.is_excluded)
  );
  const discoveredVideoDirs = computed(() =>
    discoveredMediaDirs.value.filter(
      (d) => (d.media_type === "video" || d.media_type === "movie") && !d.is_excluded
    )
  );
  const excludedMediaDirs = computed(() =>
    discoveredMediaDirs.value.filter((d) => !!d.is_excluded)
  );

  function saveDiscoveredDirsCache(list: DiscoveredMediaDirItem[]) {
    try {
      localStorage.setItem(DISCOVERED_MEDIA_DIRS_CACHE_KEY, JSON.stringify(list));
    } catch (_) {}
  }

  function normalizePathForCompare(p: string): string {
    return (p || "").replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  }

  function findMediaDirRecord(
    mediaType: "music" | "album" | "video" | "movie" | string,
    dirPath: string,
    targetDevice?: DeviceModel,
    mount?: StorageMountDto
  ): DiscoveredMediaDirItem | undefined {
    if (!dirPath) return undefined;
    const normTarget = normalizePathForCompare(dirPath);

    return discoveredMediaDirs.value.find((it) => {
      if (it.media_type !== mediaType && !(mediaType === "video" && it.media_type === "movie")) return false;
      if (normalizePathForCompare(it.dir_path) !== normTarget) return false;
      if (mount) {
        return it.mount_id === mount.mount_id || it.device_id === `mount:${mount.mount_id}`;
      }
      if (!it.mount_id && !it.device_id.startsWith("mount:")) {
        const deviceStore = useDeviceStore();
        const resolvedDev = targetDevice || deviceStore.selectedDevice;
        const normMac = (resolvedDev?.mac_address || "").trim().toUpperCase();
        const isLocal = resolvedDev ? !!resolvedDev.is_local : true;
        if (isLocal && it.is_local) return true;
        if (normMac && (it.device_mac || "").trim().toUpperCase() === normMac) return true;
        if (resolvedDev?.id && it.device_id === resolvedDev.id) return true;
      }
      return false;
    });
  }

  function isDirectoryExcluded(
    mediaType: "music" | "album" | "video" | "movie" | string,
    dirPath: string,
    targetDevice?: DeviceModel,
    mount?: StorageMountDto
  ): boolean {
    const rec = findMediaDirRecord(mediaType, dirPath, targetDevice, mount);
    return !!rec?.is_excluded;
  }

  async function loadDiscoveredMediaDirs() {
    const remoteList = await ApiService.fetchDiscoveredMediaDirs();
    if (remoteList && Array.isArray(remoteList)) {
      if (remoteList.length > 0 || discoveredMediaDirs.value.length === 0) {
        discoveredMediaDirs.value = remoteList;
        saveDiscoveredDirsCache(remoteList);
      } else if (discoveredMediaDirs.value.length > 0) {
        for (const item of discoveredMediaDirs.value) {
          ApiService.upsertDiscoveredMediaDir(item).catch(() => {});
        }
      }
    }
  }

  async function registerDiscoveredMediaDir(
    mediaType: "music" | "album" | "video" | "movie",
    dirPath: string,
    itemCount: number,
    targetDevice?: DeviceModel,
    coverUrl?: string,
    forceUnexclude = false,
    mount?: StorageMountDto,
    isMovie = false
  ) {
    if (!dirPath) return;
    const existing = findMediaDirRecord(mediaType, dirPath, targetDevice, mount);
    if (existing?.is_excluded && !forceUnexclude) {
      return;
    }

    let devKey: string;
    let deviceId: string;
    let deviceMac = "";
    let deviceName: string;
    let deviceIp = "127.0.0.1";
    let devicePort = 16850;
    let deviceEndpoint = "";
    let isLocal = false;
    let mountId: string | undefined = undefined;

    if (mount) {
      devKey = `mount:${mount.mount_id}`;
      deviceId = `mount:${mount.mount_id}`;
      deviceName = mount.name || t("device.networkMount");
      deviceEndpoint = mount.endpoint_url || "";
      isLocal = false;
      mountId = mount.mount_id;
    } else {
      const deviceStore = useDeviceStore();
      const resolvedDev = targetDevice || deviceStore.selectedDevice;
      const normMac = (resolvedDev?.mac_address || "").trim().toUpperCase();
      devKey = resolvedDev
        ? resolvedDev.is_local
          ? "local"
          : normMac || resolvedDev.id || resolvedDev.ip
        : "local";
      deviceId = resolvedDev?.id || "local";
      deviceMac = normMac;
      deviceName = resolvedDev?.remark || resolvedDev?.name || t("device.localShort");
      deviceIp = resolvedDev?.ip || "127.0.0.1";
      devicePort = resolvedDev?.port || 16850;
      deviceEndpoint = resolveDeviceEndpoint(resolvedDev);
      isLocal = resolvedDev ? !!resolvedDev.is_local : true;
    }

    const id = existing?.id || `${mediaType}::${devKey}::${dirPath}`;
    const normalized = dirPath.replace(/\\/g, "/");
    const parts = normalized.split("/").filter(Boolean);
    const dirName = parts[parts.length - 1] || dirPath;

    const record: DiscoveredMediaDirItem = {
      id,
      media_type: mediaType,
      device_id: deviceId,
      device_mac: deviceMac,
      device_name: deviceName,
      device_ip: deviceIp,
      device_port: devicePort,
      device_endpoint: deviceEndpoint,
      is_local: isLocal,
      dir_path: dirPath,
      dir_name: dirName,
      item_count: itemCount > 0 ? itemCount : existing?.item_count || 0,
      cover_url: coverUrl || existing?.cover_url,
      is_excluded: false,
      updated_at: Date.now(),
      mount_id: mountId,
      is_movie: isMovie || !!existing?.is_movie,
    };

    const existingIdx = discoveredMediaDirs.value.findIndex((it) => it.id === id);
    if (existingIdx !== -1) {
      discoveredMediaDirs.value.splice(existingIdx, 1, record);
    } else {
      discoveredMediaDirs.value.unshift(record);
    }
    saveDiscoveredDirsCache(discoveredMediaDirs.value);
    await ApiService.upsertDiscoveredMediaDir(record);
  }

  /**
   * 标记某目录「不是相册」、「不是音乐」或「不是影音」（加入持久排除名单，立即从媒体中心隐藏并切回普通目录视图）
   */
  async function markDirectoryNotMedia(
    mediaType: "music" | "album" | "video",
    dirPathOrItem: string | DiscoveredMediaDirItem,
    targetDevice?: DeviceModel,
    mount?: StorageMountDto
  ) {
    const deviceStore = useDeviceStore();
    let record: DiscoveredMediaDirItem;

    if (typeof dirPathOrItem === "object" && dirPathOrItem !== null) {
      record = {
        ...dirPathOrItem,
        is_excluded: true,
        updated_at: Date.now(),
      };
    } else {
      const dirPath = dirPathOrItem;
      const effectiveMount = mount || activeMount.value || undefined;
      const existing = findMediaDirRecord(mediaType, dirPath, targetDevice, effectiveMount);

      let devKey: string;
      let deviceId: string;
      let deviceMac = "";
      let deviceName: string;
      let deviceIp = "127.0.0.1";
      let devicePort = 16850;
      let deviceEndpoint = "";
      let isLocal = false;
      let mountId: string | undefined = undefined;

      if (effectiveMount) {
        devKey = `mount:${effectiveMount.mount_id}`;
        deviceId = `mount:${effectiveMount.mount_id}`;
        deviceName = effectiveMount.name || t("device.networkMount");
        deviceEndpoint = effectiveMount.endpoint_url || "";
        isLocal = false;
        mountId = effectiveMount.mount_id;
      } else {
        const resolvedDev = targetDevice || deviceStore.selectedDevice;
        const normMac = (resolvedDev?.mac_address || "").trim().toUpperCase();
        devKey = resolvedDev
          ? resolvedDev.is_local
            ? "local"
            : normMac || resolvedDev.id || resolvedDev.ip
          : "local";
        deviceId = resolvedDev?.id || "local";
        deviceMac = normMac;
        deviceName = resolvedDev?.remark || resolvedDev?.name || t("device.localShort");
        deviceIp = resolvedDev?.ip || "127.0.0.1";
        devicePort = resolvedDev?.port || 16850;
        deviceEndpoint = resolveDeviceEndpoint(resolvedDev);
        isLocal = resolvedDev ? !!resolvedDev.is_local : true;
      }

      const id = existing?.id || `${mediaType}::${devKey}::${dirPath}`;
      const normalized = dirPath.replace(/\\/g, "/");
      const parts = normalized.split("/").filter(Boolean);
      const dirName = parts[parts.length - 1] || dirPath;

      record = {
        id,
        media_type: mediaType,
        device_id: existing?.device_id || deviceId,
        device_mac: existing?.device_mac || deviceMac,
        device_name: existing?.device_name || deviceName,
        device_ip: existing?.device_ip || deviceIp,
        device_port: existing?.device_port || devicePort,
        device_endpoint: existing?.device_endpoint || deviceEndpoint,
        is_local: existing !== undefined ? existing.is_local : isLocal,
        dir_path: dirPath,
        dir_name: dirName,
        item_count: existing?.item_count || 0,
        cover_url: existing?.cover_url,
        is_excluded: true,
        updated_at: Date.now(),
        mount_id: existing?.mount_id || mountId,
        is_movie: existing?.is_movie,
      };
    }

    const idx = discoveredMediaDirs.value.findIndex((it) => it.id === record.id);
    if (idx !== -1) {
      discoveredMediaDirs.value.splice(idx, 1, record);
    } else {
      discoveredMediaDirs.value.unshift(record);
    }
    saveDiscoveredDirsCache(discoveredMediaDirs.value);
    await ApiService.upsertDiscoveredMediaDir(record);

    // 若当前主工作区正在浏览该目录，立即退出对应的音乐/相册/影音视图，回退为普通文件视图
    if (normalizePathForCompare(currentPath.value) === normalizePathForCompare(record.dir_path)) {
      if (mediaType === "music") {
        isMusicFolder.value = false;
      } else if (mediaType === "album") {
        isAlbumFolder.value = false;
      } else if (mediaType === "video") {
        isVideoFolder.value = false;
        isMovieFolder.value = false;
      }
    }
  }

  /**
   * 切换某个影音目录是否为「电影」专属目录
   */
  async function markDirectoryAsMovie(
    dirItem: DiscoveredMediaDirItem,
    isMovie: boolean
  ) {
    const updated: DiscoveredMediaDirItem = {
      ...dirItem,
      is_movie: isMovie,
      updated_at: Date.now(),
    };
    const idx = discoveredMediaDirs.value.findIndex((it) => it.id === updated.id);
    if (idx !== -1) {
      discoveredMediaDirs.value.splice(idx, 1, updated);
    } else {
      discoveredMediaDirs.value.unshift(updated);
    }
    saveDiscoveredDirsCache(discoveredMediaDirs.value);
    await ApiService.upsertDiscoveredMediaDir(updated);

    if (normalizePathForCompare(currentPath.value) === normalizePathForCompare(updated.dir_path)) {
      isMovieFolder.value = isMovie;
    }
  }

  /**
   * 恢复被标记为「不是相册/不是音乐」的目录，或者手动将某子文件夹设为相册/音乐目录
   */
  async function restoreOrForceMediaDir(
    mediaType: "music" | "album" | "video",
    dirPathOrItem: string | DiscoveredMediaDirItem,
    targetDevice?: DeviceModel
  ) {
    if (typeof dirPathOrItem === "object" && dirPathOrItem !== null) {
      const updated: DiscoveredMediaDirItem = {
        ...dirPathOrItem,
        is_excluded: false,
        updated_at: Date.now(),
      };
      const idx = discoveredMediaDirs.value.findIndex((it) => it.id === updated.id);
      if (idx !== -1) {
        discoveredMediaDirs.value.splice(idx, 1, updated);
      } else {
        discoveredMediaDirs.value.unshift(updated);
      }
      saveDiscoveredDirsCache(discoveredMediaDirs.value);
      await ApiService.upsertDiscoveredMediaDir(updated);

      if (normalizePathForCompare(currentPath.value) === normalizePathForCompare(updated.dir_path)) {
        if (updated.mount_id) {
          const mountStore = useMountStore();
          const mount = mountStore.mounts.find((m) => m.mount_id === updated.mount_id) || activeMount.value;
          if (mount) {
            await browseMount(mount, currentPath.value);
            return;
          }
        }
        await browse(targetDevice, currentPath.value);
      }
      return;
    }

    await registerDiscoveredMediaDir(mediaType, dirPathOrItem, 0, targetDevice, undefined, true, activeMount.value || undefined);
    if (normalizePathForCompare(currentPath.value) === normalizePathForCompare(dirPathOrItem)) {
      if (mediaType === "music") isMusicFolder.value = true;
      if (mediaType === "album") {
        isAlbumFolder.value = true;
        if (albumLayoutMode.value === "normal") setAlbumLayoutMode("grid");
      }
      if (mediaType === "video") {
        isVideoFolder.value = true;
      }
    }
  }

  async function removeDiscoveredMediaDir(id: string) {
    const idx = discoveredMediaDirs.value.findIndex((it) => it.id === id);
    if (idx !== -1) {
      discoveredMediaDirs.value.splice(idx, 1);
      saveDiscoveredDirsCache(discoveredMediaDirs.value);
    }
    await ApiService.removeDiscoveredMediaDir(id);
  }

  function openFavoritesView() {
    activeMediaView.value = "favorites";
  }

  function resolveLiveDeviceForMediaDir(item: DiscoveredMediaDirItem): DeviceModel {
    const deviceStore = useDeviceStore();
    if (item.is_local) {
      return deviceStore.localDevice;
    }
    const dirMac = (item.device_mac || "").trim().toUpperCase();
    // 优先通过 MAC 地址匹配当前在线节点（自动获取最新 IP、端口与用户设置的备注名）
    const matched = deviceStore.allDevices.find(
      (d: DeviceModel) =>
        (dirMac && (d.mac_address || "").trim().toUpperCase() === dirMac) ||
        d.id === item.device_id ||
        (item.device_endpoint && d.endpoint === item.device_endpoint)
    );
    if (matched) return matched;

    const fallbackEndpoint =
      item.device_endpoint ||
      (item.device_ip && item.device_port ? `http://${item.device_ip}:${item.device_port}` : ApiService.getBaseUrl());
    return {
      id: item.device_id || "local",
      name: item.device_name || t("device.localShort"),
      ip: item.device_ip || "127.0.0.1",
      port: item.device_port || 16850,
      mac_address: item.device_mac || "",
      is_local: item.is_local,
      is_online: true,
      endpoint: fallbackEndpoint,
    };
  }

  async function navigateToDiscoveredMediaDir(item: DiscoveredMediaDirItem) {
    activeMediaView.value = "none";
    if (item.mount_id || item.device_id.startsWith("mount:")) {
      const targetMountId = item.mount_id || item.device_id.replace(/^mount:/, "");
      const mountStore = useMountStore();
      if (mountStore.mounts.length === 0) {
        await mountStore.loadMounts();
      }
      const mount = mountStore.mounts.find((m) => m.mount_id === targetMountId);
      if (mount) {
        await browseMount(mount, item.dir_path);
        return;
      }
    }
    const deviceStore = useDeviceStore();
    const targetDev = resolveLiveDeviceForMediaDir(item);
    deviceStore.selectedDeviceId = targetDev.id;
    await browse(targetDev, item.dir_path);
  }

  setTimeout(() => {
    loadDiscoveredMediaDirs().catch(() => {});
  }, 700);

  function zoomIn(step = 8) {
    if (isMusicViewActive()) {
      const cur = musicGridSize.value;
      if (cur < DEFAULT_GRID_SIZE) {
        const next = cur + step;
        if (next >= DEFAULT_GRID_SIZE || Math.abs(next - DEFAULT_GRID_SIZE) <= SNAP_THRESHOLD) {
          setMusicGridSize(DEFAULT_GRID_SIZE);
          return;
        }
        setMusicGridSize(next);
      } else {
        setMusicGridSize(cur + step);
      }
      return;
    }

    if (isAlbumViewActive()) {
      const cur = albumGridSize.value;
      if (cur < DEFAULT_ALBUM_GRID_SIZE) {
        const next = cur + step;
        if (next >= DEFAULT_ALBUM_GRID_SIZE || Math.abs(next - DEFAULT_ALBUM_GRID_SIZE) <= SNAP_THRESHOLD) {
          setAlbumGridSize(DEFAULT_ALBUM_GRID_SIZE);
          return;
        }
        setAlbumGridSize(next);
      } else {
        setAlbumGridSize(cur + step);
      }
      return;
    }

    const cur = gridSize.value;
    if (cur < DEFAULT_GRID_SIZE) {
      const next = cur + step;
      // 接近或跨过 100% 时，优先直接吸附到 100% (112px)
      if (next >= DEFAULT_GRID_SIZE || Math.abs(next - DEFAULT_GRID_SIZE) <= SNAP_THRESHOLD) {
        setGridSize(DEFAULT_GRID_SIZE);
        return;
      }
      setGridSize(next);
    } else {
      setGridSize(cur + step);
    }
  }

  function zoomOut(step = 8) {
    if (isMusicViewActive()) {
      const cur = musicGridSize.value;
      if (cur > DEFAULT_GRID_SIZE) {
        const next = cur - step;
        if (next <= DEFAULT_GRID_SIZE || Math.abs(next - DEFAULT_GRID_SIZE) <= SNAP_THRESHOLD) {
          setMusicGridSize(DEFAULT_GRID_SIZE);
          return;
        }
        setMusicGridSize(next);
      } else {
        setMusicGridSize(cur - step);
      }
      return;
    }

    if (isAlbumViewActive()) {
      const cur = albumGridSize.value;
      if (cur > DEFAULT_ALBUM_GRID_SIZE) {
        const next = cur - step;
        if (next <= DEFAULT_ALBUM_GRID_SIZE || Math.abs(next - DEFAULT_ALBUM_GRID_SIZE) <= SNAP_THRESHOLD) {
          setAlbumGridSize(DEFAULT_ALBUM_GRID_SIZE);
          return;
        }
        setAlbumGridSize(next);
      } else {
        setAlbumGridSize(cur - step);
      }
      return;
    }

    const cur = gridSize.value;
    if (cur > DEFAULT_GRID_SIZE) {
      const next = cur - step;
      // 接近或跨过 100% 时，优先直接吸附到 100% (112px)
      if (next <= DEFAULT_GRID_SIZE || Math.abs(next - DEFAULT_GRID_SIZE) <= SNAP_THRESHOLD) {
        setGridSize(DEFAULT_GRID_SIZE);
        return;
      }
      setGridSize(next);
    } else {
      setGridSize(cur - step);
    }
  }

  function resetGridSize() {
    if (isMusicViewActive()) {
      setMusicGridSize(DEFAULT_GRID_SIZE);
      return;
    }
    if (isAlbumViewActive()) {
      setAlbumGridSize(DEFAULT_ALBUM_GRID_SIZE);
      return;
    }
    setGridSize(DEFAULT_GRID_SIZE);
  }

  /**
   * 在系统资源管理器中定位或打开目录/文件（若已经打开对应窗口，则自动激活到最前面，绝不重复新开）
   */
  async function revealInExplorer(filePathOrDir: string): Promise<boolean> {
    return await ApiService.revealItem(filePathOrDir);
  }

  function scheduleAutoRefresh(targetDevice?: DeviceModel) {
    if (autoRefreshTimer) {
      clearTimeout(autoRefreshTimer);
      autoRefreshTimer = null;
    }
    autoRefreshTimer = window.setTimeout(() => {
      if (musicSummary.value?.is_processing) {
        refreshSilently(targetDevice);
      }
    }, 2500);
  }

  function computeSimilarity(s1: string, s2: string): number {
    if (s1 === s2) return 1.0;
    if (!s1 || !s2) return 0.0;
    if (s1.includes(s2) || s2.includes(s1)) return 0.85;

    const longer = s1.length >= s2.length ? s1 : s2;
    const shorter = s1.length < s2.length ? s1 : s2;
    const longerLength = longer.length;
    if (longerLength === 0) return 1.0;

    const costs: number[] = [];
    for (let i = 0; i <= shorter.length; i++) {
      let lastValue = i;
      for (let j = 0; j <= longer.length; j++) {
        if (i === 0) {
          costs[j] = j;
        } else if (j > 0) {
          let newValue = costs[j - 1];
          if (shorter.charAt(i - 1) !== longer.charAt(j - 1)) {
            newValue = Math.min(Math.min(newValue, lastValue), costs[j]) + 1;
          }
          costs[j - 1] = lastValue;
          lastValue = newValue;
        }
      }
      if (i > 0) costs[longer.length] = lastValue;
    }
    return (longerLength - costs[longer.length]) / longerLength;
  }

  function processFolderFiles(
    rawFiles: FileItemModel[],
    dirPath?: string,
    targetDevice?: DeviceModel,
    mount?: StorageMountDto
  ): FileItemModel[] {
    if (!rawFiles || rawFiles.length === 0) {
      isMusicFolder.value = false;
      isAlbumFolder.value = false;
      isVideoFolder.value = false;
      return [];
    }

    const effectiveDirPath = dirPath ?? currentPath.value;
    const effectiveMount = mount || activeMount.value || undefined;
    const musicExcluded = effectiveDirPath
      ? isDirectoryExcluded("music", effectiveDirPath, targetDevice, effectiveMount)
      : false;
    const albumExcluded = effectiveDirPath
      ? isDirectoryExcluded("album", effectiveDirPath, targetDevice, effectiveMount)
      : false;

    const audioFiles: FileItemModel[] = [];
    const lrcFiles: FileItemModel[] = [];
    const photoFiles: FileItemModel[] = [];
    const videoFiles: FileItemModel[] = [];
    let hasNewRatios = false;
    const ratioPatch: Record<string, number> = {};

    for (const f of rawFiles) {
      if (f.image_width && f.image_height && f.image_height > 0) {
        const key = f.hash || f.path;
        const r = Number((f.image_width / f.image_height).toFixed(3));
        if (key && r > 0.15 && r < 8 && imageAspectRatios.value[key] !== r) {
          ratioPatch[key] = r;
          hasNewRatios = true;
        }
      }

      if (isAudioFile(f.name, f.mime_type)) {
        audioFiles.push(f);
      } else if (f.name.toLowerCase().endsWith(".lrc")) {
        lrcFiles.push(f);
      } else if (isPhotoFile(f.name, f.mime_type)) {
        photoFiles.push(f);
      } else if (isVideoFile(f.name, f.mime_type) && f.thumbnail_file !== "none") {
        videoFiles.push(f);
      }
    }

    if (hasNewRatios) {
      imageAspectRatios.value = {
        ...imageAspectRatios.value,
        ...ratioPatch,
      };
    }

    // 1. 音乐目录 80% 判定标准：未被标记「不是音乐」，且音频 + 歌词占比 >= 80% 且音频数 >= 3
    const musicRatio = (audioFiles.length + lrcFiles.length) / rawFiles.length;
    isMusicFolder.value = !musicExcluded && audioFiles.length >= 3 && musicRatio >= 0.8;

    // 2. 相册目录 80% 判定标准：未被标记「不是相册」，且核心图片 >= 4，(图片 + 视频) 占比 >= 80%，且图片占视觉媒体 >= 60%
    const visualCount = photoFiles.length + videoFiles.length;
    const albumRatio = visualCount / rawFiles.length;
    const photoShare = visualCount > 0 ? photoFiles.length / visualCount : 0;
    isAlbumFolder.value =
      !isMusicFolder.value &&
      !albumExcluded &&
      photoFiles.length >= 4 &&
      albumRatio >= 0.8 &&
      photoShare >= 0.6;

    // 3. 影音判定标准（相册绝对优先）：未命中音乐与相册、未被标记「不是影音」、视频数 >= 1，且视频占比为主
    const videoExcluded = effectiveDirPath
      ? isDirectoryExcluded("video", effectiveDirPath, targetDevice, effectiveMount)
      : false;

    const subtitleCount = rawFiles.filter((f) => {
      const ext = f.name.toLowerCase();
      return ext.endsWith(".srt") || ext.endsWith(".ass") || ext.endsWith(".vtt") || ext.endsWith(".sub");
    }).length;

    const videoMediaCount = videoFiles.length + subtitleCount;
    const videoRatio = rawFiles.length > 0 ? videoMediaCount / rawFiles.length : 0;

    const isVideoEligible =
      !isMusicFolder.value &&
      !isAlbumFolder.value &&
      !videoExcluded &&
      videoFiles.length >= 1 &&
      (videoRatio >= 0.5 || (videoFiles.length >= 2 && videoRatio >= 0.35));

    isVideoFolder.value = isVideoEligible;

    // 4. 电影目录判定：当前目录被收录且已被用户右键标记为 is_movie
    if (isVideoEligible && effectiveDirPath) {
      const existingVideoRecord = findMediaDirRecord("video", effectiveDirPath, targetDevice, effectiveMount);
      isMovieFolder.value = !!existingVideoRecord?.is_movie || existingVideoRecord?.media_type === "movie";
    } else {
      isMovieFolder.value = false;
    }

    // 歌词模糊与同名关联
    const foldedLrcPaths = new Set<string>();

    for (const audio of audioFiles) {
      const audioStem = audio.name.replace(/\.[^/.]+$/, "").toLowerCase().trim();
      const cleanAudioStem = audioStem.replace(/\[.*?\]|\(.*?\)/g, "").replace(/^(\d+[\.\s\-_]+)/, "").trim();

      for (const lrc of lrcFiles) {
        if (foldedLrcPaths.has(lrc.path)) continue;

        const lrcStem = lrc.name.replace(/\.lrc$/i, "").toLowerCase().trim();
        const cleanLrcStem = lrcStem.replace(/\[.*?\]|\(.*?\)/g, "").replace(/^(\d+[\.\s\-_]+)/, "").trim();

        // 1. 精确同名
        if (audioStem === lrcStem || cleanAudioStem === cleanLrcStem) {
          audio.associated_lrc = lrc.path;
          audio.has_lyrics = true;
          foldedLrcPaths.add(lrc.path);
          break;
        }

        // 2. 相似度 >= 80%
        const sim = computeSimilarity(cleanAudioStem, cleanLrcStem);
        if (sim >= 0.8) {
          audio.associated_lrc = lrc.path;
          audio.has_lyrics = true;
          foldedLrcPaths.add(lrc.path);
          break;
        }
      }

      // 若后端物理探查已确认同级存在 .lrc 文件（如后台刚下载生成尚未进入 files 表），补齐同名 .lrc 路径
      if (audio.has_lyrics && !audio.associated_lrc) {
        audio.associated_lrc = audio.path.replace(/\.[^/.\\]+$/, ".lrc");
      }
    }

    // 折叠：如果成功关联到音频，将该 .lrc 从文件展示列表中隐藏
    if (foldedLrcPaths.size > 0) {
      return rawFiles.filter((f) => !foldedLrcPaths.has(f.path));
    }

    return rawFiles;
  }

  WsService.on("PlayerStatus", (payload: any) => {
    if (payload) {
      isExternalPlayerRunning.value = !!payload.is_running;
      externalPlayerName.value = payload.player_name || "";
      externalPlayerTitle.value = payload.file_name || "";
    }
  });

  const breadcrumbs = computed(() => {
    if (!currentPath.value) return [];

    // A. 外部网络存储挂载点 (WebDAV / SMB / 百度网盘等)
    if (activeMount.value) {
      const normalized = currentPath.value.replace(/\\/g, "/");
      const parts = normalized.split("/").filter(Boolean);
      const crumbs: { name: string; path: string }[] = [];
      let accumulated = "";
      for (const part of parts) {
        accumulated += `/${part}`;
        crumbs.push({ name: part, path: accumulated });
      }
      return crumbs;
    }

    // B. 本地/局域网共享目录：以共享根目录作为起点，严禁将操作系统非共享父级（如 E:\ 或系统盘路径）暴露为面包屑！
    const normCurrent = currentPath.value.replace(/\//g, "\\").replace(/\\+$/, "");
    const lowerCurrent = normCurrent.toLowerCase();

    // 寻找当前路径所属的共享目录
    const matchedShare = shares.value.find((s) => {
      const normS = s.path.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
      return lowerCurrent === normS || lowerCurrent.startsWith(normS + "\\");
    });

    if (matchedShare) {
      const normSharePath = matchedShare.path.replace(/\//g, "\\").replace(/\\+$/, "");
      const shareName = matchedShare.name || (matchedShare.path.endsWith("\\") ? matchedShare.path : matchedShare.path.split("\\").pop()) || t("device.shareFallback");
      const crumbs: { name: string; path: string }[] = [
        { name: shareName, path: matchedShare.path },
      ];

      // 提取相对子目录层级
      const rel = normCurrent.length > normSharePath.length
        ? normCurrent.slice(normSharePath.length).replace(/^\\+/, "")
        : "";

      if (rel) {
        const parts = rel.split("\\").filter(Boolean);
        let accumulated = normSharePath;
        for (const part of parts) {
          accumulated += `\\${part}`;
          crumbs.push({ name: part, path: accumulated });
        }
      }
      return crumbs;
    }

    // C. 兜底方案（未匹配到具体共享目录时，如系统收件箱路径或独立驱动器根）：
    const normalized = currentPath.value.replace(/\\/g, "/");
    const parts = normalized.split("/").filter(Boolean);
    const crumbs: { name: string; path: string }[] = [];

    let accumulated = "";
    for (let i = 0; i < parts.length; i++) {
      const part = parts[i];
      if (i === 0 && part.includes(":")) {
        accumulated = `${part}/`;
        crumbs.push({ name: part, path: accumulated });
      } else {
        accumulated += (accumulated.endsWith("/") ? "" : "/") + part;
        crumbs.push({ name: part, path: accumulated });
      }
    }
    return crumbs;
  });

  const filteredSubdirectories = computed(() => {
    if (!searchQuery.value.trim()) return subdirectories.value;
    const q = searchQuery.value.toLowerCase();
    return subdirectories.value.filter((d) => d.name.toLowerCase().includes(q));
  });

  const filteredFiles = computed(() => {
    let result = files.value;
    if (searchQuery.value.trim()) {
      const q = searchQuery.value.toLowerCase();
      result = result.filter((f) => f.name.toLowerCase().includes(q));
    }
    const systemStore = useSystemStore();
    const autoDetect = systemStore.albumAutoDetect ?? true;
    if (isAlbumFolder.value && autoDetect) {
      if (!albumFilterPhotos.value || !albumFilterVideos.value) {
        result = result.filter((f) => {
          const isPhoto = isPhotoFile(f.name, f.mime_type);
          const isVideo = isVideoFile(f.name, f.mime_type);
          if (isPhoto) return albumFilterPhotos.value;
          if (isVideo) return albumFilterVideos.value;
          return albumFilterPhotos.value && albumFilterVideos.value;
        });
      }
    }
    return result;
  });

  function resolveDeviceEndpoint(dev?: DeviceModel | null): string {
    if (!dev || dev.is_local || dev.id === "local") {
      return ApiService.getBaseUrl();
    }
    return dev.endpoint || `http://${dev.ip}:${dev.port}`;
  }

  async function loadLocalDrives(targetDevice?: DeviceModel) {
    const isLocal = !targetDevice || targetDevice.is_local || targetDevice.id === "local";
    if (!isLocal) {
      localDrives.value = [];
      return;
    }
    try {
      const endpoint = resolveDeviceEndpoint(targetDevice);
      localDrives.value = await ApiService.fetchLocalDrives(endpoint);
    } catch (_) {}
  }

  async function loadShares(targetDevice?: DeviceModel) {
    activeMount.value = null;
    const endpoint = resolveDeviceEndpoint(targetDevice);
    if (!targetDevice || targetDevice.is_local || targetDevice.id === "local") {
      void loadLocalDrives(targetDevice);
    } else {
      localDrives.value = [];
    }
    try {
      const list = await ApiService.fetchShares(endpoint);
      shares.value = list;
      // 异步探测各目录的文件数
      refreshShareStats(targetDevice);
      // 实时同步更新目标设备及其在设备 Store 中的共享目录数
      if (targetDevice) {
        targetDevice.shared_count = list.length;
      }
      try {
        const devStore = useDeviceStore();
        if (!targetDevice || targetDevice.is_local || targetDevice.id === "local") {
          devStore.localDevice.shared_count = list.length;
        } else {
          const matched = devStore.peers.find((p) => p.id === targetDevice.id);
          if (matched) {
            matched.shared_count = list.length;
          }
        }
      } catch (_) {}
    } catch (_) {
      // 避免因网络抖动或后端繁忙超时直接抹除已有共享列表，仅在本身为空时重置
      if (shares.value.length === 0) {
        shares.value = [];
      }
      if (targetDevice && !targetDevice.is_local) {
        try {
          const devStore = useDeviceStore();
          void devStore.rescanPeers();
        } catch (_) {}
      }
    }
  }

  async function refreshShareStats(targetDevice?: DeviceModel) {
    const endpoint = resolveDeviceEndpoint(targetDevice);
    for (const s of shares.value) {
      ApiService.browseDirectory(s.path, endpoint, 1, 0)
        .then((res) => {
          if (res) {
            shareFileCounts.value[s.path] = res.total_files;
          }
        })
        .catch(() => {});
    }
  }

  let browseReqId = 0;

  async function browse(targetDevice?: DeviceModel, targetDirectory?: string) {
    if (activeMount.value) {
      return await browseMount(activeMount.value, targetDirectory || "/");
    }
    activeMediaView.value = "none";
    albumGeoFootprints.value = [];
    browseError.value = null;

    const reqId = ++browseReqId;
    const targetNorm = targetDirectory || "";

    // 🌟 0 阻塞乐观导航：立即切换当前路径、清空上一目录内容，直接触发居中转圈 Loading
    currentPath.value = targetNorm;
    if (!targetNorm) {
      currentIndexStatus.value = null;
      currentManagedRoot.value = null;
    }
    subdirectories.value = [];
    files.value = [];
    totalFiles.value = 0;
    rawFetchedCount.value = 0;
    hasMoreFiles.value = false;
    selectedItemPaths.value.clear();
    isMusicFolder.value = false;
    isAlbumFolder.value = false;
    isVideoFolder.value = false;
    isMovieFolder.value = false;
    musicSummary.value = null;
    isLoading.value = true;
    isLoadingMore.value = false;
    lastBrowsedDevice.value = targetDevice;

    const endpoint = resolveDeviceEndpoint(targetDevice);
    try {
      const result = await ApiService.browseDirectory(targetDirectory, endpoint, BROWSE_PAGE_SIZE, 0);
      if (reqId !== browseReqId) {
        // 请求已被后续导航覆盖，丢弃过时响应
        return;
      }
      if (result) {
        currentPath.value = result.current_path;
        isShareRoot.value = result.is_share_root;
        parentPath.value = result.parent_path ?? null;
        isWritable.value = result.is_writable;
        subdirectories.value = result.subdirectories;
        rawFetchedCount.value = result.files.length;
        files.value = processFolderFiles(result.files, result.current_path, targetDevice);
        totalFiles.value = result.total_files;
        hasMoreFiles.value = result.has_more ?? rawFetchedCount.value < result.total_files;
        musicSummary.value = result.music_summary ?? null;
        currentIndexStatus.value = result.index_status ?? null;
        currentManagedRoot.value = result.managed_root ?? null;
        if (isMusicFolder.value && result.current_path) {
          const firstPageAudioCount = files.value.filter((f) => isAudioFile(f.name, f.mime_type)).length;
          const totalAudioCount =
            result.music_summary?.total_tracks ||
            (hasMoreFiles.value ? Math.round((firstPageAudioCount / Math.max(1, result.files.length)) * result.total_files) : firstPageAudioCount);
          const firstCover = files.value.find((f) => f.thumbnail_url)?.thumbnail_url;
          registerDiscoveredMediaDir("music", result.current_path, totalAudioCount, targetDevice, firstCover).catch(() => {});
        } else if (isAlbumFolder.value && result.current_path) {
          const firstPageAlbumCount = files.value.filter((f) => isAlbumMediaFile(f.name, f.mime_type)).length;
          const totalAlbumCount = hasMoreFiles.value
            ? Math.max(firstPageAlbumCount, Math.round((firstPageAlbumCount / Math.max(1, result.files.length)) * result.total_files))
            : firstPageAlbumCount;
          const firstPhotoCover = files.value.find((f) => isPhotoFile(f.name, f.mime_type) && f.thumbnail_url)?.thumbnail_url;
          registerDiscoveredMediaDir("album", result.current_path, totalAlbumCount, targetDevice, firstPhotoCover).catch(() => {});
          if (albumLayoutMode.value === "map") {
            fetchAlbumGeoFootprints(result.current_path, undefined, targetDevice).catch(() => {});
          }
        } else if (isVideoFolder.value && result.current_path) {
          const firstPageVideoCount = files.value.filter((f) => isVideoFile(f.name, f.mime_type)).length;
          const totalVideoCount = hasMoreFiles.value
            ? Math.max(firstPageVideoCount, Math.round((firstPageVideoCount / Math.max(1, result.files.length)) * result.total_files))
            : firstPageVideoCount;
          const firstVideoCover = files.value.find((f) => isVideoFile(f.name, f.mime_type) && f.thumbnail_url)?.thumbnail_url;
          registerDiscoveredMediaDir("video", result.current_path, totalVideoCount, targetDevice, firstVideoCover).catch(() => {});
        }
        if (musicSummary.value?.is_processing) {
          scheduleAutoRefresh(targetDevice);
        }
      } else {
        if (reqId !== browseReqId) return;
        // 若当前子目录因过滤规则无法访问，自动回退到所属共享根目录
        const normTarget = targetDirectory ? targetDirectory.replace(/\//g, "\\").replace(/\\+$/, "") : "";
        const matchedShare = shares.value.find((s) => {
          const normS = s.path.replace(/\//g, "\\").replace(/\\+$/, "");
          return normTarget.startsWith(normS) && normTarget !== normS;
        });
        if (matchedShare) {
          return await browse(targetDevice, matchedShare.path);
        }

        currentPath.value = targetDirectory || "";
        subdirectories.value = [];
        files.value = [];
        rawFetchedCount.value = 0;
        hasMoreFiles.value = false;
        isMusicFolder.value = false;
        isAlbumFolder.value = false;
        isVideoFolder.value = false;
        isMovieFolder.value = false;
        musicSummary.value = null;
      }
    } catch (e) {
      if (reqId === browseReqId) {
        console.warn("[ExplorerStore] browse failed:", e);
        // 若当前请求失败（如 403 越界或超时），自动回退到匹配的共享根目录或空间根视图
        const normTarget = targetDirectory ? targetDirectory.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase() : "";
        const matchedShare = shares.value.find((s) => {
          const normS = s.path.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
          return normTarget === normS || normTarget.startsWith(normS + "\\");
        });
        if (matchedShare) {
          currentPath.value = matchedShare.path;
        } else {
          currentPath.value = "";
        }
        subdirectories.value = [];
        files.value = [];
        rawFetchedCount.value = 0;
        hasMoreFiles.value = false;
      }
    } finally {
      if (reqId === browseReqId) {
        isLoading.value = false;
      }
    }
  }

  function cancelPendingBrowse() {
    browseReqId++;
    isLoading.value = false;
  }

  function applyMountBrowseResult(result: any, mount: StorageMountDto, isRevalidating = false) {
    currentPath.value = result.current_path;
    isShareRoot.value = result.current_path === "/" || !result.parent_path;
    parentPath.value = result.parent_path ?? null;
    isWritable.value = !mount.is_readonly;

    subdirectories.value = (result.directories || []).map((d: string) => {
      const normParent = result.current_path === "/" ? "" : result.current_path.replace(/\/$/, "");
      return {
        name: d,
        path: `${normParent}/${d}`,
      };
    });

    const mappedFiles: FileItemModel[] = (result.files || []).map((mf: any) => {
      const isMedia =
        isPhotoFile(mf.file_name, mf.mime_type) ||
        isVideoFile(mf.file_name, mf.mime_type) ||
        isAudioFile(mf.file_name, mf.mime_type);
      return {
        id: mf.virtual_hash,
        name: mf.file_name,
        path: mf.relative_path,
        size: mf.file_size,
        mime_type: mf.mime_type,
        hash: mf.virtual_hash,
        modified_at: mf.modified_at,
        thumbnail_url: isMedia
          ? ApiService.getMountThumbnailUrl(
              mount.mount_id,
              mf.relative_path,
              mf.thumbnail_file || mf.modified_at
            )
          : undefined,
        thumbnail_file: mf.thumbnail_file,
        movie_title: mf.movie_title,
        is_writable: !mount.is_readonly,
        mount_id: mount.mount_id,
        image_width: mf.width,
        image_height: mf.height,
        photo_meta:
          mf.has_gps || mf.latitude != null || mf.longitude != null || mf.taken_at != null || mf.width != null
            ? {
                latitude: mf.latitude,
                longitude: mf.longitude,
                taken_at: mf.taken_at,
                width: mf.width,
                height: mf.height,
                orientation: 1,
              }
            : undefined,
      };
    });

    rawFetchedCount.value = mappedFiles.length;
    totalFiles.value = result.total_files ?? mappedFiles.length;
    hasMoreFiles.value = result.has_more ?? rawFetchedCount.value < totalFiles.value;
    musicSummary.value = null;

    if (isRevalidating && files.value.length > 0) {
      const existingMap = new Map(files.value.map((f) => [f.id || f.hash, f]));
      for (const item of mappedFiles) {
        const exist = existingMap.get(item.id || item.hash);
        if (exist) {
          exist.thumbnail_file = item.thumbnail_file ?? exist.thumbnail_file;
          exist.image_width = item.image_width ?? exist.image_width;
          exist.image_height = item.image_height ?? exist.image_height;
          exist.photo_meta = item.photo_meta ?? exist.photo_meta;
        }
      }
      if (files.value.length <= mappedFiles.length) {
        files.value = processFolderFiles(mappedFiles, result.current_path, undefined, mount);
      }
    } else {
      files.value = processFolderFiles(mappedFiles, result.current_path, undefined, mount);
    }

    // 若命中相册或音乐特征，自动收录至媒体中心（记录 mount_id、相对路径与封面）
    if (isMusicFolder.value && result.current_path) {
      const firstPageAudioCount = files.value.filter((f) => isAudioFile(f.name, f.mime_type)).length;
      registerDiscoveredMediaDir(
        "music",
        result.current_path,
        totalFiles.value || firstPageAudioCount,
        undefined,
        files.value.find((f) => f.thumbnail_url)?.thumbnail_url,
        false,
        mount
      ).catch(() => {});
    } else if (isAlbumFolder.value && result.current_path) {
      const firstPhoto = files.value.find(
        (f) => isPhotoFile(f.name, f.mime_type) || isVideoFile(f.name, f.mime_type)
      );
      const firstPhotoCover =
        firstPhoto?.thumbnail_url ||
        (firstPhoto ? ApiService.getMountThumbnailUrl(mount.mount_id, firstPhoto.path) : undefined);
      const firstPageAlbumCount = files.value.filter(
        (f) => isAlbumMediaFile(f.name, f.mime_type)
      ).length;
      registerDiscoveredMediaDir(
        "album",
        result.current_path,
        totalFiles.value || firstPageAlbumCount,
        undefined,
        firstPhotoCover,
        false,
        mount
      ).catch(() => {});
      if (albumLayoutMode.value === "map") {
        fetchAlbumGeoFootprints(result.current_path, mount).catch(() => {});
      }
    } else if (isVideoFolder.value && result.current_path) {
      const firstVideo = files.value.find((f) => isVideoFile(f.name, f.mime_type));
      const firstVideoCover =
        firstVideo?.thumbnail_url ||
        (firstVideo ? ApiService.getMountThumbnailUrl(mount.mount_id, firstVideo.path) : undefined);
      const firstPageVideoCount = files.value.filter((f) => isVideoFile(f.name, f.mime_type)).length;
      registerDiscoveredMediaDir(
        "video",
        result.current_path,
        totalFiles.value || firstPageVideoCount,
        undefined,
        firstVideoCover,
        false,
        mount
      ).catch(() => {});
    }

    useTaskStore().pollOnce();
  }

  let mountBrowseReqId = 0;

  /**
   * 浏览外部网络挂载点目录 (WebDAV / SMB) - 采用 SWR (Stale-While-Revalidate) 本地快照秒开 + 渐进式分页
   */
  async function browseMount(mount: StorageMountDto, targetDirectory = "/") {
    activeMount.value = mount;
    activeMediaView.value = "none";
    albumGeoFootprints.value = [];
    browseError.value = null;
    isLoadingMore.value = false;
    hasMoreFiles.value = false;
    rawFetchedCount.value = 0;
    selectedItemPaths.value.clear();

    const reqId = ++mountBrowseReqId;
    const targetNorm = targetDirectory || "/";
    const reqMountId = mount.mount_id;

    // 阶段 1：SWR 本地秒开（优先尝试读取本地 SQLite 快照，通常 < 15ms 返回，让界面零等待呈现）
    let hasRenderedCache = false;
    try {
      const cachedResult = await ApiService.browseMount(reqMountId, targetNorm, true, BROWSE_PAGE_SIZE, 0);
      if (
        reqId === mountBrowseReqId &&
        activeMount.value?.mount_id === reqMountId &&
        (cachedResult?.files?.length > 0 || cachedResult?.directories?.length > 0)
      ) {
        applyMountBrowseResult(cachedResult, mount, false);
        hasRenderedCache = true;
        isLoading.value = false;
      }
    } catch (_) {}

    // 若本地没有历史快照（首次进入该目录），乐观清空上一目录内容，直接居中展示 loading 转圈状态
    if (!hasRenderedCache) {
      currentPath.value = targetNorm;
      subdirectories.value = [];
      files.value = [];
      totalFiles.value = 0;
      isLoading.value = true;
    }

    // 阶段 2：后台静默请求远端 WebDAV，进行目录对齐与增量平滑呈现
    try {
      const netResult = await ApiService.browseMount(reqMountId, targetNorm, false, BROWSE_PAGE_SIZE, 0, true);
      if (
        reqId === mountBrowseReqId &&
        netResult &&
        activeMount.value?.mount_id === reqMountId &&
        (currentPath.value === targetNorm || !hasRenderedCache)
      ) {
        browseError.value = null;
        applyMountBrowseResult(netResult, mount, hasRenderedCache);
      }
    } catch (e) {
      console.error("browseMount remote error:", e);
      if (!hasRenderedCache && reqId === mountBrowseReqId) {
        browseError.value = (e as Error)?.message || "LOAD_FAILED";
        currentPath.value = targetNorm;
        subdirectories.value = [];
        files.value = [];
        totalFiles.value = 0;
        rawFetchedCount.value = 0;
        hasMoreFiles.value = false;
      }
    } finally {
      if (reqId === mountBrowseReqId) {
        isLoading.value = false;
      }
    }
  }

  /**
   * 触底流式分页加载下一页文件（本机、局域网远端与挂载点 100% 协议与体验对等）
   */
  async function loadMoreFiles(targetDevice?: DeviceModel): Promise<boolean> {
    if (isLoading.value || isLoadingMore.value || !hasMoreFiles.value || !currentPath.value) {
      return false;
    }

    // 挂载点（WebDAV / SMB）流式虚拟分页：从本地 SQLite 毫秒级分页读取下一批数据
    if (activeMount.value) {
      const mount = activeMount.value;
      const requestPath = currentPath.value;
      const offset = rawFetchedCount.value;

      isLoadingMore.value = true;
      try {
        const nextResult = await ApiService.browseMount(
          mount.mount_id,
          requestPath,
          true,
          BROWSE_PAGE_SIZE,
          offset
        );
        if (!nextResult || currentPath.value !== requestPath || activeMount.value?.mount_id !== mount.mount_id) {
          return false;
        }

        const nextFiles: any[] = nextResult.files || [];
        if (nextFiles.length === 0) {
          hasMoreFiles.value = false;
          return false;
        }

        const mappedFiles: FileItemModel[] = nextFiles.map((mf: any) => {
          const isMedia =
            isPhotoFile(mf.file_name, mf.mime_type) ||
            isVideoFile(mf.file_name, mf.mime_type) ||
            isAudioFile(mf.file_name, mf.mime_type);
          return {
            id: mf.virtual_hash,
            name: mf.file_name,
            path: mf.relative_path,
            size: mf.file_size,
            mime_type: mf.mime_type,
            hash: mf.virtual_hash,
            modified_at: mf.modified_at,
            thumbnail_url: isMedia
          ? ApiService.getMountThumbnailUrl(
              mount.mount_id,
              mf.relative_path,
              mf.thumbnail_file || mf.modified_at
            )
          : undefined,
            thumbnail_file: mf.thumbnail_file,
            movie_title: mf.movie_title,
            is_writable: !mount.is_readonly,
            mount_id: mount.mount_id,
            image_width: mf.width,
            image_height: mf.height,
            photo_meta:
              mf.has_gps || mf.latitude != null || mf.longitude != null || mf.taken_at != null || mf.width != null
                ? {
                    latitude: mf.latitude,
                    longitude: mf.longitude,
                    taken_at: mf.taken_at,
                    width: mf.width,
                    height: mf.height,
                    orientation: 1,
                  }
                : undefined,
          };
        });

        rawFetchedCount.value += mappedFiles.length;
        totalFiles.value = nextResult.total_files ?? totalFiles.value;
        hasMoreFiles.value = nextResult.has_more ?? rawFetchedCount.value < totalFiles.value;

        const prevMusic = isMusicFolder.value;
        const prevAlbum = isAlbumFolder.value;
        const existingPaths = new Set(files.value.map((f) => f.path));
        const newUniqueRaw = mappedFiles.filter((f) => !existingPaths.has(f.path));
        if (newUniqueRaw.length > 0) {
          const processedBatch = processFolderFiles(newUniqueRaw, requestPath, undefined, mount);
          isMusicFolder.value = prevMusic;
          isAlbumFolder.value = prevAlbum;
          files.value = [...files.value, ...processedBatch];
        }
        return true;
      } catch (_) {
        return false;
      } finally {
        isLoadingMore.value = false;
      }
    }

    const dev = targetDevice ?? lastBrowsedDevice.value;
    const endpoint = resolveDeviceEndpoint(dev);
    const requestPath = currentPath.value;
    const offset = rawFetchedCount.value;

    isLoadingMore.value = true;
    try {
      const nextResult = await ApiService.browseDirectory(requestPath, endpoint, BROWSE_PAGE_SIZE, offset);
      // 若加载期间用户已切换了目录，直接丢弃旧响应
      if (!nextResult || currentPath.value !== requestPath) {
        return false;
      }

      if (nextResult.files.length === 0) {
        hasMoreFiles.value = false;
        return false;
      }

      rawFetchedCount.value += nextResult.files.length;
      totalFiles.value = nextResult.total_files;
      hasMoreFiles.value =
        (nextResult.has_more ?? rawFetchedCount.value < nextResult.total_files) &&
        rawFetchedCount.value < nextResult.total_files;

      // 合并已加载数据并执行 .lrc 关联及图片宽高比入库（保持首屏已确定的目录类型状态）
      const prevMusic = isMusicFolder.value;
      const prevAlbum = isAlbumFolder.value;
      const existingPaths = new Set(files.value.map((f) => f.path));
      const newUniqueRaw = nextResult.files.filter((f) => !existingPaths.has(f.path));
      if (newUniqueRaw.length > 0) {
        const processedBatch = processFolderFiles(newUniqueRaw, requestPath, dev);
        isMusicFolder.value = prevMusic;
        isAlbumFolder.value = prevAlbum;
        files.value = [...files.value, ...processedBatch];
      }
      return true;
    } catch (_) {
      return false;
    } finally {
      isLoadingMore.value = false;
    }
  }

  let isSilentRefreshing = false;

  async function refreshSilently(targetDevice?: DeviceModel) {
    if (!currentPath.value || isLoading.value || isLoadingMore.value || isSilentRefreshing) return;

    // 若当前正在浏览外部网络存储挂载点 (WebDAV / SMB)
    if (activeMount.value) {
      isSilentRefreshing = true;
      try {
        const mount = activeMount.value;
        // 关键：传入 cachedOnly = true，毫秒级直读本地 SQLite 快照，绝对不重复触发 PROPFIND 和后台协程！
        const result = await ApiService.browseMount(
          mount.mount_id,
          currentPath.value,
          true,
          Math.max(BROWSE_PAGE_SIZE, rawFetchedCount.value),
          0
        );
        if (result && activeMount.value?.mount_id === mount.mount_id && Array.isArray(result.files)) {
          const updatedMap = new Map<string, any>(result.files.map((mf: any) => [mf.virtual_hash, mf]));
          // 仅原地更新已展示项目的元数据与 GPS，绝不清空列表，彻底杜绝闪烁
          for (const item of files.value) {
            const mf = updatedMap.get(item.hash || item.id);
            if (mf) {
              item.image_width = mf.width ?? item.image_width;
              item.image_height = mf.height ?? item.image_height;
              if (mf.has_gps || mf.latitude != null || mf.longitude != null || mf.taken_at != null || mf.width != null) {
                item.photo_meta = {
                  latitude: mf.latitude,
                  longitude: mf.longitude,
                  taken_at: mf.taken_at,
                  width: mf.width,
                  height: mf.height,
                  orientation: 1,
                };
              }
              // 若后端数据库生成了缩略图，原地更新并推进响应式版本号，通知前台卡片重新加载
              if (mf.thumbnail_file && (!item.thumbnail_file || item.thumbnail_file !== mf.thumbnail_file)) {
                item.thumbnail_file = mf.thumbnail_file;
                item.thumbnail_url = ApiService.getMountThumbnailUrl(mount.mount_id, mf.relative_path, mf.thumbnail_file);
                (item as any).thumbnail_version = ((item as any).thumbnail_version || 0) + 1;
              }
            }
          }
        }
      } catch (_) {
      } finally {
        isSilentRefreshing = false;
      }
      return;
    }

    const dev = targetDevice ?? lastBrowsedDevice.value;
    const endpoint = resolveDeviceEndpoint(dev);
    const fetchLimit = Math.min(1000, Math.max(BROWSE_PAGE_SIZE, rawFetchedCount.value));
    try {
      const result = await ApiService.browseDirectory(currentPath.value, endpoint, fetchLimit, 0);
      if (result) {
        subdirectories.value = result.subdirectories;
        rawFetchedCount.value = result.files.length;
        files.value = processFolderFiles(result.files, result.current_path, dev);
        totalFiles.value = result.total_files;
        hasMoreFiles.value = result.has_more ?? rawFetchedCount.value < result.total_files;
        musicSummary.value = result.music_summary ?? null;
        currentIndexStatus.value = result.index_status ?? null;
        currentManagedRoot.value = result.managed_root ?? null;
        if (musicSummary.value?.is_processing) {
          scheduleAutoRefresh(dev);
        }
      }
    } catch (_) {}
  }

  async function addShare(path: string, targetDevice?: DeviceModel, isShared = true): Promise<boolean> {
    lastActionError.value = null;
    const endpoint = resolveDeviceEndpoint(targetDevice);
    const res = await ApiService.addShareWithDetail(path, endpoint, isShared);
    if (res.success) {
      await loadShares(targetDevice);
      return true;
    }
    lastActionError.value = res.message || "添加目录失败";
    return false;
  }

  async function addIndexedDir(path: string, targetDevice?: DeviceModel): Promise<boolean> {
    return await addShare(path, targetDevice, false);
  }

  async function updateShareVisibility(
    path: string,
    isShared: boolean,
    targetDevice?: DeviceModel
  ): Promise<boolean> {
    const endpoint = resolveDeviceEndpoint(targetDevice);
    const ok = await ApiService.updateShareVisibility(path, isShared, endpoint);
    if (ok) {
      await loadShares(targetDevice);
      if (currentPath.value) {
        const status = getPathManagedStatus(currentPath.value);
        currentIndexStatus.value = status.status;
        currentManagedRoot.value = status.root?.path ?? null;
      }
    }
    return ok;
  }

  function normalizeComparePath(raw: string): string {
    return raw.trim().replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
  }

  function getPathManagedStatus(path: string): {
    status: "shared" | "local_indexed" | "unindexed";
    isExactRoot: boolean;
    root?: ShareFolderModel;
  } {
    const norm = normalizeComparePath(path);
    if (!norm) return { status: "unindexed", isExactRoot: false };

    for (const dir of shares.value) {
      const dirNorm = normalizeComparePath(dir.path);
      if (!dirNorm) continue;
      if (norm === dirNorm) {
        return {
          status: dir.is_shared === false ? "local_indexed" : "shared",
          isExactRoot: true,
          root: dir,
        };
      }
      if (norm.startsWith(`${dirNorm}\\`)) {
        return {
          status: dir.is_shared === false ? "local_indexed" : "shared",
          isExactRoot: false,
          root: dir,
        };
      }
    }
    return { status: "unindexed", isExactRoot: false };
  }

  async function removeShare(path: string, targetDevice?: DeviceModel, purgeData = false): Promise<boolean> {
    const endpoint = resolveDeviceEndpoint(targetDevice);
    const ok = await ApiService.removeShare(path, endpoint, purgeData);
    if (ok) {
      await loadShares(targetDevice);
    }
    return ok;
  }

  async function updateSharePermissions(
    path: string,
    writable: boolean,
    writeMode = "all",
    allowedMacs: string[] = [],
    targetDevice?: DeviceModel
  ): Promise<boolean> {
    const endpoint = resolveDeviceEndpoint(targetDevice);
    const ok = await ApiService.updateSharePermissions(path, writable, writeMode, allowedMacs, endpoint);
    if (ok) {
      const item = shares.value.find((s) => s.path === path);
      if (item) {
        item.is_writable = writable;
        item.write_mode = writeMode as any;
        item.allowed_macs = allowedMacs;
      }
    }
    return ok;
  }

  async function updateShareFilter(
    path: string,
    filter: ShareFilterConfig,
    targetDevice?: DeviceModel
  ): Promise<boolean> {
    const endpoint = resolveDeviceEndpoint(targetDevice);
    const ok = await ApiService.updateShareFilter(path, filter, endpoint);
    if (ok) {
      const item = shares.value.find((s) => s.path === path);
      if (item) {
        item.filter = filter;
      }
      if (currentPath.value === path || currentPath.value.startsWith(path)) {
        try {
          await browse(targetDevice, currentPath.value);
        } catch (_) {
          await browse(targetDevice, path);
        }
      }
    }
    return ok;
  }

  async function fetchSubdirsTree(
    path: string,
    relativePath?: string,
    targetDevice?: DeviceModel
  ): Promise<SubdirTreeNode[]> {
    const endpoint = resolveDeviceEndpoint(targetDevice);
    return await ApiService.fetchSubdirsTree(path, relativePath, endpoint);
  }

  async function deleteFile(filePath: string, targetDevice?: DeviceModel): Promise<boolean> {
    const endpoint = resolveDeviceEndpoint(targetDevice);
    const ok = await ApiService.deleteFile(filePath, endpoint);
    if (ok) {
      files.value = files.value.filter((f) => f.path !== filePath);
      totalFiles.value = Math.max(0, totalFiles.value - 1);
    }
    return ok;
  }

  function getFileStreamUrl(file: FileItemModel | string, targetDevice?: DeviceModel): string {
    // 1. 若为外部网络存储挂载点 (WebDAV / SMB) 文件
    const mountId =
      (typeof file === "object" && file.mount_id) ||
      activeMount.value?.mount_id;
    if (mountId) {
      const p = typeof file === "object" ? file.path : file;
      return ApiService.getMountRawUrl(mountId, p);
    }

    // 2. 本地/局域网对等节点常规文件流
    const endpoint = resolveDeviceEndpoint(targetDevice);
    if (typeof file === "object") {
      if (file.hash) {
        return `${endpoint}/api/v1/files/${file.hash}/stream`;
      }
      return `${endpoint}/api/v1/files/stream?path=${encodeURIComponent(file.path)}`;
    }
    return `${endpoint}/api/v1/files/stream?path=${encodeURIComponent(file)}`;
  }

  async function openInExplorer(path: string): Promise<boolean> {
    if (!path) return false;
    try {
      const { openPath } = await import("@tauri-apps/plugin-opener");
      await openPath(path);
      return true;
    } catch (_) {
      try {
        return await ApiService.openFileInExplorer(path);
      } catch (_) {
        return false;
      }
    }
  }

  async function launchProfessionalPlayer(file: FileItemModel, targetDevice?: DeviceModel): Promise<boolean> {
    const streamUrl = getFileStreamUrl(file, targetDevice);
    const isLocal = !targetDevice || targetDevice.is_local;
    const ok = await ApiService.launchPlayer({
      url: streamUrl,
      title: file.name,
      file_path: isLocal ? file.path : undefined,
    });
    if (ok) {
      isExternalPlayerRunning.value = true;
      externalPlayerTitle.value = file.name;
    }
    return ok;
  }

  function toggleSelect(path: string) {
    if (selectedItemPaths.value.has(path)) {
      selectedItemPaths.value.delete(path);
    } else {
      selectedItemPaths.value.add(path);
    }
  }

  function selectSingle(path: string) {
    selectedItemPaths.value.clear();
    selectedItemPaths.value.add(path);
  }

  function selectAll() {
    if (viewMode.value === "table") {
      for (const folder of filteredSubdirectories.value) {
        selectedItemPaths.value.add(folder.path);
      }
    }
    for (const f of filteredFiles.value) {
      selectedItemPaths.value.add(f.path);
    }
  }

  function clearSelection() {
    selectedItemPaths.value.clear();
  }


  async function searchPoster(
    filePath: string,
    customQuery?: string,
    customYear?: number
  ) {
    // 关键修复：若处于 WebDAV / SMB 外部挂载模式，必须走本机 daemon 代理，绝不能误发给对端设备
    const dev = lastBrowsedDevice.value;
    const endpoint = activeMount.value ? undefined : (dev && !dev.is_local ? dev.endpoint : undefined);
    return await ApiService.searchPoster(
      { file_path: filePath, custom_query: customQuery, custom_year: customYear },
      endpoint
    );
  }

  async function applyPoster(
    filePath: string,
    posterUrl: string,
    saveToFolder: boolean = true,
    meta?: {
      tmdb_id?: number;
      title?: string;
      original_title?: string;
      year?: string;
      overview?: string;
      vote_average?: number;
      media_type?: string;
    }
  ): Promise<boolean> {
    const dev = lastBrowsedDevice.value;
    const endpoint = activeMount.value ? undefined : (dev && !dev.is_local ? dev.endpoint : undefined);
    const ok = await ApiService.applyPoster(
      {
        file_path: filePath,
        poster_url: posterUrl,
        save_to_folder: saveToFolder,
        ...meta,
      },
      endpoint
    );
    if (ok) {
      const norm1 = filePath.replace(/^[/\\]+/, "").replace(/\\/g, "/");
      const target = files.value.find((f) => {
        const norm2 = (f.path || "").replace(/^[/\\]+/, "").replace(/\\/g, "/");
        return norm2 === norm1 || f.path === filePath;
      });
      if (target) {
        if (activeMount.value) {
          target.thumbnail_url = ApiService.getMountThumbnailUrl(
            activeMount.value.mount_id,
            target.path,
            Date.now()
          );
        } else if (target.thumbnail_url) {
          const baseThumb = target.thumbnail_url.split("?")[0];
          target.thumbnail_url = `${baseThumb}?t=${Date.now()}`;
        }
      }
      if (activeMovieTarget.value?.path === filePath) {
        fetchMovieDetails(activeMovieTarget.value);
      }
    }
    return ok;
  }

  // 影视元数据抽屉与详情管理
  const activeMovieTarget = ref<FileItemModel | null>(null);
  const activeMovieDetails = ref<MovieMetadataDto | null>(null);
  const isMovieDetailDrawerOpen = ref(false);
  const isLoadingMovieDetails = ref(false);

  async function openMovieDetailDrawer(file: FileItemModel) {
    activeMovieTarget.value = file;
    isMovieDetailDrawerOpen.value = true;
    await fetchMovieDetails(file);
  }

  function closeMovieDetailDrawer() {
    isMovieDetailDrawerOpen.value = false;
  }

  async function fetchMovieDetails(file: FileItemModel) {
    if (!file) return;
    isLoadingMovieDetails.value = true;
    try {
      const dev = lastBrowsedDevice.value;
      const endpoint = activeMount.value ? undefined : (dev && !dev.is_local ? dev.endpoint : undefined);
      const res = await ApiService.getMovieDetails(
        { file_path: file.path, file_hash: file.hash },
        endpoint
      );
      activeMovieDetails.value = res;
    } finally {
      isLoadingMovieDetails.value = false;
    }
  }

  async function batchAutoPostersForCurrentDir(): Promise<number> {
    const videoFiles = files.value.filter((f) => isVideoFile(f.name, f.mime_type));
    if (videoFiles.length === 0) return 0;
    const targets = selectedItemPaths.value.size > 0
      ? videoFiles.filter((f) => selectedItemPaths.value.has(f.path))
      : videoFiles;
    const paths = (targets.length > 0 ? targets : videoFiles).map((f) => f.path);
    const dev = lastBrowsedDevice.value;
    const endpoint = activeMount.value ? undefined : (dev && !dev.is_local ? dev.endpoint : undefined);
    return await ApiService.batchAutoPosters(paths, endpoint);
  }

  return {
    activeMount,
    browseMount,
    currentPath,
    isShareRoot,
    parentPath,
    isWritable,
    subdirectories,
    files,
    shares,
    sharedDirs,
    localIndexedDirs,
    localDrives,
    currentIndexStatus,
    currentManagedRoot,
    lastActionError,
    shareFileCounts,
    totalFiles,
    hasMoreFiles,
    isLoadingMore,
    isLoading,
    browseError,
    viewMode,
    searchQuery,
    selectedItemPaths,
    breadcrumbs,
    filteredSubdirectories,
    filteredFiles,
    loadShares,
    loadLocalDrives,
    refreshShareStats,
    browse,
    cancelPendingBrowse,
    loadMoreFiles,
    refreshSilently,
    addShare,
    addIndexedDir,
    updateShareVisibility,
    getPathManagedStatus,
    removeShare,
    updateSharePermissions,
    updateShareFilter,
    fetchSubdirsTree,
    deleteFile,
    getFileStreamUrl,
    openInExplorer,
    launchProfessionalPlayer,
    isExternalPlayerRunning,
    externalPlayerTitle,
    externalPlayerName,
    isMusicFolder,
    isAlbumFolder,
    isVideoFolder,
    isMovieFolder,
    lastBrowsedDevice,
    searchPoster,
    applyPoster,
    batchAutoPostersForCurrentDir,
    activeMovieTarget,
    activeMovieDetails,
    isMovieDetailDrawerOpen,
    isLoadingMovieDetails,
    openMovieDetailDrawer,
    closeMovieDetailDrawer,
    fetchMovieDetails,
    musicSummary,
    toggleSelect,
    selectSingle,
    selectAll,
    clearSelection,
    gridSize,
    gridZoomPercent,
    setGridSize,
    musicGridSize,
    musicGridZoomPercent,
    setMusicGridSize,
    resetMusicGridSize,
    albumGridSize,
    albumGridZoomPercent,
    setAlbumGridSize,
    resetAlbumGridSize,
    albumLayoutMode,
    setAlbumLayoutMode,
    albumGeoFootprints,
    isLoadingGeoFootprints,
    fetchAlbumGeoFootprints,
    albumFilterPhotos,
    albumFilterVideos,
    imageAspectRatios,
    recordImageAspectRatio,
    sidebarTab,
    activeMediaView,
    discoveredMediaDirs,
    discoveredMusicDirs,
    discoveredAlbumDirs,
    discoveredVideoDirs,
    excludedMediaDirs,
    loadDiscoveredMediaDirs,
    registerDiscoveredMediaDir,
    markDirectoryNotMedia,
    markDirectoryAsMovie,
    restoreOrForceMediaDir,
    isDirectoryExcluded,
    removeDiscoveredMediaDir,
    openFavoritesView,
    navigateToDiscoveredMediaDir,
    zoomIn,
    zoomOut,
    resetGridSize,
    revealInExplorer,
  };
});

if (import.meta.hot) {
  import.meta.hot.accept(acceptHMRUpdate(useExplorerStore, import.meta.hot));
}
