<template>
  <Dialog
    v-model:visible="visible"
    modal
    :header="dialogTitle"
    :style="{ width: '680px', maxWidth: '95vw' }"
    class="select-none nature-poster-dialog"
  >
    <!-- 场景 1：未配置 TMDB Key 时的引导配置卡片 -->
    <div v-if="needsKeyConfig" class="space-y-4 py-1 text-[14px]">
      <!-- 申请步骤指引卡片 -->
      <div class="p-4 rounded-xl bg-amber-500/10 border border-amber-500/20 text-amber-900 dark:text-amber-100 space-y-3 leading-relaxed">
        <div class="flex items-center justify-between pb-1 border-b border-amber-500/15">
          <div class="font-semibold flex items-center space-x-1.5 text-[14px] text-amber-950 dark:text-amber-100">
            <span>{{ t('posterPicker.guideTitle') }}</span>
          </div>
          <a
            href="https://www.themoviedb.org/settings/api"
            target="_blank"
            class="text-primary hover:underline font-medium inline-flex items-center space-x-1 text-[13px] shrink-0"
          >
            <span>{{ t('posterPicker.openApplyPage') }}</span>
          </a>
        </div>

        <p class="text-[13px] text-amber-900/90 dark:text-amber-100/90 leading-normal">
          {{ t('posterPicker.guideIntro') }}
        </p>

        <!-- 步骤分解清单 -->
        <div class="space-y-2.5 text-[13px] bg-white/70 dark:bg-slate-900/60 p-3 rounded-lg border border-amber-500/15">
          <div class="flex items-start space-x-2">
            <span class="shrink-0 w-5 h-5 rounded-full bg-amber-500/20 text-amber-800 dark:text-amber-200 font-bold flex items-center justify-center text-[12px]">1</span>
            <div>
              <span class="font-medium text-slate-800 dark:text-slate-100">{{ t('posterPicker.step1Bold') }}</span>{{ t('posterPicker.step1Mid') }}<span class="font-semibold text-primary">{{ t('posterPicker.step1Highlight') }}</span>{{ t('posterPicker.step1Suffix') }}
            </div>
          </div>

          <div class="flex items-start space-x-2">
            <span class="shrink-0 w-5 h-5 rounded-full bg-amber-500/20 text-amber-800 dark:text-amber-200 font-bold flex items-center justify-center text-[12px]">2</span>
            <div>
              <span class="font-medium text-slate-800 dark:text-slate-100">{{ t('posterPicker.step2Bold') }}</span>{{ t('posterPicker.step2Mid') }}<span class="font-bold text-rose-600 dark:text-rose-400">{{ t('posterPicker.step2Highlight') }}</span>！
              <span class="text-slate-500 text-[12px] block">{{ t('posterPicker.step2Note') }}</span>
            </div>
          </div>

          <div class="flex items-start space-x-2 min-w-0">
            <span class="shrink-0 w-5 h-5 rounded-full bg-amber-500/20 text-amber-800 dark:text-amber-200 font-bold flex items-center justify-center text-[12px]">3</span>
            <div class="flex-1 min-w-0 space-y-1.5">
              <div class="leading-relaxed">
                <span class="font-medium text-slate-800 dark:text-slate-100">{{ t('posterPicker.step3Bold') }}</span>{{ t('posterPicker.step3Mid1') }}<code class="px-1.5 py-0.5 bg-slate-200 dark:bg-slate-800 rounded text-[12px]">LanMesh</code>{{ t('posterPicker.step3Mid2') }}<code class="px-1.5 py-0.5 bg-slate-200 dark:bg-slate-800 rounded text-[12px]">Desktop Application</code>{{ t('posterPicker.step3Mid3') }}
              </div>
              <div class="text-[12px] text-slate-600 dark:text-slate-300">
                <span>{{ t('posterPicker.appOverviewLabel') }}</span>
              </div>
              <!-- 单行省略 + 复制按钮 -->
              <div class="flex items-center space-x-2 bg-slate-50 dark:bg-slate-800/80 px-2.5 py-1.5 rounded border border-slate-200 dark:border-slate-700 min-w-0 w-full overflow-hidden">
                <span class="text-[12px] font-mono text-slate-500 truncate min-w-0 flex-1 select-all" :title="SUMMARY_TEMPLATE">
                  {{ SUMMARY_TEMPLATE }}
                </span>
                <Button
                  :label="t('posterPicker.copyDescBtn')"
                  icon="pi pi-copy"
                  size="small"
                  outlined
                  severity="secondary"
                  class="!text-[12px] !py-1 !px-2.5 shrink-0"
                  @click="copySummaryTemplate"
                />
              </div>
            </div>
          </div>

          <div class="flex items-start space-x-2">
            <span class="shrink-0 w-5 h-5 rounded-full bg-amber-500/20 text-amber-800 dark:text-amber-200 font-bold flex items-center justify-center text-[12px]">4</span>
            <div>
              <span class="font-medium text-slate-800 dark:text-slate-100">{{ t('posterPicker.step4Bold') }}</span>{{ t('posterPicker.step4Mid') }}<span class="font-semibold text-emerald-600 dark:text-emerald-400">{{ t('posterPicker.step4Highlight') }}</span>{{ t('posterPicker.step4Suffix') }}
            </div>
          </div>
        </div>
      </div>

      <div class="space-y-3.5 pt-1">
        <div>
          <label class="block text-slate-700 dark:text-slate-200 font-medium text-[13px] mb-1.5">
            {{ t('posterPicker.apiKeyLabel') }}
          </label>
          <InputText
            v-model="inputApiKey"
            :placeholder="t('posterPicker.apiKeyPlaceholder')"
            class="w-full !text-[13px] font-mono"
          />
        </div>

        <div>
          <label class="block text-slate-700 dark:text-slate-200 font-medium text-[13px] mb-1.5">
            {{ t('posterPicker.mirrorLabel') }}
          </label>
          <InputText
            v-model="inputBaseUrl"
            :placeholder="t('posterPicker.mirrorPlaceholder')"
            class="w-full !text-[13px] font-mono"
          />
        </div>
      </div>

      <div class="flex justify-end space-x-2 pt-3 border-t border-slate-200/60 dark:border-slate-700/60">
        <Button :label="t('common.cancel')" severity="secondary" size="small" text @click="visible = false" />
        <Button
          :label="t('posterPicker.saveAndSearchBtn')"
          size="small"
          :loading="isSavingKey"
          :disabled="!inputApiKey.trim()"
          @click="saveKeyAndSearch"
        />
      </div>
    </div>

    <!-- 场景 2：海报候选搜索与选择网格（支持自动匹配秒关与手动修改重试） -->
    <div v-else class="space-y-3.5 py-1 text-[13px]">
      <!-- 智能识别过滤片名提示 -->
      <div class="flex items-center justify-between text-[12px] px-1 text-slate-500 dark:text-slate-400 min-w-0">
        <div class="flex items-center space-x-2 truncate">
          <span class="inline-flex items-center space-x-1 px-1.5 py-0.5 rounded bg-primary/10 text-primary font-medium shrink-0">
            <Sparkles :size="12" />
            <span>{{ t('posterPicker.smartExtractBadge') }}</span>
          </span>
          <span class="truncate">
            {{ t('posterPicker.titlePrefix') }}<b class="text-slate-800 dark:text-slate-100 font-semibold">{{ searchQuery || t('posterPicker.analyzingTitle') }}</b>
            <span v-if="searchYear" class="text-slate-600 dark:text-slate-300">{{ t('posterPicker.yearParen', { year: searchYear }) }}</span>
          </span>
        </div>
        <span class="text-slate-400 truncate max-w-[260px] text-right shrink-0" :title="currentFile?.name">
          {{ t('posterPicker.sourceFilePrefix', { name: currentFile?.name || '' }) }}
        </span>
      </div>

      <!-- 搜索栏与修改输入框 -->
      <div class="flex items-center space-x-2 bg-slate-100 dark:bg-slate-800/60 p-2.5 rounded-xl border border-slate-200/60 dark:border-slate-700/60">
        <div class="grow flex items-center space-x-1.5">
          <InputText
            ref="searchInputRef"
            v-model="searchQuery"
            :placeholder="t('posterPicker.searchInputPlaceholder')"
            :disabled="isSearching"
            class="w-full !text-[13px] disabled:opacity-60 disabled:bg-slate-200/50 dark:disabled:bg-slate-700/50"
            @keydown.enter="handleSearch"
          />
        </div>
        <div class="w-24 shrink-0">
          <InputText
            v-model="searchYear"
            :placeholder="t('posterPicker.yearPlaceholder')"
            :disabled="isSearching"
            class="w-full !text-[13px] disabled:opacity-60 disabled:bg-slate-200/50 dark:disabled:bg-slate-700/50"
            @keydown.enter="handleSearch"
          />
        </div>
        <Button
          :label="isSearching ? t('posterPicker.searchingBtn') : t('posterPicker.reSearchBtn')"
          :icon="isSearching ? 'pi pi-spin pi-spinner' : 'pi pi-search'"
          size="small"
          :loading="isSearching"
          :disabled="isSearching"
          class="shrink-0 !text-[13px] !px-3"
          @click="handleSearch"
        />
      </div>

      <!-- 自动处理中的状态指示 -->
      <div v-if="isSearching" class="py-12 flex flex-col items-center justify-center space-y-3">
        <ProgressSpinner style="width: 36px; height: 36px" />
        <span class="text-slate-600 dark:text-slate-300 text-[13px] font-medium">{{ autoStatusText }}</span>
      </div>

      <!-- 错误/未找到结果卡片（用户可在此看到原因并手动重搜） -->
      <div
        v-else-if="searchError || candidates.length === 0"
        class="p-4 rounded-xl bg-amber-500/10 border border-amber-500/25 text-amber-950 dark:text-amber-100 space-y-2 text-[13px]"
      >
        <div class="flex items-center space-x-2 font-semibold text-amber-900 dark:text-amber-200">
          <AlertCircle :size="16" class="text-amber-600 dark:text-amber-400 shrink-0" />
          <span>{{ searchError ? t('posterPicker.searchFailedTitle') : t('posterPicker.noMatchTitle') }}</span>
        </div>
        <p class="text-[12px] leading-relaxed text-slate-600 dark:text-slate-300">
          {{ t('posterPicker.noMatchTipPrefix') }}<b class="text-primary font-semibold">{{ t('posterPicker.noMatchTipBold') }}</b>{{ t('posterPicker.noMatchTipSuffix') }}
        </p>
      </div>

      <!-- 候选海报网格 (默认选中推荐项，用户可自由挑选后点击确定) -->
      <div v-else class="space-y-2">
        <div class="text-[12px] text-slate-500 dark:text-slate-400 flex items-center justify-between px-1">
          <span>{{ t('posterPicker.candidatesFound', { count: candidates.length }) }}</span>
        </div>
        <div class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-3 max-h-[380px] overflow-y-auto pr-1">
          <div
            v-for="item in candidates"
            :key="item.id"
            @click="selectedItem = item"
            @dblclick="selectAndApply(item)"
            class="group relative rounded-xl overflow-hidden border bg-slate-50 dark:bg-slate-800 transition-all duration-150 cursor-pointer flex flex-col"
            :class="[
              selectedItem?.id === item.id
                ? 'ring-2 ring-primary border-primary shadow-md'
                : 'border-slate-200/80 dark:border-slate-700/80 hover:border-primary/50'
            ]"
          >
            <!-- 海报大图 -->
            <div class="relative w-full aspect-[2/3] bg-slate-200 dark:bg-slate-900 overflow-hidden">
              <img
                v-if="item.poster_url"
                :src="item.poster_url"
                :alt="item.title"
                class="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
                loading="lazy"
              />
              <!-- 选中标志徽章 -->
              <div
                v-if="selectedItem?.id === item.id"
                class="absolute top-1.5 right-1.5 bg-primary text-white text-[11px] font-bold px-2 py-0.5 rounded-md shadow-md z-10 flex items-center space-x-1"
              >
                <span>{{ t('posterPicker.selectedBadge') }}</span>
              </div>
              <!-- 评分标签（未选中时显示在右上角） -->
              <div
                v-else-if="item.vote_average > 0"
                class="absolute top-1.5 right-1.5 bg-black/75 backdrop-blur-xs text-amber-400 text-[12px] font-bold px-1.5 py-0.5 rounded shadow-xs"
              >
                ★ {{ item.vote_average.toFixed(1) }}
              </div>
              <!-- 类型标签 -->
              <div
                class="absolute top-1.5 left-1.5 bg-black/60 backdrop-blur-xs text-slate-200 text-[12px] px-1.5 py-0.5 rounded shadow-xs uppercase"
              >
                {{ item.media_type === 'tv' ? t('posterPicker.mediaTypeTv') : t('posterPicker.mediaTypeMovie') }}
              </div>
            </div>

            <!-- 片名与年份信息 -->
            <div class="p-2 flex flex-col justify-between grow space-y-1">
              <div class="font-medium text-slate-800 dark:text-slate-100 text-[13px] truncate" :title="item.title">
                {{ item.title }}
              </div>
              <div class="flex items-center justify-between text-[12px] text-slate-400">
                <span>{{ item.release_year || t('posterPicker.unknownYear') }}</span>
                <span :class="selectedItem?.id === item.id ? 'text-primary font-bold' : 'text-slate-400 group-hover:text-primary'">
                  {{ selectedItem?.id === item.id ? t('posterPicker.currentSelected') : t('posterPicker.clickToSelect') }}
                </span>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- 底部选项与按钮 -->
      <div class="flex items-center justify-between pt-2 border-t border-slate-200/60 dark:border-slate-700/60 text-[13px]">
        <div class="flex items-center space-x-3 text-slate-600 dark:text-slate-300">
          <label class="flex items-center space-x-2 cursor-pointer select-none">
            <Checkbox v-model="saveToFolder" :binary="true" />
            <span>{{ t('posterPicker.saveLocalPoster') }}</span>
          </label>
          <span v-if="selectedItem" class="text-xs text-primary font-medium truncate max-w-[200px]">
            {{ t('posterPicker.selectedSummary', { title: selectedItem.title, year: selectedItem.release_year || t('posterPicker.unknownYear') }) }}
          </span>
        </div>
        <div class="flex items-center space-x-2">
          <Button :label="t('common.cancel')" severity="secondary" size="small" text @click="visible = false" />
          <Button
            v-if="candidates.length > 0"
            :label="t('posterPicker.confirmApplyBtn')"
            icon="pi pi-check"
            size="small"
            :loading="isApplying"
            :disabled="!selectedItem"
            @click="confirmApply"
          />
        </div>
      </div>
    </div>
  </Dialog>
