<template>
  <div
    class="nature-transfer-window relative flex flex-col overflow-hidden rounded-xl select-none text-slate-800 dark:text-slate-100"
    :class="{ 'nature-transfer-modal-body': isModal }"
  >
    <!-- 1. 顶部控制栏（支持窗口拖拽） -->
    <header
      data-tauri-drag-region
      class="nature-transfer-header relative z-10 flex h-12 shrink-0 items-center justify-between px-4"
      :class="isModal ? '' : 'cursor-move'"
    >
      <div class="flex items-center space-x-2">
        <!-- 切换主窗口按钮（仅在独立小窗模式展示） -->
        <button
          v-if="!isModal"
          @click="fn.window.switchToMain"
          class="flex items-center space-x-1 px-2 py-1 rounded-md text-primary dark:text-primary-accent font-semibold text-xs transition-colors cursor-pointer"
          style="background-color: var(--theme-primary-15); border: 1px solid var(--theme-primary-30);"
          :title="t('miniTransfer.switchToMainTip')"
        >
          <Maximize2 :size="12" />
          <span>{{ t("miniTransfer.mainWindow") }}</span>
        </button>
        <span class="text-xs font-bold text-slate-800 dark:text-slate-100">
          {{ isModal ? t('miniTransfer.sendFiles') : t('miniTransfer.lanTransfer') }}
        </span>
      </div>

      <!-- 右侧工具按钮 -->
      <div class="flex items-center space-x-1">
        <button
          @click="openHistoryDialog"
          class="w-7 h-7 flex items-center justify-center rounded-md hover:bg-slate-200/60 dark:hover:bg-slate-800 text-slate-500 dark:text-slate-400 hover:text-primary transition-colors cursor-pointer"
          :title="t('miniTransfer.historyTip')"
        >
          <History :size="15" />
        </button>
        <button
          @click="refreshPeers"
          class="w-7 h-7 flex items-center justify-center rounded-md hover:bg-slate-200/60 dark:hover:bg-slate-800 text-slate-500 dark:text-slate-400 hover:text-primary transition-colors cursor-pointer"
          :class="{ 'animate-spin text-primary': isRefreshing }"
          :title="t('miniTransfer.refreshPeersTip')"
        >
          <RefreshCw :size="14" />
        </button>
        <button
          @click="handleClose"
          class="w-7 h-7 flex items-center justify-center rounded-md hover:bg-rose-500 hover:text-white text-slate-500 dark:text-slate-400 transition-colors cursor-pointer"
          :title="isModal ? t('common.close') : t('miniTransfer.minimizeToTrayTip')"
        >
          <X :size="15" />
        </button>
      </div>
    </header>

    <!-- 主体区域 -->
    <div class="nature-transfer-content flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4">
      <!-- 2. LocalSend 风格快捷操作栏：[文件] [文件夹] [文本] [剪贴板] -->
      <!-- 3. 待发送内容展示/编辑区 (支持拖放，玉质通透毛玻璃卡片) -->
      <div
        class="nature-transfer-payload relative flex min-h-[96px] max-h-[180px] shrink-0 flex-col overflow-hidden rounded-lg border p-3 transition-colors"
        :class="{ 'nature-transfer-payload-dragging': isDraggingActive }"
        @dragover.prevent="handleDragOver"
        @dragleave.prevent="isDragging = false"
        @drop.prevent="handleDrop"
      >
        <!-- 3.1 文本编辑模式 -->
        <div v-if="isEditingText" class="flex-1 flex flex-col h-full space-y-1.5">
          <textarea
            v-model="textInput"
            :placeholder="t('miniTransfer.textPlaceholder')"
            class="flex-1 w-full text-xs p-1.5 bg-slate-50 dark:bg-slate-900 border border-slate-200 dark:border-slate-700 rounded-md resize-none focus:outline-none focus:border-primary"
            autofocus
          ></textarea>
          <div class="flex items-center justify-end space-x-1.5 shrink-0">
            <button
              @click="cancelTextEdit"
              class="px-2 py-0.5 text-[11px] text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-700 rounded cursor-pointer"
            >
              {{ t("common.cancel") }}
            </button>
            <button
              @click="confirmTextEdit"
              class="px-2.5 py-0.5 text-[11px] bg-primary text-white rounded hover:opacity-90 font-medium cursor-pointer"
            >
              {{ t("miniTransfer.confirmAddPending") }}
            </button>
          </div>
        </div>

        <!-- 3.2 文件夹待发展示 -->
        <div v-else-if="selectedFolderPath" class="flex-1 flex flex-col justify-center">
          <div class="flex items-center space-x-2">
            <div
              class="w-8 h-8 rounded-lg flex items-center justify-center shrink-0"
              style="background-color: var(--theme-primary-15);"
            >
              <Loader2 v-if="isFolderTransferring" :size="18" class="text-primary animate-spin" />
              <Check v-else-if="isFolderCompleted" :size="18" class="text-emerald-600 dark:text-emerald-400" />
              <Folder v-else :size="18" class="text-primary" />
            </div>
            <div class="flex-1 min-w-0">
              <div class="text-xs font-semibold truncate">{{ getFolderName(selectedFolderPath) }}</div>
              <div class="text-[10px] text-slate-500 truncate">
                <template v-if="isFolderTransferring">
                  {{ t("miniTransfer.sendingFolderProgress", { pct: folderProgress, speed: folderSpeed ? `(${formatBytes(folderSpeed)}/s)` : '' }) }}
                </template>
                <template v-else-if="isFolderCompleted">
                  {{ t("miniTransfer.folderDelivered") }}
                </template>
                <template v-else>
                  {{ t("miniTransfer.folderSelectedHint") }}
                </template>
              </div>
            </div>
            <button
              v-if="!isTransferring"
              @click="clearPayload"
              class="p-1 rounded hover:bg-slate-100 dark:hover:bg-slate-700 text-slate-400 hover:text-slate-600 cursor-pointer"
            >
              <X :size="14" />
            </button>
          </div>
          <!-- 文件夹上传精细进度条 -->
          <div
            v-if="isFolderTransferring"
            class="w-full bg-slate-200/60 dark:bg-slate-700/60 h-1.5 rounded-full overflow-hidden mt-2"
          >
            <div
              class="bg-primary h-full rounded-full transition-all duration-200"
              :style="{ width: `${folderProgress}%` }"
            ></div>
          </div>
          <!-- 附言文本 -->
          <div
            v-if="attachedText"
            class="mt-1.5 px-2 py-1 rounded text-[11px] flex items-center justify-between text-primary"
            style="background-color: var(--theme-primary-light); border: 1px solid var(--theme-primary-30);"
          >
            <span class="truncate">{{ t("miniTransfer.notePrefix", { text: attachedText }) }}</span>
            <button v-if="!isTransferring" @click="attachedText = ''" class="text-slate-400 hover:text-slate-600 ml-1">
              <X :size="12" />
            </button>
          </div>
        </div>

        <!-- 3.3 文件列表待发展示 -->
        <div v-else-if="selectedFiles.length > 0 || attachedText" class="flex-1 flex flex-col overflow-hidden">
          <div class="flex items-center justify-between pb-1 border-b border-slate-100 dark:border-slate-700/60 shrink-0 text-[10px] text-slate-500 font-medium">
            <span>{{ t("miniTransfer.pendingContentHeader", { count: selectedFiles.length, noteSuffix: attachedText ? t('miniTransfer.noteSuffix') : '' }) }}</span>
            <button
              v-if="!isTransferring"
              @click="clearPayload"
              class="text-rose-500 hover:underline cursor-pointer"
            >
              {{ t("miniTransfer.clearAll") }}
            </button>
            <button
              v-else
              @click="abortTransfer"
              class="text-rose-500 hover:underline cursor-pointer font-medium"
              :title="t('miniTransfer.cancelTransferTip')"
            >
              {{ t("miniTransfer.cancelTransfer") }}
            </button>
          </div>
          <div ref="fileListContainerRef" class="flex-1 overflow-y-auto space-y-1.5 pt-1 pr-0.5 custom-scrollbar">
            <!-- 附言文本条目 -->
            <div
              v-if="attachedText"
              class="px-2 py-1 rounded text-[11px] flex items-center justify-between text-primary"
              style="background-color: var(--theme-primary-light); border: 1px solid var(--theme-primary-30);"
            >
              <div class="flex items-center space-x-1.5 truncate">
                <FileSignature :size="13" class="shrink-0 text-primary" />
                <span class="truncate">{{ t("miniTransfer.messagePrefix", { text: attachedText }) }}</span>
              </div>
              <button v-if="!isTransferring" @click="attachedText = ''" class="text-slate-400 hover:text-slate-600 ml-1">
                <X :size="12" />
              </button>
            </div>

            <!-- 文件项列表（支持背景进度、百分比、速度以及传输时自动滚动） -->
            <div
              v-for="(f, idx) in selectedFiles"
              :key="idx"
              :ref="(el) => setFileItemRef(el, idx)"
              class="relative flex flex-col justify-center text-xs py-1.5 px-2 rounded-md transition-all overflow-hidden border border-transparent"
              :class="{
                'bg-slate-50/80 dark:bg-slate-800/40 hover:bg-slate-100/80': f.status !== 'uploading' && f.status !== 'completed' && f.status !== 'failed',
                'bg-emerald-50/60 dark:bg-emerald-950/30 border-emerald-300/40 dark:border-emerald-700/40 shadow-sm': f.status === 'uploading',
                'bg-emerald-50/40 dark:bg-emerald-950/20': f.status === 'completed',
                'bg-rose-50/60 dark:bg-rose-950/30 border-rose-300/40': f.status === 'failed',
              }"
            >
              <!-- 传输背景进度填充 (纯背景进度，从左向右平滑充填) -->
              <div
                v-if="f.status === 'uploading'"
                class="absolute left-0 top-0 bottom-0 pointer-events-none transition-all duration-200"
                style="background-color: var(--theme-primary-20);"
                :style="{ width: `${f.progress || 0}%` }"
              ></div>

              <!-- 文件主信息行 -->
              <div class="relative z-10 flex items-center justify-between min-w-0">
                <div class="flex items-center space-x-1.5 truncate min-w-0 flex-1">
                  <!-- 图标：上传中保持常规文件图标（去除转圈），完成显示勾选，失败显示警告 -->
                  <Check v-if="f.status === 'completed'" :size="13" class="shrink-0 text-emerald-600 dark:text-emerald-400" />
                  <AlertCircle v-else-if="f.status === 'failed'" :size="13" class="shrink-0 text-rose-500" />
                  <Folder v-else-if="f.isDir" :size="13" class="shrink-0 text-primary" />
                  <FileText v-else :size="13" class="shrink-0 text-primary" />

                  <span class="truncate font-medium text-slate-700 dark:text-slate-200" :title="f.name">{{ f.name }}</span>
                </div>

                <!-- 右侧状态/大小/速度/删除 -->
                <div class="flex items-center space-x-1.5 shrink-0 ml-2">
                  <!-- 上传中：显示速度和百分比 -->
                  <template v-if="f.status === 'uploading'">
                    <span v-if="f.speed" class="text-[10px] text-primary/80 font-mono">{{ formatBytes(f.speed) }}/s</span>
                    <span class="text-[10px] font-bold text-primary font-mono tabular-nums">{{ f.progress || 0 }}%</span>
                  </template>

                  <!-- 已完成 -->
                  <template v-else-if="f.status === 'completed'">
                    <span class="text-[10px] text-emerald-600 dark:text-emerald-400 font-medium">{{ t("miniTransfer.delivered") }}</span>
                  </template>

                  <!-- 失败 -->
                  <template v-else-if="f.status === 'failed'">
                    <span class="text-[10px] text-rose-500 font-medium" :title="f.error || t('miniTransfer.sendFailedFallback')">{{ t("miniTransfer.failedShort") }}</span>
                  </template>

                  <!-- 常态：显示文件大小或文件夹标记 -->
                  <template v-else>
                    <span class="text-[10px] text-slate-400 font-mono">{{ f.isDir ? t('miniTransfer.folderTag') : formatBytes(f.size) }}</span>
                    <button
                      v-if="!isTransferring"
                      @click="removeFile(idx)"
                      class="text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 cursor-pointer"
                      :title="t('common.remove')"
                    >
                      <X :size="12" />
                    </button>
                  </template>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- 3.4 空状态引导提示 -->
        <div v-else class="nature-transfer-drop-hint flex flex-1 flex-col items-center justify-center">
          <UploadCloud :size="20" class="text-primary mb-1" />
          <span class="text-[11px] text-slate-500 dark:text-slate-400">{{ t("miniTransfer.dropHintShort") }}</span>
        </div>
      </div>

      <div class="nature-transfer-actions flex flex-wrap items-center gap-1 shrink-0">
        <button
          @click="pickFiles"
          class="nature-transfer-option"
          :class="selectedFiles.length > 0 ? 'nature-transfer-option-active' : ''"
        >
          <FileText :size="18" class="text-primary" />
          <span class="text-xs font-medium">{{ t("miniTransfer.pickFile") }}</span>
        </button>

        <button
          @click="pickFolder"
          class="nature-transfer-option"
          :class="selectedFolderPath ? 'nature-transfer-option-active' : ''"
        >
          <Folder :size="18" class="text-primary" />
          <span class="text-xs font-medium">{{ t("miniTransfer.pickFolder") }}</span>
        </button>

        <button
          @click="enterTextMode"
          class="nature-transfer-option"
          :class="isEditingText || attachedText ? 'nature-transfer-option-active' : ''"
        >
          <FileSignature :size="18" class="text-primary" />
          <span class="text-xs font-medium">{{ t("miniTransfer.textBtn") }}</span>
        </button>

        <button
          @click="fetchClipboard"
          class="nature-transfer-option"
          :title="t('miniTransfer.clipboardTip')"
        >
          <ClipboardPaste :size="18" class="text-primary" />
          <span class="text-xs font-medium">{{ t("miniTransfer.clipboardBtn") }}</span>
        </button>
      </div>

      <!-- 4. 附近在线设备列表（占满剩余垂直空间，玉质通透毛玻璃卡片） -->
      <div class="nature-transfer-devices flex min-h-0 flex-col">
        <!-- 标题与状态反馈 -->
        <div class="flex items-center justify-between mb-2 shrink-0">
          <div class="flex items-center space-x-1.5 text-xs font-bold text-slate-700 dark:text-slate-200">
            <span>{{ t("miniTransfer.nearbyDevices") }}</span>
            <span v-if="onlinePeers.length" class="text-xs font-normal tabular-nums text-slate-500 dark:text-slate-400">
              {{ t("miniTransfer.onlineCount", { count: onlinePeers.length }) }}
            </span>
          </div>

          <!-- 状态与报错提示 -->
          <div v-if="feedbackMessage" class="truncate max-w-[200px] text-right">
            <span
              class="text-[11px] font-medium"
              :class="isSuccessFeedback ? 'text-primary' : 'text-rose-500'"
              :title="feedbackMessage"
            >
              {{ feedbackMessage }}
            </span>
          </div>
        </div>

        <!-- 设备列表 -->
        <div class="min-h-0 max-h-[220px] overflow-y-auto space-y-1 pr-0.5">
          <div
            v-if="onlinePeers.length === 0"
            class="nature-transfer-empty flex items-center gap-2 py-2 text-slate-500 dark:text-slate-400"
          >
            <RefreshCw v-if="isRefreshing" :size="14" class="animate-spin" />
            <span class="text-xs">{{ isRefreshing ? t('miniTransfer.searchingDevices') : t('miniTransfer.noOnlineDevices') }}</span>
          </div>

          <div
            v-for="peer in onlinePeers"
            :key="peer.id"
            @click="dispatchToPeer(peer)"
            class="nature-transfer-peer group flex w-full items-center justify-between rounded-lg p-2 text-left transition-colors cursor-pointer"
            :class="[
              uploadingPeerId === peer.id
                ? 'border-primary bg-primary/15 dark:bg-primary-950/40'
                : ''
            ]"
          >
            <div class="flex items-center space-x-2.5 min-w-0">
              <div
                class="w-9 h-9 rounded-lg flex items-center justify-center shrink-0 relative text-primary dark:text-primary-accent"
                :style="{ backgroundColor: uploadingPeerId === peer.id ? '#ffffff' : 'var(--theme-primary-15)' }"
              >
                <div
                  v-if="uploadingPeerId === peer.id"
                  class="w-5 h-5 border-2 border-primary border-t-transparent rounded-full animate-spin"
                ></div>
                <component v-else :is="getDeviceIcon(peer.os_type)" :size="18" />
                <span
                  class="absolute -bottom-0.5 -right-0.5 w-2.5 h-2.5 rounded-full border-2 border-white dark:border-slate-800 bg-primary"
                  :title="t('miniTransfer.onlineConnectedTip')"
                ></span>
              </div>
              <div class="min-w-0">
                <div class="text-xs font-bold text-slate-800 dark:text-slate-100 truncate">
                  {{ peer.remark || peer.name }}
                </div>
                <div class="text-[10px] text-slate-400 font-mono truncate">
                  {{ peer.ip }}:{{ peer.port }}
                </div>
              </div>
            </div>

            <!-- 点击发送胶囊 -->
            <div class="shrink-0 ml-2">
              <span
                v-if="uploadingPeerId === peer.id"
                @click.stop="abortTransfer"
                class="text-[10px] font-semibold text-primary hover:text-rose-500 transition-colors cursor-pointer"
                :title="t('miniTransfer.sendingCancelTip')"
              >
                {{ t("miniTransfer.sendingCancelBtn") }}
              </span>
              <span
                v-else
                class="send-action-pill text-[10px] font-semibold px-2.5 py-1 rounded-full text-primary dark:text-primary-accent group-hover:bg-primary group-hover:text-white transition-all shadow-xs"
              >
                {{ t("miniTransfer.clickToSend") }}
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- 5. 传输历史模态对话框 (Dialog) -->
    <Dialog
      v-model:visible="isHistoryVisible"
      modal
      :style="{ width: '360px', maxHeight: '520px' }"
      class="text-xs"
    >
      <template #header>
        <div class="flex items-center justify-between flex-1 mr-2">
          <span class="font-bold text-sm text-slate-800 dark:text-slate-100">{{ t("miniTransfer.historyTip") }}</span>
          <button
            v-if="historyList.length > 0"
            @click="clearAllHistory"
            class="text-[11px] text-slate-400 hover:text-rose-500 hover:bg-rose-50 dark:hover:bg-rose-950/30 px-1.5 py-0.5 rounded transition-colors cursor-pointer flex items-center space-x-1"
            :title="t('miniTransfer.clearAllHistoryTip')"
          >
            <Trash2 :size="12" />
            <span>{{ t("transfer.clearHistory") }}</span>
          </button>
        </div>
      </template>
      <div class="space-y-2 max-h-[380px] overflow-y-auto pr-1 custom-scrollbar">
        <div v-if="historyList.length === 0" class="py-8 text-center text-slate-400">
          <Inbox :size="32" class="mx-auto mb-1.5 text-slate-300" />
          <p class="text-xs">{{ t("miniTransfer.noHistory") }}</p>
        </div>

        <div
          v-for="item in historyList"
          :key="item.id"
          class="p-2.5 bg-slate-50 border border-slate-200/80 rounded-lg flex flex-col space-y-1"
        >
          <div class="flex items-center justify-between text-[11px]">
            <div class="flex items-center space-x-1.5 font-semibold">
              <span
                class="px-1.5 py-0.5 rounded text-[10px]"
                :class="item.direction === 'send' ? 'bg-emerald-100 text-emerald-800' : 'bg-sky-100 text-sky-800'"
              >
                {{ item.direction === 'send' ? t('miniTransfer.dirSend') : t('miniTransfer.dirReceive') }}
              </span>
              <span class="truncate max-w-[120px]">{{ item.peer_name || t('miniTransfer.lanDeviceFallback') }}</span>
            </div>
            <div class="flex items-center space-x-1.5">
              <span class="text-[10px] text-slate-400 font-mono">{{ formatTime(item.created_at) }}</span>
              <button
                @click="deleteHistoryItem(item.id, $event)"
                class="p-0.5 text-slate-400 hover:text-rose-500 hover:bg-rose-50 dark:hover:bg-rose-950/30 rounded transition-colors cursor-pointer"
                :title="t('miniTransfer.deleteRecordTip')"
              >
                <X :size="12" />
              </button>
            </div>
          </div>

          <!-- 文本留言项 -->
          <div
            v-if="item.item_type === 'text' || item.text_content"
            class="p-1.5 bg-[#F1F8F6] rounded flex items-center justify-between text-xs text-[#004D40]"
          >
            <span class="truncate">{{ item.text_content || item.file_name }}</span>
            <button
              @click="copyText(item.text_content || item.file_name)"
              class="p-1 text-[#00796B] hover:bg-black/5 rounded cursor-pointer"
              :title="t('miniTransfer.copyTextTip')"
            >
              <Copy :size="12" />
            </button>
          </div>

          <!-- 物理文件项 -->
          <div v-else class="flex items-center justify-between text-xs">
            <div class="flex items-center space-x-1.5 truncate">
              <FileText :size="13" class="text-slate-500 shrink-0" />
              <span class="truncate font-medium">{{ item.file_name }}</span>
            </div>
            <div class="flex items-center space-x-1 shrink-0 ml-2">
              <span class="text-[10px] text-slate-400 font-mono">{{ formatBytes(item.file_size) }}</span>
              <button
                v-if="item.local_path"
                @click="openInExplorer(item.local_path)"
                class="p-1 text-slate-500 hover:text-emerald-700 hover:bg-slate-200 rounded cursor-pointer"
                :title="t('miniTransfer.revealInFolderTip')"
              >
                <FolderOpen :size="12" />
              </button>
            </div>
          </div>
        </div>
      </div>
    </Dialog>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, watch, nextTick } from "vue";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();
