<template>
  <Teleport to="body" :disabled="!fullscreenOverlay">
    <Transition name="nature-drawer-slide">
      <div
        v-if="visible"
        :class="
          standalone
            ? 'nature-guide-overlay flex flex-col h-screen w-screen bg-[var(--nature-shell)] text-slate-800 dark:text-slate-100 font-sans overflow-hidden'
            : fullscreenOverlay
              ? 'nature-guide-overlay fixed inset-0 z-[3000] flex flex-col bg-[var(--nature-shell)] text-slate-800 dark:text-slate-100 font-sans overflow-hidden'
              : 'nature-guide-overlay absolute inset-0 z-30 flex flex-col bg-[var(--nature-shell)] text-slate-800 dark:text-slate-100 font-sans overflow-hidden'
        "
      >
      <!-- 顶部导航条：返回（仅内嵌模式） + 平台 Tab 切换 + 服务地址 -->
      <div class="shrink-0 flex flex-wrap items-center justify-between gap-3 px-5 py-2.5 border-b border-[color:var(--nature-line)] bg-[var(--nature-surface-muted)]">
        <div class="flex items-center gap-3">
          <template v-if="!standalone">
            <button
              type="button"
              class="flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-[color:var(--nature-line)] bg-[var(--nature-surface)] hover:bg-[var(--nature-hover)] text-xs font-medium text-slate-700 dark:text-slate-200 transition-all cursor-pointer shadow-2xs"
              @click="close"
            >
              <ArrowLeft :size="14" class="text-slate-500 dark:text-slate-400" />
              <span>{{ t('aiGuide.backBtn') }}</span>
            </button>

            <div class="h-4 w-px bg-[color:var(--nature-line)]"></div>
          </template>

          <!-- 平台切换 Tab -->
          <div class="inline-flex items-center gap-1 p-0.5 rounded-lg bg-[var(--nature-surface)] border border-[color:var(--nature-line)]">
            <button
              type="button"
              class="px-3.5 py-1 rounded-md text-xs font-semibold transition-all cursor-pointer"
              :class="guideTab === 'workbuddy'
                ? 'bg-[var(--nature-accent-wash)] text-primary shadow-2xs'
                : 'text-slate-600 dark:text-slate-300 hover:bg-[var(--nature-hover)]'"
              @click="switchGuideTab('workbuddy')"
            >
              {{ t('aiGuide.tencentWorkbuddy') }}
            </button>
            <button
              type="button"
              class="px-3.5 py-1 rounded-md text-xs font-semibold transition-all cursor-pointer"
              :class="guideTab === 'dsh'
                ? 'bg-[var(--nature-accent-wash)] text-primary shadow-2xs'
                : 'text-slate-600 dark:text-slate-300 hover:bg-[var(--nature-hover)]'"
              @click="switchGuideTab('dsh')"
            >
              DeepSeek Harness (dsh)
            </button>
          </div>
        </div>

        <div class="flex items-center gap-2 text-xs">
          <span class="text-slate-400 hidden md:inline">{{ t('aiGuide.localEndpointLabel') }}</span>
          <code class="px-2 py-1 rounded-md bg-[var(--nature-surface)] border border-[color:var(--nature-line)] font-mono text-[11px] text-slate-700 dark:text-slate-200 select-text">
            {{ mcpEndpointUrl }}
          </code>
          <Button
            size="small"
            severity="secondary"
            outlined
            class="!text-[11px] !py-1 !px-2.5"
            @click="copyText(mcpEndpointUrl, t('aiGuide.localEndpointName'))"
          >
            <Copy :size="12" class="mr-1" />
            <span>{{ t('aiGuide.copyBtn') }}</span>
          </Button>
        </div>
      </div>

      <!-- 主体双栏：左侧留出固定宽度目录 Menu 栏 + 右侧占满正文文档区 -->
      <div class="flex-1 flex min-h-0 overflow-hidden">
        <!-- 左侧目录导航 Menu -->
        <aside class="w-52 shrink-0 border-r border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 overflow-y-auto flex flex-col justify-between">
          <div class="space-y-1">
            <div class="px-2.5 pb-2 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              {{ guideTab === 'workbuddy' ? t('aiGuide.wbFullGuide') : t('aiGuide.dshFullGuide') }}
            </div>
            <button
              v-for="sec in currentSections"
              :key="sec.id"
              type="button"
              class="w-full text-left px-2.5 py-2 rounded-lg text-xs transition-all cursor-pointer flex items-center gap-2"
              :class="activeSectionId === sec.id
                ? 'bg-[var(--nature-accent-wash)] text-primary font-semibold'
                : 'text-slate-600 dark:text-slate-300 hover:bg-[var(--nature-hover)]'"
              @click="scrollToSection(sec.id)"
            >
              <span class="font-mono text-[10px] opacity-60 shrink-0">{{ sec.num }}</span>
              <span class="truncate">{{ sec.title }}</span>
            </button>
          </div>

          <div class="pt-4 mt-4 border-t border-[color:var(--nature-line)] px-2 text-[11px] text-slate-400 leading-relaxed space-y-1">
            <div class="font-medium text-slate-600 dark:text-slate-300">{{ t('aiGuide.pluginStatusTitle') }}</div>
            <div>
              {{
                fn.ai.workbuddyStatus?.mcp_configured
                  ? t('aiGuide.pluginConfigured')
                  : t('aiGuide.pluginWaiting')
              }}
            </div>
          </div>
        </aside>

        <!-- 右侧完整教程文档正文区 -->
        <main
          ref="docScrollRef"
          class="flex-1 min-w-0 overflow-y-auto px-8 py-6 scroll-smooth"
          @scroll.passive="handleDocScroll"
        >
          <!-- ===================================================================== -->
          <!-- 完整教程文档 1：腾讯 WorkBuddy -->
          <!-- ===================================================================== -->
          <div v-if="guideTab === 'workbuddy'" class="max-w-4xl space-y-8 pb-12">
            <!-- 01. 快速了解 -->
            <section id="wb-overview" class="space-y-3">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">01</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbOverviewHeading') }}</h2>
              </div>
              <p class="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                {{ t('aiGuide.wbOverviewIntroPrefix') }}<strong>WorkBuddy</strong>{{ t('aiGuide.wbOverviewIntroSuffix') }}
              </p>
              <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
                <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 space-y-1">
                  <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCard1Title') }}</div>
                  <p class="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
                    {{ t('aiGuide.wbCard1Desc') }}
                  </p>
                </div>
                <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 space-y-1">
                  <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCard2Title') }}</div>
                  <p class="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
                    {{ t('aiGuide.wbCard2Desc') }}
                  </p>
                </div>
                <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 space-y-1">
                  <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCard3Title') }}</div>
                  <p class="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
                    {{ t('aiGuide.wbCard3Desc') }}
                  </p>
                </div>
              </div>
            </section>

            <!-- 02. 安装与挂载 -->
            <section id="wb-install" class="space-y-3.5 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">02</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbInstallHeading') }}</h2>
              </div>

              <!-- 前置条件 -->
              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 space-y-1.5">
                <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.prereqTitle') }}</div>
                <ul class="text-xs text-slate-600 dark:text-slate-300 space-y-1 list-disc list-inside leading-relaxed">
                  <li>{{ t('aiGuide.prereq1Prefix') }}<strong>LanMesh</strong>{{ t('aiGuide.prereq1Suffix') }}</li>
                  <li>{{ t('aiGuide.prereq2Prefix') }}<strong>WorkBuddy</strong>{{ t('aiGuide.prereq2Suffix') }}</li>
                </ul>
              </div>

              <!-- 方式 A：官方市场（预留） -->
              <div class="rounded-xl border border-dashed border-[color:var(--nature-line)] bg-[var(--nature-surface-muted)] p-4 space-y-1">
                <div class="flex items-center gap-2 text-xs font-semibold text-slate-700 dark:text-slate-200">
                  <span>{{ t('aiGuide.wbMethodATitle') }}</span>
                  <span class="text-[10px] px-2 py-0.5 rounded-full bg-amber-500/15 text-amber-700 dark:text-amber-300 font-medium">{{ t('aiGuide.wbMethodABadge') }}</span>
                </div>
                <p class="text-xs text-slate-500 dark:text-slate-400 leading-relaxed">
                  {{ t('aiGuide.wbMethodADescPrefix') }}<strong>LanMesh</strong>{{ t('aiGuide.wbMethodADescSuffix') }}
                </p>
              </div>

              <!-- 方式 B：自定义连接器手动导入 -->
              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 space-y-2.5">
                <div class="flex items-center justify-between flex-wrap gap-2">
                  <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">
                    {{ t('aiGuide.wbMethodBTitle') }}
                  </div>
                  <div class="flex items-center gap-1.5">
                    <Button
                      size="small"
                      severity="secondary"
                      outlined
                      class="!text-[11px] !py-1 !px-2.5"
                      @click="copyText(workbuddyJson, t('aiGuide.wbConfigLabel'))"
                    >
                      <Copy :size="12" class="mr-1" />
                      <span>{{ t('aiGuide.copyJsonBtn') }}</span>
                    </Button>
                    <Button
                      size="small"
                      :loading="fn.ai.workbuddyInstalling"
                      class="!text-[11px] !py-1 !px-2.5"
                      @click="handleAutoWriteWorkBuddy"
                    >
                      <span>{{ t('aiGuide.wbMethodCBtn') }}</span>
                    </Button>
                  </div>
                </div>

                <ol class="text-xs text-slate-600 dark:text-slate-300 space-y-1.5 list-decimal list-inside leading-relaxed">
                  <li>{{ t('aiGuide.wbStep1Prefix') }}<strong>WorkBuddy</strong>{{ t('aiGuide.wbStep1Mid') }}<strong>{{ t('aiGuide.wbStep1Strong') }}</strong>；</li>
                  <li>{{ t('aiGuide.wbStep2Prefix') }}<strong>{{ t('aiGuide.wbStep2Strong') }}</strong>{{ t('aiGuide.wbStep2Suffix') }}</li>
                  <li>{{ t('aiGuide.wbStep3Prefix') }}<strong>{{ t('aiGuide.wbStep3Strong') }}</strong>{{ t('aiGuide.wbStep3Suffix') }}</li>
                  <li>{{ t('aiGuide.wbStep4Prefix') }}<strong>{{ t('aiGuide.wbStep4Strong') }}</strong>{{ t('aiGuide.wbStep4Suffix') }}</li>
                </ol>

                <pre class="p-3 rounded-lg bg-slate-900 text-slate-100 text-[11px] font-mono overflow-x-auto select-text leading-relaxed">{{ workbuddyJson }}</pre>

                <p v-if="fn.ai.workbuddyMsg" class="text-xs text-emerald-600 dark:text-emerald-400 font-medium">
                  {{ fn.ai.workbuddyMsg }}
                </p>
              </div>
            </section>

            <!-- 03. 配置本地模型（Ollama） -->
            <section id="wb-ollama" class="space-y-3.5 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">03</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbOllamaHeading') }}</h2>
              </div>
              <p class="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                {{ t('aiGuide.wbOllamaIntroPrefix') }}<strong>Ollama</strong>{{ t('aiGuide.wbOllamaIntroSuffix') }}
              </p>

              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 space-y-3 text-xs">
                <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div class="rounded-lg bg-[var(--nature-surface-muted)] border border-[color:var(--nature-line)] p-3 space-y-1">
                    <div class="text-[11px] text-slate-400">{{ t('aiGuide.wbOllamaField1Label') }}</div>
                    <div class="font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbOllamaField1Val') }}</div>
                  </div>
                  <div class="rounded-lg bg-[var(--nature-surface-muted)] border border-[color:var(--nature-line)] p-3 space-y-1">
                    <div class="flex items-center justify-between">
                      <span class="text-[11px] text-slate-400">{{ t('aiGuide.wbOllamaField2Label') }}</span>
                      <button
                        type="button"
                        class="text-[11px] text-primary hover:underline cursor-pointer"
                        @click="copyText(ollamaOpenAiUrl, t('aiGuide.wbOllamaUrlName'))"
                      >
                        {{ t('aiGuide.copyBtn') }}
                      </button>
                    </div>
                    <div class="font-mono font-semibold text-slate-800 dark:text-slate-100 select-text">{{ ollamaOpenAiUrl }}</div>
                  </div>
                  <div class="rounded-lg bg-[var(--nature-surface-muted)] border border-[color:var(--nature-line)] p-3 space-y-1">
                    <div class="text-[11px] text-slate-400">{{ t('aiGuide.wbOllamaField3Label') }}</div>
                    <div class="font-mono font-semibold text-slate-800 dark:text-slate-100 select-text">ollama</div>
                  </div>
                  <div class="rounded-lg bg-[var(--nature-surface-muted)] border border-[color:var(--nature-line)] p-3 space-y-1">
                    <div class="text-[11px] text-slate-400">{{ t('aiGuide.wbOllamaField4Label') }}</div>
                    <div class="font-mono font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbOllamaField4Val') }}</div>
                  </div>
                </div>

                <!-- 若本机已检测到 Ollama 模型，直接列出供一键复制 -->
                <div v-if="fn.ai.ollamaModels.length > 0" class="pt-2 border-t border-[color:var(--nature-line)] space-y-1.5">
                  <div class="text-[11px] text-slate-500 dark:text-slate-400">{{ t('aiGuide.wbDetectedModelsLabel') }}</div>
                  <div class="flex flex-wrap gap-1.5">
                    <button
                      v-for="m in fn.ai.ollamaModels"
                      :key="m"
                      type="button"
                      class="px-2.5 py-1 rounded-md bg-[var(--nature-accent-wash)] text-primary font-mono text-[11px] font-medium hover:opacity-80 transition-opacity cursor-pointer"
                      @click="copyText(m, t('aiGuide.modelNamePrefix', { name: m }))"
                    >
                      {{ m }}
                    </button>
                  </div>
                </div>

                <p class="text-[11px] text-slate-400 leading-relaxed">
                  {{ t('aiGuide.wbOllamaTip') }}
                </p>
              </div>
            </section>

            <!-- 04. 核心能力与工具一览 -->
            <section id="wb-tools" class="space-y-3 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">04</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbToolsHeading') }}</h2>
              </div>
              <p class="text-xs text-slate-500 dark:text-slate-400">
                {{ t('aiGuide.wbToolsIntro') }}
              </p>
              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] overflow-hidden">
                <table class="w-full text-left border-collapse text-xs">
                  <thead class="bg-[var(--nature-surface-muted)] border-b border-[color:var(--nature-line)] text-slate-500 dark:text-slate-400">
                    <tr>
                      <th class="px-3.5 py-2 w-40 font-semibold">{{ t('aiGuide.wbToolsCol1') }}</th>
                      <th class="px-3.5 py-2 font-semibold">{{ t('aiGuide.wbToolsCol2') }}</th>
                    </tr>
                  </thead>
                  <tbody class="divide-y divide-[color:var(--nature-line)] text-slate-600 dark:text-slate-300">
                    <tr>
                      <td class="px-3.5 py-2.5 font-medium text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCap1Name') }}</td>
                      <td class="px-3.5 py-2.5">{{ t('aiGuide.wbCap1Desc') }}</td>
                    </tr>
                    <tr>
                      <td class="px-3.5 py-2.5 font-medium text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCap2Name') }}</td>
                      <td class="px-3.5 py-2.5">{{ t('aiGuide.wbCap2Desc') }}</td>
                    </tr>
                    <tr>
                      <td class="px-3.5 py-2.5 font-medium text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCap3Name') }}</td>
                      <td class="px-3.5 py-2.5">{{ t('aiGuide.wbCap3Desc') }}</td>
                    </tr>
                    <tr>
                      <td class="px-3.5 py-2.5 font-medium text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCap4Name') }}</td>
                      <td class="px-3.5 py-2.5">{{ t('aiGuide.wbCap4Desc') }}</td>
                    </tr>
                    <tr>
                      <td class="px-3.5 py-2.5 font-medium text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCap5Name') }}</td>
                      <td class="px-3.5 py-2.5">{{ t('aiGuide.wbCap5Desc') }}</td>
                    </tr>
                    <tr>
                      <td class="px-3.5 py-2.5 font-medium text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCap6Name') }}</td>
                      <td class="px-3.5 py-2.5">{{ t('aiGuide.wbCap6Desc') }}</td>
                    </tr>
                    <tr>
                      <td class="px-3.5 py-2.5 font-medium text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbCap7Name') }}</td>
                      <td class="px-3.5 py-2.5">{{ t('aiGuide.wbCap7Desc') }}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </section>

            <!-- 05. 高频实战场景与提问模板 -->
            <section id="wb-prompts" class="space-y-3 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">05</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbPromptsHeading') }}</h2>
              </div>
              <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
                <div
                  v-for="item in promptExamples"
                  :key="item.title"
                  class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 flex flex-col justify-between gap-2.5"
                >
                  <div class="space-y-1">
                    <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">{{ item.title }}</div>
                    <p class="text-xs text-slate-600 dark:text-slate-300 bg-[var(--nature-surface-muted)] p-2.5 rounded-lg border border-[color:var(--nature-line)] leading-relaxed select-text">
                      {{ item.prompt }}
                    </p>
                  </div>
                  <div class="flex justify-end">
                    <Button
                      size="small"
                      severity="secondary"
                      text
                      class="!text-[11px] !py-0.5 !px-2 text-primary"
                      @click="copyText(item.prompt, item.title)"
                    >
                      <Copy :size="12" class="mr-1" />
                      <span>{{ t('aiGuide.copyPromptBtn') }}</span>
                    </Button>
                  </div>
                </div>
              </div>
            </section>

            <!-- 06. 已安装插件的专属玩法（由插件自身配置动态渲染） -->
            <section id="wb-plugins" class="space-y-3 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">06</span>
                  <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbPluginsHeading') }}</h2>
                </div>
                <span class="text-[11px] text-slate-400">{{ t('aiGuide.wbPluginsAutoUpdate') }}</span>
              </div>
              <p class="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                {{ t('aiGuide.wbPluginsIntro') }}
              </p>

              <div v-if="fn.plugin.agentGuidedPlugins.length === 0" class="rounded-xl border border-dashed border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 text-xs text-slate-500 dark:text-slate-400">
                {{ t('aiGuide.wbPluginsEmpty') }}
              </div>

              <div v-else class="space-y-3.5">
                <div
                  v-for="p in fn.plugin.agentGuidedPlugins"
                  :key="p.id"
                  class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 space-y-3"
                >
                  <div class="flex items-center justify-between gap-2">
                    <div class="flex items-center gap-2">
                      <span class="text-sm font-bold text-slate-800 dark:text-slate-100">{{ p.name }}</span>
                      <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-[var(--nature-surface-muted)] text-slate-500 dark:text-slate-400">v{{ p.version }}</span>
                    </div>
                    <span class="text-[11px] px-2 py-0.5 rounded-full bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 font-medium">
                      {{ t('aiGuide.wbPluginReadyBadge') }}
                    </span>
                  </div>

                  <p v-if="p.agent?.user_guide?.summary" class="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                    {{ p.agent.user_guide.summary }}
                  </p>

                  <div v-if="p.agent?.user_guide?.examples?.length" class="grid grid-cols-1 md:grid-cols-2 gap-2.5">
                    <div
                      v-for="(ex, idx) in p.agent.user_guide.examples"
                      :key="idx"
                      class="rounded-lg border border-[color:var(--nature-line)] bg-[var(--nature-surface-muted)] p-2.5 flex flex-col justify-between gap-2"
                    >
                      <p class="text-xs text-slate-700 dark:text-slate-200 leading-relaxed select-text">
                        “{{ ex }}”
                      </p>
                      <div class="flex justify-end">
                        <Button
                          size="small"
                          severity="secondary"
                          text
                          class="!text-[11px] !py-0.5 !px-2 text-primary"
                          @click="copyText(ex, t('aiGuide.pluginPromptLabel', { name: p.name }))"
                        >
                          <Copy :size="12" class="mr-1" />
                          <span>{{ t('aiGuide.copyPromptBtn') }}</span>
                        </Button>
                      </div>
                    </div>
                  </div>

                  <p v-if="p.agent?.user_guide?.note" class="text-[11px] text-slate-400 leading-relaxed">
                    {{ t('aiGuide.tipPrefix', { note: p.agent.user_guide.note }) }}
                  </p>
                </div>
              </div>
            </section>

            <!-- 07. 隐私与权限保护 -->
            <section id="wb-security" class="space-y-3 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">07</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbSecurityHeading') }}</h2>
              </div>
              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 space-y-2 text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                <p>{{ t('aiGuide.wbSecurity1Prefix') }}<strong>{{ t('aiGuide.wbSecurity1Bold') }}</strong>{{ t('aiGuide.wbSecurity1Suffix') }}</p>
                <p>{{ t('aiGuide.wbSecurity2Prefix') }}<strong>{{ t('aiGuide.wbSecurity2Bold') }}</strong>{{ t('aiGuide.wbSecurity2Suffix') }}</p>
                <p>{{ t('aiGuide.wbSecurity3Prefix') }}<strong>{{ t('aiGuide.wbSecurity3Bold') }}</strong>{{ t('aiGuide.wbSecurity3Suffix') }}</p>
              </div>
            </section>

            <!-- 08. 常见问题排查 -->
            <section id="wb-faq" class="space-y-3 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">08</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.faqHeading') }}</h2>
              </div>
              <div class="space-y-2.5 text-xs">
                <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 space-y-1">
                  <div class="font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbFaq1Q') }}</div>
                  <p class="text-slate-600 dark:text-slate-300 leading-relaxed">
                    {{ t('aiGuide.wbFaq1A') }}
                  </p>
                </div>
                <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 space-y-1">
                  <div class="font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbFaq2Q') }}</div>
                  <p class="text-slate-600 dark:text-slate-300 leading-relaxed">
                    {{ t('aiGuide.wbFaq2A') }}
                  </p>
                </div>
                <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 space-y-1">
                  <div class="font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.wbFaq3Q') }}</div>
                  <p class="text-slate-600 dark:text-slate-300 leading-relaxed">
                    {{ t('aiGuide.wbFaq3A') }}
                  </p>
                </div>
              </div>
            </section>
          </div>

          <!-- ===================================================================== -->
          <!-- 完整教程文档 2：DeepSeek Harness (dsh) -->
          <!-- ===================================================================== -->
          <div v-else class="max-w-4xl space-y-8 pb-12">
            <!-- 01. 快速了解 -->
            <section id="dsh-overview" class="space-y-3">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">01</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.dshOverviewHeading') }}</h2>
              </div>
              <p class="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                <strong>DeepSeek Harness (`dsh`)</strong>{{ t('aiGuide.dshOverviewPrefix') }}<code class="font-mono">@deepseek-ai/dsh-mcp-client</code>{{ t('aiGuide.dshOverviewMid') }}<code class="font-mono">streamable-http</code>{{ t('aiGuide.dshOverviewSuffix') }}
              </p>
            </section>

            <!-- 02. 安装与配置 -->
            <section id="dsh-install" class="space-y-3.5 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">02</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.dshInstallHeading') }}</h2>
              </div>

              <!-- 步骤 1 -->
              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 space-y-2">
                <div class="flex items-center justify-between gap-2">
                  <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.dshStep1Title') }}</div>
                  <Button
                    size="small"
                    severity="secondary"
                    outlined
                    class="!text-[11px] !py-1 !px-2.5"
                    @click="copyText(dshInstallCmd, t('aiGuide.dshInstallCmdLabel'))"
                  >
                    <Copy :size="12" class="mr-1" />
                    <span>{{ t('aiGuide.copyCmdBtn') }}</span>
                  </Button>
                </div>
                <pre class="p-3 rounded-lg bg-slate-900 text-slate-100 text-[11px] font-mono overflow-x-auto select-text">{{ dshInstallCmd }}</pre>
              </div>

              <!-- 步骤 2 -->
              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 space-y-2">
                <div class="flex items-center justify-between gap-2">
                  <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.dshStep2Title') }}</div>
                  <Button
                    size="small"
                    severity="secondary"
                    outlined
                    class="!text-[11px] !py-1 !px-2.5"
                    @click="copyText(dshPatchYaml, t('aiGuide.dshYamlLabel'))"
                  >
                    <Copy :size="12" class="mr-1" />
                    <span>{{ t('aiGuide.copyConfigBtn') }}</span>
                  </Button>
                </div>
                <p class="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                  {{ t('aiGuide.dshStep2Prefix') }}<code class="font-mono">~/.dsh/profiles/web/cordis.patch.yml</code>{{ t('aiGuide.dshStep2Suffix') }}
                </p>
                <pre class="p-3 rounded-lg bg-slate-900 text-slate-100 text-[11px] font-mono overflow-x-auto select-text leading-relaxed">{{ dshPatchYaml }}</pre>
              </div>

              <!-- 步骤 3 -->
              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 space-y-2">
                <div class="flex items-center justify-between gap-2">
                  <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">{{ t('aiGuide.dshStep3Title') }}</div>
                  <Button
                    size="small"
                    severity="secondary"
                    outlined
                    class="!text-[11px] !py-1 !px-2.5"
                    @click="copyText('npx @deepseek-ai/dsh web', t('aiGuide.dshStartCmdLabel'))"
                  >
                    <Copy :size="12" class="mr-1" />
                    <span>{{ t('aiGuide.copyCmdBtn') }}</span>
                  </Button>
                </div>
                <p class="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                  {{ t('aiGuide.dshStep3Prefix') }}<code class="font-mono">http://127.0.0.1:3080</code>{{ t('aiGuide.dshStep3Suffix') }}
                </p>
                <pre class="p-3 rounded-lg bg-slate-900 text-slate-100 text-[11px] font-mono overflow-x-auto select-text">npx @deepseek-ai/dsh web</pre>
              </div>
            </section>

            <!-- 03. 验证与工具前缀 -->
            <section id="dsh-verify" class="space-y-3 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">03</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.dshVerifyHeading') }}</h2>
              </div>
              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 space-y-2 text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                <p>{{ t('aiGuide.dshVerifyP1Prefix') }}<code class="font-mono">mcp__lanmesh__</code>{{ t('aiGuide.dshVerifyP1Mid1') }}<code class="font-mono">mcp__lanmesh__lanmesh_search_kb</code>{{ t('aiGuide.dshVerifyP1Mid2') }}<code class="font-mono">mcp__lanmesh__lanmesh_inspect_doc</code>{{ t('aiGuide.dshVerifyP1Mid2') }}<code class="font-mono">mcp__lanmesh__lanmesh_read_chunk</code>{{ t('aiGuide.dshVerifyP1Suffix') }}</p>
                <p>{{ t('aiGuide.dshVerifyP2Prefix') }}<code class="font-mono">dsh.bundle</code>{{ t('aiGuide.dshVerifyP2Mid') }}<code class="font-mono">dsh plugin add</code>{{ t('aiGuide.dshVerifyP2Suffix') }}</p>
              </div>
            </section>

            <!-- 04. 实战提问模板 -->
            <section id="dsh-prompts" class="space-y-3 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">04</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.dshPromptsHeading') }}</h2>
              </div>
              <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
                <div
                  v-for="item in promptExamples"
                  :key="item.title"
                  class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 flex flex-col justify-between gap-2.5"
                >
                  <div class="space-y-1">
                    <div class="text-xs font-semibold text-slate-800 dark:text-slate-100">{{ item.title }}</div>
                    <p class="text-xs text-slate-600 dark:text-slate-300 bg-[var(--nature-surface-muted)] p-2.5 rounded-lg border border-[color:var(--nature-line)] leading-relaxed select-text">
                      {{ item.prompt }}
                    </p>
                  </div>
                  <div class="flex justify-end">
                    <Button
                      size="small"
                      severity="secondary"
                      text
                      class="!text-[11px] !py-0.5 !px-2 text-primary"
                      @click="copyText(item.prompt, item.title)"
                    >
                      <Copy :size="12" class="mr-1" />
                      <span>{{ t('aiGuide.copyInstBtn') }}</span>
                    </Button>
                  </div>
                </div>
              </div>
            </section>

            <!-- 05. 常见问题 -->
            <section id="dsh-faq" class="space-y-3 pt-2 border-t border-[color:var(--nature-line)]">
              <div class="flex items-center gap-2">
                <span class="text-xs font-mono px-2 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold">05</span>
                <h2 class="text-base font-bold text-slate-800 dark:text-slate-100">{{ t('aiGuide.faqHeading') }}</h2>
              </div>
              <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-3.5 space-y-2 text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                <p><strong>{{ t('aiGuide.dshFaq1Bold') }}</strong>{{ t('aiGuide.dshFaq1TextPrefix') }}<code class="font-mono">npx @deepseek-ai/dsh web</code>{{ t('aiGuide.dshFaq1TextSuffix') }}</p>
                <p><strong>{{ t('aiGuide.dshFaq2Bold') }}</strong>{{ t('aiGuide.dshFaq2TextPrefix') }}<code class="font-mono">127.0.0.1</code>{{ t('aiGuide.dshFaq2TextSuffix') }}</p>
              </div>
            </section>
          </div>
        </main>
      </div>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
