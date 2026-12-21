<template>
  <footer
    ref="statusBarRef"
    class="relative z-30 flex h-[26px] shrink-0 select-none items-center justify-between border-t border-black/[0.06] bg-[#f4f6f1]/95 px-3 text-[11px] text-slate-500 backdrop-blur-sm dark:border-white/[0.07] dark:bg-slate-900/95 dark:text-slate-400"
  >
    <!-- 左侧：后台长期任务状态（文档解析 / 缩略图生成 / 目录扫描 / 网盘同步 / 影视匹配 / 闲时加速） -->
    <div class="flex min-w-0 flex-1 items-center gap-2">
      <button
        v-if="primaryTask"
        type="button"
        class="group flex min-w-0 max-w-[540px] items-center gap-1.5 rounded px-1.5 py-0.5 text-left transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.06] cursor-pointer"
        :title="showPopover ? t('statusBar.collapseTasks') : t('statusBar.expandTasks')"
        @click="showPopover = !showPopover"
      >
        <Loader2
          v-if="primaryTask.status === 'running'"
          :size="12"
          class="shrink-0 animate-spin text-primary"
        />
        <CheckCircle2 v-else :size="12" class="shrink-0 text-emerald-500" />

        <span class="truncate font-medium text-slate-600 group-hover:text-slate-800 dark:text-slate-300 dark:group-hover:text-slate-100">
          {{ primaryTask.title }}
        </span>

        <!-- 流式计数任务（闲时帮局域网加速） -->
        <span
          v-if="isStreamTask(primaryTask)"
          class="shrink-0 font-mono text-[10.5px] text-primary"
        >
          {{ t("statusBar.assistedCount", { count: primaryTask.completed }) }}
        </span>

        <!-- 标准计数与纤细进度条 -->
        <template v-else-if="primaryTask.total > 0">
          <div class="hidden sm:block h-1.5 w-20 shrink-0 overflow-hidden rounded-full bg-slate-200/90 dark:bg-slate-700/80">
            <div
              class="h-full rounded-full bg-primary transition-all duration-300"
              :style="{ width: `${formatPercent(primaryTask)}%` }"
            />
          </div>
          <span class="shrink-0 tabular-nums text-slate-500 dark:text-slate-400">
            {{ primaryTask.completed }} / {{ primaryTask.total }}
          </span>
          <span class="shrink-0 font-mono font-medium text-primary">
            {{ formatPercent(primaryTask) }}%
          </span>
        </template>

        <!-- 多后台任务并行角标 -->
        <span
          v-if="extraCount > 0"
          class="ml-0.5 shrink-0 rounded-full bg-primary/12 px-1.5 py-0 text-[10px] font-semibold text-primary"
        >
          +{{ extraCount }}
        </span>

        <ChevronUp
          :size="11"
          class="shrink-0 text-slate-400 transition-transform duration-200"
          :class="showPopover ? 'rotate-180' : ''"
        />
      </button>

      <!-- 空闲静默态 -->
      <div v-else class="flex items-center gap-1.5 px-1 text-slate-400 dark:text-slate-500">
        <span class="h-1.5 w-1.5 rounded-full bg-emerald-500/70" />
        <span>{{ t("statusBar.idle") }}</span>
      </div>
    </div>

    <!-- 右侧：轻量全局常驻指标 -->
    <div class="flex shrink-0 items-center gap-3 text-[11px] text-slate-400 dark:text-slate-500">
      <span v-if="fn.tasks.indexedFilesCount > 0" class="tabular-nums">
        {{ t("statusBar.indexedItems", { count: fn.tasks.indexedFilesCount.toLocaleString() }) }}
      </span>
      <span class="hidden sm:inline tabular-nums">
        {{ t("statusBar.lanPeers", { count: fn.devices.peers.length }) }}
      </span>
    </div>

    <!-- 向上弹出的后台任务详情清单 -->
    <Transition
      enter-active-class="transition duration-150 ease-out"
      enter-from-class="translate-y-1 opacity-0"
      enter-to-class="translate-y-0 opacity-100"
      leave-active-class="transition duration-120 ease-in"
      leave-from-class="translate-y-0 opacity-100"
      leave-to-class="translate-y-1 opacity-0"
    >
      <div
        v-if="showPopover && fn.tasks.backgroundTasks.length > 0"
        class="absolute bottom-[30px] left-2.5 z-50 w-[340px] max-w-[calc(100vw-20px)] overflow-hidden rounded-xl border border-slate-200/90 bg-white/98 shadow-xl shadow-slate-900/12 backdrop-blur-md dark:border-slate-700/90 dark:bg-slate-850/98 dark:shadow-black/40"
      >
        <div class="flex items-center justify-between border-b border-slate-100 px-3 py-2 dark:border-slate-700/70">
          <span class="text-xs font-semibold text-slate-700 dark:text-slate-200">
            {{ t("statusBar.bgTasksCount", { count: fn.tasks.backgroundTasks.length }) }}
          </span>
          <button
            type="button"
            class="rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-slate-600 dark:hover:bg-slate-700 dark:hover:text-slate-200 cursor-pointer"
            @click="showPopover = false"
          >
            <X :size="13" />
          </button>
        </div>

        <div class="max-h-[240px] divide-y divide-slate-100 overflow-y-auto dark:divide-slate-700/60">
          <div
            v-for="task in fn.tasks.backgroundTasks"
            :key="task.task_id"
            class="flex flex-col gap-1.5 px-3 py-2.5 transition-colors"
            :class="isKbTask(task) ? 'cursor-pointer hover:bg-slate-50 dark:hover:bg-slate-800/70' : ''"
            @click="handleTaskRowClick(task)"
          >
            <div class="flex items-center justify-between gap-2">
              <div class="flex min-w-0 items-center gap-1.5">
                <Loader2
                  v-if="task.status === 'running'"
                  :size="12"
                  class="shrink-0 animate-spin text-primary"
                />
                <CheckCircle2 v-else :size="12" class="shrink-0 text-emerald-500" />
                <span class="truncate text-xs font-medium text-slate-700 dark:text-slate-200" :title="task.title">
                  {{ task.title }}
                </span>
              </div>
              <span
                v-if="isStreamTask(task)"
                class="shrink-0 font-mono text-[11px] font-medium text-primary"
              >
                {{ t("statusBar.assistedCount", { count: task.completed }) }}
              </span>
              <span
                v-else-if="task.total > 0"
                class="shrink-0 font-mono text-[11px] font-medium text-primary"
              >
                {{ formatPercent(task) }}%
              </span>
            </div>

            <div v-if="!isStreamTask(task) && task.total > 0" class="flex items-center gap-2">
              <div class="h-1.5 flex-1 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-700/70">
                <div
                  class="h-full rounded-full bg-primary transition-all duration-300"
                  :style="{ width: `${formatPercent(task)}%` }"
                />
              </div>
              <span class="shrink-0 tabular-nums text-[10.5px] text-slate-400 dark:text-slate-500">
                {{ t("statusBar.itemsProgress", { completed: task.completed, total: task.total }) }}
              </span>
            </div>
          </div>
        </div>
      </div>
    </Transition>
  </footer>
