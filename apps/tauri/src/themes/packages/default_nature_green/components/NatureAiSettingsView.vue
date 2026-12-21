<template>
  <div class="space-y-5 py-1 font-sans">
    <!-- 二级导航 Menu：本地模型 / 三方助手 / 人脸标记（与快捷键设置胶囊风格完全统一） -->
    <div class="flex items-center justify-center pb-1">
      <div class="max-w-[390px] w-full p-1 rounded-2xl bg-black/[0.04] dark:bg-white/[0.05] border border-black/[0.03] dark:border-white/[0.06] flex space-x-1 shadow-inner">
        <button
          type="button"
          @click="aiSubTab = 'local'"
          class="flex-1 flex items-center justify-center space-x-1.5 py-1.5 px-3 rounded-xl text-xs font-medium transition-all cursor-pointer"
          :class="aiSubTab === 'local'
            ? 'bg-white dark:bg-slate-800 text-primary shadow-xs font-semibold'
            : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'"
        >
          <Cpu :size="14" />
          <span>{{ t('aiSettings.tabLocal') }}</span>
        </button>
        <button
          type="button"
          @click="aiSubTab = 'assistant'"
          class="flex-1 flex items-center justify-center space-x-1.5 py-1.5 px-3 rounded-xl text-xs font-medium transition-all cursor-pointer"
          :class="aiSubTab === 'assistant'
            ? 'bg-white dark:bg-slate-800 text-primary shadow-xs font-semibold'
            : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'"
        >
          <Sparkles :size="14" />
          <span>{{ t('aiSettings.tabAssistants') }}</span>
        </button>
        <button
          type="button"
          @click="switchToFacesTab"
          class="flex-1 flex items-center justify-center space-x-1.5 py-1.5 px-3 rounded-xl text-xs font-medium transition-all cursor-pointer"
          :class="aiSubTab === 'faces'
            ? 'bg-white dark:bg-slate-800 text-primary shadow-xs font-semibold'
            : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'"
        >
          <Users :size="14" />
          <span>{{ t('aiSettings.tabFaces') }}</span>
        </button>
      </div>
    </div>

    <!-- ==================== 子菜单 1：本地模型 ==================== -->
    <div v-show="aiSubTab === 'local'" class="space-y-6">
    <!-- 本地服务 -->
    <div>
      <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
        <div>
          <h3 class="flex items-center gap-2 text-base font-semibold text-slate-800 dark:text-slate-100">
            <Cpu :size="17" class="text-primary" />
            {{ t('aiSettings.ollamaTitle') }}
          </h3>
          <p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
            {{ t('aiSettings.ollamaDesc') }}
          </p>
        </div>

        <Button
          size="small"
          severity="secondary"
          text
          class="text-xs p-0 text-primary font-normal flex items-center space-x-1"
          @click="openOllamaGuide"
        >
          <Compass :size="14" />
          <span class="underline underline-offset-4">{{ t('aiSettings.installGuideBtn') }}</span>
        </Button>
      </div>

      <div class="nature-ai-group p-3.5 rounded-xl border space-y-3">
        <label for="ai-ollama-url" class="block text-sm font-medium">{{ t('aiSettings.ollamaUrlLabel') }}</label>
        <div class="flex flex-wrap items-center gap-2">
          <InputText
            id="ai-ollama-url"
            v-model="fn.ai.ollamaUrl"
            placeholder="http://127.0.0.1:11434"
            class="min-w-0 flex-[1_1_13rem] text-sm py-1.5 px-3 font-mono"
            @blur="fn.ai.saveOllamaConfig(localEndpoint)"
          />
          <Button
            size="small"
            severity="secondary"
            outlined
            :loading="fn.ai.ollamaTesting"
            class="text-xs whitespace-nowrap py-1.5 px-3 font-medium flex items-center space-x-1.5"
            @click="fn.ai.testOllama(false, localEndpoint)"
          >
            <RefreshCw :size="13" :class="{ 'animate-spin': fn.ai.ollamaTesting }" />
            <span>{{ t('aiSettings.checkConnBtn') }}</span>
          </Button>
        </div>

        <div v-if="fn.ai.ollamaTestMsg || fn.ai.ollamaTestSuccess === false" role="status" class="flex items-center gap-2 text-xs">
          <span
            class="w-2.5 h-2.5 rounded-full inline-block shrink-0"
            :class="fn.ai.ollamaTestSuccess ? 'bg-emerald-500' : 'bg-rose-500'"
          ></span>
          <span :class="fn.ai.ollamaTestSuccess ? 'text-emerald-700 dark:text-emerald-300 font-medium' : 'text-rose-700 dark:text-rose-300 font-medium'">
            {{ fn.ai.ollamaTestSuccess ? fn.ai.ollamaTestMsg : t('aiSettings.ollamaLoadFail') }}
          </span>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-slate-200/60 dark:border-slate-700/60">
          <div class="text-xs text-slate-600 dark:text-slate-300 min-w-0">
            <span>{{ t('aiSettings.chatEndpointLabel') }}</span>
            <span class="font-mono text-slate-800 dark:text-slate-100 break-all">{{ ollamaChatEndpointUrl }}</span>
          </div>
          <Button
            size="small"
            severity="secondary"
            outlined
            class="text-xs whitespace-nowrap py-1 px-2.5 font-normal flex items-center gap-1 shrink-0"
            @click="handleCopyText(ollamaChatEndpointUrl, t('aiSettings.copiedChatEndpoint'))"
          >
            <Copy :size="13" />
            <span>{{ t('aiSettings.copyEndpointBtn') }}</span>
          </Button>
        </div>

        <div v-if="fn.ai.ollamaModels.length > 0" class="pt-2 border-t border-slate-200/60 dark:border-slate-700/60">
          <div class="text-xs text-slate-500 dark:text-slate-400 font-medium mb-2">{{ t('aiSettings.availableModelsTitle') }}</div>
          <div class="flex flex-wrap gap-2">
            <Tag
              v-for="m in fn.ai.ollamaModels"
              :key="m"
              severity="secondary"
              class="text-xs font-mono font-medium cursor-pointer hover:opacity-80 transition-opacity"
              :title="t('aiSettings.clickCopyModelTitle', { name: m })"
              @click="handleCopyText(m, t('aiSettings.copiedModelName', { name: m }))"
            >
              <span class="inline-flex items-center gap-1">
                <span>{{ m }}</span>
                <Copy :size="11" class="opacity-60" />
              </span>
            </Tag>
          </div>
        </div>
      </div>
    </div>

    <!-- 在线服务 -->
    <div>
      <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
        <div>
          <h3 class="flex items-center gap-2 text-base font-semibold text-slate-800 dark:text-slate-100">
            <Cloud :size="17" class="text-primary" />
            {{ t('aiSettings.onlineAiTitle') }}
          </h3>
          <p class="mt-1 text-xs text-slate-500 dark:text-slate-400">{{ t('aiSettings.onlineAiDesc') }}</p>
        </div>

        <Button
          size="small"
          class="text-xs py-1.5 px-3 font-normal flex items-center space-x-1"
          @click="openAddProviderDialog"
        >
          <Plus :size="14" />
          <span>{{ t('aiSettings.addServiceBtn') }}</span>
        </Button>
      </div>

      <!-- 列表内容 -->
      <div v-if="fn.ai.cloudProviders.length === 0" class="nature-ai-group rounded-xl border px-4 py-3 text-left">
        <p class="text-sm text-slate-600 dark:text-slate-300">{{ t('aiSettings.emptyOnlineServices') }}</p>
      </div>

      <div v-else class="space-y-2.5">
        <div
          v-for="item in fn.ai.cloudProviders"
          :key="item.id"
          class="nature-ai-group flex items-center justify-between gap-3 rounded-xl border p-3"
        >
          <div class="flex-1 min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <span class="font-medium text-sm text-slate-800 dark:text-slate-100">{{ item.name }}</span>
              <div class="flex flex-wrap items-center gap-1.5">
                <Tag
                  v-for="tag in item.tags"
                  :key="tag"
                  :value="tag"
                  severity="secondary"
                  class="text-xs font-normal"
                />
              </div>
            </div>
            <div class="text-xs text-slate-400 font-mono truncate mt-1">
              {{ item.base_url }}
            </div>
          </div>

          <div class="flex items-center space-x-1.5 shrink-0">
            <Button
              size="small"
              severity="secondary"
              text
              class="w-8 h-8 p-0 flex items-center justify-center"
              :title="t('aiSettings.testConnTip')"
              :loading="testingId === item.id"
              @click="testProvider(item)"
            >
              <Zap :size="14" />
            </Button>
            <Button
              size="small"
              severity="secondary"
              text
              class="w-8 h-8 p-0 flex items-center justify-center"
              :title="t('aiSettings.editConfigTip')"
              @click="openEditProviderDialog(item)"
            >
              <Pencil :size="14" />
            </Button>
            <Button
              size="small"
              severity="danger"
              text
              class="w-8 h-8 p-0 flex items-center justify-center"
              :title="t('aiSettings.deleteProviderTip')"
              @click="deleteProvider(item)"
            >
              <Trash2 :size="14" />
            </Button>
          </div>
        </div>
      </div>
    </div>

    <!-- 功能设置（仅保留极简截图翻译与离线识字，其余深度 AI 能力交由 WorkBuddy 插件接管） -->
    <div>
      <div class="mb-3">
        <h3 class="flex items-center gap-2 text-base font-semibold text-slate-800 dark:text-slate-100">
          <SlidersHorizontal :size="17" class="text-primary" />
          {{ t('aiSettings.ocrTransTitle') }}
        </h3>
        <p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
          {{ t('aiSettings.ocrTransDesc') }}
        </p>
      </div>

      <div class="nature-ai-group p-3.5 rounded-xl border space-y-3.5">
        <!-- 划词翻译 -->
        <div class="flex flex-wrap items-center gap-3">
          <div class="min-w-0 flex-[1_1_10rem]">
            <div class="font-normal text-[14px] text-slate-800 dark:text-slate-100">{{ t('aiSettings.screenshotTransTitle') }}</div>
            <div class="text-[12px] text-slate-500 dark:text-slate-400 mt-0.5">{{ t('aiSettings.screenshotTransDesc') }}</div>
          </div>
          <div class="grid min-w-0 flex-[2_1_19rem] grid-cols-2 gap-2">
            <Select
              v-model="fn.ai.transProviderId"
              :options="transProviderOptions"
              optionLabel="label"
              optionValue="value"
              size="small"
              :aria-label="t('aiSettings.transServiceAria')"
              :placeholder="t('aiSettings.selectServicePlaceholder')"
              class="min-w-0 w-full text-sm"
              @change="onTransProviderChanged"
            />

            <Select
              v-model="fn.ai.transModel"
              :options="transModelOptions"
              size="small"
              :placeholder="t('aiSettings.selectModelPlaceholder')"
              :disabled="fn.ai.transProviderId === 'provider_embedded_onnx'"
              :aria-label="t('aiSettings.transModelAria')"
              class="min-w-0 w-full text-sm"
              @change="saveSlot('translation')"
            />
          </div>
        </div>

        <!-- 截图识字 (OCR) -->
        <div class="flex flex-wrap items-center gap-3 border-t border-[color:var(--nature-line)] pt-3">
          <div class="min-w-0 flex-[1_1_10rem]">
            <div class="flex items-center gap-1.5 font-normal text-[14px] text-slate-800 dark:text-slate-100">
              <span>{{ t('aiSettings.screenshotOcrTitle') }}</span>
              <span
                v-tooltip.top="t('aiSettings.embeddedOcrTip')"
                class="inline-flex items-center justify-center w-4 h-4 rounded-full bg-slate-200 dark:bg-slate-700 text-slate-600 dark:text-slate-300 text-xs font-bold cursor-help hover:bg-emerald-100 hover:text-emerald-700 dark:hover:bg-emerald-950 dark:hover:text-emerald-300 transition-colors shrink-0"
                :title="t('aiSettings.embeddedOcrTip')"
              >
                !
              </span>
            </div>
            <div class="text-[12px] text-slate-500 dark:text-slate-400 mt-0.5">{{ t('aiSettings.screenshotOcrDesc') }}</div>
          </div>
          <div class="grid min-w-0 flex-[2_1_19rem] grid-cols-2 gap-2">
            <Select
              v-model="fn.ai.ocrProviderId"
              :options="ocrProviderOptions"
              optionLabel="label"
              optionValue="value"
              size="small"
              :aria-label="t('aiSettings.ocrServiceAria')"
              :placeholder="t('aiSettings.selectServicePlaceholder')"
              class="min-w-0 w-full text-sm"
              @change="onOcrProviderChanged"
            />

            <Select
              v-model="fn.ai.ocrModel"
              :options="ocrModelOptions"
              optionLabel="label"
              optionValue="value"
              size="small"
              :placeholder="fn.ai.ocrProviderId === 'provider_embedded_ocr' ? t('aiSettings.noModelEmbeddedOcr') : (ocrModelOptions.length === 0 ? t('aiSettings.noVisionModel') : t('aiSettings.selectModelPlaceholder'))"
              :disabled="fn.ai.ocrProviderId === 'provider_embedded_ocr' || (fn.ai.ocrProviderId === 'provider_ollama_local' && ocrModelOptions.length === 0)"
              :aria-label="t('aiSettings.ocrModelAria')"
              class="min-w-0 w-full text-sm"
              @change="saveSlot('screenshot_ocr')"
            />
          </div>
        </div>
      </div>
    </div>
    </div>

    <!-- ==================== 子菜单 2：三方助手 ==================== -->
    <div v-show="aiSubTab === 'assistant'" class="space-y-6">
      <!-- 连接外部 AI 助手 (WorkBuddy) -->
      <div>
        <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
          <div>
            <h3 class="flex items-center gap-2 text-base font-semibold text-slate-800 dark:text-slate-100">
              <Zap :size="17" class="text-primary" />
              {{ t('aiSettings.connectWorkbuddyTitle') }}
            </h3>
            <p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
              {{ t('aiSettings.connectWorkbuddyDesc') }}
            </p>
          </div>

          <Tag
            v-if="fn.ai.workbuddyStatus?.mcp_configured"
            :value="t('aiSettings.connectedTag')"
            severity="success"
            class="text-xs font-medium"
          />
        </div>

        <div class="nature-ai-group p-3.5 rounded-xl border space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="text-xs text-slate-600 dark:text-slate-300 space-y-1">
              <div>
                {{ t('aiSettings.localEndpointLabel') }}
                <span class="font-mono text-slate-800 dark:text-slate-100 select-text">
                  {{ workbuddyEndpointUrl }}
                </span>
              </div>
              <div class="text-slate-400 dark:text-slate-500">
                {{
                  fn.ai.workbuddyStatus?.mcp_configured
                    ? t('aiSettings.workbuddyConfiguredDesc')
                    : t('aiSettings.workbuddyUnconfiguredDesc')
                }}
              </div>
            </div>

            <div class="flex flex-wrap items-center gap-2 shrink-0">
              <Button
                size="small"
                :loading="fn.ai.workbuddyInstalling"
                class="text-xs py-1.5 px-3 font-medium"
                @click="handleInstallWorkBuddy"
              >
                <span>{{ fn.ai.workbuddyStatus?.mcp_configured ? t('aiSettings.resyncConfigBtn') : t('aiSettings.oneClickConnectBtn') }}</span>
              </Button>
              <Button
                size="small"
                severity="secondary"
                outlined
                class="text-xs py-1.5 px-3 font-normal flex items-center gap-1"
                @click="handleCopyText(workbuddyEndpointUrl, t('aiSettings.copiedEndpointAddr'))"
              >
                <Copy :size="13" />
                <span>{{ t('aiSettings.copyAddrBtn') }}</span>
              </Button>
              <Button
                size="small"
                severity="secondary"
                outlined
                class="text-xs py-1.5 px-3 font-normal"
                @click="handleCopyWorkBuddyConfig"
              >
                <span>{{ t('aiSettings.copyConfigBtn') }}</span>
              </Button>
            </div>
          </div>

          <div v-if="fn.ai.workbuddyMsg" role="status" class="text-xs text-emerald-700 dark:text-emerald-300 font-medium">
            {{ fn.ai.workbuddyMsg }}
          </div>
        </div>
      </div>

      <!-- 图文使用教程与挂载指引 -->
      <div>
        <div class="mb-3">
          <h3 class="flex items-center gap-2 text-base font-semibold text-slate-800 dark:text-slate-100">
            <BookOpen :size="17" class="text-primary" />
            {{ t('aiSettings.tutorialsTitle') }}
          </h3>
          <p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
            {{ t('aiSettings.tutorialsDesc') }}
          </p>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div class="nature-ai-group rounded-xl border p-4 flex flex-col justify-between gap-3">
            <div class="space-y-1">
              <div class="text-sm font-semibold text-slate-800 dark:text-slate-100">{{ t('aiSettings.workbuddyGuideTitle') }}</div>
              <p class="text-xs text-slate-500 dark:text-slate-400 leading-relaxed">
                {{ t('aiSettings.workbuddyGuideDesc') }}
              </p>
            </div>
            <div>
              <Button
                size="small"
                severity="secondary"
                outlined
                class="text-xs py-1.5 px-3 font-medium inline-flex items-center gap-1.5"
                @click="openAssistantGuide('workbuddy')"
              >
                <BookOpen :size="13" />
                <span>{{ t('aiSettings.openWorkbuddyGuideBtn') }}</span>
              </Button>
            </div>
          </div>

          <div class="nature-ai-group rounded-xl border p-4 flex flex-col justify-between gap-3">
            <div class="space-y-1">
              <div class="text-sm font-semibold text-slate-800 dark:text-slate-100">{{ t('aiSettings.dshGuideTitle') }}</div>
              <p class="text-xs text-slate-500 dark:text-slate-400 leading-relaxed">
                {{ t('aiSettings.dshGuideDesc') }}
              </p>
            </div>
            <div>
              <Button
                size="small"
                severity="secondary"
                outlined
                class="text-xs py-1.5 px-3 font-medium inline-flex items-center gap-1.5"
                @click="openAssistantGuide('dsh')"
              >
                <BookOpen :size="13" />
                <span>{{ t('aiSettings.openDshGuideBtn') }}</span>
              </Button>
            </div>
          </div>
        </div>
      </div>

      <!-- 连接后能做什么 -->
      <div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 text-xs">
        <div class="nature-ai-group rounded-xl border p-3.5 space-y-1">
          <div class="font-semibold text-slate-800 dark:text-slate-100">{{ t('aiSettings.capSearchTitle') }}</div>
          <p class="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
            {{ t('aiSettings.capSearchDesc') }}
          </p>
        </div>
        <div class="nature-ai-group rounded-xl border p-3.5 space-y-1">
          <div class="font-semibold text-slate-800 dark:text-slate-100">{{ t('aiSettings.capMediaTitle') }}</div>
          <p class="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
            {{ t('aiSettings.capMediaDesc') }}
          </p>
        </div>
        <div class="nature-ai-group rounded-xl border p-3.5 space-y-1">
          <div class="font-semibold text-slate-800 dark:text-slate-100">{{ t('aiSettings.capKbTitle') }}</div>
          <p class="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
            {{ t('aiSettings.capKbDesc') }}
          </p>
        </div>
      </div>
    </div>

    <!-- ==================== 子菜单 3：人脸标记 ==================== -->
    <div v-show="aiSubTab === 'faces'">
      <NatureFaceTaggingPanel :fn="fn" />
    </div>

    <!-- 添加 / 编辑在线服务弹窗 -->
    <Dialog
      v-model:visible="editorVisible"
      modal
      :header="editingProviderId ? t('aiSettings.editOnlineService') : t('aiSettings.addOnlineService')"
      :style="{ width: 'min(520px, calc(100vw - 2rem))' }"
      class="select-none font-sans"
    >
      <div class="space-y-3.5 py-1 text-sm">
        <!-- 若为新增，提供预设选择器 -->
        <div v-if="!editingProviderId">
          <label for="ai-provider-preset" class="block font-semibold text-slate-700 dark:text-slate-200 mb-1.5">{{ t('aiSettings.selectProviderLabel') }}</label>
          <Select
            input-id="ai-provider-preset"
            v-model="selectedPresetName"
            :options="presetOptions"
            optionLabel="label"
            optionValue="value"
            size="small"
            class="w-full text-sm font-medium"
            @change="applyPreset"
          />
        </div>

        <div>
          <label for="ai-provider-name" class="block font-semibold text-slate-700 dark:text-slate-200 mb-1.5">{{ t('aiSettings.displayNameLabel') }}</label>
          <InputText id="ai-provider-name" v-model="editorName" class="w-full text-sm py-2 px-3" :placeholder="t('aiSettings.displayNamePlaceholder')" />
        </div>

        <div>
          <label for="ai-provider-url" class="block font-semibold text-slate-700 dark:text-slate-200 mb-1.5">{{ t('aiSettings.baseUrlLabel') }}</label>
          <InputText id="ai-provider-url" v-model="editorUrl" class="w-full text-sm py-2 px-3 font-mono" placeholder="https://api.openai.com/v1" />
        </div>

        <div>
          <label for="ai-provider-key" class="block font-semibold text-slate-700 dark:text-slate-200 mb-1.5">{{ t('aiSettings.apiKeyLabel') }}</label>
          <Password
            input-id="ai-provider-key"
            v-model="editorKey"
            :feedback="false"
            toggleMask
            placeholder="sk-..."
            class="w-full font-mono"
            inputClass="w-full text-sm py-2 px-3 font-mono"
          />
        </div>

        <!-- 场景功能标签选择与打标 -->
        <div class="p-3 bg-slate-50 dark:bg-slate-800/60 rounded-xl border border-slate-200/80 dark:border-slate-700/80 space-y-2.5">
          <div class="flex items-center space-x-2 font-medium text-slate-700 dark:text-slate-200">
            <TagIcon :size="14" class="text-primary" />
            <span>{{ t('aiSettings.supportedFeaturesLabel') }}</span>
          </div>

          <div class="flex items-center space-x-2.5">
            <Button
              size="small"
              :severity="editorTags.includes('文本') ? 'primary' : 'secondary'"
              :outlined="!editorTags.includes('文本')"
              :label="t('aiSettings.tagText')"
              class="text-xs! py-1! px-3!"
              @click="toggleTag('文本')"
            />
            <Button
              size="small"
              :severity="editorTags.includes('视觉') ? 'help' : 'secondary'"
              :outlined="!editorTags.includes('视觉')"
              :label="t('aiSettings.tagVision')"
              class="text-xs! py-1! px-3!"
              @click="toggleTag('视觉')"
            />
          </div>

          <!-- 自定义打标 -->
          <div class="flex items-center space-x-2 pt-1">
            <InputText
              v-model="customTagInput"
              class="min-w-0 flex-1 text-xs py-1.5 px-2.5"
              :aria-label="t('aiSettings.customTagAria')"
              :placeholder="t('aiSettings.customTagPlaceholder')"
              @keydown.enter.prevent="addCustomTag"
            />
            <Button :label="t('aiSettings.addBtn')" size="small" severity="secondary" outlined class="text-xs py-1.5 px-3 font-normal" @click="addCustomTag" />
          </div>

          <div v-if="editorTags.length > 0" class="flex flex-wrap gap-2 pt-1">
            <Tag
              v-for="t in editorTags"
              :key="t"
              severity="secondary"
              class="text-xs font-normal"
            >
              <div class="flex items-center space-x-1">
                <span>{{ t }}</span>
                <span @click="removeTag(t)" class="hover:text-rose-500 cursor-pointer ml-1 font-semibold">×</span>
              </div>
            </Tag>
          </div>
        </div>

        <!-- 测试连通性 -->
        <div class="flex items-center space-x-2.5 pt-1">
          <Button
            size="small"
            severity="secondary"
            outlined
            class="text-xs py-1.5 px-3 font-normal flex items-center space-x-1.5"
            :loading="editorTesting"
            @click="testEditorKey"
          >
            <Zap :size="13" />
            <span>{{ t('aiSettings.testConnectionBtn') }}</span>
          </Button>
          <div v-if="editorTestMsg" class="flex-1 text-xs truncate font-medium" :class="editorTestSuccess ? 'text-emerald-700 dark:text-emerald-300' : 'text-rose-700 dark:text-rose-300'">
            {{ editorTestMsg }}
          </div>
        </div>
      </div>

      <template #footer>
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="text-xs px-3" @click="editorVisible = false" />
        <Button size="small" class="text-xs px-4 font-normal flex items-center space-x-1.5" :loading="isSavingProvider" @click="saveEditorProvider">
          <Check :size="14" />
          <span>{{ t('common.save') }}</span>
        </Button>
      </template>
    </Dialog>

    <!-- Ollama 指导与模型中心弹窗组件 -->
    <NatureOllamaGuideDialog ref="ollamaGuideRef" :fn="fn" @refresh-needed="fn.ai.testOllama(true, localEndpoint)" />
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted } from "vue";
import InputText from "primevue/inputtext";
import Button from "primevue/button";
import Dialog from "primevue/dialog";
import Select from "primevue/select";
import Tag from "primevue/tag";
import Password from "primevue/password";
import {
  Cpu,
  Cloud,
  Zap,
  SlidersHorizontal,
  Tag as TagIcon,
  Compass,
  RefreshCw,
  Plus,
  Pencil,
  Trash2,
  Check,
  Copy,
  Sparkles,
  Users,
  BookOpen,
} from "lucide-vue-next";
import { useToast } from "primevue/usetoast";
import NatureOllamaGuideDialog from "./NatureOllamaGuideDialog.vue";
import NatureFaceTaggingPanel from "./NatureFaceTaggingPanel.vue";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { AiProviderConfig } from "../../../../core/types";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const toast = useToast();
const aiSubTab = ref<"local" | "assistant" | "faces">("local");
const ollamaGuideRef = ref<InstanceType<typeof NatureOllamaGuideDialog> | null>(null);

