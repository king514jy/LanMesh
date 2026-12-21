import { t } from "../i18n";

/**
 * 平台识别与快捷键显示工具（纯 UI 表现层辅助，不涉及任何业务数据）
 *
 * 约定：应用内快捷键使用抽象修饰键 `Mod`
 *   - macOS：Mod = ⌘ Command
 *   - Windows / Linux：Mod = Ctrl
 */

export const isMac: boolean = (() => {
  if (typeof navigator === "undefined") return false;
  const uaDataPlatform = (navigator as any).userAgentData?.platform as string | undefined;
  const platform = uaDataPlatform || navigator.platform || "";
  return /mac|iphone|ipad|ipod/i.test(platform) || /Mac OS X/i.test(navigator.userAgent);
})();

/** 当前平台的主修饰键显示名 */
export const modKeyLabel: string = isMac ? "⌘" : "Ctrl";

/** 判断键盘/鼠标事件是否按下了当前平台的主修饰键（mac: ⌘，其他: Ctrl） */
export function isModKey(e: KeyboardEvent | MouseEvent): boolean {
  return isMac ? e.metaKey : e.ctrlKey;
}

/**
 * 判断滚轮事件是否为「缩放手势」
 * - Windows / Linux：Ctrl + 滚轮
 * - macOS：⌘ + 滚轮，或触控板双指捏合（WebKit 会以 ctrlKey=true 的 wheel 事件上报）
 */
export function isZoomWheel(e: WheelEvent): boolean {
  return isMac ? e.metaKey || e.ctrlKey : e.ctrlKey;
}

const MAC_KEY_MAP: Record<string, string> = {
  mod: "⌘",
  cmd: "⌘",
  command: "⌘",
  meta: "⌘",
  win: "⌘",
  super: "⌘",
  ctrl: "⌃",
  control: "⌃",
  alt: "⌥",
  option: "⌥",
  shift: "⇧",
  enter: "↩",
  esc: "Esc",
  backspace: "⌫",
  delete: "⌦",
};

const OTHER_KEY_MAP: Record<string, string> = {
  mod: "Ctrl",
  cmd: "Win",
  command: "Win",
  meta: "Win",
  super: "Win",
  control: "Ctrl",
  option: "Alt",
};

/**
 * 将快捷键描述（如 "Mod+=", "Ctrl+Alt+A", "Mod+Wheel"）拆分为当前平台的显示片段
 * 例：mac 下 "Mod+0" => ["⌘", "0"]；Windows 下 => ["Ctrl", "0"]
 */
export function formatHotkeyParts(combo: string): string[] {
  if (!combo) return [];
  const map = isMac ? MAC_KEY_MAP : OTHER_KEY_MAP;
  return combo
    .split("+")
    .map((raw) => raw.trim())
    .filter(Boolean)
    .map((token) => {
      const lower = token.toLowerCase();
      if (lower === "wheel") return t("platform.wheel");
      if (lower === "click") return t("platform.click");
      return map[lower] ?? token;
    });
}

/** 将快捷键描述格式化为单行显示文本（mac: "⌘0"，其他: "Ctrl + 0"） */
export function formatHotkey(combo: string): string {
  const parts = formatHotkeyParts(combo);
  return isMac ? parts.join("") : parts.join(" + ");
}