import { ref, computed, nextTick, watch, onMounted, onBeforeUnmount } from "vue";
import Button from "primevue/button";
import { useToast } from "primevue/usetoast";
import { ArrowLeft, Copy } from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
  fullscreenOverlay?: boolean;
  /** 独立教程窗口模式：常驻显示、无返回按钮，由窗口自身承载 */
  standalone?: boolean;
}>();

const toast = useToast();
const visible = ref(!!props.standalone);
const guideTab = ref<"workbuddy" | "dsh">("workbuddy");
const activeSectionId = ref<string>("wb-overview");
const docScrollRef = ref<HTMLElement | null>(null);

let scrollRafId: number | null = null;
let isProgrammaticScrolling = false;
let scrollLockTimer: ReturnType<typeof setTimeout> | null = null;

const wbSections = computed(() => [
  { id: "wb-overview", num: "01", title: t("aiGuide.wbNav1") },
  { id: "wb-install", num: "02", title: t("aiGuide.wbNav2") },
  { id: "wb-ollama", num: "03", title: t("aiGuide.wbNav3") },
  { id: "wb-tools", num: "04", title: t("aiGuide.wbNav4") },
  { id: "wb-prompts", num: "05", title: t("aiGuide.wbNav5") },
  { id: "wb-plugins", num: "06", title: t("aiGuide.wbNav6") },
  { id: "wb-security", num: "07", title: t("aiGuide.wbNav7") },
  { id: "wb-faq", num: "08", title: t("aiGuide.wbNav8") },
]);

