<template>
  <Dialog
    v-model:visible="visible"
    modal
    :header="t('ollamaGuide.header')"
    :style="{ width: '720px' }"
    class="select-none font-sans"
  >
    <div class="space-y-4 text-sm py-1 font-sans">
      <!-- 1. 硬件显存与自适应推荐横幅 -->
      <div
        class="p-3.5 rounded-xl border flex items-center justify-between transition-all"
        :class="[
          hardwareInfo?.is_dedicated_gpu
            ? 'bg-emerald-50/80 dark:bg-emerald-950/20 border-emerald-200 dark:border-emerald-800/40 text-emerald-900 dark:text-emerald-200'
            : 'bg-amber-50/80 dark:bg-amber-950/20 border-amber-200 dark:border-amber-800/40 text-amber-900 dark:text-amber-200'
        ]"
      >
        <div class="flex items-center space-x-3">
          <div
            class="w-9 h-9 rounded-lg flex items-center justify-center shrink-0"
            :class="[
              hardwareInfo?.is_dedicated_gpu
                ? 'bg-emerald-100 dark:bg-emerald-900/60 text-emerald-700 dark:text-emerald-300'
                : 'bg-amber-100 dark:bg-amber-900/60 text-amber-700 dark:text-amber-300'
            ]"
          >
            <Cpu :size="20" />
          </div>
          <div>
            <div class="font-medium text-sm flex items-center space-x-2">
              <span>{{ hardwareInfo ? hardwareInfo.gpu_name : t('ollamaGuide.detectingGpu') }}</span>
              <span
                v-if="hardwareInfo"
                class="px-2 py-0.5 rounded text-xs font-mono font-medium"
                :class="[
                  hardwareInfo.is_dedicated_gpu
                    ? 'bg-emerald-200/80 dark:bg-emerald-800/60 text-emerald-900 dark:text-emerald-100'
                    : 'bg-amber-200/80 dark:bg-amber-800/60 text-amber-900 dark:text-amber-100'
                ]"
              >
                {{ t('ollamaGuide.vramLabel', { gb: Math.round(hardwareInfo.vram_mb / 1024) }) }}
              </span>
            </div>
            <div class="text-xs opacity-90 mt-1 font-medium">
              {{ t('ollamaGuide.recommendPrefix', { desc: recommendDesc }) }}
            </div>
          </div>
        </div>

        <Button
          size="small"
          severity="secondary"
          text
          class="text-xs px-2.5 font-semibold flex items-center space-x-1"
          :loading="isDetectingHw"
          @click="detectHardware(true)"
        >
          <RefreshCw :size="13" :class="{ 'animate-spin': isDetectingHw }" />
          <span>{{ t('ollamaGuide.redetectBtn') }}</span>
        </Button>
      </div>

      <!-- 2. Ollama 运行状态或安装向导 -->
      <div
        class="p-3.5 rounded-xl border transition-all"
        :class="[
          fn.ai.ollamaTestSuccess
            ? 'bg-emerald-500/10 dark:bg-emerald-500/15 border-emerald-500/30'
            : 'bg-slate-50 dark:bg-slate-800/60 border-slate-200/80 dark:border-slate-700/80'
        ]"
      >
        <div v-if="fn.ai.ollamaTestSuccess" class="flex items-center justify-between">
          <div class="flex items-center space-x-2.5">
            <span class="w-2.5 h-2.5 rounded-full bg-emerald-500 inline-block animate-pulse"></span>
            <span class="font-medium text-slate-800 dark:text-slate-100 text-sm">
              {{ t('ollamaGuide.runningOk') }}
            </span>
            <span class="text-slate-500 dark:text-slate-400 text-xs">
              {{ t('ollamaGuide.runningSummary', { url: fn.ai.ollamaUrl, count: fn.ai.ollamaModels.length }) }}
            </span>
          </div>

          <div class="flex items-center space-x-2">
            <Tag :value="t('ollamaGuide.serviceOkTag')" severity="success" class="text-xs font-normal" />
            <a
              href="https://ollama.com/library"
              target="_blank"
              class="text-primary hover:underline text-xs flex items-center space-x-1 font-medium cursor-pointer"
              @click.prevent="openOllamaLibrary"
            >
              <span>{{ t('ollamaGuide.modelLibBtn') }}</span>
              <ExternalLink :size="13" />
            </a>
          </div>
        </div>

        <div v-else class="flex items-center justify-between">
          <div class="flex items-center space-x-2.5">
            <span class="w-2.5 h-2.5 rounded-full bg-amber-500 inline-block"></span>
            <span class="font-medium text-slate-800 dark:text-slate-200 text-sm">
              {{ t('ollamaGuide.notInstalledPrompt') }}
            </span>
            <span class="text-slate-500 text-xs">{{ t('ollamaGuide.offlineHint') }}</span>
          </div>

          <a
            href="https://ollama.com/download"
            target="_blank"
            class="text-primary hover:underline text-xs flex items-center space-x-1 font-medium cursor-pointer"
            @click.prevent="openOllamaWebsite"
          >
            <span>{{ t('ollamaGuide.downloadOfficialBtn') }}</span>
            <ExternalLink :size="13" />
          </a>
        </div>
      </div>

      <!-- 3. 模型品牌分类与筛选器 -->
      <div class="flex items-center justify-between pt-1">
        <SelectButton
          v-model="selectedBrand"
          :options="brands"
          optionLabel="label"
          optionValue="value"
          size="small"
          :allowEmpty="false"
        />

        <div class="flex items-center space-x-3">
          <Button
            size="small"
            severity="warn"
            text
            class="text-xs p-0 text-amber-600 dark:text-amber-400 hover:text-amber-700 dark:hover:text-amber-300 font-medium hover:underline flex items-center space-x-1"
            @click="openSpeedupGuide"
          >
            <Zap :size="13" class="fill-current text-amber-500" />
            <span>{{ t('ollamaGuide.slowDownloadBtn') }}</span>
          </Button>

          <label class="flex items-center space-x-2 cursor-pointer text-slate-700 dark:text-slate-300 text-xs font-normal">
            <Checkbox
              v-model="onlyVision"
              :binary="true"
            />
            <span>{{ t('ollamaGuide.visionOnlyFilter') }}</span>
          </label>
        </div>
      </div>

      <!-- 4. 模型目录列表 (滚动容器) -->
      <div class="space-y-2.5 max-h-[380px] overflow-y-auto pr-1">
        <div
          v-for="model in filteredModels"
          :key="model.name"
          class="p-3.5 bg-white dark:bg-slate-800/90 rounded-xl border flex items-start justify-between space-x-3.5 hover:border-primary/50 transition-all group shadow-xs"
          :class="[
            isModelDeployed(model.name)
              ? 'border-emerald-500/50 bg-emerald-50/25 dark:bg-emerald-950/15'
              : 'border-slate-200/80 dark:border-slate-700/80'
          ]"
        >
          <div class="flex-1 min-w-0">
            <div class="flex items-center space-x-2 flex-wrap gap-y-1">
              <span class="font-medium text-sm text-slate-900 dark:text-slate-100">{{ model.displayName }}</span>
              <Tag
                v-if="isModelDeployed(model.name)"
                severity="success"
                :value="t('ollamaGuide.deployedTag')"
                class="text-xs font-normal"
              >
                <template #icon>
                  <Check :size="12" class="mr-1" />
                </template>
              </Tag>
              <Tag v-if="model.isVision" severity="help" class="text-xs font-normal">
                <div class="flex items-center space-x-1">
                  <Eye :size="12" />
                  <span>{{ t('ollamaGuide.visionTag') }}</span>
                </div>
              </Tag>
              <Tag :value="model.sizeStr" severity="secondary" class="text-xs font-mono font-normal" />
              <Tag
                :value="model.vramStr"
                :severity="isRecommended(model) ? 'success' : 'secondary'"
                class="text-xs font-mono font-normal"
              />
            </div>

            <p class="text-xs text-slate-600 dark:text-slate-400 mt-1.5 leading-relaxed font-normal">
              {{ model.desc }}
            </p>

            <div class="flex items-center space-x-2 mt-2 font-mono text-xs text-slate-400">
              <span class="font-sans font-normal text-slate-500">{{ t('ollamaGuide.cmdLabel') }}</span>
              <code class="bg-slate-100 dark:bg-slate-900/70 px-2 py-1 rounded text-slate-800 dark:text-slate-200 select-all font-mono font-normal">
                ollama run {{ model.name }}
              </code>
            </div>
          </div>

          <div class="flex flex-col items-end space-y-2 shrink-0 pt-0.5">
            <Button
              size="small"
              severity="secondary"
              outlined
              class="text-xs py-1.5 px-3 font-normal flex items-center space-x-1.5"
              @click="copyCommand(model.name)"
            >
              <Copy :size="13" />
              <span>{{ t('ollamaGuide.copyCmdBtn') }}</span>
            </Button>
            <Button
              v-if="isModelDeployed(model.name)"
              size="small"
              severity="secondary"
              outlined
              class="text-xs py-1.5 px-3 font-medium flex items-center space-x-1.5 !text-emerald-600 dark:!text-emerald-400 !border-emerald-500/40 hover:!bg-emerald-50 dark:hover:!bg-emerald-950/30"
              :loading="deployingModel === model.name"
              :title="t('ollamaGuide.rePullTip')"
              @click="deployModel(model.name)"
            >
              <Check :size="14" />
              <span>{{ t('ollamaGuide.deployedBtn') }}</span>
            </Button>
            <Button
              v-else
              size="small"
              class="text-xs py-1.5 px-3 font-medium flex items-center space-x-1.5"
              :loading="deployingModel === model.name"
              @click="deployModel(model.name)"
            >
              <CloudDownload :size="14" />
              <span>{{ t('ollamaGuide.deployBtn') }}</span>
            </Button>
          </div>
        </div>

        <div v-if="filteredModels.length === 0" class="py-12 text-center text-slate-400 text-sm">
          {{ t('ollamaGuide.noMatchingModels') }}
        </div>
      </div>
    </div>

    <template #footer>
      <div class="flex items-center justify-between w-full">
        <Button
          size="small"
          severity="warn"
          text
          class="text-xs text-amber-600 dark:text-amber-400 hover:text-amber-700 dark:hover:text-amber-300 font-medium flex items-center space-x-1"
          @click="openSpeedupGuide"
        >
          <Zap :size="13" class="fill-current text-amber-500" />
          <span>{{ t('ollamaGuide.slowDownloadBtn') }}</span>
        </Button>
        <Button :label="t('common.close')" severity="secondary" text size="small" @click="visible = false" />
      </div>
    </template>
  </Dialog>

  <!-- 5. 下载提速与防卡小指南弹窗 -->
  <Dialog
    v-model:visible="isSpeedupGuideVisible"
    modal
    :header="t('ollamaGuide.speedGuideHeader')"
    :style="{ width: '560px' }"
    class="select-none font-sans"
  >
    <div class="space-y-4 text-sm py-1 font-sans text-slate-700 dark:text-slate-300">
      <!-- 现象与原因说明 -->
      <div class="p-3.5 rounded-xl bg-amber-50/80 dark:bg-amber-950/20 border border-amber-200/80 dark:border-amber-800/40 text-xs leading-relaxed space-y-1.5">
        <div class="font-semibold text-amber-900 dark:text-amber-200 flex items-center space-x-1.5 text-sm">
          <Zap :size="15" class="fill-current text-amber-500" />
          <span>{{ t('ollamaGuide.speedWhyTitle') }}</span>
        </div>
        <p class="text-amber-800/90 dark:text-amber-300/90">
          {{ t('ollamaGuide.speedWhyDesc') }}
        </p>
      </div>

      <!-- 操作指南 -->
      <div class="space-y-2.5">
        <div class="font-semibold text-slate-800 dark:text-slate-100 text-sm flex items-center space-x-1.5">
          <ShieldCheck :size="16" class="text-primary" />
          <span>{{ t('ollamaGuide.speedHowTitle') }}</span>
        </div>
        <p class="text-xs text-slate-500 dark:text-slate-400">
          {{ t('ollamaGuide.speedHowIntro') }}
        </p>

        <!-- 步骤条卡片 -->
        <div class="space-y-3 text-xs bg-slate-50 dark:bg-slate-800/50 p-3.5 rounded-xl border border-slate-200/80 dark:border-slate-700/80">
          <div class="flex items-start space-x-2.5">
            <span class="w-5 h-5 rounded-full bg-primary/10 text-primary font-bold flex items-center justify-center shrink-0 text-[11px] mt-0.5">1</span>
            <div class="flex-1 space-y-1.5">
              <span>{{ t('ollamaGuide.speedStep1Label') }}</span>
              <div class="flex items-center space-x-2 bg-white dark:bg-slate-900 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700">
                <span class="font-mono text-slate-600 dark:text-slate-300 select-all truncate flex-1 text-xs">
                  {{ ollamaModelPath || '%USERPROFILE%\\.ollama' }}
                </span>
                <Button
                  size="small"
                  severity="secondary"
                  text
                  class="text-xs py-0.5 px-2 flex items-center space-x-1 text-primary shrink-0"
                  @click="copyOllamaModelPath"
                >
                  <Check v-if="hasCopiedPath" :size="13" class="text-emerald-500" />
                  <Copy v-else :size="13" />
                  <span>{{ hasCopiedPath ? t('ollamaGuide.copiedPathBtn') : t('ollamaGuide.copyPathBtn') }}</span>
                </Button>
                <Button
                  size="small"
                  severity="secondary"
                  text
                  class="text-xs py-0.5 px-2 flex items-center space-x-1 text-slate-500 hover:text-primary shrink-0"
                  :title="t('ollamaGuide.openDirTip')"
                  @click="openModelFolder"
                >
                  <FolderOpen :size="13" />
                  <span>{{ t('ollamaGuide.openDirBtn') }}</span>
                </Button>
              </div>
            </div>
          </div>

          <div class="flex items-start space-x-2.5">
            <span class="w-5 h-5 rounded-full bg-primary/10 text-primary font-bold flex items-center justify-center shrink-0 text-[11px]">2</span>
            <div class="flex-1">
              <span>{{ t('ollamaGuide.speedStep2') }}</span>
            </div>
          </div>

          <div class="flex items-start space-x-2.5">
            <span class="w-5 h-5 rounded-full bg-primary/10 text-primary font-bold flex items-center justify-center shrink-0 text-[11px]">3</span>
            <div class="flex-1">
              <span>{{ t('ollamaGuide.speedStep3Prefix') }}<b>{{ t('ollamaGuide.speedStep3Bold1') }}</b>{{ t('ollamaGuide.speedStep3Mid1') }}<b>{{ t('ollamaGuide.speedStep3Bold2') }}</b>{{ t('ollamaGuide.speedStep3Mid2') }}<b>{{ t('ollamaGuide.speedStep3Bold3') }}</b>{{ t('ollamaGuide.speedStep3Suffix') }}</span>
            </div>
          </div>
        </div>
      </div>
    </div>

    <template #footer>
      <div class="flex items-center justify-between w-full">
        <Button
          size="small"
          severity="secondary"
          outlined
          class="text-xs flex items-center space-x-1.5 py-1.5 px-3"
          @click="openWindowsSecuritySettings"
        >
          <Shield :size="14" class="text-primary" />
          <span>{{ t('ollamaGuide.openDefenderBtn') }}</span>
        </Button>

        <Button
          :label="t('ollamaGuide.gotItBtn')"
          size="small"
          class="text-xs py-1.5 px-4"
          @click="isSpeedupGuideVisible = false"
        />
      </div>
    </template>
  </Dialog>
