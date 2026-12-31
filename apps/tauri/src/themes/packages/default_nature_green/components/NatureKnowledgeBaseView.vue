<template>
  <div class="relative flex flex-col h-full w-full overflow-hidden select-none bg-[var(--nature-shell)] text-slate-800 dark:text-slate-100 font-sans">
    <!-- 1. 顶部 Header 导航栏 (融入 nature-explorer-toolbar 规范) -->
    <header class="nature-explorer-toolbar shrink-0 z-10 flex items-center justify-between border-b border-[color:var(--nature-line)] bg-[var(--nature-surface-muted)] px-5">
      <!-- 左侧：返回共享空间按钮 + 本机知识库标识 -->
      <div class="flex items-center space-x-3.5">
        <button
          type="button"
          class="flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-[color:var(--nature-line)] bg-[var(--nature-surface)] hover:bg-[var(--nature-hover)] text-xs font-medium text-slate-700 dark:text-slate-200 transition-all cursor-pointer shadow-2xs"
          :title="t('kbView.backShareTip')"
          @click="handleBackToShares"
        >
          <ArrowLeft :size="14" class="text-slate-500 dark:text-slate-400" />
          <FolderGit2 :size="14" class="text-primary" />
          <span>{{ t('kbView.backShareBtn') }}</span>
        </button>

        <div class="h-4 w-px bg-[color:var(--nature-line)]"></div>

        <div class="flex items-center space-x-3">
          <div class="w-8 h-8 rounded-lg bg-[var(--nature-accent-wash)] text-primary flex items-center justify-center shrink-0">
            <Brain :size="18" />
          </div>
          <div>
            <div class="text-sm font-semibold text-slate-800 dark:text-slate-100 flex items-center gap-2">
              <span>{{ t('kbView.title') }}</span>
              <span class="text-[10px] px-1.5 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-medium">{{ t('kbView.subtitleBadge') }}</span>
            </div>
            <div class="text-xs text-slate-400 dark:text-slate-500">
              {{ t('kbView.subtitleDesc') }}
            </div>
          </div>
        </div>
      </div>

      <!-- 右侧：全局统计指标与操作按钮 -->
      <div class="flex items-center space-x-2.5">
        <div class="text-xs text-slate-400 dark:text-slate-500 tabular-nums hidden sm:inline-block mr-1">
          {{ t('kbView.statsSummary', { docs: fn.kb.stats?.total_documents || 0, chars: Math.round((fn.kb.stats?.total_chars || 0) / 10000 * 10) / 10 }) }}
        </div>

        <Button
          size="small"
          severity="secondary"
          outlined
          class="!text-xs !py-1.5 !px-3 flex items-center gap-1.5 font-normal border-[color:var(--nature-line)] bg-[var(--nature-surface)]"
          :loading="fn.kb.isRefreshing"
          @click="fn.kb.refreshOverview()"
          :title="t('kbView.refreshStatsTip')"
        >
          <RefreshCw :size="13" :class="{ 'animate-spin': fn.kb.isRefreshing }" />
          <span>{{ t('kbView.refreshStatsBtn') }}</span>
        </Button>

        <Button
          size="small"
          severity="secondary"
          outlined
          class="!text-xs !py-1.5 !px-3 flex items-center gap-1.5 font-normal border-[color:var(--nature-line)] bg-[var(--nature-surface)]"
          @click="openAssistantGuide('workbuddy')"
          :title="t('kbView.guideTip')"
        >
          <Sparkles :size="13" class="text-primary" />
          <span>{{ t('kbView.guideBtn') }}</span>
        </Button>
      </div>
    </header>

    <!-- 2. 全局搜索主入口条 (始终置于顶部) -->
    <div class="px-5 py-2.5 border-b border-[color:var(--nature-line)] bg-[var(--nature-surface)] shrink-0">
      <div class="max-w-4xl mx-auto">
        <!-- 搜索输入框卡片 (索引期间禁用搜索) -->
        <div
          class="relative flex items-center rounded-xl border transition-all"
          :class="isKbIndexing
            ? 'border-[color:var(--nature-line)] bg-[var(--nature-surface-muted)] cursor-not-allowed opacity-75'
            : 'border-[color:var(--nature-line)] bg-[var(--nature-surface)] shadow-2xs focus-within:border-primary focus-within:ring-2 focus-within:ring-primary/20'"
        >
          <div class="pl-3.5 pr-2 flex items-center shrink-0" :class="isKbIndexing ? 'text-slate-400' : 'text-primary'">
            <Search :size="16" />
          </div>

          <input
            ref="searchInputRef"
            v-model="localInputQuery"
            type="text"
            :disabled="isKbIndexing"
            class="flex-1 min-w-0 bg-transparent py-2 text-xs text-slate-800 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none disabled:cursor-not-allowed"
            :placeholder="isKbIndexing ? t('kbView.searchIndexingPlaceholder') : t('kbView.searchPlaceholder')"
            @keydown.enter="triggerSearch"
          />

          <!-- 清空搜索按钮 -->
          <button
            v-if="localInputQuery && !isKbIndexing"
            type="button"
            class="p-1.5 mr-1 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 rounded-lg cursor-pointer transition-colors"
            :title="t('kbView.clearSearchTip')"
            @click="clearInput"
          >
            <X :size="14" />
          </button>

          <!-- 搜索按钮 -->
          <div class="pr-1.5 shrink-0">
            <Button
              size="small"
              class="!text-xs !py-1 !px-3.5 !bg-primary hover:!bg-primary-hover !text-white font-medium rounded-lg flex items-center gap-1.5 shadow-2xs"
              :class="{ '!opacity-50 !cursor-not-allowed': isKbIndexing }"
              :loading="fn.kb.isSearching"
              :disabled="isKbIndexing"
              @click="triggerSearch"
            >
              <Search :size="12" />
              <span>{{ isKbIndexing ? t('kbView.indexingBtn') : t('kbView.searchBtn') }}</span>
            </Button>
          </div>
        </div>
      </div>
    </div>

    <!-- 2.5 页面内部菜单栏：知识库（默认） / 文件索引 + 全媒体筛选胶囊 -->
    <div class="px-5 py-2 border-b border-[color:var(--nature-line)] bg-[var(--nature-surface-muted)] shrink-0 flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-3 flex-wrap">
        <div class="inline-flex items-center gap-1 p-0.5 rounded-lg bg-[var(--nature-surface)] border border-[color:var(--nature-line)]">
          <button
            type="button"
            class="flex items-center gap-1.5 px-3 py-1 rounded-md text-xs font-medium transition-all cursor-pointer"
            :class="activeTab === 'kb' && !fn.kb.isInSearchMode
              ? 'bg-[var(--nature-accent-wash)] text-primary shadow-2xs'
              : 'text-slate-600 dark:text-slate-300 hover:bg-[var(--nature-hover)]'"
            @click="switchTab('kb')"
          >
            <BookOpen :size="13" />
            <span>{{ t('kbView.tabKb') }}</span>
            <span v-if="allKbCardCount > 0" class="text-[10px] font-mono opacity-75">({{ allKbCardCount }})</span>
          </button>

          <button
            type="button"
            class="flex items-center gap-1.5 px-3 py-1 rounded-md text-xs font-medium transition-all cursor-pointer"
            :class="activeTab === 'index' && !fn.kb.isInSearchMode
              ? 'bg-[var(--nature-accent-wash)] text-primary shadow-2xs'
              : 'text-slate-600 dark:text-slate-300 hover:bg-[var(--nature-hover)]'"
            @click="switchTab('index')"
          >
            <FileText :size="13" />
            <span>{{ t('kbView.tabIndex') }}</span>
            <span class="text-[10px] font-mono opacity-75">({{ fn.kb.stats?.total_documents || 0 }})</span>
          </button>
        </div>

        <!-- 全媒体类型筛选胶囊（在知识库和搜索模式下均生效） -->
        <div
          v-if="activeTab === 'kb' || fn.kb.isInSearchMode"
          class="inline-flex items-center gap-1 p-0.5 rounded-lg bg-[var(--nature-surface)] border border-[color:var(--nature-line)]"
        >
          <button
            v-for="opt in mediaFilterOptions"
            :key="opt.value"
            type="button"
            class="flex items-center gap-1 px-2.5 py-1 rounded-md text-[11px] font-medium transition-all cursor-pointer"
            :class="fn.kb.mediaFilter === opt.value
              ? 'bg-primary text-white shadow-2xs'
              : 'text-slate-600 dark:text-slate-300 hover:bg-[var(--nature-hover)]'"
            @click="fn.kb.setMediaFilter(opt.value)"
          >
            <component :is="opt.icon" :size="12" />
            <span>{{ opt.label }}</span>
          </button>
        </div>
      </div>

      <div class="text-[11px] text-slate-400 tabular-nums flex items-center gap-3">
        <span v-if="isKbIndexing" class="text-primary font-medium">
          {{ t('kbView.indexingProgress', { completed: indexingCompleted, total: indexingTotal, percent: indexingPercent }) }}
        </span>
        <span v-else>
          {{ t('kbView.indexedAndCards', { docs: fn.kb.stats?.total_documents || 0, cards: allKbCardCount }) }}
        </span>
      </div>
    </div>

    <!-- 2.8 冷启动 / 增量待整理引导条（解决“安装后不知道需要先让 AI 整理才能搜到”的断层） -->
    <div
      v-if="showPendingOrganizeBanner"
      class="px-5 py-2 border-b border-emerald-500/20 bg-emerald-500/[0.06] dark:bg-emerald-500/[0.09] flex items-center justify-between gap-3 shrink-0"
    >
      <div class="flex items-center gap-2 min-w-0 text-xs text-slate-700 dark:text-slate-200">
        <Sparkles :size="14" class="text-primary shrink-0" />
        <span class="truncate">
          {{ t('kbView.unorganizedPrefix') }}<strong class="text-primary font-semibold">{{ unorganizedSummaryText }}</strong>{{ t('kbView.unorganizedSuffix') }}
        </span>
      </div>
      <div class="flex items-center gap-2 shrink-0">
        <button
          type="button"
          class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[11px] font-medium bg-primary text-white hover:bg-primary/90 transition-colors cursor-pointer shadow-2xs"
          :title="t('kbView.copyOrganizeTip')"
          @click="handleCopyOrganizePrompt"
        >
          <Check v-if="copiedOrganizePrompt" :size="12" />
          <Copy v-else :size="12" />
          <span>{{ copiedOrganizePrompt ? t('kbView.copiedOrganizeBtn') : t('kbView.copyOrganizeBtn') }}</span>
        </button>
        <button
          type="button"
          class="inline-flex items-center gap-1 px-2 py-1 rounded-md text-[11px] font-medium text-slate-600 dark:text-slate-300 hover:bg-black/[0.05] dark:hover:bg-white/[0.08] transition-colors cursor-pointer"
          @click="openAssistantGuide('workbuddy')"
        >
          <span>{{ t('kbView.setupWizardBtn') }}</span>
        </button>
        <button
          type="button"
          class="p-1 rounded text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 cursor-pointer"
          :title="t('kbView.collapseTip')"
          @click="dismissedOrganizeBanner = true"
        >
          <X :size="13" />
        </button>
      </div>
    </div>

    <!-- 3. 中间主要内容区 (左右双栏工作台：模式根据 isInSearchMode 切换) -->
    <div class="flex-1 flex overflow-hidden">
      <!-- ================= 模式 A：搜索结果页面 (Search Results View) ================= -->
      <div v-if="fn.kb.isInSearchMode" class="flex-1 flex flex-col overflow-y-auto p-5 space-y-4">
        <!-- 搜索结果顶部信息栏与【关闭搜索】按钮 -->
        <div class="flex items-center justify-between pb-3 border-b border-[color:var(--nature-line)]">
          <div class="flex items-center space-x-2.5">
            <div class="text-sm font-semibold text-slate-800 dark:text-slate-100 flex items-center gap-2">
              <span>{{ t('kbView.searchResultsTitle') }}</span>
              <span class="text-xs font-mono px-2 py-0.5 rounded-full bg-[var(--nature-accent-wash)] text-primary font-semibold">
                {{ t('kbView.searchResultCount', { count: fn.kb.searchTotal }) }}
              </span>
            </div>
            <span class="text-xs text-slate-400">{{ t('kbView.searchKeywordLabel', { query: fn.kb.searchQuery }) }}</span>
          </div>

          <!-- 关闭搜索结果页面，返回知识库默认页 -->
          <Button
            size="small"
            severity="secondary"
            outlined
            class="!text-xs !py-1 !px-3 flex items-center gap-1.5 font-medium border-[color:var(--nature-line)] hover:border-primary"
            @click="handleCloseSearch"
            :title="t('kbView.closeSearchTip')"
          >
            <X :size="13" />
            <span>{{ t('kbView.closeSearchBtn') }}</span>
          </Button>
        </div>

        <!-- 搜索中加载动画 -->
        <div v-if="fn.kb.isSearching" class="flex-1 flex flex-col items-center justify-center py-20 text-slate-400">
          <Loader2 :size="28" class="animate-spin text-primary mb-2" />
          <p class="text-xs">{{ t('kbView.searchingHint') }}</p>
        </div>

        <!-- 搜索无结果 -->
        <div
          v-else-if="fn.kb.searchResults.length === 0"
          class="flex-1 flex flex-col items-center justify-center py-16 text-slate-400 border border-dashed border-[color:var(--nature-line)] rounded-xl bg-[var(--nature-surface)]"
        >
          <SearchX :size="36" class="opacity-40 mb-2.5 text-slate-400" />
          <div class="text-sm font-semibold text-slate-700 dark:text-slate-300">{{ t('kbView.noResultsTitle', { query: fn.kb.searchQuery }) }}</div>
          <p class="text-xs text-slate-400 mt-1">{{ t('kbView.noResultsDesc') }}</p>
          <Button
            size="small"
            class="!text-xs mt-4 !py-1 !px-3.5 !bg-primary hover:!bg-primary-hover !text-white"
            @click="handleCloseSearch"
          >
            {{ t('kbView.backKbBtn') }}
          </Button>
        </div>

        <!-- 搜索结果分层展示：最相关 Top 3 精选卡片 + 后续精简索引列表 -->
        <div v-else class="space-y-4">
          <!-- 1. 最相关 Top 3 精选卡片 -->
          <div class="space-y-2">
            <div class="flex items-center justify-between text-xs">
              <span class="font-semibold text-slate-700 dark:text-slate-200 flex items-center gap-1.5">
                <Sparkles :size="13" class="text-primary" />
                <span>{{ t('kbView.topRecommended', { count: Math.min(3, fn.kb.searchResults.length) }) }}</span>
              </span>
              <span class="text-[11px] text-slate-400">{{ t('kbView.clickPreviewHint') }}</span>
            </div>

            <div class="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3">
              <div
                v-for="(hit, idx) in fn.kb.searchResults.slice(0, 3)"
                :key="hit.file_hash"
                class="rounded-xl border p-3.5 transition-all cursor-pointer flex flex-col justify-between shadow-2xs gap-2.5"
                :class="fn.kb.selectedSearchResult?.file_hash === hit.file_hash
                  ? 'border-primary bg-[var(--nature-accent-wash)] ring-1 ring-primary/20'
                  : 'border-[color:var(--nature-line)] bg-[var(--nature-surface)] hover:bg-[var(--nature-hover)]'"
                @click="handleSelectSearchHit(hit)"
              >
                <div class="flex items-start gap-3 min-w-0">
                  <!-- 图片/视频缩略图预览 -->
                  <div
                    v-if="isVisualMedia(hit.format)"
                    class="relative w-16 h-16 rounded-lg overflow-hidden shrink-0 border border-[color:var(--nature-line)] bg-slate-100 dark:bg-slate-800"
                  >
                    <img
                      :src="fn.kb.getMediaThumbnailUrl(hit.file_hash)"
                      :alt="hit.title"
                      loading="lazy"
                      class="w-full h-full object-cover"
                    />
                    <span
                      v-if="isVideoFormat(hit.format)"
                      class="absolute bottom-1 right-1 w-5 h-5 rounded-full bg-black/65 text-white flex items-center justify-center"
                    >
                      <Play :size="10" class="ml-0.5" />
                    </span>
                  </div>

                  <div class="min-w-0 flex-1 space-y-1.5">
                    <div class="text-xs font-semibold text-slate-800 dark:text-slate-100 flex items-center gap-1.5 min-w-0">
                      <span class="text-[10px] px-1.5 py-0.5 rounded bg-primary text-white font-bold shrink-0">
                        Top {{ idx + 1 }}
                      </span>
                      <span class="text-[10px] px-1.5 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold shrink-0">
                        {{ formatMediaLabel(hit.format) }}
                      </span>
                      <span class="truncate" :title="hit.title">{{ hit.title }}</span>
                    </div>

                    <!-- 匹配依据 / 摘要片段 -->
                    <p class="text-xs text-slate-600 dark:text-slate-300 line-clamp-3 leading-relaxed whitespace-pre-wrap bg-[var(--nature-surface-muted)] p-2 rounded-lg border border-[color:var(--nature-line)]">
                      {{ hit.snippet || hit.preview }}
                    </p>
                  </div>
                </div>

                <!-- 关键词标签 -->
                <div v-if="hit.matched_hyperedges?.length" class="flex items-center gap-1.5 flex-wrap">
                  <span
                    v-for="edge in hit.matched_hyperedges.slice(0, 4)"
                    :key="edge"
                    class="text-[10px] px-1.5 py-0.5 rounded bg-[var(--nature-surface-muted)] text-slate-500 dark:text-slate-400"
                  >
                    #{{ edge }}
                  </span>
                </div>
              </div>
            </div>
          </div>

          <!-- 2. 其余命中结果：紧凑纯索引列表 -->
          <div v-if="fn.kb.searchResults.length > 3" class="space-y-2 pt-1">
            <div class="text-xs font-semibold text-slate-500 dark:text-slate-400">
              {{ t('kbView.moreResults', { count: fn.kb.searchResults.length - 3 }) }}
            </div>
            <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] divide-y divide-black/[0.04] dark:divide-white/[0.05] overflow-hidden">
              <div
                v-for="(hit, idx) in fn.kb.searchResults.slice(3)"
                :key="hit.file_hash"
                class="px-3.5 py-2.5 flex items-center gap-3 cursor-pointer transition-colors"
                :class="fn.kb.selectedSearchResult?.file_hash === hit.file_hash
                  ? 'bg-[var(--nature-accent-wash)]'
                  : 'hover:bg-[var(--nature-hover)]'"
                @click="handleSelectSearchHit(hit)"
              >
                <span class="text-[11px] font-mono text-slate-400 w-5 shrink-0 text-right">{{ idx + 4 }}</span>
                <span class="text-[10px] px-1.5 py-0.5 rounded bg-[var(--nature-surface-muted)] text-primary font-semibold shrink-0">
                  {{ formatMediaLabel(hit.format) }}
                </span>
                <span class="text-xs font-medium text-slate-800 dark:text-slate-100 truncate max-w-[260px] shrink-0" :title="hit.title">
                  {{ hit.title }}
                </span>
                <span class="text-[11px] text-slate-400 truncate flex-1 min-w-0">
                  {{ (hit.snippet || hit.preview || '').replace(/\s+/g, ' ') }}
                </span>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- ================= 模式 B：全媒体知识库主视图（固定左树 + 右侧卡片网格） ================= -->
      <div
        v-else-if="activeTab === 'kb'"
        class="flex-1 flex min-h-0 overflow-hidden"
      >
        <!-- 真正为空时：引导在外部 AI 助手中安装 LanMesh 插件 -->
        <div
          v-if="fn.kb.allCardsTotal === 0 && nonSkippedCards.length === 0 && fn.kb.activeTopics.length === 0"
          class="flex-1 flex flex-col items-center justify-center p-8 text-center"
        >
          <div class="w-12 h-12 rounded-2xl bg-[var(--nature-accent-wash)] text-primary flex items-center justify-center mb-3">
            <BookOpen :size="24" />
          </div>
          <h3 class="text-sm font-semibold text-slate-800 dark:text-slate-100">{{ t('kbView.emptyKbTitle') }}</h3>
          <p class="mt-1.5 text-xs text-slate-500 dark:text-slate-400 max-w-md leading-relaxed">
            {{ t('kbView.emptyKbDescPrefix') }}<strong>{{ t('aiGuide.tencentWorkbuddy') }}</strong>{{ t('kbView.emptyKbDescMid') }}<strong>DeepSeek Harness</strong>{{ t('kbView.emptyKbDescSuffix') }}
          </p>
          <div class="mt-4 flex items-center gap-2.5 flex-wrap justify-center">
            <Button
              size="small"
              class="!text-xs !py-1.5 !px-4 flex items-center gap-1.5"
              @click="openAssistantGuide('workbuddy')"
            >
              <Sparkles :size="13" />
              <span>{{ t('kbView.viewGuideBtn') }}</span>
            </Button>
            <Button
              size="small"
              severity="secondary"
              outlined
              class="!text-xs !py-1.5 !px-3.5 border-[color:var(--nature-line)] bg-[var(--nature-surface)]"
              @click="switchTab('index')"
            >
              <FileText :size="13" class="mr-1" />
              <span>{{ t('kbView.viewIndexBtn') }}</span>
            </Button>
          </div>
        </div>

        <!-- 有沉淀数据时：固定左侧树状目录（≤3级 + 重点人物）+ 右侧全媒体卡片网格 -->
        <template v-else>
          <!-- 左侧固定树状目录栏 -->
          <aside class="w-56 shrink-0 border-r border-[color:var(--nature-line)] bg-[var(--nature-surface)] overflow-y-auto p-3 space-y-1">
            <!-- 全部沉淀 -->
            <button
              type="button"
              class="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg text-xs transition-all cursor-pointer"
              :class="!fn.kb.currentTopicId && !fn.kb.currentCategory
                ? 'bg-[var(--nature-accent-wash)] text-primary font-semibold'
                : 'text-slate-700 dark:text-slate-200 hover:bg-[var(--nature-hover)]'"
              @click="resetKbTreeSelection"
            >
              <span class="flex items-center gap-1.5 truncate">
                <Layers :size="13" class="shrink-0" />
                <span class="truncate">{{ t('kbView.allCards') }}</span>
              </span>
              <span class="text-[10px] font-mono opacity-70 shrink-0">{{ allKbCardCount }}</span>
            </button>

            <!-- 重点人物快捷入口（有注册人脸时自动出现） -->
            <div v-if="fn.ai.registeredPersons.length > 0" class="pt-2.5 space-y-0.5">
              <div class="px-2.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-slate-400">
                {{ t('kbView.keyPersons') }}
              </div>
              <button
                v-for="p in fn.ai.registeredPersons"
                :key="p.name"
                type="button"
                class="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg text-xs text-slate-600 dark:text-slate-300 hover:bg-[var(--nature-hover)] transition-all cursor-pointer"
                @click="handleSearchPerson(p.name)"
              >
                <span class="flex items-center gap-1.5 truncate">
                  <Users :size="12" class="text-primary shrink-0" />
                  <span class="truncate">{{ p.name }}</span>
                </span>
                <span v-if="p.role" class="text-[10px] text-slate-400 shrink-0 truncate max-w-[60px]">{{ p.role }}</span>
              </button>
            </div>

            <!-- ≤3 级知识目录树 -->
            <div v-if="kbTreeNodes.length > 0" class="pt-2.5 space-y-0.5">
              <div class="px-2.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-slate-400">
                {{ t('kbView.kbDirectory') }}
              </div>
              <template v-for="n1 in kbTreeNodes" :key="n1.key">
                <div class="flex items-center">
                  <button
                    v-if="n1.children.length > 0"
                    type="button"
                    class="w-5 h-6 flex items-center justify-center text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 shrink-0 cursor-pointer"
                    @click.stop="toggleTreeExpand(n1.key)"
                  >
                    <ChevronDown v-if="!collapsedTreeKeys.has(n1.key)" :size="12" />
                    <ChevronRight v-else :size="12" />
                  </button>
                  <span v-else class="w-5 shrink-0"></span>
                  <button
                    type="button"
                    class="flex-1 min-w-0 flex items-center justify-between gap-1.5 px-2 py-1.5 rounded-lg text-xs transition-all cursor-pointer"
                    :class="isTreeNodeActive(n1)
                      ? 'bg-[var(--nature-accent-wash)] text-primary font-semibold'
                      : 'text-slate-700 dark:text-slate-200 hover:bg-[var(--nature-hover)] font-medium'"
                    @click="handleSelectTreeNode(n1)"
                  >
                    <span class="truncate">{{ n1.name }}</span>
                    <span class="text-[10px] font-mono opacity-65 shrink-0">{{ n1.totalCount }}</span>
                  </button>
                </div>

                <!-- 2 级子节点 -->
                <template v-if="n1.children.length > 0 && !collapsedTreeKeys.has(n1.key)">
                  <template v-for="n2 in n1.children" :key="n2.key">
                    <div class="flex items-center pl-4">
                      <button
                        v-if="n2.children.length > 0"
                        type="button"
                        class="w-4 h-6 flex items-center justify-center text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 shrink-0 cursor-pointer"
                        @click.stop="toggleTreeExpand(n2.key)"
                      >
                        <ChevronDown v-if="!collapsedTreeKeys.has(n2.key)" :size="11" />
                        <ChevronRight v-else :size="11" />
                      </button>
                      <span v-else class="w-4 shrink-0"></span>
                      <button
                        type="button"
                        class="flex-1 min-w-0 flex items-center justify-between gap-1.5 px-2 py-1 rounded-lg text-xs transition-all cursor-pointer"
                        :class="isTreeNodeActive(n2)
                          ? 'bg-[var(--nature-accent-wash)] text-primary font-semibold'
                          : 'text-slate-600 dark:text-slate-300 hover:bg-[var(--nature-hover)]'"
                        @click="handleSelectTreeNode(n2)"
                      >
                        <span class="truncate">{{ n2.name }}</span>
                        <span class="text-[10px] font-mono opacity-60 shrink-0">{{ n2.totalCount }}</span>
                      </button>
                    </div>

                    <!-- 3 级子节点（最深至此） -->
                    <template v-if="n2.children.length > 0 && !collapsedTreeKeys.has(n2.key)">
                      <div
                        v-for="n3 in n2.children"
                        :key="n3.key"
                        class="flex items-center pl-9"
                      >
                        <button
                          type="button"
                          class="flex-1 min-w-0 flex items-center justify-between gap-1.5 px-2 py-1 rounded-lg text-[11px] transition-all cursor-pointer"
                          :class="isTreeNodeActive(n3)
                            ? 'bg-[var(--nature-accent-wash)] text-primary font-semibold'
                            : 'text-slate-500 dark:text-slate-400 hover:bg-[var(--nature-hover)]'"
                          @click="handleSelectTreeNode(n3)"
                        >
                          <span class="truncate">{{ n3.name }}</span>
                          <span class="text-[10px] font-mono opacity-60 shrink-0">{{ n3.totalCount }}</span>
                        </button>
                      </div>
                    </template>
                  </template>
                </template>
              </template>
            </div>
          </aside>

          <!-- 右侧全媒体卡片网格区 -->
          <div
            ref="cardsScrollRef"
            class="flex-1 min-w-0 overflow-y-auto p-4 flex flex-col"
            @scroll="handleCardsScroll"
          >
            <!-- 首次加载中 -->
            <div
              v-if="fn.kb.isLoadingCards && displayedKbCards.length === 0"
              class="flex-1 flex flex-col items-center justify-center py-16 text-slate-400"
            >
              <Loader2 :size="24" class="animate-spin text-primary mb-2" />
              <div class="text-xs">{{ t('kbView.loadingMoreCards') }}</div>
            </div>

            <!-- 当前筛选下无卡片 -->
            <div
              v-else-if="displayedKbCards.length === 0"
              class="flex-1 flex flex-col items-center justify-center py-16 text-slate-400 border border-dashed border-[color:var(--nature-line)] rounded-xl bg-[var(--nature-surface)]"
            >
              <BookOpen :size="32" class="opacity-40 mb-2" />
              <div class="text-xs font-medium text-slate-600 dark:text-slate-300">{{ t('kbView.emptyFolderCards') }}</div>
              <button
                v-if="fn.kb.mediaFilter !== 'all' || fn.kb.currentTopicId || fn.kb.currentCategory"
                type="button"
                class="mt-2.5 text-xs text-primary hover:underline cursor-pointer"
                @click="resetKbFilters"
              >
                {{ t('kbView.viewAllCardsBtn') }}
              </button>
            </div>

            <!-- 全媒体知识沉淀卡片网格 -->
            <template v-else>
              <div class="grid grid-cols-1 xl:grid-cols-2 gap-3">
              <div
                v-for="card in displayedKbCards"
                :key="card.file_hash"
                class="rounded-xl border p-3.5 transition-all cursor-pointer flex flex-col justify-between gap-2.5 shadow-2xs"
                :class="fn.kb.selectedDocument?.file_hash === card.file_hash
                  ? 'border-primary bg-[var(--nature-accent-wash)] ring-1 ring-primary/20'
                  : 'border-[color:var(--nature-line)] bg-[var(--nature-surface)] hover:bg-[var(--nature-hover)]'"
                @click="handleSelectCard(card)"
              >
                <div class="flex items-start gap-3 min-w-0">
                  <!-- 图片/视频缩略图 -->
                  <div
                    v-if="isVisualMedia(card.format)"
                    class="relative w-20 h-20 rounded-xl overflow-hidden shrink-0 border border-[color:var(--nature-line)] bg-slate-100 dark:bg-slate-800"
                  >
                    <img
                      :src="fn.kb.getMediaThumbnailUrl(card.file_hash)"
                      :alt="card.title"
                      loading="lazy"
                      class="w-full h-full object-cover"
                    />
                    <span
                      v-if="isVideoFormat(card.format)"
                      class="absolute bottom-1 right-1 px-1.5 py-0.5 rounded-md bg-black/70 text-white text-[10px] inline-flex items-center gap-0.5"
                    >
                      <Play :size="9" />
                      <span>{{ t('kbView.videoTag') }}</span>
                    </span>
                  </div>

                  <div class="min-w-0 flex-1 space-y-1.5">
                    <div class="flex items-center gap-1.5 min-w-0">
                      <span class="text-[10px] px-1.5 py-0.5 rounded bg-[var(--nature-accent-wash)] text-primary font-semibold shrink-0">
                        {{ formatMediaLabel(card.format) }}
                      </span>
                      <span class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate" :title="card.title">
                        {{ card.title }}
                      </span>
                    </div>

                    <p class="text-xs text-slate-600 dark:text-slate-300 line-clamp-2 leading-relaxed">
                      {{ card.executive_summary }}
                    </p>
                  </div>
                </div>

                <!-- 实体标签与分类 -->
                <div v-if="card.entities?.length || card.triage_intent" class="flex items-center justify-between gap-2 flex-wrap pt-1 border-t border-black/[0.04] dark:border-white/[0.05]">
                  <div class="flex items-center gap-1.5 flex-wrap min-w-0">
                    <span
                      v-for="ent in (card.entities || []).slice(0, 5)"
                      :key="ent"
                      class="text-[10px] px-1.5 py-0.5 rounded bg-[var(--nature-surface-muted)] text-slate-500 dark:text-slate-400"
                    >
                      #{{ ent }}
                    </span>
                  </div>
                  <span v-if="card.triage_intent" class="text-[10px] text-primary/80 font-medium shrink-0">
                    {{ card.triage_intent }}
                  </span>
                </div>
              </div>
              </div>

              <!-- 触底加载哨兵与状态栏 -->
              <div
                ref="cardsLoadMoreSentinelRef"
                class="pt-4 pb-2 flex items-center justify-center text-xs text-slate-400 shrink-0"
              >
                <span v-if="fn.kb.isLoadingMoreCards" class="inline-flex items-center gap-1.5 text-primary">
                  <Loader2 :size="14" class="animate-spin" />
                  <span>{{ t('kbView.loadingMoreCards') }}</span>
                </span>
                <button
                  v-else-if="fn.kb.cardsHasMore"
                  type="button"
                  class="px-3.5 py-1.5 rounded-lg border border-[color:var(--nature-line)] bg-[var(--nature-surface)] hover:bg-[var(--nature-hover)] text-slate-600 dark:text-slate-300 text-xs transition-colors cursor-pointer"
                  @click="fn.kb.loadMoreCards()"
                >
                  {{ t('kbView.loadMoreCardsBtn', { loaded: displayedKbCards.length, total: fn.kb.cardsTotal || displayedKbCards.length }) }}
                </button>
                <span v-else-if="displayedKbCards.length > 0" class="text-[11px] text-slate-400">
                  {{ t('kbView.allCardsLoaded', { total: fn.kb.cardsTotal || displayedKbCards.length }) }}
                </span>
              </div>
            </template>
          </div>
        </template>
      </div>

      <!-- ================= 模式 C：文件索引视图（统计看板为主 + 紧凑最近文件列表） ================= -->
      <div v-else class="flex-1 flex flex-col overflow-y-auto p-5 space-y-4">
        <!-- 索引进行中时的紧凑进度条 -->
        <div
          v-if="isKbIndexing"
          class="rounded-xl border border-primary/30 bg-[var(--nature-accent-wash)] px-4 py-3 shrink-0 space-y-2"
        >
          <div class="flex items-center justify-between text-xs">
            <div class="flex items-center gap-2 min-w-0">
              <Loader2 :size="15" class="animate-spin text-primary shrink-0" />
              <span class="font-semibold text-slate-800 dark:text-slate-100 shrink-0">{{ t('kbView.indexingBannerTitle') }}</span>
              <span class="text-[11px] text-slate-500 dark:text-slate-400 truncate">
                {{ currentReadingFileName || t('kbView.parsingDocFallback') }}
              </span>
            </div>
            <span class="font-mono text-primary font-semibold shrink-0 ml-2">
              {{ indexingCompleted }} / {{ indexingTotal }} ({{ indexingPercent }}%)
            </span>
          </div>
          <div class="w-full bg-slate-200/80 dark:bg-slate-700/60 rounded-full h-1.5 overflow-hidden">
            <div
              class="bg-primary h-full rounded-full transition-all duration-300 ease-out"
              :style="{ width: `${indexingPercent}%` }"
            ></div>
          </div>
        </div>

        <!-- A. 索引核心统计卡片看板 -->
        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3 shrink-0">
          <!-- 统计卡片 1: 已索引文档 -->
          <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 flex flex-col justify-between shadow-2xs">
            <div class="flex items-center justify-between text-slate-500 dark:text-slate-400">
              <span class="text-xs font-medium">{{ t('kbView.indexedDocsCardTitle') }}</span>
              <FileText :size="15" class="text-primary" />
            </div>
            <div class="mt-2.5 flex items-baseline gap-1">
              <span class="text-2xl font-bold font-mono text-slate-800 dark:text-slate-100">{{ fn.kb.stats?.total_documents || 0 }}</span>
              <span class="text-xs text-slate-400">{{ t('kbView.docUnit') }}</span>
            </div>
            <p class="text-[11px] text-slate-400 mt-1">{{ isKbIndexing ? t('kbView.indexingContinuous') : t('kbView.instantSearchReady') }}</p>
          </div>

          <!-- 统计卡片 2: 提取正文字数 -->
          <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 flex flex-col justify-between shadow-2xs">
            <div class="flex items-center justify-between text-slate-500 dark:text-slate-400">
              <span class="text-xs font-medium">{{ t('kbView.extractedCharsTitle') }}</span>
              <BookOpen :size="15" class="text-primary" />
            </div>
            <div class="mt-2.5 flex items-baseline gap-1">
              <span class="text-2xl font-bold font-mono text-slate-800 dark:text-slate-100">{{ Math.round((fn.kb.stats?.total_chars || 0) / 10000 * 10) / 10 }}</span>
              <span class="text-xs text-slate-400">{{ t('kbView.tenThousandCharsUnit') }}</span>
            </div>
            <p class="text-[11px] text-slate-400 mt-1">{{ t('kbView.fullTextIndexReadyDesc') }}</p>
          </div>

          <!-- 统计卡片 3: 索引就绪状态 -->
          <div class="rounded-xl border border-[color:var(--nature-line)] bg-[var(--nature-surface)] p-4 flex flex-col justify-between shadow-2xs">
            <div class="flex items-center justify-between text-slate-500 dark:text-slate-400">
              <span class="text-xs font-medium">{{ isKbIndexing ? t('kbView.indexBuildingTitle') : t('kbView.fullTextStatusTitle') }}</span>
              <Sparkles :size="15" class="text-primary" />
            </div>
            <div class="mt-2.5 flex items-baseline gap-1">
              <span class="text-2xl font-bold font-mono text-slate-800 dark:text-slate-100">{{ isKbIndexing ? indexingPercent : (fn.kb.stats?.indexed_percentage ? Math.round(fn.kb.stats.indexed_percentage * 100) : 100) }}</span>
              <span class="text-xs text-slate-400">%</span>
            </div>
            <p class="text-[11px] text-slate-400 mt-1">{{ isKbIndexing ? t('kbView.indexWaitHint') : t('kbView.indexReadyHint') }}</p>
          </div>
        </div>

        <!-- B. 紧凑的最近索引文件列表（单一 table + colgroup 保证 100% 列对齐） -->
        <div class="flex flex-col shrink-0">
          <div class="flex items-center justify-between mb-2">
            <div class="flex items-center gap-2">
              <h3 class="text-xs font-semibold text-slate-500 dark:text-slate-400 flex items-center gap-1.5">
                <FileText :size="14" class="text-primary" />
                <span>{{ t('kbView.recentDocsTitle') }}</span>
              </h3>
              <span class="text-[11px] px-2 py-0.5 rounded-full bg-[var(--nature-surface-muted)] text-slate-500 font-mono">
                {{ t('kbView.docCountLabel', { count: allDocuments.length }) }}
              </span>
            </div>

            <span class="text-[11px] text-slate-400">{{ t('kbView.clickRowPreviewHint') }}</span>
          </div>

          <!-- 无文档时的占位提示 -->
          <div
            v-if="allDocuments.length === 0 && !isKbIndexing"
            class="flex flex-col items-center justify-center text-slate-400 py-8 border border-dashed border-[color:var(--nature-line)] rounded-xl bg-[var(--nature-surface)]"
          >
            <FileText :size="28" class="opacity-40 mb-2" />
            <p class="text-xs">{{ t('kbView.noIndexedDocsHint') }}</p>
          </div>

          <!-- 紧凑单一表格视图（固定最大高度，避免喧宾夺主；表头 sticky 吸顶，表头表体严格对齐） -->
          <div
            v-else
            class="nature-file-table max-h-[340px] flex flex-col rounded-xl border border-[color:var(--nature-line)] overflow-hidden select-none shadow-2xs bg-[var(--nature-surface)]"
          >
            <div
              class="flex-1 min-h-0 overflow-auto select-none bg-[var(--nature-surface)]"
              ref="scrollContainerRef"
              @mouseenter="handleMouseEnterList"
              @mouseleave="handleMouseLeaveList"
              @wheel="handleUserScroll"
              @scroll="handleContainerScroll"
            >
              <table class="w-full min-w-[580px] table-fixed border-collapse text-left">
                <colgroup>
                  <col style="width: 44%" />
                  <col style="width: 12%" />
                  <col style="width: 15%" />
                  <col style="width: 16%" />
                  <col style="width: 13%" />
                </colgroup>
                <thead class="sticky top-0 z-10 bg-[var(--nature-surface-muted)] border-b border-black/[0.04] dark:border-white/[0.06]">
                  <tr class="text-xs font-semibold text-slate-500 dark:text-slate-400">
                    <th class="px-3 py-2">{{ t('kbView.colDocName') }}</th>
                    <th class="px-3 py-2">{{ t('kbView.colFormat') }}</th>
                    <th class="px-3 py-2">{{ t('kbView.colCharCount') }}</th>
                    <th class="px-3 py-2">{{ t('kbView.colTime') }}</th>
                    <th class="px-3 py-2 text-right whitespace-nowrap">{{ t('kbView.colStatus') }}</th>
                  </tr>
                </thead>

                <!-- 表格体 -->
                <tbody class="divide-y divide-black/[0.03] dark:divide-white/[0.04] text-[13px]">
                <!-- 1. 正在索引阶段的置顶动态行：显示当前正在阅读的文件 -->
                <tr
                  v-if="isKbIndexing && currentReadingFileName"
                  class="nature-directory-row nature-directory-row-selected font-medium"
                >
                  <td class="px-3 py-2">
                    <div class="flex items-center space-x-2.5 min-w-0">
                      <div class="w-8 h-8 rounded-lg flex items-center justify-center shrink-0 bg-primary/15 text-primary">
                        <Loader2 :size="18" class="animate-spin" />
                      </div>
                      <span class="min-w-0 truncate font-semibold text-primary" :title="currentReadingFileName">
                        {{ currentReadingFileName }}
                      </span>
                    </div>
                  </td>
                  <td class="whitespace-nowrap px-3 py-2 text-xs uppercase font-mono text-primary font-bold">
                    {{ t('kbView.readingStatus') }}
                  </td>
                  <td class="whitespace-nowrap px-3 py-2 text-xs tabular-nums text-slate-500 dark:text-slate-400">
                    {{ t('kbView.analyzingStatus') }}
                  </td>
                  <td class="whitespace-nowrap px-3 py-2 text-xs tabular-nums text-slate-500 dark:text-slate-400">
                    {{ t('kbView.justNow') }}
                  </td>
                  <td class="whitespace-nowrap px-3 py-2 text-right">
                    <span class="inline-flex items-center gap-1 text-[11px] px-2.5 py-0.5 rounded-full bg-primary text-white font-medium shadow-2xs whitespace-nowrap shrink-0">
                      {{ t('kbView.readingBadge') }}
                    </span>
                  </td>
                </tr>

                <!-- 虚拟列表上填充占位 -->
                <tr v-if="topSpacerHeight > 0" :style="{ height: `${topSpacerHeight}px` }">
                  <td colspan="5" class="p-0 border-0"></td>
                </tr>

                <!-- 2. 虚拟渲染的文档行 (最新阅读在最上，每行 100% 贴合 NatureFileTable 规范) -->
                <tr
                  v-for="doc in visibleDocuments"
                  :key="doc.file_hash"
                  class="nature-directory-row group cursor-pointer"
                  :class="{ 'nature-directory-row-selected': fn.kb.selectedDocument?.file_hash === doc.file_hash }"
                  @click="handleSelectDoc(doc)"
                >
                  <!-- 名称 + 格式图标 (尺寸规范 :size="26", 图标容器 w-8 h-8 rounded-lg) -->
                  <td class="px-3 py-2 font-medium text-slate-800 dark:text-slate-100">
                    <div class="flex items-center space-x-2.5 min-w-0">
                      <div class="w-8 h-8 rounded-lg flex items-center justify-center shrink-0">
                        <!-- Word 文档图标 -->
                        <NatureWordIcon
                          v-if="isWordDoc(doc.format)"
                          :name="doc.title"
                          :size="26"
                        />
                        <!-- Excel 表格图标 -->
                        <NatureExcelIcon
                          v-else-if="isExcelDoc(doc.format)"
                          :name="doc.title"
                          :size="26"
                        />
                        <!-- PDF 图标 -->
                        <NaturePdfIcon
                          v-else-if="doc.format?.toLowerCase() === 'pdf'"
                          :name="doc.title"
                          :size="26"
                        />
                        <!-- PPT 图标 -->
                        <NaturePptIcon
                          v-else-if="isPptDoc(doc.format)"
                          :name="doc.title"
                          :size="26"
                        />
                        <!-- 代码与配置源码图标 -->
                        <NatureCodeIcon
                          v-else-if="isCodeDoc(doc.format)"
                          :name="doc.title"
                          :size="26"
                        />
                        <!-- 默认文本图标 -->
                        <NatureDefaultFileIcon
                          v-else
                          :name="doc.title"
                          :size="26"
                        />
                      </div>
                      <span class="min-w-0 truncate" :title="doc.title">
                        {{ doc.title }}
                      </span>
                    </div>
                  </td>

                  <!-- 格式 (与 NatureFileTable 一样直接显示纯净文字，无突兀灰框) -->
                  <td class="truncate px-3 py-2 text-xs uppercase font-mono text-slate-500 dark:text-slate-400" :title="doc.format">
                    {{ doc.format || 'DOC' }}
                  </td>

                  <!-- 字数 (大小对等列) -->
                  <td class="whitespace-nowrap px-3 py-2 text-xs tabular-nums text-slate-500 dark:text-slate-400">
                    {{ doc.char_count ? t('kbView.charCountExact', { count: doc.char_count.toLocaleString() }) : (doc.preview?.length ? t('kbView.charCountApprox', { count: doc.preview.length }) : '—') }}
                  </td>

                  <!-- 收录时间 -->
                  <td class="whitespace-nowrap px-3 py-2 text-xs tabular-nums text-slate-500 dark:text-slate-400">
                    {{ doc.time_label || t('kbView.indexedStatus') }}
                  </td>

                  <!-- 状态 -->
                  <td class="whitespace-nowrap px-3 py-2 text-right">
                    <span class="text-[11px] text-primary font-medium whitespace-nowrap shrink-0">
                      {{ t('kbView.indexedBadge') }}
                    </span>
                  </td>
                </tr>

                <!-- 虚拟列表下填充占位 -->
                <tr v-if="bottomSpacerHeight > 0" :style="{ height: `${bottomSpacerHeight}px` }">
                  <td colspan="5" class="p-0 border-0"></td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </div>

      <!-- 右侧：选中单篇文档的实时排版 Markdown 预览抽屉 (融入主题规范) -->
      <div class="w-96 border-l border-[color:var(--nature-line)] bg-[var(--nature-surface)] flex flex-col shrink-0 overflow-hidden">
        <div class="h-11 px-4 border-b border-[color:var(--nature-line)] flex items-center justify-between text-xs font-semibold text-slate-700 dark:text-slate-200 shrink-0 bg-[var(--nature-surface-muted)]">
          <span class="flex items-center gap-1.5">
            <Eye :size="13" class="text-primary" />
            {{ isVisualMedia(fn.kb.selectedDocument?.format) ? t('kbView.mediaDetailPreview') : t('kbView.docBodyPreview') }}
          </span>
          <div class="flex items-center gap-2">
            <button
              v-if="selectedFilePath"
              type="button"
              class="inline-flex items-center gap-1 text-[11px] font-medium text-primary hover:underline cursor-pointer"
              :title="t('kbView.locateOrigTip')"
              @click="fn.kb.revealItemPath(selectedFilePath)"
            >
              <FolderOpen :size="12" />
              <span>{{ t('kbView.locateOrigBtn') }}</span>
            </button>
            <span v-if="fn.kb.selectedDocument" class="text-[10px] font-mono text-slate-400 uppercase">
              {{ formatMediaLabel(fn.kb.selectedDocument.format) }}
            </span>
          </div>
        </div>

        <div v-if="fn.kb.selectedDocument" class="flex-1 overflow-y-auto p-4 space-y-3.5 text-xs leading-relaxed">
          <div class="font-bold text-slate-800 dark:text-slate-100 text-sm break-all">
            {{ fn.kb.selectedDocument.title }}
          </div>
          <div class="text-[10px] text-slate-400 pb-2 border-b border-[color:var(--nature-line)] flex items-center justify-between gap-2">
            <span v-if="selectedFilePath" class="truncate font-mono" :title="selectedFilePath">{{ selectedFilePath }}</span>
            <span v-else>{{ t('kbView.charCountLabel', { count: fn.kb.selectedDocument.char_count || fn.kb.selectedDocument.markdown_content?.length || 0 }) }}</span>
            <span class="shrink-0">{{ t('kbView.typeLabel', { type: formatMediaLabel(fn.kb.selectedDocument.format) }) }}</span>
          </div>

          <!-- 备选素材所属代表卡快捷跳转条 -->
          <div
            v-if="fn.kb.selectedDocument.burst_primary_hash && fn.kb.selectedDocument.burst_primary_title"
            class="flex items-center justify-between gap-2 px-3 py-2 rounded-lg border border-[color:var(--nature-line)] bg-[var(--nature-surface-muted)] text-[11px]"
          >
            <span class="text-slate-500 dark:text-slate-400 shrink-0">{{ t('kbView.burstPrimaryLabel') }}：</span>
            <button
              type="button"
              class="min-w-0 flex-1 text-left font-medium text-primary hover:underline truncate cursor-pointer"
              :title="t('kbView.jumpToPrimaryTip')"
              @click="handleSelectBurstPrimary(fn.kb.selectedDocument.burst_primary_hash!)"
            >
              {{ fn.kb.selectedDocument.burst_primary_title }}
            </button>
          </div>

          <!-- 图片/视频缩略图直观预览（图片点击全屏看原图，视频点击调用内置播放器播放） -->
          <div
            v-if="isVisualMedia(fn.kb.selectedDocument.format)"
            class="group relative rounded-xl overflow-hidden border border-[color:var(--nature-line)] bg-slate-100 dark:bg-slate-900/60 cursor-pointer"
            @click="handleOpenSelectedMedia"
          >
            <img
              :src="fn.kb.getMediaThumbnailUrl(fn.kb.selectedDocument.file_hash)"
              :alt="fn.kb.selectedDocument.title"
              class="w-full max-h-52 object-contain bg-black/5 dark:bg-black/30 transition-transform duration-200 group-hover:scale-[1.02]"
            />
            <!-- 视频播放浮层 -->
            <div
              v-if="isVideoFormat(fn.kb.selectedDocument.format)"
              class="absolute inset-0 bg-black/25 group-hover:bg-black/40 transition-colors flex items-center justify-center"
            >
              <span class="px-3.5 py-1.5 rounded-full bg-black/75 text-white text-xs font-medium inline-flex items-center gap-1.5 shadow-md">
                <Play :size="13" />
                <span>{{ isLaunchingVideo ? t('kbView.launchingPlayer') : t('kbView.playOrigVideo') }}</span>
              </span>
            </div>
            <!-- 图片看大图浮层 -->
            <div
              v-else
              class="absolute inset-0 bg-black/0 group-hover:bg-black/25 transition-colors flex items-end justify-end p-2"
            >
              <span class="px-2.5 py-1 rounded-lg bg-black/70 text-white text-[11px] font-medium opacity-90 group-hover:opacity-100 inline-flex items-center gap-1 shadow">
                <Eye :size="11" />
                <span>{{ t('kbView.clickViewOrigImg') }}</span>
              </span>
            </div>
          </div>

          <!-- 🌟 AI 智能认知卡片 (权威提炼、核心结论与实体超边) -->
          <div
            v-if="fn.kb.selectedCard && fn.kb.selectedCard.file_hash === fn.kb.selectedDocument.file_hash"
            class="rounded-xl p-3.5 border border-primary/25 bg-[var(--nature-accent-wash)] space-y-2.5 shadow-2xs"
          >
            <div class="flex items-center justify-between">
              <span class="inline-flex items-center gap-1.5 text-xs font-bold text-primary">
                <Sparkles :size="13" />
                {{ t('kbView.cardSectionTitle') }}
              </span>
              <span
                v-if="fn.kb.selectedCard.triage_intent"
                class="text-[10px] px-2 py-0.5 rounded-full bg-primary/15 text-primary font-medium"
              >
                {{ fn.kb.selectedCard.triage_intent }}
              </span>
            </div>

            <!-- 宏观提要 -->
            <div class="text-[11px] text-slate-700 dark:text-slate-200 leading-relaxed font-medium bg-white/70 dark:bg-slate-800/70 p-2.5 rounded-lg border border-primary/10">
              {{ fn.kb.selectedCard.executive_summary }}
            </div>

            <!-- 核心要点 -->
            <div v-if="fn.kb.selectedCard.key_takeaways?.length" class="space-y-1">
              <div class="text-[10px] font-bold text-slate-500 uppercase tracking-wider">{{ t('kbView.keyPointsTitle') }}</div>
              <ul class="space-y-1 pl-1">
                <li
                  v-for="(point, idx) in fn.kb.selectedCard.key_takeaways"
                  :key="idx"
                  class="text-[11px] text-slate-600 dark:text-slate-300 flex items-start gap-1.5 leading-snug"
                >
                  <span class="text-primary font-bold">•</span>
                  <span>{{ point }}</span>
                </li>
              </ul>
            </div>

            <!-- 知识实体 -->
            <div v-if="fn.kb.selectedCard.entities?.length" class="flex flex-wrap gap-1 pt-1">
              <span
                v-for="ent in fn.kb.selectedCard.entities"
                :key="ent"
                class="text-[10px] px-1.5 py-0.5 rounded-md bg-white/80 dark:bg-slate-700/60 text-slate-600 dark:text-slate-300 border border-slate-200 dark:border-slate-600"
              >
                #{{ ent }}
              </span>
            </div>

            <!-- 模型标牌 -->
            <div class="text-[10px] text-slate-400 flex items-center justify-between pt-1 border-t border-primary/10">
              <span>{{ t('kbView.synthesizedBy') }}</span>
              <span class="font-mono">{{ fn.kb.selectedCard.model_used || t('kbView.assistantFallback') }}</span>
            </div>
          </div>

          <!-- 正文预览标题 -->
          <div class="text-[11px] font-semibold text-slate-500 dark:text-slate-400 flex items-center gap-1.5 pt-1">
            <FileText :size="12" />
            <span>{{ t('kbView.rawExcerptTitle') }}</span>
          </div>

          <div class="text-slate-600 dark:text-slate-300 font-sans whitespace-pre-wrap select-text leading-relaxed">
            {{ fn.kb.selectedDocument.markdown_content }}
          </div>
        </div>

        <div v-else class="flex-1 flex flex-col items-center justify-center text-slate-400 p-6 text-center">
          <BookOpen :size="28" class="opacity-40 mb-2 text-slate-400" />
          <p class="text-xs">{{ t('kbView.selectDocHint') }}</p>
        </div>
      </div>
    </div>

    <!-- 图片全屏原图灯箱预览 -->
    <Teleport to="body">
      <div
        v-if="lightboxVisible"
        class="fixed inset-0 z-[1350] bg-black/85 backdrop-blur-xs flex flex-col select-none"
        style="background-color: rgba(0, 0, 0, 0.88);"
        @click.self="closeLightbox"
      >
        <div class="shrink-0 flex items-center justify-between gap-3 px-5 py-3 text-white/90 bg-black/40">
          <div class="min-w-0 flex-1 truncate text-sm font-medium" :title="lightboxTitle">
            {{ lightboxTitle }}
          </div>
          <div class="flex items-center gap-2 shrink-0">
            <button
              v-if="lightboxFilePath"
              type="button"
              class="px-3 py-1.5 rounded-lg bg-white/10 hover:bg-white/20 text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer transition-colors"
              @click="fn.kb.revealItemPath(lightboxFilePath)"
            >
              <FolderOpen :size="13" />
              <span>{{ t('kbView.locateOrigBtn') }}</span>
            </button>
            <button
              type="button"
              class="w-8 h-8 rounded-lg bg-white/10 hover:bg-white/20 flex items-center justify-center cursor-pointer transition-colors"
              :title="t('kbView.closePreviewTip')"
              @click="closeLightbox"
            >
              <X :size="16" />
            </button>
          </div>
        </div>
        <div class="flex-1 min-h-0 flex items-center justify-center p-6 overflow-auto" @click.self="closeLightbox">
          <img
            :src="lightboxImageUrl"
            :alt="lightboxTitle"
            class="max-w-full max-h-full object-contain rounded-lg shadow-2xl"
          />
        </div>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { ref, onMounted, onUnmounted, watch, computed } from "vue";
