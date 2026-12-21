import { createScopedI18n } from "../../../core/i18n";
import zhCN from "./locales/zh-CN";
import enUS from "./locales/en-US";

export const useNatureI18n = createScopedI18n({
  "zh-CN": zhCN,
  "en-US": enUS,
});

export function natureT(path: string, params?: Record<string, string | number>): string {
  return useNatureI18n().t(path, params);
}