import {
  Maximize2,
  History,
  RefreshCw,
  X,
  FileText,
  Folder,
  FileSignature,
  ClipboardPaste,
  UploadCloud,
  Laptop,
  Smartphone,
  HardDrive,
  Monitor,
  Copy,
  FolderOpen,
  Inbox,
  Trash2,
  Loader2,
  Check,
  AlertCircle,
} from "lucide-vue-next";
import Dialog from "primevue/dialog";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { DeviceModel } from "../../../../core/types";
import { formatBytes } from "../../../../core/utils/format";

const props = withDefaults(
  defineProps<{
    fn: AppFunctionContext;
    isModal?: boolean;
    initialPaths?: string[];
    isExternalDragging?: boolean;
  }>(),
  {
    isModal: false,
    initialPaths: () => [],
    isExternalDragging: false,
  }
);

const emit = defineEmits<{
  (e: "close"): void;
}>();

function handleClose() {
  if (props.isModal) {
    emit("close");
  } else {
    props.fn.window.closeMini();
  }
}

interface QueuedFile {
  name: string;
  path: string;
  size: number;
  isDir?: boolean;
  status?: "pending" | "uploading" | "completed" | "failed";
  progress?: number; // 0 - 100
  speed?: number; // bytes/sec
  error?: string;
}