function switchToFacesTab() {
  aiSubTab.value = "faces";
  props.fn.ai.loadRegisteredFaces(localEndpoint.value);
}

/** 教程统一在独立窗口打开（单实例，已打开则置顶并定位） */
function openAssistantGuide(tab: "workbuddy" | "dsh") {
  void props.fn.ai.requestOpenGuide(tab);
}

const localEndpoint = computed(() => props.fn.devices.localDevice.endpoint);
const workbuddyEndpointUrl = computed(
  () => props.fn.ai.workbuddyStatus?.mcp_endpoint_url || `${localEndpoint.value}/mcp`
);
const ollamaChatEndpointUrl = computed(() => {
  const base = (props.fn.ai.ollamaUrl || "http://127.0.0.1:11434").trim().replace(/\/+$/, "");
  if (base.endsWith("/v1/chat/completions")) return base;
  if (base.endsWith("/v1")) return `${base}/chat/completions`;
  return `${base}/v1/chat/completions`;
});

onMounted(() => {
  props.fn.ai.loadAll(localEndpoint.value);
});

// 连通性测试中的 provider id
const testingId = ref<string | null>(null);

// 编辑/新增弹窗相关状态
const editorVisible = ref(false);
const editingProviderId = ref<string | null>(null);
const editorName = ref("");
const editorUrl = ref("");
const editorKey = ref("");
const editorTags = ref<string[]>(["文本"]);
const customTagInput = ref("");
const editorTesting = ref(false);
const editorTestMsg = ref<string | null>(null);
const editorTestSuccess = ref<boolean | null>(null);
const isSavingProvider = ref(false);

