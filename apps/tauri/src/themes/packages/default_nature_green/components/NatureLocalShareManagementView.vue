<template>
  <div class="h-full space-y-5 overflow-y-auto p-5 select-none">
    <!-- ==================== 模块 2：共享空间目录与权限 ==================== -->
    <section
      class="relative"
      @dragover="handleShareDragOver"
      @dragleave="handleShareDragLeave"
      @drop.prevent="handleDropFolder"
    >
      <div
        v-if="isDragging"
        class="pointer-events-none absolute inset-0 z-10 grid place-items-center rounded-xl border border-dashed border-primary bg-primary-light text-sm font-semibold text-primary dark:bg-slate-800"
      >
        {{ t("localShare.dropZoneTitle") }}
      </div>
      <div class="flex items-center justify-between mb-3">
        <div class="flex items-center space-x-2">
          <div class="w-7 h-7 rounded-lg bg-primary/10 text-primary flex items-center justify-center shrink-0">
            <Share2 :size="16" />
          </div>
          <h3 class="text-base font-medium text-slate-800 dark:text-slate-100">{{ t("localShare.sharedDirsTitle") }}</h3>
          <div
            v-tooltip.top="t('localShare.sharedDirsTip')"
            class="w-4 h-4 rounded-full bg-slate-100 dark:bg-slate-800 border border-slate-300 dark:border-slate-600 hover:border-primary hover:bg-primary/10 text-slate-400 hover:text-primary flex items-center justify-center transition-colors cursor-help shrink-0 ml-1"
          >
            <span class="text-xs font-medium leading-none select-none">!</span>
          </div>
        </div>

        <Button
          size="small"
          class="px-3.5 py-1.5 rounded-xl text-xs font-medium flex items-center space-x-1.5"
          @click="pickAndAddShare"
        >
          <Plus :size="14" />
          <span>{{ t("localShare.selectFolderToShare") }}</span>
        </Button>
      </div>

      <!-- 共享文件夹列表为空 -->
      <div
        v-if="fn.explorer.sharedDirs.length === 0"
        class="nature-share-empty flex flex-col items-center justify-center rounded-xl border border-dashed px-4 py-10 text-center"
      >
        <FolderPlus :size="36" class="text-slate-300 dark:text-slate-600 mb-2" />
        <p class="text-sm font-medium text-slate-600 dark:text-slate-300 mb-1">{{ t("localShare.noSharesTitle") }}</p>
        <p class="text-xs text-slate-500 mb-3.5">{{ t("localShare.noSharesDesc") }}</p>
        <Button size="small" outlined class="text-xs px-4 py-1.5 flex items-center space-x-1.5" @click="pickAndAddShare">
          <FolderPlus :size="14" />
          <span>{{ t("localShare.pickNow") }}</span>
        </Button>
      </div>

      <!-- 共享文件夹卡片网格 (对齐 Flutter 350x138 黄金比例卡片设计) -->
      <div v-else class="nature-share-grid grid gap-3">
        <div
          v-for="share in fn.explorer.sharedDirs"
          :key="share.path"
          class="nature-share-card flex cursor-pointer flex-col justify-between space-y-3 rounded-xl border p-4"
          @click="browseInto(share.path)"
        >
          <!-- 上半部分：文件夹名、路径与只读/写入胶囊切换 -->
          <div class="flex items-start justify-between">
            <div class="flex items-center space-x-3 min-w-0 pr-2">
              <div
                class="w-10 h-10 rounded-xl flex items-center justify-center shrink-0 transition-colors"
                :class="share.is_writable ? 'bg-primary/10 text-primary' : 'bg-slate-100 dark:bg-slate-700 text-slate-400'"
              >
                <HardDrive v-if="isDriveRoot(share.path)" :size="22" class="fill-current/20" />
                <Folder v-else :size="22" class="fill-current/20" />
              </div>
              <div class="min-w-0">
                <div class="flex items-center space-x-1.5">
                  <span class="text-base font-medium text-slate-800 dark:text-slate-100 truncate" :title="formatShareDisplayName(share.path, share.name)">
                    {{ formatShareDisplayName(share.path, share.name) }}
                  </span>
                </div>
                <div class="text-xs text-slate-500 dark:text-slate-400 font-mono truncate mt-0.5" :title="share.path">
                  {{ share.path }}
                </div>
              </div>
            </div>

            <!-- 只读 / 允许写入 胶囊切片选择器 (使用 PrimeVue SelectButton) -->
            <div @click.stop class="shrink-0">
              <SelectButton
                :modelValue="share.is_writable"
                :options="writableOptions"
                optionLabel="label"
                optionValue="value"
                :allowEmpty="false"
                size="small"
                @update:modelValue="setWritable(share, $event)"
              />
            </div>
          </div>

          <!-- 下半部分：快捷操作组 -->
          <div class="flex items-center justify-end pt-1 border-t border-slate-100 dark:border-slate-700/60 text-xs" @click.stop>
            <div class="flex items-center space-x-2 shrink-0">
              <!-- 转为仅本机私密索引 -->
              <Button
                v-tooltip.top="t('localSpace.switchToPrivateBtn')"
                text
                rounded
                severity="secondary"
                size="small"
                class="w-7 h-7 !p-0 flex items-center justify-center text-slate-500 dark:text-slate-300 bg-slate-100/80 dark:bg-slate-700/60 hover:bg-primary/15 hover:text-primary dark:hover:text-primary transition-colors"
                @click="toggleVisibility(share, false)"
              >
                <Lock :size="13" class="shrink-0" />
              </Button>

              <!-- 过滤与排除规则设置 -->
              <Button
                v-tooltip.top="t('localShare.filterSettings')"
                text
                rounded
                severity="secondary"
                size="small"
                class="w-7 h-7 !p-0 flex items-center justify-center text-slate-500 dark:text-slate-300 bg-slate-100/80 dark:bg-slate-700/60 hover:bg-primary/15 hover:text-primary dark:hover:text-primary transition-colors"
                @click="openFilterModal(share)"
              >
                <Filter :size="14" class="shrink-0" />
              </Button>

              <!-- 本地打开 -->
              <Button
                v-tooltip.top="t('localShare.openFolder')"
                text
                rounded
                severity="secondary"
                size="small"
                class="w-7 h-7 !p-0 flex items-center justify-center text-slate-500 dark:text-slate-300 bg-slate-100/80 dark:bg-slate-700/60 hover:bg-primary/15 hover:text-primary dark:hover:text-primary transition-colors"
                @click="fn.explorer.openInExplorer(share.path)"
              >
                <ExternalLink :size="15" class="shrink-0" />
              </Button>

              <!-- 进入浏览 -->
              <Button
                size="small"
                rounded
                class="px-2.5 py-1 text-xs font-medium flex items-center space-x-1 whitespace-nowrap"
                @click="browseInto(share.path)"
              >
                <span>{{ t("common.browse") }}</span>
                <ChevronRight :size="13" />
              </Button>

              <!-- 移除 -->
              <Button
                text
                severity="danger"
                size="small"
                class="!p-0 text-xs font-medium hover:underline text-rose-500 whitespace-nowrap"
                :label="t('common.remove')"
                @click="askRemoveShare(share)"
              />
            </div>
          </div>
        </div>
      </div>
    </section>

    <!-- ==================== 模块 2.5：本机私密索引目录（不共享） ==================== -->
    <section
      class="relative"
      @dragover="handleIndexedDragOver"
      @dragleave="handleIndexedDragLeave"
      @drop.prevent="handleDropIndexedFolder"
    >
      <div
        v-if="isDraggingIndexed"
        class="pointer-events-none absolute inset-0 z-10 grid place-items-center rounded-xl border border-dashed border-primary bg-primary-light text-sm font-semibold text-primary dark:bg-slate-800"
      >
        {{ t("localShare.dropZoneTitle") }}
      </div>
      <div class="flex items-center justify-between mb-3">
        <div class="flex items-center space-x-2">
          <div class="w-7 h-7 rounded-lg bg-primary/10 text-primary flex items-center justify-center shrink-0">
            <Database :size="16" />
          </div>
          <h3 class="text-base font-medium text-slate-800 dark:text-slate-100">{{ t("localSpace.indexedDirsTitle") }}</h3>
          <div
            v-tooltip.top="t('localSpace.indexedDirsTip')"
            class="w-4 h-4 rounded-full bg-slate-100 dark:bg-slate-800 border border-slate-300 dark:border-slate-600 hover:border-primary hover:bg-primary/10 text-slate-400 hover:text-primary flex items-center justify-center transition-colors cursor-help shrink-0 ml-1"
          >
            <span class="text-xs font-medium leading-none select-none">!</span>
          </div>
        </div>

        <Button
          size="small"
          outlined
          class="px-3.5 py-1.5 rounded-xl text-xs font-medium flex items-center space-x-1.5"
          @click="pickAndAddIndexedDir"
        >
          <Plus :size="14" />
          <span>{{ t("localSpace.addIndexedBtn") }}</span>
        </Button>
      </div>

      <div
        v-if="fn.explorer.localIndexedDirs.length === 0"
        class="nature-share-empty flex flex-col items-center justify-center rounded-xl border border-dashed px-4 py-8 text-center"
      >
        <Database :size="32" class="text-slate-300 dark:text-slate-600 mb-2" />
        <p class="text-sm font-medium text-slate-600 dark:text-slate-300 mb-1">{{ t("localSpace.noIndexedTitle") }}</p>
        <p class="text-xs text-slate-500 mb-3">{{ t("localSpace.noIndexedDesc") }}</p>
        <Button size="small" outlined class="text-xs px-4 py-1.5 flex items-center space-x-1.5" @click="pickAndAddIndexedDir">
          <FolderPlus :size="14" />
          <span>{{ t("localSpace.addIndexedBtn") }}</span>
        </Button>
      </div>

      <div v-else class="nature-share-grid grid gap-3">
        <div
          v-for="dir in fn.explorer.localIndexedDirs"
          :key="dir.path"
          class="nature-share-card flex cursor-pointer flex-col justify-between space-y-3 rounded-xl border p-4"
          @click="browseInto(dir.path)"
        >
          <div class="flex items-start justify-between">
            <div class="flex items-center space-x-3 min-w-0 pr-2">
              <div class="w-10 h-10 rounded-xl flex items-center justify-center shrink-0 bg-primary/10 text-primary">
                <Database :size="20" />
              </div>
              <div class="min-w-0">
                <div class="flex items-center space-x-1.5">
                  <span class="text-base font-medium text-slate-800 dark:text-slate-100 truncate" :title="formatShareDisplayName(dir.path, dir.name)">
                    {{ formatShareDisplayName(dir.path, dir.name) }}
                  </span>
                </div>
                <div class="text-xs text-slate-500 dark:text-slate-400 font-mono truncate mt-0.5" :title="dir.path">
                  {{ dir.path }}
                </div>
              </div>
            </div>

            <span class="shrink-0 inline-flex items-center gap-1 px-2 py-1 rounded-lg text-[11px] font-medium bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300">
              <Lock :size="11" />
              <span>{{ t("localSpace.privateBadge") }}</span>
            </span>
          </div>

          <div class="flex items-center justify-end pt-1 border-t border-slate-100 dark:border-slate-700/60 text-xs" @click.stop>
            <div class="flex items-center space-x-2 shrink-0">
              <Button
                v-tooltip.top="t('localSpace.enableShareBtn')"
                text
                rounded
                severity="secondary"
                size="small"
                class="w-7 h-7 !p-0 flex items-center justify-center text-slate-500 dark:text-slate-300 bg-slate-100/80 dark:bg-slate-700/60 hover:bg-primary/15 hover:text-primary dark:hover:text-primary transition-colors"
                @click="toggleVisibility(dir, true)"
              >
                <Share2 :size="14" class="shrink-0" />
              </Button>

              <Button
                v-tooltip.top="t('localShare.filterSettings')"
                text
                rounded
                severity="secondary"
                size="small"
                class="w-7 h-7 !p-0 flex items-center justify-center text-slate-500 dark:text-slate-300 bg-slate-100/80 dark:bg-slate-700/60 hover:bg-primary/15 hover:text-primary dark:hover:text-primary transition-colors"
                @click="openFilterModal(dir)"
              >
                <Filter :size="14" class="shrink-0" />
              </Button>

              <Button
                v-tooltip.top="t('localShare.openFolder')"
                text
                rounded
                severity="secondary"
                size="small"
                class="w-7 h-7 !p-0 flex items-center justify-center text-slate-500 dark:text-slate-300 bg-slate-100/80 dark:bg-slate-700/60 hover:bg-primary/15 hover:text-primary dark:hover:text-primary transition-colors"
                @click="fn.explorer.openInExplorer(dir.path)"
              >
                <ExternalLink :size="15" class="shrink-0" />
              </Button>

              <Button
                size="small"
                rounded
                class="px-2.5 py-1 text-xs font-medium flex items-center space-x-1 whitespace-nowrap"
                @click="browseInto(dir.path)"
              >
                <span>{{ t("common.browse") }}</span>
                <ChevronRight :size="13" />
              </Button>

              <Button
                text
                severity="danger"
                size="small"
                class="!p-0 text-xs font-medium hover:underline text-rose-500 whitespace-nowrap"
                :label="t('common.remove')"
                @click="askRemoveShare(dir)"
              />
            </div>
          </div>
        </div>
      </div>
    </section>

    <!-- ==================== 模块 2.8：本机磁盘（免索引实时直读） ==================== -->
    <section v-if="fn.explorer.localDrives.length > 0">
      <div class="flex items-center space-x-2 mb-3">
        <div class="w-7 h-7 rounded-lg bg-primary/10 text-primary flex items-center justify-center shrink-0">
          <HardDrive :size="16" />
        </div>
        <h3 class="text-base font-medium text-slate-800 dark:text-slate-100">{{ t("localSpace.localDrivesTitle") }}</h3>
        <div
          v-tooltip.top="t('localSpace.localDrivesTip')"
          class="w-4 h-4 rounded-full bg-slate-100 dark:bg-slate-800 border border-slate-300 dark:border-slate-600 hover:border-primary hover:bg-primary/10 text-slate-400 hover:text-primary flex items-center justify-center transition-colors cursor-help shrink-0 ml-1"
        >
          <span class="text-xs font-medium leading-none select-none">!</span>
        </div>
      </div>

      <div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 gap-2.5">
        <div
          v-for="drive in fn.explorer.localDrives"
          :key="drive.path"
          @click="browseInto(drive.path)"
          class="nature-share-card flex items-center gap-3 rounded-xl border p-3 cursor-pointer hover:border-primary/40 transition-colors"
        >
          <div class="w-9 h-9 rounded-lg bg-black/[0.04] dark:bg-white/[0.06] text-slate-600 dark:text-slate-300 flex items-center justify-center shrink-0">
            <HardDrive :size="18" />
          </div>
          <div class="min-w-0 flex-1">
            <div class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate">{{ drive.name }}</div>
            <div class="text-[11px] text-slate-400 font-mono truncate">
              {{ drive.available_bytes > 0 ? t("localSpace.availableSpace", { size: formatBytes(drive.available_bytes) }) : drive.path }}
            </div>
          </div>
        </div>
      </div>
    </section>

    <section>
      <div class="nature-inbox-card flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2">
        <div class="flex min-w-0 flex-1 items-center gap-2.5">
          <Inbox :size="17" class="shrink-0 text-primary" />
          <h3 class="shrink-0 text-xs font-semibold">{{ t("localShare.inboxTitle") }}</h3>
          <span class="min-w-0 truncate text-xs text-slate-600 dark:text-slate-400" :title="fn.system.inboxDir">
            {{ fn.system.inboxDir || (fn.system.isLoaded ? t("common.empty") : t("common.loading")) }}
          </span>
        </div>
        <div class="flex items-center space-x-2 shrink-0">
          <Button
            v-if="fn.system.isCustomInbox"
            size="small"
            severity="secondary"
            text
            class="text-xs px-3 py-1.5 flex items-center space-x-1.5"
            @click="resetInboxDir"
          >
            <RotateCcw :size="13" />
            <span>{{ t("common.refresh") }}</span>
          </Button>
          <Button
            size="small"
            severity="secondary"
            outlined
            class="text-xs px-3 py-1.5 flex items-center space-x-1.5"
            @click="fn.system.openInExplorer(fn.system.inboxDir)"
          >
            <ExternalLink :size="13" />
            <span>{{ t("common.browse") }}</span>
          </Button>
          <Button
            size="small"
            severity="secondary"
            text
            class="text-xs px-3.5 py-1.5 flex items-center space-x-1.5"
            @click="pickInboxDir"
          >
            <FolderEdit :size="13" />
            <span>{{ t("localShare.changeInboxDir") }}</span>
          </Button>
        </div>
      </div>
    </section>

    <Dialog
      v-model:visible="showRemoveDialog"
      modal
      :header="t('shareManage.removeHeader')"
      :style="{ width: '440px' }"
    >
      <div class="py-2 text-xs text-slate-600 dark:text-slate-300 space-y-3">
        <p>
          {{ t("localShareExt.removeConfirmPrefix") }}<strong class="text-slate-900 dark:text-white">{{ formatShareDisplayName(targetRemoveShare?.path || '', targetRemoveShare?.name) }}</strong>{{ t("localShareExt.removeConfirmSuffix") }}
        </p>
        <p class="text-xs text-slate-400">
          {{ t("shareManage.removePhysicalNote") }}
        </p>
        <label class="flex items-start space-x-2.5 p-2.5 rounded-lg bg-slate-50 dark:bg-slate-800/70 border border-slate-200/80 dark:border-slate-700/80 cursor-pointer select-none">
          <Checkbox v-model="purgeShareData" :binary="true" class="mt-0.5 shrink-0" />
          <div class="space-y-0.5 leading-relaxed">
            <div class="text-xs font-medium text-slate-700 dark:text-slate-200">
              {{ t("shareManage.purgeLabel") }}
            </div>
            <div class="text-[11px] text-slate-400">
              {{ t("shareManage.purgeHint") }}
            </div>
          </div>
        </label>
      </div>
      <template #footer>
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="!text-xs !px-3 !py-1.5" @click="showRemoveDialog = false" />
        <Button :label="t('shareManage.confirmRemove')" severity="danger" size="small" class="!text-xs !px-3 !py-1.5" @click="confirmRemove" />
      </template>
    </Dialog>

    <!-- 勾选清理缩略图与索引数据时的全屏等待遮罩 -->
    <Teleport to="body">
      <div
        v-if="isPurgingShare"
        class="fixed inset-0 z-[9999] flex items-center justify-center bg-slate-950/55 backdrop-blur-[2px] select-none"
      >
        <div class="flex flex-col items-center space-y-3 rounded-2xl bg-white dark:bg-slate-900 border border-slate-200/80 dark:border-slate-700/80 px-8 py-6 shadow-2xl max-w-sm text-center">
          <div class="w-9 h-9 border-[3px] border-primary border-t-transparent rounded-full animate-spin"></div>
          <div class="text-sm font-semibold text-slate-800 dark:text-slate-100">
            {{ t("shareManage.purgingTitle") }}
          </div>
          <div class="text-xs text-slate-500 dark:text-slate-400 break-all line-clamp-2">
            {{ purgingSharePath }}
          </div>
          <div class="text-[11px] text-slate-400">
            {{ t("shareManage.purgingHint") }}
          </div>
        </div>
      </div>
    </Teleport>

    <!-- 共享目录过滤设置弹窗 -->
    <NatureShareFilterModal
      v-model:visible="showFilterModal"
      :share="targetFilterShare"
      :fn="fn"
    />

    <!-- 目录重复 / 嵌套冲突说明弹窗 -->
    <Dialog
      v-model:visible="showConflictDialog"
      modal
      header="无法添加目录"
      :style="{ width: '420px' }"
    >
      <div class="py-2 text-xs leading-relaxed text-slate-600 dark:text-slate-300">
        {{ conflictMessage }}
      </div>
      <template #footer>
        <Button size="small" label="知道了" class="text-xs px-4 py-1.5" @click="showConflictDialog = false" />
      </template>
    </Dialog>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted } from "vue";
