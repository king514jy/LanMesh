<template>
  <svg
    :width="resolvedSize"
    :height="resolvedSize"
    viewBox="0 0 1024 1024"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    class="transition-transform duration-150 inline-block shrink-0 drop-shadow-xs select-none"
  >
    <!-- 1. 数据库存储文件纸张主体 (浅色: 柔和象牙白，深色: 深邃石板质感暗色) -->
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

    <!-- 4. 上方空间区域水平居中的 3 层数据库存储柱体图案 (使用亮强调色：--theme-accent) -->
    <g transform="translate(500, 390) scale(0.38) translate(-512, -512)">
      <!-- 顶层椭圆盖板 -->
      <path
        d="M106.666667 234.666667a405.333333 128 0 1 0 810.666666 0 405.333333 128 0 1 0-810.666666 0Z"
        :fill="accentColor"
      />
      <!-- 中层柱体 -->
      <path
        d="M512 426.666667c-178.133333 0-329.386667-36.266667-383.786667-86.613334a12.714667 12.714667 0 0 0-21.546666 9.173334V512c0 70.613333 181.546667 128 405.333333 128s405.333333-57.386667 405.333333-128v-162.773333c0-11.306667-13.226667-16.853333-21.546666-9.173334C841.386667 390.4 690.133333 426.666667 512 426.666667z"
        :fill="accentColor"
      />
      <!-- 底层柱体 -->
      <path
        d="M512 704c-178.133333 0-329.386667-36.266667-383.786667-86.613333a12.714667 12.714667 0 0 0-21.546666 9.173333V789.333333c0 70.613333 181.546667 128 405.333333 128s405.333333-57.386667 405.333333-128v-162.773333c0-11.306667-13.226667-16.853333-21.546666-9.173333C841.386667 667.733333 690.133333 704 512 704z"
        :fill="accentColor"
      />
    </g>

    <!-- 5. 动态数据库扩展名文本 (居中布局，超出省略截断，粗体明亮) -->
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
    extension: "DB",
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