</template>

<script setup lang="ts">
import { ref, computed, nextTick } from "vue";
import Dialog from "primevue/dialog";
import Button from "primevue/button";
import InputText from "primevue/inputtext";
import Checkbox from "primevue/checkbox";
import ProgressSpinner from "primevue/progressspinner";
import { useToast } from "primevue/usetoast";
import { AlertCircle, Sparkles } from "lucide-vue-next";
import type { FileItemModel, MediaPosterCandidate } from "../../../../core/types";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: any; // 严格注入全局 Store 契约
}>();

const toast = useToast();
const visible = ref(false);
const currentFile = ref<FileItemModel | null>(null);

const needsKeyConfig = ref(false);
const inputApiKey = ref("");
const inputBaseUrl = ref("");
const isSavingKey = ref(false);

const searchQuery = ref("");
const searchYear = ref("");
const isSearching = ref(false);
const candidates = ref<MediaPosterCandidate[]>([]);
const selectedItem = ref<MediaPosterCandidate | null>(null);
const isApplying = ref(false);
const saveToFolder = ref(true);

const isAutoMode = ref(true);
const autoStatusText = ref(t("posterPicker.autoStatusDefault"));
const searchError = ref("");
const searchInputRef = ref();

const SUMMARY_TEMPLATE = "Personal home media library application used strictly for personal non-commercial organization, indexing, and viewing posters of family movies across local area network.";

