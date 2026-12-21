import { definePreset, palette, updatePrimaryPalette } from "@primevue/themes";
import Aura from "@primevue/themes/aura";
import { natureT } from "./i18n";

export interface AccentColorDefinition {
  key: string;
  name: string;
  primary: string;
  accent: string;
  primaryLight: string;
  lightBgGradient: [string, string, string];
  darkBgGradient: [string, string, string];
}

export const NatureTypographyTokens = {
  xs: "14px",     // 辅助说明、状态角标、元数据、微提示（全局物理底线，严禁低于 14px）
  sm: "14px",     // 次级正文、列表副标题、属性键值、表单提示
  base: "15px",   // 核心正文、常规按钮文字、输入框正文、标准卡片内容
  md: "16px",     // 卡片标题、二级模块标题、区块标题
  lg: "18px",     // 一级模块标题、导航栏标题、弹窗顶栏
  xl: "20px",     // 大标题、关键统计数值
  "2xl": "24px",  // 巨幕主标题、展示型大字
};

export const DEFAULT_ACCENT: AccentColorDefinition = {
  key: "crab",
  get name() { return natureT("accents.crab"); },
  primary: "#0055FB",
  accent: "#6196FC",
  primaryLight: "#E6EEFF",
  lightBgGradient: ["#EBF1FF", "#F7FAFF", "#EFF4FF"],
  darkBgGradient: ["#090F20", "#10182C", "#0C1324"],
};

export const ACCENT_PRESETS: AccentColorDefinition[] = [
  DEFAULT_ACCENT,
  // 第一行：自然与冷色系 (6个)
  {
    key: "emerald",
    get name() { return natureT("accents.emerald"); },
    primary: "#5E9142",
    accent: "#8CC462",
    primaryLight: "#EAF4E6",
    lightBgGradient: ["#EBF1EA", "#F7FAF6", "#EFF4ED"],
    darkBgGradient: ["#0B110B", "#111811", "#0D140D"],
  },
  {
    key: "mint",
    get name() { return natureT("accents.mint"); },
    primary: "#65A30D",
    accent: "#A3E635",
    primaryLight: "#ECFCCB",
    lightBgGradient: ["#F3F8EA", "#FAFCF6", "#F4F9EC"],
    darkBgGradient: ["#0E140A", "#141C0E", "#0F160C"],
  },
  {
    key: "cyan",
    get name() { return natureT("accents.cyan"); },
    primary: "#0D9488",
    accent: "#2DD4BF",
    primaryLight: "#CCFBF1",
    lightBgGradient: ["#EAF5F3", "#F7FBFA", "#EEF7F5"],
    darkBgGradient: ["#0A1312", "#0F1C1A", "#0C1614"],
  },
  {
    key: "ocean",
    get name() { return natureT("accents.ocean"); },
    primary: "#2563EB",
    accent: "#60A5FA",
    primaryLight: "#EFF6FF",
    lightBgGradient: ["#EBF2FD", "#F8FAFC", "#F0F5FD"],
    darkBgGradient: ["#0B111F", "#10182C", "#0D1322"],
  },
  {
    key: "indigo",
    get name() { return natureT("accents.indigo"); },
    primary: "#4F46E5",
    accent: "#818CF8",
    primaryLight: "#EEF2FF",
    lightBgGradient: ["#EEF0FD", "#F8F9FE", "#F1F3FD"],
    darkBgGradient: ["#0D0D1F", "#13132B", "#0F0F22"],
  },
  {
    key: "violet",
    get name() { return natureT("accents.violet"); },
    primary: "#7C3AED",
    accent: "#A78BFA",
    primaryLight: "#F5F3FF",
    lightBgGradient: ["#F3EDFD", "#FAF7FE", "#F5EFFE"],
    darkBgGradient: ["#120D20", "#19132D", "#140F24"],
  },

  // 第二行：温暖与中性色系 (6个)
  {
    key: "rose",
    get name() { return natureT("accents.rose"); },
    primary: "#E11D48",
    accent: "#FB7185",
    primaryLight: "#FFE4E6",
    lightBgGradient: ["#FDF0F3", "#FFF7F8", "#FDF2F4"],
    darkBgGradient: ["#1D0B10", "#261017", "#1E0D13"],
  },
  {
    key: "crimson",
    get name() { return natureT("accents.crimson"); },
    primary: "#DC2626",
    accent: "#F87171",
    primaryLight: "#FEE2E2",
    lightBgGradient: ["#FDF1F1", "#FFF9F9", "#FDF3F3"],
    darkBgGradient: ["#1C0B0B", "#251010", "#1E0C0C"],
  },
  {
    key: "amber",
    get name() { return natureT("accents.amber"); },
    primary: "#D97706",
    accent: "#FBBF24",
    primaryLight: "#FEF3C7",
    lightBgGradient: ["#FEF3E7", "#FFFBF5", "#FDF6EE"],
    darkBgGradient: ["#1B1009", "#24160E", "#1D120B"],
  },
  {
    key: "yellow",
    get name() { return natureT("accents.yellow"); },
    primary: "#CA8A04",
    accent: "#FACC15",
    primaryLight: "#FEF9C3",
    lightBgGradient: ["#FEF9EE", "#FFFDF5", "#FEFAEF"],
    darkBgGradient: ["#1A1409", "#231B0E", "#1C160B"],
  },
  {
    key: "mocha",
    get name() { return natureT("accents.mocha"); },
    primary: "#785942",
    accent: "#A67C52",
    primaryLight: "#F5EBE1",
    lightBgGradient: ["#F7F3EE", "#FAF8F5", "#F6F2EC"],
    darkBgGradient: ["#14100E", "#1B1613", "#161210"],
  },
  {
    key: "slate",
    get name() { return natureT("accents.slate"); },
    primary: "#475569",
    accent: "#94A3B8",
    primaryLight: "#F1F5F9",
    lightBgGradient: ["#EEF0F2", "#F8F9FA", "#F1F3F5"],
    darkBgGradient: ["#0C0E12", "#12151B", "#0E1015"],
  },
];

