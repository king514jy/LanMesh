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

    <!-- 4. 上方空间区域水平居中的 BT 种子图标 (亮强调色联动) -->
    <g transform="translate(500, 390) scale(0.38) translate(-512, -512)">
      <path
        d="M460.8 493.382c32.582-34.91 51.2-81.455 51.2-132.655 0-109.382-88.436-197.818-197.818-197.818H46.545C20.945 162.91 0 183.855 0 209.455v605.09c0 25.6 20.945 46.546 46.545 46.546h314.182c109.382 0 197.818-88.436 197.818-197.818 0-72.146-39.563-134.982-97.745-169.891zM93.09 256h221.092c58.182 0 104.727 46.545 104.727 104.727s-46.545 104.728-104.727 104.728H93.09V256z m267.637 512H93.091V558.545h267.636c58.182 0 104.728 46.546 104.728 104.728S418.909 768 360.727 768z m616.728-605.09H605.09c-25.6 0-46.546 20.945-46.546 46.545S579.491 256 605.091 256h139.636v558.545c0 25.6 20.946 46.546 46.546 46.546s46.545-20.946 46.545-46.546V256h139.637c25.6 0 46.545-20.945 46.545-46.545s-20.945-46.546-46.545-46.546z"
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
    extension: "TORR",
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
    raw = "TORR";
  }

  raw = raw.toUpperCase().trim();

  if (raw.length <= 4) {
    return raw;
  }
  return raw.slice(0, 4) + ".";
});
</script>
