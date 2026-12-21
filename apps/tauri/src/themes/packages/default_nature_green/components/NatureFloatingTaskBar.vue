<template>
  <Transition
    enter-active-class="transition duration-300 ease-out"
    enter-from-class="-translate-x-full opacity-0"
    enter-to-class="translate-x-0 opacity-100"
    leave-active-class="transition duration-250 ease-in"
    leave-from-class="translate-x-0 opacity-100"
    leave-to-class="-translate-x-full opacity-0"
  >
    <div
      v-if="isTaskVisible"
      class="fixed left-0 z-40 flex items-center select-none transition-all duration-300"
      :class="fn.audio.isVisible ? (fn.audio.isMinimized ? 'bottom-[78px]' : 'bottom-[96px]') : 'bottom-9'"
    >
      <!-- 展开状态：仅承载主线程 / 界面实时交互的短时任务 -->
      <div
        v-if="isExpanded"
        class="min-h-[56px] min-w-[248px] max-w-[330px] bg-white/98 dark:bg-slate-850/98 backdrop-blur-md rounded-r-full border-y border-r border-slate-200/90 dark:border-slate-700/90 shadow-xl shadow-slate-900/10 dark:shadow-black/30 flex items-center pb-2.5 pl-3.5 pr-2.5 pt-2 relative overflow-hidden"
      >
        <div class="absolute left-0 right-0 bottom-0 h-1 bg-slate-100 dark:bg-slate-700/50">
          <ProgressBar
            :value="fn.tasks.foregroundProgressPercent"
            :showValue="false"
            class="!h-1 !rounded-none !bg-transparent"
          />
        </div>

        <div class="mr-2.5 text-primary shrink-0 flex items-center">
          <Sparkles
            v-if="fgTask?.task_id?.startsWith('ai_') && fgTask?.status === 'running'"
            :size="15"
            class="animate-pulse text-emerald-500"
          />
          <RotateCw v-else-if="fgTask?.status === 'running'" :size="15" class="animate-spin" />
          <CheckCircle2 v-else :size="15" class="text-primary" />
        </div>

        <div class="flex min-w-0 flex-1 flex-col justify-center gap-0.5 pr-2">
          <div
            class="text-[12px] font-semibold text-slate-700 dark:text-slate-200 truncate leading-tight"
            :title="displayTitle"
          >
            {{ displayTitle }}
          </div>
          <div class="flex items-center justify-between gap-2 text-xs leading-tight text-slate-500 dark:text-slate-400">
            <span v-if="(fgTask?.total || 0) > 0">{{ t("floatingTask.itemsProgress", { completed: fgTask?.completed || 0, total: fgTask?.total || 0 }) }}</span>
            <span v-else>{{ t("floatingTask.processingDots") }}</span>
            <span class="font-mono font-medium text-primary">{{ fn.tasks.foregroundProgressPercent }}%</span>
          </div>
        </div>

        <div class="flex items-center space-x-0.5 shrink-0">
          <Button
            text
            rounded
            severity="secondary"
            size="small"
            class="!w-6 !h-6 !p-0 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 flex items-center justify-center shrink-0"
            :title="t('floatingTask.collapseCompact')"
            @click="isExpanded = false"
          >
            <ChevronLeft :size="14" />
          </Button>
          <Button
            text
            rounded
            severity="secondary"
            size="small"
            class="!w-6 !h-6 !p-0 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 flex items-center justify-center shrink-0"
            :title="t('floatingTask.dismissTip')"
            @click="fn.tasks.dismissActiveTask()"
          >
            <X :size="14" />
          </Button>
        </div>
      </div>

      <!-- 收起状态 -->
      <div
        v-else
        @click="isExpanded = true"
        class="h-8 pl-2.5 pr-2.5 bg-white/95 dark:bg-slate-850/95 backdrop-blur-md rounded-r-full border-y border-r border-slate-200/90 dark:border-slate-700/90 shadow-md flex items-center space-x-1.5 text-xs text-primary hover:bg-slate-50 dark:hover:bg-slate-800 transition-all cursor-pointer group"
        :title="fgTask?.status === 'completed' ? t('floatingTask.completedTip') : t('floatingTask.expandTip')"
      >
        <Sparkles
          v-if="fgTask?.task_id?.startsWith('ai_') && fgTask?.status === 'running'"
          :size="13"
          class="animate-pulse text-emerald-500"
        />
        <RotateCw v-else-if="fgTask?.status === 'running'" :size="13" class="animate-spin" />
        <CheckCircle2 v-else :size="13" class="text-primary" />
        <span class="font-mono text-[12px] font-semibold">{{ fn.tasks.foregroundProgressPercent }}%</span>
        <button
          class="ml-0.5 opacity-60 hover:opacity-100 p-0.5 rounded hover:bg-slate-200/60 dark:hover:bg-slate-700/60 flex items-center justify-center text-slate-500 hover:text-slate-800 dark:hover:text-slate-200 transition-colors"
          :title="t('floatingTask.dismissTip')"
          @click.stop="fn.tasks.dismissActiveTask()"
        >
          <X :size="12" />
        </button>
      </div>
    </div>
  </Transition>
</template>

<script setup lang="ts">
import { ref, computed } from "vue";
import ProgressBar from "primevue/progressbar";
import Button from "primevue/button";
import { RotateCw, CheckCircle2, ChevronLeft, X, Sparkles } from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const isExpanded = ref(true);

const fgTask = computed(() => props.fn.tasks.foregroundTask);

const displayTitle = computed(() => {
  return fgTask.value?.title || t("floatingTask.processing");
});

const isTaskVisible = computed(() => {
  return props.fn.tasks.hasForegroundTask;
});
</script>