// 辅助函数：根据 16 进制颜色计算明亮变体与柔和浅色
function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace("#", "");
  const num = parseInt(clean.length === 3 ? clean.split("").map(c => c + c).join("") : clean, 16);
  return [(num >> 16) & 255, (num >> 8) & 255, num & 255];
}

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  return `#${clamp(r).toString(16).padStart(2, "0")}${clamp(g).toString(16).padStart(2, "0")}${clamp(b).toString(16).padStart(2, "0")}`;
}

function deriveAccentPalette(hex: string): AccentColorDefinition {
  const [r, g, b] = hexToRgb(hex);
  // 计算柔和副色 (微偏亮)
  const accent = rgbToHex(
    r + (255 - r) * 0.28,
    g + (255 - g) * 0.28,
    b + (255 - b) * 0.28
  );
  // 计算极浅色 (用于卡片高亮背景)
  const primaryLight = rgbToHex(
    r + (255 - r) * 0.90,
    g + (255 - g) * 0.90,
    b + (255 - b) * 0.90
  );
  // 浅色模式背景三段微渐变
  const bg0 = rgbToHex(r + (255 - r) * 0.94, g + (255 - g) * 0.94, b + (255 - b) * 0.94);
  const bg1 = rgbToHex(r + (255 - r) * 0.98, g + (255 - g) * 0.98, b + (255 - b) * 0.98);
  const bg2 = rgbToHex(r + (255 - r) * 0.95, g + (255 - g) * 0.95, b + (255 - b) * 0.95);

  return {
    key: "custom",
    get name() { return natureT("theme.customColor"); },
    primary: hex,
    accent,
    primaryLight,
    lightBgGradient: [bg0, bg1, bg2],
    darkBgGradient: ["#0B110B", "#111811", "#0D140D"],
  };
}

