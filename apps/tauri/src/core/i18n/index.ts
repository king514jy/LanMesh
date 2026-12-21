import { ref, computed } from "vue";
import zhCN from "./locales/zh-CN";
import enUS from "./locales/en-US";

export type SupportedLocale = "zh-CN" | "en-US";
export type LanguagePreference = "auto" | "zh-CN" | "en-US";

const SAVED_LANG_KEY = "lanmesh_language_preference";

// 用户偏好：auto / zh-CN / en-US
export const languagePreference = ref<LanguagePreference>(
  (localStorage.getItem(SAVED_LANG_KEY) as LanguagePreference) || "auto"
);

// 系统检测语言
function getSystemLocale(): SupportedLocale {
  if (typeof navigator !== "undefined" && navigator.language) {
    const lang = navigator.language.toLowerCase();
    if (lang.startsWith("zh")) return "zh-CN";
  }
  return "en-US";
}

// 实际生效的当前语言
export const currentLocale = computed<SupportedLocale>(() => {
  if (languagePreference.value === "auto") {
    return getSystemLocale();
  }
  return languagePreference.value;
});

// 设置语言
export function setLanguagePreference(pref: LanguagePreference) {
  languagePreference.value = pref;
  try {
    localStorage.setItem(SAVED_LANG_KEY, pref);
  } catch (_) {}
}

export function getLanguagePreference(): LanguagePreference {
  return languagePreference.value;
}

const dictionaries: Record<SupportedLocale, any> = {
  "zh-CN": zhCN,
  "en-US": enUS,
};

function resolveKey(dict: any, keys: string[]): string | null {
  let cur: any = dict;
  for (const k of keys) {
    if (cur && typeof cur === "object" && k in cur) {
      cur = cur[k];
    } else {
      return null;
    }
  }
  return typeof cur === "string" ? cur : null;
}

function formatParams(text: string, params?: Record<string, string | number>): string {
  if (!params) return text;
  let res = text;
  for (const [pk, pv] of Object.entries(params)) {
    res = res.replace(new RegExp(`{${pk}}`, "g"), String(pv));
  }
  return res;
}

// 国际化翻译函数：支持点路径 "album.mapAtlas"，支持变量替换
export function t(path: string, params?: Record<string, string | number>): string {
  const locale = currentLocale.value;
  const keys = path.split(".");
  const dict = dictionaries[locale] || dictionaries["zh-CN"];
  const cur = resolveKey(dict, keys) ?? resolveKey(dictionaries["zh-CN"], keys);

  if (cur === null) {
    return path;
  }

  return formatParams(cur, params);
}

/**
 * 为独立皮肤包创建作用域 i18n 实例：
 * 优先从皮肤自身词典解析，未命中时自动回退至 core 公共词典。
 */
export function createScopedI18n(scopedDicts: Record<SupportedLocale, Record<string, any>>) {
  function scopedT(path: string, params?: Record<string, string | number>): string {
    const locale = currentLocale.value;
    const keys = path.split(".");
    const dict = scopedDicts[locale] || scopedDicts["zh-CN"];
    const cur = resolveKey(dict, keys) ?? resolveKey(scopedDicts["zh-CN"], keys);
    if (cur !== null) {
      return formatParams(cur, params);
    }
    return t(path, params);
  }

  return function useScopedI18n() {
    return {
      t: scopedT,
      currentLocale,
      languagePreference,
      setLanguagePreference,
      getSystemLocale,
      primeVueLocales,
    };
  };
}

// PrimeVue 官方标准 Locale 字典
export const primeVueLocales = {
  "zh-CN": {
    startsWith: "以...开始",
    contains: "包含",
    notContains: "不包含",
    endsWith: "以...结尾",
    equals: "等于",
    notEquals: "不等于",
    noFilter: "无过滤器",
    clear: "清除",
    apply: "应用",
    accept: "确定",
    reject: "取消",
    choose: "选择",
    upload: "上传",
    cancel: "取消",
    dayNames: ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"],
    dayNamesShort: ["周日", "周一", "周二", "周三", "周四", "周五", "周六"],
    dayNamesMin: ["日", "一", "二", "三", "四", "五", "六"],
    monthNames: ["一月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "十一月", "十二月"],
    monthNamesShort: ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    today: "今天",
    emptyFilterMessage: "未找到匹配结果",
    emptyMessage: "暂无可用数据",
  },
  "en-US": {
    startsWith: "Starts with",
    contains: "Contains",
    notContains: "Not contains",
    endsWith: "Ends with",
    equals: "Equals",
    notEquals: "Not equals",
    noFilter: "No Filter",
    clear: "Clear",
    apply: "Apply",
    accept: "Yes",
    reject: "No",
    choose: "Choose",
    upload: "Upload",
    cancel: "Cancel",
    dayNames: ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    dayNamesShort: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    dayNamesMin: ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
    monthNames: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    monthNamesShort: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    today: "Today",
    emptyFilterMessage: "No results found",
    emptyMessage: "No available options",
  },
};

export function useI18n() {
  return {
    t,
    currentLocale,
    languagePreference,
    setLanguagePreference,
    getSystemLocale,
    primeVueLocales,
  };
}
