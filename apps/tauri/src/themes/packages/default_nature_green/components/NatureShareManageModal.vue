<template>
  <Dialog
    v-model:visible="visible"
    modal
    :header="t('shareManage.header')"
    :style="{ width: '640px' }"
    class="select-none"
  >
    <div class="space-y-4 py-2 text-xs">
      <div class="flex items-center justify-between">
        <span class="text-slate-500 font-medium">{{ t("shareManage.listTitle") }}</span>
        <Button size="small" class="text-xs! px-3! py-1.5! flex items-center space-x-1" @click="pickAndAddShare">
          <FolderPlus :size="13" />
          <span>{{ t("shareManage.pickAndAdd") }}</span>
        </Button>
      </div>

      <div class="max-h-72 overflow-y-auto space-y-2 pr-1">
        <div
          v-if="fn.explorer.shares.length === 0"
          class="text-center py-8 text-slate-400 border border-dashed border-slate-200 dark:border-slate-700 rounded-xl"
        >
          {{ t("shareManage.emptyTip") }}
        </div>

        <div
          v-for="share in fn.explorer.shares"
          :key="share.path"
          class="p-3 rounded-xl border border-slate-200/90 dark:border-slate-700/90 bg-slate-50/50 dark:bg-slate-800/40 flex flex-col space-y-2"
        >
          <div class="flex items-center justify-between">
            <div class="flex items-center space-x-2 truncate">
              <Folder :size="16" class="text-amber-500 shrink-0" />
              <span class="font-medium text-slate-800 dark:text-slate-100 font-mono text-xs truncate" :title="share.path">
                {{ share.path }}
              </span>
            </div>
            <Button
              text
              rounded
              severity="danger"
              size="small"
              class="w-6 h-6 p-0 text-slate-400 hover:text-rose-600 flex items-center justify-center shrink-0"
              :title="t('shareManage.unshareTip')"
              @click="askRemoveShare(share.path)"
            >
              <Trash2 :size="14" />
            </Button>
          </div>

          <div class="flex items-center justify-between text-xs pt-1 border-t border-slate-200/50 dark:border-slate-700/50">
            <div class="flex items-center space-x-3">
              <label class="flex items-center space-x-1.5 cursor-pointer">
                <Checkbox
                  :binary="true"
                  :modelValue="share.is_writable"
                  @update:modelValue="toggleWritable(share, $event)"
                />
                <span class="text-slate-600 dark:text-slate-300 font-medium">{{ t("shareManage.allowWrite") }}</span>
              </label>

              <span v-if="share.is_writable" class="text-slate-400 text-xs">
                {{ t("shareManage.writeModeLabel", { mode: share.write_mode === 'all' ? t('shareManage.writeModeAll') : t('shareManage.writeModeWhitelist') }) }}
              </span>
            </div>

            <Button
              text
              size="small"
              class="p-0 text-primary font-medium flex items-center space-x-1"
              @click="browseShare(share.path)"
            >
              <span>{{ t("shareManage.browseContent") }}</span>
              <ExternalLink :size="12" />
            </Button>
          </div>
        </div>
      </div>
    </div>

    <template #footer>
      <Button :label="t('common.close')" severity="secondary" size="small" class="text-xs! px-3! py-1.5!" @click="visible = false" />
    </template>
  </Dialog>

  <Dialog
    v-model:visible="showRemoveConfirm"
    modal
    :header="t('shareManage.removeHeader')"
    :style="{ width: '440px' }"
  >
    <div class="py-2 text-xs text-slate-600 dark:text-slate-300 space-y-3">
      <p>{{ t("shareManage.removeConfirm") }}</p>
      <div class="font-mono text-xs text-slate-800 dark:text-slate-100 bg-slate-100/80 dark:bg-slate-800 px-2.5 py-1.5 rounded-lg break-all">
        {{ pendingRemovePath }}
      </div>
      <p class="text-xs text-slate-400">{{ t("shareManage.removePhysicalNote") }}</p>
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
      <Button :label="t('common.cancel')" severity="secondary" text size="small" class="!text-xs !px-3 !py-1.5" @click="showRemoveConfirm = false" />
      <Button :label="t('shareManage.confirmRemove')" severity="danger" size="small" class="!text-xs !px-3 !py-1.5" @click="confirmRemoveShare" />
    </template>
  </Dialog>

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
          {{ pendingRemovePath }}
        </div>
        <div class="text-[11px] text-slate-400">{{ t("shareManage.purgingHint") }}</div>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { ref } from "vue";
import Dialog from "primevue/dialog";
import Button from "primevue/button";
import Checkbox from "primevue/checkbox";
import { Folder, Trash2, ExternalLink, FolderPlus } from "lucide-vue-next";
import { useToast } from "primevue/usetoast";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { ShareFolderModel } from "../../../../core/types";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const visible = ref(false);
const toast = useToast();

async function open() {
  visible.value = true;
  await props.fn.explorer.loadShares(props.fn.devices.localDevice);
}

const pickAndAddShare = async () => {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("shareManage.pickShareTitle"),
    });

    if (selected && typeof selected === "string") {
      const ok = await props.fn.explorer.addShare(selected, props.fn.devices.localDevice);
      if (ok) {
        toast.add({ severity: "success", summary: t("shareManage.addSuccess"), detail: selected, life: 3000 });
        props.fn.explorer.browse(props.fn.devices.localDevice, selected);
      } else {
        toast.add({ severity: "error", summary: t("shareManage.addFailed"), life: 3000 });
      }
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("shareManage.addShareFailed"), detail: e?.message || t("shareManage.addShareFailedDetail"), life: 3000 });
  }
};

const showRemoveConfirm = ref(false);
const pendingRemovePath = ref("");
const purgeShareData = ref(false);
const isPurgingShare = ref(false);

const askRemoveShare = (path: string) => {
  pendingRemovePath.value = path;
  purgeShareData.value = false;
  showRemoveConfirm.value = true;
};

const confirmRemoveShare = async () => {
  const path = pendingRemovePath.value;
  if (!path) return;
  const shouldPurge = purgeShareData.value;
  showRemoveConfirm.value = false;

  if (shouldPurge) {
    isPurgingShare.value = true;
  }

  try {
    const ok = await props.fn.explorer.removeShare(path, props.fn.devices.localDevice, shouldPurge);
    if (ok) {
      toast.add({
        severity: "info",
        summary: shouldPurge ? t("shareManage.removedWithPurge") : t("shareManage.removedOnly"),
        detail: path,
        life: 2500,
      });
    } else {
      toast.add({ severity: "error", summary: t("shareManage.removeFailed"), life: 2500 });
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("shareManage.removeFailed"), detail: e?.message || t("shareManage.removeFailedDetail"), life: 3000 });
  } finally {
    isPurgingShare.value = false;
  }
};

const toggleWritable = async (share: ShareFolderModel, writable: boolean) => {
  const ok = await props.fn.explorer.updateSharePermissions(
    share.path,
    writable,
    share.write_mode,
    share.allowed_macs,
    props.fn.devices.localDevice
  );
  if (ok) {
    toast.add({ severity: "success", summary: t("shareManage.permUpdated"), life: 2000 });
  }
};

const browseShare = (path: string) => {
  visible.value = false;
  props.fn.explorer.browse(props.fn.devices.localDevice, path);
};

defineExpose({
  open,
});
</script>