const presets = computed(() => [
  { name: t("aiSettings.presetDeepSeek"), url: "https://api.deepseek.com/v1", tags: ["文本"] },
  { name: t("aiSettings.presetOpenAI"), url: "https://api.openai.com/v1", tags: ["文本", "视觉"] },
  { name: t("aiSettings.presetSilicon"), url: "https://api.siliconflow.cn/v1", tags: ["文本", "视觉"] },
  { name: t("aiSettings.presetZhipu"), url: "https://open.bigmodel.cn/api/paas/v4", tags: ["文本", "视觉"] },
  { name: t("aiSettings.presetKimi"), url: "https://api.moonshot.cn/v1", tags: ["文本"] },
  { name: t("aiSettings.presetQwen"), url: "https://dashscope.aliyuncs.com/compatible-mode/v1", tags: ["文本", "视觉"] },
  { name: t("aiSettings.presetCustom"), url: "https://", tags: ["文本"] },
]);

const presetOptions = computed(() => presets.value.map((p) => ({ label: p.name, value: p.name })));

const selectedPresetName = ref(presets.value[0].name);

function openOllamaGuide() {
  ollamaGuideRef.value?.open();
}

async function handleInstallWorkBuddy() {
  const ok = await props.fn.ai.installWorkBuddy(localEndpoint.value);
  toast.add({
    severity: ok ? "success" : "warn",
    summary: ok ? t("aiSettings.wbConnectSuccess") : t("aiSettings.wbManualRequired"),
    detail: props.fn.ai.workbuddyMsg || (ok ? t("aiSettings.wbRestartHint") : t("aiSettings.wbCopyManualHint")),
    life: 4000,
  });
}

