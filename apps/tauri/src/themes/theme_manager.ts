import { defineStore } from "pinia";
import { shallowRef, ref, computed } from "vue";
import type { AppThemeContract } from "./contract/app_theme_contract";
import type { AppFunctionContext } from "../core/context/app_function_context";
import { ACCENT_PRESETS, DEFAULT_ACCENT, applyAccentColor, type AccentColorDefinition } from "./packages/default_nature_green/tokens";
import { usePluginStore } from "../core/stores/plugin";
import { t } from "../core/i18n";

export const useThemeManager = defineStore("theme_manager", () => {
  const registeredThemes = shallowRef<Map<string, AppThemeContract>>(new Map());
  const activeThemeId = ref<string>(
    localStorage.getItem("lanmesh_active_theme_id") || "default_nature_green"
  );
  const isDarkMode = ref<boolean>(localStorage.getItem("lanmesh_dark_mode") === "true");
  const currentAccentKey = ref<string>(
    localStorage.getItem("lanmesh_accent_key") || DEFAULT_ACCENT.key
  );
  const customColorHex = ref<string>(
    localStorage.getItem("lanmesh_custom_color_hex") || DEFAULT_ACCENT.primary
  );

  const themesList = computed(() => Array.from(registeredThemes.value.values()));

  const activeTheme = computed<AppThemeContract | undefined>(() => {
    return (
      registeredThemes.value.get(activeThemeId.value) ||
      registeredThemes.value.values().next().value
    );
  });

  const currentAccent = computed<AccentColorDefinition>(() => {
    if (currentAccentKey.value === "custom") {
      const hex = customColorHex.value || DEFAULT_ACCENT.primary;
      return {
        key: "custom",
        name: t("theme.customColor", { hex }),
        primary: hex,
        accent: hex,
        primaryLight: `${hex}1f`,
        lightBgGradient: [hex, hex, hex],
        darkBgGradient: ["#0B110B", "#111811", "#0D140D"],
      };
    }
    return ACCENT_PRESETS.find((p) => p.key === currentAccentKey.value) || ACCENT_PRESETS[0];
  });

  function registerTheme(theme: AppThemeContract) {
    registeredThemes.value.set(theme.id, theme);
  }

  async function switchTheme(themeId: string, fn?: AppFunctionContext) {
    if (registeredThemes.value.has(themeId)) {
      activeThemeId.value = themeId;
      localStorage.setItem("lanmesh_active_theme_id", themeId);
      const theme = registeredThemes.value.get(themeId);
      if (fn && theme?.init) {
        await theme.init(fn);
      }
    }
  }

  let isThemeListening = false;

  async function broadcastThemeChange(type: "accent" | "dark", payload: any) {
    try {
      const { emit } = await import("@tauri-apps/api/event");
      await emit(`theme-${type}-changed`, payload);
    } catch (_) {}
  }

  function setAccentKey(key: string, broadcast = true, customHex?: string) {
    currentAccentKey.value = key;
    localStorage.setItem("lanmesh_accent_key", key);
    if (customHex) {
      customColorHex.value = customHex;
      localStorage.setItem("lanmesh_custom_color_hex", customHex);
    }
    const effHex = customHex || customColorHex.value;
    applyAccentColor(key, isDarkMode.value, effHex);
    if (broadcast) {
      broadcastThemeChange("accent", { accentKey: key, isDarkMode: isDarkMode.value, customHex: effHex });
      try {
        void usePluginStore().syncThemeToDaemon();
      } catch (_) {}
    }
  }

  function setCustomColor(hex: string, broadcast = true) {
    let cleanHex = hex.trim();
    if (!cleanHex.startsWith("#")) cleanHex = `#${cleanHex}`;
    customColorHex.value = cleanHex;
    localStorage.setItem("lanmesh_custom_color_hex", cleanHex);
    setAccentKey("custom", broadcast, cleanHex);
  }

  function setDarkMode(val: boolean, broadcast = true) {
    isDarkMode.value = val;
    localStorage.setItem("lanmesh_dark_mode", val.toString());
    if (val) {
      document.documentElement.classList.add("dark", "van-theme-dark");
    } else {
      document.documentElement.classList.remove("dark", "van-theme-dark");
    }
    applyAccentColor(currentAccentKey.value, val, customColorHex.value);
    if (broadcast) {
      broadcastThemeChange("dark", { isDarkMode: val, accentKey: currentAccentKey.value, customHex: customColorHex.value });
      try {
        void usePluginStore().syncThemeToDaemon();
      } catch (_) {}
    }
  }

  function toggleDarkMode() {
    setDarkMode(!isDarkMode.value);
  }

  function init(fn?: AppFunctionContext) {
    // 确保从 localStorage 加载最新设置
    const savedAccent = localStorage.getItem("lanmesh_accent_key");
    if (savedAccent && savedAccent !== currentAccentKey.value) {
      currentAccentKey.value = savedAccent;
    }
    const savedCustomHex = localStorage.getItem("lanmesh_custom_color_hex");
    if (savedCustomHex) {
      customColorHex.value = savedCustomHex;
    }
    const savedDark = localStorage.getItem("lanmesh_dark_mode");
    if (savedDark !== null) {
      isDarkMode.value = savedDark === "true";
    }

    if (isDarkMode.value) {
      document.documentElement.classList.add("dark", "van-theme-dark");
    } else {
      document.documentElement.classList.remove("dark", "van-theme-dark");
    }
    applyAccentColor(currentAccentKey.value, isDarkMode.value, customColorHex.value);

    const current = activeTheme.value;
    if (fn && current?.init) {
      current.init(fn);
    }
    if (fn?.plugin) {
      void fn.plugin.syncThemeToDaemon(fn.devices.localDevice.endpoint);
    }

    // 跨窗口 (主窗 <-> 小窗) 实时同步强调色与暗黑模式
    if (!isThemeListening) {
      isThemeListening = true;

      // 1. Web 标准 storage 事件（同源不同 Webview 间同步）
      window.addEventListener("storage", (e) => {
        if (e.key === "lanmesh_custom_color_hex" && e.newValue) {
          customColorHex.value = e.newValue;
        }
        if (e.key === "lanmesh_accent_key" && e.newValue && e.newValue !== currentAccentKey.value) {
          setAccentKey(e.newValue, false, customColorHex.value);
        }
        if (e.key === "lanmesh_dark_mode" && e.newValue !== null) {
          const isDark = e.newValue === "true";
          if (isDark !== isDarkMode.value) {
            setDarkMode(isDark, false);
          }
        }
      });

      // 2. Tauri 多窗口事件广播（跨 WebviewWindow 瞬时同步）
      import("@tauri-apps/api/event").then(({ listen }) => {
        listen<{ accentKey: string; isDarkMode?: boolean; customHex?: string }>("theme-accent-changed", (event) => {
          if (event.payload?.customHex) {
            customColorHex.value = event.payload.customHex;
          }
          if (event.payload?.accentKey) {
            setAccentKey(event.payload.accentKey, false, event.payload.customHex);
          }
        }).catch(() => {});

        listen<{ isDarkMode: boolean; accentKey?: string }>("theme-dark-changed", (event) => {
          if (typeof event.payload?.isDarkMode === "boolean" && event.payload.isDarkMode !== isDarkMode.value) {
            setDarkMode(event.payload.isDarkMode, false);
          }
        }).catch(() => {});

        listen<{ isDarkMode: boolean; accentKey?: string }>("theme-darkmode-changed", (event) => {
          if (typeof event.payload?.isDarkMode === "boolean" && event.payload.isDarkMode !== isDarkMode.value) {
            setDarkMode(event.payload.isDarkMode, false);
          }
        }).catch(() => {});
      }).catch(() => {});
    }
  }

  return {
    registeredThemes,
    activeThemeId,
    activeTheme,
    themesList,
    isDarkMode,
    currentAccentKey,
    currentAccent,
    accentPresets: ACCENT_PRESETS,
    registerTheme,
    switchTheme,
    customColorHex,
    setAccentKey,
    setCustomColor,
    setDarkMode,
    toggleDarkMode,
    init,
  };
});
