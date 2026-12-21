import { defineStore } from "pinia";
import { ref, computed } from "vue";
import { ApiService } from "../services/api";
import { WsService } from "../services/ws";
import { useThemeManager } from "../../themes/theme_manager";
import { t, currentLocale } from "../i18n";
import type {
  FileItemModel,
  HostedPluginWindowPayload,
  MatchedPluginFileAction,
  PluginFileActionItem,
  PluginFileActionSurface,
  PluginItemModel,
  PluginLocaleBundle,
} from "../types";

const STORAGE_INSTALLED_KEY = "lanmesh_installed_plugins";

function resolveRemoteSupport(action: PluginFileActionItem): "none" | "writable_only" | "readonly_fallback" {
  const mode = (action.remote_support || "").trim().toLowerCase();
  if (mode === "writable_only" || mode === "readonly_fallback" || mode === "none") {
    return mode;
  }
  return action.local_only === false ? "readonly_fallback" : "none";
}

function matchesPluginFileAction(
  action: PluginFileActionItem,
  file: Pick<FileItemModel, "name" | "mime_type">,
  surface?: PluginFileActionSurface,
  isLocal = true
): boolean {
  if (!isLocal && resolveRemoteSupport(action) === "none") {
    return false;
  }

  if (surface) {
    const surfaces =
      action.surfaces && action.surfaces.length > 0 ? action.surfaces : ["context_menu"];
    if (!surfaces.some((s) => s.toLowerCase() === surface.toLowerCase())) {
      return false;
    }
  }

  const exts = action.extensions || [];
  const mimes = action.mime_prefixes || [];
  if (exts.length === 0 && mimes.length === 0) {
    return false;
  }

  const fileName = file.name || "";
  const dotIdx = fileName.lastIndexOf(".");
  const fileExt = dotIdx >= 0 ? fileName.slice(dotIdx + 1).toLowerCase() : "";

  for (const rawExt of exts) {
    const clean = (rawExt || "").trim().toLowerCase();
    if (clean === "*" || clean === ".*") return true;
    const normalized = clean.startsWith(".") ? clean.slice(1) : clean;
    if (normalized && normalized === fileExt) return true;
  }

  const mime = (file.mime_type || "").trim().toLowerCase();
  if (mime) {
    for (const rawPrefix of mimes) {
      const prefix = (rawPrefix || "").trim().toLowerCase();
      if (prefix === "*" || (prefix && mime.startsWith(prefix))) {
        return true;
      }
    }
  }

  return false;
}

