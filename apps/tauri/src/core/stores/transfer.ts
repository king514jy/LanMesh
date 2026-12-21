import { defineStore } from "pinia";
import { ref } from "vue";
import { ApiService } from "../services/api";
import { t } from "../i18n";
import { useTaskStore } from "./task";

export interface TransferItem {
  id: string;
  fileName: string;
  totalSize: number;
  sentBytes: number;
  speed: number;
  status: "pending" | "uploading" | "completed" | "failed";
  error?: string;
  targetPeerName?: string;
}

export interface TransferRecord {
  id: string;
  direction: "send" | "receive" | string;
  peer_id?: string;
  peer_name: string;
  peer_ip?: string;
  file_name: string;
  file_size: number;
  local_path: string;
  status: string;
  error_msg?: string;
  created_at: number;
  completed_at?: number;
  group_id?: string;
  item_type?: string;
  text_content?: string;
}

export const useTransferStore = defineStore("transfer", () => {
  const activeTransfers = ref<TransferItem[]>([]);
  const history = ref<TransferRecord[]>([]);
  const isLoadingHistory = ref(false);

  async function fetchHistory(limit = 50, offset = 0) {
    isLoadingHistory.value = true;
    try {
      const list = await ApiService.fetchTransferHistory(limit, offset);
      history.value = list;
      return list;
    } finally {
      isLoadingHistory.value = false;
    }
  }

  async function deleteHistory(id: string) {
    const success = await ApiService.deleteTransferHistory(id);
    if (success) {
      history.value = history.value.filter((item) => item.id !== id);
    }
    return success;
  }

  async function clearHistory() {
    const success = await ApiService.clearTransferHistory();
    if (success) {
      history.value = [];
    }
    return success;
  }

  async function uploadFiles(
    files: File[],
    targetDir?: string,
    targetEndpoint?: string,
    targetPeerName?: string
  ) {
    for (const file of files) {
      const transferId = Math.random().toString(36).substring(2, 9);
      const item: TransferItem = {
        id: transferId,
        fileName: file.name,
        totalSize: file.size,
        sentBytes: 0,
        speed: 0,
        status: "uploading",
        targetPeerName,
      };
      activeTransfers.value.unshift(item);

      try {
        await ApiService.uploadChunkedFile(
          file,
          targetDir,
          targetEndpoint,
          (sent, total, speed) => {
            item.sentBytes = sent;
            item.totalSize = total;
            item.speed = speed;
          }
        );
        item.status = "completed";
      } catch (err: any) {
        item.status = "failed";
        item.error = err.message || t("stores.transfer.uploadFailed");
      }
    }
  }

  function removeTransfer(id: string) {
    activeTransfers.value = activeTransfers.value.filter((t) => t.id !== id);
  }

  function clearCompleted() {
    activeTransfers.value = activeTransfers.value.filter(
      (t) => t.status !== "completed" && t.status !== "failed"
    );
  }

  async function inspectPaths(paths: string[]) {
    return await ApiService.inspectPaths(paths);
  }

  async function sendTransfer(params: Parameters<typeof ApiService.sendTransfer>[0]) {
    return await ApiService.sendTransfer(params);
  }

  async function pullFolder(params: Parameters<typeof ApiService.pullFolderStream>[0]) {
    const taskStore = useTaskStore();
    const nudgeTimer = window.setTimeout(() => {
      void taskStore.nudgePolling();
    }, 150);
    try {
      const res = await ApiService.pullFolderStream(params);
      void fetchHistory();
      return res;
    } finally {
      window.clearTimeout(nudgeTimer);
      void taskStore.nudgePolling();
    }
  }

  async function writeTextToTarget(params: Parameters<typeof ApiService.writeTextToTarget>[0]) {
    return await ApiService.writeTextToTarget(params);
  }

  async function fetchClipboardContent() {
    return await ApiService.fetchClipboardContent();
  }

  return {
    activeTransfers,
    history,
    isLoadingHistory,
    uploadFiles,
    removeTransfer,
    clearCompleted,
    fetchHistory,
    deleteHistory,
    clearHistory,
    inspectPaths,
    sendTransfer,
    pullFolder,
    writeTextToTarget,
    fetchClipboardContent,
  };
});