</template>

<script setup lang="ts">
import { ref, computed } from "vue";
import Dialog from "primevue/dialog";
import Button from "primevue/button";
import SelectButton from "primevue/selectbutton";
import Checkbox from "primevue/checkbox";
import Tag from "primevue/tag";
import {
  Cpu,
  ExternalLink,
  Eye,
  RefreshCw,
  Copy,
  CloudDownload,
  Check,
  Zap,
  Shield,
  ShieldCheck,
  FolderOpen,
} from "lucide-vue-next";
import { useToast } from "primevue/usetoast";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { SystemHardwareInfo } from "../../../../core/types";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

interface ModelCatalogItem {
  brand: string;
  name: string;
  displayName: string;
  sizeStr: string;
  vramStr: string;
  minVramMb: number;
  isVision: boolean;
  desc: string;
}

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const emit = defineEmits<{
  (e: "refresh-needed"): void;
}>();

const visible = ref(false);
const toast = useToast();
const isDetectingHw = ref(false);
const deployingModel = ref<string | null>(null);

const hardwareInfo = ref<SystemHardwareInfo | null>(null);
const selectedBrand = ref<string>("all");
const onlyVision = ref<boolean>(false);

const brands = computed(() => [
  { label: t("ollamaGuide.brandAll"), value: "all" },
  { label: "Qwen", value: "Qwen" },
  { label: "DeepSeek", value: "DeepSeek" },
  { label: "GLM", value: "GLM" },
  { label: "Llama", value: "Llama" },
]);