const dshSections = computed(() => [
  { id: "dsh-overview", num: "01", title: t("aiGuide.wbNav1") },
  { id: "dsh-install", num: "02", title: t("aiGuide.dshNav2") },
  { id: "dsh-verify", num: "03", title: t("aiGuide.dshNav3") },
  { id: "dsh-prompts", num: "04", title: t("aiGuide.dshNav4") },
  { id: "dsh-faq", num: "05", title: t("aiGuide.wbNav8") },
]);

const currentSections = computed(() =>
  guideTab.value === "workbuddy" ? wbSections.value : dshSections.value
);

const promptExamples = computed(() => [
  {
    title: t("aiGuide.prompt1Title"),
    prompt: t("aiGuide.prompt1Text"),
  },
  {
    title: t("aiGuide.prompt2Title"),
    prompt: t("aiGuide.prompt2Text"),
  },
  {
    title: t("aiGuide.prompt3Title"),
    prompt: t("aiGuide.prompt3Text"),
  },
  {
    title: t("aiGuide.prompt4Title"),
    prompt: t("aiGuide.prompt4Text"),
  },
]);

const localEndpoint = computed(() => props.fn.devices.localDevice.endpoint || "http://127.0.0.1:16850");
const mcpEndpointUrl = computed(
  () => props.fn.ai.workbuddyStatus?.mcp_endpoint_url || `${localEndpoint.value}/mcp`
);
const ollamaOpenAiUrl = computed(() => {
  const base = (props.fn.ai.ollamaUrl || "http://127.0.0.1:11434").replace(/\/+$/, "");
  return base.endsWith("/v1") ? base : `${base}/v1`;
});

