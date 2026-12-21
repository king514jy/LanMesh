<template>
  <Dialog
    v-model:visible="visible"
    modal
    :header="t('transferModal.header')"
    :style="{ width: '520px' }"
    class="select-none"
  >
    <div class="space-y-4 py-1">
      <div>
        <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1.5">
          {{ t("transferModal.targetNode") }}
        </label>
        <div class="grid grid-cols-2 gap-2 max-h-48 overflow-y-auto">
          <div
            v-for="peer in targetPeers"
            :key="peer.id"
            @click="selectedPeerId = peer.id"
            class="p-2.5 rounded-xl border flex items-center space-x-2.5 cursor-pointer transition-all"
            :class="[
              selectedPeerId === peer.id
                ? 'border-primary bg-primary-light dark:bg-primary-950/40 text-primary dark:text-primary-200 font-semibold'
                : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 hover:border-slate-300'
            ]"
          >
            <div class="w-8 h-8 rounded-lg bg-primary/10 text-primary flex items-center justify-center shrink-0">
              <Laptop :size="16" />
            </div>
            <div class="flex-1 min-w-0">
              <div class="text-xs font-semibold truncate">{{ peer.remark || peer.name }}</div>
              <div class="text-[10px] text-slate-400 font-mono truncate">{{ peer.ip }}</div>
            </div>
          </div>
        </div>
      </div>

      <div>
        <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1.5">
          {{ t("transferModal.pendingFiles", { count: selectedFiles.length }) }}
        </label>
        <div
          @dragover.prevent="isDragging = true"
          @dragleave.prevent="isDragging = false"
          @drop.prevent="handleDrop"
          @click="triggerFileInput"
          class="h-28 border-2 border-dashed rounded-2xl flex flex-col items-center justify-center cursor-pointer transition-colors"
          :class="[
            isDragging
              ? 'border-primary bg-primary-light/50 dark:bg-primary-950/30'
              : 'border-slate-200 dark:border-slate-700 bg-slate-50/50 dark:bg-slate-800/40 hover:bg-slate-100/50'
          ]"
        >
          <input
            ref="fileInput"
            type="file"
            multiple
            class="hidden"
            @change="handleFileChange"
          />
          <UploadCloud :size="28" class="text-primary mb-1.5" />
          <span class="text-xs font-medium text-slate-700 dark:text-slate-200">
            {{ t("transferModal.dropOrClick") }}
          </span>
          <span class="text-[10px] text-slate-400 mt-0.5">{{ t("transferModal.chunkHint") }}</span>
        </div>
      </div>

      <div v-if="selectedFiles.length > 0" class="max-h-36 overflow-y-auto space-y-1.5 pr-1">
        <div
          v-for="(f, i) in selectedFiles"
          :key="i"
          class="flex items-center justify-between p-2 rounded-lg bg-slate-100/80 dark:bg-slate-800/80 text-xs text-slate-700 dark:text-slate-200"
        >
          <div class="flex items-center space-x-2 truncate">
            <FileText :size="14" class="text-slate-400 shrink-0" />
            <span class="truncate">{{ f.name }}</span>
          </div>
          <div class="flex items-center space-x-2 shrink-0 text-slate-400 text-[12px] font-mono">
            <span>{{ formatBytes(f.size) }}</span>
            <Button
              text
              rounded
              severity="secondary"
              size="small"
              class="w-5 h-5 p-0 text-slate-400 hover:text-rose-500"
              @click.stop="removeFile(i)"
            >
              <X :size="13" />
            </Button>
          </div>
        </div>
      </div>
    </div>

    <template #footer>
      <Button :label="t('common.cancel')" severity="secondary" text size="small" @click="visible = false" />
      <Button
        size="small"
        class="flex items-center space-x-1 px-3 py-1.5"
        :loading="isSending"
        :disabled="selectedFiles.length === 0 || !selectedPeerId"
        @click="startTransfer"
      >
        <Send :size="13" />
        <span>{{ t("transferModal.startSend") }}</span>
      </Button>
    </template>
  </Dialog>
</template>

<script setup lang="ts">
import { ref, computed } from "vue";
import Dialog from "primevue/dialog";
import Button from "primevue/button";
import { Laptop, UploadCloud, FileText, X, Send } from "lucide-vue-next";
import { useToast } from "primevue/usetoast";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { formatBytes } from "../../../../core/utils/format";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const visible = ref(false);
const toast = useToast();

const selectedPeerId = ref<string>("");
const selectedFiles = ref<File[]>([]);
const isDragging = ref(false);
const isSending = ref(false);
const fileInput = ref<HTMLInputElement>();

const targetPeers = computed(() => {
  return props.fn.devices.allDevices.filter((d) => d.is_online);
});

function openWithFiles(files?: File[]) {
  if (files && files.length > 0) {
    selectedFiles.value = [...files];
  } else {
    selectedFiles.value = [];
  }
  selectedPeerId.value = props.fn.devices.peers.find((p) => p.is_online)?.id || "local";
  visible.value = true;
}

const triggerFileInput = () => {
  fileInput.value?.click();
};

const handleFileChange = (e: Event) => {
  const target = e.target as HTMLInputElement;
  if (target.files) {
    selectedFiles.value.push(...Array.from(target.files));
  }
};

const handleDrop = (e: DragEvent) => {
  isDragging.value = false;
  if (e.dataTransfer?.files) {
    selectedFiles.value.push(...Array.from(e.dataTransfer.files));
  }
};

const removeFile = (index: number) => {
  selectedFiles.value.splice(index, 1);
};

const startTransfer = async () => {
  const target = props.fn.devices.allDevices.find((d) => d.id === selectedPeerId.value);
  if (!target) return;

  isSending.value = true;
  visible.value = false;

  toast.add({
    severity: "info",
    summary: t("transferModal.startSend"),
    detail: t("transferModal.sendingDetail", { target: target.remark || target.name, count: selectedFiles.value.length }),
    life: 3000,
  });

  try {
    await props.fn.transfers.uploadFiles(
      selectedFiles.value,
      undefined,
      target.endpoint,
      target.remark || target.name
    );
    toast.add({
      severity: "success",
      summary: t("transfer.completed"),
      detail: t("transferModal.allChunksVerified"),
      life: 4000,
    });
  } catch (e: any) {
    toast.add({
      severity: "error",
      summary: t("transfer.failed"),
      detail: e.message,
      life: 5000,
    });
  } finally {
    isSending.value = false;
    selectedFiles.value = [];
  }
};

defineExpose({
  openWithFiles,
});
</script>
