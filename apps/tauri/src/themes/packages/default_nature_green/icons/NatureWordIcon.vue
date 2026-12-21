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

    <!-- 4. 上方空间区域水平居中的 Word 图案 (亮强调色：--theme-accent) -->
    <g transform="translate(500, 390) scale(0.32) translate(-525.65, -517.12)">
      <path
        d="M1006.933333 85.333333H580.266667V34.133333c0-6.826667-3.413333-10.24-6.826667-13.653333s-10.24-3.413333-13.653333-3.413333l-546.133334 136.533333c-6.826667 3.413333-13.653333 10.24-13.653333 17.066667v716.8c0 6.826667 6.826667 13.653333 13.653333 17.066666l546.133334 102.4h3.413333c3.413333 0 6.826667 0 10.24-3.413333 3.413333-3.413333 6.826667-6.826667 6.826667-13.653333v-51.2h426.666666c10.24 0 17.066667-6.826667 17.066667-17.066667V102.4c0-10.24-6.826667-17.066667-17.066667-17.066667zM477.866667 382.293333l-102.4 307.2c-3.413333 6.826667-10.24 10.24-17.066667 10.24s-13.653333-6.826667-17.066667-13.653333l-51.2-187.733333c-3.413333-13.653333-27.306667-13.653333-34.133333 0L204.8 686.08c-3.413333 6.826667-6.826667 13.653333-17.066667 13.653333s-13.653333-6.826667-13.653333-10.24l-102.4-307.2c-3.413333-10.24 3.413333-17.066667 10.24-20.48h6.826667c6.826667 0 13.653333 3.413333 17.066666 10.24l68.266667 201.386667c3.413333 6.826667 10.24 10.24 17.066667 10.24s13.653333-6.826667 17.066666-13.653333l54.613334-197.973334c3.413333-13.653333 27.306667-13.653333 34.133333 0l54.613333 197.973334c3.413333 6.826667 6.826667 13.653333 17.066667 13.653333 6.826667 0 13.653333-3.413333 17.066667-10.24l68.266666-201.386667c3.413333-10.24 13.653333-13.653333 20.48-10.24 0 0 6.826667 10.24 3.413334 20.48z m512 522.24H580.266667v-102.4h324.266666c10.24 0 17.066667-6.826667 17.066667-17.066666s-6.826667-17.066667-17.066667-17.066667H580.266667v-102.4h324.266666c10.24 0 17.066667-6.826667 17.066667-17.066667s-6.826667-17.066667-17.066667-17.066666H580.266667v-102.4h324.266666c10.24 0 17.066667-6.826667 17.066667-17.066667s-6.826667-17.066667-17.066667-17.066667H580.266667v-102.4h324.266666c10.24 0 17.066667-6.826667 17.066667-17.066666s-6.826667-17.066667-17.066667-17.066667H580.266667v-102.4h324.266666c10.24 0 17.066667-6.826667 17.066667-17.066667s-6.826667-17.066667-17.066667-17.066666H580.266667v-102.4h409.6v785.066666z"
        :fill="accentColor"
      />
    </g>

    <!-- 5. 动态 Word 扩展名文本 (居中布局，超出省略截断，粗体明亮) -->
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
    extension: "DOCX",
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
    raw = "DOCX";
  }

  raw = raw.toUpperCase().trim();

  if (raw.length <= 4) {
    return raw;
  }
  // 超过4字符截断为前4位 + 点“.”省略，宽度不溢出
  return raw.slice(0, 4) + ".";
});

</script>