export function applyAccentColor(accentKey: string, isDarkMode: boolean, customHex?: string) {
  let preset: AccentColorDefinition;
  if (accentKey === "custom" && customHex) {
    preset = deriveAccentPalette(customHex);
  } else {
    preset = ACCENT_PRESETS.find((p) => p.key === accentKey) || ACCENT_PRESETS[0];
  }

  // 1. 调用 PrimeVue 官方动态调色板 API
  try {
    const pal = palette(preset.primary);
    updatePrimaryPalette(pal);
  } catch (_) {}

  // 2. 注入全局 CSS 变量与 Tailwind 绑定
  const primaryLight = isDarkMode ? `${preset.primary}26` : preset.primaryLight;
  const primaryGlow = `${preset.primary}38`;
  const bgGradient = isDarkMode
    ? `radial-gradient(ellipse at 85% 0%, ${preset.primary}38 0%, transparent 60%), radial-gradient(ellipse at 15% 100%, ${preset.accent}30 0%, transparent 55%), radial-gradient(ellipse at 50% 50%, ${preset.primary}18 0%, transparent 65%), linear-gradient(135deg, #090c12 0%, #0d121c 50%, #07090f 100%)`
    : `radial-gradient(circle at 10% 12%, ${preset.primary}30 0%, transparent 55%), radial-gradient(circle at 90% 88%, ${preset.accent}35 0%, transparent 55%), radial-gradient(circle at 45% 45%, ${preset.primary}15 0%, transparent 60%), radial-gradient(circle at 50% 50%, #ffffff50 0%, transparent 70%), linear-gradient(135deg, ${preset.lightBgGradient[0]} 0%, ${preset.lightBgGradient[1]} 50%, ${preset.lightBgGradient[2]} 100%)`;

  const root = document.documentElement;
  root.style.setProperty("--theme-primary", preset.primary);
  root.style.setProperty("--theme-accent", preset.accent);
  root.style.setProperty("--theme-primary-light", primaryLight);
  root.style.setProperty("--theme-primary-glow", primaryGlow);
  root.style.setProperty("--theme-primary-10", `${preset.primary}1A`);
  root.style.setProperty("--theme-primary-15", `${preset.primary}26`);
  root.style.setProperty("--theme-primary-20", `${preset.primary}33`);
  root.style.setProperty("--theme-primary-30", `${preset.primary}4D`);
  root.style.setProperty("--theme-primary-40", `${preset.primary}66`);
  root.style.setProperty("--theme-bg-gradient", bgGradient);
  root.style.setProperty("--font-size-xs", NatureTypographyTokens.xs);
  root.style.setProperty("--font-size-sm", NatureTypographyTokens.sm);
  root.style.setProperty("--font-size-base", NatureTypographyTokens.base);
  root.style.setProperty("--font-size-md", NatureTypographyTokens.md);
  root.style.setProperty("--font-size-lg", NatureTypographyTokens.lg);
  root.style.setProperty("--font-size-xl", NatureTypographyTokens.xl);
  root.style.setProperty("--font-size-2xl", NatureTypographyTokens["2xl"]);

  // 3. 动态样式标签补全（仅注入全局布局背景与字体，零侵入组件本身）
  let styleEl = document.getElementById("lanmesh-theme-dynamic-styles");
  if (!styleEl) {
    styleEl = document.createElement("style");
    styleEl.id = "lanmesh-theme-dynamic-styles";
    document.head.appendChild(styleEl);
  }

  styleEl.innerHTML = `
    :root {
      --theme-primary: ${preset.primary};
      --theme-accent: ${preset.accent};
      --theme-primary-light: ${primaryLight};
      --theme-primary-glow: ${primaryGlow};
      --theme-primary-10: ${preset.primary}1A;
      --theme-primary-15: ${preset.primary}26;
      --theme-primary-20: ${preset.primary}33;
      --theme-primary-30: ${preset.primary}4D;
      --theme-primary-40: ${preset.primary}66;
      --theme-bg-gradient: ${bgGradient};
      --font-size-xs: ${NatureTypographyTokens.xs};
      --font-size-sm: ${NatureTypographyTokens.sm};
      --font-size-base: ${NatureTypographyTokens.base};
      --font-size-md: ${NatureTypographyTokens.md};
      --font-size-lg: ${NatureTypographyTokens.lg};
      --font-size-xl: ${NatureTypographyTokens.xl};
      --font-size-2xl: ${NatureTypographyTokens["2xl"]};
    }
    html, body, #app, .p-component, .p-drawer, .p-dialog, .p-popover, .p-tooltip, button, input, select, textarea {
      font-family: "Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif !important;
    }
    .pi, [class*="pi-"], .p-button-icon {
      font-family: primeicons !important;
    }
    .theme-window-bg {
      background: ${bgGradient} !important;
    }
    input[type="checkbox"], input[type="radio"] {
      accent-color: ${preset.primary} !important;
    }
  `;
}

export const NatureGreenPreset = definePreset(Aura, {
  semantic: {
    primary: palette(DEFAULT_ACCENT.primary),
    borderRadius: {
      none: "0",
      xs: "6px",
      sm: "8px",
      md: "10px",
      lg: "12px",
      xl: "16px",
    },
    formField: {
      borderRadius: "12px",
    },
  },
});

export const NatureTokens = {
  colors: {
    primary: DEFAULT_ACCENT.primary,
    accent: DEFAULT_ACCENT.accent,
    primaryLight: DEFAULT_ACCENT.primaryLight,
    surfaceLight: "#EFF4FF",
    surfaceDark: "#10182C",
  },
  typography: NatureTypographyTokens,
  card: {
    borderRadius: "1rem", // 16px
  },
};