const workbuddyJson = computed(() => {
  if (props.fn.ai.workbuddyStatus?.recommended_mcp_json) {
    return props.fn.ai.workbuddyStatus.recommended_mcp_json;
  }
  return JSON.stringify(
    {
      mcpServers: {
        lanmesh: {
          type: "streamable-http",
          url: mcpEndpointUrl.value,
        },
      },
    },
    null,
    2
  );
});

const dshInstallCmd = "npx @deepseek-ai/dsh plugin --profile web add @deepseek-ai/dsh-mcp-client";

const dshPatchYaml = computed(
  () => `- insert:
  - id: mcp-lanmesh
    name: '@deepseek-ai/dsh-mcp-client'
    config:
      serverName: lanmesh
      transport: streamable-http
      url: ${mcpEndpointUrl.value}`
);

function open(initialTab: "workbuddy" | "dsh" = "workbuddy", targetSectionId?: string) {
  guideTab.value = initialTab;
  const fallbackSection = initialTab === "workbuddy" ? "wb-overview" : "dsh-overview";
  const resolvedSection = targetSectionId?.trim() || fallbackSection;
  activeSectionId.value = resolvedSection;
  visible.value = true;
  props.fn.ai.loadWorkBuddyStatus(localEndpoint.value);
  props.fn.plugin.fetchPlugins(localEndpoint.value);

  if (targetSectionId?.trim()) {
    nextTick(() => {
      setTimeout(() => {
        scrollToSection(resolvedSection);
      }, 160);
    });
  }
}

