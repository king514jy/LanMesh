import { defineStore } from "pinia";
import { ref } from "vue";
import { t } from "../i18n";
import type {
  StorageMountDto,
  CreateMountRequest,
  UpdateMountRequest,
  MountedFileDto,
  ExploreRemoteRequest,
  ExploreRemoteResponse,
  BaiduAuthStartRequest,
  BaiduAuthStartResponse,
  BaiduAuthStatusResponse,
  BaiduAuthCodeRequest,
  BaiduReauthRequest,
  AliyunAuthStartRequest,
  AliyunAuthStartResponse,
  AliyunAuthStatusResponse,
  AliyunAuthCodeRequest,
  AliyunReauthRequest,
} from "../types";
import { ApiService } from "../services/api";
import { WsService } from "../services/ws";

export const useMountStore = defineStore("mount", () => {
  const mounts = ref<StorageMountDto[]>([]);
  const activeMount = ref<StorageMountDto | null>(null);
  const currentMountPath = ref<string>("/");
  const parentMountPath = ref<string | null>(null);
  const subdirectories = ref<string[]>([]);
  const files = ref<MountedFileDto[]>([]);
  const isLoading = ref<boolean>(false);
  const lastError = ref<string | null>(null);

  // 监听 WebSocket 实时挂载点状态变化事件（开机探活或巡检状态改变时自动秒级局部响应）
  WsService.on("MountStatusChanged", (payload: any) => {
    if (!payload?.mount_id) return;
    const target = mounts.value.find((m) => m.mount_id === payload.mount_id);
    if (target) {
      target.status = payload.status;
      target.last_error = payload.last_error ?? null;
      if (payload.endpoint_url && target.endpoint_url !== payload.endpoint_url) {
        target.endpoint_url = payload.endpoint_url;
      }
    } else {
      loadMounts();
    }
    if (activeMount.value && activeMount.value.mount_id === payload.mount_id) {
      activeMount.value.status = payload.status;
      activeMount.value.last_error = payload.last_error ?? null;
      if (payload.endpoint_url && activeMount.value.endpoint_url !== payload.endpoint_url) {
        activeMount.value.endpoint_url = payload.endpoint_url;
      }
    }
  });

  async function loadMounts() {
    isLoading.value = true;
    try {
      mounts.value = await ApiService.fetchMounts();
    } finally {
      isLoading.value = false;
    }
  }

  async function addMount(req: CreateMountRequest): Promise<{ success: boolean; data?: StorageMountDto; message?: string }> {
    isLoading.value = true;
    try {
      const res = await ApiService.createMount(req);
      if (res.success && res.data) {
        mounts.value.push(res.data);
        return { success: true, data: res.data };
      }
      return { success: false, message: res.message || t("stores.mount.mountFailed") };
    } finally {
      isLoading.value = false;
    }
  }

  async function updateMount(mountId: string, req: UpdateMountRequest): Promise<{ success: boolean; data?: StorageMountDto; message?: string }> {
    isLoading.value = true;
    try {
      const res = await ApiService.updateMount(mountId, req);
      if (res.success && res.data) {
        const idx = mounts.value.findIndex((m) => m.mount_id === mountId);
        if (idx >= 0) {
          mounts.value[idx] = res.data;
        }
        if (activeMount.value?.mount_id === mountId) {
          activeMount.value = res.data;
        }
        return { success: true, data: res.data };
      }
      return { success: false, message: res.message || t("stores.mount.updateMountFailed") };
    } finally {
      isLoading.value = false;
    }
  }

  async function testMount(mountId: string): Promise<{ success: boolean; message?: string }> {
    return await ApiService.testMount(mountId);
  }

  async function crawlMount(mountId: string): Promise<boolean> {
    return await ApiService.crawlMount(mountId);
  }

  async function removeMount(mountId: string): Promise<boolean> {
    const ok = await ApiService.deleteMount(mountId);
    if (ok) {
      mounts.value = mounts.value.filter((m) => m.mount_id !== mountId);
      if (activeMount.value?.mount_id === mountId) {
        activeMount.value = null;
        files.value = [];
        subdirectories.value = [];
      }
    }
    return ok;
  }

  async function browseMountDir(mount: StorageMountDto, path = "/") {
    activeMount.value = mount;
    isLoading.value = true;
    lastError.value = null;
    try {
      const res = await ApiService.browseMount(mount.mount_id, path);
      if (res) {
        currentMountPath.value = res.current_path;
        parentMountPath.value = res.parent_path ?? null;
        subdirectories.value = res.directories;
        files.value = res.files;
      }
    } catch (e: any) {
      lastError.value = e.message || t("stores.mount.browseMountFailed");
    } finally {
      isLoading.value = false;
    }
  }

  async function exploreRemote(
    req: ExploreRemoteRequest
  ): Promise<{ success: boolean; data?: ExploreRemoteResponse; message?: string }> {
    return await ApiService.exploreRemote(req);
  }

  async function startBaiduAuth(
    req: BaiduAuthStartRequest
  ): Promise<{ success: boolean; data?: BaiduAuthStartResponse; message?: string }> {
    return await ApiService.baiduAuthStart(req);
  }

  async function checkBaiduAuthStatus(
    sessionId: string
  ): Promise<{ success: boolean; data?: BaiduAuthStatusResponse; message?: string }> {
    return await ApiService.baiduAuthStatus(sessionId);
  }

  async function submitBaiduAuthCode(
    req: BaiduAuthCodeRequest
  ): Promise<{ success: boolean; data?: BaiduAuthStatusResponse; message?: string }> {
    return await ApiService.baiduAuthCode(req);
  }

  async function reauthBaiduMount(
    req: BaiduReauthRequest
  ): Promise<{ success: boolean; data?: any; message?: string }> {
    return await ApiService.baiduReauth(req);
  }

  async function startAliyunAuth(
    req: AliyunAuthStartRequest
  ): Promise<{ success: boolean; data?: AliyunAuthStartResponse; message?: string }> {
    return await ApiService.aliyunAuthStart(req);
  }

  async function checkAliyunAuthStatus(
    sessionId: string
  ): Promise<{ success: boolean; data?: AliyunAuthStatusResponse; message?: string }> {
    return await ApiService.aliyunAuthStatus(sessionId);
  }

  async function submitAliyunAuthCode(
    req: AliyunAuthCodeRequest
  ): Promise<{ success: boolean; data?: AliyunAuthStatusResponse; message?: string }> {
    return await ApiService.aliyunAuthCode(req);
  }

  async function reauthAliyunMount(
    req: AliyunReauthRequest
  ): Promise<{ success: boolean; data?: any; message?: string }> {
    return await ApiService.aliyunReauth(req);
  }

  return {
    mounts,
    activeMount,
    currentMountPath,
    parentMountPath,
    subdirectories,
    files,
    isLoading,
    lastError,
    loadMounts,
    addMount,
    updateMount,
    testMount,
    crawlMount,
    removeMount,
    browseMountDir,
    exploreRemote,
    startBaiduAuth,
    checkBaiduAuthStatus,
    submitBaiduAuthCode,
    reauthBaiduMount,
    startAliyunAuth,
    checkAliyunAuthStatus,
    submitAliyunAuthCode,
    reauthAliyunMount,
  };
});