async function handleCopyText(text: string, summary: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast.add({
      severity: "success",
      summary,
      detail: text,
      life: 2500,
    });
  } catch {
    toast.add({
      severity: "warn",
      summary: t("aiSettings.copyFailed"),
      detail: t("aiSettings.clipboardPermHint"),
      life: 3000,
    });
  }
}

async function handleCopyWorkBuddyConfig() {
  const cfg =
    props.fn.ai.workbuddyStatus?.recommended_mcp_json ||
    JSON.stringify({ url: `${localEndpoint.value}/mcp` }, null, 2);
  try {
    await navigator.clipboard.writeText(cfg);
    toast.add({
      severity: "success",
      summary: t("aiSettings.wbConfigCopied"),
      detail: t("aiSettings.wbConfigCopiedDetail"),
      life: 3000,
    });
  } catch {
    toast.add({
      severity: "warn",
      summary: t("aiSettings.copyFailed"),
      detail: t("aiSettings.clipboardPermHint"),
      life: 3000,
    });
  }
}

function applyPreset() {
  const match = presets.value.find((p) => p.name === selectedPresetName.value);
  if (match) {
    editorName.value = match.name;
    editorUrl.value = match.url;
    editorTags.value = [...match.tags];
  }
}

function openAddProviderDialog() {
  editingProviderId.value = null;
  selectedPresetName.value = presets.value[0].name;
  applyPreset();
  editorKey.value = "";
  editorTestMsg.value = null;
  editorTestSuccess.value = null;
  editorVisible.value = true;
}

