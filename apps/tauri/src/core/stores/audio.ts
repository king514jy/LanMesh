import { defineStore, acceptHMRUpdate } from "pinia";
import { ref, computed } from "vue";
import type { FileItemModel, DeviceModel, FavoriteTrackItem } from "../types";
import { useExplorerStore } from "./explorer";
import { useDeviceStore } from "./device";
import { ApiService } from "../services/api";
import { formatBytes } from "../utils/format";
import { t } from "../i18n";

export type AudioLoopMode = "list" | "single" | "random";

export interface LyricLine {
  time: number;
  text: string;
}

export function parseLrc(lrcText: string): LyricLine[] {
  if (!lrcText) return [];
  const lines = lrcText.split(/\r?\n/);
  const result: LyricLine[] = [];
  const timeRegex = /\[(\d{1,2}):(\d{2})(?:\.(\d{1,3}))?\]/g;

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line) continue;

    const matches = [...line.matchAll(timeRegex)];
    if (matches.length === 0) continue;

    const text = line.replace(timeRegex, "").trim();
    if (!text) continue;

    for (const match of matches) {
      const min = parseInt(match[1], 10);
      const sec = parseInt(match[2], 10);
      const ms = match[3] ? parseInt(match[3].padEnd(3, "0").slice(0, 3), 10) : 0;
      const totalSec = min * 60 + sec + ms / 1000;
      result.push({ time: totalSec, text });
    }
  }

  result.sort((a, b) => a.time - b.time);
  return result;
}

export function formatAudioTime(seconds: number): string {
  if (isNaN(seconds) || seconds < 0) return "00:00";
  const sec = Math.floor(seconds);
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  if (m >= 60) {
    const h = Math.floor(m / 60);
    const remM = m % 60;
    return `${h}:${remM.toString().padStart(2, "0")}:${s.toString().padStart(2, "0")}`;
  }
  return `${m.toString().padStart(2, "0")}:${s.toString().padStart(2, "0")}`;
}