import Button from "primevue/button";
import Dialog from "primevue/dialog";
import Checkbox from "primevue/checkbox";
import SelectButton from "primevue/selectbutton";
import NatureShareFilterModal from "./NatureShareFilterModal.vue";
import {
  Inbox,
  Share2,
  Folder,
  FolderPlus,
  FolderEdit,
  HardDrive,
  RotateCcw,
  ExternalLink,
  ChevronRight,
  Plus,
  Filter,
  Database,
  Lock,
} from "lucide-vue-next";
import { useToast } from "primevue/usetoast";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { ShareFolderModel } from "../../../../core/types";
import { useNatureI18n } from "../i18n";
import { isDriveRoot, formatShareDisplayName, formatBytes } from "../../../../core/utils/format";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const emit = defineEmits<{
  (e: "browse", path: string): void;
}>();

const { t } = useNatureI18n();
const toast = useToast();
const isDragging = ref(false);
const isDraggingIndexed = ref(false);

const showConflictDialog = ref(false);
const conflictMessage = ref("");

const showConflictNotice = (fallback: string) => {
  conflictMessage.value = props.fn.explorer.lastActionError || fallback;
  showConflictDialog.value = true;
};

const pickAndAddIndexedDir = async () => {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("localSpace.addIndexedDir"),
    });
    if (selected && typeof selected === "string") {
      const ok = await props.fn.explorer.addIndexedDir(selected, props.fn.devices.selectedDevice);
      if (ok) {
        toast.add({ severity: "success", summary: t("localSpace.addedIndexedToast"), detail: selected, life: 2500 });
      } else {
        showConflictNotice(t("localShareExt.addFailedDetail"));
      }
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("common.error"), detail: e?.message || String(e), life: 3000 });
  }
};