import Button from "primevue/button";
import {
  Brain,
  Sparkles,
  RefreshCw,
  FileText,
  Eye,
  BookOpen,
  ArrowLeft,
  FolderGit2,
  Search,
  X,
  SearchX,
  Loader2,
  Image as ImageIcon,
  Film,
  Layers,
  Play,
  FolderOpen,
  Users,
  ChevronDown,
  ChevronRight,
  Copy,
  Check,
} from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { KbTimelineItemDto, KbDocumentCard, KbSearchResultItem } from "../../../../core/types";
import { useNatureI18n } from "../i18n";
import NatureWordIcon from "../icons/NatureWordIcon.vue";
import NatureExcelIcon from "../icons/NatureExcelIcon.vue";
import NaturePdfIcon from "../icons/NaturePdfIcon.vue";
import NaturePptIcon from "../icons/NaturePptIcon.vue";
import NatureCodeIcon from "../icons/NatureCodeIcon.vue";
import NatureDefaultFileIcon from "../icons/NatureDefaultFileIcon.vue";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const emit = defineEmits<{
  (e: "backToShares"): void;
  (e: "openSettings", tab?: "general" | "shortcuts" | "plugins" | "accounts" | "appearance" | "ai"): void;
}>();

// 是否正处于知识库索引任务中
const isKbIndexing = computed(() => {
  return props.fn.tasks?.kbIndexingTask?.status === "running";
});

