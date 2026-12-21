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

    <!-- 4. 上方空间区域水平居中的相机原生摄影图案 (亮强调色联动) -->
    <g transform="translate(500, 390) scale(0.36) translate(-512, -512)">
      <path
        d="M515.4 908.5H18.7C8.4 908.5 0 900.1 0 889.9V257.7c0-10.3 8.3-18.6 18.6-18.6h469.5c10.3 0 18.6 8.3 18.6 18.6s-8.3 18.6-18.6 18.6H37.3v594.9h478.1c10.3 0 18.6 8.3 18.6 18.6s-8.4 18.7-18.6 18.7zM1004.9 908.5H782.6c-10.3 0-18.6-8.3-18.6-18.6s8.3-18.6 18.6-18.6h203.6v-595H812.6c-10.3 0-18.6-8.3-18.6-18.6s8.3-18.6 18.6-18.6h192.3c10.3 0 18.6 8.3 18.6 18.6v632.2c0 10.2-8.4 18.6-18.6 18.6z"
        :fill="accentColor"
      />
      <path
        d="M384.6 257.7h-37.2v-62.3c0-11.6-7.5-21.4-16.3-21.4H128c-8.8 0-16.3 9.8-16.3 21.4v62.3H74.5v-62.3c0-32.3 24-58.7 53.5-58.7h203.1c29.5 0 53.5 26.3 53.5 58.7v62.3zM285.4 370.4H142.7c-13.7 0-24.8-11.1-24.8-24.8 0-13.7 11.1-24.8 24.8-24.8h142.7c13.7 0 24.8 11.1 24.8 24.8 0 13.7-11.1 24.8-24.8 24.8zM645.1 933.6c-201.8 0-366-164.2-366-366s164.2-366 366-366 366 164.2 366 366-164.2 366-366 366z m0-694.7c-181.3 0-328.7 147.5-328.7 328.7s147.5 328.7 328.7 328.7 328.7-147.5 328.7-328.7-147.4-328.7-328.7-328.7z"
        :fill="accentColor"
      />
      <path
        d="M645.1 793c-124.3 0-225.4-101.1-225.4-225.4s101.1-225.4 225.4-225.4 225.4 101.1 225.4 225.4S769.4 793 645.1 793z m0-413.6c-103.8 0-188.2 84.4-188.2 188.2s84.4 188.2 188.2 188.2 188.2-84.4 188.2-188.2-84.4-188.2-188.2-188.2zM456.4 261.8c-2.2 0-4.3-0.4-6.4-1.2-9.6-3.6-14.6-14.3-11-23.9l49.6-134.3c2.7-7.3 9.7-12.2 17.4-12.2h276.6c7.8 0 14.8 4.8 17.4 12.2l49.6 134.3c3.6 9.6-1.4 20.3-11 23.9-9.6 3.6-20.4-1.4-23.9-11l-45.1-122.1H519l-45.2 122.1c-2.7 7.5-9.8 12.2-17.4 12.2z"
        :fill="accentColor"
      />
      <path
        d="M511.6 586.2c-10.3 0-18.6-8.3-18.6-18.6 0-83.9 68.3-152.2 152.2-152.2 10.3 0 18.6 8.3 18.6 18.6s-8.3 18.6-18.6 18.6c-63.4 0-114.9 51.6-114.9 114.9-0.1 10.4-8.5 18.7-18.7 18.7z"
        :fill="accentColor"
      />
    </g>

    <!-- 5. 动态扩展名文本 (字号高度充盈饱满，超出使用点省略) -->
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
    extension: "RAW",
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
    raw = "RAW";
  }

  raw = raw.toUpperCase().trim();

  if (raw.length <= 4) {
    return raw;
  }
  return raw.slice(0, 4) + ".";
});
</script>