const handleIndexedDragOver = (e: DragEvent) => {
  if (e.dataTransfer?.types?.includes("Files")) {
    e.preventDefault();
    isDraggingIndexed.value = true;
  }
};

const handleIndexedDragLeave = () => {
  isDraggingIndexed.value = false;
};

const handleDropIndexedFolder = async (e: DragEvent) => {
  isDraggingIndexed.value = false;
  const dropped = Array.from(e.dataTransfer?.files || []) as Array<File & { path?: string }>;
  for (const file of dropped) {
    const path = file.path;
    if (path) {
      const ok = await props.fn.explorer.addIndexedDir(path, props.fn.devices.selectedDevice);
      if (!ok) {
        showConflictNotice(t("localShareExt.addFailedDetail"));
      }
    }
  }
};

const toggleVisibility = async (dir: ShareFolderModel, isShared: boolean) => {
  const ok = await props.fn.explorer.updateShareVisibility(dir.path, isShared, props.fn.devices.selectedDevice);
  if (ok) {
    toast.add({
      severity: "success",
      summary: isShared ? t("localSpace.switchedToSharedToast") : t("localSpace.switchedToPrivateToast"),
      detail: formatShareDisplayName(dir.path, dir.name),
      life: 2200,
    });
  }
};

const showRemoveDialog = ref(false);
const targetRemoveShare = ref<ShareFolderModel | null>(null);
const purgeShareData = ref(false);
const isPurgingShare = ref(false);
const purgingSharePath = ref("");