// 待发状态
const selectedFiles = ref<QueuedFile[]>([]);
const selectedFolderPath = ref<string | null>(null);
const attachedText = ref<string>("");
const isEditingText = ref(false);
const textInput = ref("");
const isDragging = ref(false);
const isDraggingActive = computed(() => isDragging.value || props.isExternalDragging);

// 传输执行状态与进度追踪
const uploadingPeerId = ref<string | null>(null);
const isTransferring = computed(() => uploadingPeerId.value !== null);
const currentTransferringIndex = ref<number>(-1);
const fileListContainerRef = ref<HTMLElement | null>(null);
const fileItemRefs = ref<(HTMLElement | null)[]>([]);

function setFileItemRef(el: any, idx: number) {
  if (el) {
    fileItemRefs.value[idx] = el.$el || el;
  }
}

function scrollToCurrentItem(idx: number) {
  nextTick(() => {
    const el = fileItemRefs.value[idx];
    if (el) {
      el.scrollIntoView({
        behavior: "smooth",
        block: "nearest",
      });
    }
  });
}

// 文件夹传输状态
const isFolderTransferring = ref(false);
const isFolderCompleted = ref(false);
const folderProgress = ref(0);
const folderSpeed = ref(0);

// 设备交互与反馈
const isRefreshing = ref(false);
const feedbackMessage = ref<string | null>(null);
const isSuccessFeedback = ref(true);