async function copySummaryTemplate() {
  try {
    await navigator.clipboard.writeText(SUMMARY_TEMPLATE);
    toast.add({
      severity: "success",
      summary: t("posterPicker.copiedSummary"),
      detail: t("posterPicker.copiedDetail"),
      life: 3000,
    });
  } catch {
    toast.add({
      severity: "warn",
      summary: t("posterPicker.copyFailed"),
      detail: t("posterPicker.copyManual"),
      life: 3000,
    });
  }
}

function quickExtractTitle(filename: string): { title: string; year?: string } {
  // 1. 去除常见视频扩展名
  let n = filename.replace(/\.(mp4|mkv|avi|mov|wmv|rmvb|flv|ts|iso|m4v|webm)$/i, "").trim();
  // 2. 去除方括号和花括号广告标签
  n = n.replace(/\[.*?\]|【.*?】|\{.*?\}/g, " ");
  // 3. 提取年份 (如 1999, 2024)
  const yearMatch = n.match(/(19\d{2}|20\d{2})/);
  const year = yearMatch ? yearMatch[1] : undefined;
  if (year && n.includes(year)) {
    const parts = n.split(year);
    if (parts[0] && parts[0].trim().length >= 2) {
      n = parts[0];
    }
  }
  // 4. 清理常见压制、分辨率与音视频技术参数
  n = n.replace(
    /(1080p|720p|4k|2160p|bluray|blu-ray|bdrip|hdrip|web-dl|webrip|x264|x265|hevc|aac|dts|hd|bd|国粤英|国英双语|国粤双语|双字|中字|国语|粤语|简繁|内嵌|人工双语)/gi,
    " "
  );
  // 5. 将标点符号归一化为空格并修剪
  n = n.replace(/[._\-+]/g, " ").replace(/\s+/g, " ").trim();
  return { title: n || filename, year };
}