const showFilterModal = ref(false);
const targetFilterShare = ref<ShareFolderModel | null>(null);

const openFilterModal = (share: ShareFolderModel) => {
  targetFilterShare.value = share;
  showFilterModal.value = true;
};

const writableOptions = computed(() => [
  { label: t("localShare.readOnly"), value: false },
  { label: t("localShare.writable"), value: true },
]);

onMounted(() => {
  if (!props.fn.system.isLoaded) {
    props.fn.system.fetchConfig(props.fn.devices.selectedDevice.endpoint);
  }
  props.fn.explorer.loadShares(props.fn.devices.selectedDevice);
});

const pickInboxDir = async () => {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("localShareExt.pickInboxTitle"),
    });
    if (selected && typeof selected === "string") {
      const ok = await props.fn.system.updateConfig(
        { inbox_dir: selected },
        props.fn.devices.selectedDevice.endpoint
      );
      if (ok) {
        toast.add({ severity: "success", summary: t("localShareExt.inboxUpdated"), detail: selected, life: 2500 });
      }
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("localShareExt.pickDirFailed"), detail: e?.message, life: 3000 });
  }
};

const resetInboxDir = async () => {
  if (!props.fn.system.defaultInboxDir) return;
  const def = props.fn.system.defaultInboxDir;
  await props.fn.system.updateConfig(
    { inbox_dir: def },
    props.fn.devices.selectedDevice.endpoint
  );
  toast.add({ severity: "info", summary: t("localShareExt.inboxRestored"), detail: def, life: 2500 });
};