// 传输历史
const isHistoryVisible = ref(false);
const historyList = computed(() => props.fn.transfers.history);

// 附近在线协同设备列表 (过滤本机并严格校验在线连通状态)
const onlinePeers = computed(() => {
  const localMac = props.fn.devices.localDevice.mac_address;
  const localId = props.fn.devices.localDevice.id;

  return props.fn.devices.peers.filter((p: DeviceModel) => {
    if (p.id === localId) return false;
    if (localMac && localMac !== "00:00:00:00:00:00" && p.mac_address === localMac) {
      return false;
    }
    return p.is_online;
  });
});

let unlistenDragDrop: (() => void | Promise<void>) | null = null;
let unlistenOsDrop: (() => void) | null = null;

// 实时接收 Rust Daemon 投送进度推送
function handleWsProgress(payload: any) {
  if (!uploadingPeerId.value || !payload) return;

  const targetName = payload.file_name;
  if (targetName) {
    // 根据文件名直接在 selectedFiles 中精确查找正在上传的文件
    const curFile = selectedFiles.value.find(
      (f) => f.name === targetName && f.status === "uploading"
    );
    if (curFile) {
      if (payload.total_bytes > 0) {
        if (!curFile.size || curFile.size === 0) {
          curFile.size = payload.total_bytes;
        }
        const pct = Math.min(99, Math.round((payload.bytes_transferred / payload.total_bytes) * 100));
        curFile.progress = pct;
      }
      curFile.speed = payload.speed_bytes_sec || 0;
      return;
    }
  }

  // 文件夹模式
  if (isFolderTransferring.value) {
    if (payload.total_bytes > 0) {
      folderProgress.value = Math.min(99, Math.round((payload.bytes_transferred / payload.total_bytes) * 100));
    }
    folderSpeed.value = payload.speed_bytes_sec || 0;
  }
}

