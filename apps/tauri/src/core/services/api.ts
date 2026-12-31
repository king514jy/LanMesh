import axios from "axios";
import { t } from "../i18n";
import type {
  BrowseResultModel,
  DeviceModel,
  ShareFolderModel,
  ActiveTaskInfo,
  ActiveTasksSnapshot,
  SystemSettings,
  AiProviderConfig,
  AiSlotBinding,
  AiModelItem,
  AiProviderTestRequest,
  AiProviderTestResponse,
  SystemHardwareInfo,
  AiModelDeployResponse,
  KbOverviewDto,
  KbCardsPageResponse,
  StorageMigrateResultModel,
  InspectedPathItem,
  InspectPathsResponse,
  AuxToolItem,
  QuickIndexConfig,
  QuickIndexStatusResponse,
  GlobalSearchResponse,
} from "../types";

export class ApiService {
  private static defaultPort = 4545;
  private static baseUrl = `http://127.0.0.1:${ApiService.defaultPort}`;

  public static async init(): Promise<number> {
    if (typeof window !== "undefined" && (window as any).__TAURI_INTERNALS__) {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        const port = await invoke<number>("get_daemon_port");
        if (port && port > 0) {
          this.setPort(port);
          return port;
        }
      } catch (e) {
        console.warn("[ApiService] Tauri get_daemon_port failed:", e);
      }
      return this.defaultPort;
    }

    if (typeof window !== "undefined" && window.location.protocol.startsWith("http")) {
      if (window.location.port === "5173") {
        const devHost = window.location.hostname || "127.0.0.1";
        this.setBaseUrl(`http://${devHost}:16850`, 16850);
        return this.defaultPort;
      }
      const parsedPort =
        Number(window.location.port) ||
        (window.location.protocol === "https:" ? 443 : 80);
      this.setBaseUrl(window.location.origin, parsedPort);
      return this.defaultPort;
    }

