<template>
  <div v-if="subfolders.length > 0" class="mb-4">
    <div class="text-xs font-medium text-slate-500 dark:text-slate-400 mb-2.5 flex items-center space-x-1.5 select-none tracking-wide">
      <NatureFolderIcon :size="16" />
      <span>{{ t("subfolderStrip.foldersCount", { count: subfolders.length }) }}</span>
    </div>

    <!-- 紧凑自适应横向卡片，与 Spacedrive 列表视图尺度一致 -->
    <div class="grid grid-cols-[repeat(auto-fill,minmax(180px,240px))] gap-2.5">
      <div
        v-for="sub in subfolders"
        :key="sub.path"
        :data-selectable-path="sub.path"
        @click="handleClick($event, sub.path)"
        @dblclick="emit('open', sub.path)"
        @contextmenu.prevent="emit('contextmenu', $event, sub)"
        class="group flex items-center p-2.5 rounded-xl border cursor-pointer transition-all select-none"
        :class="[
          selectedPaths?.has(sub.path)
            ? 'border-primary/50 bg-primary/12 dark:bg-primary/25 shadow-xs'
            : 'bg-white/50 dark:bg-slate-900/45 backdrop-blur-md border border-white/80 dark:border-white/10 shadow-[0_2px_8px_-2px_rgba(0,0,0,0.03),inset_0_1px_0_rgba(255,255,255,0.85)] hover:bg-white/75 dark:hover:bg-slate-800/75 hover:border-primary/40 hover:shadow-[0_4px_16px_-2px_rgba(0,0,0,0.05),inset_0_1px_0_rgba(255,255,255,0.95)]'
        ]"
      >
        <div class="w-9 h-9 flex items-center justify-center shrink-0 mr-3 group-hover:scale-105 transition-transform">
          <NatureFolderIcon
            :is-empty="sub.item_count === 0"
            :size="28"
          />
        </div>

        <div class="flex-1 min-w-0 pr-1">
          <div class="text-[14px] font-medium text-slate-700 dark:text-slate-200 truncate group-hover:text-primary transition-colors">
            {{ sub.name }}
          </div>
          <div class="text-xs text-slate-400 dark:text-slate-500 mt-0.5">
            {{ t("subfolderStrip.itemsCount", { count: sub.item_count }) }}
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import type { SubdirectoryModel } from "../../../../core/types";
import { isModKey } from "../../../../core/utils/platform";
import NatureFolderIcon from "../icons/NatureFolderIcon.vue";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

defineProps<{
  subfolders: SubdirectoryModel[];
  selectedPaths?: Set<string>;
}>();

const emit = defineEmits<{
  (e: "open", path: string): void;
  (e: "select", path: string, ev: MouseEvent): void;
  (e: "toggleSelect", path: string): void;
  (e: "contextmenu", ev: MouseEvent, folder: SubdirectoryModel): void;
}>();

const handleClick = (e: MouseEvent, path: string) => {
  if (isModKey(e)) {
    emit("toggleSelect", path);
  } else {
    emit("select", path, e);
  }
};
</script>