onMounted(async () => {
  void refreshPeers();

  // 注册 WebSocket 传输进度监听
  props.fn.ws.on("FileTransferProgress", handleWsProgress);

  // 1. 关键：挂载时主动向后端接口提取暂存的拖入物理文件（防竞态兜底）
  try {
    const staged = await props.fn.window.consumeDroppedPaths();
    if (staged && staged.length > 0) {
      handleDroppedPaths(staged);
    }
  } catch (_) {}

  // 2. 监听来自 Rust 窗口级的物理文件拖入事件广播
  try {
    const { listen } = await import("@tauri-apps/api/event");
    unlistenOsDrop = await listen<string[]>("os-files-dropped", (event) => {
      if (event.payload && event.payload.length > 0) {
        handleDroppedPaths(event.payload);
      }
    });
  } catch (err) {
    console.warn("Mini window os-files-dropped listen failed:", err);
  }

  // 3. 若处于独立小窗模式，注册 Webview 原生拖拽监听 (Tauri v2 Drag & Drop)
  if (!props.isModal) {
    try {
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      unlistenDragDrop = await getCurrentWebview().onDragDropEvent((event) => {
        if (event.payload.type === "enter") {
          const hasPaths = Array.isArray(event.payload.paths) && event.payload.paths.length > 0;
          isDragging.value = hasPaths;
        } else if (event.payload.type === "over") {
          // 保持 enter 阶段判定，避免非文件拖过时误亮拖拽框
        } else if (event.payload.type === "leave") {
          isDragging.value = false;
        } else if (event.payload.type === "drop") {
          isDragging.value = false;
          if (Array.isArray(event.payload.paths) && event.payload.paths.length > 0) {
            void handleDroppedPaths(event.payload.paths);
          }
        }
      });
    } catch (err) {
      console.warn("Mini window onDragDropEvent register failed:", err);
    }
  }

  // 4. 监听并接收来自灵动胶囊丢入暂存的响应式文件列表
  watch(
    () => props.fn.window.stagedDroppedPaths,
    (newPaths) => {
      if (newPaths && newPaths.length > 0) {
        handleDroppedPaths([...newPaths]);
        props.fn.window.stagedDroppedPaths = [];
      }
    },
    { immediate: true }
  );

  // 5. 每次新开独立小窗时，清空上一次的发送列表与反馈，不默认继续显示之前发送的内容（进行中的传输除外）
  if (!props.isModal) {
    watch(
      () => props.fn.window.capsuleMode,
      (newMode, oldMode) => {
        if (newMode === "hidden") {
          resetForNewOpen();
        } else if (newMode === "expanded" && oldMode === "hidden") {
          resetForNewOpen();
          void refreshPeers();
        }
      }
    );
  }
});

function resetForNewOpen() {
  isHistoryVisible.value = false;
  if (!isTransferring.value) {
    clearPayload();
  }
}

onUnmounted(() => {
  props.fn.ws.off("FileTransferProgress", handleWsProgress);
  if (unlistenDragDrop) {
    unlistenDragDrop();
    unlistenDragDrop = null;
  }
  if (unlistenOsDrop) {
    unlistenOsDrop();
    unlistenOsDrop = null;
  }
});

// 1. 刷新设备
async function refreshPeers() {
  isRefreshing.value = true;
  try {
    if (props.fn.devices.rescanPeers) {
      await props.fn.devices.rescanPeers();
    } else {
      await props.fn.devices.fetchPeers();
    }
  } finally {
    setTimeout(() => {
      isRefreshing.value = false;
    }, 400);
  }
}

