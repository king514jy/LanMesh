import { defineStore } from "pinia";
import { ref, computed } from "vue";
import { ApiService } from "../services/api";
import { t } from "../i18n";
import type { SystemSettings, StorageStatsModel, StoragePreflightModel, StorageMigrateResultModel, AuxToolItem } from "../types";
import { currentLocale, languagePreference, setLanguagePreference } from "../i18n";

export const useSystemStore = defineStore("system", () => {
  const port = ref<number>(16850);
  const inboxDir = ref<string>("");
  const defaultInboxDir = ref<string>("");
  const downloadDir = ref<string>("");
  const autostart = ref<boolean>(true);
  const closeAction = ref<"tray" | "ask" | "exit">("tray");
  const trayClickAction = ref<"mini" | "main">("main");
  const dragSensingEnabled = ref<boolean>(true);
  const screenshotHotkey = ref<string>("Ctrl+Alt+A");
  const miniWindowHotkey = ref<string>("Ctrl+`");
  const enableCompute = ref<boolean>(false);
  const hardwareGpu = ref<string>("");
  const hardwareSummary = ref<string>("");
  const canComputeAssist = ref<boolean>(true);
  const computeAssistMode = ref<"local" | "cloud" | "none">("local");
  const computeAssistReason = ref<string>("");
  const hasExternalAi = ref<boolean>(false);
  const isLoaded = ref<boolean>(false);
  const appVersion = ref<string>("1.0.8");

  // 数据存储与磁盘占用统计
  const storageStats = ref<StorageStatsModel | null>(null);
  const isFetchingStorageStats = ref<boolean>(false);

  async function fetchStorageStats(): Promise<StorageStatsModel | null> {
    isFetchingStorageStats.value = true;
    try {
      const stats = await ApiService.getStorageStats();
      if (stats) {
        storageStats.value = stats;
      }
      return stats;
    } finally {
      isFetchingStorageStats.value = false;
    }
  }

  async function preflightStorage(targetDir: string): Promise<StoragePreflightModel | null> {
    return await ApiService.preflightStorageMigration(targetDir);
  }

  async function migrateStorage(targetDir: string, cleanupSource: boolean = true): Promise<StorageMigrateResultModel> {
    const res = await ApiService.executeStorageMigration(targetDir, cleanupSource);
    if (res.success) {
      if (storageStats.value) {
        storageStats.value.current_data_dir = res.new_data_dir || targetDir;
      }
      // 延迟 1.5 秒等后台优雅重启完毕后，重新刷新完整物理存储信息
      setTimeout(() => {
        fetchStorageStats();
      }, 1500);
    }
    return res;
  }

  // 音乐与媒体偏好设置
  const musicAutoDetect = ref<boolean>(localStorage.getItem("lanmesh_music_auto_detect") !== "false");
  const albumAutoDetect = ref<boolean>(localStorage.getItem("lanmesh_album_auto_detect") !== "false");
  const videoAutoDetect = ref<boolean>(localStorage.getItem("lanmesh_video_auto_detect") !== "false");
  const musicClickAction = ref<"play" | "details">((localStorage.getItem("lanmesh_music_click_action") as any) || "play");
  const musicOnlineCover = ref<boolean>(localStorage.getItem("lanmesh_music_online_cover") !== "false");
  const musicOnlineLyrics = ref<boolean>(localStorage.getItem("lanmesh_music_online_lyrics") !== "false");

  // TMDB 影视海报配置
  const tmdbApiKey = ref<string>("");
  const tmdbBaseUrl = ref<string>("");
  const hasTmdbKey = ref<boolean>(false);

  // Windows 防火墙状态自检与提权放行
  const firewallStatus = ref<{
    checked: boolean;
    isWindows: boolean;
    allowed: boolean;
    hasPrivate: boolean;
    hasPublic: boolean;
    reason: string;
  }>({
    checked: false,
    isWindows: false,
    allowed: true,
    hasPrivate: true,
    hasPublic: true,
    reason: "",
  });

  async function checkFirewallStatus(customEndpoint?: string) {
    try {
      const res = await ApiService.getFirewallStatus(customEndpoint);
      if (res) {
        firewallStatus.value = {
          checked: true,
          isWindows: res.is_windows,
          allowed: res.allowed,
          hasPrivate: res.has_private,
          hasPublic: res.has_public,
          reason: res.reason,
        };
      }
    } catch (_) {}
  }

  async function authorizeFirewall(customEndpoint?: string): Promise<boolean> {
    try {
      const res = await ApiService.authorizeFirewall(customEndpoint);
      if (res) {
        firewallStatus.value = {
          checked: true,
          isWindows: res.is_windows,
          allowed: res.allowed,
          hasPrivate: res.has_private,
          hasPublic: res.has_public,
          reason: res.reason,
        };
        return res.allowed;
      }
    } catch (_) {}
    return false;
  }

  async function fetchTmdbConfig(customEndpoint?: string) {
    try {
      const cfg = await ApiService.getTmdbConfig(customEndpoint);
      if (cfg) {
        tmdbApiKey.value = cfg.api_key || "";
        tmdbBaseUrl.value = cfg.base_url || "";
        hasTmdbKey.value = !!cfg.has_key;
      }
    } catch (_) {}
  }

  async function saveTmdbConfig(apiKey: string, baseUrl?: string, customEndpoint?: string): Promise<boolean> {
    const ok = await ApiService.setTmdbConfig({ api_key: apiKey, base_url: baseUrl }, customEndpoint);
    if (ok) {
      tmdbApiKey.value = apiKey;
      if (baseUrl !== undefined) tmdbBaseUrl.value = baseUrl;
      hasTmdbKey.value = !!apiKey.trim();
    }
    return ok;
  }

  function setMusicAutoDetect(val: boolean) {
    musicAutoDetect.value = val;
    localStorage.setItem("lanmesh_music_auto_detect", val.toString());
  }

  function setAlbumAutoDetect(val: boolean) {
    albumAutoDetect.value = val;
    localStorage.setItem("lanmesh_album_auto_detect", val.toString());
  }

  function setVideoAutoDetect(val: boolean) {
    videoAutoDetect.value = val;
    localStorage.setItem("lanmesh_video_auto_detect", val.toString());
  }

  function setMusicClickAction(val: "play" | "details") {
    musicClickAction.value = val;
    localStorage.setItem("lanmesh_music_click_action", val);
  }

  function setMusicOnlineCover(val: boolean) {
    musicOnlineCover.value = val;
    localStorage.setItem("lanmesh_music_online_cover", val.toString());
  }

  function setMusicOnlineLyrics(val: boolean) {
    musicOnlineLyrics.value = val;
    localStorage.setItem("lanmesh_music_online_lyrics", val.toString());
  }

  const isCustomInbox = computed(() => {
    if (!inboxDir.value || !defaultInboxDir.value) return false;
    return (
      inboxDir.value.trim().replace(/\\/g, "/") !==
      defaultInboxDir.value.trim().replace(/\\/g, "/")
    );
  });

  async function fetchConfig(customEndpoint?: string) {
    try {
      const data = await ApiService.fetchSystemSettings(customEndpoint);
      if (data) {
        port.value = data.port || port.value;
        inboxDir.value = data.inbox_dir || "";
        defaultInboxDir.value = data.default_inbox_dir || data.inbox_dir || "";
        downloadDir.value = data.download_dir || data.inbox_dir || "";
        autostart.value = data.autostart !== undefined ? !!data.autostart : true;
        closeAction.value = data.close_action || "tray";
        trayClickAction.value = data.tray_click_action || "main";
        if (data.drag_sensing_enabled !== undefined) {
          dragSensingEnabled.value = !!data.drag_sensing_enabled;
        }
        if (data.mini_window_hotkey !== undefined) {
          miniWindowHotkey.value = data.mini_window_hotkey;
        }
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          await invoke("set_tray_click_action", { action: trayClickAction.value });
          await invoke("set_drag_sensing_enabled", { enabled: dragSensingEnabled.value });
          await invoke("set_autostart_enabled", { enabled: autostart.value });
          await invoke("set_mini_window_hotkey", { hotkey: miniWindowHotkey.value });
        } catch (_) {}
        if (data.screenshot_hotkey) {
          screenshotHotkey.value = data.screenshot_hotkey;
        }
        if (data.enable_compute !== undefined) {
          enableCompute.value = !!data.enable_compute;
        }
        if (data.hardware_gpu) {
          hardwareGpu.value = data.hardware_gpu;
        } else {
          hardwareGpu.value = "";
        }
        if (data.can_compute_assist !== undefined) {
          canComputeAssist.value = !!data.can_compute_assist;
        }
        if (data.compute_assist_mode) {
          computeAssistMode.value = data.compute_assist_mode as any;
        }
        if (data.compute_assist_reason) {
          computeAssistReason.value = data.compute_assist_reason;
        }
        if (data.has_external_ai !== undefined) {
          hasExternalAi.value = !!data.has_external_ai;
        }
        if (data.hardware_summary) {
          hardwareSummary.value = data.hardware_summary;
        }
        if (data.version) {
          appVersion.value = data.version;
        }
        try {
          const { getVersion } = await import("@tauri-apps/api/app");
          const v = await getVersion();
          if (v) appVersion.value = v;
        } catch (_) {}
        isLoaded.value = true;
      }
      // 启动时与刷新配置时后台静默自检 Windows 防火墙入站放行状态，绝不阻塞主配置加载
      void checkFirewallStatus(customEndpoint);
    } catch (e) {
      console.warn("[SystemStore] fetchConfig failed:", e);
    }
  }

  async function updateConfig(
    settings: Partial<SystemSettings>,
    customEndpoint?: string
  ): Promise<boolean> {
    const ok = await ApiService.updateSystemSettings(settings, customEndpoint);
    if (ok) {
      if (settings.inbox_dir !== undefined) inboxDir.value = settings.inbox_dir;
      if (settings.autostart !== undefined) {
        autostart.value = settings.autostart;
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          await invoke("set_autostart_enabled", { enabled: settings.autostart });
        } catch (_) {}
      }
      if (settings.close_action !== undefined) closeAction.value = settings.close_action;
      if (settings.tray_click_action !== undefined) {
        trayClickAction.value = settings.tray_click_action;
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          await invoke("set_tray_click_action", { action: settings.tray_click_action });
        } catch (_) {}
      }
      if (settings.screenshot_hotkey !== undefined) screenshotHotkey.value = settings.screenshot_hotkey;
      if (settings.mini_window_hotkey !== undefined) miniWindowHotkey.value = settings.mini_window_hotkey;
      if (settings.enable_compute !== undefined) enableCompute.value = settings.enable_compute;
      if (settings.drag_sensing_enabled !== undefined) {
        dragSensingEnabled.value = settings.drag_sensing_enabled;
        try {
          const { invoke } = await import("@tauri-apps/api/core");
          await invoke("set_drag_sensing_enabled", { enabled: settings.drag_sensing_enabled });
        } catch (_) {}
      }
    }
    return ok;
  }

  async function setDragSensingEnabled(val: boolean, customEndpoint?: string): Promise<boolean> {
    return await updateConfig({ drag_sensing_enabled: val }, customEndpoint);
  }

  async function setEnableCompute(val: boolean, customEndpoint?: string): Promise<boolean> {
    return await updateConfig({ enable_compute: val }, customEndpoint);
  }

  async function triggerScreenshot(customEndpoint?: string): Promise<boolean> {
    return await ApiService.triggerScreenshot(customEndpoint);
  }

  async function updateScreenshotHotkey(hotkey: string, customEndpoint?: string): Promise<boolean> {
    return await updateConfig({ screenshot_hotkey: hotkey }, customEndpoint);
  }

  async function updateMiniWindowHotkey(hotkey: string, customEndpoint?: string): Promise<boolean> {
    let finalHotkey = hotkey.trim();
    if (typeof window !== "undefined" && (window as any).__TAURI_INTERNALS__) {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        finalHotkey = await invoke<string>("set_mini_window_hotkey", { hotkey: finalHotkey });
      } catch (e) {
        console.warn("[SystemStore] set_mini_window_hotkey failed:", e);
        return false;
      }
    }
    const ok = await updateConfig({ mini_window_hotkey: finalHotkey }, customEndpoint);
    if (ok) {
      miniWindowHotkey.value = finalHotkey;
    }
    return ok;
  }

  async function openInExplorer(path: string): Promise<boolean> {
    if (!path) return false;
    try {
      const ok = await ApiService.openFileInExplorer(path);
      if (ok) return true;
    } catch (_) {}

    try {
      const { openPath } = await import("@tauri-apps/plugin-opener");
      await openPath(path);
      return true;
    } catch (_) {
      return false;
    }
  }

  async function checkUpdate(): Promise<{ hasUpdate: boolean; latestVersion?: string; message?: string }> {
    // 暂未配置远端更新服务器，返回当前最新状态且不发起请求
    return {
      hasUpdate: false,
      latestVersion: appVersion.value,
      message: t("settings.checkUpdateLatest"),
    };
  }

  // 辅助工具（mpv 专业播放器 / 完整版 ffmpeg / 人脸识别组件）
  const rawAuxTools = ref<AuxToolItem[]>([]);
  const isLoadingAuxTools = ref<boolean>(false);
  let auxToolsPollTimer: ReturnType<typeof setTimeout> | null = null;

  function localizeAuxTool(tool: AuxToolItem): AuxToolItem {
    // 依赖 currentLocale 以确保切换语言时 computed 响应式重算
    void currentLocale.value;
    let name = tool.name;
    let description = tool.description;
    if (tool.id === "mpv" || tool.id === "face_models") {
      name = t(`stores.system.auxTools.${tool.id}.name`);
      description = t(`stores.system.auxTools.${tool.id}.description`);
    }
    let sizeHint = tool.size_hint || "";
    if (sizeHint.startsWith("约 ")) {
      sizeHint = t("stores.system.auxTools.approxSize", { size: sizeHint.slice(2).trim() });
    } else if (sizeHint.startsWith("~")) {
      sizeHint = t("stores.system.auxTools.approxSize", { size: sizeHint.slice(1).trim() });
    }
    return {
      ...tool,
      name,
      description,
      size_hint: sizeHint,
    };
  }

  const auxTools = computed<AuxToolItem[]>(() => rawAuxTools.value.map(localizeAuxTool));

  function scheduleAuxToolsPolling() {
    if (auxToolsPollTimer) {
      clearTimeout(auxToolsPollTimer);
      auxToolsPollTimer = null;
    }
    const hasActive = rawAuxTools.value.some(
      (t) => t.state === "downloading" || t.state === "extracting"
    );
    if (hasActive) {
      auxToolsPollTimer = setTimeout(() => {
        fetchAuxTools();
      }, 600);
    }
  }

  async function fetchAuxTools(): Promise<AuxToolItem[]> {
    isLoadingAuxTools.value = rawAuxTools.value.length === 0;
    try {
      const items = await ApiService.getAuxToolsStatus();
      if (items.length > 0) {
        rawAuxTools.value = items;
      }
      scheduleAuxToolsPolling();
      return auxTools.value;
    } finally {
      isLoadingAuxTools.value = false;
    }
  }

  async function downloadAuxTool(
    id: string,
    customUrl?: string
  ): Promise<{ success: boolean; message?: string }> {
    const res = await ApiService.startAuxToolDownload(id, customUrl);
    if (res.items.length > 0) {
      rawAuxTools.value = res.items;
    } else if (res.success) {
      await fetchAuxTools();
    }
    scheduleAuxToolsPolling();
    return { success: res.success, message: res.message };
  }

  async function cancelAuxToolDownload(id: string): Promise<void> {
    const items = await ApiService.cancelAuxToolDownload(id);
    if (items.length > 0) {
      rawAuxTools.value = items;
    } else {
      await fetchAuxTools();
    }
    scheduleAuxToolsPolling();
  }

  async function uninstallAuxTool(id: string): Promise<{ success: boolean; message?: string }> {
    const res = await ApiService.uninstallAuxTool(id);
    if (res.items.length > 0) {
      rawAuxTools.value = res.items;
    } else if (res.success) {
      await fetchAuxTools();
    }
    return { success: res.success, message: res.message };
  }

  async function importAuxTool(
    id: string,
    archivePath: string
  ): Promise<{ success: boolean; message?: string }> {
    const res = await ApiService.importAuxTool(id, archivePath);
    if (res.items.length > 0) {
      rawAuxTools.value = res.items;
    } else if (res.success) {
      await fetchAuxTools();
    }
    scheduleAuxToolsPolling();
    return { success: res.success, message: res.message };
  }

  return {
    port,
    inboxDir,
    defaultInboxDir,
    downloadDir,
    autostart,
    closeAction,
    trayClickAction,
    dragSensingEnabled,
    setDragSensingEnabled,
    screenshotHotkey,
    miniWindowHotkey,
    enableCompute,
    hardwareGpu,
    hardwareSummary,
    canComputeAssist,
    computeAssistMode,
    computeAssistReason,
    hasExternalAi,
    setEnableCompute,
    isLoaded,
    appVersion,
    checkUpdate,
    isCustomInbox,
    musicAutoDetect,
    albumAutoDetect,
    videoAutoDetect,
    musicClickAction,
    musicOnlineCover,
    musicOnlineLyrics,
    tmdbApiKey,
    tmdbBaseUrl,
    hasTmdbKey,
    fetchTmdbConfig,
    saveTmdbConfig,
    currentLocale,
    languagePreference,
    setLanguagePreference,
    setMusicAutoDetect,
    setAlbumAutoDetect,
    setVideoAutoDetect,
    setMusicClickAction,
    setMusicOnlineCover,
    setMusicOnlineLyrics,
    fetchConfig,
    updateConfig,
    triggerScreenshot,
    updateScreenshotHotkey,
    updateMiniWindowHotkey,
    openInExplorer,
    firewallStatus,
    checkFirewallStatus,
    authorizeFirewall,
    storageStats,
    isFetchingStorageStats,
    fetchStorageStats,
    preflightStorage,
    migrateStorage,
    auxTools,
    isLoadingAuxTools,
    fetchAuxTools,
    downloadAuxTool,
    cancelAuxToolDownload,
    uninstallAuxTool,
    importAuxTool,
  };
});
