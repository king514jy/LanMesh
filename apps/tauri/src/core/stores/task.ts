import { defineStore } from "pinia";
import { ref, computed } from "vue";
import type { ActiveTaskInfo } from "../types";
import { ApiService } from "../services/api";
import { t } from "../i18n";

export const useTaskStore = defineStore("task", () => {
  // 双轨任务状态：
  // 1. foregroundTask: 主线程 / Core 数据库 / 用户实时交互的短时任务 -> 左下角悬浮胶囊
  // 2. backgroundTasks: 后台线程 / 内容数据库 / 长期静默任务 -> 底部全局通栏状态栏
  const foregroundTask = ref<ActiveTaskInfo | null>(null);
  const backgroundTasks = ref<ActiveTaskInfo[]>([]);
  const indexedFilesCount = ref<number>(0);

  const onTaskProgressSync = ref<(() => void) | null>(null);
  let lastBgSignature = "";
  let pollingTimer: number | null = null;
  let fgCompleteDismissTimer: number | null = null;
  let isWindowVisible = true;
  let emptyFgPollCount = 0;
  let dismissedTaskId: string | null = null;
  let dismissedAt = 0;

  // 兼容旧引用：优先返回前台任务，其次返回首个后台任务
  const activeTask = computed<ActiveTaskInfo | null>(
    () => foregroundTask.value ?? backgroundTasks.value[0] ?? null
  );

  const hasForegroundTask = computed(() => foregroundTask.value !== null);
  const hasBackgroundTasks = computed(() => backgroundTasks.value.length > 0);
  const hasActiveTask = computed(() => hasForegroundTask.value);

  const primaryBackgroundTask = computed<ActiveTaskInfo | null>(
    () => backgroundTasks.value[0] ?? null
  );

  const kbIndexingTask = computed<ActiveTaskInfo | null>(
    () => backgroundTasks.value.find((t) => t.task_id === "kb_indexing") ?? null
  );

  const foregroundProgressPercent = computed(() => {
    if (!foregroundTask.value) return 0;
    return Math.round((foregroundTask.value.progress || 0) * 100);
  });

  const progressPercent = computed(() => {
    if (!activeTask.value) return 0;
    return Math.round((activeTask.value.progress || 0) * 100);
  });

  const isCollabAssistTask = computed(() => {
    return backgroundTasks.value.some(
      (task) =>
        task.status === "running" &&
        (task.task_id === "ai_collab_assist" ||
          task.title?.includes("正在帮局域网电脑加速") ||
          task.title?.includes("闲时帮局域网电脑加速"))
    );
  });

  function dismissActiveTask() {
    emptyFgPollCount = 0;
    if (fgCompleteDismissTimer) {
      clearTimeout(fgCompleteDismissTimer);
      fgCompleteDismissTimer = null;
    }
    if (foregroundTask.value) {
      dismissedTaskId = foregroundTask.value.task_id;
      dismissedAt = Date.now();
    }
    foregroundTask.value = null;
  }

  async function pollOnce() {
    if (!isWindowVisible) return;
    try {
      const snap = await ApiService.fetchTasksSnapshot();
      // 若网络波动或瞬时超时返回 undefined，保持既有状态，杜绝闪烁
      if (snap === undefined) {
        return;
      }

      indexedFilesCount.value = snap.indexed_files_count ?? indexedFilesCount.value;
      backgroundTasks.value = snap.background || [];

      // 触发监听方（例如缩略图/知识库列表增量刷新）
      const bgSig = backgroundTasks.value
        .map((t) => `${t.task_id}:${t.completed}:${t.status}`)
        .join("|");
      if (bgSig !== lastBgSignature) {
        lastBgSignature = bgSig;
        if (backgroundTasks.value.length > 0) {
          onTaskProgressSync.value?.();
        }
      }

      // 处理短时前台任务（左下角悬浮胶囊）
      const fg = snap.foreground;
      if (fg) {
        emptyFgPollCount = 0;
        if (dismissedTaskId === fg.task_id && Date.now() - dismissedAt < 15000) {
          return;
        }
        if (dismissedTaskId && dismissedTaskId !== fg.task_id) {
          dismissedTaskId = null;
        }

        const wasCompleted =
          foregroundTask.value?.status === "completed" &&
          foregroundTask.value?.task_id === fg.task_id;

        foregroundTask.value = {
          task_id: fg.task_id || "task",
          title: fg.title || t("stores.task.processing"),
          progress: fg.progress ?? 0,
          completed: fg.completed ?? 0,
          total: fg.total ?? 0,
          status: fg.status || "running",
          updated_at: fg.updated_at || Date.now(),
        };

        if (fg.status === "completed") {
          if (!wasCompleted && !fgCompleteDismissTimer) {
            fgCompleteDismissTimer = window.setTimeout(() => {
              dismissActiveTask();
            }, 3500);
          }
        } else if (fgCompleteDismissTimer) {
          clearTimeout(fgCompleteDismissTimer);
          fgCompleteDismissTimer = null;
        }
      } else {
        if (foregroundTask.value && foregroundTask.value.status === "running") {
          emptyFgPollCount++;
          if (emptyFgPollCount < 2) {
            return;
          }
        }
        emptyFgPollCount = 0;
        if (!fgCompleteDismissTimer) {
          foregroundTask.value = null;
        }
      }
    } catch (_) {}
  }

  function scheduleNextPoll() {
    if (pollingTimer) {
      clearTimeout(pollingTimer);
      pollingTimer = null;
    }

    const anyRunning =
      foregroundTask.value?.status === "running" ||
      backgroundTasks.value.some((t) => t.status === "running");

    const interval = !isWindowVisible ? 3000 : anyRunning ? 900 : 2500;

    pollingTimer = window.setTimeout(async () => {
      await pollOnce();
      scheduleNextPoll();
    }, interval);
  }

  function startSmartPolling() {
    document.addEventListener("visibilitychange", () => {
      isWindowVisible = !document.hidden;
      if (isWindowVisible) {
        pollOnce().then(() => scheduleNextPoll());
      }
    });

    window.addEventListener("focus", () => {
      isWindowVisible = true;
      pollOnce().then(() => scheduleNextPoll());
    });

    pollOnce().then(() => scheduleNextPoll());
  }

  function nudgePolling() {
    return pollOnce().then(() => scheduleNextPoll());
  }

  return {
    activeTask,
    foregroundTask,
    backgroundTasks,
    primaryBackgroundTask,
    kbIndexingTask,
    indexedFilesCount,
    hasActiveTask,
    hasForegroundTask,
    hasBackgroundTasks,
    progressPercent,
    foregroundProgressPercent,
    isCollabAssistTask,
    onTaskProgressSync,
    startSmartPolling,
    pollOnce,
    nudgePolling,
    dismissActiveTask,
  };
});