// 2. 选择文件
async function pickFiles() {
  if (isTransferring.value) return;
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const result = await open({
      multiple: true,
      directory: false,
    });
    if (result) {
      const rawPaths = Array.isArray(result) ? result : [result];
      const candidatePaths = Array.from(
        new Set(rawPaths.map((p) => (p || "").trim()).filter(Boolean))
      );
      if (candidatePaths.length === 0) return;

      // 先经 Rust 核心核验文件真实存在并读取物理大小，再入列展示
      const inspectedItems = await props.fn.transfers.inspectPaths(candidatePaths);
      const validItems = inspectedItems.filter((info) => info.exists);
      if (validItems.length === 0) return;

      // 若上一批次已全部传输完成，自动开启新的一批
      if (selectedFiles.value.length > 0 && selectedFiles.value.every((f) => f.status === "completed")) {
        selectedFiles.value = [];
        fileItemRefs.value = [];
      }

      let addedCount = 0;
      for (const info of validItems) {
        if (!selectedFiles.value.some((f) => f.path === info.path)) {
          selectedFiles.value.push({
            name: info.name || info.path.split(/[/\\]/).filter(Boolean).pop() || t("miniTransfer.unnamedFile"),
            path: info.path,
            size: info.size,
            isDir: info.is_dir,
            status: "pending",
            progress: 0,
          });
          addedCount++;
        }
      }

      if (addedCount > 0) {
        selectedFolderPath.value = null;
        isEditingText.value = false;
        feedbackMessage.value = t("miniTransfer.addedFilesFeedback", { count: addedCount });
        isSuccessFeedback.value = true;
      }
    }
  } catch (e) {
    console.warn("pickFiles failed:", e);
  }
}

// 3. 选择文件夹
async function pickFolder() {
  if (isTransferring.value) return;
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const result = await open({
      directory: true,
      multiple: false,
    });
    if (result && typeof result === "string") {
      selectedFolderPath.value = result;
      selectedFiles.value = [];
      fileItemRefs.value = [];
      isEditingText.value = false;
      isFolderCompleted.value = false;
      folderProgress.value = 0;
      feedbackMessage.value = t("miniTransfer.selectedFolderFeedback", { name: getFolderName(result) });
      isSuccessFeedback.value = true;
    }
  } catch (e) {
    console.warn("pickFolder failed:", e);
  }
}

// 4. 文本模式切换
function enterTextMode() {
  textInput.value = attachedText.value;
  isEditingText.value = true;
}

function confirmTextEdit() {
  const text = textInput.value.trim();
  attachedText.value = text;
  isEditingText.value = false;
  if (text) {
    feedbackMessage.value = t("miniTransfer.recordedNoteFeedback", { len: text.length });
    isSuccessFeedback.value = true;
  }
}

function cancelTextEdit() {
  isEditingText.value = false;
}

// 5. 提取剪贴板内容（仅放行真实存在的剪贴板文件、有效截图文件或非空文本）
async function fetchClipboard() {
  if (isTransferring.value) return;
  try {
    const data = await props.fn.transfers.fetchClipboardContent();
    if (!data || data.content_type === "empty") {
      feedbackMessage.value = t("miniTransfer.clipboardEmptyFeedback");
      isSuccessFeedback.value = false;
      return;
    }

    if (data.content_type === "files" && Array.isArray(data.files) && data.files.length > 0) {
      const candidatePaths = Array.from(
        new Set(data.files.map((p: string) => (p || "").trim()).filter(Boolean))
      );
      if (candidatePaths.length === 0) return;

      const inspectedItems = await props.fn.transfers.inspectPaths(candidatePaths);
      const validItems = inspectedItems.filter((info) => info.exists);
      if (validItems.length === 0) {
        feedbackMessage.value = t("miniTransfer.clipboardNoValidFiles");
        isSuccessFeedback.value = false;
        return;
      }

      if (selectedFiles.value.length > 0 && selectedFiles.value.every((f) => f.status === "completed")) {
        selectedFiles.value = [];
        fileItemRefs.value = [];
      }

      let addedCount = 0;
      for (const info of validItems) {
        if (!selectedFiles.value.some((f) => f.path === info.path)) {
          selectedFiles.value.push({
            name: info.name || info.path.split(/[/\\]/).filter(Boolean).pop() || t("miniTransfer.unnamedFile"),
            path: info.path,
            size: info.size,
            isDir: info.is_dir,
            status: "pending",
            progress: 0,
          });
          addedCount++;
        }
      }

      if (addedCount > 0) {
        selectedFolderPath.value = null;
        isEditingText.value = false;
        feedbackMessage.value = t("miniTransfer.appendedClipboardFiles", { count: addedCount });
        isSuccessFeedback.value = true;
      }
    } else if (data.content_type === "image" && data.file_path) {
      const inspected = await props.fn.transfers.inspectPaths([data.file_path]);
      const validImg = inspected.find((info) => info.exists && !info.is_dir);
      if (!validImg) {
        feedbackMessage.value = t("miniTransfer.clipboardImgExpired");
        isSuccessFeedback.value = false;
        return;
      }

      if (selectedFiles.value.length > 0 && selectedFiles.value.every((f) => f.status === "completed")) {
        selectedFiles.value = [];
        fileItemRefs.value = [];
      }

      if (!selectedFiles.value.some((f) => f.path === validImg.path)) {
        selectedFiles.value.push({
          name: data.file_name || validImg.name || t("miniTransfer.screenshotFilename"),
          path: validImg.path,
          size: validImg.size || data.file_size || 0,
          isDir: false,
          status: "pending",
          progress: 0,
        });
      }
      selectedFolderPath.value = null;
      isEditingText.value = false;
      feedbackMessage.value = t("miniTransfer.appendedClipboardImg");
      isSuccessFeedback.value = true;
    } else if (data.content_type === "text" && typeof data.text === "string" && data.text.trim().length > 0) {
      attachedText.value = data.text;
      textInput.value = data.text;
      feedbackMessage.value = t("miniTransfer.gotClipboardText", { len: data.text.length });
      isSuccessFeedback.value = true;
    }
  } catch (e) {
    feedbackMessage.value = t("miniTransfer.readClipboardFailed");
    isSuccessFeedback.value = false;
  }
}

// 6. 统一处理拖拽加入的操作系统真实物理文件/目录路径
// 严格先经 Rust 后端 inspectPaths 核验是否为真实物理文件/文件夹，非文件一律丢弃，列表保持为空
const inFlightInspectPaths = new Set<string>();