const modelCatalog = computed<ModelCatalogItem[]>(() => [
  // --- 阿里通义千问 (Qwen) ---
  {
    brand: "Qwen",
    name: "qwen2.5:3b",
    displayName: t("ollamaGuide.models.qwen3bName"),
    sizeStr: "1.9 GB",
    vramStr: "≥ 4 GB",
    minVramMb: 3500,
    isVision: false,
    desc: t("ollamaGuide.models.qwen3bDesc"),
  },
  {
    brand: "Qwen",
    name: "qwen2.5vl:3b",
    displayName: t("ollamaGuide.models.qwenvl3bName"),
    sizeStr: "3.2 GB",
    vramStr: "≥ 4 GB ~ 6 GB",
    minVramMb: 4000,
    isVision: true,
    desc: t("ollamaGuide.models.qwenvl3bDesc"),
  },
  {
    brand: "Qwen",
    name: "qwen2.5:7b",
    displayName: t("ollamaGuide.models.qwen7bName"),
    sizeStr: "4.7 GB",
    vramStr: "≥ 8 GB",
    minVramMb: 7500,
    isVision: false,
    desc: t("ollamaGuide.models.qwen7bDesc"),
  },
  {
    brand: "Qwen",
    name: "qwen2.5vl:7b",
    displayName: t("ollamaGuide.models.qwenvl7bName"),
    sizeStr: "5.8 GB",
    vramStr: "≥ 12 GB",
    minVramMb: 11000,
    isVision: true,
    desc: t("ollamaGuide.models.qwenvl7bDesc"),
  },
  {
    brand: "Qwen",
    name: "qwen2.5:14b",
    displayName: t("ollamaGuide.models.qwen14bName"),
    sizeStr: "9.0 GB",
    vramStr: "≥ 16 GB",
    minVramMb: 15000,
    isVision: false,
    desc: t("ollamaGuide.models.qwen14bDesc"),
  },
  {
    brand: "Qwen",
    name: "qwen2.5:32b",
    displayName: t("ollamaGuide.models.qwen32bName"),
    sizeStr: "20 GB",
    vramStr: "≥ 24 GB (RTX 3090/4090/5080)",
    minVramMb: 23000,
    isVision: false,
    desc: t("ollamaGuide.models.qwen32bDesc"),
  },
  {
    brand: "Qwen",
    name: "qwen2.5:72b",
    displayName: t("ollamaGuide.models.qwen72bName"),
    sizeStr: "47 GB",
    vramStr: t("ollamaGuide.models.qwen72bVram"),
    minVramMb: 46000,
    isVision: false,
    desc: t("ollamaGuide.models.qwen72bDesc"),
  },
  {
    brand: "Qwen",
    name: "qwen2.5vl:72b",
    displayName: t("ollamaGuide.models.qwenvl72bName"),
    sizeStr: "50 GB",
    vramStr: t("ollamaGuide.models.qwenvl72bVram"),
    minVramMb: 48000,
    isVision: true,
    desc: t("ollamaGuide.models.qwenvl72bDesc"),
  },

  // --- 深度求索 (DeepSeek) ---
  {
    brand: "DeepSeek",
    name: "deepseek-r1:1.5b",
    displayName: t("ollamaGuide.models.ds15bName"),
    sizeStr: "1.1 GB",
    vramStr: "≥ 2 GB ~ 4 GB",
    minVramMb: 2000,
    isVision: false,
    desc: t("ollamaGuide.models.ds15bDesc"),
  },
  {
    brand: "DeepSeek",
    name: "deepseek-r1:7b",
    displayName: t("ollamaGuide.models.ds7bName"),
    sizeStr: "4.7 GB",
    vramStr: "≥ 8 GB",
    minVramMb: 7500,
    isVision: false,
    desc: t("ollamaGuide.models.ds7bDesc"),
  },
  {
    brand: "DeepSeek",
    name: "deepseek-r1:14b",
    displayName: t("ollamaGuide.models.ds14bName"),
    sizeStr: "9.0 GB",
    vramStr: "≥ 16 GB",
    minVramMb: 15000,
    isVision: false,
    desc: t("ollamaGuide.models.ds14bDesc"),
  },
  {
    brand: "DeepSeek",
    name: "deepseek-r1:32b",
    displayName: t("ollamaGuide.models.ds32bName"),
    sizeStr: "20 GB",
    vramStr: "≥ 24 GB",
    minVramMb: 23000,
    isVision: false,
    desc: t("ollamaGuide.models.ds32bDesc"),
  },
  {
    brand: "DeepSeek",
    name: "deepseek-r1:70b",
    displayName: t("ollamaGuide.models.ds70bName"),
    sizeStr: "43 GB",
    vramStr: "≥ 48 GB",
    minVramMb: 45000,
    isVision: false,
    desc: t("ollamaGuide.models.ds70bDesc"),
  },
  {
    brand: "DeepSeek",
    name: "deepseek-r1:671b",
    displayName: t("ollamaGuide.models.ds671bName"),
    sizeStr: "404 GB",
    vramStr: t("ollamaGuide.models.ds671bVram"),
    minVramMb: 300000,
    isVision: false,
    desc: t("ollamaGuide.models.ds671bDesc"),
  },

  // --- 智谱清言 (GLM) ---
  {
    brand: "GLM",
    name: "glm-edge:1.5b",
    displayName: t("ollamaGuide.models.glm15bName"),
    sizeStr: "1.2 GB",
    vramStr: "≥ 2 GB / CPU",
    minVramMb: 2000,
    isVision: false,
    desc: t("ollamaGuide.models.glm15bDesc"),
  },
  {
    brand: "GLM",
    name: "glm-edge:4b",
    displayName: t("ollamaGuide.models.glm4bName"),
    sizeStr: "2.6 GB",
    vramStr: t("ollamaGuide.models.glm4bVram"),
    minVramMb: 3800,
    isVision: false,
    desc: t("ollamaGuide.models.glm4bDesc"),
  },
  {
    brand: "GLM",
    name: "glm-4v:9b",
    displayName: t("ollamaGuide.models.glm4vName"),
    sizeStr: "6.5 GB",
    vramStr: "≥ 12 GB",
    minVramMb: 11000,
    isVision: true,
    desc: t("ollamaGuide.models.glm4vDesc"),
  },
  {
    brand: "GLM",
    name: "glm4:9b",
    displayName: t("ollamaGuide.models.glm4Name"),
    sizeStr: "5.5 GB",
    vramStr: "≥ 8 GB ~ 10 GB",
    minVramMb: 8500,
    isVision: false,
    desc: t("ollamaGuide.models.glm4Desc"),
  },

  // --- Meta (Llama) ---
  {
    brand: "Llama",
    name: "llama3.2:3b",
    displayName: t("ollamaGuide.models.llama32Name"),
    sizeStr: "2.0 GB",
    vramStr: "≥ 4 GB",
    minVramMb: 3600,
    isVision: false,
    desc: t("ollamaGuide.models.llama32Desc"),
  },
  {
    brand: "Llama",
    name: "llama3.2-vision:11b",
    displayName: t("ollamaGuide.models.llama32vName"),
    sizeStr: "7.9 GB",
    vramStr: "≥ 14 GB ~ 16 GB",
    minVramMb: 14000,
    isVision: true,
    desc: t("ollamaGuide.models.llama32vDesc"),
  },
  {
    brand: "Llama",
    name: "llama3.3:70b",
    displayName: t("ollamaGuide.models.llama33Name"),
    sizeStr: "43 GB",
    vramStr: "≥ 48 GB",
    minVramMb: 45000,
    isVision: false,
    desc: t("ollamaGuide.models.llama33Desc"),
  },
  {
    brand: "Llama",
    name: "llama3.2-vision:90b",
    displayName: t("ollamaGuide.models.llama90vName"),
    sizeStr: "55 GB",
    vramStr: t("ollamaGuide.models.llama90vVram"),
    minVramMb: 60000,
    isVision: true,
    desc: t("ollamaGuide.models.llama90vDesc"),
  },
]);