const dialogTitle = computed(() => {
  if (needsKeyConfig.value) return t("posterPicker.headerConfigKey");
  return currentFile.value ? t("posterPicker.headerMatchFile", { name: currentFile.value.name }) : t("posterPicker.headerMatchDefault");
});

/**
 * 打开海报匹配对话框
 */
async function open(file: FileItemModel) {
  currentFile.value = file;
  selectedItem.value = null;
  candidates.value = [];
  searchError.value = "";
  isAutoMode.value = true;
  visible.value = true;

  // 关键：在打开弹窗的第 0 毫秒，立即在本地预提取片名并填充，绝不卡在“分析中...”
  const quick = quickExtractTitle(file.name);
  searchQuery.value = quick.title;
  searchYear.value = quick.year || "";
  autoStatusText.value = t("posterPicker.autoSearchingTitle", { title: quick.title });

  // 1. 检查 TMDB Key 是否已就绪
  await props.fn.system.fetchTmdbConfig();
  if (!props.fn.system.hasTmdbKey) {
    needsKeyConfig.value = true;
    inputApiKey.value = props.fn.system.tmdbApiKey || "";
    inputBaseUrl.value = props.fn.system.tmdbBaseUrl || "";
    return;
  }

  needsKeyConfig.value = false;
  // 触发自动执行：搜到了自动应用并秒关，搜不到停留在界面
  await executeSearch(file.path, true);
}