// 当前正在阅读的文件名
const currentReadingFileName = computed(() => {
  if (!isKbIndexing.value) return "";
  const title = props.fn.tasks?.kbIndexingTask?.title || "";
  // 过滤掉类似 "正在解析文档: ", "知识库建库中: " 等前缀，提取纯文件名
  return title.replace(/^(正在解析文档[:：]\s*|正在索引(文件)?[:：]\s*|正在构建知识库[:：]\s*|知识库(建库中|构建中|索引中)[:：]\s*)/, "");
});

// 索引进度统计
const indexingCompleted = computed(() => props.fn.tasks?.kbIndexingTask?.completed || 0);
const indexingTotal = computed(() => props.fn.tasks?.kbIndexingTask?.total || 1);
const indexingPercent = computed(() => {
  const comp = indexingCompleted.value;
  const tot = indexingTotal.value;
  if (!tot || tot <= 0) return 0;
  return Math.min(100, Math.round((comp / tot) * 100));
});

// 页面内部菜单切换：知识库（默认） / 文件索引
const activeTab = ref<"kb" | "index">("kb");
const dismissedOrganizeBanner = ref(false);
const copiedOrganizePrompt = ref(false);

const unorganizedDocs = computed(() => props.fn.kb.stats?.unorganized_docs || 0);
const unorganizedImages = computed(() => props.fn.kb.stats?.unorganized_images || 0);
const unorganizedVideos = computed(() => props.fn.kb.stats?.unorganized_videos || 0);
const totalUnorganized = computed(
  () => unorganizedDocs.value + unorganizedImages.value + unorganizedVideos.value
);