const filteredModels = computed(() => {
  return modelCatalog.value.filter((m) => {
    if (selectedBrand.value !== "all" && m.brand !== selectedBrand.value) {
      return false;
    }
    if (onlyVision.value && !m.isVision) {
      return false;
    }
    return true;
  });
});

const recommendDesc = computed(() => {
  if (!hardwareInfo.value) return t("ollamaGuide.analyzingGpu");
  const vram = hardwareInfo.value.vram_mb;
  if (vram >= 40000) return t("ollamaGuide.rec40G");
  if (vram >= 20000) return t("ollamaGuide.rec20G");
  if (vram >= 10000) return t("ollamaGuide.rec10G");
  if (vram >= 5000) return t("ollamaGuide.rec5G");
  if (vram >= 3000) return t("ollamaGuide.rec3G");
  return t("ollamaGuide.recCpu");
});

function isModelDeployed(catalogModelName: string): boolean {
  const installed = props.fn.ai.ollamaModels || [];
  if (!installed.length) return false;
  const target = catalogModelName.toLowerCase().trim();
  const targetBase = target.includes(":") ? target.split(":")[0] : target;
  const targetTag = target.includes(":") ? target.split(":")[1] : "";

  return installed.some((m) => {
    const item = m.toLowerCase().trim();
    if (item === target) return true;
    const itemBase = item.includes(":") ? item.split(":")[0] : item;
    const itemTag = item.includes(":") ? item.split(":")[1] : "";
    if (itemBase === targetBase) {
      if (itemTag === targetTag) return true;
      if (!targetTag && itemTag === "latest") return true;
      if (targetTag === "latest" && !itemTag) return true;
    }
    return false;
  });
}

