<template>
  <svg
    :width="resolvedSize"
    :height="resolvedSize"
    viewBox="0 0 1024 1024"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    class="transition-transform duration-150 inline-block shrink-0 drop-shadow-xs select-none"
  >
    <!-- 1. 压缩文件纸张主体 (浅色: 柔和象牙白，深色: 深邃石板质感暗色) -->
    <path
      d="M662.4 0H137.6c-16 0-25.6 12.8-25.6 35.2v953.6c0 6.4 12.8 19.2 25.6 19.2h723.2c16 0 25.6-12.8 25.6-19.2V233.6c0-12.8-3.2-16-3.2-19.2L672 6.4c0-6.4-3.2-6.4-9.6-6.4z"
      class="fill-slate-100 dark:fill-slate-800 transition-colors duration-150"
    />

    <!-- 2. 底部横幅彩色区域 (和文件夹一样，跟随当前主题强调色 --theme-primary 动态联动) -->
    <path
      d="M864 1004.8H140.8c-16 0-25.6-12.8-25.6-25.6V704h777.6v275.2c-3.2 12.8-16 25.6-28.8 25.6z"
      :fill="primaryColor"
    />

    <!-- 3. 右上角立体折角翻折三角 (浅色: Slate-300，深色: Slate-700) -->
    <path
      d="M672 0v217.6h217.6z"
      class="fill-slate-300 dark:fill-slate-700 transition-colors duration-150"
    />

    <!-- 4. 左侧纵向金属拉链齿和拉链头 (亮强调色联动：跟随 --theme-accent) -->
    <path
      d="M294.4 32h67.2v44.8h-67.2V32z m-67.2 44.8h67.2v44.8h-67.2V76.8z m67.2 44.8h67.2v44.8h-67.2v-44.8z m-67.2 44.8h67.2v44.8h-67.2v-44.8z m67.2 44.8h67.2V256h-67.2v-44.8zM227.2 256h67.2v44.8h-67.2V256z m67.2 44.8v44.8h-67.2v156.8c0 12.8 9.6 22.4 22.4 22.4h89.6c12.8 0 22.4-9.6 22.4-22.4V297.6l-67.2 3.2z m44.8 182.4h-89.6v-44.8h89.6v44.8z"
      :fill="accentColor"
    />

    <!-- 5. 动态压缩包扩展名文本 (居中布局，超出省略截断，粗体明亮) -->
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
    extension: "ZIP",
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

// 动态解析扩展名：4字符及以内完整展示，超出截断前4位加点“.”省略，高度字号保持饱满恒定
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

  // 4字符及以内完整展示
  if (raw.length <= 4) {
    return raw;
  }
  // 超过4字符截断为前4位 + 点“.”省略，宽度不溢出
  return raw.slice(0, 4) + ".";
});
</script>