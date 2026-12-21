<template>
  <div class="flex flex-col h-full bg-[var(--nature-shell)]">
    <!-- 顶部栏 -->
    <div class="sticky top-0 z-20 flex items-center justify-between px-4 h-12 bg-[var(--nature-surface)] shadow-[0_1px_0_var(--nature-line)]">
      <span class="text-sm font-bold text-slate-800 dark:text-slate-100">传输中心</span>
      <button
        v-if="finishedCount > 0"
        type="button"
        class="text-xs text-primary font-medium active:opacity-70"
        @click="emit('clearFinished')"
      >
        清空已完成
      </button>
    </div>

    <div class="flex-1 overflow-y-auto py-3.5 space-y-4 pb-24">
      <!-- 上传快捷卡片 -->
      <van-cell-group inset>
        <div class="p-4 space-y-3">
          <div class="flex items-start gap-2.5">
            <div class="w-9 h-9 rounded-xl bg-[var(--nature-accent-wash)] text-primary flex items-center justify-center shrink-0">
              <UploadCloud :size="18" />
            </div>
            <div class="min-w-0 flex-1">
              <div class="text-sm font-semibold text-slate-800 dark:text-slate-100">
                上传文件到电脑
              </div>
              <div class="text-xs text-slate-500 dark:text-slate-400 truncate mt-0.5">
                目标目录：{{ targetDirLabel }}
              </div>
            </div>
          </div>

          <div class="grid grid-cols-2 gap-2.5">
            <van-button
              type="primary"
              plain
              size="small"
              round
              block
              @click="emit('pickUpload', 'media')"
            >
              <span class="inline-flex items-center gap-1.5">
                <ImageIcon :size="14" />
                <span>选照片 / 视频</span>
              </span>
            </van-button>
            <van-button
              type="primary"
              size="small"
              round
              block
              @click="emit('pickUpload', 'any')"
            >
              <span class="inline-flex items-center gap-1.5">
                <FilePlus2 :size="14" />
                <span>选任意文件</span>
              </span>
            </van-button>
          </div>
        </div>
      </van-cell-group>

      <!-- 进行中任务 -->
      <div v-if="activeTasks.length > 0" class="space-y-1.5">
        <div class="text-[11px] font-semibold text-slate-400 px-4">
          进行中 ({{ activeTasks.length }})
        </div>
        <van-cell-group inset>
          <div
            v-for="task in activeTasks"
            :key="task.id"
            class="px-4 py-3 space-y-2 border-b last:border-b-0 border-[color:var(--nature-line)]"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="text-xs font-medium text-slate-800 dark:text-slate-100 truncate">
                {{ task.name }}
              </span>
              <span class="text-xs font-mono text-primary shrink-0">{{ task.progress }}%</span>
            </div>
            <van-progress :percentage="task.progress" :show-pivot="false" stroke-width="6" />
            <div class="flex items-center justify-between text-[11px] text-slate-400">
              <span>{{ formatBytes(task.sent) }} / {{ formatBytes(task.size) }}</span>
              <span>{{ task.speed > 0 ? `${formatBytes(task.speed)}/s` : "准备中..." }}</span>
            </div>
          </div>
        </van-cell-group>
      </div>

      <!-- 最近记录 -->
      <div class="space-y-1.5">
        <div class="text-[11px] font-semibold text-slate-400 px-4">
          最近记录
        </div>

        <van-empty
          v-if="finishedTasks.length === 0 && activeTasks.length === 0"
          description="暂无上传记录，点击上方按钮即可传文件到电脑"
        />

        <van-cell-group v-else-if="finishedTasks.length > 0" inset>
          <van-cell
            v-for="task in finishedTasks"
            :key="task.id"
            center
          >
            <template #title>
              <div class="text-xs font-medium text-slate-800 dark:text-slate-100 truncate">
                {{ task.name }}
              </div>
            </template>
            <template #label>
              <div class="text-[11px] text-slate-400 truncate">
                {{ formatBytes(task.size) }} · {{ task.targetLabel }}
              </div>
              <div v-if="task.status === 'error' && task.error" class="text-[11px] text-rose-500 truncate">
                {{ task.error }}
              </div>
            </template>
            <template #value>
              <van-tag :type="task.status === 'done' ? 'success' : 'danger'" plain>
                {{ task.status === 'done' ? '已完成' : '失败' }}
              </van-tag>
            </template>
          </van-cell>
        </van-cell-group>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import {
  Button as VanButton,
  Progress as VanProgress,
  CellGroup as VanCellGroup,
  Cell as VanCell,
  Tag as VanTag,
  Empty as VanEmpty,
} from "vant";
import { UploadCloud, Image as ImageIcon, FilePlus2 } from "lucide-vue-next";
import { formatBytes } from "../../../../core/utils/format";
import type { MobileUploadTask } from "./types";

const props = defineProps<{
  tasks: MobileUploadTask[];
  targetDirLabel: string;
}>();

const emit = defineEmits<{
  (e: "pickUpload", mode: "media" | "any"): void;
  (e: "clearFinished"): void;
}>();

const activeTasks = computed(() => props.tasks.filter((t) => t.status === "uploading"));
const finishedTasks = computed(() => props.tasks.filter((t) => t.status !== "uploading"));
const finishedCount = computed(() => finishedTasks.value.length);
</script>
