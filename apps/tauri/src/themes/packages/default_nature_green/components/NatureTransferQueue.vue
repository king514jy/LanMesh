<template>
  <div
    v-if="fn.transfers.activeTransfers.length > 0"
    class="fixed right-5 z-40 w-80 bg-white/95 dark:bg-slate-800/95 backdrop-blur-md rounded-2xl border border-slate-200/90 dark:border-slate-700/90 shadow-xl overflow-hidden select-none transition-all duration-300"
    :class="fn.audio.isVisible && !fn.audio.isMinimized ? 'bottom-[76px]' : 'bottom-5'"
  >
    <div class="px-3 py-2 border-b border-slate-100 dark:border-slate-700 flex items-center justify-between text-xs bg-slate-50/70 dark:bg-slate-850/70">
      <div class="flex items-center space-x-1.5 font-semibold text-slate-700 dark:text-slate-200">
        <ArrowUpDown :size="13" class="text-primary" />
        <span>{{ t("transferQueue.tasksCount", { count: fn.transfers.activeTransfers.length }) }}</span>
      </div>
      <Button
        text
        size="small"
        class="!text-[10px] !p-0 text-slate-400 hover:text-primary font-normal"
        :label="t('transferQueue.clearCompleted')"
        @click="fn.transfers.clearCompleted"
      />
    </div>

    <div class="max-h-56 overflow-y-auto p-2 space-y-2">
      <div
        v-for="item in fn.transfers.activeTransfers"
        :key="item.id"
        class="p-2 rounded-xl bg-slate-50 dark:bg-slate-750/50 border border-slate-100 dark:border-slate-700/60 text-xs"
      >
        <div class="flex items-center justify-between mb-1">
          <span class="font-medium text-slate-800 dark:text-slate-100 truncate pr-2" :title="item.fileName">
            {{ item.fileName }}
          </span>
          <span
            class="text-[10px] font-mono shrink-0"
            :class="[
              item.status === 'completed' ? 'text-primary font-semibold' :
              item.status === 'failed' ? 'text-rose-500' : 'text-slate-400'
            ]"
          >
            {{ item.status === 'completed' ? t('transferQueue.statusCompleted') : item.status === 'failed' ? t('transferQueue.statusFailed') : formatSpeed(item.speed) }}
          </span>
        </div>

        <div class="mb-1">
          <ProgressBar
            :value="item.totalSize > 0 ? Math.round((item.sentBytes / item.totalSize) * 100) : 0"
            :showValue="false"
            class="h-1.5"
          />
        </div>

        <div class="flex items-center justify-between text-[10px] text-slate-400 font-mono">
          <span>{{ formatBytes(item.sentBytes) }} / {{ formatBytes(item.totalSize) }}</span>
          <span v-if="item.targetPeerName">{{ t("transferQueue.toTarget", { name: item.targetPeerName }) }}</span>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import Button from "primevue/button";
import ProgressBar from "primevue/progressbar";
import { ArrowUpDown } from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { formatBytes, formatSpeed } from "../../../../core/utils/format";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

defineProps<{
  fn: AppFunctionContext;
}>();
</script>