const showPendingOrganizeBanner = computed(() => {
  return (
    !dismissedOrganizeBanner.value &&
    !props.fn.kb.isInSearchMode &&
    !isKbIndexing.value &&
    totalUnorganized.value > 0
  );
});

const unorganizedSummaryText = computed(() => {
  const parts: string[] = [];
  if (unorganizedDocs.value > 0) parts.push(t("kbView.unorgDocsCount", { count: unorganizedDocs.value }));
  if (unorganizedImages.value > 0) parts.push(t("kbView.unorgImagesCount", { count: unorganizedImages.value }));
  if (unorganizedVideos.value > 0) parts.push(t("kbView.unorgVideosCount", { count: unorganizedVideos.value }));
  return parts.join("、");
});

async function handleCopyOrganizePrompt() {
  const promptText =
    unorganizedDocs.value > 0 && unorganizedImages.value === 0 && unorganizedVideos.value === 0
      ? t("kbView.organizePromptDocs")
      : t("kbView.organizePromptAll");
  try {
    await navigator.clipboard.writeText(promptText);
    copiedOrganizePrompt.value = true;
    window.setTimeout(() => {
      copiedOrganizePrompt.value = false;
    }, 2800);
  } catch (_) {}
}

function switchTab(tab: "kb" | "index") {
  activeTab.value = tab;
  if (props.fn.kb.isInSearchMode) {
    props.fn.kb.clearSearch();
    localInputQuery.value = "";
  }
}

