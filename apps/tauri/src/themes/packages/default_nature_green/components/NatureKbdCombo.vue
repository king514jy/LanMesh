<template>
  <div class="flex items-center space-x-0.5">
    <template v-for="(part, idx) in parts" :key="idx">
      <span v-if="idx > 0 && !isMac" class="text-slate-400">+</span>
      <kbd
        class="font-mono text-xs px-1.5 py-0.5 rounded bg-white dark:bg-slate-700 border border-slate-300 dark:border-slate-600 font-semibold text-slate-800 dark:text-slate-200 shadow-xs"
      >{{ part }}</kbd>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { formatHotkeyParts, isMac } from "../../../../core/utils/platform";

const props = defineProps<{
  /** 快捷键描述，使用 Mod 表示平台主修饰键，如 "Mod+=" / "Mod+Wheel" */
  combo: string;
}>();

const parts = computed(() => formatHotkeyParts(props.combo));
</script>