function openEditProviderDialog(item: AiProviderConfig) {
  editingProviderId.value = item.id;
  editorName.value = item.name;
  editorUrl.value = item.base_url || "";
  editorKey.value = item.api_key || "";
  editorTags.value = item.tags ? [...item.tags] : ["文本"];
  editorTestMsg.value = null;
  editorTestSuccess.value = null;
  editorVisible.value = true;
}

function toggleTag(tag: string) {
  if (editorTags.value.includes(tag)) {
    editorTags.value = editorTags.value.filter((t) => t !== tag);
  } else {
    editorTags.value.push(tag);
  }
}

function addCustomTag() {
  const t = customTagInput.value.trim();
  if (t && !editorTags.value.includes(t)) {
    editorTags.value.push(t);
  }
  customTagInput.value = "";
}

function removeTag(tag: string) {
  editorTags.value = editorTags.value.filter((t) => t !== tag);
}

async function testEditorKey() {
  if (!editorUrl.value.trim()) {
    toast.add({ severity: "warn", summary: t("faceTagging.tipTitle"), detail: t("aiSettings.enterBaseUrl"), life: 2500 });
    return;
  }
  editorTesting.value = true;
  editorTestMsg.value = null;
  try {
    const res = await props.fn.ai.testProvider(
      {
        driver_type: "openai_compatible",
        base_url: editorUrl.value.trim(),
        api_key: editorKey.value.trim(),
      },
      localEndpoint.value
    );
    editorTestSuccess.value = res.success === true;
    editorTestMsg.value = res.message || (res.success ? t("aiSettings.connSuccess") : t("aiSettings.connFailed"));
  } catch (e: any) {
    editorTestSuccess.value = false;
    editorTestMsg.value = e.message || t("aiSettings.connFailed");
  } finally {
    editorTesting.value = false;
  }
}