function openAssistantGuide(tab: "workbuddy" | "dsh" = "workbuddy") {
  void props.fn.ai.requestOpenGuide(tab);
}

// 搜索栏逻辑
const searchInputRef = ref<HTMLInputElement | null>(null);
const localInputQuery = ref(props.fn.kb.searchQuery || "");

watch(
  () => props.fn.kb.searchQuery,
  (val) => {
    localInputQuery.value = val;
  }
);

// 索引期间自动关闭搜索模式，专心展示文档收录全景
watch(isKbIndexing, (val) => {
  if (val && props.fn.kb.isInSearchMode) {
    handleCloseSearch();
  }
});

function handleBackToShares() {
  props.fn.kb.closeHall();
  emit("backToShares");
}

function triggerSearch() {
  if (isKbIndexing.value) return;
  const q = localInputQuery.value.trim();
  if (!q) {
    props.fn.kb.clearSearch();
    return;
  }
  props.fn.kb.executeSearch(q);
}

function clearInput() {
  localInputQuery.value = "";
  if (props.fn.kb.isInSearchMode) {
    props.fn.kb.clearSearch();
  }
}

function handleCloseSearch() {
  localInputQuery.value = "";
  props.fn.kb.clearSearch();
}

function handleSelectDoc(doc: KbTimelineItemDto) {
  props.fn.kb.loadAndSelectDocument(doc);
  props.fn.kb.loadCardForDocument(doc.file_hash);
}