async function handleDroppedPaths(paths: string[]) {
  if (isTransferring.value || !paths || paths.length === 0) return;

  const candidatePaths = Array.from(
    new Set(paths.map((p) => (typeof p === "string" ? p.trim() : "")).filter(Boolean))
  ).filter((p) => !inFlightInspectPaths.has(p));

  if (candidatePaths.length === 0) return;

  for (const p of candidatePaths) {
    inFlightInspectPaths.add(p);
  }

  try {
    const inspectedItems = await props.fn.transfers.inspectPaths(candidatePaths);
    const validItems = (inspectedItems || []).filter((info) => info.exists);

    // 拖入内容不含任何真实物理文件或目录，直接忽略，列表保持为空
    if (validItems.length === 0) {
      return;
    }

    // 若上一批次已全部传输完成，新拖入有效文件时再自动清空旧列表开启新一批
    if (selectedFiles.value.length > 0 && selectedFiles.value.every((f) => f.status === "completed")) {
      selectedFiles.value = [];
      fileItemRefs.value = [];
    }

    // 单项拖入且为文件夹，且当前列表为空时，直接进入文件夹整体投送模式
    if (
      validItems.length === 1 &&
      validItems[0].is_dir &&
      selectedFiles.value.length === 0
    ) {
      selectedFolderPath.value = validItems[0].path;
      isEditingText.value = false;
      isFolderCompleted.value = false;
      feedbackMessage.value = t("miniTransfer.selectedFolderFeedback", { name: validItems[0].name });
      isSuccessFeedback.value = true;
      return;
    }

    let addedCount = 0;
    for (const info of validItems) {
      if (!selectedFiles.value.some((item) => item.path === info.path)) {
        selectedFiles.value.push({
          name: info.name || info.path.split(/[/\\]/).filter(Boolean).pop() || t("miniTransfer.unnamedFile"),
          path: info.path,
          size: info.size,
          isDir: info.is_dir,
          status: "pending",
          progress: 0,
        });
        addedCount++;
      }
    }

    if (addedCount > 0) {
      selectedFolderPath.value = null;
      isEditingText.value = false;
      isFolderCompleted.value = false;
      feedbackMessage.value = t("miniTransfer.appendedDroppedItems", { count: addedCount });
      isSuccessFeedback.value = true;
    }
  } catch (err) {
    console.warn("[NatureMiniTransferWindow] inspectPaths failed:", err);
  } finally {
    for (const p of candidatePaths) {
      inFlightInspectPaths.delete(p);
    }
  }
}

// 仅当 HTML5 拖拽包含文件时才高亮拖放区，避免普通网页文字拖过时误亮
function handleDragOver(event: DragEvent) {
  const types = event.dataTransfer?.types;
  const hasFiles = !!types && Array.from(types).includes("Files");
  isDragging.value = hasFiles;
}

// 兼容 HTML5 DOM 拖拽降级（严格仅放行带真实本地路径的文件，非文件保持列表为空）
function handleDrop(event: DragEvent) {
  isDragging.value = false;
  if (!event.dataTransfer?.files || event.dataTransfer.files.length === 0) return;

  const files = Array.from(event.dataTransfer.files);
  const paths: string[] = [];
  for (const f of files) {
    const filePath = (f as any).path;
    if (typeof filePath === "string" && filePath.trim().length > 0) {
      paths.push(filePath.trim());
    }
  }
  if (paths.length > 0) {
    void handleDroppedPaths(paths);
  }
}

// 侦听外部或父级模态注入的初始文件列表
watch(
  () => props.initialPaths,
  (newPaths) => {
    if (newPaths && newPaths.length > 0) {
      handleDroppedPaths(newPaths);
    }
  },
  { immediate: true }
);

// 向父组件暴露方法，支持外部直接追加拖入文件
defineExpose({
  addPaths: handleDroppedPaths,
});

function removeFile(index: number) {
  if (isTransferring.value) return;
  selectedFiles.value.splice(index, 1);
  fileItemRefs.value.splice(index, 1);
}

function clearPayload() {
  if (isTransferring.value) return;
  selectedFiles.value = [];
  selectedFolderPath.value = null;
  attachedText.value = "";
  textInput.value = "";
  isEditingText.value = false;
  isFolderCompleted.value = false;
  isFolderTransferring.value = false;
  folderProgress.value = 0;
  folderSpeed.value = 0;
  currentTransferringIndex.value = -1;
  fileItemRefs.value = [];
  feedbackMessage.value = null;
}

function abortTransfer() {
  uploadingPeerId.value = null;
  isFolderTransferring.value = false;
  for (const f of selectedFiles.value) {
    if (f.status === "uploading" || f.status === "pending") {
      f.status = "failed";
      f.error = t("miniTransfer.cancelledStatus");
    }
  }
  feedbackMessage.value = t("miniTransfer.cancelledFeedback");
  isSuccessFeedback.value = false;
}

function getFolderName(pathStr: string) {
  return pathStr.split(/[/\\]/).filter(Boolean).pop() || pathStr;
}

function getDeviceIcon(osType?: string) {
  const os = (osType || "").toLowerCase();
  if (os.includes("mac") || os.includes("darwin") || os.includes("win")) {
    return Laptop;
  }
  if (os.includes("android") || os.includes("ios") || os.includes("mobile")) {
    return Smartphone;
  }
  if (os.includes("nas") || os.includes("linux") || os.includes("server")) {
    return HardDrive;
  }
  return Monitor;
}

