<template>
  <ContextMenu ref="cm" :model="menuItems" class="text-xs select-none">
    <template #item="{ item, props }">
      <a
        v-bind="props.action"
        class="flex items-center justify-between gap-4"
        :class="item.disabled ? 'opacity-50 cursor-not-allowed pointer-events-none' : ''"
        :title="item.disabledReason || undefined"
      >
        <span class="flex items-center gap-2 min-w-0">
          <span v-if="item.icon" :class="item.icon" class="p-contextmenu-item-icon" />
          <span class="p-contextmenu-item-label truncate">{{ item.label }}</span>
        </span>
        <span
          v-if="item.pluginName"
          class="text-[11px] px-1.5 py-0.5 rounded-md bg-black/[0.05] dark:bg-white/[0.08] text-slate-500 dark:text-slate-400 shrink-0 font-normal"
        >
          {{ item.badgeText || item.pluginName }}
        </span>
      </a>
    </template>
  </ContextMenu>
</template>

<script setup lang="ts">
import { ref } from "vue";
import ContextMenu from "primevue/contextmenu";
import { useToast } from "primevue/usetoast";
import type { FileItemModel, MatchedPluginFileAction } from "../../../../core/types";
import { isAudioFile, isVideoFile } from "../../../../core/utils/mime";
import { useNatureI18n } from "../i18n";
import { useExplorerStore } from "../../../../core/stores/explorer";
import { usePluginStore } from "../../../../core/stores/plugin";
import { useDeviceStore } from "../../../../core/stores/device";

const { t } = useNatureI18n();
const explorerStore = useExplorerStore();
const pluginStore = usePluginStore();
const deviceStore = useDeviceStore();

function resolvePluginPrimeIcon(icon?: string | null): string {
  const raw = (icon || "").trim();
  if (!raw) return "pi pi-box";
  if (raw.startsWith("pi ")) return raw;
  const map: Record<string, string> = {
    pencil: "pi pi-pencil",
    edit: "pi pi-pencil",
    image: "pi pi-image",
    sliders: "pi pi-sliders-h",
    wand: "pi pi-sparkles",
    scissors: "pi pi-sliders-v",
    file: "pi pi-file-edit",
    puzzle: "pi pi-box",
  };
  return map[raw.toLowerCase()] || "pi pi-box";
}

const emit = defineEmits<{
  (e: "open", file: FileItemModel, contextFiles?: FileItemModel[]): void;
  (e: "send", file: FileItemModel): void;
  (e: "download", file: FileItemModel): void;
  (e: "delete", file: FileItemModel): void;
  (e: "viewDetails", file: FileItemModel): void;
  (e: "playNext", file: FileItemModel): void;
  (e: "enqueue", file: FileItemModel): void;
  (e: "matchLyrics", file: FileItemModel): void;
  (e: "matchPoster", file: FileItemModel): void;
  (e: "viewMovieDetails", file: FileItemModel): void;
}>();

const toast = useToast();
const cm = ref();
const targetFile = ref<FileItemModel | null>(null);
const menuItems = ref<any[]>([]);