function handleSelectSearchHit(hit: KbSearchResultItem) {
  props.fn.kb.selectSearchResult(hit);
  props.fn.kb.loadCardForDocument(hit.file_hash);
}

function handleSelectCard(card: KbDocumentCard) {
  props.fn.kb.selectedCard = card;
  props.fn.kb.loadAndSelectDocument({
    file_hash: card.file_hash,
    title: card.title,
    format: card.format || "doc",
    preview: card.executive_summary,
    file_path: card.file_path,
  });
}

function resetKbFilters() {
  props.fn.kb.selectTopic(null);
  props.fn.kb.selectCategory(null);
  props.fn.kb.setMediaFilter("all");
}

function resetKbTreeSelection() {
  props.fn.kb.selectTopic(null);
  props.fn.kb.selectCategory(null);
}

function handleSearchPerson(name: string) {
  localInputQuery.value = name;
  props.fn.kb.executeSearch(name);
}

interface KbTreeNode {
  key: string;
  name: string;
  kind: "topic" | "category";
  topicId?: string;
  category?: string;
  totalCount: number;
  children: KbTreeNode[];
}

const collapsedTreeKeys = ref<Set<string>>(new Set());

function toggleTreeExpand(key: string) {
  const next = new Set(collapsedTreeKeys.value);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  collapsedTreeKeys.value = next;
}