async function saveEditorProvider() {
  if (!editorName.value.trim() || !editorUrl.value.trim()) {
    toast.add({ severity: "warn", summary: t("aiSettings.validationFailed"), detail: t("aiSettings.enterNameAndUrl"), life: 2500 });
    return;
  }

  isSavingProvider.value = true;
  try {
    const id = editingProviderId.value || `provider_api_${Date.now()}`;
    const payload: Partial<AiProviderConfig> = {
      id,
      name: editorName.value.trim(),
      driver_type: "openai_compatible",
      base_url: editorUrl.value.trim(),
      api_key: editorKey.value.trim() || undefined,
      enabled: true,
      tags: editorTags.value.length > 0 ? editorTags.value : ["文本"],
      timeout_ms: 60000,
    };

    const saved = await props.fn.ai.saveProvider(payload, localEndpoint.value);
    if (saved) {
      toast.add({
        severity: "success",
        summary: t("aiSettings.configSaved"),
        detail: t("aiSettings.providerSavedDetail", { name: saved.name }),
        life: 2500,
      });
      editorVisible.value = false;
    } else {
      toast.add({ severity: "error", summary: t("aiSettings.saveFailed"), life: 3000 });
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("aiSettings.saveError"), detail: e.message, life: 3000 });
  } finally {
    isSavingProvider.value = false;
  }
}

