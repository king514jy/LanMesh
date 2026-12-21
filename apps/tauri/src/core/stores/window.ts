import { defineStore, acceptHMRUpdate } from "pinia";
import { ref, computed } from "vue";
import { isMac } from "../utils/platform";

export type AppWindowMode = "main" | "mini" | "mini_player";
export type CapsuleMode = "hidden" | "capsule" | "expanded";

export const useWindowStore = defineStore("window", () => {
  const mode = ref<AppWindowMode>("main");
  const capsuleMode = ref<CapsuleMode>("hidden");
  const stagedDroppedPaths = ref<string[]>([]);
  const isCapsuleHovering = ref(false);
  const isMini = computed(() => mode.value === "mini");
  const isMiniPlayer = computed(() => mode.value === "mini_player");
  const isCapsule = computed(() => capsuleMode.value === "capsule");
  const isMiniExpanded = computed(() => capsuleMode.value === "expanded");
  let isListening = false;



  async function init() {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const currentMode = await invoke<string>("get_window_mode");
      if (currentMode === "mini" || currentMode === "main" || currentMode === "mini_player") {
        mode.value = currentMode;
      }
    } catch (_) {}

    if (!isListening) {
      isListening = true;
      try {
        const { listen } = await import("@tauri-apps/api/event");
        await listen<string>("window-mode-changed", (event) => {
          if (event.payload === "mini" || event.payload === "main" || event.payload === "mini_player") {
            mode.value = event.payload;
          }
        });
        await listen<string>("capsule-mode", (event) => {
          if (event.payload === "capsule" || event.payload === "expanded" || event.payload === "hidden") {
            capsuleMode.value = event.payload as CapsuleMode;
          }
        });
        await listen<string[]>("os-files-dropped", (event) => {
          if (event.payload && event.payload.length > 0) {
            stagedDroppedPaths.value = [...event.payload];
          }
        });
        await listen<boolean>("capsule-hover-state", (event) => {
          isCapsuleHovering.value = !!event.payload;
        });
      } catch (_) {}
    }
  }

  async function switchToMini() {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("switch_to_mini");
    } catch (e) {
      console.warn("[WindowStore] switchToMini failed:", e);
    }
  }

  async function switchToMiniPlayer() {
    const prevMode = mode.value;
    mode.value = "mini_player";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("switch_to_mini_player");
    } catch (_) {
      // 前端 Window API 无缝接管：将主窗口变形为 380x42 并层叠于任务栏左下角（macOS 为右上角菜单栏下方）
      try {
        const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
        const { LogicalSize, LogicalPosition, currentMonitor } = await import("@tauri-apps/api/window");
        const win = getCurrentWebviewWindow();

        if (prevMode === "main") {
          if (await win.isMaximized()) {
            await win.unmaximize();
          }
        }

        const playerW = 380;
        const playerH = 42;
        const playerSize = new LogicalSize(playerW, playerH);
        try {
          await win.setShadow(false);
        } catch (_) {}
        await win.setResizable(false);
        await win.setAlwaysOnTop(true);
        await win.setMinSize(playerSize);
        await win.setMaxSize(playerSize);
        await win.setSize(playerSize);

        const mon = await currentMonitor();
        if (mon) {
          const scale = mon.scaleFactor;
          const screenW = mon.size.width / scale;
          const screenH = mon.size.height / scale;
          const originX = mon.position.x / scale;
          const originY = mon.position.y / scale;
          // Windows: 高度 42px 略小于 48px 任务栏，左侧留 12px 边距，上下各留 3px 居中叠放；macOS: 右上角菜单栏正下方
          const targetX = isMac ? originX + screenW - playerW - 16 : originX + 12;
          const targetY = isMac ? originY + 32 : originY + screenH - playerH - 3;
          await win.setPosition(new LogicalPosition(targetX, targetY));
        }
        await win.show();
      } catch (err) {
        console.warn("[WindowStore] switchToMiniPlayer fallback failed:", err);
      }
    }
  }

  async function switchToMain() {
    mode.value = "main";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("switch_to_main");
    } catch (e) {
      console.warn("[WindowStore] switchToMain failed:", e);
    }
  }

  async function toggleMini() {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("toggle_mini_window");
    } catch (e) {
      console.warn("[WindowStore] toggleMini failed:", e);
    }
  }

  async function toggleMain() {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("toggle_main_window");
    } catch (e) {
      console.warn("[WindowStore] toggleMain failed:", e);
    }
  }

  async function showMini() {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("show_mini_window");
    } catch (e) {
      console.warn("[WindowStore] showMini failed:", e);
    }
  }

  async function showMain() {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("show_main_window");
    } catch (e) {
      console.warn("[WindowStore] showMain failed:", e);
    }
  }

  async function hideWindow() {
    try {
      const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
      const win = getCurrentWebviewWindow();
      if (win.label === "main") {
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("hide_main_window");
        return;
      }
      if (win.label === "mini") {
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("close_mini_window");
        return;
      }
      await win.hide();
    } catch (_) {
      try {
        const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
        await getCurrentWebviewWindow().hide();
      } catch (_) {}
    }
  }

  async function showCapsule() {
    capsuleMode.value = "capsule";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("show_capsule_window");
    } catch (e) {
      console.warn("[WindowStore] showCapsule failed:", e);
    }
  }

  async function expandMiniWindow() {
    capsuleMode.value = "expanded";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("expand_mini_window");
    } catch (e) {
      console.warn("[WindowStore] expandMiniWindow failed:", e);
    }
  }

  async function hideCapsule() {
    capsuleMode.value = "hidden";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("hide_capsule_window");
    } catch (e) {
      console.warn("[WindowStore] hideCapsule failed:", e);
    }
  }

  async function closeMini() {
    capsuleMode.value = "hidden";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("close_mini_window");
    } catch (e) {
      console.warn("[WindowStore] closeMini failed:", e);
      await hideWindow();
    }
  }

  async function consumeDroppedPaths(): Promise<string[]> {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const paths = await invoke<string[]>("consume_staged_dropped_paths");
      if (paths && paths.length > 0) {
        stagedDroppedPaths.value = [];
        return paths;
      }
    } catch (_) {}
    const local = [...stagedDroppedPaths.value];
    stagedDroppedPaths.value = [];
    return local;
  }

  return {
    mode,
    capsuleMode,
    stagedDroppedPaths,
    isCapsuleHovering,
    isMini,
    isMiniPlayer,
    isCapsule,
    isMiniExpanded,
    init,
    switchToMini,
    switchToMiniPlayer,
    switchToMain,
    showMini,
    showMain,
    toggleMini,
    toggleMain,
    showCapsule,
    expandMiniWindow,
    hideCapsule,
    closeMini,
    hideWindow,
    consumeDroppedPaths,
  };
});

if (import.meta.hot) {
  import.meta.hot.accept(acceptHMRUpdate(useWindowStore, import.meta.hot));
}