export const usePluginStore = defineStore("plugin", () => {
  const backendPlugins = ref<PluginItemModel[]>([]);
  const installedStoreIds = ref<string[]>(
    JSON.parse(localStorage.getItem(STORAGE_INSTALLED_KEY) || "[]")
  );
  const isLoading = ref<boolean>(false);
  const installingIds = ref<Set<string>>(new Set());
  const lastError = ref<string | null>(null);

  /** 打开由宿主托管的插件独立 WebView 窗口（Tauri 桌面走原生动态开窗，纯 Web 环境兜底新标签页） */
  async function openHostedPluginWindow(payload: HostedPluginWindowPayload): Promise<boolean> {
    if (!payload?.url || !payload?.window_label) return false;
    const isTauri = typeof window !== "undefined" && Boolean((window as any).__TAURI_INTERNALS__);
    if (isTauri) {
      try {
        const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
        const currentWin = getCurrentWebviewWindow();
        // 仅由主窗口响应 WS 开窗指令，避免 mini 窗口重复触发
        if (currentWin && currentWin.label !== "main") {
          return false;
        }
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("open_plugin_window", { payload });
        return true;
      } catch (err: any) {
        console.error("[PluginStore] open_plugin_window failed:", err);
        lastError.value = err?.message || String(err);
        return false;
      }
    }
    try {
      window.open(payload.url, payload.window_label);
      return true;
    } catch (_) {
      return false;
    }
  }

  // 注册全局 WS 监听：接收来自 Daemon（右键触发 / WorkBuddy MCP / 插件自申请）的托管开窗指令
  WsService.on("OpenPluginWindow", (payload: HostedPluginWindowPayload) => {
    void openHostedPluginWindow(payload);
  });

  const hotkeyOverrides = ref<Record<string, { enabled: boolean; current_key: string | null }>>({});

  function resolvePluginLocaleBundle(
    plugin: PluginItemModel,
    locale: string
  ): PluginLocaleBundle | undefined {
    const i18nMap = plugin.i18n;
    if (!i18nMap) return undefined;
    if (i18nMap[locale]) return i18nMap[locale];
    const base = locale.split(/[-_]/)[0]?.toLowerCase();
    if (!base) return undefined;
    for (const [key, val] of Object.entries(i18nMap)) {
      const kLower = key.toLowerCase();
      if (kLower === base || kLower.startsWith(`${base}-`) || kLower.startsWith(`${base}_`)) {
        return val;
      }
    }
    return undefined;
  }

  function localizeCategory(raw: string, bundle?: PluginLocaleBundle): string {
    if (bundle?.category) return bundle.category;
    const trimmed = (raw || "").trim();
    if (trimmed.toLowerCase() === "utilities") {
      return t("stores.plugin.categories.utilities");
    }
    if (trimmed === "文件处理") {
      return t("stores.plugin.categories.fileProcessing");
    }
    return raw;
  }

  function localizePlugin(plugin: PluginItemModel): PluginItemModel {
    const locale = currentLocale.value;
    const bundle = resolvePluginLocaleBundle(plugin, locale);
    const isScreenshot = plugin.id === "com.lanmesh.screenshot";
    const isImageEditor = plugin.id === "com.lanmesh.image-editor";

    const name =
      bundle?.name ||
      (isScreenshot
        ? t("stores.plugin.builtins.screenshot.name")
        : isImageEditor
          ? t("stores.plugin.builtins.imageEditor.name")
          : plugin.name);

    const description =
      bundle?.description ||
      (isScreenshot
        ? t("stores.plugin.builtins.screenshot.description")
        : isImageEditor
          ? t("stores.plugin.builtins.imageEditor.description")
          : plugin.description);

    const category = localizeCategory(plugin.category, bundle);

    const hotkeys = (plugin.hotkeys || []).map((h) => {
      const ov = hotkeyOverrides.value[`${plugin.id}:${h.id}`];
      const hLoc = bundle?.hotkeys?.[h.id];
      let hName = hLoc?.name || h.name;
      let hDesc = hLoc?.description ?? h.description;
      if (!hLoc && isScreenshot) {
        if (h.id === "screen_capture") {
          hName = t("stores.plugin.builtins.screenshot.hotkeyCaptureName");
          hDesc = t("stores.plugin.builtins.screenshot.hotkeyCaptureDesc");
        } else if (h.id === "screen_record") {
          hName = t("stores.plugin.builtins.screenshot.hotkeyRecordName");
          hDesc = t("stores.plugin.builtins.screenshot.hotkeyRecordDesc");
        }
      }
      return {
        ...h,
        name: hName,
        description: hDesc,
        enabled: ov ? ov.enabled : h.enabled,
        current_key: ov ? ov.current_key : h.current_key,
      };
    });

    const file_actions = (plugin.file_actions || []).map((act) => {
      const labelLoc = bundle?.file_actions?.[act.id];
      const fallbackLabel =
        !labelLoc && isImageEditor && act.id === "edit_image"
          ? t("stores.plugin.builtins.imageEditor.actionEditLabel")
          : undefined;
      return {
        ...act,
        label: labelLoc || fallbackLabel || act.label,
      };
    });

    let agent = plugin.agent;
    if (agent) {
      let userGuide = agent.user_guide;
      if (bundle?.agent_user_guide) {
        userGuide = {
          summary: bundle.agent_user_guide.summary || userGuide?.summary || "",
          examples:
            bundle.agent_user_guide.examples?.length
              ? bundle.agent_user_guide.examples
              : userGuide?.examples || [],
          note: bundle.agent_user_guide.note ?? userGuide?.note,
        };
      } else if (isImageEditor && userGuide) {
        userGuide = {
          summary: t("stores.plugin.builtins.imageEditor.guideSummary"),
          examples: [
            t("stores.plugin.builtins.imageEditor.guideEx1"),
            t("stores.plugin.builtins.imageEditor.guideEx2"),
            t("stores.plugin.builtins.imageEditor.guideEx3"),
            t("stores.plugin.builtins.imageEditor.guideEx4"),
          ],
          note: t("stores.plugin.builtins.imageEditor.guideNote"),
        };
      }

      const actions = agent.actions?.map((a) => {
        const aLoc = bundle?.agent_actions?.[a.id];
        if (!aLoc) return a;
        return {
          ...a,
          label: aLoc.label || aLoc.name || a.label,
          description: aLoc.description ?? a.description,
        };
      });

      agent = {
        ...agent,
        user_guide: userGuide,
        actions,
      };
    }

    return {
      ...plugin,
      name,
      description,
      category,
      hotkeys,
      file_actions,
      agent,
    };
  }

  // 插件目录（当前仅有官方自带的截图插件）
  const marketplaceCatalog = computed<PluginItemModel[]>(() => {
    void currentLocale.value;
    return [
      {
        id: "com.lanmesh.screenshot",
        name: t("stores.plugin.builtins.screenshot.name"),
        version: "1.0.0",
        author: "LanMesh Official",
        description: t("stores.plugin.builtins.screenshot.description"),
        category: t("stores.plugin.categories.utilities"),
        price: 0,
        license_type: "free",
        is_builtin: true,
        status: "active",
        keywords: ["screenshot", "jietu", "ocr", "截图", "截屏"],
        hotkeys: [
          {
            id: "screen_capture",
            name: t("stores.plugin.builtins.screenshot.hotkeyCaptureName"),
            enabled: true,
            default_key: "Ctrl+Alt+A",
            current_key: "Ctrl+Alt+A",
            description: t("stores.plugin.builtins.screenshot.hotkeyCaptureDesc"),
            conflict_with: null,
          },
        ],
        support_clipboard: ["image"],
      },
    ];
  });

  /** 综合计算所有内置与已安装外部插件（以 Rust 守护进程返回为单一事实来源） */
  const plugins = computed<PluginItemModel[]>(() => {
    const seenIds = new Set<string>();
    const merged: PluginItemModel[] = [];

    for (const item of marketplaceCatalog.value) {
      seenIds.add(item.id);
      const backend = backendPlugins.value.find((b) => b.id === item.id);
      const isInstalled =
        item.is_builtin ||
        backend?.status === "active" ||
        installedStoreIds.value.includes(item.id);

      const hotkeys = backend?.hotkeys?.length
        ? backend.hotkeys
        : item.hotkeys.map((h) => ({ ...h }));

      merged.push(
        localizePlugin({
          ...item,
          ...(backend || {}),
          is_builtin: item.is_builtin || backend?.is_builtin || false,
          status: isInstalled ? "active" : "available",
          hotkeys,
          file_actions: backend?.file_actions || item.file_actions || [],
        })
      );
    }

    // 合并所有由 Rust 端扫描发现的外部已安装插件
    for (const backend of backendPlugins.value) {
      if (seenIds.has(backend.id)) continue;
      seenIds.add(backend.id);
      merged.push(
        localizePlugin({
          ...backend,
          hotkeys: backend.hotkeys || [],
          file_actions: backend.file_actions || [],
        })
      );
    }

    return merged;
  });

  /** 已安装插件列表 */
  const installedPlugins = computed(() => {
    return plugins.value.filter((p) => p.is_builtin || p.status === "active");
  });

  /** 已安装且声明了 AI 助手（WorkBuddy）玩法指南的插件列表 */
  const agentGuidedPlugins = computed(() => {
    return installedPlugins.value.filter(
      (p) =>
        p.agent?.enabled &&
        p.agent?.user_guide &&
        (p.agent.user_guide.summary?.trim() || (p.agent.user_guide.examples?.length ?? 0) > 0)
    );
  });

  /** 按插件名称聚类的快捷键配置列表（自动执行冲突检测与自动置空） */
  const hotkeysByPlugin = computed(() => {
    const list = installedPlugins.value
      .filter((p) => p.hotkeys && p.hotkeys.length > 0)
      .map((p) => ({
        pluginId: p.id,
        pluginName: p.name,
        isBuiltin: p.is_builtin,
        hotkeys: p.hotkeys.map((h) => ({ ...h })),
      }));

    // 执行快捷键排他占用与冲突自动置空
    const occupied = new Map<string, { pluginName: string; hotkeyName: string }>();

    for (const group of list) {
      for (const h of group.hotkeys) {
        if (!h.enabled) {
          h.conflict_with = null;
          continue;
        }

        const raw = (h.current_key || "").trim().toUpperCase();
        if (!raw || raw === "禁用" || raw === "NONE") {
          h.conflict_with = null;
          continue;
        }

        const existing = occupied.get(raw);
        if (existing) {
          // 发生冲突！置空当前快捷键，并记录冲突源信息以供表单界面展示
          h.conflict_with = t("stores.plugin.hotkeyConflict", { plugin: existing.pluginName, hotkey: existing.hotkeyName });
          h.current_key = null;
        } else {
          occupied.set(raw, { pluginName: group.pluginName, hotkeyName: h.name });
          h.conflict_with = null;
        }
      }
    }

    return list;
  });

  /** 获取所有已加载插件（拉取后端守护进程状态） */
  async function fetchPlugins(customEndpoint?: string) {
    isLoading.value = true;
    lastError.value = null;
    try {
      const list = await ApiService.fetchPlugins(customEndpoint);
      if (list && list.length > 0) {
        backendPlugins.value = list;
      }
    } catch (e: any) {
      lastError.value = e?.message || "Failed to fetch plugins";
    } finally {
      isLoading.value = false;
    }
  }

  /** 在商城中下载并安装插件 */
  async function installPlugin(pluginId: string): Promise<boolean> {
    installingIds.value.add(pluginId);
    try {
      // 模拟下载与签名校验耗时 (800ms)
      await new Promise((resolve) => setTimeout(resolve, 800));
      if (!installedStoreIds.value.includes(pluginId)) {
        installedStoreIds.value.push(pluginId);
        localStorage.setItem(STORAGE_INSTALLED_KEY, JSON.stringify(installedStoreIds.value));
      }
      return true;
    } finally {
      installingIds.value.delete(pluginId);
    }
  }

  /** 卸载非内置商城插件 */
  async function uninstallPlugin(pluginId: string): Promise<boolean> {
    installedStoreIds.value = installedStoreIds.value.filter((id) => id !== pluginId);
    localStorage.setItem(STORAGE_INSTALLED_KEY, JSON.stringify(installedStoreIds.value));
    return true;
  }

  /** 获取匹配指定文件、挂载入口与远端读写权限的已安装插件动作 */
  function getFileActionsForFile(
    file: Pick<FileItemModel, "name" | "mime_type"> | null | undefined,
    surface?: PluginFileActionSurface,
    isLocal = true,
    isWritable = true
  ): MatchedPluginFileAction[] {
    if (!file || !file.name) return [];
    const results: MatchedPluginFileAction[] = [];

    for (const plugin of installedPlugins.value) {
      const actions = plugin.file_actions || [];
      for (const action of actions) {
        if (matchesPluginFileAction(action, file, surface, isLocal)) {
          const remoteMode = resolveRemoteSupport(action);
          const isRemoteReadonly = !isLocal && !isWritable;
          const disabled = isRemoteReadonly && remoteMode === "writable_only";
          results.push({
            plugin_id: plugin.id,
            plugin_name: plugin.name,
            action,
            disabled,
            disabled_reason: disabled ? t("stores.plugin.readonlyModifyDisabled") : undefined,
            is_readonly_remote: isRemoteReadonly && remoteMode === "readonly_fallback",
          });
        }
      }
    }

    return results;
  }

  /** 读取宿主当前强调色与深浅色模式（所有插件启动统一透传） */
  function getCurrentThemePayload(): { accent_color: string; theme_mode: "dark" | "light" } {
    try {
      const themeManager = useThemeManager();
      return {
        accent_color: themeManager.currentAccent?.primary || "#5E9142",
        theme_mode: themeManager.isDarkMode ? "dark" : "light",
      };
    } catch (_) {
      return { accent_color: "#5E9142", theme_mode: "dark" };
    }
  }

  /** 将当前宿主强调色、明暗模式与界面语言同步至本机 Daemon SQLite（供热键直接唤起插件时兜底读取） */
  async function syncThemeToDaemon(customEndpoint?: string): Promise<boolean> {
    const { accent_color, theme_mode } = getCurrentThemePayload();
    return await ApiService.syncPluginTheme(
      accent_color,
      theme_mode,
      customEndpoint,
      currentLocale.value
    );
  }

  /** 触发唤醒指定插件（自动携带宿主当前强调色、深浅模式与界面语言） */
  async function triggerPlugin(idOrKeyword: string, customEndpoint?: string): Promise<boolean> {
    const { accent_color, theme_mode } = getCurrentThemePayload();
    const success = await ApiService.triggerPlugin(
      {
        plugin_id: idOrKeyword,
        keyword: idOrKeyword,
        accent_color,
        theme_mode,
        locale: currentLocale.value,
      },
      customEndpoint
    );
    return success;
  }

  /** 通过右键菜单或预览工具栏启动插件，并把目标文件、远端权限、宿主强调色与语言上下文传给本机 Rust 守护进程 */
  async function triggerFileAction(
    matched: MatchedPluginFileAction,
    file: FileItemModel,
    options?: {
      files?: FileItemModel[];
      surface?: PluginFileActionSurface;
      fileUrl?: string;
      sourceEndpoint?: string;
      localDaemonEndpoint?: string;
      isRemote?: boolean;
      isReadonly?: boolean;
      remoteFilePath?: string;
      mountId?: string;
      dirPath?: string;
    }
  ): Promise<{ success: boolean; message: string }> {
    const fileList = options?.files?.length ? options.files : [file];
    const filePaths = fileList.map((f) => f.path).filter(Boolean);
    const { accent_color, theme_mode } = getCurrentThemePayload();

    return await ApiService.triggerPluginWithResult(
      {
        plugin_id: matched.plugin_id,
        action_id: matched.action.id,
        file_path: file.path,
        file_paths: filePaths,
        file_url: options?.fileUrl,
        source_endpoint: options?.sourceEndpoint,
        surface: options?.surface || "context_menu",
        accent_color,
        theme_mode,
        locale: currentLocale.value,
        is_remote: options?.isRemote === true,
        is_readonly: options?.isReadonly === true,
        remote_file_path: options?.remoteFilePath || (options?.isRemote ? file.path : undefined),
        mount_id: options?.mountId,
        dir_path: options?.dirPath,
      },
      options?.localDaemonEndpoint
    );
  }

  /** 更新特定插件特定动作的快捷键设置 */
  async function updateHotkey(
    pluginId: string,
    hotkeyId: string,
    enabled: boolean,
    key?: string | null,
    customEndpoint?: string
  ): Promise<boolean> {
    hotkeyOverrides.value[`${pluginId}:${hotkeyId}`] = {
      enabled,
      current_key: key || null,
    };

    // 2. 如果是后端支持的插件（如内置截图），通过 HTTP API 持久化到守护进程 SQLite
    const ok = await ApiService.updatePluginHotkey(
      pluginId,
      hotkeyId,
      enabled,
      key,
      customEndpoint
    );

    if (ok) {
      await fetchPlugins(customEndpoint);
    }
    return true;
  }

  return {
    plugins,
    installedPlugins,
    agentGuidedPlugins,
    hotkeysByPlugin,
    isLoading,
    installingIds,
    lastError,
    fetchPlugins,
    installPlugin,
    uninstallPlugin,
    getFileActionsForFile,
    syncThemeToDaemon,
    triggerPlugin,
    triggerFileAction,
    openHostedPluginWindow,
    updateHotkey,
  };
});