async function testProvider(item: AiProviderConfig) {
  testingId.value = item.id;
  try {
    const res = await props.fn.ai.testProvider(
      {
        driver_type: item.driver_type,
        base_url: item.base_url,
        api_key: item.api_key,
      },
      localEndpoint.value
    );
    if (res.success) {
      toast.add({
        severity: "success",
        summary: t("aiSettings.connOk"),
        detail: res.message,
        life: 3000,
      });
    } else {
      toast.add({
        severity: "error",
        summary: t("aiSettings.testFailed"),
        detail: res.message,
        life: 4000,
      });
    }
  } finally {
    testingId.value = null;
  }
}

async function deleteProvider(item: AiProviderConfig) {
  if (!confirm(t("aiSettings.confirmDeleteProvider", { name: item.name }))) {
    return;
  }
  const ok = await props.fn.ai.deleteProvider(item.id, localEndpoint.value);
  if (ok) {
    toast.add({ severity: "success", summary: t("aiSettings.deleted"), detail: item.name, life: 2500 });
  } else {
    toast.add({ severity: "error", summary: t("aiSettings.deleteFailed"), life: 2500 });
  }
}

// 局域网算力节点下拉选项（如对端配置了 RTX 2060 且开启了协助）
const peerComputeOptions = computed(() => {
  return props.fn.devices.peers
    .filter((p) => p.capabilities?.compute_worker?.enabled)
    .map((p) => {
      const gpu = p.capabilities?.compute_worker?.hardware?.gpu_name;
      const label = gpu
        ? t("aiSettings.lanComputeWithGpu", { name: p.name, gpu })
        : t("aiSettings.lanComputeNoGpu", { name: p.name });
      return {
        label,
        value: `peer:${p.id}`,
      };
    });
});

// 提供商下拉选项
const transProviderOptions = computed(() => [
  { label: t("aiSettings.localOllamaOption"), value: "provider_ollama_local" },
  { label: t("aiSettings.embeddedOnnxOption"), value: "provider_embedded_onnx" },
  ...peerComputeOptions.value,
  ...props.fn.ai.textProviders.map((p) => ({ label: p.name, value: p.id })),
]);

const ocrProviderOptions = computed(() => [
  { label: t("aiSettings.embeddedOcrOption"), value: "provider_embedded_ocr" },
  { label: t("aiSettings.localOllamaOption"), value: "provider_ollama_local" },
  ...peerComputeOptions.value,
  ...props.fn.ai.visionProviders.map((p) => ({ label: p.name, value: p.id })),
]);

function getAvailableModels(providerId: string, targetTag: "文本" | "视觉"): string[] {
  if (providerId.startsWith("peer:")) {
    const peerNodeId = providerId.replace("peer:", "");
    const peer = props.fn.devices.peers.find((p) => p.id === peerNodeId);
    const installed = peer?.capabilities?.compute_worker?.installed_models || [];
    if (installed.length > 0) {
      return installed;
    }
    return ["lan_compute_worker"];
  }

  if (providerId === "provider_embedded_onnx") {
    return ["builtin-marian-mt-zh-en"];
  }
  if (providerId === "provider_embedded_ocr") {
    return ["builtin-paddle-ocr"];
  }

  if (providerId === "provider_ollama_local") {
    if (props.fn.ai.ollamaModels && props.fn.ai.ollamaModels.length > 0) {
      const list = [...props.fn.ai.ollamaModels];
      if (targetTag === "视觉") {
        list.sort((a, b) => {
          const aVision = /vl|vision|llava|minicpm/i.test(a);
          const bVision = /vl|vision|llava|minicpm/i.test(b);
          if (aVision && !bVision) return -1;
          if (!aVision && bVision) return 1;
          return 0;
        });
      }
      return list;
    }
    // 本地没有拉取模型就是空，绝不预设虚假模型
    return [];
  }

  // 云端 API 预设备选模型
  const provider = props.fn.ai.cloudProviders.find((p) => p.id === providerId);
  const name = (provider?.name || "").toLowerCase();
  const url = (provider?.base_url || "").toLowerCase();

  if (targetTag === "视觉") {
    if (name.includes("deepseek") || url.includes("deepseek")) {
      return ["deepseek-chat", "deepseek-vl"];
    } else if (name.includes("openai") || url.includes("openai")) {
      return ["gpt-4o", "gpt-4o-mini", "chatgpt-4o-latest"];
    } else if (name.includes("qwen") || name.includes("通义") || url.includes("dashscope")) {
      return ["qwen-vl-max", "qwen-vl-plus"];
    } else if (name.includes("silicon") || name.includes("硅基") || url.includes("siliconflow")) {
      return ["Qwen/Qwen2-VL-7B-Instruct", "deepseek-ai/DeepSeek-V3"];
    } else if (name.includes("glm") || name.includes("智谱") || url.includes("bigmodel")) {
      return ["glm-4v", "glm-4v-plus"];
    }
    return ["gpt-4o", "gpt-4o-mini", "qwen-vl-max"];
  } else {
    if (name.includes("deepseek") || url.includes("deepseek")) {
      return ["deepseek-chat", "deepseek-reasoner"];
    } else if (name.includes("openai") || url.includes("openai")) {
      return ["gpt-4o-mini", "gpt-4o", "o1-mini"];
    } else if (name.includes("kimi") || name.includes("moonshot") || url.includes("moonshot")) {
      return ["moonshot-v1-8k", "moonshot-v1-32k"];
    } else if (name.includes("glm") || name.includes("智谱") || url.includes("bigmodel")) {
      return ["glm-4-flash", "glm-4-plus"];
    } else if (name.includes("qwen") || name.includes("通义") || url.includes("dashscope")) {
      return ["qwen-plus", "qwen-turbo", "qwen-max"];
    } else if (name.includes("silicon") || name.includes("硅基") || url.includes("siliconflow")) {
      return ["deepseek-ai/DeepSeek-V3", "deepseek-ai/DeepSeek-R1", "Qwen/Qwen2.5-7B-Instruct"];
    }
    return ["deepseek-chat", "gpt-4o-mini", "gpt-4o"];
  }
}

