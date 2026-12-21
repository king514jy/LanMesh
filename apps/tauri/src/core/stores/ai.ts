import { defineStore } from "pinia";
import { ref, computed } from "vue";
import { ApiService } from "../services/api";
import { t } from "../i18n";
import type {
  AiProviderConfig,
  AiSlotBinding,
  AiModelItem,
  AiProviderTestRequest,
  AiProviderTestResponse,
  SystemHardwareInfo,
  AiModelDeployResponse,
} from "../types";

export const useAiStore = defineStore("ai", () => {
  const isLoading = ref<boolean>(false);
  const providers = ref<AiProviderConfig[]>([]);
  const slots = ref<AiSlotBinding[]>([]);
  const hardwareInfo = ref<SystemHardwareInfo | null>(null);

  // 本地 Ollama 状态
  const ollamaUrl = ref<string>("http://127.0.0.1:11434");
  const ollamaEnabled = ref<boolean>(true);
  const ollamaTesting = ref<boolean>(false);
  const ollamaTestSuccess = ref<boolean | null>(null);
  const ollamaTestMsg = ref<string | null>(null);
  const ollamaModels = ref<string[]>([]);
  const ollamaTags = ref<string[]>(["文本", "视觉"]);

  // 业务槽位绑定状态（默认空就是空，不预置任何虚假模型名）
  const transProviderId = ref<string>("");
  const transModel = ref<string>("");

  const docProviderId = ref<string>("");
  const docModel = ref<string>("");

  const visionProviderId = ref<string>("");
  const visionModel = ref<string>("");

  const musicNerProviderId = ref<string>("");
  const musicNerModel = ref<string>("");

  // 截图识字 (OCR) 槽位：默认选用内置极速引擎
  const ocrProviderId = ref<string>("provider_embedded_ocr");
  const ocrModel = ref<string>("builtin-paddle-ocr");

  // 全局 AI 任务调度并发控制 (默认 1 最安全保底)
  const maxConcurrency = ref<number>(1);
  const recommendedConcurrency = ref<number>(1);

  // 外部 AI 助手 (WorkBuddy) 插件连接状态
  const workbuddyStatus = ref<{
    installed: boolean;
    config_dir: string;
    mcp_configured: boolean;
    skills_installed: boolean;
    mcp_endpoint_url: string;
    recommended_mcp_json: string;
  } | null>(null);
  const workbuddyInstalling = ref<boolean>(false);
  const workbuddyMsg = ref<string | null>(null);

  // 人脸标记（重点人物库）状态
  const faceEngineReady = ref<boolean>(false);
  const faceModelsDir = ref<string>("");
  const faceLoading = ref<boolean>(false);
  const faceModelStatus = ref<{
    ready: boolean;
    state: "idle" | "downloading" | "extracting" | "ready" | "failed";
    progress_pct: number;
    downloaded_bytes: number;
    total_bytes: number;
    speed_bytes_per_sec: number;
    speed_text: string;
    target_dir: string;
    download_url: string;
    error_message: string | null;
  }>({
    ready: false,
    state: "idle",
    progress_pct: 0,
    downloaded_bytes: 0,
    total_bytes: 0,
    speed_bytes_per_sec: 0,
    speed_text: "",
    target_dir: "",
    download_url: "",
    error_message: null,
  });
  const isFaceModelDownloading = computed(
    () => faceModelStatus.value.state === "downloading" || faceModelStatus.value.state === "extracting"
  );
  let faceStatusTimer: any = null;
  const faceDropHandler = ref<((paths: string[]) => void) | null>(null);
  const isFaceDropActive = computed(() => faceDropHandler.value !== null);
  const registeredPersons = ref<
    Array<{
      name: string;
      role: string | null;
      sample_count: number;
      primary_id: number;
      sample_ids: number[];
      created_at: number;
      has_avatar: boolean;
    }>
  >([]);

  // 云端 API 列表 (过滤掉 ollama_local 与 embedded_onnx)
  const cloudProviders = computed(() => {
    return providers.value.filter(
      (p) => p.id !== "provider_ollama_local" && p.id !== "provider_embedded_onnx"
    );
  });

  // 适用于“文本”场景的在线服务商列表 (从第三方在线服务商中筛选)
  const textProviders = computed(() => {
    return cloudProviders.value.filter((p) => {
      if (p.enabled === false) return false;
      const tags = p.tags || [];
      return tags.length === 0 || tags.includes("文本");
    });
  });

  // 适用于“视觉”场景的在线服务商列表 (从第三方在线服务商中筛选)
  const visionProviders = computed(() => {
    return cloudProviders.value.filter((p) => {
      if (p.enabled === false) return false;
      const tags = p.tags || [];
      return tags.includes("视觉");
    });
  });

  // 1. 加载所有 AI 配置
  async function loadAll(customEndpoint?: string) {
    isLoading.value = true;
    try {
      const [fetchedProviders, fetchedSlots, fetchedConcurrency, fetchedHw] = await Promise.all([
        ApiService.fetchAiProviders(customEndpoint),
        ApiService.fetchAiSlots(customEndpoint),
        ApiService.fetchAiConcurrency(customEndpoint),
        ApiService.fetchSystemHardware(customEndpoint),
      ]);

      providers.value = fetchedProviders;
      slots.value = fetchedSlots;

      if (fetchedConcurrency) {
        maxConcurrency.value = fetchedConcurrency.max_concurrency;
        recommendedConcurrency.value = fetchedConcurrency.recommended_concurrency;
      }
      if (fetchedHw) {
        hardwareInfo.value = fetchedHw;
        if (fetchedHw.recommended_concurrency) {
          recommendedConcurrency.value = fetchedHw.recommended_concurrency;
        }
      }

      // 回填 Ollama 配置
      const localOllama = fetchedProviders.find((p) => p.id === "provider_ollama_local");
      if (localOllama) {
        ollamaUrl.value = localOllama.base_url || "http://127.0.0.1:11434";
        ollamaEnabled.value = localOllama.enabled !== false;
        if (localOllama.tags && localOllama.tags.length > 0) {
          ollamaTags.value = localOllama.tags;
        }
      }

      // 回填业务槽位绑定
      for (const s of fetchedSlots) {
        if (s.slot_id === "translation") {
          transProviderId.value = s.provider_id || "";
          transModel.value = s.model_name || "";
        } else if (s.slot_id === "doc_reading") {
          docProviderId.value = s.provider_id || "";
          docModel.value = s.model_name || "";
        } else if (s.slot_id === "multimodal_vision") {
          visionProviderId.value = s.provider_id || "";
          visionModel.value = s.model_name || "";
        } else if (s.slot_id === "music_ner") {
          musicNerProviderId.value = s.provider_id || "";
          musicNerModel.value = s.model_name || "";
        } else if (s.slot_id === "screenshot_ocr" || s.slot_id === "ocr") {
          ocrProviderId.value = s.provider_id || "provider_embedded_ocr";
          ocrModel.value = s.model_name || "builtin-paddle-ocr";
        }
      }

      // 自动静默探活一次 Ollama 并同步模型
      if (ollamaEnabled.value && ollamaUrl.value.trim()) {
        await testOllama(true, customEndpoint);
      }

      // 同步检测 WorkBuddy 连接状态与已标记人物列表
      await Promise.all([
        loadWorkBuddyStatus(customEndpoint),
        loadRegisteredFaces(customEndpoint),
      ]);
    } catch (e) {
      console.warn("[AiStore] loadAll failed:", e);
    } finally {
      isLoading.value = false;
    }
  }

  // 2. 测试本地 Ollama
  async function testOllama(silent = false, customEndpoint?: string): Promise<boolean> {
    if (!silent) {
      ollamaTesting.value = true;
      ollamaTestMsg.value = null;
      ollamaTestSuccess.value = null;
    }

    try {
      const res = await ApiService.testAiProvider(
        {
          driver_type: "ollama",
          base_url: ollamaUrl.value.trim(),
        },
        customEndpoint
      );

      const ok = res.success === true;
      ollamaTestSuccess.value = ok;
      ollamaTestMsg.value = res.message || (ok ? t("stores.ai.connectSuccess") : t("stores.ai.connectFailed"));

      let models: string[] = [];
      if (ok) {
        const modelItems = await ApiService.fetchAiProviderModels(
          "provider_ollama_local",
          customEndpoint
        );
        models = modelItems.map((m) => m.name).filter(Boolean);
        ollamaModels.value = models;

        if (models.length > 0) {
          const visionCandidate = models.find((m) => /vl|vision|llava|minicpm/i.test(m)) || models[0];

          // 1. 划词翻译 (若用户未配置或为空，默认选本地 Ollama)
          if (!transProviderId.value) {
            transProviderId.value = "provider_ollama_local";
            transModel.value = models[0];
            await updateSlot("translation", "provider_ollama_local", models[0], customEndpoint);
          } else if (transProviderId.value === "provider_ollama_local" && !transModel.value) {
            transModel.value = models[0];
            await updateSlot("translation", "provider_ollama_local", models[0], customEndpoint);
          }

          // 2. 文档摘要
          if (!docProviderId.value) {
            docProviderId.value = "provider_ollama_local";
            docModel.value = models[0];
            await updateSlot("doc_reading", "provider_ollama_local", models[0], customEndpoint);
          } else if (docProviderId.value === "provider_ollama_local" && !docModel.value) {
            docModel.value = models[0];
            await updateSlot("doc_reading", "provider_ollama_local", models[0], customEndpoint);
          }

          // 3. 多模态视觉/图片分析
          if (!visionProviderId.value) {
            visionProviderId.value = "provider_ollama_local";
            visionModel.value = visionCandidate;
            await updateSlot("multimodal_vision", "provider_ollama_local", visionCandidate, customEndpoint);
          } else if (visionProviderId.value === "provider_ollama_local" && !visionModel.value) {
            visionModel.value = visionCandidate;
            await updateSlot("multimodal_vision", "provider_ollama_local", visionCandidate, customEndpoint);
          }

          // 4. 识别歌曲和电影
          if (!musicNerProviderId.value) {
            musicNerProviderId.value = "provider_ollama_local";
            musicNerModel.value = models[0];
            await updateSlot("music_ner", "provider_ollama_local", models[0], customEndpoint);
          } else if (musicNerProviderId.value === "provider_ollama_local" && !musicNerModel.value) {
            musicNerModel.value = models[0];
            await updateSlot("music_ner", "provider_ollama_local", models[0], customEndpoint);
          }
        }
      }

      // 静默保存 Ollama 配置
      await saveOllamaConfig(customEndpoint);
      return ok;
    } catch (e: any) {
      ollamaTestSuccess.value = false;
      ollamaTestMsg.value = e.message || t("stores.ai.requestError");
      return false;
    } finally {
      if (!silent) {
        ollamaTesting.value = false;
      }
    }
  }

  // 3. 静默持久化 Ollama 配置
  async function saveOllamaConfig(customEndpoint?: string): Promise<boolean> {
    const config: Partial<AiProviderConfig> = {
      id: "provider_ollama_local",
      name: t("stores.ai.localOllamaService"),
      driver_type: "ollama",
      base_url: ollamaUrl.value.trim(),
      api_key: undefined,
      enabled: ollamaEnabled.value,
      tags: ollamaTags.value,
      timeout_ms: 60000,
    };

    const saved = await ApiService.saveAiProvider(config, customEndpoint);
    if (saved) {
      const idx = providers.value.findIndex((p) => p.id === "provider_ollama_local");
      if (idx !== -1) {
        providers.value[idx] = saved;
      } else {
        providers.value.push(saved);
      }
      return true;
    }
    return false;
  }

  // 4. 更新业务槽位绑定（修改即保存）
  async function updateSlot(
    slotId: string,
    providerId: string,
    modelName: string,
    customEndpoint?: string
  ): Promise<boolean> {
    let prompt = "";
    let temp = 0.3;
    let fallback: string | undefined = undefined;

    if (slotId === "translation") {
      prompt =
        "你是一个专业翻译引擎。请将用户输入的文字精准翻译为中文。保持专业术语和原始排版，严禁输出任何解释、寒暄或多余文字，仅输出翻译结果本身。";
      temp = 0.3;
      fallback = "provider_embedded_onnx";
      transProviderId.value = providerId;
      transModel.value = modelName;
    } else if (slotId === "doc_reading") {
      prompt = "你是一个专业文档阅读与分析助手。请根据提供的文档内容进行结构化提炼和要点总结。";
      temp = 0.5;
      docProviderId.value = providerId;
      docModel.value = modelName;
    } else if (slotId === "multimodal_vision") {
      prompt = "你是一个多模态图像与视觉分析助手。请分析图像内容并准确回答。";
      temp = 0.3;
      visionProviderId.value = providerId;
      visionModel.value = modelName;
    } else if (slotId === "music_ner") {
      prompt =
        "你是一个音乐元数据实体提取助手。请分析给定的音乐文件名，准确提取歌曲名与歌手。输出严格合规的JSON：{\"title\": \"...\", \"artist\": \"...\"}，绝不输出任何多余说明或解释。";
      temp = 0.1;
      musicNerProviderId.value = providerId;
      musicNerModel.value = modelName;
    } else if (slotId === "screenshot_ocr" || slotId === "ocr") {
      prompt =
        "你是一个高精度OCR文字识别与排版还原专家。请精确提取图片中的全部文字内容，完整保留原始自然排版、换行、表格与列表层级，数学公式请转换为LaTeX格式。绝不输出任何前言、结语、寒暄或说明。";
      temp = 0.1;
      fallback = "provider_embedded_ocr";
      ocrProviderId.value = providerId;
      ocrModel.value = modelName;
    }

    const binding: AiSlotBinding = {
      slot_id: slotId,
      provider_id: providerId,
      model_name: modelName,
      system_prompt: prompt,
      temperature: temp,
      fallback_provider_id: fallback,
      updated_at: Date.now(),
    };

    const saved = await ApiService.saveAiSlot(binding, customEndpoint);
    if (saved) {
      const idx = slots.value.findIndex((s) => s.slot_id === slotId);
      if (idx !== -1) {
        slots.value[idx] = saved;
      } else {
        slots.value.push(saved);
      }
      return true;
    }
    return false;
  }

  // 5. 保存或更新 Provider (云端或自定义)
  async function saveProvider(
    provider: Partial<AiProviderConfig>,
    customEndpoint?: string
  ): Promise<AiProviderConfig | null> {
    const saved = await ApiService.saveAiProvider(provider, customEndpoint);
    if (saved) {
      const idx = providers.value.findIndex((p) => p.id === saved.id);
      if (idx !== -1) {
        providers.value[idx] = saved;
      } else {
        providers.value.push(saved);
      }
    }
    return saved;
  }

  // 6. 删除 Provider
  async function deleteProvider(id: string, customEndpoint?: string): Promise<boolean> {
    const ok = await ApiService.deleteAiProvider(id, customEndpoint);
    if (ok) {
      providers.value = providers.value.filter((p) => p.id !== id);

      // 若槽位引用了被删项，安全清空或选本地已有模型
      if (transProviderId.value === id) {
        await updateSlot("translation", "provider_ollama_local", ollamaModels.value[0] || "", customEndpoint);
      }
      if (docProviderId.value === id) {
        await updateSlot("doc_reading", "provider_ollama_local", ollamaModels.value[0] || "", customEndpoint);
      }
      if (visionProviderId.value === id) {
        await updateSlot("multimodal_vision", "provider_ollama_local", ollamaModels.value[0] || "", customEndpoint);
      }
      if (ocrProviderId.value === id) {
        await updateSlot("screenshot_ocr", "provider_embedded_ocr", "builtin-paddle-ocr", customEndpoint);
      }
    }
    return ok;
  }

  // 7. 测试指定 Provider
  async function testProvider(
    req: AiProviderTestRequest,
    customEndpoint?: string
  ): Promise<AiProviderTestResponse> {
    return await ApiService.testAiProvider(req, customEndpoint);
  }

  // 8. 获取指定 Provider 的模型列表
  async function fetchProviderModels(
    providerId: string,
    customEndpoint?: string
  ): Promise<AiModelItem[]> {
    return await ApiService.fetchAiProviderModels(providerId, customEndpoint);
  }

  // 9. 获取硬件信息
  async function fetchHardware(customEndpoint?: string, refresh = false): Promise<SystemHardwareInfo | null> {
    const hw = await ApiService.fetchSystemHardware(customEndpoint, refresh);
    if (hw) {
      hardwareInfo.value = hw;
    }
    return hw;
  }

  // 10. 部署模型
  async function deployModel(
    modelName: string,
    customEndpoint?: string
  ): Promise<AiModelDeployResponse | null> {
    return await ApiService.deployAiModel(modelName, customEndpoint);
  }

  // 11. 设置最大并发数
  async function setMaxConcurrency(val: number, customEndpoint?: string): Promise<boolean> {
    const clamped = Math.max(1, Math.min(8, Math.round(val)));
    maxConcurrency.value = clamped;
    const res = await ApiService.updateAiConcurrency(clamped, customEndpoint);
    if (res) {
      maxConcurrency.value = res.max_concurrency;
      recommendedConcurrency.value = res.recommended_concurrency;
      return true;
    }
    return false;
  }

  // 12. 检测 WorkBuddy 插件连接状态
  async function loadWorkBuddyStatus(customEndpoint?: string) {
    const res = await ApiService.fetchWorkBuddyStatus(customEndpoint);
    if (res) {
      workbuddyStatus.value = res;
    }
    return res;
  }

  // 13. 一键为 WorkBuddy 写入连接配置与知识库技能包
  async function installWorkBuddy(customEndpoint?: string): Promise<boolean> {
    workbuddyInstalling.value = true;
    workbuddyMsg.value = null;
    try {
      const res = await ApiService.installWorkBuddyPlugin(customEndpoint);
      if (res && res.mcp_configured) {
        workbuddyStatus.value = res;
        workbuddyMsg.value = t("stores.ai.workbuddyConnected");
        return true;
      }
      workbuddyMsg.value = t("stores.ai.workbuddyManualConfig");
      return false;
    } catch (e: any) {
      workbuddyMsg.value = e?.message || t("stores.ai.workbuddyConnectFailed");
      return false;
    } finally {
      workbuddyInstalling.value = false;
    }
  }

  // 14. 加载已标记人物列表与识别引擎状态
  async function loadRegisteredFaces(customEndpoint?: string) {
    faceLoading.value = true;
    try {
      const [facesRes] = await Promise.all([
        ApiService.fetchRegisteredFaces(customEndpoint),
        checkFaceModelStatus(customEndpoint),
      ]);
      if (facesRes) {
        faceEngineReady.value = facesRes.engine_ready;
        faceModelsDir.value = facesRes.models_dir || "";
        registeredPersons.value = facesRes.persons || [];
      }
      return facesRes;
    } finally {
      faceLoading.value = false;
    }
  }

  // 14.1 检查人脸模型下载与就绪状态
  async function checkFaceModelStatus(customEndpoint?: string) {
    const res = await ApiService.fetchFaceModelStatus(customEndpoint);
    if (res) {
      faceModelStatus.value = res;
      if (res.ready) {
        faceEngineReady.value = true;
      }
    }
    return res;
  }

  // 14.2 触发人脸识别组件下载
  async function startFaceModelDownload(customUrl?: string, customEndpoint?: string) {
    if (isFaceModelDownloading.value) return;
    const res = await ApiService.startFaceModelDownload(customUrl, customEndpoint);
    if (res) {
      faceModelStatus.value = res;
    }

    if (faceStatusTimer) {
      clearInterval(faceStatusTimer);
      faceStatusTimer = null;
    }

    faceStatusTimer = setInterval(async () => {
      const status = await checkFaceModelStatus(customEndpoint);
      if (!status || status.state === "ready" || status.state === "failed" || status.state === "idle") {
        if (faceStatusTimer) {
          clearInterval(faceStatusTimer);
          faceStatusTimer = null;
        }
        if (status?.ready) {
          await loadRegisteredFaces(customEndpoint);
        }
      }
    }, 800);
  }

  // 14.3 取消人脸组件下载
  async function cancelFaceModelDownload(customEndpoint?: string) {
    if (faceStatusTimer) {
      clearInterval(faceStatusTimer);
      faceStatusTimer = null;
    }
    await ApiService.cancelFaceModelDownload(customEndpoint);
    await checkFaceModelStatus(customEndpoint);
  }

  function getFaceAvatarUrl(primaryId: number, customEndpoint?: string): string {
    return ApiService.getFaceAvatarUrl(primaryId, customEndpoint);
  }

  async function detectFacesInPhoto(file: File, customEndpoint?: string) {
    return await ApiService.detectFacesInPhoto(file, customEndpoint);
  }

  async function detectFacesInPath(imagePath: string, customEndpoint?: string) {
    return await ApiService.detectFacesInPath(imagePath, customEndpoint);
  }

  async function registerFaceCandidate(
    payload: { candidate_id: string; name: string; role?: string },
    customEndpoint?: string
  ) {
    const res = await ApiService.registerFaceCandidate(payload, customEndpoint);
    if (res.success) {
      await loadRegisteredFaces(customEndpoint);
    }
    return res;
  }

  async function updateFacePerson(
    payload: { old_name: string; new_name: string; role?: string },
    customEndpoint?: string
  ) {
    const res = await ApiService.updateFacePerson(payload, customEndpoint);
    if (res.success) {
      await loadRegisteredFaces(customEndpoint);
    }
    return res;
  }

  async function deleteFacePerson(name: string, customEndpoint?: string) {
    const res = await ApiService.deleteFacePerson(name, customEndpoint);
    if (res.success) {
      await loadRegisteredFaces(customEndpoint);
    }
    return res;
  }

  async function testFacesInPhoto(file: File, customEndpoint?: string) {
    return await ApiService.testFacesInPhoto(file, customEndpoint);
  }

  async function testFacesInPath(imagePath: string, customEndpoint?: string) {
    return await ApiService.testFacesInPath(imagePath, customEndpoint);
  }

  function setFaceDropHandler(handler: ((paths: string[]) => void) | null) {
    faceDropHandler.value = handler;
  }

  function handleFaceDrop(paths: string[]): boolean {
    if (!faceDropHandler.value) return false;
    faceDropHandler.value(paths);
    return true;
  }

  // ===== 独立「使用教程」窗口通道 =====
  // 主界面 / 设置页 / 插件（经 Daemon 广播）统一调用 requestOpenGuide，
  // 由 Tauri 创建或置顶全局唯一的教程窗口，无需任何窗口去控制主窗口。
  const guideNavRequest = ref<{
    tab: "workbuddy" | "dsh";
    sectionId?: string;
    nonce: number;
  } | null>(null);

  function isTauriRuntime(): boolean {
    return typeof window !== "undefined" && Boolean((window as any).__TAURI_INTERNALS__);
  }

  function setGuideNav(tab?: string | null, sectionId?: string | null) {
    guideNavRequest.value = {
      tab: tab === "dsh" ? "dsh" : "workbuddy",
      sectionId: sectionId?.trim() || undefined,
      nonce: Date.now() + Math.random(),
    };
  }

  /** 打开（或置顶）独立教程窗口；纯浏览器环境自动回退为新标签页 */
  async function requestOpenGuide(tab: "workbuddy" | "dsh" = "workbuddy", sectionId?: string) {
    if (isTauriRuntime()) {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("open_guide_window", { tab, sectionId: sectionId?.trim() || null });
        return;
      } catch (err) {
        console.error("[AiStore] open_guide_window failed:", err);
      }
    }
    const q = new URLSearchParams({ view: "guide", tab });
    if (sectionId?.trim()) q.set("section", sectionId.trim());
    try {
      window.open(`${window.location.origin}${window.location.pathname}?${q.toString()}`, "lanmesh_guide");
    } catch (_) {}
  }

  /** 仅在教程窗口内调用：领取首次目标位置，并监听后续「再次点击打开教程」的定位请求 */
  async function initGuideWindowChannel() {
    const params = new URLSearchParams(window.location.search);
    if (params.get("view") === "guide") {
      setGuideNav(params.get("tab"), params.get("section"));
    }
    if (!isTauriRuntime()) return;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const pending = await invoke<{ tab: string; section_id?: string | null } | null>("take_guide_request");
      if (pending) {
        setGuideNav(pending.tab, pending.section_id);
      }
    } catch (_) {}
    try {
      const { listen } = await import("@tauri-apps/api/event");
      await listen<{ tab: string; section_id?: string | null }>("guide-navigate", (ev) => {
        setGuideNav(ev.payload?.tab, ev.payload?.section_id);
      });
    } catch (_) {}
  }

  return {
    guideNavRequest,
    requestOpenGuide,
    initGuideWindowChannel,
    isLoading,
    providers,
    slots,
    hardwareInfo,
    maxConcurrency,
    recommendedConcurrency,
    setMaxConcurrency,
    workbuddyStatus,
    workbuddyInstalling,
    workbuddyMsg,
    loadWorkBuddyStatus,
    installWorkBuddy,
    faceEngineReady,
    faceModelsDir,
    faceLoading,
    faceModelStatus,
    isFaceModelDownloading,
    checkFaceModelStatus,
    startFaceModelDownload,
    cancelFaceModelDownload,
    isFaceDropActive,
    setFaceDropHandler,
    handleFaceDrop,
    registeredPersons,
    loadRegisteredFaces,
    getFaceAvatarUrl,
    detectFacesInPhoto,
    detectFacesInPath,
    registerFaceCandidate,
    updateFacePerson,
    deleteFacePerson,
    testFacesInPhoto,
    testFacesInPath,
    ollamaUrl,
    ollamaEnabled,
    ollamaTesting,
    ollamaTestSuccess,
    ollamaTestMsg,
    ollamaModels,
    ollamaTags,
    transProviderId,
    transModel,
    docProviderId,
    docModel,
    visionProviderId,
    visionModel,
    musicNerProviderId,
    musicNerModel,
    ocrProviderId,
    ocrModel,
    cloudProviders,
    textProviders,
    visionProviders,
    loadAll,
    testOllama,
    saveOllamaConfig,
    updateSlot,
    saveProvider,
    deleteProvider,
    testProvider,
    fetchProviderModels,
    fetchHardware,
    deployModel,
  };
});
