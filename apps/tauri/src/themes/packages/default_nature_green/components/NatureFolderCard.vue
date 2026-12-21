<template>
  <div
    :data-selectable-path="folder.path"
    @click="handleClick"
    @dblclick="emit('open', folder.path)"
    @contextmenu.prevent="emit('contextmenu', $event, folder)"
    class="nature-grid-item nature-folder-tile group relative w-full p-2 rounded-xl border transition-colors duration-150 cursor-pointer select-none flex flex-col items-center justify-start"
    :class="[
      isSelected
        ? 'nature-grid-item-active'
        : 'border-transparent'
    ]"
    v-tooltip.bottom="{ value: folderTooltip, showDelay: 400 }"
  >
    <!-- 上半部分：大号温润立体文件夹图标 (居中，无底框色块，自由舒展) -->
    <div
      class="w-full flex items-center justify-center shrink-0"
      :style="{ height: `${iconBoxHeight}px` }"
    >
      <div class="transition-transform duration-150 group-hover:scale-105 flex items-center justify-center">
        <NatureFolderIcon
          :is-empty="folder.item_count === 0"
          :size="iconSize"
          accent="var(--nature-folder-accent, var(--theme-accent))"
        />
      </div>
    </div>

    <!-- 下半部分：文件夹名称 (纯文本，最多两行，居中紧凑) -->
    <div class="w-full mt-1.5 flex items-start justify-center text-center">
      <span
        class="min-w-0 [overflow-wrap:anywhere] font-medium text-slate-700 dark:text-slate-200 group-hover:text-primary dark:group-hover:text-primary-300 transition-colors px-1.5 py-0.5 rounded"
        :class="[
          cardSize < 90 ? 'text-xs leading-[1.3] line-clamp-1' : 'text-xs leading-[1.4] line-clamp-2'
        ]"
      >
        {{ folder.name }}
      </span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import type { SubdirectoryModel } from "../../../../core/types";
import { isModKey } from "../../../../core/utils/platform";
import NatureFolderIcon from "../icons/NatureFolderIcon.vue";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = withDefaults(
  defineProps<{
    folder: SubdirectoryModel;
    cardSize?: number;
    isSelected?: boolean;
  }>(),
  {
    cardSize: 112,
    isSelected: false,
  }
);

const iconBoxHeight = computed(() => Math.round(props.cardSize * 0.65));
const iconSize = computed(() => Math.round(props.cardSize * 0.58));

const emit = defineEmits<{
  (e: "open", path: string): void;
  (e: "select", path: string, ev: MouseEvent): void;
  (e: "toggleSelect", path: string): void;
  (e: "contextmenu", ev: MouseEvent, folder: SubdirectoryModel): void;
}>();

const handleClick = (e: MouseEvent) => {
  if (isModKey(e)) {
    emit("toggleSelect", props.folder.path);
  } else {
    emit("select", props.folder.path, e);
  }
};

const folderTooltip = computed(() => {
  if (props.folder.item_count !== undefined && props.folder.item_count >= 0) {
    return t("folderCard.titleWithCount", { name: props.folder.name, count: props.folder.item_count });
  }
  return props.folder.name;
});
</script>