function isTreeNodeActive(node: KbTreeNode): boolean {
  if (node.kind === "topic") return props.fn.kb.currentTopicId === node.topicId;
  return props.fn.kb.currentCategory === node.category;
}

function handleSelectTreeNode(node: KbTreeNode) {
  if (node.kind === "topic" && node.topicId) {
    props.fn.kb.selectTopic(node.topicId);
  } else if (node.kind === "category" && node.category) {
    props.fn.kb.selectCategory(node.category);
  }
}

// 构建左侧固定 ≤3 级目录树（已有显式 parent_topic_id 时按真实层级渲染；未整树时自动按 category → topic 呈 2 级树）
const kbTreeNodes = computed<KbTreeNode[]>(() => {
  const all = props.fn.kb.topics || [];
  if (all.length === 0) return [];

  const hasExplicitTree = all.some((t) => !!t.parent_topic_id);
  if (hasExplicitTree) {
    const childrenOf = (pid: string | null) =>
      all.filter((t) => (t.parent_topic_id || null) === pid);

    const roots: KbTreeNode[] = [];
    for (const r1 of childrenOf(null)) {
      const n2List: KbTreeNode[] = childrenOf(r1.topic_id).map((r2) => {
        const n3List: KbTreeNode[] = childrenOf(r2.topic_id).map((r3) => ({
          key: `t:${r3.topic_id}`,
          name: r3.name,
          kind: "topic",
          topicId: r3.topic_id,
          totalCount: r3.doc_count,
          children: [],
        }));
        const n2Total = r2.doc_count + n3List.reduce((sum, x) => sum + x.totalCount, 0);
        return {
          key: `t:${r2.topic_id}`,
          name: r2.name,
          kind: "topic",
          topicId: r2.topic_id,
          totalCount: n2Total,
          children: n3List,
        };
      });
      const r1Total = r1.doc_count + n2List.reduce((sum, x) => sum + x.totalCount, 0);
      if (r1Total === 0 && n2List.length === 0) continue;
      roots.push({
        key: `t:${r1.topic_id}`,
        name: r1.name,
        kind: "topic",
        topicId: r1.topic_id,
        totalCount: r1Total,
        children: n2List,
      });
    }
    return roots;
  }

  // 默认自动按 category (1级) → topic (2级) 分组
  const byCat = new Map<string, KbTreeNode[]>();
  for (const topicItem of all) {
    if (topicItem.doc_count <= 0) continue;
    const cat = (topicItem.category || "").trim() || t("stores.kb.uncategorized");
    if (!byCat.has(cat)) byCat.set(cat, []);
    byCat.get(cat)!.push({
      key: `t:${topicItem.topic_id}`,
      name: topicItem.name,
      kind: "topic",
      topicId: topicItem.topic_id,
      totalCount: topicItem.doc_count,
      children: [],
    });
  }
  return Array.from(byCat.entries()).map(([cat, children]) => ({
    key: `c:${cat}`,
    name: cat,
    kind: "category",
    category: cat,
    totalCount: children.reduce((sum, x) => sum + x.totalCount, 0),
    children,
  }));
});

const mediaFilterOptions = computed(() => [
  { label: t("kbView.filterAll"), value: "all" as const, icon: Layers },
  { label: t("kbView.filterDoc"), value: "doc" as const, icon: FileText },
  { label: t("kbView.filterImage"), value: "image" as const, icon: ImageIcon },
  { label: t("kbView.filterVideo"), value: "video" as const, icon: Film },
]);

function isImageFormat(fmt?: string): boolean {
  const f = (fmt || "").toLowerCase();
  return f === "image" || ["jpg", "jpeg", "png", "webp", "heic", "gif", "bmp"].includes(f);
}

function isVideoFormat(fmt?: string): boolean {
  const f = (fmt || "").toLowerCase();
  return f === "video" || ["mp4", "mov", "mkv", "avi", "webm", "m4v"].includes(f);
}

function isVisualMedia(fmt?: string): boolean {
  return isImageFormat(fmt) || isVideoFormat(fmt);
}

function formatMediaLabel(fmt?: string): string {
  if (isImageFormat(fmt)) return t("kbView.mediaTypeImage");
  if (isVideoFormat(fmt)) return t("kbView.mediaTypeVideo");
  const f = (fmt || "").trim().toUpperCase();
  return f || t("kbView.mediaTypeDoc");
}

function handleSelectBurstPrimary(fileHash: string) {
  if (!fileHash) return;
  void props.fn.kb.loadAndSelectDocument(fileHash);
  void props.fn.kb.loadCardForDocument(fileHash);
}

// 过滤掉 skipped 噪音卡片，仅展示真正沉淀下来的知识卡片
const nonSkippedCards = computed<KbDocumentCard[]>(() =>
  props.fn.kb.cards.filter((c) => c.reading_level !== "skipped")
);

const allKbCardCount = computed<number>(() =>
  props.fn.kb.allCardsTotal > 0 ? props.fn.kb.allCardsTotal : nonSkippedCards.value.length
);

// 后端已按当前选中目录与媒体类型完成过滤与分页，前端直接展示已加载卡片
const displayedKbCards = computed<KbDocumentCard[]>(() => nonSkippedCards.value);

// 卡片列表触底加载（IntersectionObserver + 滚动兜底）
const cardsScrollRef = ref<HTMLDivElement | null>(null);
const cardsLoadMoreSentinelRef = ref<HTMLDivElement | null>(null);
let cardsObserver: IntersectionObserver | null = null;

function setupCardsObserver() {
  if (cardsObserver) {
    cardsObserver.disconnect();
    cardsObserver = null;
  }
  const root = cardsScrollRef.value;
  const sentinel = cardsLoadMoreSentinelRef.value;
  if (!root || !sentinel || typeof IntersectionObserver === "undefined") return;

  cardsObserver = new IntersectionObserver(
    (entries) => {
      if (entries.some((e) => e.isIntersecting) && props.fn.kb.cardsHasMore) {
        void props.fn.kb.loadMoreCards();
      }
    },
    { root, rootMargin: "240px" }
  );
  cardsObserver.observe(sentinel);
}

function handleCardsScroll(e: Event) {
  const el = e.target as HTMLElement | null;
  if (!el || !props.fn.kb.cardsHasMore || props.fn.kb.isLoadingMoreCards || props.fn.kb.isLoadingCards) {
    return;
  }
  if (el.scrollTop + el.clientHeight >= el.scrollHeight - 240) {
    void props.fn.kb.loadMoreCards();
  }
}

watch(
  [cardsScrollRef, cardsLoadMoreSentinelRef],
  () => {
    setupCardsObserver();
  },
  { flush: "post" }
);

