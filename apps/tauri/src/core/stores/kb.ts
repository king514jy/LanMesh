import { defineStore } from "pinia";
import { ref, computed } from "vue";
import { t } from "../i18n";
import type {
  KbOverviewDto,
  KbDocumentDto,
  KbTopicDto,
  KbSearchResultItem,
  KbDocumentCard,
  AgenticKbStatus,
} from "../types";
import { ApiService } from "../services/api";
import { WsService } from "../services/ws";
import { useAiStore } from "./ai";

export const useKbStore = defineStore("kb", () => {
  const overview = ref<KbOverviewDto | null>(null);
  const currentTopicId = ref<string | null>(null);
  const currentCategory = ref<string | null>(null);
  const topicDocuments = ref<KbDocumentDto[]>([]);
  const selectedDocument = ref<KbDocumentDto | null>(null);
  const isLoading = ref(false);
  const isRefreshing = ref(false);
  const isRefining = ref(false);
  const isHallOpen = ref(false);

  // Agentic 智能精读与知识卡片状态
  const cards = ref<KbDocumentCard[]>([]);
  const cardsTotal = ref<number>(0);
  const allCardsTotal = ref<number>(0);
  const cardsHasMore = ref<boolean>(false);
  const isLoadingCards = ref<boolean>(false);
  const isLoadingMoreCards = ref<boolean>(false);
  const CARDS_PAGE_SIZE = 60;
  let cardsRequestSeq = 0;

  const selectedCard = ref<KbDocumentCard | null>(null);
  const isCardModalOpen = ref(false);
  const agenticStatus = ref<AgenticKbStatus | null>(null);
  const isAiReadingEnabled = ref<boolean>(false);
  const isTogglingAiReading = ref<boolean>(false);

  // 搜索相关状态 (知识库作为主搜索入口)
  const searchQuery = ref<string>("");
  const mediaFilter = ref<"all" | "doc" | "image" | "video">("all");
  const isSearching = ref<boolean>(false);
  const searchResults = ref<KbSearchResultItem[]>([]);
  const searchTotal = ref<number>(0);
  const searchIntent = ref<any>(null);
  const isInSearchMode = ref<boolean>(false);
  const selectedSearchResult = ref<KbSearchResultItem | null>(null);

  const digest = computed(() => overview.value?.digest ?? null);
  const topics = computed(() => overview.value?.topics ?? []);
  const activeTopics = computed(() => (overview.value?.topics ?? []).filter((t) => t.doc_count > 0));
  const recentTimeline = computed(() => overview.value?.recent_timeline ?? []);
  const topEntities = computed(() => overview.value?.top_entities ?? []);
  const stats = computed(() => overview.value?.stats ?? null);

  const currentTopic = computed<KbTopicDto | null>(() => {
    if (!currentTopicId.value || !overview.value) return null;
    return overview.value.topics.find((t) => t.topic_id === currentTopicId.value) ?? null;
  });

  const KB_OVERVIEW_CACHE_KEY = "lanmesh_kb_overview_cache_v1";
  let inflightOverviewPromise: Promise<void> | null = null;

  function readCachedOverview(): KbOverviewDto | null {
    try {
      const raw = localStorage.getItem(KB_OVERVIEW_CACHE_KEY);
      if (!raw) return null;
      const parsed = JSON.parse(raw) as KbOverviewDto;
      if (parsed && parsed.stats) {
        return parsed;
      }
    } catch (_) {}
    return null;
  }

  function writeCachedOverview(data: KbOverviewDto) {
    try {
      localStorage.setItem(KB_OVERVIEW_CACHE_KEY, JSON.stringify(data));
    } catch (_) {}
  }

  async function loadOverview(force = false) {
    // 1. 优先尝试读取本地基础缓存：有缓存立刻渲染并关闭 loading，再后台静默拉取最新数据刷新页面
    if (!overview.value) {
      const cached = readCachedOverview();
      if (cached) {
        overview.value = cached;
        isLoading.value = false;
      }
    }

    // 若已有正在进行中的拉取任务，直接复用，避免 openHall 与 onMounted 重复请求
    if (inflightOverviewPromise) {
      return inflightOverviewPromise;
    }

    const hasCache = overview.value !== null;
    if (hasCache && !force) {
      // 有缓存时：不显示全屏 loading，静默后台刷新一次并在拉完后平滑更新视图
      isLoading.value = false;
      isRefreshing.value = true;
    } else if (!hasCache) {
      // 无缓存时：展示 loading，等加载完毕写入缓存并刷新页面
      isLoading.value = true;
    } else {
      isRefreshing.value = true;
    }

    inflightOverviewPromise = (async () => {
      try {
        const [data] = await Promise.all([
          ApiService.fetchKbOverview(),
          loadCards(true),
        ]);
        if (data) {
          overview.value = data;
          writeCachedOverview(data);
        }
      } finally {
        isLoading.value = false;
        isRefreshing.value = false;
        inflightOverviewPromise = null;
      }
    })();

    return inflightOverviewPromise;
  }

  async function selectTopic(topicId: string | null) {
    currentTopicId.value = topicId;
    currentCategory.value = null;
    if (!topicId) {
      topicDocuments.value = [];
      await loadCards(true);
      return;
    }
    try {
      const [docs] = await Promise.all([
        ApiService.fetchKbTopicDocuments(topicId),
        loadCards(true),
      ]);
      topicDocuments.value = docs;
    } catch (_) {}
  }

  async function selectCategory(category: string | null) {
    currentTopicId.value = null;
    currentCategory.value = category;
    if (!category) {
      topicDocuments.value = [];
      await loadCards(true);
      return;
    }
    // 汇总该大类下所有子主题的文档哈希
    const matchingTopics = topics.value.filter((tItem) => (tItem.category || t("stores.kb.uncategorized")) === category);
    try {
      const [lists] = await Promise.all([
        Promise.all(matchingTopics.map((t) => ApiService.fetchKbTopicDocuments(t.topic_id))),
        loadCards(true),
      ]);
      const seen = new Set<string>();
      const merged: KbDocumentDto[] = [];
      for (const list of lists) {
        for (const d of list) {
          if (!seen.has(d.file_hash)) {
            seen.add(d.file_hash);
            merged.push(d);
          }
        }
      }
      topicDocuments.value = merged;
    } catch (_) {}
  }

  async function refreshOverview() {
    isRefreshing.value = true;
    try {
      const [data] = await Promise.all([
        ApiService.refreshKbOverview(),
        loadCards(true),
      ]);
      if (data) {
        overview.value = data;
        writeCachedOverview(data);
        if (currentTopicId.value) {
          const docs = await ApiService.fetchKbTopicDocuments(currentTopicId.value);
          topicDocuments.value = docs;
        } else if (currentCategory.value) {
          const matchingTopics = topics.value.filter((tItem) => (tItem.category || t("stores.kb.uncategorized")) === currentCategory.value);
          const lists = await Promise.all(matchingTopics.map((t) => ApiService.fetchKbTopicDocuments(t.topic_id)));
          const seen = new Set<string>();
          const merged: KbDocumentDto[] = [];
          for (const list of lists) {
            for (const d of list) {
              if (!seen.has(d.file_hash)) {
                seen.add(d.file_hash);
                merged.push(d);
              }
            }
          }
          topicDocuments.value = merged;
        }
      }
    } finally {
      isRefreshing.value = false;
    }
  }

  async function refineOverview() {
    isRefining.value = true;
    try {
      const data = await ApiService.refineKbOverview();
      if (data) {
        overview.value = data;
      }
      return data;
    } finally {
      isRefining.value = false;
    }
  }

  function selectDocument(doc: KbDocumentDto | null) {
    selectedDocument.value = doc;
  }

  async function executeSearch(query: string, filterOverride?: "all" | "doc" | "image" | "video") {
    const q = query.trim();
    if (!q) {
      clearSearch();
      return;
    }
    if (filterOverride) {
      mediaFilter.value = filterOverride;
    }
    searchQuery.value = q;
    isSearching.value = true;
    isInSearchMode.value = true;
    selectedDocument.value = null;
    selectedSearchResult.value = null;
    try {
      const res = await ApiService.searchKb(q, 30, undefined, mediaFilter.value);
      if (res) {
        searchResults.value = res.hits;
        searchTotal.value = res.total;
        searchIntent.value = res.intent;
        if (res.hits.length > 0) {
          await selectSearchResult(res.hits[0]);
        }
      } else {
        searchResults.value = [];
        searchTotal.value = 0;
        searchIntent.value = null;
      }
    } finally {
      isSearching.value = false;
    }
  }

  function setMediaFilter(next: "all" | "doc" | "image" | "video") {
    mediaFilter.value = next;
    if (isInSearchMode.value && searchQuery.value.trim()) {
      executeSearch(searchQuery.value, next);
    } else {
      void loadCards(true);
    }
  }

  function getMediaThumbnailUrl(fileHash: string): string {
    return ApiService.getFileThumbnailUrl(fileHash);
  }

  function getMediaStreamUrl(fileHash: string): string {
    return ApiService.getFileStreamUrlByHash(fileHash);
  }

  async function playVideoAsset(fileHash: string, title: string, filePath?: string): Promise<boolean> {
    if (!fileHash) return false;
    return await ApiService.launchPlayer({
      url: getMediaStreamUrl(fileHash),
      title,
      file_path: filePath || undefined,
    });
  }

  async function revealItemPath(filePath: string): Promise<boolean> {
    if (!filePath) return false;
    return await ApiService.revealItem(filePath);
  }

  // 监听来自外部助手（WorkBuddy / HTML 结果画廊 / 托管插件）的唤起事件。
  // 仅主窗口响应（避免快传小窗误触发）；教程一律走独立教程窗口，不再触碰主窗口。
  WsService.on("OpenInApp", async (payload: { file_hash?: string; mode?: string; file_path?: string }) => {
    const isTauri = typeof window !== "undefined" && Boolean((window as any).__TAURI_INTERNALS__);
    let mainWin: any = null;
    if (isTauri) {
      try {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        const win = getCurrentWindow();
        if (win.label !== "main") {
          return;
        }
        mainWin = win;
      } catch (_) {}
    }

    if (payload?.mode === "workbuddy_guide") {
      void useAiStore().requestOpenGuide("workbuddy", payload?.file_hash?.trim() || "wb-plugins");
      return;
    }

    // 其它模式（文件预览 / 知识卡片）仍需要把主窗口带到前台
    if (mainWin) {
      try {
        await mainWin.unminimize();
        await mainWin.show();
        await mainWin.setFocus();
      } catch (_) {}
    }

    const hash = payload?.file_hash?.trim();
    if (!hash) return;

    isHallOpen.value = true;
    isInSearchMode.value = false;
    await loadOverview(false);
    await loadAndSelectDocument(hash);
    await loadCardForDocument(hash);
  });

  // 监听后端知识库实时变更事件（MCP 写入卡片/整理/目录树归并、后台文档解析完成），自动防抖刷新视图
  let kbUpdateDebounceTimer: number | null = null;
  let pendingKbRefresh = false;
  const triggerDebouncedKbRefresh = () => {
    if (kbUpdateDebounceTimer !== null) {
      window.clearTimeout(kbUpdateDebounceTimer);
    }
    kbUpdateDebounceTimer = window.setTimeout(async () => {
      kbUpdateDebounceTimer = null;
      if (overview.value === null && !isHallOpen.value) {
        return;
      }
      if (isRefreshing.value) {
        pendingKbRefresh = true;
        return;
      }
      await refreshOverview();
      if (pendingKbRefresh) {
        pendingKbRefresh = false;
        triggerDebouncedKbRefresh();
      }
    }, 400);
  };
  WsService.on("KbUpdated", () => {
    triggerDebouncedKbRefresh();
  });

  async function selectSearchResult(hit: KbSearchResultItem) {
    selectedSearchResult.value = hit;
    selectedDocument.value = {
      file_hash: hit.file_hash,
      title: hit.title,
      format: hit.format,
      markdown_content: hit.snippet || hit.preview || t("stores.kb.loadingContent"),
      preview: hit.preview,
      word_count: 0,
      char_count: 0,
      extracted_at: Date.now(),
    };
    try {
      const fullDoc = await ApiService.fetchKbDocumentByHash(hit.file_hash);
      if (fullDoc && selectedSearchResult.value?.file_hash === hit.file_hash) {
        selectedDocument.value = fullDoc;
      }
    } catch (_) {}
  }

  function clearSearch() {
    searchQuery.value = "";
    searchResults.value = [];
    searchTotal.value = 0;
    searchIntent.value = null;
    isInSearchMode.value = false;
    selectedSearchResult.value = null;
    if (topicDocuments.value.length > 0) {
      selectedDocument.value = topicDocuments.value[0];
    } else {
      selectedDocument.value = null;
    }
  }

  async function loadAndSelectDocument(docOrHash: string | any) {
    if (typeof docOrHash === "string") {
      try {
        const full = await ApiService.fetchKbDocumentByHash(docOrHash);
        if (full) {
          selectedDocument.value = full;
        }
      } catch (_) {}
      return;
    }

    const doc = docOrHash;
    selectedDocument.value = {
      file_hash: doc.file_hash,
      title: doc.title,
      format: doc.format,
      markdown_content: doc.markdown_content || doc.preview || t("stores.kb.loadingContent"),
      preview: doc.preview || "",
      word_count: doc.word_count || 0,
      char_count: doc.char_count || 0,
      extracted_at: doc.extracted_at || doc.timestamp || Date.now(),
    };

    try {
      const full = await ApiService.fetchKbDocumentByHash(doc.file_hash);
      if (full && selectedDocument.value?.file_hash === doc.file_hash) {
        selectedDocument.value = full;
      }
    } catch (_) {}
  }

  function openHall() {
    isHallOpen.value = true;
    loadOverview(false);
  }

  function closeHall() {
    isHallOpen.value = false;
    clearSearch();
  }

  function getCurrentTopicIdsFilter(): string[] {
    if (currentTopicId.value) {
      return [currentTopicId.value];
    }
    if (currentCategory.value) {
      return topics.value
        .filter((tItem) => (tItem.category || t("stores.kb.uncategorized")) === currentCategory.value)
        .map((tItem) => tItem.topic_id);
    }
    return [];
  }

  async function loadCards(reset = true) {
    const seq = ++cardsRequestSeq;
    const topicIds = getCurrentTopicIdsFilter();
    const offset = reset ? 0 : cards.value.length;

    if (reset) {
      isLoadingCards.value = true;
      isLoadingMoreCards.value = false;
    } else {
      if (isLoadingCards.value || isLoadingMoreCards.value || !cardsHasMore.value) {
        return;
      }
      isLoadingMoreCards.value = true;
    }

    try {
      const page = await ApiService.fetchKbCards({
        limit: CARDS_PAGE_SIZE,
        offset,
        topicIds,
        mediaType: mediaFilter.value,
      });
      if (seq !== cardsRequestSeq) return;

      if (reset) {
        cards.value = page.items;
      } else {
        const seen = new Set(cards.value.map((c) => c.file_hash));
        const nextItems = page.items.filter((c) => !seen.has(c.file_hash));
        cards.value = [...cards.value, ...nextItems];
      }
      cardsTotal.value = page.total;
      allCardsTotal.value = page.all_total;
      cardsHasMore.value = page.has_more;
    } catch (_) {
    } finally {
      if (seq === cardsRequestSeq) {
        isLoadingCards.value = false;
        isLoadingMoreCards.value = false;
      }
    }
  }

  async function loadMoreCards() {
    if (isLoadingCards.value || isLoadingMoreCards.value || !cardsHasMore.value) {
      return;
    }
    await loadCards(false);
  }

  async function loadCardForDocument(fileHash: string) {
    try {
      const card = await ApiService.fetchKbCardByHash(fileHash);
      if (card) {
        selectedCard.value = card;
        isCardModalOpen.value = true;
      }
      return card;
    } catch (_) {
      return null;
    }
  }

  function openCardModal(card: KbDocumentCard) {
    selectedCard.value = card;
    isCardModalOpen.value = true;
  }

  function closeCardModal() {
    isCardModalOpen.value = false;
    selectedCard.value = null;
  }

  async function pollAgenticStatus() {
    try {
      const status = await ApiService.fetchAgenticKbStatus();
      if (status) {
        agenticStatus.value = status;
        if (!isTogglingAiReading.value) {
          isAiReadingEnabled.value = status.is_enabled;
        }
      }
    } catch (_) {}
  }

  async function triggerAgentic() {
    return await ApiService.triggerAgenticKb();
  }

  async function toggleAiReading(enabled?: boolean) {
    const nextVal = enabled !== undefined ? enabled : !isAiReadingEnabled.value;
    isTogglingAiReading.value = true;
    isAiReadingEnabled.value = nextVal;
    try {
      const updated = await ApiService.toggleAgenticKb(nextVal);
      if (updated) {
        agenticStatus.value = updated;
        isAiReadingEnabled.value = updated.is_enabled;
      }
    } finally {
      isTogglingAiReading.value = false;
    }
  }

  return {
    overview,
    isHallOpen,
    openHall,
    closeHall,
    cards,
    cardsTotal,
    allCardsTotal,
    cardsHasMore,
    isLoadingCards,
    isLoadingMoreCards,
    selectedCard,
    isCardModalOpen,
    openCardModal,
    closeCardModal,
    agenticStatus,
    isAiReadingEnabled,
    isTogglingAiReading,
    toggleAiReading,
    loadCards,
    loadMoreCards,
    loadCardForDocument,
    pollAgenticStatus,
    triggerAgentic,
    searchQuery,
    mediaFilter,
    setMediaFilter,
    getMediaThumbnailUrl,
    getMediaStreamUrl,
    playVideoAsset,
    revealItemPath,
    isSearching,
    searchResults,
    searchTotal,
    searchIntent,
    isInSearchMode,
    selectedSearchResult,
    executeSearch,
    selectSearchResult,
    clearSearch,
    currentTopicId,
    currentCategory,
    currentTopic,
    topicDocuments,
    selectedDocument,
    isLoading,
    isRefreshing,
    isRefining,
    digest,
    topics,
    activeTopics,
    recentTimeline,
    topEntities,
    stats,
    loadOverview,
    selectTopic,
    selectCategory,
    refreshOverview,
    refineOverview,
    selectDocument,
    loadAndSelectDocument,
  };
});