const pickAndAddShare = async () => {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("localShareExt.pickShareTitle"),
    });

    if (selected && typeof selected === "string") {
      const ok = await props.fn.explorer.addShare(selected, props.fn.devices.selectedDevice);
      if (ok) {
        toast.add({ severity: "success", summary: t("localShareExt.shareAdded"), detail: selected, life: 3000 });
        props.fn.devices.localDevice.shared_count = props.fn.explorer.shares.length;
      } else {
        showConflictNotice(t("localShareExt.addFailedDetail"));
      }
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("localShareExt.pickFailed"), detail: e?.message, life: 3000 });
  }
};

function handleShareDragOver(event: DragEvent) {
  if (event.dataTransfer?.types.includes("Files")) {
    event.preventDefault();
    isDragging.value = true;
  }
}

function handleShareDragLeave(event: DragEvent) {
  const container = event.currentTarget as HTMLElement;
  if (!(event.relatedTarget instanceof Node) || !container.contains(event.relatedTarget)) {
    isDragging.value = false;
  }
}

const handleDropFolder = async (e: DragEvent) => {
  isDragging.value = false;
  if (e.dataTransfer && e.dataTransfer.files.length > 0) {
    let added = 0;
    for (let i = 0; i < e.dataTransfer.files.length; i++) {
      const f = e.dataTransfer.files[i] as any;
      const path = f.path || f.name;
      if (path) {
        const ok = await props.fn.explorer.addShare(path, props.fn.devices.selectedDevice);
        if (ok) {
          added++;
        } else {
          showConflictNotice(t("localShareExt.addFailedDetail"));
        }
      }
    }
    if (added > 0) {
      props.fn.devices.localDevice.shared_count = props.fn.explorer.shares.length;
      toast.add({ severity: "success", summary: t("localShareExt.addedFoldersCount", { count: added }), life: 2500 });
    }
  }
};

