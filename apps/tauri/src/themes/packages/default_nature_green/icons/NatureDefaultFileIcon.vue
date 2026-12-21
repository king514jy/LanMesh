<template>
  <svg
    :width="resolvedSize"
    :height="resolvedSize"
    viewBox="0 0 1024 1024"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    class="transition-transform duration-150 inline-block shrink-0 drop-shadow-xs select-none"
  >
    <!-- 1. 默认通用文件纸张主体 (浅色: 柔和象牙白，深色: 深邃石板质感暗色) -->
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

    <!-- 4. 上方空间区域水平居中的文件图案 (外框 + 中间文本横线，亮强调色：--theme-accent) -->
    <g transform="translate(500, 390) scale(0.44) translate(-531.15, -524.35)">
      <!-- 外部轮廓 -->
      <path
        d="M741.3 161.6h-42.4c-10.5 0-19.1 8.6-19.1 19.1s8.6 19.1 19.1 19.1h42.4c42 0 76.2 34.2 76.2 76.3v477.4c0 42.1-34.3 76.3-76.4 76.3H282.9c-42.1 0-76.3-34.2-76.3-76.3V276.1c0-42.1 34.2-76.3 76.3-76.3h44.9c10.5 0 19.1-8.6 19.1-19.1s-8.6-19.1-19.1-19.1h-44.9c-63.1 0-114.5 51.4-114.5 114.5v477.4c0 63.1 51.4 114.5 114.5 114.5h458.3c63.1 0 114.5-51.4 114.5-114.5V276.1c-0.1-63.1-51.4-114.5-114.4-114.5z"
        :fill="accentColor"
      />
      <!-- 中间文本排线与顶部夹子 -->
      <path
        d="M680.6 505.3H343.4c-12.3 0-22.3 8.6-22.3 19.1s10 19.1 22.3 19.1h337.2c12.3 0 22.3-8.6 22.3-19.1 0-10.6-10-19.1-22.3-19.1zM439.3 213.3h144.6c19 0 34.4-12.8 34.4-28.6s-15.4-28.6-34.4-28.6H439.3c-19 0-34.4 12.8-34.4 28.6-0.1 15.7 15.3 28.6 34.4 28.6zM680.6 658H343.4c-12.3 0-22.3 8.5-22.3 19.1 0 10.5 10 19.1 22.3 19.1h337.2c12.3 0 22.3-8.6 22.3-19.1 0-10.6-10-19.1-22.3-19.1zM680.6 352.5H343.4c-12.3 0-22.3 8.6-22.3 19.1s10 19.1 22.3 19.1h337.2c12.3 0 22.3-8.6 22.3-19.1 0-10.5-10-19.1-22.3-19.1z"
        :fill="accentColor"
      />
    </g>

    <!-- 5. 动态扩展名文本 (居中布局，超出省略截断，粗体明亮) -->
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
    extension: "FILE",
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
    raw = "FILE";
  }

  raw = raw.toUpperCase().trim();

  if (raw.length <= 4) {
    return raw;
  }
  // 超过4字符截断为前4位 + 点“.”省略，宽度不溢出
  return raw.slice(0, 4) + ".";
});

</script>
