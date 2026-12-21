<template>
  <Drawer
    v-model:visible="visible"
    position="right"
    class="!w-[460px] sm:!w-[500px] max-w-full !p-0 !border-l border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 shadow-2xl"
    :modal="true"
    :dismissable="true"
    @hide="onHide"
  >
    <template #header>
      <div class="flex items-center justify-between w-full px-5 py-3 border-b border-slate-100 dark:border-slate-800/80">
        <div class="flex items-center space-x-2 text-slate-800 dark:text-slate-100 font-semibold text-[15px]">
          <Film :size="18" class="text-primary" />
          <span>{{ t('movieDrawer.title') }}</span>
        </div>
      </div>
    </template>

    <div class="h-full flex flex-col justify-between overflow-y-auto">
      <!-- 主内容区 -->
      <div class="p-5 space-y-6">
        <!-- 加载中骨架 -->
        <div v-if="isLoading" class="py-16 flex flex-col items-center justify-center space-y-3">
          <ProgressSpinner style="width: 36px; height: 36px" />
          <span class="text-slate-500 dark:text-slate-400 text-[13px]">{{ t('movieDrawer.loadingInfo') }}</span>
        </div>

        <!-- 已匹配到元数据 -->
        <div v-else-if="movieMeta" class="space-y-5">
          <!-- 海报与基本信息 Hero 区域 -->
          <div class="flex gap-4 items-start">
            <!-- 海报封面 -->
            <div class="relative w-36 aspect-[2/3] shrink-0 rounded-xl overflow-hidden bg-slate-100 dark:bg-slate-800 shadow-md border border-slate-200/60 dark:border-slate-700/60">
              <img
                v-if="effectivePosterUrl"
                :src="effectivePosterUrl"
                :alt="movieMeta.title"
                class="w-full h-full object-cover"
                @error="(e) => (e.target as HTMLElement).style.display = 'none'"
              />
              <div v-else class="w-full h-full flex flex-col items-center justify-center text-slate-400 p-2 text-center text-[12px]">
                <Film :size="28" class="opacity-40 mb-1" />
                <span>{{ t('movieDrawer.noPoster') }}</span>
              </div>
            </div>

            <!-- 片名、年代、评分 -->
            <div class="flex-1 min-w-0 space-y-2">
              <h2 class="text-[17px] font-bold text-slate-900 dark:text-slate-100 leading-snug line-clamp-2">
                {{ movieMeta.title }}
              </h2>

              <p v-if="movieMeta.original_title && movieMeta.original_title !== movieMeta.title" class="text-[13px] text-slate-500 dark:text-slate-400 italic line-clamp-1">
                {{ movieMeta.original_title }}
              </p>

              <!-- 标签胶囊栏 -->
              <div class="flex flex-wrap items-center gap-1.5 pt-1">
                <span
                  v-if="movieMeta.release_year"
                  class="px-2 py-0.5 rounded-md bg-slate-100 dark:bg-slate-800 text-slate-700 dark:text-slate-300 text-[12px] font-medium"
                >
                  {{ t('movieDrawer.releaseYear', { year: movieMeta.release_year }) }}
                </span>

                <span
                  v-if="movieMeta.vote_average && movieMeta.vote_average > 0"
                  class="px-2 py-0.5 rounded-md bg-amber-500/15 text-amber-600 dark:text-amber-400 text-[12px] font-bold flex items-center space-x-1"
                >
                  <Star :size="13" class="fill-current text-amber-500" />
                  <span>{{ movieMeta.vote_average.toFixed(1) }}</span>
                </span>

                <span
                  v-if="movieMeta.tmdb_id"
                  class="px-2 py-0.5 rounded-md bg-sky-500/10 text-sky-600 dark:text-sky-400 text-[12px] font-medium"
                >
                  TMDB #{{ movieMeta.tmdb_id }}
                </span>
              </div>
            </div>
          </div>

          <!-- 剧情简介 -->
          <div class="space-y-2 pt-2 border-t border-slate-100 dark:border-slate-800/80">
            <h3 class="text-[13px] font-semibold text-slate-800 dark:text-slate-200 flex items-center space-x-1.5">
              <BookOpen :size="15" class="text-primary" />
              <span>{{ t('movieDrawer.synopsisTitle') }}</span>
            </h3>
            <p
              v-if="movieMeta.overview"
              class="text-[13px] leading-relaxed text-slate-600 dark:text-slate-300 whitespace-pre-line bg-slate-50 dark:bg-slate-800/50 p-3.5 rounded-xl border border-slate-100 dark:border-slate-800"
            >
              {{ movieMeta.overview }}
            </p>
            <div v-else class="text-[12px] text-slate-400 italic p-3 bg-slate-50 dark:bg-slate-800/30 rounded-xl">
              {{ t('movieDrawer.noSynopsis') }}
            </div>
          </div>
        </div>

        <!-- 未匹配元数据引导卡片 -->
        <div
          v-else
          class="p-5 rounded-2xl bg-slate-50 dark:bg-slate-800/60 border border-slate-200/80 dark:border-slate-700/80 text-center space-y-3"
        >
          <div class="w-12 h-12 mx-auto rounded-full bg-primary/10 flex items-center justify-center text-primary">
            <Sparkles :size="24" />
          </div>
          <div>
            <h4 class="text-[14px] font-semibold text-slate-800 dark:text-slate-100">{{ t('movieDrawer.unboundTitle') }}</h4>
            <p class="text-[12px] text-slate-500 dark:text-slate-400 mt-1">
              {{ t('movieDrawer.unboundDesc') }}
            </p>
          </div>
          <Button
            :label="t('movieDrawer.smartMatchBtn')"
            icon="pi pi-sparkles"
            size="small"
            class="!text-[13px] !px-4"
            @click="triggerMatchPoster"
          />
        </div>

        <!-- 物理文件属性卡片 -->
        <div v-if="fileItem" class="space-y-2 pt-2 border-t border-slate-100 dark:border-slate-800/80">
          <h3 class="text-[13px] font-semibold text-slate-800 dark:text-slate-200 flex items-center space-x-1.5">
            <HardDrive :size="15" class="text-slate-500" />
            <span>{{ t('movieDrawer.mediaFileInfoTitle') }}</span>
          </h3>

          <div class="bg-slate-50 dark:bg-slate-800/40 rounded-xl p-3.5 space-y-2.5 text-[12px] border border-slate-100 dark:border-slate-800">
            <div class="flex items-start justify-between gap-2">
              <span class="text-slate-400 shrink-0">{{ t('movieDrawer.fileNameLabel') }}</span>
              <span class="text-slate-700 dark:text-slate-200 font-medium text-right break-all">{{ fileItem.name }}</span>
            </div>

            <div class="flex items-center justify-between gap-2">
              <span class="text-slate-400 shrink-0">{{ t('movieDrawer.fileSizeLabel') }}</span>
              <span class="text-slate-700 dark:text-slate-200 font-medium">{{ formatSize(fileItem.size) }}</span>
            </div>

            <div v-if="fileItem.modified_at" class="flex items-center justify-between gap-2">
              <span class="text-slate-400 shrink-0">{{ t('movieDrawer.mtimeLabel') }}</span>
              <span class="text-slate-700 dark:text-slate-200 font-medium">{{ formatDate(fileItem.modified_at) }}</span>
            </div>

            <div class="flex items-start justify-between gap-2 pt-1 border-t border-slate-200/60 dark:border-slate-700/60">
              <span class="text-slate-400 shrink-0">{{ t('movieDrawer.storageLocLabel') }}</span>
              <span class="text-slate-600 dark:text-slate-300 text-right break-all font-mono text-[11px] select-all">
                {{ fileItem.path }}
              </span>
            </div>
          </div>
        </div>
      </div>

      <!-- 底部动作栏 -->
      <div class="p-4 border-t border-slate-100 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-900/80 flex items-center justify-between gap-2">
        <Button
          :label="t('movieDrawer.rematchPosterBtn')"
          icon="pi pi-search"
          severity="secondary"
          text
          size="small"
          class="!text-[12px] !px-2.5"
          @click="triggerMatchPoster"
        />

        <div class="flex items-center gap-2">
          <Button
            :label="t('movieDrawer.locateFolderBtn')"
            icon="pi pi-folder-open"
            severity="secondary"
            outlined
            size="small"
            class="!text-[12px] !px-3"
            @click="openInExplorer"
          />

          <Button
            :label="t('movieDrawer.playNowBtn')"
            icon="pi pi-play"
            size="small"
            class="!text-[12px] !px-3"
            @click="playVideo"
          />
        </div>
      </div>
    </div>
  </Drawer>