    return this.defaultPort;
  }

  public static getPort(): number {
    return this.defaultPort;
  }

  public static getBaseUrl(): string {
    return this.baseUrl;
  }

  public static setBaseUrl(url: string, port?: number) {
    this.baseUrl = url.replace(/\/+$/, "");
    if (port && port > 0) {
      this.defaultPort = port;
    }
  }

  public static setPort(port: number) {
    this.defaultPort = port;
    this.baseUrl = `http://127.0.0.1:${port}`;
  }

  // 1. 本机与节点状态
  public static async fetchStatus(customBaseUrl?: string): Promise<any> {
    const url = `${customBaseUrl || this.baseUrl}/api/v1/status`;
    const res = await axios.get(url, { timeout: 3000 });
    return res.data?.data;
  }

  public static async fetchNodeInfo(customBaseUrl?: string): Promise<any> {
    try {
      const url = `${customBaseUrl || this.baseUrl}/api/v1/node`;
      const res = await axios.get(url, { timeout: 3000 });
      return res.data?.data;
    } catch (_) {
      return null;
    }
  }

  public static async fetchSystemConfigRaw(customBaseUrl?: string): Promise<any> {
    try {
      const url = `${customBaseUrl || this.baseUrl}/api/v1/system/config`;
      const res = await axios.get(url, { timeout: 3000 });
      return res.data?.data;
    } catch (_) {
      return null;
    }
  }

  public static async fetchPeers(): Promise<DeviceModel[]> {
    try {
      const [peersRes, remarksRes] = await Promise.all([
        axios.get(`${this.baseUrl}/api/v1/peers`, { timeout: 4000 }),
        axios.get(`${this.baseUrl}/api/v1/peers/remarks`, { timeout: 4000 }).catch(() => ({ data: { data: {} } })),
      ]);

      const remarks: Record<string, string> = remarksRes.data?.data || {};

      if (peersRes.data?.success && Array.isArray(peersRes.data?.data)) {
        return peersRes.data.data.map((p: any) => {
          const peerId = p.node_id || p.id;
          let peerIp = p.ip;
          if (!peerIp || peerIp === "127.0.0.1" || peerIp === "0.0.0.0" || peerIp.startsWith("127.")) {
            if (Array.isArray(p.candidate_ips)) {
              const cand = p.candidate_ips.find(
                (cip: string) => cip && !cip.startsWith("127.") && !cip.includes(":")
              );
              if (cand) peerIp = cand;
            }
          }
          return {
            id: peerId,
            name: p.name || t("api.peerFallback"),
            remark: remarks[peerId] || p.remark || "",
            ip: peerIp || p.ip || "127.0.0.1",
            port: p.port,
            mac_address: p.mac_address || "",
            is_local: false,
            is_online: Date.now() - (p.last_seen_unix_ms || 0) < 120000,
            last_seen_unix_ms: p.last_seen_unix_ms,
            endpoint: `http://${peerIp || p.ip}:${p.port}`,
            shared_count: p.shared_dirs?.length || 0,
            os_type: p.os_type || "unknown",
          };
        });
      }
    } catch (_) {}
    return [];
  }

  public static async connectPeer(ip: string, port?: number): Promise<boolean> {
    const res = await axios.post(
      `${this.baseUrl}/api/v1/peers/connect`,
      { ip, port },
      { timeout: 5000 }
    );
    return res.data?.success === true;
  }

  public static async setPeerRemark(peerId: string, remark: string, customBaseUrl?: string): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.post(`${endpoint}/api/v1/peers/remark`, {
      peer_id: peerId,
      remark,
    });
    return res.data?.success === true;
  }

  public static async removePeer(peerId: string, customBaseUrl?: string): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.delete(`${endpoint}/api/v1/peers/${peerId}`);
    return res.data?.success === true;
  }

  public static async renameLocalNode(name: string, customBaseUrl?: string): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.post(`${endpoint}/api/v1/system/config`, {
      node_name: name,
      restart: false,
    });
    return res.data?.success === true;
  }

  // 2. 共享目录与物理文件浏览（Rust 单一事实来源）
  public static async fetchShares(customBaseUrl?: string): Promise<ShareFolderModel[]> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.get(`${endpoint}/api/v1/files/shares`, { timeout: 3500 });
    if (res.data?.success && Array.isArray(res.data?.data)) {
      return res.data.data;
    }
    return [];
  }

  public static async addShareWithDetail(
    path: string,
    customBaseUrl?: string,
    isShared = true
  ): Promise<{ success: boolean; message?: string }> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(`${endpoint}/api/v1/files/shares`, {
        path,
        is_shared: isShared,
      });
      return {
        success: res.data?.success === true,
        message: res.data?.message,
      };
    } catch (err: any) {
      return {
        success: false,
        message: err?.response?.data?.message || err?.message,
      };
    }
  }

  public static async addShare(
    path: string,
    customBaseUrl?: string,
    isShared = true
  ): Promise<boolean> {
    const res = await this.addShareWithDetail(path, customBaseUrl, isShared);
    return res.success;
  }

  public static async updateShareVisibility(
    path: string,
    isShared: boolean,
    customBaseUrl?: string
  ): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.post(`${endpoint}/api/v1/files/shares/visibility`, {
      path,
      is_shared: isShared,
    });
    return res.data?.success === true;
  }

  public static async fetchLocalDrives(customBaseUrl?: string): Promise<import("../types").LocalDriveModel[]> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.get(`${endpoint}/api/v1/local/drives`, { timeout: 3500 });
    if (res.data?.success && Array.isArray(res.data?.data)) {
      return res.data.data;
    }
    return [];
  }

  public static async removeShare(
    path: string,
    customBaseUrl?: string,
    purgeData = false
  ): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.delete(`${endpoint}/api/v1/files/shares`, {
      data: { path, purge_data: purgeData },
    });
    return res.data?.success === true;
  }

  public static async updateSharePermissions(
    path: string,
    isWritable: boolean,
    writeMode = "all",
    allowedMacs: string[] = [],
    customBaseUrl?: string
  ): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.post(`${endpoint}/api/v1/files/shares/permissions`, {
      path,
      is_writable: isWritable,
      write_mode: writeMode,
      allowed_macs: allowedMacs,
    });
    return res.data?.success === true;
  }

  public static async browseDirectory(
    directory?: string,
    customBaseUrl?: string,
    limit = 500,
    offset = 0
  ): Promise<BrowseResultModel | null> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.post(
      `${endpoint}/api/v1/files/browse`,
      {
        directory,
        include_files: true,
        limit,
        offset,
      },
      { timeout: 30000 }
    );
    if (res.data?.success && res.data?.data) {
      const data = res.data.data;
      return {
        current_path: data.current_path || directory || "",
        is_share_root: data.is_share_root ?? false,
        parent_path: data.parent_path ?? null,
        is_writable: data.is_writable ?? true,
        subdirectories: (data.subdirectories || []).map((sub: any) => ({
          name: sub.name,
          path: sub.path,
          item_count: sub.item_count || 0,
          modified_at: sub.modified_at || 0,
        })),
        files: (data.files || []).map((f: any) => {
          let thumb: string | undefined = undefined;
          const rawThumb = f.thumbnail_url || f.thumbnail_file;
          if (rawThumb && typeof rawThumb === "string") {
            if (rawThumb.startsWith("http://") || rawThumb.startsWith("https://")) {
              thumb = rawThumb;
            } else {
              thumb = `${endpoint}${rawThumb.startsWith("/") ? "" : "/"}${rawThumb}`;
            }
          } else if (
            (f.mime_type?.startsWith("image/") || f.mime_type?.startsWith("video/")) &&
            (f.hash || f.file_hash)
          ) {
            thumb = `${endpoint}/api/v1/files/${f.hash || f.file_hash}/thumbnail`;
          }

          return {
            id: f.id || f.hash || f.file_hash || f.path || f.file_path,
            name: f.name || f.file_name,
            path: f.path || f.file_path,
            size: f.size ?? f.file_size ?? 0,
            mime_type: f.mime_type || "application/octet-stream",
            hash: f.hash || f.file_hash || "",
            modified_at: f.modified_at || 0,
            thumbnail_url: thumb,
            is_writable: data.is_writable ?? true,
          };
        }),
        total_files: data.total_files || (data.files || []).length,
        has_more: data.has_more,
        music_summary: data.music_summary,
        index_status: data.index_status,
        managed_root: data.managed_root,
      };
    }
    return null;
  }

  public static async deleteFile(filePath: string, customBaseUrl?: string): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.post(`${endpoint}/api/v1/files/delete`, {
      file_path: filePath,
    });
    return res.data?.success === true;
  }

  // 3. 后台任务感知
  public static async fetchActiveTask(customBaseUrl?: string): Promise<ActiveTaskInfo | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/tasks/active`, { timeout: 1500 });
      if (res.data?.success && res.data?.data) {
        return res.data.data as ActiveTaskInfo;
      }
    } catch (_) {}
    return null;
  }

  public static async fetchTasksSnapshot(
    customBaseUrl?: string
  ): Promise<ActiveTasksSnapshot | undefined> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/tasks/snapshot`, { timeout: 1800 });
      if (res.data?.success && res.data?.data) {
        const d = res.data.data;
        return {
          foreground: d.foreground || null,
          background: Array.isArray(d.background) ? d.background : [],
          indexed_files_count: typeof d.indexed_files_count === "number" ? d.indexed_files_count : 0,
        };
      }
      return { foreground: null, background: [], indexed_files_count: 0 };
    } catch (_) {
      return undefined;
    }
  }

  // 4. 系统设置与收件箱
  public static async fetchSystemSettings(customBaseUrl?: string): Promise<SystemSettings | null> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.get(`${endpoint}/api/v1/system/config`, { timeout: 3500 });
      if (res.data?.success && res.data?.data) {
        const d = res.data.data;
        return {
          port: d.current_port,
          inbox_dir: d.inbox_dir || "",
          default_inbox_dir: d.default_inbox_dir || d.inbox_dir || "",
          download_dir: d.download_dir || d.inbox_dir || "",
          autostart: d.autostart !== undefined ? !!d.autostart : true,
          close_action: "tray",
          screenshot_hotkey: d.screenshot_hotkey || "Ctrl+Alt+A",
          mini_window_hotkey: typeof d.mini_window_hotkey === "string" ? d.mini_window_hotkey : "Ctrl+`",
        };
      }
    } catch (err) {
      console.warn(`[ApiService] fetchSystemSettings failed on ${endpoint}:`, err);
    }
    return null;
  }

  public static async updateSystemSettings(
    settings: Partial<SystemSettings>,
    customBaseUrl?: string
  ): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(`${endpoint}/api/v1/system/config`, {
        inbox_dir: settings.inbox_dir,
        autostart: settings.autostart,
        screenshot_hotkey: settings.screenshot_hotkey,
        mini_window_hotkey: settings.mini_window_hotkey,
        restart: false,
      });
      return res.data?.success === true;
    } catch (err) {
      console.warn(`[ApiService] updateSystemSettings failed on ${endpoint}:`, err);
    }
    return false;
  }

  public static async triggerScreenshot(customBaseUrl?: string): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(`${endpoint}/api/v1/system/screenshot`, {}, { timeout: 4000 });
      return res.data?.success === true;
    } catch (err) {
      console.warn(`[ApiService] triggerScreenshot failed on ${endpoint}:`, err);
    }
    return false;
  }

  // 5. 分片上传流程
  public static async uploadChunkedFile(
    file: File | { name: string; size: number; arrayBuffer: () => Promise<ArrayBuffer> },
    targetDir?: string,
    customBaseUrl?: string,
    onProgress?: (sent: number, total: number, speed: number) => void
  ): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    const chunkSize = 10 * 1024 * 1024; // 10 MB chunks
    const totalSize = file.size;
    const totalChunks = Math.ceil(totalSize / chunkSize) || 1;

    const initRes = await axios.post(`${endpoint}/api/v1/files/upload/init`, {
      file_name: file.name,
      total_size: totalSize,
      total_chunks: totalChunks,
      chunk_size: chunkSize,
      target_dir: targetDir,
    });

    if (!initRes.data?.success || !initRes.data?.data) {
      throw new Error(initRes.data?.message || t("api.uploadHandshakeFailed"));
    }

    const { transfer_id, resumed_offset } = initRes.data.data;
    const startChunk = chunkSize > 0 ? Math.floor(resumed_offset / chunkSize) : 0;
    let sentBytes = resumed_offset;
    const startTime = Date.now();

    const isBlob = typeof Blob !== "undefined" && file instanceof Blob;
    const buffer = isBlob ? null : await file.arrayBuffer();

    for (let i = startChunk; i < totalChunks; i++) {
      const offset = i * chunkSize;
      const end = Math.min(offset + chunkSize, totalSize);
      const chunkBlob = isBlob
        ? await file.slice(offset, end).arrayBuffer()
        : buffer!.slice(offset, end);

      await axios.post(`${endpoint}/api/v1/files/upload/chunk`, chunkBlob, {
        headers: {
          "X-Transfer-ID": transfer_id,
          "X-Chunk-Index": i.toString(),
          "X-Chunk-Offset": offset.toString(),
          "Content-Type": "application/octet-stream",
        },
        timeout: 120000,
      });

      sentBytes += chunkBlob.byteLength;
      const elapsedSec = (Date.now() - startTime) / 1000;
      const speed = elapsedSec > 0 ? (sentBytes - resumed_offset) / elapsedSec : 0;
      onProgress?.(sentBytes, totalSize, speed);
    }

    const finishRes = await axios.post(`${endpoint}/api/v1/files/upload/finish`, {
      transfer_id,
    });

    return finishRes.data?.success === true;
  }

  public static async openFileInExplorer(path: string): Promise<boolean> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/system/open-explorer`, { path });
      return res.data?.success === true;
    } catch (_) {
      return false;
    }
  }

  // 6. AI 与大模型服务接口
  public static async fetchAiProviders(customBaseUrl?: string): Promise<AiProviderConfig[]> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/ai/providers`, { timeout: 5000 });
      if (res.data?.success && Array.isArray(res.data?.data)) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] fetchAiProviders error:", e);
    }
    return [];
  }

  public static async saveAiProvider(
    provider: Partial<AiProviderConfig>,
    customBaseUrl?: string
  ): Promise<AiProviderConfig | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/ai/providers`, provider, { timeout: 8000 });
      if (res.data?.success) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] saveAiProvider error:", e);
    }
    return null;
  }

  public static async deleteAiProvider(id: string, customBaseUrl?: string): Promise<boolean> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.delete(`${endpoint}/api/v1/ai/providers/${encodeURIComponent(id)}`, {
        timeout: 5000,
      });
      return res.data?.success === true;
    } catch (e) {
      console.warn("[ApiService] deleteAiProvider error:", e);
      return false;
    }
  }

  public static async testAiProvider(
    req: AiProviderTestRequest,
    customBaseUrl?: string
  ): Promise<AiProviderTestResponse> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/ai/providers/test`, req, {
        timeout: (req.timeout_ms || 10000) + 2000,
      });
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
      return {
        success: false,
        latency_ms: 0,
        message: res.data?.message || t("api.connectivityTestFailed"),
        models_found: 0,
      };
    } catch (e: any) {
      return {
        success: false,
        latency_ms: 0,
        message: e?.response?.data?.message || e.message || t("api.requestError"),
        models_found: 0,
      };
    }
  }

  public static async fetchAiProviderModels(
    providerId: string,
    customBaseUrl?: string
  ): Promise<AiModelItem[]> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(
        `${endpoint}/api/v1/ai/providers/${encodeURIComponent(providerId)}/models`,
        { timeout: 10000 }
      );
      if (res.data?.success && Array.isArray(res.data?.data?.models)) {
        return res.data.data.models;
      }
    } catch (e) {
      console.warn(`[ApiService] fetchAiProviderModels for ${providerId} error:`, e);
    }
    return [];
  }

  public static async fetchAiSlots(customBaseUrl?: string): Promise<AiSlotBinding[]> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/ai/slots`, { timeout: 5000 });
      if (res.data?.success && Array.isArray(res.data?.data)) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] fetchAiSlots error:", e);
    }
    return [];
  }

  public static async saveAiSlot(
    slot: AiSlotBinding,
    customBaseUrl?: string
  ): Promise<AiSlotBinding | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/ai/slots`, slot, { timeout: 5000 });
      if (res.data?.success) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] saveAiSlot error:", e);
    }
    return null;
  }

  public static async fetchSystemHardware(
    customBaseUrl?: string,
    refresh = false
  ): Promise<SystemHardwareInfo | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const url = refresh
        ? `${endpoint}/api/v1/ai/hardware?refresh=true`
        : `${endpoint}/api/v1/ai/hardware`;
      const res = await axios.get(url, { timeout: 8000 });
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] fetchSystemHardware error:", e);
    }
    return null;
  }

  public static async fetchAiConcurrency(
    customBaseUrl?: string
  ): Promise<{ max_concurrency: number; recommended_concurrency: number } | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/ai/concurrency`, { timeout: 4000 });
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] fetchAiConcurrency error:", e);
    }
    return null;
  }

  public static async updateAiConcurrency(
    maxConcurrency: number,
    customBaseUrl?: string
  ): Promise<{ max_concurrency: number; recommended_concurrency: number } | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/ai/concurrency`, {
        max_concurrency: maxConcurrency,
      });
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] updateAiConcurrency error:", e);
    }
    return null;
  }

  public static async deployAiModel(
    modelName: string,
    customBaseUrl?: string
  ): Promise<AiModelDeployResponse | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(
        `${endpoint}/api/v1/ai/models/deploy`,
        { model_name: modelName },
        { timeout: 10000 }
      );
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] deployAiModel error:", e);
    }
    return null;
  }

  // 12. 专业硬件加速流媒体播放器服务
  public static async launchPlayer(params: {
    url: string;
    title?: string;
    file_path?: string;
  }): Promise<boolean> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/player/launch`, params, { timeout: 8000 });
      return res.data?.success === true;
    } catch (e) {
      console.warn("[ApiService] launchPlayer error:", e);
      return false;
    }
  }

  public static async fetchPlayerStatus(): Promise<{
    is_running: boolean;
    player_name?: string;
    current_title?: string;
  } | null> {
    try {
      const res = await axios.get(`${this.baseUrl}/api/v1/player/status`, { timeout: 3000 });
      return res.data?.data || null;
    } catch (e) {
      return null;
    }
  }

  // 13. 系统剪贴板内容嗅探（由 Rust Daemon 底层识别文件、截图与文本）
  public static async fetchClipboardContent(): Promise<{
    content_type: "files" | "image" | "text" | "empty";
    file_path?: string;
    file_name?: string;
    file_size?: number;
    files?: string[];
    text?: string;
  } | null> {
    try {
      const res = await axios.get(`${this.baseUrl}/api/v1/clipboard`, { timeout: 3000 });
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (_) {}
    return null;
  }

  public static async setClipboardText(text: string, sourceDevice = "Mobile Web"): Promise<boolean> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/clipboard`,
        {
          content_type: "text/plain",
          data: text,
          source_device: sourceDevice,
        },
        { timeout: 3000 }
      );
      return res.data?.success === true;
    } catch (_) {
      return false;
    }
  }

  public static async fetchMobileAccessConfig(customBaseUrl?: string): Promise<{ allowed_drives: string[] }> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/mobile/access`, { timeout: 3000 });
      if (res.data?.success && Array.isArray(res.data?.data?.allowed_drives)) {
        return { allowed_drives: res.data.data.allowed_drives };
      }
    } catch (_) {}
    return { allowed_drives: [] };
  }

  public static async updateMobileAccessConfig(
    allowedDrives: string[],
    customBaseUrl?: string
  ): Promise<boolean> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(
        `${endpoint}/api/v1/mobile/access`,
        { allowed_drives: allowedDrives },
        { timeout: 3000 }
      );
      return res.data?.success === true;
    } catch (_) {
      return false;
    }
  }

  // 13.5 批量探测物理文件/目录元数据（大小、类型、存在性）
  public static async inspectPaths(paths: string[]): Promise<InspectedPathItem[]> {
    if (!paths || paths.length === 0) return [];
    try {
      const res = await axios.post<{ success: boolean; data: InspectPathsResponse }>(
        `${this.baseUrl}/api/v1/files/inspect`,
        { paths },
        { timeout: 5000 }
      );
      if (res.data?.success && res.data?.data?.items) {
        return res.data.data.items;
      }
    } catch (e) {
      console.warn("[ApiService] inspectPaths failed:", e);
    }
    return [];
  }

  // 14. 局域网物理文件/目录流式投送（交由本机 Rust Daemon 统一调度）
  public static async sendTransfer(params: {
    targetIp: string;
    targetPort: number;
    filePath: string;
    clientMac?: string;
    clientName?: string;
    peerName?: string;
    groupId?: string;
    candidateIps?: string[];
  }): Promise<any> {
    const res = await axios.post(
      `${this.baseUrl}/api/v1/transfers/send`,
      {
        target_ip: params.targetIp,
        target_port: params.targetPort,
        candidate_ips: params.candidateIps,
        file_path: params.filePath,
        client_mac: params.clientMac,
        client_name: params.clientName,
        peer_name: params.peerName,
        group_id: params.groupId,
      },
      { timeout: 0 }
    );
    return res.data;
  }

  // 14.5 从局域网远端设备整包流式拉取目录到本地（交由本机 Rust Daemon 调度落盘）
  public static async pullFolderStream(params: {
    remoteIp: string;
    remotePort: number;
    candidateIps?: string[];
    remoteFolderPath: string;
    targetDir?: string;
    folderName?: string;
    peerName?: string;
  }): Promise<{
    success: boolean;
    message?: string;
    data?: {
      stream_id: string;
      folder_name: string;
      saved_to: string;
      total_files: number;
      uncompressed_bytes: number;
      success: boolean;
      message: string;
    };
  }> {
    const res = await axios.post(
      `${this.baseUrl}/api/v1/files/pull-folder-stream`,
      {
        remote_ip: params.remoteIp,
        remote_port: params.remotePort,
        candidate_ips: params.candidateIps,
        remote_folder_path: params.remoteFolderPath,
        target_dir: params.targetDir,
        folder_name: params.folderName,
        peer_name: params.peerName,
      },
      { timeout: 0 }
    );
    return res.data;
  }

  // 15. 向对端设备直写纯文本或留言
  public static async writeTextToTarget(params: {
    targetEndpoint: string;
    fileName: string;
    textContent: string;
    clientMac?: string;
    clientName?: string;
    peerName?: string;
    groupId?: string;
  }): Promise<any> {
    const headers: Record<string, string> = {
      "Content-Type": "application/json; charset=utf-8",
    };
    if (params.clientMac) {
      headers["X-Client-MAC"] = params.clientMac;
    }
    const res = await axios.post(
      `${params.targetEndpoint}/api/v1/files/write`,
      {
        file_name: params.fileName,
        content_text: params.textContent,
        client_mac: params.clientMac,
        client_name: params.clientName,
        peer_name: params.peerName,
        group_id: params.groupId,
      },
      { headers, timeout: 15000 }
    );
    return res.data;
  }

  // 16. 查询传输历史记录
  public static async fetchTransferHistory(limit = 50, offset = 0): Promise<any[]> {
    try {
      const res = await axios.get(
        `${this.baseUrl}/api/v1/transfers/history?limit=${limit}&offset=${offset}`,
        { timeout: 5000 }
      );
      if (res.data?.success && Array.isArray(res.data?.data)) {
        return res.data.data;
      }
    } catch (_) {}
    return [];
  }

  public static async rescanPeers(): Promise<DeviceModel[] | null> {
    try {
      await axios.post(`${this.baseUrl}/api/v1/peers/rescan`, {}, { timeout: 15000 });
      return await this.fetchPeers();
    } catch {
      return await this.fetchPeers();
    }
  }

  public static async updateShareFilter(
    path: string,
    filter: any,
    customBaseUrl?: string
  ): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.post(`${endpoint}/api/v1/files/shares/filter`, { path, filter });
    return res.data?.success === true;
  }

  public static async fetchSubdirsTree(
    path: string,
    relativePath?: string,
    customBaseUrl?: string
  ): Promise<any[]> {
    const endpoint = customBaseUrl || this.baseUrl;
    const res = await axios.post(`${endpoint}/api/v1/files/subdirs-tree`, {
      path,
      relative_path: relativePath,
    });
    return res.data?.success && Array.isArray(res.data.data) ? res.data.data : [];
  }

  public static async getFirewallStatus(customBaseUrl?: string): Promise<any | null> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.get(`${endpoint}/api/v1/system/firewall/status`, { timeout: 3000 });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch {}
    return null;
  }

  public static async authorizeFirewall(customBaseUrl?: string): Promise<any | null> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(`${endpoint}/api/v1/system/firewall/authorize`, {}, { timeout: 25000 });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch {}
    return null;
  }

  public static async deleteTransferHistory(id: string): Promise<boolean> {
    try {
      const res = await axios.delete(
        `${this.baseUrl}/api/v1/transfers/history/${encodeURIComponent(id)}`,
        { timeout: 5000 }
      );
      return res.data?.success ?? false;
    } catch {
      return false;
    }
  }

  public static async clearTransferHistory(): Promise<boolean> {
    try {
      const res = await axios.delete(`${this.baseUrl}/api/v1/transfers/history`, { timeout: 5000 });
      return res.data?.success ?? false;
    } catch {
      return false;
    }
  }

  public static async boostMusicEnrichPriority(payload: any, customBaseUrl?: string): Promise<boolean> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/music/enrich/priority`, payload, { timeout: 3000 });
      return res.data?.code === 0 && res.data?.data === true;
    } catch {
      return false;
    }
  }

  public static async fetchFavoriteTracks(): Promise<any[] | null> {
    try {
      const res = await axios.get(`${this.baseUrl}/api/v1/media/favorites`, { timeout: 4000 });
      if (res.data?.code === 0 && Array.isArray(res.data?.data)) return res.data.data;
    } catch {}
    return null;
  }

  public static async upsertFavoriteTrack(track: any): Promise<boolean> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/media/favorites`, track, { timeout: 4000 });
      return res.data?.code === 0;
    } catch {
      return false;
    }
  }

  public static async removeFavoriteTrack(id: string): Promise<boolean> {
    try {
      const res = await axios.delete(
        `${this.baseUrl}/api/v1/media/favorites?id=${encodeURIComponent(id)}`,
        { data: { id }, timeout: 4000 }
      );
      return res.data?.code === 0;
    } catch {
      return false;
    }
  }

  public static async fetchDiscoveredMediaDirs(mediaType?: string): Promise<any[] | null> {
    try {
      const q = mediaType ? `?media_type=${encodeURIComponent(mediaType)}` : "";
      const res = await axios.get(`${this.baseUrl}/api/v1/media/directories${q}`, { timeout: 4000 });
      if (res.data?.code === 0 && Array.isArray(res.data?.data)) return res.data.data;
    } catch {}
    return null;
  }

  public static async upsertDiscoveredMediaDir(dir: any): Promise<boolean> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/media/directories`, dir, { timeout: 4000 });
      return res.data?.code === 0;
    } catch {
      return false;
    }
  }

  public static async removeDiscoveredMediaDir(id: string): Promise<boolean> {
    try {
      const res = await axios.delete(
        `${this.baseUrl}/api/v1/media/directories?id=${encodeURIComponent(id)}`,
        { data: { id }, timeout: 4000 }
      );
      return res.data?.code === 0;
    } catch {
      return false;
    }
  }

  public static async fetchMounts(): Promise<any[]> {
    try {
      const res = await axios.get(`${this.baseUrl}/api/v1/mounts`, { timeout: 5000 });
      if (res.data?.success && Array.isArray(res.data?.data)) return res.data.data;
    } catch {}
    return [];
  }

  public static async createMount(payload: any): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts`, payload, { timeout: 20000 });
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.mountFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.requestFailed") };
    }
  }

  public static async updateMount(
    id: string,
    payload: any
  ): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.put(`${this.baseUrl}/api/v1/mounts/${encodeURIComponent(id)}`, payload, {
        timeout: 20000,
      });
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.updateMountFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.requestFailed") };
    }
  }

  public static async testMount(id: string): Promise<{ success: boolean; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts/${encodeURIComponent(id)}/test`, {}, { timeout: 15000 });
      return res.data?.success
        ? { success: true, message: res.data?.data || t("api.connectionSuccess") }
        : { success: false, message: res.data?.message || t("api.connectionFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.testTimeout") };
    }
  }

  public static async crawlMount(id: string): Promise<boolean> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts/${encodeURIComponent(id)}/crawl`);
      return !!res.data?.success;
    } catch (e) {
      console.warn("[ApiService] crawlMount failed:", e);
      return false;
    }
  }

  public static async deleteMount(id: string): Promise<boolean> {
    try {
      const res = await axios.delete(`${this.baseUrl}/api/v1/mounts/${encodeURIComponent(id)}`, { timeout: 5000 });
      return res.data?.success === true;
    } catch {
      return false;
    }
  }

  public static async browseMount(
    id: string,
    path = "/",
    cachedOnly = false,
    limit?: number,
    offset?: number,
    throwOnError = false
  ): Promise<any | null> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/mounts/${encodeURIComponent(id)}/browse`,
        { path, cached_only: cachedOnly, limit, offset },
        { timeout: cachedOnly ? 5000 : 25000 }
      );
      if (res.data?.success && res.data?.data) return res.data.data;
      if (throwOnError) {
        throw new Error(res.data?.message || t("api.loadDirFailed"));
      }
    } catch (e: any) {
      if (throwOnError) {
        if (e?.code === "ECONNABORTED" || e?.message?.includes("timeout")) {
          throw new Error(t("api.timeoutSlowStorage"));
        }
        throw new Error(e?.response?.data?.message || e?.message || t("api.loadDirFailed"));
      }
    }
    return null;
  }

  public static async getMountGeoFootprints(id: string, directory?: string): Promise<any[]> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/mounts/${encodeURIComponent(id)}/geo-footprints`,
        { directory },
        { timeout: 15000 }
      );
      if (res.data?.success && Array.isArray(res.data?.data)) return res.data.data;
    } catch {}
    return [];
  }

  public static async getLocalGeoFootprints(directory?: string, customBaseUrl?: string): Promise<any[]> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/files/geo-footprints`, { directory }, { timeout: 15000 });
      if (res.data?.success && Array.isArray(res.data?.data)) return res.data.data;
    } catch {}
    return [];
  }

  public static async exploreRemote(payload: any): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts/explore-remote`, payload, { timeout: 15000 });
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.probeDirFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.probeRequestFailed") };
    }
  }

  public static getMountThumbnailUrl(id: string, path: string, v?: string | number): string {
    const suffix = v ? `&v=${encodeURIComponent(String(v))}` : "";
    return `${this.baseUrl}/api/v1/mounts/${encodeURIComponent(id)}/thumbnail?path=${encodeURIComponent(path)}${suffix}`;
  }

  public static getMountRawUrl(id: string, path: string): string {
    return `${this.baseUrl}/api/v1/mounts/${encodeURIComponent(id)}/raw?path=${encodeURIComponent(path)}`;
  }

  public static async baiduAuthStart(payload: any): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts/baidu/auth/start`, payload, { timeout: 15000 });
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.baiduAuthStartFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.requestFailed") };
    }
  }

  public static async baiduAuthStatus(sessionId: string): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/mounts/baidu/auth/status`,
        { session_id: sessionId },
        { timeout: 10000 }
      );
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.queryStatusFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.queryTimeout") };
    }
  }

  public static async baiduAuthCode(payload: any): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts/baidu/auth/code`, payload, { timeout: 15000 });
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.submitAuthCodeFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.submitFailed") };
    }
  }

  public static async baiduReauth(payload: any): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts/baidu/reauth`, payload, { timeout: 15000 });
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.reauthTestFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.reauthTimeout") };
    }
  }

  public static async aliyunAuthStart(payload: any): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts/aliyun/auth/start`, payload, { timeout: 15000 });
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.aliyunAuthStartFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.connectionTimeout") };
    }
  }

  public static async aliyunAuthStatus(sessionId: string): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/mounts/aliyun/auth/status`,
        { session_id: sessionId },
        { timeout: 10000 }
      );
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.pollAuthStatusFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.networkRequestError") };
    }
  }

  public static async aliyunAuthCode(payload: any): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts/aliyun/auth/code`, payload, { timeout: 15000 });
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.exchangeTokenFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.submitFailed") };
    }
  }

  public static async aliyunReauth(payload: any): Promise<{ success: boolean; data?: any; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/mounts/aliyun/reauth`, payload, { timeout: 15000 });
      return res.data?.success && res.data?.data
        ? { success: true, data: res.data.data }
        : { success: false, message: res.data?.message || t("api.reauthTestFailed") };
    } catch (e: any) {
      return { success: false, message: e?.response?.data?.message || e?.message || t("api.reauthTimeout") };
    }
  }

  public static async getTmdbConfig(customBaseUrl?: string): Promise<any | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/media/tmdb/config`);
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch {}
    return null;
  }

  public static async setTmdbConfig(payload: any, customBaseUrl?: string): Promise<boolean> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/media/tmdb/config`, {
        ...payload,
        has_key: !!payload?.api_key?.trim(),
      });
      return !!res.data?.success;
    } catch {
      return false;
    }
  }

  public static async searchPoster(payload: any, customBaseUrl?: string): Promise<any> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/media/poster/search`, payload, { timeout: 15000 });
      return {
        success: !!res.data?.success,
        data: res.data?.data,
        code: res.data?.code,
        message: res.data?.message,
      };
    } catch (e: any) {
      return {
        success: false,
        code: e?.response?.data?.code || 500,
        data: e?.response?.data?.data,
        message: e?.response?.data?.message || e?.message,
      };
    }
  }

  public static async applyPoster(payload: any, customBaseUrl?: string): Promise<boolean> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/media/poster/apply`, payload, { timeout: 20000 });
      return !!res.data?.success;
    } catch {
      return false;
    }
  }

  public static async getMovieDetails(payload: any, customBaseUrl?: string): Promise<any | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/media/movie/details`, payload, { timeout: 10000 });
      return res.data?.success && res.data?.data ? res.data.data : null;
    } catch {
      return null;
    }
  }

  public static async batchAutoPosters(filePaths: string[], customBaseUrl?: string): Promise<number> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(
        `${endpoint}/api/v1/media/poster/batch-auto`,
        { file_paths: filePaths },
        { timeout: 10000 }
      );
      return (res.data?.success && res.data.data) || 0;
    } catch {
      return 0;
    }
  }

  public static async fetchPlugins(customBaseUrl?: string): Promise<any[]> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/plugins`, { timeout: 4000 });
      return res.data?.code === 0 && Array.isArray(res.data?.data) ? res.data.data : [];
    } catch (e) {
      console.warn("[ApiService] fetchPlugins error:", e);
      return [];
    }
  }

  public static async triggerPlugin(payload: any, customBaseUrl?: string): Promise<boolean> {
    const res = await this.triggerPluginWithResult(payload, customBaseUrl);
    return res.success;
  }

  public static async triggerPluginWithResult(
    payload: any,
    customBaseUrl?: string
  ): Promise<{ success: boolean; message: string }> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const timeoutMs = payload?.is_remote ? 65000 : 6000;
      const res = await axios.post(`${endpoint}/api/v1/plugins/trigger`, payload, {
        timeout: timeoutMs,
      });
      const ok = res.data?.code === 0;
      return {
        success: ok,
        message: res.data?.message || (ok ? "ok" : t("api.triggerPluginFailed")),
      };
    } catch (e: any) {
      console.warn("[ApiService] triggerPlugin error:", e);
      return {
        success: false,
        message: e?.response?.data?.message || e?.message || t("api.localServiceUnreachable"),
      };
    }
  }

  public static async matchPluginFileActions(
    payload: {
      file_name: string;
      mime_type?: string;
      surface?: string;
      is_local?: boolean;
    },
    customBaseUrl?: string
  ): Promise<any[]> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/plugins/file-actions`, payload, {
        timeout: 4000,
      });
      return res.data?.code === 0 && Array.isArray(res.data?.data) ? res.data.data : [];
    } catch (e) {
      console.warn("[ApiService] matchPluginFileActions error:", e);
      return [];
    }
  }

  public static async syncPluginTheme(
    accentColor: string,
    themeMode: "dark" | "light",
    customBaseUrl?: string,
    locale?: string
  ): Promise<boolean> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const body: Record<string, unknown> = {
        accent_color: accentColor,
        theme_mode: themeMode,
      };
      if (locale) {
        body.locale = locale;
      }
      const res = await axios.post(
        `${endpoint}/api/v1/plugins/theme-sync`,
        body,
        { timeout: 3000 }
      );
      return res.data?.code === 0;
    } catch (_) {
      return false;
    }
  }

  public static async updatePluginHotkey(
    pluginId: string,
    hotkeyId: string,
    enabled: boolean,
    key?: string | null,
    customBaseUrl?: string
  ): Promise<boolean> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(
        `${endpoint}/api/v1/plugins/${encodeURIComponent(pluginId)}/hotkeys`,
        { hotkey_id: hotkeyId, enabled, key },
        { timeout: 4000 }
      );
      return res.data?.code === 0;
    } catch (e) {
      console.warn("[ApiService] updatePluginHotkey error:", e);
      return false;
    }
  }

  public static async fetchKbOverview(customBaseUrl?: string): Promise<KbOverviewDto | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/kb/overview`, { timeout: 15000 });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] fetchKbOverview error:", e);
    }
    return null;
  }

  public static async fetchKbTopicDocuments(topicId: string, customBaseUrl?: string): Promise<any[]> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/kb/topics/${encodeURIComponent(topicId)}/documents`, {
        timeout: 15000,
      });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] fetchKbTopicDocuments error:", e);
    }
    return [];
  }

  public static async refreshKbOverview(customBaseUrl?: string): Promise<any | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/kb/overview/refresh`, {}, { timeout: 10000 });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] refreshKbOverview error:", e);
    }
    return null;
  }

  public static async refineKbOverview(customBaseUrl?: string): Promise<any | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/kb/overview/refine`, {}, { timeout: 60000 });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] refineKbOverview error:", e);
      throw e;
    }
    return null;
  }

  public static async searchKb(
    query: string,
    limit = 20,
    customBaseUrl?: string,
    mediaType: "all" | "doc" | "image" | "video" = "all"
  ): Promise<any | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(
        `${endpoint}/api/v1/kb/search`,
        { query, limit, media_type: mediaType },
        { timeout: 8000 }
      );
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] searchKb error:", e);
    }
    return null;
  }

  public static getFileThumbnailUrl(fileHash: string, customBaseUrl?: string): string {
    const endpoint = customBaseUrl || this.baseUrl;
    return `${endpoint}/api/v1/files/${encodeURIComponent(fileHash)}/thumbnail`;
  }

  public static getFileStreamUrlByHash(fileHash: string, customBaseUrl?: string): string {
    const endpoint = customBaseUrl || this.baseUrl;
    return `${endpoint}/api/v1/files/${encodeURIComponent(fileHash)}/stream`;
  }

  public static async fetchKbDocumentByHash(fileHash: string, customBaseUrl?: string): Promise<any | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/kb/documents/${encodeURIComponent(fileHash)}`, {
        timeout: 6000,
      });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] fetchKbDocumentByHash error:", e);
    }
    return null;
  }

  public static async queryBurstGroups(
    fileHashes: string[],
    customBaseUrl?: string
  ): Promise<{
    groups_by_hash: Record<
      string,
      {
        group_id: string;
        role: "primary" | "alternate";
        alt_index: number;
        primary_hash: string;
        member_count: number;
        diff_note?: string | null;
      }
    >;
    groups: Record<
      string,
      {
        group_id: string;
        group_type: string;
        primary_hash: string;
        member_count: number;
        source: string;
        members: Array<{
          file_hash: string;
          role: "primary" | "alternate";
          alt_index: number;
          taken_at?: number | null;
          diff_note?: string | null;
          file_name: string;
          file_path: string;
          size_bytes: number;
          mount_id?: string | null;
          title?: string | null;
        }>;
      }
    >;
  } | null> {
    if (!fileHashes || fileHashes.length === 0) return null;
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(
        `${endpoint}/api/v1/kb/burst-groups/query`,
        { file_hashes: fileHashes },
        { timeout: 8000 }
      );
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] queryBurstGroups error:", e);
    }
    return null;
  }

  public static async setBurstGroupPrimary(
    newPrimaryHash: string,
    groupId?: string,
    customBaseUrl?: string
  ): Promise<boolean> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(
        `${endpoint}/api/v1/kb/burst-groups/set-primary`,
        { new_primary_hash: newPrimaryHash, group_id: groupId },
        { timeout: 10000 }
      );
      return !!res.data?.success;
    } catch (e) {
      console.warn("[ApiService] setBurstGroupPrimary error:", e);
      return false;
    }
  }

  public static async cleanBurstGroupAlternates(
    groupId: string,
    fileHashes?: string[],
    customBaseUrl?: string
  ): Promise<{ deleted_count: number; freed_bytes: number; deleted_hashes: string[] } | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(
        `${endpoint}/api/v1/kb/burst-groups/clean-alternates`,
        { group_id: groupId, file_hashes: fileHashes },
        { timeout: 15000 }
      );
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] cleanBurstGroupAlternates error:", e);
    }
    return null;
  }

  public static async fetchKbCards(
    options: {
      limit?: number;
      offset?: number;
      topicId?: string | null;
      topicIds?: string[];
      mediaType?: string;
      includeSkipped?: boolean;
    } = {},
    customBaseUrl?: string
  ): Promise<KbCardsPageResponse> {
    const limit = options.limit ?? 60;
    const offset = options.offset ?? 0;
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const params: Record<string, any> = { limit, offset };
      if (options.topicId) params.topic_id = options.topicId;
      if (options.topicIds && options.topicIds.length > 0) {
        params.topic_ids = options.topicIds.join(",");
      }
      if (options.mediaType && options.mediaType !== "all") {
        params.media_type = options.mediaType;
      }
      if (options.includeSkipped) {
        params.include_skipped = true;
      }
      const res = await axios.get(`${endpoint}/api/v1/kb/cards`, { params, timeout: 8000 });
      if (res.data?.success && res.data?.data) {
        const d = res.data.data;
        if (Array.isArray(d)) {
          return {
            items: d,
            total: d.length,
            all_total: d.length,
            limit,
            offset,
            has_more: false,
          };
        }
        return {
          items: Array.isArray(d.items) ? d.items : [],
          total: typeof d.total === "number" ? d.total : 0,
          all_total: typeof d.all_total === "number" ? d.all_total : 0,
          limit: typeof d.limit === "number" ? d.limit : limit,
          offset: typeof d.offset === "number" ? d.offset : offset,
          has_more: Boolean(d.has_more),
        };
      }
    } catch (e) {
      console.warn("[ApiService] fetchKbCards error:", e);
    }
    return { items: [], total: 0, all_total: 0, limit, offset, has_more: false };
  }

  public static async fetchKbCardByHash(fileHash: string, customBaseUrl?: string): Promise<any | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/kb/cards/${encodeURIComponent(fileHash)}`, {
        timeout: 6000,
      });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] fetchKbCardByHash error:", e);
    }
    return null;
  }

  public static async fetchAgenticKbStatus(customBaseUrl?: string): Promise<any | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.get(`${endpoint}/api/v1/kb/agentic_status`, { timeout: 4000 });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch {}
    return null;
  }

  public static async triggerAgenticKb(customBaseUrl?: string): Promise<boolean> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/kb/agentic_trigger`, {}, { timeout: 5000 });
      return res.data?.success ?? false;
    } catch (e) {
      console.warn("[ApiService] triggerAgenticKb error:", e);
      return false;
    }
  }

  public static async toggleAgenticKb(enabled: boolean, customBaseUrl?: string): Promise<any | null> {
    try {
      const endpoint = customBaseUrl || this.baseUrl;
      const res = await axios.post(`${endpoint}/api/v1/kb/agentic/toggle`, { enabled }, { timeout: 5000 });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] toggleAgenticKb error:", e);
    }
    return null;
  }

  public static async revealItem(path: string): Promise<boolean> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/files/reveal`, { path }, { timeout: 5000 });
      return res.data?.success ?? true;
    } catch (e) {
      console.warn("[ApiService] revealItem error:", e);
      return false;
    }
  }

  public static async getStorageStats(): Promise<any | null> {
    try {
      const res = await axios.get(`${this.baseUrl}/api/v1/system/storage/stats`, { timeout: 10000 });
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] getStorageStats error:", e);
    }
    return null;
  }

  public static async preflightStorageMigration(targetDir: string): Promise<any | null> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/system/storage/preflight`,
        { target_dir: targetDir },
        { timeout: 10000 }
      );
      if (res.data?.success && res.data?.data) return res.data.data;
    } catch (e) {
      console.warn("[ApiService] preflightStorageMigration error:", e);
    }
    return null;
  }

  public static async executeStorageMigration(
    targetDir: string,
    cleanupSource = true
  ): Promise<StorageMigrateResultModel> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/system/storage/migrate`,
        { target_dir: targetDir, cleanup_source: cleanupSource },
        { timeout: 600000 }
      );
      return res.data?.success && res.data?.data
        ? res.data.data
        : {
            success: false,
            new_data_dir: targetDir,
            moved_bytes: 0,
            message: res.data?.error || t("api.migrationFailed"),
          };
    } catch (e: any) {
      console.error("[ApiService] executeStorageMigration error:", e);
      return {
        success: false,
        new_data_dir: targetDir,
        moved_bytes: 0,
        message: e?.response?.data?.error || e?.message || t("api.migrationRequestFailed"),
      };
    }
  }

  public static async fetchWorkBuddyStatus(customBaseUrl?: string): Promise<{
    installed: boolean;
    config_dir: string;
    mcp_configured: boolean;
    skills_installed: boolean;
    mcp_endpoint_url: string;
    recommended_mcp_json: string;
  } | null> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.get(`${endpoint}/api/v1/mcp/workbuddy/status`, { timeout: 5000 });
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] fetchWorkBuddyStatus error:", e);
    }
    return null;
  }

  public static async installWorkBuddyPlugin(customBaseUrl?: string): Promise<{
    installed: boolean;
    config_dir: string;
    mcp_configured: boolean;
    skills_installed: boolean;
    mcp_endpoint_url: string;
    recommended_mcp_json: string;
  } | null> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(`${endpoint}/api/v1/mcp/workbuddy/install`, {}, { timeout: 10000 });
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] installWorkBuddyPlugin error:", e);
    }
    return null;
  }

  // ==================== 人脸标记（重点人物库）接口 ====================

  public static getFaceAvatarUrl(primaryId: number, customBaseUrl?: string): string {
    const endpoint = customBaseUrl || this.baseUrl;
    return `${endpoint}/api/v1/ai/faces/${primaryId}/avatar`;
  }

  public static async fetchRegisteredFaces(customBaseUrl?: string): Promise<{
    engine_ready: boolean;
    models_dir: string;
    persons: Array<{
      name: string;
      role: string | null;
      sample_count: number;
      primary_id: number;
      sample_ids: number[];
      created_at: number;
      has_avatar: boolean;
    }>;
  } | null> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.get(`${endpoint}/api/v1/ai/faces`, { timeout: 8000 });
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] fetchRegisteredFaces error:", e);
    }
    return null;
  }

  public static async fetchFaceModelStatus(customBaseUrl?: string): Promise<{
    ready: boolean;
    state: "idle" | "downloading" | "extracting" | "ready" | "failed";
    progress_pct: number;
    downloaded_bytes: number;
    total_bytes: number;
    speed_bytes_per_sec: number;
    speed_text: string;
    target_dir: string;
    download_url: string;
    error_message: string | null;
  } | null> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.get(`${endpoint}/api/v1/ai/faces/model-status`, { timeout: 8000 });
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] fetchFaceModelStatus error:", e);
    }
    return null;
  }

  public static async startFaceModelDownload(
    customUrl?: string,
    customBaseUrl?: string
  ): Promise<{
    ready: boolean;
    state: "idle" | "downloading" | "extracting" | "ready" | "failed";
    progress_pct: number;
    downloaded_bytes: number;
    total_bytes: number;
    speed_bytes_per_sec: number;
    speed_text: string;
    target_dir: string;
    download_url: string;
    error_message: string | null;
  } | null> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(
        `${endpoint}/api/v1/ai/faces/model-download`,
        customUrl ? { download_url: customUrl } : {},
        { timeout: 15000 }
      );
      if (res.data?.success && res.data?.data) {
        return res.data.data;
      }
    } catch (e) {
      console.warn("[ApiService] startFaceModelDownload error:", e);
    }
    return null;
  }

  public static async cancelFaceModelDownload(customBaseUrl?: string): Promise<boolean> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(`${endpoint}/api/v1/ai/faces/model-cancel`, {}, { timeout: 8000 });
      return !!res.data?.success;
    } catch (e) {
      console.warn("[ApiService] cancelFaceModelDownload error:", e);
      return false;
    }
  }

  public static async detectFacesInPhoto(
    file: File,
    customBaseUrl?: string
  ): Promise<{
    success: boolean;
    faces: Array<{ candidate_id: string; score: number; preview_data_url: string }>;
    message?: string;
  }> {
    const endpoint = customBaseUrl || this.baseUrl;
    const form = new FormData();
    form.append("file", file);
    try {
      const res = await axios.post(`${endpoint}/api/v1/ai/faces/detect`, form, {
        headers: { "Content-Type": "multipart/form-data" },
        timeout: 60000,
      });
      if (res.data?.success && res.data?.data) {
        return { success: true, faces: res.data.data.faces || [] };
      }
      return { success: false, faces: [], message: res.data?.message || t("api.detectFacesFailed") };
    } catch (e: any) {
      return {
        success: false,
        faces: [],
        message: e?.response?.data?.message || e?.message || t("api.detectFacesRequestFailed"),
      };
    }
  }

  public static async detectFacesInPath(
    imagePath: string,
    customBaseUrl?: string
  ): Promise<{
    success: boolean;
    faces: Array<{ candidate_id: string; score: number; preview_data_url: string }>;
    message?: string;
  }> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(
        `${endpoint}/api/v1/ai/faces/detect-path`,
        { image_path: imagePath },
        { timeout: 60000 }
      );
      if (res.data?.success && res.data?.data) {
        return { success: true, faces: res.data.data.faces || [] };
      }
      return { success: false, faces: [], message: res.data?.message || t("api.detectFacesFailed") };
    } catch (e: any) {
      return {
        success: false,
        faces: [],
        message: e?.response?.data?.message || e?.message || t("api.detectFacesRequestFailed"),
      };
    }
  }

  public static async registerFaceCandidate(
    payload: { candidate_id: string; name: string; role?: string },
    customBaseUrl?: string
  ): Promise<{ success: boolean; message?: string }> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(`${endpoint}/api/v1/ai/faces/register`, payload, { timeout: 10000 });
      if (res.data?.success) {
        return { success: true };
      }
      return { success: false, message: res.data?.message || t("api.savePersonFailed") };
    } catch (e: any) {
      return {
        success: false,
        message: e?.response?.data?.message || e?.message || t("api.savePersonRequestFailed"),
      };
    }
  }

  public static async updateFacePerson(
    payload: { old_name: string; new_name: string; role?: string },
    customBaseUrl?: string
  ): Promise<{ success: boolean; message?: string }> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.put(`${endpoint}/api/v1/ai/faces/person`, payload, { timeout: 10000 });
      if (res.data?.success) {
        return { success: true };
      }
      return { success: false, message: res.data?.message || t("api.updatePersonFailed") };
    } catch (e: any) {
      return {
        success: false,
        message: e?.response?.data?.message || e?.message || t("api.updatePersonRequestFailed"),
      };
    }
  }

  public static async deleteFacePerson(
    name: string,
    customBaseUrl?: string
  ): Promise<{ success: boolean; message?: string }> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.delete(`${endpoint}/api/v1/ai/faces/person`, {
        params: { name },
        timeout: 10000,
      });
      if (res.data?.success) {
        return { success: true };
      }
      return { success: false, message: res.data?.message || t("api.deletePersonFailed") };
    } catch (e: any) {
      return {
        success: false,
        message: e?.response?.data?.message || e?.message || t("api.deletePersonRequestFailed"),
      };
    }
  }

  public static async testFacesInPhoto(
    file: File,
    customBaseUrl?: string
  ): Promise<{
    success: boolean;
    faces: Array<{
      matched_name: string | null;
      role: string | null;
      similarity: number;
      preview_data_url: string;
    }>;
    message?: string;
  }> {
    const endpoint = customBaseUrl || this.baseUrl;
    const form = new FormData();
    form.append("file", file);
    try {
      const res = await axios.post(`${endpoint}/api/v1/ai/faces/test`, form, {
        headers: { "Content-Type": "multipart/form-data" },
        timeout: 60000,
      });
      if (res.data?.success && res.data?.data) {
        return { success: true, faces: res.data.data.faces || [] };
      }
      return { success: false, faces: [], message: res.data?.message || t("api.testRecognitionFailed") };
    } catch (e: any) {
      return {
        success: false,
        faces: [],
        message: e?.response?.data?.message || e?.message || t("api.testRecognitionRequestFailed"),
      };
    }
  }

  public static async testFacesInPath(
    imagePath: string,
    customBaseUrl?: string
  ): Promise<{
    success: boolean;
    faces: Array<{
      matched_name: string | null;
      role: string | null;
      similarity: number;
      preview_data_url: string;
    }>;
    message?: string;
  }> {
    const endpoint = customBaseUrl || this.baseUrl;
    try {
      const res = await axios.post(
        `${endpoint}/api/v1/ai/faces/test-path`,
        { image_path: imagePath },
        { timeout: 60000 }
      );
      if (res.data?.success && res.data?.data) {
        return { success: true, faces: res.data.data.faces || [] };
      }
      return { success: false, faces: [], message: res.data?.message || t("api.testRecognitionFailed") };
    } catch (e: any) {
      return {
        success: false,
        faces: [],
        message: e?.response?.data?.message || e?.message || t("api.testRecognitionRequestFailed"),
      };
    }
  }

  public static async getAuxToolsStatus(): Promise<AuxToolItem[]> {
    try {
      const res = await axios.get(`${this.baseUrl}/api/v1/tools/status`, { timeout: 5000 });
      if (res.data?.success && Array.isArray(res.data?.data)) {
        return res.data.data;
      }
      return [];
    } catch {
      return [];
    }
  }

  public static async startAuxToolDownload(
    id: string,
    customUrl?: string
  ): Promise<{ success: boolean; items: AuxToolItem[]; message?: string }> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/tools/${encodeURIComponent(id)}/download`,
        customUrl ? { custom_url: customUrl } : {},
        { timeout: 10000 }
      );
      if (res.data?.success) {
        return { success: true, items: res.data.data || [] };
      }
      return { success: false, items: [], message: res.data?.message || t("api.startDownloadFailed") };
    } catch (e: any) {
      return {
        success: false,
        items: [],
        message: e?.response?.data?.message || e?.message || t("api.requestDownloadFailed"),
      };
    }
  }

  public static async cancelAuxToolDownload(id: string): Promise<AuxToolItem[]> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/tools/${encodeURIComponent(id)}/cancel`, {}, { timeout: 5000 });
      if (res.data?.success && Array.isArray(res.data?.data)) {
        return res.data.data;
      }
      return [];
    } catch {
      return [];
    }
  }

  public static async uninstallAuxTool(id: string): Promise<{ success: boolean; items: AuxToolItem[]; message?: string }> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/tools/${encodeURIComponent(id)}/uninstall`, {}, { timeout: 10000 });
      if (res.data?.success) {
        return { success: true, items: res.data.data || [] };
      }
      return { success: false, items: [], message: res.data?.message || t("api.cleanupFailed") };
    } catch (e: any) {
      return {
        success: false,
        items: [],
        message: e?.response?.data?.message || e?.message || t("api.cleanupRequestFailed"),
      };
    }
  }

  public static async importAuxTool(
    id: string,
    archivePath: string
  ): Promise<{ success: boolean; items: AuxToolItem[]; message?: string }> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/tools/${encodeURIComponent(id)}/import`,
        { archive_path: archivePath },
        { timeout: 120000 }
      );
      if (res.data?.success) {
        return { success: true, items: res.data.data || [] };
      }
      return { success: false, items: [], message: res.data?.message || "Import failed" };
    } catch (e: any) {
      return {
        success: false,
        items: [],
        message: e?.response?.data?.message || e?.message || "Import request failed",
      };
    }
  }

  public static async searchGlobal(
    query: string,
    limit = 30,
    federated = true,
    directory?: string
  ): Promise<GlobalSearchResponse | null> {
    try {
      const res = await axios.post(
        `${this.baseUrl}/api/v1/search`,
        {
          query,
          limit,
          federated,
          directory: directory || undefined,
        },
        { timeout: 5000 }
      );
      if (res.data?.success && res.data?.data) {
        return res.data.data as GlobalSearchResponse;
      }
    } catch (e) {
      console.warn("[ApiService] searchGlobal error:", e);
    }
    return null;
  }

  public static async getQuickIndexStatus(): Promise<QuickIndexStatusResponse | null> {
    try {
      const res = await axios.get(`${this.baseUrl}/api/v1/quick-index/status`, { timeout: 5000 });
      if (res.data?.success && res.data?.data) {
        return res.data.data as QuickIndexStatusResponse;
      }
    } catch (e) {
      console.warn("[ApiService] getQuickIndexStatus error:", e);
    }
    return null;
  }

  public static async updateQuickIndexConfig(
    config: QuickIndexConfig
  ): Promise<QuickIndexStatusResponse | null> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/quick-index/config`, config, {
        timeout: 8000,
      });
      if (res.data?.success && res.data?.data) {
        return res.data.data as QuickIndexStatusResponse;
      }
    } catch (e) {
      console.warn("[ApiService] updateQuickIndexConfig error:", e);
    }
    return null;
  }

  public static async refreshQuickIndex(): Promise<boolean> {
    try {
      const res = await axios.post(`${this.baseUrl}/api/v1/quick-index/refresh`, {}, { timeout: 5000 });
      return res.data?.success === true;
    } catch {
      return false;
    }
  }
}