export const useAudioStore = defineStore("audio", () => {
  const currentTrack = ref<FileItemModel | null>(null);
  const targetDevice = ref<DeviceModel | null>(null);
  const sourceDirectoryPath = ref<string>("");
  const playlist = ref<FileItemModel[]>([]);
  const currentIndex = ref<number>(-1);

  const isPlaying = ref<boolean>(false);
  const isLoading = ref<boolean>(false);
  const currentTime = ref<number>(0);
  const duration = ref<number>(0);

  const savedVol = parseFloat(localStorage.getItem("lanmesh_audio_volume") || "0.8");
  const volume = ref<number>(isNaN(savedVol) ? 0.8 : Math.min(Math.max(savedVol, 0), 1));
  const isMuted = ref<boolean>(false);

  const savedLoop = localStorage.getItem("lanmesh_audio_loop") as AudioLoopMode | null;
  const loopMode = ref<AudioLoopMode>(savedLoop && ["list", "single", "random"].includes(savedLoop) ? savedLoop : "list");

  const isVisible = ref<boolean>(false);
  const isMinimized = ref<boolean>(false);
  const isExpanded = ref<boolean>(false);
  const errorMessage = ref<string | null>(null);

  let audioElement: HTMLAudioElement | null = null;

  function initAudioElement() {
    if (audioElement || typeof window === "undefined") return;

    audioElement = new Audio();
    audioElement.volume = isMuted.value ? 0 : volume.value;

    audioElement.addEventListener("timeupdate", () => {
      if (audioElement) {
        currentTime.value = audioElement.currentTime;
      }
    });

    audioElement.addEventListener("loadedmetadata", () => {
      if (audioElement) {
        duration.value = audioElement.duration || 0;
        isLoading.value = false;
      }
    });

    audioElement.addEventListener("durationchange", () => {
      if (audioElement && audioElement.duration) {
        duration.value = audioElement.duration;
      }
    });

    audioElement.addEventListener("play", () => {
      isPlaying.value = true;
      errorMessage.value = null;
    });

    audioElement.addEventListener("pause", () => {
      isPlaying.value = false;
    });

    audioElement.addEventListener("waiting", () => {
      isLoading.value = true;
    });

    audioElement.addEventListener("playing", () => {
      isLoading.value = false;
      isPlaying.value = true;
    });

    audioElement.addEventListener("canplay", () => {
      isLoading.value = false;
    });

    audioElement.addEventListener("ended", () => {
      handleTrackEnded();
    });

    audioElement.addEventListener("error", () => {
      isLoading.value = false;
      isPlaying.value = false;
      errorMessage.value = t("stores.audio.decodeOrNetworkError");
    });
  }

  function handleTrackEnded() {
    if (loopMode.value === "single") {
      if (audioElement) {
        audioElement.currentTime = 0;
        audioElement.play().catch(() => {});
      }
      return;
    }

    if (playlist.value.length <= 1) {
      if (audioElement) {
        audioElement.currentTime = 0;
        if (loopMode.value === "list") {
          audioElement.play().catch(() => {});
        } else {
          isPlaying.value = false;
        }
      }
      return;
    }

    next();
  }

  function loadCurrentTrackAndPlay() {
    initAudioElement();
    if (!audioElement || !currentTrack.value) return;

    const explorerStore = useExplorerStore();
    const streamUrl = explorerStore.getFileStreamUrl(currentTrack.value, targetDevice.value || undefined);

    errorMessage.value = null;
    isLoading.value = true;
    currentTime.value = 0;
    duration.value = 0;

    audioElement.src = streamUrl;
    audioElement.volume = isMuted.value ? 0 : volume.value;
    audioElement.load();
    audioElement
      .play()
      .then(() => {
        isPlaying.value = true;
        isLoading.value = false;
      })
      .catch((err) => {
        // 捕获自动播放策略拦截或不支持格式
        if (err.name !== "AbortError") {
          errorMessage.value = t("stores.audio.playbackInterrupted");
        }
        isPlaying.value = false;
        isLoading.value = false;
      });

    isVisible.value = true;
    isMinimized.value = false;
    loadLyricsForTrack(currentTrack.value);
  }

  function playFile(file: FileItemModel, list?: FileItemModel[], device?: DeviceModel) {
    targetDevice.value = device || null;
    const explorerStore = useExplorerStore();
    sourceDirectoryPath.value = explorerStore.currentPath || file.path.replace(/[\\/][^\\/]+$/, "");

    if (list && list.length > 0) {
      playlist.value = [...list];
    } else if (!playlist.value.some((item) => item.path === file.path)) {
      playlist.value = [file];
    }

    const idx = playlist.value.findIndex((item) => item.path === file.path);
    currentIndex.value = idx >= 0 ? idx : 0;
    currentTrack.value = playlist.value[currentIndex.value] || file;

    loadCurrentTrackAndPlay();
  }

  function playTrackAtIndex(idx: number) {
    if (idx < 0 || idx >= playlist.value.length) return;
    currentIndex.value = idx;
    currentTrack.value = playlist.value[idx];
    loadCurrentTrackAndPlay();
  }

  function togglePlay() {
    initAudioElement();
    if (!audioElement) return;

    if (!currentTrack.value) {
      if (playlist.value.length > 0) {
        playTrackAtIndex(0);
      }
      return;
    }

    if (audioElement.paused) {
      audioElement.play().catch(() => {});
    } else {
      audioElement.pause();
    }
  }

  function pause() {
    if (audioElement && !audioElement.paused) {
      audioElement.pause();
    }
  }

  function resume() {
    if (audioElement && audioElement.paused) {
      audioElement.play().catch(() => {});
    }
  }

  function prev() {
    if (playlist.value.length === 0) return;

    // 若当前播放超过 3 秒，先回到曲首
    if (currentTime.value > 3 && audioElement) {
      seek(0);
      return;
    }

    if (loopMode.value === "random" && playlist.value.length > 1) {
      let rand = Math.floor(Math.random() * playlist.value.length);
      if (rand === currentIndex.value) {
        rand = (rand + 1) % playlist.value.length;
      }
      playTrackAtIndex(rand);
      return;
    }

    const prevIdx = currentIndex.value <= 0 ? playlist.value.length - 1 : currentIndex.value - 1;
    playTrackAtIndex(prevIdx);
  }

  function next() {
    if (playlist.value.length === 0) return;

    if (loopMode.value === "random" && playlist.value.length > 1) {
      let rand = Math.floor(Math.random() * playlist.value.length);
      if (rand === currentIndex.value) {
        rand = (rand + 1) % playlist.value.length;
      }
      playTrackAtIndex(rand);
      return;
    }

    const nextIdx = currentIndex.value >= playlist.value.length - 1 ? 0 : currentIndex.value + 1;
    playTrackAtIndex(nextIdx);
  }

  function seek(sec: number) {
    initAudioElement();
    if (!audioElement) return;
    const clamped = Math.max(0, Math.min(sec, duration.value || 0));
    audioElement.currentTime = clamped;
    currentTime.value = clamped;
  }

  function setVolume(val: number) {
    const clamped = Math.max(0, Math.min(val, 1));
    volume.value = clamped;
    if (isMuted.value && clamped > 0) {
      isMuted.value = false;
    }
    localStorage.setItem("lanmesh_audio_volume", clamped.toString());
    if (audioElement) {
      audioElement.volume = isMuted.value ? 0 : clamped;
    }
  }

  function toggleMute() {
    isMuted.value = !isMuted.value;
    if (audioElement) {
      audioElement.volume = isMuted.value ? 0 : volume.value;
    }
  }

  function cycleLoopMode() {
    const modes: AudioLoopMode[] = ["list", "single", "random"];
    const nextIdx = (modes.indexOf(loopMode.value) + 1) % modes.length;
    loopMode.value = modes[nextIdx];
    localStorage.setItem("lanmesh_audio_loop", loopMode.value);
  }

  function setLoopMode(mode: AudioLoopMode) {
    loopMode.value = mode;
    localStorage.setItem("lanmesh_audio_loop", mode);
  }

  function removeFromPlaylist(idx: number) {
    if (idx < 0 || idx >= playlist.value.length) return;
    const isRemovingCurrent = idx === currentIndex.value;
    playlist.value.splice(idx, 1);

    if (playlist.value.length === 0) {
      close();
      return;
    }

    if (isRemovingCurrent) {
      const nextIdx = idx >= playlist.value.length ? 0 : idx;
      playTrackAtIndex(nextIdx);
    } else if (idx < currentIndex.value) {
      currentIndex.value -= 1;
    }
  }

  function clearPlaylist() {
    close();
    playlist.value = [];
  }

  function insertNext(file: FileItemModel, device?: DeviceModel) {
    if (device) targetDevice.value = device;
    if (playlist.value.length === 0) {
      playFile(file, [file], device);
      return;
    }

    const existingIdx = playlist.value.findIndex((item) => item.path === file.path);
    if (existingIdx !== -1) {
      const [existing] = playlist.value.splice(existingIdx, 1);
      const targetPos = existingIdx <= currentIndex.value ? currentIndex.value : currentIndex.value + 1;
      playlist.value.splice(targetPos, 0, existing);
    } else {
      playlist.value.splice(currentIndex.value + 1, 0, file);
    }
  }

  function enqueue(file: FileItemModel, device?: DeviceModel) {
    if (device) targetDevice.value = device;
    if (playlist.value.length === 0) {
      playFile(file, [file], device);
      return;
    }

    if (!playlist.value.some((item) => item.path === file.path)) {
      playlist.value.push(file);
    }
  }

  // 详情抽屉状态管理
  const detailsTrack = ref<FileItemModel | null>(null);
  const isDetailsOpen = ref<boolean>(false);
  const currentLyricsText = ref<string | null>(null);
  const isLoadingLyrics = ref<boolean>(false);

  function openDetails(file: FileItemModel) {
    detailsTrack.value = file;
    isDetailsOpen.value = true;
    loadLyricsForTrack(file);
  }

  function closeDetails() {
    isDetailsOpen.value = false;
  }

  async function loadLyricsForTrack(file: FileItemModel) {
    currentLyricsText.value = null;
    isLoadingLyrics.value = true;

    // 通知 Rust 后台 Worker 提升该曲目在待处理队列中的 VIP 优先级 (优先匹配海报与歌词)
    ApiService.boostMusicEnrichPriority({ path: file.path, hash: file.hash }).catch(() => {});

    try {
      // 1. 如果有同级关联的 .lrc 路径，直接通过流读取
      const candidateLrcPath =
        file.associated_lrc || (file.has_lyrics ? file.path.replace(/\.[^/.\\]+$/, ".lrc") : "");
      if (candidateLrcPath) {
        const explorerStore = useExplorerStore();
        const lrcUrl = explorerStore.getFileStreamUrl(candidateLrcPath, targetDevice.value || undefined);
        const resp = await fetch(lrcUrl);
        if (resp.ok) {
          const text = await resp.text();
          if (text && text.trim()) {
            currentLyricsText.value = text;
            isLoadingLyrics.value = false;
            return;
          }
        }
      }

      // 2. 尝试从公用免鉴权 LRCLIB 检索（多级候选词：歌手+歌名 -> 纯歌名 -> 清洗文件名）
      const queries: string[] = [];
      const metaArtist = file.music_meta?.artist?.trim() || "";
      const metaTitle = file.music_meta?.title?.trim() || "";
      if (metaArtist && metaTitle) {
        queries.push(`${metaArtist} ${metaTitle}`);
      }
      if (metaTitle && !queries.includes(metaTitle)) {
        queries.push(metaTitle);
      }
      const cleanName = file.name
        .replace(/\.[^/.]+$/, "")
        .replace(/^(\d+[\.\s\-_]+)/, "")
        .replace(/[-_—]+/g, " ")
        .trim();
      if (cleanName && !queries.includes(cleanName)) {
        queries.push(cleanName);
      }

      for (const q of queries) {
        const res = await fetch(`https://lrclib.net/api/search?q=${encodeURIComponent(q)}`);
        if (res.ok) {
          const data = await res.json();
          if (Array.isArray(data) && data.length > 0) {
            const syncedItem = data.find((it: any) => it.syncedLyrics && it.syncedLyrics.trim());
            const plainItem = data.find((it: any) => it.plainLyrics && it.plainLyrics.trim());
            const matched = syncedItem?.syncedLyrics || plainItem?.plainLyrics || null;
            if (matched) {
              currentLyricsText.value = matched;
              break;
            }
          }
        }
      }
    } catch (_) {
      // 静默降级
    } finally {
      isLoadingLyrics.value = false;
    }
  }

  function close() {
    if (audioElement) {
      audioElement.pause();
      audioElement.removeAttribute("src");
      audioElement.load();
    }
    isPlaying.value = false;
    isLoading.value = false;
    currentTime.value = 0;
    duration.value = 0;
    currentTrack.value = null;
    currentIndex.value = -1;
    isVisible.value = false;
    isExpanded.value = false;
    isFullScreenOpen.value = false;
    errorMessage.value = null;
  }

  // 全窗沉浸式播放器状态
  const isFullScreenOpen = ref<boolean>(false);

  function openFullScreen() {
    isFullScreenOpen.value = true;
    if (currentTrack.value && !currentLyricsText.value && !isLoadingLyrics.value) {
      loadLyricsForTrack(currentTrack.value);
    }
  }

  function closeFullScreen() {
    isFullScreenOpen.value = false;
  }

  function toggleFullScreen() {
    if (isFullScreenOpen.value) {
      closeFullScreen();
    } else {
      openFullScreen();
    }
  }

  // 歌词整体字号设置 (默认 24px, 预置 [18, 24, 34, 48], 范围 14-90)
  const savedFontSize = parseInt(localStorage.getItem("lanmesh_lyrics_font_size") || "24", 10);
  const lyricsFontSize = ref<number>(isNaN(savedFontSize) ? 24 : Math.min(Math.max(savedFontSize, 14), 90));

  function setLyricsFontSize(size: number) {
    const clamped = Math.min(Math.max(size, 14), 90);
    lyricsFontSize.value = clamped;
    localStorage.setItem("lanmesh_lyrics_font_size", clamped.toString());
  }

  // 同步歌词解析与当前播放行
  const parsedLyrics = computed<LyricLine[]>(() => {
    return parseLrc(currentLyricsText.value || "");
  });

  const currentLyricIndex = computed<number>(() => {
    const lyrics = parsedLyrics.value;
    if (lyrics.length === 0) return -1;
    const time = currentTime.value;
    let idx = -1;
    for (let i = 0; i < lyrics.length; i++) {
      if (lyrics[i].time <= time) {
        idx = i;
      } else {
        break;
      }
    }
    return idx;
  });

  function toggleMinimized() {
    isMinimized.value = !isMinimized.value;
  }

  function toggleExpanded() {
    isExpanded.value = !isExpanded.value;
  }

  const hasTrack = computed(() => currentTrack.value !== null);

  const progressPercent = computed(() => {
    if (!duration.value || duration.value <= 0) return 0;
    return Math.min(100, Math.max(0, (currentTime.value / duration.value) * 100));
  });

  const currentTrackFormat = computed(() => {
    if (!currentTrack.value) return "";
    const ext = currentTrack.value.name.split(".").pop()?.toUpperCase() || "";
    return ext;
  });

  const currentTrackSize = computed(() => {
    if (!currentTrack.value) return "";
    return formatBytes(currentTrack.value.size || 0);
  });

  // --------------------------------------------------------------------------
  // 喜欢/收藏的音乐（本机 SQLite + localStorage 双保险同步，支持本机与远端 NAS）
  // --------------------------------------------------------------------------
  const FAVORITE_TRACKS_CACHE_KEY = "lanmesh_favorite_tracks_v1";
  const getInitialFavorites = (): FavoriteTrackItem[] => {
    try {
      const raw = localStorage.getItem(FAVORITE_TRACKS_CACHE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed)) return parsed;
      }
    } catch (_) {}
    return [];
  };
  const favoriteTracks = ref<FavoriteTrackItem[]>(getInitialFavorites());

  function saveFavoritesCache(list: FavoriteTrackItem[]) {
    try {
      localStorage.setItem(FAVORITE_TRACKS_CACHE_KEY, JSON.stringify(list));
    } catch (_) {}
  }

  async function loadFavorites() {
    const remoteList = await ApiService.fetchFavoriteTracks();
    if (remoteList && Array.isArray(remoteList)) {
      if (remoteList.length > 0 || favoriteTracks.value.length === 0) {
        favoriteTracks.value = remoteList;
        saveFavoritesCache(remoteList);
      } else if (favoriteTracks.value.length > 0) {
        // 将本地缓存补写回 SQLite
        for (const item of favoriteTracks.value) {
          ApiService.upsertFavoriteTrack(item).catch(() => {});
        }
      }
    }
  }

  function makeFavoriteId(file: FileItemModel, dev?: DeviceModel | null): string {
    const devKey = dev
      ? dev.is_local
        ? "local"
        : (dev.mac_address || "").trim().toUpperCase() || dev.id || dev.ip
      : "local";
    return `${devKey}::${file.path}`;
  }

  function isTrackFavorited(file?: FileItemModel | null, dev?: DeviceModel | null): boolean {
    const targetFile = file || currentTrack.value;
    if (!targetFile) return false;
    const targetDev = dev !== undefined ? dev : targetDevice.value;
    const id = makeFavoriteId(targetFile, targetDev);
    const normMac = (targetDev?.mac_address || "").trim().toUpperCase();
    return favoriteTracks.value.some(
      (it) =>
        it.id === id ||
        (it.file_path === targetFile.path &&
          ((normMac && (it.device_mac || "").toUpperCase() === normMac) ||
            (targetFile.hash ? it.file_hash === targetFile.hash : true)))
    );
  }

  async function toggleFavorite(file?: FileItemModel | null, dev?: DeviceModel | null): Promise<boolean> {
    const targetFile = file || currentTrack.value;
    if (!targetFile) return false;
    const deviceStore = useDeviceStore();
    const resolvedDev = dev !== undefined ? dev : targetDevice.value || deviceStore.selectedDevice;
    const id = makeFavoriteId(targetFile, resolvedDev);
    const normMac = (resolvedDev?.mac_address || "").trim().toUpperCase();

    const existingIdx = favoriteTracks.value.findIndex(
      (it) =>
        it.id === id ||
        (it.file_path === targetFile.path &&
          ((normMac && (it.device_mac || "").toUpperCase() === normMac) ||
            (targetFile.hash ? it.file_hash === targetFile.hash : true)))
    );

    if (existingIdx !== -1) {
      const removed = favoriteTracks.value[existingIdx];
      favoriteTracks.value.splice(existingIdx, 1);
      saveFavoritesCache(favoriteTracks.value);
      await ApiService.removeFavoriteTrack(removed.id);
      return false;
    } else {
      const record: FavoriteTrackItem = {
        id,
        device_id: resolvedDev?.id || "local",
        device_mac: normMac,
        device_name: resolvedDev?.remark || resolvedDev?.name || t("device.localShort"),
        device_ip: resolvedDev?.ip || "127.0.0.1",
        device_port: resolvedDev?.port || 4545,
        device_endpoint: resolvedDev?.endpoint || ApiService.getBaseUrl(),
        is_local: resolvedDev ? !!resolvedDev.is_local : true,
        file_path: targetFile.path,
        file_name: targetFile.name,
        file_size: targetFile.size || 0,
        mime_type: targetFile.mime_type || "audio/mpeg",
        file_hash: targetFile.hash || "",
        thumbnail_url: targetFile.thumbnail_url,
        title: targetFile.music_meta?.title || "",
        artist: targetFile.music_meta?.artist || "",
        album: targetFile.music_meta?.album || "",
        duration: targetFile.music_meta?.duration,
        format: targetFile.music_meta?.format,
        bitrate: targetFile.music_meta?.bitrate,
        associated_lrc: targetFile.associated_lrc,
        has_lyrics: !!targetFile.has_lyrics || !!targetFile.associated_lrc,
        created_at: Date.now(),
      };
      favoriteTracks.value.unshift(record);
      saveFavoritesCache(favoriteTracks.value);
      await ApiService.upsertFavoriteTrack(record);
      return true;
    }
  }

  function favoriteItemToFileModel(fav: FavoriteTrackItem): FileItemModel {
    return {
      id: fav.id,
      name: fav.file_name,
      path: fav.file_path,
      size: fav.file_size,
      mime_type: fav.mime_type,
      hash: fav.file_hash,
      modified_at: fav.created_at,
      thumbnail_url: fav.thumbnail_url,
      associated_lrc: fav.associated_lrc,
      has_lyrics: !!fav.associated_lrc,
      music_meta: {
        title: fav.title,
        artist: fav.artist,
        album: fav.album,
        duration: fav.duration,
        format: fav.format,
        bitrate: fav.bitrate,
        has_lyrics: !!fav.associated_lrc,
        associated_lrc: fav.associated_lrc,
      },
    };
  }

  function resolveDeviceForFavorite(fav: FavoriteTrackItem): DeviceModel {
    const deviceStore = useDeviceStore();
    if (fav.is_local) {
      return deviceStore.localDevice;
    } else {
      const favMac = (fav.device_mac || "").trim().toUpperCase();
      // 优先通过物理网卡 MAC 地址匹配对端设备（即使对端 DHCP IP 变更也能精准路由），其次匹配 node_id 或 endpoint
      const matched = deviceStore.allDevices.find(
        (d: DeviceModel) =>
          (favMac && (d.mac_address || "").trim().toUpperCase() === favMac) ||
          d.id === fav.device_id ||
          (fav.device_endpoint && d.endpoint === fav.device_endpoint)
      );
      if (matched) return matched;
    }
    const fallbackEndpoint =
      fav.device_endpoint ||
      (fav.device_ip && fav.device_port ? `http://${fav.device_ip}:${fav.device_port}` : ApiService.getBaseUrl());
    return {
      id: fav.device_id || "local",
      name: fav.device_name || t("device.localShort"),
      ip: fav.device_ip || "127.0.0.1",
      port: fav.device_port || 4545,
      mac_address: fav.device_mac || "",
      is_local: fav.is_local,
      is_online: true,
      endpoint: fallbackEndpoint,
    };
  }

  function playFavoriteTrack(fav: FavoriteTrackItem) {
    const fileModel = favoriteItemToFileModel(fav);
    const allModels = favoriteTracks.value.map(favoriteItemToFileModel);
    const dev = resolveDeviceForFavorite(fav);
    playFile(fileModel, allModels, dev);
  }

  function playAllFavorites() {
    if (favoriteTracks.value.length === 0) return;
    playFavoriteTrack(favoriteTracks.value[0]);
  }

  // 启动时异步拉取一次收藏列表
  setTimeout(() => {
    loadFavorites().catch(() => {});
  }, 600);

  return {
    currentTrack,
    targetDevice,
    sourceDirectoryPath,
    playlist,
    currentIndex,
    isPlaying,
    isLoading,
    currentTime,
    duration,
    volume,
    isMuted,
    loopMode,
    isVisible,
    isMinimized,
    isExpanded,
    errorMessage,
    hasTrack,
    progressPercent,
    currentTrackFormat,
    currentTrackSize,
    detailsTrack,
    isDetailsOpen,
    currentLyricsText,
    isLoadingLyrics,
    parsedLyrics,
    currentLyricIndex,
    lyricsFontSize,
    setLyricsFontSize,
    isFullScreenOpen,
    openFullScreen,
    closeFullScreen,
    toggleFullScreen,
    openDetails,
    closeDetails,
    loadLyricsForTrack,
    favoriteTracks,
    loadFavorites,
    isTrackFavorited,
    toggleFavorite,
    favoriteItemToFileModel,
    resolveDeviceForFavorite,
    playFavoriteTrack,
    playAllFavorites,
    insertNext,
    enqueue,
    playFile,
    playTrackAtIndex,
    togglePlay,
    pause,
    resume,
    prev,
    next,
    seek,
    setVolume,
    toggleMute,
    cycleLoopMode,
    setLoopMode,
    removeFromPlaylist,
    clearPlaylist,
    close,
    toggleMinimized,
    toggleExpanded,
  };
});

if (import.meta.hot) {
  import.meta.hot.accept(acceptHMRUpdate(useAudioStore, import.meta.hot));
}