function buildDynamicMenuItems(file: FileItemModel, burstGroupFiles?: FileItemModel[]) {
  const items: any[] = [];

  // A. 类型专属顶部插槽 (Specialized Actions Slot)
  if (isAudioFile(file.name, file.mime_type)) {
    // 1. 立即播放
    items.push({
      label: t("player.play"),
      icon: "pi pi-play",
      command: () => emit("open", file),
    });

    // 2. 下一首播放
    items.push({
      label: t("player.next"),
      icon: "pi pi-step-forward",
      command: () => emit("playNext", file),
    });

    // 3. 加入播放队列
    items.push({
      label: t("common.all"),
      icon: "pi pi-list",
      command: () => emit("enqueue", file),
    });

    // 4. 查看音乐详情
    items.push({
      label: t("common.details"),
      icon: "pi pi-info-circle",
      command: () => emit("viewDetails", file),
    });
  } else {
    // 通用文件打开预览
    items.push({
      label: t("contextMenu.open"),
      icon: "pi pi-eye",
      command: () => emit("open", file),
    });

    if (burstGroupFiles && burstGroupFiles.length >= 2) {
      items.push({
        label: `查看连拍 (${burstGroupFiles.length} 张)`,
        icon: "pi pi-images",
        command: () => emit("open", file, burstGroupFiles),
      });
    }

    if (isVideoFile(file.name, file.mime_type)) {
      items.push({
        label: t("contextMenuExt.viewMovieDetail"),
        icon: "pi pi-info-circle",
        command: () => emit("viewMovieDetails", file),
      });
      items.push({
        label: t("contextMenuExt.matchPoster"),
        icon: "pi pi-image",
        command: () => emit("matchPoster", file),
      });
    }
  }

  // 插件声明的文件关联动作（支持本机、局域网远端及外部挂载存储：可写回写 / 只读另存或置灰）
  const selectedDevice = deviceStore.selectedDevice;
  const activeMount = explorerStore.activeMount;
  const isMountFile = Boolean(file.mount_id || activeMount);
  const mountId = file.mount_id || activeMount?.mount_id;
  const isLocal = !isMountFile && (!selectedDevice || selectedDevice.is_local === true);
  const isWritable = isMountFile
    ? activeMount
      ? !activeMount.is_readonly
      : file.is_writable !== false
    : isLocal
      ? true
      : explorerStore.isWritable;
  const matchedPluginActions: MatchedPluginFileAction[] = pluginStore.getFileActionsForFile(
    file,
    "context_menu",
    isLocal,
    isWritable
  );
  for (const matched of matchedPluginActions) {
    const badgeText = matched.disabled
      ? t("contextMenuExt.pluginReadonlyUnwritable", { name: matched.plugin_name })
      : matched.is_readonly_remote
        ? t("contextMenuExt.pluginReadonly", { name: matched.plugin_name })
        : matched.plugin_name;
    items.push({
      label: matched.action.label,
      pluginName: matched.plugin_name,
      badgeText,
      disabled: matched.disabled === true,
      disabledReason: matched.disabled_reason,
      icon: resolvePluginPrimeIcon(matched.action.icon),
      command: async () => {
        if (matched.disabled) return;
        const sourceEndpoint = isMountFile ? undefined : selectedDevice?.endpoint;
        const fileUrl = !isLocal
          ? explorerStore.getFileStreamUrl(file, selectedDevice)
          : undefined;
        if (!isLocal) {
          toast.add({
            severity: "info",
            summary: isMountFile ? t("contextMenuExt.fetchingMountFile") : t("contextMenuExt.preparingLanFile"),
            detail: t("contextMenuExt.openingWithPlugin", { plugin: matched.plugin_name, file: file.name }),
            life: 2200,
          });
        }
        const res = await pluginStore.triggerFileAction(matched, file, {
          surface: "context_menu",
          fileUrl,
          sourceEndpoint,
          localDaemonEndpoint: deviceStore.localDevice?.endpoint,
          isRemote: !isLocal,
          isReadonly: !isLocal && !isWritable,
          remoteFilePath: !isLocal ? file.path : undefined,
          mountId,
          dirPath: isMountFile ? explorerStore.currentPath || "/" : undefined,
        });
        if (!res.success) {
          toast.add({
            severity: "warn",
            summary: t("contextMenuExt.launchPluginFailed", { plugin: matched.plugin_name }),
            detail: res.message,
            life: 3000,
          });
        }
      },
    });
  }

  items.push({ separator: true });

  // B. 全局通用底层文件操作 (Universal File Operations)
  items.push(
    {
      label: t("titleBar.quickTransfer"),
      icon: "pi pi-send",
      command: () => emit("send", file),
    },
    {
      label: t("contextMenu.download"),
      icon: "pi pi-download",
      command: () => emit("download", file),
    },
    {
      separator: true,
    },
    {
      label: t("contextMenu.copyPath"),
      icon: "pi pi-copy",
      command: async () => {
        await navigator.clipboard.writeText(file.path);
        toast.add({
          severity: "success",
          summary: t("common.copy"),
          detail: file.path,
          life: 2000,
        });
      },
    },
    {
      label: t("contextMenu.openInExplorer"),
      icon: "pi pi-folder-open",
      command: async () => {
        try {
          const ok = await explorerStore.revealInExplorer(file.path);
          if (!ok) {
            const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
            await revealItemInDir(file.path);
          }
        } catch (_) {
          toast.add({
            severity: "info",
            summary: t("common.details"),
            detail: file.path,
            life: 3000,
          });
        }
      },
    },
    {
      separator: true,
    },
    {
      label: t("common.delete"),
      icon: "pi pi-trash",
      class: "text-rose-500",
      command: () => emit("delete", file),
    }
  );

  return items;
}

function show(event: MouseEvent, file: FileItemModel, burstGroupFiles?: FileItemModel[]) {
  targetFile.value = file;
  menuItems.value = buildDynamicMenuItems(file, burstGroupFiles);
  cm.value.show(event);
}

defineExpose({
  show,
});
</script>