function close() {
  visible.value = false;
}

function clearProgrammaticScrollLock() {
  if (scrollLockTimer !== null) {
    clearTimeout(scrollLockTimer);
    scrollLockTimer = null;
  }
  isProgrammaticScrolling = false;
}

function updateActiveSectionFromScroll() {
  const container = docScrollRef.value;
  const sections = currentSections.value;
  if (!container || sections.length === 0) return;

  if (container.scrollTop <= 4) {
    activeSectionId.value = sections[0].id;
    return;
  }

  if (
    container.scrollHeight > container.clientHeight &&
    container.scrollTop + container.clientHeight >= container.scrollHeight - 8
  ) {
    activeSectionId.value = sections[sections.length - 1].id;
    return;
  }

  const containerTop = container.getBoundingClientRect().top;
  const threshold = 80;
  let currentId = sections[0].id;

  for (const sec of sections) {
    const el = container.querySelector<HTMLElement>(`#${sec.id}`);
    if (!el) continue;
    if (el.getBoundingClientRect().top - containerTop <= threshold) {
      currentId = sec.id;
    } else {
      break;
    }
  }

  activeSectionId.value = currentId;
}

function handleDocScroll() {
  if (isProgrammaticScrolling) {
    if (scrollLockTimer !== null) {
      clearTimeout(scrollLockTimer);
    }
    scrollLockTimer = setTimeout(() => {
      isProgrammaticScrolling = false;
      scrollLockTimer = null;
    }, 120);
    return;
  }

  if (scrollRafId !== null) return;
  scrollRafId = requestAnimationFrame(() => {
    scrollRafId = null;
    updateActiveSectionFromScroll();
  });
}