function isRecommended(model: ModelCatalogItem): boolean {
  if (!hardwareInfo.value) return false;
  const vram = hardwareInfo.value.vram_mb;
  return model.minVramMb <= vram && model.minVramMb >= vram * 0.45;
}

async function detectHardware(refresh = false) {
  isDetectingHw.value = true;
  try {
    const hw = await props.fn.ai.fetchHardware(props.fn.devices.localDevice.endpoint, refresh);
    hardwareInfo.value = hw;
    // 重新检测时，同步刷新已部署模型列表与 Ollama 状态
    await props.fn.ai.testOllama(true, props.fn.devices.localDevice.endpoint);
  } finally {
    isDetectingHw.value = false;
  }
}

async function openOllamaWebsite() {
  try {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl("https://ollama.com/download");
  } catch (_) {
    window.open("https://ollama.com/download", "_blank");
  }
}

async function openOllamaLibrary() {
  try {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl("https://ollama.com/library");
  } catch (_) {
    window.open("https://ollama.com/library", "_blank");
  }
}

async function copyCommand(modelName: string) {
  const cmd = `ollama run ${modelName}`;
  try {
    await navigator.clipboard.writeText(cmd);
    toast.add({
      severity: "success",
      summary: t("ollamaGuide.cmdCopied"),
      detail: cmd,
      life: 2500,
    });
  } catch (_) {
    toast.add({ severity: "info", summary: t("ollamaGuide.copyContent"), detail: cmd, life: 3000 });
  }
}