</template>

<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted } from "vue";
import { Loader2, CheckCircle2, ChevronUp, X } from "lucide-vue-next";
import type { ActiveTaskInfo } from "../../../../core/types";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const showPopover = ref(false);
const statusBarRef = ref<HTMLElement | null>(null);

const primaryTask = computed(() => props.fn.tasks.primaryBackgroundTask);
const extraCount = computed(() => Math.max(0, props.fn.tasks.backgroundTasks.length - 1));

watch(
  () => props.fn.tasks.backgroundTasks.length,
  (len) => {
    if (len === 0) showPopover.value = false;
  }
);

function isStreamTask(task: ActiveTaskInfo): boolean {
  return task.task_id === "ai_collab_assist";
}

function isKbTask(task: ActiveTaskInfo): boolean {
  return task.task_id === "kb_indexing" || task.task_id === "kb_ai_reading";
}

function formatPercent(task: ActiveTaskInfo): number {
  return Math.min(100, Math.max(0, Math.round((task.progress || 0) * 100)));
}

function handleTaskRowClick(task: ActiveTaskInfo) {
  if (isKbTask(task)) {
    showPopover.value = false;
    props.fn.kb.openHall();
  }
}

function handleOutsideClick(e: MouseEvent) {
  if (!showPopover.value) return;
  if (statusBarRef.value && !statusBarRef.value.contains(e.target as Node)) {
    showPopover.value = false;
  }
}

onMounted(() => {
  document.addEventListener("mousedown", handleOutsideClick);
});

onUnmounted(() => {
  document.removeEventListener("mousedown", handleOutsideClick);
});
</script>