watch(
  () => [props.fn.kb.currentTopicId, props.fn.kb.currentCategory, props.fn.kb.mediaFilter],
  () => {
    if (cardsScrollRef.value) {
      cardsScrollRef.value.scrollTop = 0;
    }
  }
);

const selectedFilePath = computed(() => {
  const docPath = props.fn.kb.selectedDocument?.file_path;
  if (docPath) return docPath;
  if (
    props.fn.kb.selectedCard &&
    props.fn.kb.selectedCard.file_hash === props.fn.kb.selectedDocument?.file_hash
  ) {
    return props.fn.kb.selectedCard.file_path || "";
  }
  return "";
});

// ==================== 原图全屏灯箱 & 内置视频播放器 ====================
const lightboxVisible = ref(false);
const lightboxImageUrl = ref("");
const lightboxTitle = ref("");
const lightboxFilePath = ref("");
const isLaunchingVideo = ref(false);

function closeLightbox() {
  lightboxVisible.value = false;
}

function handleLightboxKeydown(e: KeyboardEvent) {
  if (e.key === "Escape" && lightboxVisible.value) {
    closeLightbox();
  }
}

async function handleOpenSelectedMedia() {
  const doc = props.fn.kb.selectedDocument;
  if (!doc) return;
  if (isVideoFormat(doc.format)) {
    if (isLaunchingVideo.value) return;
    isLaunchingVideo.value = true;
    try {
      await props.fn.kb.playVideoAsset(doc.file_hash, doc.title, selectedFilePath.value || undefined);
    } finally {
      setTimeout(() => {
        isLaunchingVideo.value = false;
      }, 800);
    }
    return;
  }
  if (isImageFormat(doc.format)) {
    lightboxImageUrl.value = props.fn.kb.getMediaStreamUrl(doc.file_hash);
    lightboxTitle.value = doc.title;
    lightboxFilePath.value = selectedFilePath.value || "";
    lightboxVisible.value = true;
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleLightboxKeydown);
});

onUnmounted(() => {
  if (cardsObserver) {
    cardsObserver.disconnect();
    cardsObserver = null;
  }
  window.removeEventListener("keydown", handleLightboxKeydown);
});

// 格式图标辅助判断
function isWordDoc(fmt?: string): boolean {
  const f = (fmt || "").toLowerCase();
  return f === "docx" || f === "doc";
}

function isExcelDoc(fmt?: string): boolean {
  const f = (fmt || "").toLowerCase();
  return f === "xlsx" || f === "xls" || f === "csv";
}

function isPptDoc(fmt?: string): boolean {
  const f = (fmt || "").toLowerCase();
  return f === "pptx" || f === "ppt";
}

function isCodeDoc(fmt?: string): boolean {
  const f = (fmt || "").toLowerCase();
  return ["ts", "js", "vue", "py", "rs", "json", "html", "css", "yaml", "yml", "sql"].includes(f);
}

// ==================== 虚拟列表与最新文件置顶插入（倒序流）逻辑 ====================
const scrollContainerRef = ref<HTMLDivElement | null>(null);
const scrollTop = ref(0);
const isHoveringList = ref(false);
const isUserScrolling = ref(false);
let userScrollTimer: number | null = null;

const ROW_HEIGHT = 44; // 每行固定高度
const VIEWPORT_HEIGHT = 600; // 视口基准高度（动态适配容器实际高度）

// 响应式本地文档列表（始终严格保持时间倒序：最新索引的文件在最顶部）
const liveTimelineDocs = ref<KbTimelineItemDto[]>([]);

// 监听外部 recentTimeline，保证最新项在最前面（时间倒序排列）
watch(
  () => props.fn.kb.recentTimeline,
  (incoming) => {
    if (!incoming || incoming.length === 0) return;
    const map = new Map<string, KbTimelineItemDto>();
    // 先将已有条目存入 map
    for (const item of liveTimelineDocs.value) {
      map.set(item.title, item);
    }
    // 后端返回的真实数据覆盖或追加
    for (const item of incoming) {
      map.set(item.title, item);
    }
    // 强制按时间戳严格倒序排序：最新完成的永远在第 0 位（最顶部）
    const sorted = Array.from(map.values()).sort((a, b) => (b.timestamp || 0) - (a.timestamp || 0));
    liveTimelineDocs.value = sorted.slice(0, 300);
  },
  { immediate: true, deep: true }
);

// 监听当前正在阅读的文件名，当它阅读完成切换到下一个文件时，瞬间将刚刚完成的文件置顶插入到列表最上方
watch(
  () => currentReadingFileName.value,
  (newFile, oldFile) => {
    if (oldFile && oldFile.trim() && oldFile !== newFile) {
      const ext = oldFile.includes(".") ? oldFile.split(".").pop() || "doc" : "doc";
      // 检查当前列表是否已经有了该文件
      const existingIdx = liveTimelineDocs.value.findIndex((d) => d.title === oldFile);
      const newItem: KbTimelineItemDto = {
        file_hash: existingIdx >= 0 ? liveTimelineDocs.value[existingIdx].file_hash : "live_" + Date.now(),
        title: oldFile,
        format: ext.toLowerCase(),
        preview: t("kbView.indexedDonePreview"),
        time_label: t("kbView.justNow"),
        timestamp: Date.now(),
        char_count: existingIdx >= 0 ? liveTimelineDocs.value[existingIdx].char_count : 0,
      };

      if (existingIdx >= 0) {
        liveTimelineDocs.value.splice(existingIdx, 1);
      }
      // 🌟 核心：新索引完成的文件，直接 unshift 插入在列表最顶部！
      liveTimelineDocs.value.unshift(newItem);

      // 若未在手动滚动历史，保持视口在最顶部，形成自顶向下的推送视觉
      if (!isUserScrolling.value && scrollContainerRef.value && scrollContainerRef.value.scrollTop > 0) {
        scrollContainerRef.value.scrollTo({ top: 0, behavior: "smooth" });
      }
    }
  }
);

// 所有已索引文档列表
const allDocuments = computed(() => {
  return liveTimelineDocs.value;
});

// 计算可见区域切片 (虚拟列表)
const startIndex = computed(() => {
  return Math.max(0, Math.floor(scrollTop.value / ROW_HEIGHT) - 2);
});

const endIndex = computed(() => {
  const currentHeight = scrollContainerRef.value?.clientHeight || VIEWPORT_HEIGHT;
  const count = Math.ceil(currentHeight / ROW_HEIGHT) + 6;
  return Math.min(allDocuments.value.length, startIndex.value + count);
});

const visibleDocuments = computed(() => {
  return allDocuments.value.slice(startIndex.value, endIndex.value);
});

const topSpacerHeight = computed(() => {
  return startIndex.value * ROW_HEIGHT;
});

const bottomSpacerHeight = computed(() => {
  return Math.max(0, (allDocuments.value.length - endIndex.value) * ROW_HEIGHT);
});

function handleContainerScroll(e: Event) {
  const target = e.target as HTMLElement;
  if (target) {
    scrollTop.value = target.scrollTop;
  }
}

function handleUserScroll() {
  isUserScrolling.value = true;
  if (userScrollTimer) {
    clearTimeout(userScrollTimer);
  }
  // 用户手动停止滚动 3.5 秒后，若处于索引状态，平滑回滚至顶部以持续观察最新阅读流
  userScrollTimer = window.setTimeout(() => {
    isUserScrolling.value = false;
    if (isKbIndexing.value && scrollContainerRef.value && !isHoveringList.value) {
      scrollContainerRef.value.scrollTo({ top: 0, behavior: "smooth" });
    }
  }, 3500);
}

function handleMouseEnterList() {
  isHoveringList.value = true;
}

function handleMouseLeaveList() {
  isHoveringList.value = false;
  // 鼠标移出后，若在索引中且不在手动滚动状态，保持在顶部
  if (isKbIndexing.value && !isUserScrolling.value && scrollContainerRef.value) {
    if (scrollContainerRef.value.scrollTop > 0) {
      scrollContainerRef.value.scrollTo({ top: 0, behavior: "smooth" });
    }
  }
}

// 监听任务完成进度，当索引产生增量时灵敏刷新列表
let lastRefreshTime = 0;
let refreshDebounceTimer: number | null = null;
watch(
  () => props.fn.tasks?.kbIndexingTask?.completed,
  (newVal, oldVal) => {
    if (isKbIndexing.value && newVal !== undefined && newVal !== oldVal) {
      const now = Date.now();
      // 在大规模批量建库索引中，节流至少 5 秒才请求一次全库概况，杜绝高频重入请求阻塞后端网络与 SQLite
      if (now - lastRefreshTime > 5000) {
        lastRefreshTime = now;
        if (refreshDebounceTimer) clearTimeout(refreshDebounceTimer);
        refreshDebounceTimer = window.setTimeout(async () => {
          await props.fn.kb.loadOverview(true);
        }, 1000);
      }
    }
  }
);

// 监听任务完成状态：当建库索引构建完毕时，立即拉取最新概况与图谱
watch(
  () => props.fn.tasks?.kbIndexingTask?.status,
  async (newStatus, oldStatus) => {
    if (newStatus === "completed" && oldStatus === "running") {
      await props.fn.kb.loadOverview(true);
    }
  }
);

onMounted(async () => {
  // 缓存优先秒开（有缓存立即展示并关闭 loading，后台静默刷新最新数据；无缓存则 loading 完成后生成缓存）
  await props.fn.kb.loadOverview(false);
  if (!props.fn.kb.selectedDocument && props.fn.kb.recentTimeline?.length) {
    props.fn.kb.loadAndSelectDocument(props.fn.kb.recentTimeline[0]);
    props.fn.kb.loadCardForDocument(props.fn.kb.recentTimeline[0].file_hash);
  }
});

onUnmounted(() => {
  if (userScrollTimer) clearTimeout(userScrollTimer);
  if (refreshDebounceTimer) clearTimeout(refreshDebounceTimer);
});
</script>

<style scoped>
@keyframes docSlideDown {
  from {
    opacity: 0;
    transform: translateY(-10px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}

.nature-directory-row {
  animation: docSlideDown 0.25s cubic-bezier(0.16, 1, 0.3, 1) backwards;
}
</style>
