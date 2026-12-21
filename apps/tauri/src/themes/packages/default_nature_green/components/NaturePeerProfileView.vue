<template>
  <div class="h-full overflow-y-auto p-6 space-y-6 select-none">
    <!-- 1. 对等节点核心状态概览卡片 -->
    <div class="p-5 rounded-2xl bg-white/55 dark:bg-slate-900/45 backdrop-blur-md border border-white/80 dark:border-white/10 shadow-[0_2px_8px_-2px_rgba(0,0,0,0.03),inset_0_1px_0_rgba(255,255,255,0.85)] flex items-center justify-between transition-all">
      <div class="flex items-center space-x-4">
        <div class="w-12 h-12 rounded-2xl bg-primary/10 text-primary flex items-center justify-center shrink-0">
          <Monitor :size="26" />
        </div>
        <div>
          <div class="flex items-center space-x-2">
            <h2 class="text-base font-medium text-slate-800 dark:text-slate-100">
              {{ peer.remark || peer.name }}
            </h2>
            <Tag
              :value="peer.is_online ? t('peerProfile.onlineCollab') : t('peerProfile.offline')"
              :severity="peer.is_online ? 'success' : 'secondary'"
              class="text-xs font-medium"
            />
          </div>
          <div class="flex items-center space-x-2 text-xs text-slate-400 font-mono mt-0.5">
            <span>{{ peer.ip }}</span>
          </div>
        </div>
      </div>

      <div class="flex items-center space-x-2">
        <Button
          size="small"
          severity="secondary"
          outlined
          class="text-xs! px-3! py-1.5! flex items-center space-x-1"
          :loading="isPinging"
          @click="pingPeer"
        >
          <Zap :size="13" />
          <span>{{ t("peerProfile.testConnectivity") }}</span>
        </Button>
        <Button
          size="small"
          class="text-xs! px-3.5! py-1.5! flex items-center space-x-1"
          @click="openTransfer"
        >
          <Upload :size="13" />
          <span>{{ t("peerProfile.sendFiles") }}</span>
        </Button>
      </div>
    </div>

    <!-- 2. 对端公开的共享文件夹列表 -->
    <section>
      <div class="flex items-center space-x-2 mb-3">
        <div class="w-6 h-6 rounded-lg bg-primary/10 text-primary flex items-center justify-center">
          <Share2 :size="15" />
        </div>
        <h3 class="text-sm font-medium text-slate-800 dark:text-slate-100">{{ t("peerProfile.sharedDirsTitle") }}</h3>
        <div
          v-tooltip.top="t('peerProfile.sharedDirsTip')"
          class="w-4 h-4 rounded-full bg-slate-100 dark:bg-slate-800 border border-slate-300 dark:border-slate-600 hover:border-primary hover:bg-primary/10 text-slate-400 hover:text-primary flex items-center justify-center transition-colors cursor-help shrink-0 ml-1"
        >
          <span class="text-[12px] font-medium leading-none select-none">!</span>
        </div>
      </div>

      <!-- 空目录提示 -->
      <div
        v-if="fn.explorer.shares.length === 0"
        class="py-14 border border-dashed border-black/[0.08] dark:border-white/[0.08] rounded-2xl bg-white/30 dark:bg-slate-900/30 backdrop-blur-xs flex flex-col items-center justify-center text-center text-slate-400"
      >
        <FolderClosed :size="38" class="text-slate-300 dark:text-slate-600 mb-2" />
        <p class="text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">{{ t("peerProfile.noSharesTitle") }}</p>
        <p class="text-xs text-slate-400">{{ t("peerProfile.noSharesDesc") }}</p>
      </div>

      <!-- 共享卡片网格 -->
      <div v-else class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3.5">
        <div
          v-for="share in fn.explorer.shares"
          :key="share.path"
          class="p-4 rounded-2xl bg-white/55 dark:bg-slate-900/45 backdrop-blur-md border border-white/80 dark:border-white/10 shadow-[0_2px_8px_-2px_rgba(0,0,0,0.03),inset_0_1px_0_rgba(255,255,255,0.85)] hover:bg-white/80 dark:hover:bg-slate-800/70 hover:border-primary/40 hover:shadow-[0_4px_16px_-2px_rgba(0,0,0,0.05),inset_0_1px_0_rgba(255,255,255,0.95)] transition-all flex flex-col justify-between space-y-3 cursor-pointer"
          @click="browseInto(share.path)"
        >
          <div class="flex items-start justify-between">
            <div class="flex items-center space-x-2.5 min-w-0 pr-2">
              <div class="w-9 h-9 rounded-xl bg-primary/10 text-primary flex items-center justify-center shrink-0">
                <HardDrive v-if="isDriveRoot(share.path)" :size="20" class="fill-primary/20" />
                <Folder v-else :size="20" class="fill-primary/20" />
              </div>
              <div class="min-w-0">
                <div class="text-sm font-medium text-slate-800 dark:text-slate-100 truncate" :title="formatShareDisplayName(share.path, share.name)">
                  {{ formatShareDisplayName(share.path, share.name) }}
                </div>
                <div class="text-xs text-slate-400 font-mono truncate" :title="share.path">
                  {{ share.path }}
                </div>
              </div>
            </div>

            <Tag
              :value="share.is_writable ? t('common.writable') : t('common.readOnly')"
              :severity="share.is_writable ? 'success' : 'secondary'"
              class="text-xs font-medium shrink-0"
            />
          </div>

          <div class="flex items-center justify-between pt-2 border-t border-slate-100 dark:border-slate-700/60 text-xs">
            <span class="text-xs text-slate-400">{{ t("peerProfile.publicShareDir") }}</span>
            <Button
              size="small"
              rounded
              class="px-3 py-1 text-xs font-semibold flex items-center space-x-1"
              @click.stop="browseInto(share.path)"
            >
              <span>{{ t("common.browse") }}</span>
              <ChevronRight :size="13" />
            </Button>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted } from "vue";
import Button from "primevue/button";
import Tag from "primevue/tag";
import { Monitor, Share2, Folder, FolderClosed, HardDrive, ChevronRight, Zap, Upload } from "lucide-vue-next";
import { useToast } from "primevue/usetoast";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { isDriveRoot, formatShareDisplayName } from "../../../../core/utils/format";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const emit = defineEmits<{
  (e: "browse", path: string): void;
  (e: "openTransfer"): void;
}>();

const toast = useToast();
const peer = computed(() => props.fn.devices.selectedDevice);
const isPinging = ref(false);

onMounted(() => {
  if (props.fn.explorer.shares.length === 0) {
    props.fn.explorer.loadShares(peer.value);
  }
});

const pingPeer = async () => {
  isPinging.value = true;
  try {
    const ms = await props.fn.devices.pingDevice(peer.value);
    toast.add({ severity: "success", summary: t("peerProfile.pingSuccess"), detail: t("peerProfile.pingLatency", { ms }), life: 2500 });
  } catch (_) {
    toast.add({ severity: "error", summary: t("peerProfile.pingTimeout"), detail: t("peerProfile.pingNoResp"), life: 3000 });
  } finally {
    isPinging.value = false;
  }
};

const openTransfer = () => {
  emit("openTransfer");
};

const browseInto = (path: string) => {
  emit("browse", path);
};
</script>