const askRemoveShare = (share: ShareFolderModel) => {
  targetRemoveShare.value = share;
  purgeShareData.value = false;
  showRemoveDialog.value = true;
};

const confirmRemove = async () => {
  if (!targetRemoveShare.value) return;
  const path = targetRemoveShare.value.path;
  const shouldPurge = purgeShareData.value;
  showRemoveDialog.value = false;

  if (shouldPurge) {
    purgingSharePath.value = path;
    isPurgingShare.value = true;
  }

  try {
    const ok = await props.fn.explorer.removeShare(path, props.fn.devices.selectedDevice, shouldPurge);
    if (ok) {
      toast.add({
        severity: "info",
        summary: shouldPurge ? t("localShareExt.removedWithPurge") : t("localShareExt.removedOnly"),
        detail: path,
        life: 2500,
      });
      props.fn.devices.localDevice.shared_count = props.fn.explorer.shares.length;
    } else {
      toast.add({ severity: "error", summary: t("shareManage.removeFailed"), life: 2500 });
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("shareManage.removeFailed"), detail: e?.message || t("shareManage.removeFailedDetail"), life: 3000 });
  } finally {
    isPurgingShare.value = false;
    purgingSharePath.value = "";
  }
};

const setWritable = async (share: ShareFolderModel, writable: boolean) => {
  if (share.is_writable === writable) return;
  const ok = await props.fn.explorer.updateSharePermissions(
    share.path,
    writable,
    share.write_mode,
    share.allowed_macs,
    props.fn.devices.selectedDevice
  );
  if (ok) {
    toast.add({
      severity: "success",
      summary: writable ? t("localShareExt.writableEnabled") : t("localShareExt.readonlyEnabled"),
      life: 2000,
    });
  }
};

const browseInto = (path: string) => {
  emit("browse", path);
};
</script>