// 7. 投送给对端设备（默认 3 并发传输管道，单项失败不中断后续传输）
async function dispatchToPeer(peer: DeviceModel) {
  if (isTransferring.value) return;

  if (isEditingText.value) {
    confirmTextEdit();
  }

  const hasFolder = !!selectedFolderPath.value;
  const hasFiles = selectedFiles.value.length > 0;
  const hasText = !!attachedText.value.trim();

  if (!hasFolder && !hasFiles && !hasText) {
    feedbackMessage.value = t("miniTransfer.selectBeforeSend");
    isSuccessFeedback.value = false;
    return;
  }

  uploadingPeerId.value = peer.id;
  feedbackMessage.value = t("miniTransfer.sendingFeedback");
  isSuccessFeedback.value = true;
  isFolderCompleted.value = false;

  // 初始化所有文件的传输状态为 pending
  for (const f of selectedFiles.value) {
    f.status = "pending";
    f.progress = 0;
    f.speed = 0;
    f.error = undefined;
  }

  const groupId = `grp_${Date.now()}_${Math.floor(Math.random() * 10000)}`;
  const localMac = props.fn.devices.localDevice.mac_address;
  const localName = props.fn.devices.localDevice.remark || props.fn.devices.localDevice.name;
  const peerName = peer.remark || peer.name;

  let successCount = 0;
  let failCount = 0;

  try {
    // 7.1 投送文件夹
    if (hasFolder) {
      isFolderTransferring.value = true;
      folderProgress.value = 0;
      folderSpeed.value = 0;
      try {
        await props.fn.transfers.sendTransfer({
          targetIp: peer.ip,
          targetPort: peer.port,
          filePath: selectedFolderPath.value!,
          clientMac: localMac,
          clientName: localName,
          peerName,
          groupId,
        });
        isFolderCompleted.value = true;
        folderProgress.value = 100;
        successCount++;
      } catch (folderErr: any) {
        console.error("Send folder error:", folderErr);
        failCount++;
        feedbackMessage.value = t("miniTransfer.folderSendFailed", { err: folderErr.message || t("miniTransfer.unknownError") });
        isSuccessFeedback.value = false;
      } finally {
        isFolderTransferring.value = false;
      }
    }

    // 7.2 默认 3 并发投送文件列表（遇到单项失败不中断后续传输）
    if (hasFiles) {
      const concurrency = 3;
      let nextIndex = 0;

      async function worker() {
        while (nextIndex < selectedFiles.value.length) {
          const i = nextIndex++;
          const f = selectedFiles.value[i];
          if (!f) break;

          f.status = "uploading";
          f.progress = 0;
          f.speed = 0;

          // 自动平滑滚动可视区域以对齐当前开始传输的项
          scrollToCurrentItem(i);

          try {
            await props.fn.transfers.sendTransfer({
              targetIp: peer.ip,
              targetPort: peer.port,
              filePath: f.path,
              clientMac: localMac,
              clientName: localName,
              peerName,
              groupId,
            });
            f.status = "completed";
            f.progress = 100;
            f.speed = 0;
            successCount++;
          } catch (itemErr: any) {
            console.error(`Send file [${f.name}] failed:`, itemErr);
            f.status = "failed";
            f.error = itemErr.message || t("miniTransfer.sendFailedFallback");
            failCount++;
            // 失败后不抛出，继续执行后续待传项
          }
        }
      }

      const activeWorkers = Array.from(
        { length: Math.min(concurrency, selectedFiles.value.length) },
        () => worker()
      );
      await Promise.all(activeWorkers);
    }

    // 7.3 投送文本留言
    if (hasText) {
      const now = new Date();
      const timeStr = `${String(now.getHours()).padStart(2, "0")}${String(now.getMinutes()).padStart(2, "0")}${String(now.getSeconds()).padStart(2, "0")}`;
      try {
        await props.fn.transfers.writeTextToTarget({
          targetEndpoint: `http://${peer.ip}:${peer.port}`,
          fileName: t("miniTransfer.textNoteFilename", { time: timeStr }),
          textContent: attachedText.value,
          clientMac: localMac,
          clientName: localName,
          peerName,
          groupId,
        });
        successCount++;
      } catch (textErr: any) {
        console.error("Send text error:", textErr);
        failCount++;
        feedbackMessage.value = t("miniTransfer.textSendFailed", { err: textErr.message || t("miniTransfer.unknownError") });
        isSuccessFeedback.value = false;
      }
    }

    // 汇总传输结果
    if (failCount === 0) {
      feedbackMessage.value = t("miniTransfer.allDeliveredTo", { peer: peerName });
      isSuccessFeedback.value = true;
    } else if (successCount > 0) {
      feedbackMessage.value = t("miniTransfer.partialDelivered", { ok: successCount, fail: failCount });
      isSuccessFeedback.value = false;
    } else {
      feedbackMessage.value = t("miniTransfer.allFailed", { fail: failCount });
      isSuccessFeedback.value = false;
    }
  } catch (err: any) {
    console.error("dispatchToPeer overall error:", err);
    feedbackMessage.value = t("miniTransfer.sendFailedWithErr", { err: err.message || t("miniTransfer.networkError") });
    isSuccessFeedback.value = false;
  } finally {
    uploadingPeerId.value = null;
    isFolderTransferring.value = false;
  }
}

// 8. 传输历史
async function openHistoryDialog() {
  isHistoryVisible.value = true;
  await props.fn.transfers.fetchHistory(50);
}

async function deleteHistoryItem(id: string, event?: Event) {
  event?.stopPropagation();
  await props.fn.transfers.deleteHistory(id);
}

async function clearAllHistory() {
  if (historyList.value.length === 0) return;
  await props.fn.transfers.clearHistory();
}

function formatTime(timestampSec: number) {
  if (!timestampSec) return "";
  const d = new Date(timestampSec * 1000);
  return `${d.getMonth() + 1}/${d.getDate()} ${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    feedbackMessage.value = t("miniTransfer.copiedTextFeedback");
    isSuccessFeedback.value = true;
  } catch (_) {}
}

async function openInExplorer(path: string) {
  await props.fn.explorer.openInExplorer(path);
}
</script>

<style scoped>
.send-action-pill {
  background-color: var(--theme-primary-light);
  border: 1px solid var(--theme-primary-30);
}
.group:hover .send-action-pill {
  background-color: var(--theme-primary);
  border-color: var(--theme-primary);
  color: #ffffff;
}

.custom-scrollbar::-webkit-scrollbar {
  width: 4px;
}
.custom-scrollbar::-webkit-scrollbar-track {
  background: transparent;
}
.custom-scrollbar::-webkit-scrollbar-thumb {
  background: rgba(0, 0, 0, 0.15);
  border-radius: 4px;
}
.custom-scrollbar::-webkit-scrollbar-thumb:hover {
  background: rgba(0, 0, 0, 0.25);
}
</style>
