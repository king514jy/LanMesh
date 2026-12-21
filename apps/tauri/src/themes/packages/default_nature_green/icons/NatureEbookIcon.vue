<template>
  <svg
    :width="resolvedSize"
    :height="resolvedSize"
    viewBox="0 0 1024 1024"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    class="transition-transform duration-150 inline-block shrink-0 drop-shadow-xs select-none"
  >
    <!-- 1. 文档纸张主体 (浅色: 柔和象牙白，深色: 深邃石板质感暗色) -->
    <path
      d="M662.4 0H137.6c-16 0-25.6 12.8-25.6 35.2v953.6c0 6.4 12.8 19.2 25.6 19.2h723.2c16 0 25.6-12.8 25.6-19.2V233.6c0-12.8-3.2-16-3.2-19.2L672 6.4c0-6.4-3.2-6.4-9.6-6.4z"
      class="fill-slate-100 dark:fill-slate-800 transition-colors duration-150"
    />

    <!-- 2. 底部横幅彩色区域 (跟随当前主题强调色 --theme-primary 动态联动) -->
    <path
      d="M864 1004.8H140.8c-16 0-25.6-12.8-25.6-25.6V704h777.6v275.2c-3.2 12.8-16 25.6-28.8 25.6z"
      :fill="primaryColor"
    />

    <!-- 3. 右上角立体折角翻折三角 (浅色: Slate-300，深色: Slate-700) -->
    <path
      d="M672 0v217.6h217.6z"
      class="fill-slate-300 dark:fill-slate-700 transition-colors duration-150"
    />

    <!-- 4. 上方空间区域水平居中的精装书本图案 (亮强调色：--theme-accent) -->
    <g transform="translate(500, 390) scale(0.34) translate(-512, -512)">
      <path d="M1000 198.32a14 14 0 0 0-14 14V792H662.62c-3.74 0-7.32 3.64-10 6.32L605.82 848h-187.64l-46.86-49.68c-2.62-2.68-6.2-6.32-10-6.32H38V212.28a14 14 0 0 0-28 0v597.08c0 7.72 2.98 10.64 10.7 10.64h334.84l46.86 49.68c2.62 2.68 6.2 6.32 10 6.32h199.3c3.74 0 7.32-3.64 10-6.32L668.46 820h334.84c7.72 0 10.7-2.92 10.7-10.64V212.28a14 14 0 0 0-14-13.96z" :fill="accentColor" />
      <path d="M98.28 736H432c10.86 0 66 11.66 66 43.86 0 7.72 6.24 16.4 14 16.4s14-9.9 14-17.62c0-32.2 55.1-42.66 66-42.66h333.8c7.72 0 4.28 3.5 4.28-4.22V162.92c0-7.72 3.44-14.92-4.28-14.92h-308a119.4 119.4 0 0 0-105.8 64.84A119.4 119.4 0 0 0 406.22 148h-308C90.56 148 94 155.2 94 162.92v568.86c0 7.72-3.44 4.22 4.28 4.22zM617.78 176H902v532H592c-14.2 0-52 14-80 28.34V268.72C512 218 567.16 176 617.78 176zM122 176h284.22c50.62 0 77.78 42 77.78 92.72v467.62C484 722 446.28 708 432 708H122z" :fill="accentColor" />
    </g>

    <!-- 5. 动态电子书扩展名文本 (字号高度充盈饱满，超出使用点省略) -->
    <text
      x="502"
      y="854"
      text-anchor="middle"
      dominant-baseline="central"
      fill="#FFFFFF"
      font-family="system-ui, -apple-system, 'SF Pro Display', BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif"
      font-weight="900"
      font-size="176"
      letter-spacing="1"
    >
      {{ displayExtension }}
    </text>
  </svg>
</template>

<script setup lang="ts">
import { computed } from "vue";

const props = withDefaults(
  defineProps<{
    size?: number | string;
    extension?: string;
    name?: string;
    primary?: string;
    accent?: string;
  }>(),
  {
    size: 54,
    extension: "EPUB",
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

const displayExtension = computed(() => {
  let raw = "";
  if (props.name) {
    const ext = props.name.split(".").pop();
    if (ext && ext !== props.name) {
      raw = ext;
    }
  }
  if (!raw && props.extension) {
    raw = props.extension.replace(/^\./, "");
  }
  if (!raw) {
    raw = "EPUB";
  }

  raw = raw.toUpperCase().trim();

  if (raw.length <= 4) {
    return raw;
  }
  return raw.slice(0, 4) + ".";
});
</script>