async function saveKeyAndSearch() {
  if (!inputApiKey.value.trim()) return;
  isSavingKey.value = true;
  try {
    const ok = await props.fn.system.saveTmdbConfig(inputApiKey.value.trim(), inputBaseUrl.value.trim() || undefined);
    if (ok) {
      toast.add({ severity: "success", summary: t("posterPicker.saveSuccess"), detail: t("posterPicker.keyBoundDetail"), life: 2500 });
      needsKeyConfig.value = false;
      if (currentFile.value) {
        await executeSearch(currentFile.value.path, true);
      }
    } else {
      toast.add({ severity: "error", summary: t("posterPicker.saveFailed"), detail: t("posterPicker.keySaveFailedDetail"), life: 3000 });
    }
  } finally {
    isSavingKey.value = false;
  }
}

async function executeSearch(filePath: string, isInitialAuto = false, customQuery?: string, customYear?: number) {
  isSearching.value = true;
  searchError.value = "";
  if (isInitialAuto) {
    autoStatusText.value = t("posterPicker.extractingAndSearching");
  } else {
    autoStatusText.value = t("posterPicker.searchingPoster");
  }

  try {
    const res = await props.fn.explorer.searchPoster(filePath, customQuery, customYear);
    if (res.code === 4001) {
      // 提示未配 Key
      needsKeyConfig.value = true;
      inputApiKey.value = "";
      return;
    }

    if (res.success && res.data && res.data.candidates && res.data.candidates.length > 0) {
      candidates.value = res.data.candidates;
      searchQuery.value = res.data.cleaned_title || "";
      searchYear.value = res.data.cleaned_year ? String(res.data.cleaned_year) : "";
      selectedItem.value = candidates.value[0];

      console.log(
        "%c[TMDB 封面搜索]%c 过滤参数分析结果:",
        "background: #10b981; color: white; padding: 2px 6px; border-radius: 4px; font-weight: bold;",
        "color: inherit;",
        {
          "原始文件全路径": filePath,
          "原始文件名": currentFile.value?.name,
          "🎯 过滤提取片名": res.data.cleaned_title,
          "📅 识别年份": res.data.cleaned_year ?? "未识别",
          "📺 识别类型": res.data.is_tv ? "电视剧/剧集" : "电影",
          "🖼️ 匹配海报数量": candidates.value.length,
          "首选条目": candidates.value[0]?.title ?? "无",
        }
      );

      // 默认选中最佳匹配首选条目，供用户挑选确认
      selectedItem.value = candidates.value[0] || null;
    } else {
      // 没搜到任何结果！停留在界面上，给出醒目错误提示！
      candidates.value = [];
      if (res.data?.cleaned_title && !customQuery) {
        searchQuery.value = res.data.cleaned_title;
      }
      if (res.data?.cleaned_year && !customYear) {
        searchYear.value = String(res.data.cleaned_year);
      }
      searchError.value = res.message || t("posterPicker.noTmdbMatch");
      isAutoMode.value = false;

      // 自动聚焦输入框供用户微调修改
      nextTick(() => {
        const el = searchInputRef.value?.$el || searchInputRef.value;
        if (el && typeof el.focus === "function") {
          el.focus();
          if (typeof el.select === "function") el.select();
        }
      });
    }
  } catch (e: any) {
    candidates.value = [];
    searchError.value = t("posterPicker.requestError", { err: e.message || t("posterPicker.networkFailed") });
    isAutoMode.value = false;
  } finally {
    isSearching.value = false;
  }
}

