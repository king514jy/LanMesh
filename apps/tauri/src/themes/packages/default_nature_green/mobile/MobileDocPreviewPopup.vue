<template>
  <van-popup
    :show="show"
    position="bottom"
    class="h-screen w-screen !max-w-none overflow-hidden"
    @update:show="emit('update:show', $event)"
  >
    <div class="flex flex-col h-full w-full bg-white text-slate-800">
      <!-- 顶部栏 -->
      <div
        class="shrink-0 flex items-center justify-between gap-2 px-3.5 py-2.5 border-b border-slate-200 bg-white"
        style="padding-top: max(10px, env(safe-area-inset-top));"
      >
        <div class="min-w-0 flex-1">
          <div class="text-xs font-bold text-slate-800 truncate">
            {{ file?.name || "文档预览" }}
          </div>
          <div v-if="file" class="text-[10px] text-slate-400 mt-0.5">
            {{ formatBytes(file.size) }}
          </div>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          <button
            type="button"
            class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-full bg-slate-100 text-slate-700 text-xs font-medium active:opacity-75"
            @click="emit('download')"
          >
            <Download :size="13" />
            <span>下载</span>
          </button>
          <button
            type="button"
            class="w-8 h-8 rounded-full bg-slate-100 text-slate-600 flex items-center justify-center active:opacity-75"
            aria-label="关闭预览"
            @click="emit('update:show', false)"
          >
            <X :size="16" />
          </button>
        </div>
      </div>

      <!-- FileViewer 文档渲染舞台 -->
      <div class="flex-1 min-h-0 w-full bg-white relative overflow-hidden">
        <FileViewer
          v-if="show && file && streamUrl"
          :key="file.path"
          :url="streamUrl"
          :filename="file.name"
          :size="file.size"
          :type="file.mime_type"
          :options="viewerOptions"
          class="w-full h-full"
        />
      </div>
    </div>
  </van-popup>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { Popup as VanPopup } from "vant";
import { Download, X } from "lucide-vue-next";
import { FileViewer } from "@file-viewer/vue3";
import "@file-viewer/vue3/dist/file-viewer3.css";
import standardRenderers from "@file-viewer/preset-standard";
import type { FileItemModel } from "../../../../core/types";
import { formatBytes } from "../../../../core/utils/format";

defineProps<{
  show: boolean;
  file: FileItemModel | null;
  streamUrl: string;
}>();

const emit = defineEmits<{
  (e: "update:show", val: boolean): void;
  (e: "download"): void;
}>();

const viewerOptions = computed(() => ({
  preset: standardRenderers,
  theme: "light" as const,
  styleIsolation: "none" as const,
  assetBaseUrl: "/file-viewer/",
  ui: {
    density: "comfortable" as const,
  },
  toolbar: {
    position: "bottom-right" as const,
    download: false,
    exportHtml: false,
    theme: false,
    print: false,
    zoom: true,
    search: true,
  },
  pdf: {
    darkMode: false,
    navigation: true,
    defaultNavigationVisible: false,
  },
}));
</script>
