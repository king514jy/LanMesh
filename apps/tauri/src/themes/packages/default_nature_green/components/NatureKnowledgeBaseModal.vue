<template>
  <Dialog
    v-model:visible="visible"
    modal
    :showHeader="false"
    :closable="false"
    :dismissableMask="true"
    class="nature-kb-modal !max-w-6xl !w-[94vw] !h-[88vh] !rounded-2xl !p-0 !overflow-hidden bg-white/95 dark:bg-slate-900/95 backdrop-blur-xl border border-slate-200/80 dark:border-slate-800 shadow-2xl"
  >
    <div class="flex flex-col h-full overflow-hidden select-none">
      <!-- 1. 顶部 Header -->
      <div class="h-14 px-6 border-b border-slate-200/80 dark:border-slate-800/80 flex items-center justify-between bg-slate-50/50 dark:bg-slate-900/50 shrink-0">
        <div class="flex items-center space-x-3">
          <div class="w-8 h-8 rounded-lg bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 flex items-center justify-center">
            <Brain :size="20" />
          </div>
          <div>
            <div class="text-sm font-semibold text-slate-800 dark:text-slate-100 flex items-center gap-2">
              <span>{{ tr('kbModal.title') }}</span>
              <span class="text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 font-mono">{{ tr('kbModal.badge') }}</span>
            </div>
            <div class="text-xs text-slate-400 dark:text-slate-500">
              {{ tr('kbModal.subtitle') }}
            </div>
          </div>
        </div>

        <div class="flex items-center space-x-2">
          <Button
            size="small"
            severity="secondary"
            outlined
            class="!text-xs !py-1 !px-2.5 flex items-center gap-1.5"
            :loading="fn.kb.isRefreshing"
            @click="fn.kb.refreshOverview()"
            :title="tr('kbModal.reclusterTip')"
          >
            <RefreshCw :size="13" :class="{ 'animate-spin': fn.kb.isRefreshing }" />
            <span>{{ tr('kbModal.reclusterBtn') }}</span>
          </Button>

          <Button
            text
            rounded
            severity="secondary"
            size="small"
            class="!w-8 !h-8 !p-0 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
            @click="visible = false"
          >
            <X :size="18" />
          </Button>
        </div>
      </div>

      <!-- 2. 中间主要内容区 (分左右或上下) -->
      <div class="flex-1 flex overflow-hidden">
        <!-- 左侧/主体：简报 + 主题领域看板 + 文档列表 -->
        <div class="flex-1 flex flex-col overflow-y-auto p-6 space-y-6">
          <!-- A. AI 宏观知识简报 (Executive Knowledge Digest) -->
          <div class="rounded-xl border border-emerald-500/20 bg-gradient-to-r from-emerald-500/5 via-teal-500/5 to-transparent p-4 relative overflow-hidden shrink-0">
            <!-- 顶部状态栏与操作按钮 -->
            <div class="flex items-center justify-between mb-2.5 pb-2.5 border-b border-emerald-500/10">
              <div class="flex items-center space-x-2">
                <!-- 状态徽章 -->
                <div
                  v-if="fn.kb.digest?.is_ai_refined"
                  class="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-xs font-medium bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 border border-emerald-500/20 shadow-xs"
                >
                  <Sparkles :size="13" class="text-emerald-500" />
                  <span class="font-semibold">{{ tr('kbModal.aiSummaryReady') }}</span>
                  <span v-if="fn.kb.digest?.refinement_model" class="text-[10px] text-slate-400 font-mono ml-0.5">({{ fn.kb.digest.refinement_model }})</span>
                </div>
                <div
                  v-else
                  class="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-xs font-medium bg-amber-500/10 text-amber-700 dark:text-amber-400 border border-amber-500/20 shadow-xs"
                  :title="tr('kbModal.localRuleTip')"
                >
                  <Clock :size="13" class="text-amber-500" />
                  <span class="font-semibold">{{ tr('kbModal.outlineOverview') }}</span>
                </div>

                <div class="text-[11px] text-slate-400 font-mono ml-2">
                  {{ tr('kbModal.statsSummary', { docs: fn.kb.stats?.total_documents || 0, chars: Math.round((fn.kb.stats?.total_chars || 0) / 10000 * 10) / 10 }) }}
                </div>
              </div>

              <!-- 右侧交互按钮：一键AI智能精炼 / 配置模型 -->
              <div class="flex items-center space-x-2">
                <Button
                  v-if="!fn.kb.digest?.has_available_model"
                  size="small"
                  severity="warn"
                  outlined
                  class="!text-xs !py-1 !px-2.5 flex items-center gap-1.5 text-amber-700 dark:text-amber-400 border-amber-500/40 hover:bg-amber-50 dark:hover:bg-amber-950/30"
                  @click="handleOpenAiSettings"
                  :title="tr('kbModal.noModelTip')"
                >
                  <Settings :size="13" />
                  <span>{{ tr('kbModal.configAiBtn') }}</span>
                </Button>

                <Button
                  v-else
                  size="small"
                  class="!text-xs !py-1 !px-3 flex items-center gap-1.5 !bg-emerald-600 hover:!bg-emerald-700 !text-white shadow-xs font-medium"
                  :loading="fn.kb.isRefining"
                  :disabled="fn.kb.isRefining || (fn.kb.stats?.total_documents === 0)"
                  @click="handleRefine"
                  :title="fn.kb.digest?.is_ai_refined ? tr('kbModal.reAnalyzeTip') : tr('kbModal.refineTip')"
                >
                  <Sparkles v-if="!fn.kb.isRefining" :size="13" />
                  <span>{{ fn.kb.digest?.is_ai_refined ? tr('kbModal.reRefineBtn') : tr('kbModal.oneClickRefineBtn') }}</span>
                </Button>
              </div>
            </div>

            <!-- 正文描述 -->
            <p class="text-xs text-slate-600 dark:text-slate-300 leading-relaxed whitespace-pre-wrap">
              {{ fn.kb.digest?.summary_text || tr('kbModal.defaultDigest') }}
            </p>

            <div v-if="!fn.kb.digest?.is_ai_refined" class="mt-2 text-[11px] text-amber-700/80 dark:text-amber-400/80 flex items-center gap-1">
              <span>{{ tr('kbModal.ruleHint') }}</span>
            </div>

            <!-- 核心超边实体标签 -->
            <div v-if="fn.kb.digest?.top_entities?.length" class="mt-3 flex items-center gap-1.5 flex-wrap">
              <span class="text-[11px] text-slate-400">{{ tr('kbModal.coreEntities') }}</span>
              <span
                v-for="ent in fn.kb.digest.top_entities"
                :key="ent"
                class="text-[11px] px-2 py-0.5 rounded-full bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300 border border-slate-200/60 dark:border-slate-700/60 font-mono"
              >
                #{{ ent }}
              </span>
            </div>
          </div>

          <!-- B. 业务主题领域看板 (Semantic Topic Clusters) -->
          <div>
            <div class="flex items-center justify-between mb-3">
              <h3 class="text-xs font-bold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                {{ tr('kbModal.topicClustersTitle') }}
              </h3>
              <span class="text-xs text-slate-400">{{ tr('kbModal.clusterCount', { count: fn.kb.topics.length }) }}</span>
            </div>

            <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
              <div
                v-for="t in fn.kb.topics"
                :key="t.topic_id"
                class="rounded-xl border p-3.5 transition-all cursor-pointer flex flex-col justify-between"
                :class="fn.kb.currentTopicId === t.topic_id
                  ? 'border-emerald-500 bg-emerald-50/50 dark:bg-emerald-950/20 shadow-md ring-1 ring-emerald-500/20'
                  : 'border-slate-200/80 dark:border-slate-800 bg-white/60 dark:bg-slate-850/60 hover:border-slate-300 dark:hover:border-slate-700'"
                @click="fn.kb.selectTopic(t.topic_id)"
              >
                <div>
                  <div class="flex items-center justify-between mb-1.5">
                    <span class="text-xs font-semibold text-slate-800 dark:text-slate-100 flex items-center gap-1.5">
                      <Folder :size="14" class="text-emerald-500" />
                      {{ t.name }}
                    </span>
                    <span
                      class="text-[10px] font-mono px-1.5 py-0.2 rounded"
                      :class="t.doc_count > 0 ? 'bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 font-bold' : 'bg-slate-100 dark:bg-slate-800 text-slate-400'"
                    >
                      {{ tr('kbModal.docCountUnit', { count: t.doc_count }) }}
                    </span>
                  </div>
                  <p class="text-[11px] text-slate-500 dark:text-slate-400 line-clamp-2 leading-relaxed">
                    {{ t.summary }}
                  </p>
                </div>
              </div>
            </div>
          </div>

          <!-- C. 选中主题分类下的文档列表 (Documents under active topic) -->
          <div class="flex-1 flex flex-col min-h-[220px]">
            <div class="flex items-center justify-between mb-2">
              <h3 class="text-xs font-bold uppercase tracking-wider text-slate-500 dark:text-slate-400 flex items-center gap-2">
                <span>{{ fn.kb.currentTopic?.name || tr('kbModal.categoryDocsFallback') }}</span>
                <span class="text-[11px] text-slate-400 font-normal">{{ tr('kbModal.topicDocCount', { count: fn.kb.topicDocuments.length }) }}</span>
              </h3>
            </div>

            <div v-if="fn.kb.topicDocuments.length === 0" class="flex-1 flex flex-col items-center justify-center text-slate-400 py-8 border border-dashed border-slate-200 dark:border-slate-800 rounded-xl">
              <FileText :size="28" class="opacity-40 mb-2" />
              <p class="text-xs">{{ tr('kbModal.noTopicDocs') }}</p>
            </div>

            <div v-else class="grid grid-cols-1 md:grid-cols-2 gap-2">
              <div
                v-for="doc in fn.kb.topicDocuments"
                :key="doc.file_hash"
                class="rounded-lg border p-3 transition-all cursor-pointer flex items-start justify-between"
                :class="fn.kb.selectedDocument?.file_hash === doc.file_hash
                  ? 'border-emerald-500 bg-emerald-50/30 dark:bg-emerald-950/20'
                  : 'border-slate-200/70 dark:border-slate-800/80 bg-white/40 dark:bg-slate-850/40 hover:bg-slate-50 dark:hover:bg-slate-800/60'"
                @click="fn.kb.selectDocument(doc)"
              >
                <div class="min-w-0 flex-1 pr-2">
                  <div class="text-xs font-medium text-slate-800 dark:text-slate-200 truncate flex items-center gap-1.5">
                    <span class="uppercase text-[9px] font-mono px-1 py-0.2 rounded bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300">
                      {{ doc.format }}
                    </span>
                    <span class="truncate">{{ doc.title }}</span>
                  </div>
                  <p class="text-[11px] text-slate-400 dark:text-slate-500 truncate mt-1">
                    {{ doc.preview }}
                  </p>
                </div>
                <div class="text-[10px] text-slate-400 font-mono shrink-0">
                  {{ tr('kbModal.charCountExact', { chars: doc.char_count }) }}
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- 右侧：选中单篇文档的实时排版 Markdown 预览抽屉 -->
        <div class="w-80 border-l border-slate-200/80 dark:border-slate-800/80 bg-slate-50/40 dark:bg-slate-900/40 flex flex-col shrink-0 overflow-hidden">
          <div class="h-10 px-4 border-b border-slate-200/80 dark:border-slate-800/80 flex items-center justify-between text-xs font-semibold text-slate-700 dark:text-slate-200 shrink-0">
            <span class="flex items-center gap-1.5">
              <Eye :size="13" class="text-emerald-500" />
              {{ tr('kbModal.markdownPreviewTitle') }}
            </span>
            <span v-if="fn.kb.selectedDocument" class="text-[10px] font-mono text-slate-400 uppercase">
              {{ fn.kb.selectedDocument.format }}
            </span>
          </div>

          <div v-if="fn.kb.selectedDocument" class="flex-1 overflow-y-auto p-4 space-y-3 text-xs leading-relaxed">
            <div class="font-bold text-slate-800 dark:text-slate-100 text-sm">
              {{ fn.kb.selectedDocument.title }}
            </div>
            <div class="text-[10px] text-slate-400 font-mono pb-2 border-b border-slate-200 dark:border-slate-800">
              {{ tr('kbModal.metaSummary', { chars: fn.kb.selectedDocument.char_count, format: fn.kb.selectedDocument.format }) }}
            </div>
            <div class="text-slate-600 dark:text-slate-300 font-sans whitespace-pre-wrap select-text">
              {{ fn.kb.selectedDocument.markdown_content }}
            </div>
          </div>

          <div v-else class="flex-1 flex flex-col items-center justify-center text-slate-400 p-6 text-center">
            <BookOpen :size="24" class="opacity-40 mb-2" />
            <p class="text-xs">{{ tr('kbModal.selectDocHint') }}</p>
          </div>
        </div>
      </div>
    </div>
  </Dialog>
</template>

<script setup lang="ts">
import { ref, watch } from "vue";
import Dialog from "primevue/dialog";
import Button from "primevue/button";
import {
  Brain, Sparkles, RefreshCw, X, Folder, FileText, Eye, BookOpen, Clock, Settings
} from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { useNatureI18n } from "../i18n";

const { t: tr } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
  modelValue: boolean;
}>();

const emit = defineEmits<{
  (e: "update:modelValue", value: boolean): void;
  (e: "openSettings", tab?: "general" | "shortcuts" | "plugins" | "accounts" | "appearance" | "ai"): void;
}>();

const visible = ref(props.modelValue);

async function handleRefine() {
  try {
    await props.fn.kb.refineOverview();
  } catch (err: any) {
    console.error("AI Refine failed:", err);
  }
}

function handleOpenAiSettings() {
  visible.value = false;
  emit("openSettings", "ai");
}

watch(
  () => props.modelValue,
  (val) => {
    visible.value = val;
    if (val) {
      props.fn.kb.loadOverview(true);
    }
  }
);

watch(visible, (val) => {
  emit("update:modelValue", val);
});
</script>