async function deployModel(modelName: string) {
  deployingModel.value = modelName;
  try {
    const res = await props.fn.ai.deployModel(
      modelName,
      props.fn.devices.localDevice.endpoint
    );
    if (res && res.success) {
      toast.add({
        severity: "success",
        summary: t("ollamaGuide.deployTriggered"),
        detail: res.message || t("ollamaGuide.deployRunning", { name: modelName }),
        life: 4000,
      });
      emit("refresh-needed");
    } else {
      toast.add({
        severity: "warn",
        summary: t("ollamaGuide.deployResponse"),
        detail: res?.message || t("ollamaGuide.deployFailedDetail"),
        life: 3000,
      });
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("ollamaGuide.deployError"), detail: e.message, life: 4000 });
  } finally {
    deployingModel.value = null;
  }
}

const isSpeedupGuideVisible = ref(false);
const hasCopiedPath = ref(false);
const ollamaModelPath = ref("");

async function initOllamaPath() {
  if (ollamaModelPath.value) return;
  try {
    const { homeDir } = await import("@tauri-apps/api/path");
    const home = await homeDir();
    if (home) {
      const cleanHome = home.replace(/[/\\]+$/, "");
      const isWin = navigator.userAgent.includes("Win") || cleanHome.includes(":");
      ollamaModelPath.value = isWin ? `${cleanHome}\\.ollama` : `${cleanHome}/.ollama`;
      return;
    }
  } catch (_) {}
  ollamaModelPath.value = "%USERPROFILE%\\.ollama";
}

