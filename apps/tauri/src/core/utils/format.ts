import { t } from "../i18n";

export function formatBytes(bytes: number, decimals = 1): string {
  if (!bytes || bytes <= 0) return "0 B";
  const k = 1024;
  const dm = decimals < 0 ? 0 : decimals;
  const sizes = ["B", "KB", "MB", "GB", "TB", "PB"];
  const i = Math.floor(Math.log(bytes) / Math.log(k));
  return `${parseFloat((bytes / Math.pow(k, i)).toFixed(dm))} ${sizes[i]}`;
}

export function formatDate(timestamp: number): string {
  if (!timestamp) return "-";
  const ms = timestamp > 10000000000 ? timestamp : timestamp * 1000;
  const date = new Date(ms);
  const now = new Date();
  
  const isToday =
    date.getDate() === now.getDate() &&
    date.getMonth() === now.getMonth() &&
    date.getFullYear() === now.getFullYear();

  const pad = (n: number) => n.toString().padStart(2, "0");
  const timeStr = `${pad(date.getHours())}:${pad(date.getMinutes())}`;

  if (isToday) {
    return t("format.todayTime", { time: timeStr });
  }

  const year = date.getFullYear() === now.getFullYear() ? "" : `${date.getFullYear()}-`;
  const month = pad(date.getMonth() + 1);
  const day = pad(date.getDate());

  return `${year}${month}-${day} ${timeStr}`;
}

export function formatSpeed(bytesPerSec: number): string {
  return `${formatBytes(bytesPerSec)}/s`;
}

export function extractFileName(fullPath: string): string {
  if (!fullPath) return "";
  const parts = fullPath.replace(/\\/g, "/").split("/");
  return parts.filter(Boolean).pop() || fullPath;
}

/**
 * 判断是否为磁盘驱动器根目录（如 "C:", "C:\", "D:/", "E:\\" 等）
 */
export function isDriveRoot(path: string): boolean {
  if (!path) return false;
  return /^[a-zA-Z]:[\\/]*$/.test(path.trim());
}

/**
 * 格式化共享文件夹显示名称
 * 若为盘符根目录（如 D:\），友好显示为 "本地磁盘 (D:)"，避免与副标题绝对路径 D:\ 造成"两个D"的重复与突兀感
 */
export function formatShareDisplayName(path: string, customName?: string): string {
  const trimmedPath = (path || "").trim();
  const trimmedName = (customName || "").trim();

  // 若用户有明确自定义的非盘符别名/名称，优先展示
  if (trimmedName && !isDriveRoot(trimmedName) && trimmedName !== trimmedPath) {
    return trimmedName;
  }

  // Windows 磁盘盘符根目录
  if (isDriveRoot(trimmedPath) || isDriveRoot(trimmedName)) {
    const raw = trimmedPath || trimmedName;
    const driveLetter = raw[0].toUpperCase();
    return t("format.localDisk", { drive: driveLetter });
  }

  // Unix/Linux 根目录
  if (trimmedPath === "/" || trimmedPath === "\\") {
    return t("format.systemRoot");
  }

  return extractFileName(trimmedPath) || trimmedName || trimmedPath;
}
