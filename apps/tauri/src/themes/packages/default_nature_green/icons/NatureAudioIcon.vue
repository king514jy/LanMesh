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

    <!-- 4. 上方空间区域水平居中的双音符音乐专属图案 (亮强调色与当前主题自适应联动) -->
    <g transform="translate(500, 385) scale(0.38) translate(-512, -512)">
      <path
        d="M934.4 67.2c-25.6-19.2-64-25.6-102.4-19.2l-473.6 96C316.8 153.6 288 188.8 288 227.2v486.4c-22.4-16-51.2-25.6-80-25.6C128 688 64 752 64 832s64 144 144 144 144-64 144-144v-9.6-448l544-121.6v364.8c-22.4-16-51.2-25.6-80-25.6-80 0-144 64-144 144s64 144 144 144 144-64 144-144V124.8c0-22.4-9.6-41.6-25.6-57.6zM208 915.2c-44.8 0-80-35.2-80-80s35.2-80 80-80S288 790.4 288 835.2s-35.2 80-80 80z m608-96c-44.8 0-80-35.2-80-80s35.2-80 80-80 80 35.2 80 80-35.2 80-80 80zM896 188.8h-6.4L352 310.4V230.4c0-6.4 9.6-19.2 19.2-19.2l473.6-96c6.4 0 12.8-3.2 19.2-3.2 12.8 0 25.6 3.2 28.8 6.4 3.2 3.2 3.2 6.4 3.2 6.4v64z"
        :fill="accentColor"
      />
    </g>

    <!-- 5. 动态音频扩展名文本 (字号高度充盈饱满，超出使用点省略) -->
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
    extension: "MP3",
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
    raw = "MP3";
  }

  raw = raw.toUpperCase().trim();

  if (raw.length <= 4) {
    return raw;
  }
  return raw.slice(0, 4) + ".";
});
</script>