</template>

<script setup lang="ts">
import { computed } from "vue";
import Drawer from "primevue/drawer";
import Button from "primevue/button";
import ProgressSpinner from "primevue/progressspinner";
import { Film, Star, BookOpen, HardDrive, Sparkles } from "lucide-vue-next";
import type { FileItemModel } from "@/core/types";
import { ApiService } from "@/core/services/api";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: any;
}>();

const emit = defineEmits<{
  (e: "match-poster", file: FileItemModel): void;
}>();

const visible = computed({
  get: () => props.fn.explorer.isMovieDetailDrawerOpen,
  set: (val: boolean) => {
    if (!val) {
      props.fn.explorer.closeMovieDetailDrawer();
    }
  },
});

const fileItem = computed<FileItemModel | null>(() => props.fn.explorer.activeMovieTarget);
const movieMeta = computed(() => props.fn.explorer.activeMovieDetails);
const isLoading = computed(() => props.fn.explorer.isLoadingMovieDetails);

const effectivePosterUrl = computed(() => {
  // 1. 优先使用已在卡片上成功渲染的 thumbnail_url（最稳定可靠）
  if (fileItem.value?.thumbnail_url) {
    return fileItem.value.thumbnail_url;
  }
  // 2. 备用读取 movieMeta 中的 poster_file
  if (movieMeta.value?.poster_file) {
    return `${ApiService.getBaseUrl()}/static/thumbnails/${movieMeta.value.poster_file}`;
  }
  // 3. 备用读取 movieMeta 中的 poster_url 并补全 daemon 基础 URL
  if (movieMeta.value?.poster_url) {
    const raw = movieMeta.value.poster_url;
    if (raw.startsWith("http://") || raw.startsWith("https://")) {
      return raw;
    }
    return `${ApiService.getBaseUrl()}${raw.startsWith("/") ? "" : "/"}${raw}`;
  }
  return null;
});

function onHide() {
  props.fn.explorer.closeMovieDetailDrawer();
}

function triggerMatchPoster() {
  if (fileItem.value) {
    emit("match-poster", fileItem.value);
  }
}

function playVideo() {
  if (fileItem.value) {
    props.fn.explorer.launchProfessionalPlayer(fileItem.value);
  }
}

function openInExplorer() {
  if (fileItem.value?.path) {
    props.fn.explorer.openInExplorer(fileItem.value.path);
  }
}

function formatSize(bytes?: number): string {
  if (!bytes) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let s = bytes;
  let idx = 0;
  while (s >= 1024 && idx < units.length - 1) {
    s /= 1024;
    idx++;
  }
  return `${s.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

function formatDate(timestamp?: number): string {
  if (!timestamp) return "-";
  const d = new Date(timestamp);
  return d.toLocaleString("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}
</script>