function openSpeedupGuide() {
  initOllamaPath();
  isSpeedupGuideVisible.value = true;
}

async function copyOllamaModelPath() {
  const p = ollamaModelPath.value || "%USERPROFILE%\\.ollama";
  try {
    await navigator.clipboard.writeText(p);
    hasCopiedPath.value = true;
    toast.add({
      severity: "success",
      summary: t("ollamaGuide.pathCopied"),
      detail: p,
      life: 2500,
    });
    setTimeout(() => {
      hasCopiedPath.value = false;
    }, 2500);
  } catch (_) {
    toast.add({ severity: "info", summary: t("ollamaGuide.copyContent"), detail: p, life: 3000 });
  }
}

async function openWindowsSecuritySettings() {
  try {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl("windowsdefender://threatsettings");
  } catch (_) {
    try {
      window.open("windowsdefender://threatsettings", "_blank");
    } catch {
      toast.add({
        severity: "info",
        summary: t("ollamaGuide.openSecManualTitle"),
        detail: t("ollamaGuide.openSecManualDetail"),
        life: 5000,
      });
    }
  }
}

async function openModelFolder() {
  if (ollamaModelPath.value && props.fn?.system?.openInExplorer) {
    await props.fn.system.openInExplorer(ollamaModelPath.value);
  }
}

function open() {
  visible.value = true;
  detectHardware(false);
  props.fn.ai.testOllama(true, props.fn.devices.localDevice.endpoint);
  initOllamaPath();
}

defineExpose({
  open,
});
</script>