function switchGuideTab(tab: "workbuddy" | "dsh") {
  clearProgrammaticScrollLock();
  guideTab.value = tab;
  activeSectionId.value = tab === "workbuddy" ? "wb-overview" : "dsh-overview";
  docScrollRef.value?.scrollTo({ top: 0, behavior: "instant" as ScrollBehavior });
}

function scrollToSection(sectionId: string) {
  activeSectionId.value = sectionId;
  const el = docScrollRef.value?.querySelector(`#${sectionId}`);
  if (el) {
    clearProgrammaticScrollLock();
    isProgrammaticScrolling = true;
    scrollLockTimer = setTimeout(() => {
      isProgrammaticScrolling = false;
      scrollLockTimer = null;
    }, 700);
    el.scrollIntoView({ behavior: "smooth", block: "start" });
  }
}

async function copyText(text: string, label: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast.add({
      severity: "success",
      summary: t("aiGuide.copiedLabel", { label }),
      detail: t("aiGuide.pasteReady"),
      life: 2500,
    });
  } catch {
    toast.add({
      severity: "warn",
      summary: t("aiGuide.copyFailed"),
      detail: t("aiGuide.copyManualCode"),
      life: 3000,
    });
  }
}

async function handleAutoWriteWorkBuddy() {
  const ok = await props.fn.ai.installWorkBuddy(localEndpoint.value);
  toast.add({
    severity: ok ? "success" : "warn",
    summary: ok ? t("aiGuide.localConfigWritten") : t("aiGuide.manualCopyConfig"),
    detail: props.fn.ai.workbuddyMsg || (ok ? t("aiGuide.wbRestartEffect") : t("aiGuide.wbManualAddHint")),
    life: 4000,
  });
}

defineExpose({ open, close });

onBeforeUnmount(() => {
  if (scrollRafId !== null) {
    cancelAnimationFrame(scrollRafId);
    scrollRafId = null;
  }
  clearProgrammaticScrollLock();
});

// 独立教程窗口：启动时按首次请求定位；窗口已开着时再次点击「打开教程」会收到新的定位请求
if (props.standalone) {
  onMounted(() => {
    const req = props.fn.ai.guideNavRequest;
    open(req?.tab ?? "workbuddy", req?.sectionId);
  });
  watch(
    () => props.fn.ai.guideNavRequest,
    (req) => {
      if (req) open(req.tab, req.sectionId);
    }
  );
}
</script>

<style scoped>
.nature-drawer-slide-enter-active,
.nature-drawer-slide-leave-active {
  transition: transform 0.24s cubic-bezier(0.16, 1, 0.3, 1), opacity 0.2s ease;
}

.nature-drawer-slide-enter-from,
.nature-drawer-slide-leave-to {
  transform: translateX(36px);
  opacity: 0;
}
</style>