function handleSearch() {
  if (!currentFile.value) return;
  const y = parseInt(searchYear.value.trim(), 10);
  isAutoMode.value = false; // 手动搜索不再自动关闭，展示结果供挑选
  executeSearch(currentFile.value.path, false, searchQuery.value.trim() || undefined, isNaN(y) ? undefined : y);
}

async function selectAndApply(item: MediaPosterCandidate) {
  selectedItem.value = item;
  await confirmApply();
}

async function confirmApply() {
  if (!currentFile.value || !selectedItem.value || !selectedItem.value.poster_url) return;
  isApplying.value = true;
  try {
    const item = selectedItem.value;
    const ok = await props.fn.explorer.applyPoster(
      currentFile.value.path,
      item.poster_url,
      saveToFolder.value,
      {
        tmdb_id: item.id,
        title: item.title,
        original_title: item.original_title,
        year: item.release_year,
        overview: item.overview,
        vote_average: item.vote_average,
        media_type: item.media_type,
      }
    );
    if (ok) {
      toast.add({
        severity: "success",
        summary: t("posterPicker.applySuccess"),
        detail: t("posterPicker.applySuccessDetail", { title: item.title }),
        life: 3000,
      });
      visible.value = false;
    } else {
      toast.add({ severity: "error", summary: t("posterPicker.applyFailed"), detail: t("posterPicker.applyFailedDetail"), life: 3500 });
    }
  } finally {
    isApplying.value = false;
  }
}

defineExpose({
  open,
});
</script>

<style scoped>
.nature-poster-dialog :deep(.p-dialog-content) {
  padding-top: 0.5rem;
}
</style>
