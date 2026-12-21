<template>
  <svg
    :width="resolvedSize"
    :height="resolvedSize"
    viewBox="0 0 1024 1024"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    class="transition-transform duration-150 inline-block shrink-0 drop-shadow-xs"
  >
    <!-- 1. 后背板 (深强调色：跟随当前主题 --theme-primary) -->
    <path
      d="M315.445333 224H885.333333a21.333333 21.333333 0 0 1 21.333334 21.333333v576a32 32 0 0 1-32 32H74.666667a21.333333 21.333333 0 0 1-21.333334-21.333333V192a21.333333 21.333333 0 0 1 21.333334-21.333333h162.773333a21.333333 21.333333 0 0 1 13.888 5.130666l50.24 43.072a21.333333 21.333333 0 0 0 13.877333 5.130667z"
      :fill="primaryColor"
    />

    <!-- 2. 有内容文件夹专有：内部露出的文件纸张 -->
    <template v-if="!isEmpty">
      <!-- 纸张淡色背景/衬底 (跟随当前主题 --theme-primary-light) -->
      <path
        d="M106.666667 288h746.666666a10.666667 10.666667 0 0 1 10.666667 10.666667v512a10.666667 10.666667 0 0 1-10.666667 10.666666H106.666667a10.666667 10.666667 0 0 1-10.666667-10.666666V298.666667a10.666667 10.666667 0 0 1 10.666667-10.666667z"
        :fill="primaryLightColor"
      />
      <!-- 纸张纯白页 -->
      <path
        d="M128 266.666667h704a10.666667 10.666667 0 0 1 10.666667 10.666666v512a10.666667 10.666667 0 0 1-10.666667 10.666667H128a10.666667 10.666667 0 0 1-10.666667-10.666667V277.333333a10.666667 10.666667 0 0 1 10.666667-10.666666z"
        fill="#FFFFFF"
      />
      <!-- 纸张下方柔和投影 -->
      <path
        d="M178.965333 298.666667H906.666667v20.202666l-60.501334 485.088A32 32 0 0 1 814.4 832H85.333333c3.872-1.28 6.933333-3.498667 9.173334-6.634667 2.261333-3.146667 3.893333-7.477333 4.906666-13.013333l58.368-494.848A21.333333 21.333333 0 0 1 178.965333 298.666667z"
        :fill="primaryColor"
        opacity="0.12"
      />
    </template>

    <!-- 3. 空文件夹专有：内部深色空腔折影 -->
    <template v-else>
      <path
        d="M178.965333 298.666667H906.666667v20.202666l-60.501334 485.088A32 32 0 0 1 814.4 832H85.333333c3.872-1.28 6.933333-3.498667 9.173334-6.634667 2.261333-3.146667 3.893333-7.477333 4.906666-13.013333l58.368-494.848A21.333333 21.333333 0 0 1 178.965333 298.666667z"
        :fill="primaryColor"
        opacity="0.32"
      />
    </template>

    <!-- 4. 前盖板 (亮强调色：跟随当前主题 --theme-accent) -->
    <path
      d="M168.298667 320h788.992a21.333333 21.333333 0 0 1 21.173333 23.872l-57.749333 481.28A32 32 0 0 1 888.938667 853.333333H74.666667c3.872-1.28 6.933333-3.498667 9.173333-6.634666 2.261333-3.146667 3.893333-7.477333 4.906667-13.013334l58.368-494.848A21.333333 21.333333 0 0 1 168.298667 320z"
      :fill="accentColor"
    />
  </svg>
</template>

<script setup lang="ts">
import { computed } from "vue";

const props = withDefaults(
  defineProps<{
    size?: number | string;
    isEmpty?: boolean;
    primary?: string;
    accent?: string;
    primaryLight?: string;
  }>(),
  {
    size: 54,
    isEmpty: false,
  }
);

const resolvedSize = computed(() => {
  return typeof props.size === "number" ? `${props.size}px` : props.size;
});

const primaryColor = computed(() => {
  return props.primary || "var(--theme-primary, #5E9142)";
});

const accentColor = computed(() => {
  return props.accent || "var(--theme-accent, #8CC462)";
});

const primaryLightColor = computed(() => {
  return props.primaryLight || "var(--theme-primary-light, #EAF4E6)";
});
</script>