// 供 PrimeVue Select editable 绑定的选项列表 (若当前已配置模型不在预设中，动态前置保留)
const transModelOptions = computed(() => {
  const models = getAvailableModels(props.fn.ai.transProviderId, "文本");
  if (props.fn.ai.transModel && !models.includes(props.fn.ai.transModel)) {
    return [props.fn.ai.transModel, ...models];
  }
  return models;
});

const ocrModelOptions = computed(() => {
  if (props.fn.ai.ocrProviderId === "provider_embedded_ocr") {
    return [{ label: t("aiSettings.embeddedOcrEngineLabel"), value: "builtin-paddle-ocr" }];
  }
  if (props.fn.ai.ocrProviderId === "provider_ollama_local") {
    // 严格限制为视觉多模态模型，排除纯文本模型
    const list = (props.fn.ai.ollamaModels || []).filter((m) =>
      /vl|vision|llava|minicpm|glm-4v|omni|pixtral|bakllava/i.test(m)
    );
    const options = list.map((m) => ({ label: m, value: m }));
    if (
      props.fn.ai.ocrModel &&
      !list.includes(props.fn.ai.ocrModel) &&
      /vl|vision|llava|minicpm|glm-4v|omni|pixtral|bakllava/i.test(props.fn.ai.ocrModel)
    ) {
      options.unshift({ label: props.fn.ai.ocrModel, value: props.fn.ai.ocrModel });
    }
    return options;
  }
  const models = getAvailableModels(props.fn.ai.ocrProviderId, "视觉");
  const options = models.map((m) => ({ label: m, value: m }));
  if (props.fn.ai.ocrModel && !models.includes(props.fn.ai.ocrModel)) {
    options.unshift({ label: props.fn.ai.ocrModel, value: props.fn.ai.ocrModel });
  }
  return options;
});

function onTransProviderChanged() {
  const models = getAvailableModels(props.fn.ai.transProviderId, "文本");
  if (props.fn.ai.transProviderId === "provider_embedded_onnx") {
    props.fn.ai.transModel = "builtin-marian-mt-zh-en";
  } else if (!models.includes(props.fn.ai.transModel)) {
    props.fn.ai.transModel = models[0] || "";
  }
  saveSlot("translation");
}

function onOcrProviderChanged() {
  if (props.fn.ai.ocrProviderId === "provider_embedded_ocr") {
    props.fn.ai.ocrModel = "builtin-paddle-ocr";
  } else if (props.fn.ai.ocrProviderId === "provider_ollama_local") {
    const visionModels = (props.fn.ai.ollamaModels || []).filter((m) =>
      /vl|vision|llava|minicpm|glm-4v|omni|pixtral|bakllava/i.test(m)
    );
    if (visionModels.length > 0) {
      if (!visionModels.includes(props.fn.ai.ocrModel)) {
        props.fn.ai.ocrModel = visionModels[0];
      }
    } else {
      props.fn.ai.ocrModel = "";
      toast.add({
        severity: "info",
        summary: t("aiSettings.noLocalVisionTitle"),
        detail: t("aiSettings.noLocalVisionDetail"),
        life: 5000,
      });
    }
  } else {
    const models = getAvailableModels(props.fn.ai.ocrProviderId, "视觉");
    if (!models.includes(props.fn.ai.ocrModel)) {
      props.fn.ai.ocrModel = models[0] || "";
    }
  }
  saveSlot("screenshot_ocr");
}

async function saveSlot(slotId: string) {
  let providerId = props.fn.ai.transProviderId;
  let modelName = props.fn.ai.transModel;

  if (slotId === "doc_reading") {
    providerId = props.fn.ai.docProviderId;
    modelName = props.fn.ai.docModel;
  } else if (slotId === "multimodal_vision") {
    providerId = props.fn.ai.visionProviderId;
    modelName = props.fn.ai.visionModel;
  } else if (slotId === "music_ner") {
    providerId = props.fn.ai.musicNerProviderId;
    modelName = props.fn.ai.musicNerModel;
  } else if (slotId === "screenshot_ocr" || slotId === "ocr") {
    providerId = props.fn.ai.ocrProviderId;
    modelName = props.fn.ai.ocrModel;
  }

  await props.fn.ai.updateSlot(slotId, providerId, modelName, localEndpoint.value);
}
</script>
