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

    <!-- 4. 上方空间区域水平居中的 Photoshop Ps 标志图案 (亮强调色：--theme-accent) -->
    <g transform="translate(500, 390) scale(0.34) translate(-511.5, -511.5)">
      <path
        d="M824.32 411.648c-60.416 0-80.896 30.72-80.896 56.32 0 27.648 13.312 47.104 95.232 89.088C958.464 614.4 995.328 670.72 995.328 752.64c0 122.88-93.184 188.416-220.16 188.416-66.56 0-123.904-13.312-156.672-32.768-5.12-2.048-6.144-6.144-6.144-12.288v-112.64c0-8.192 4.096-10.24 9.216-6.144 48.128 31.744 103.424 45.056 153.6 45.056 60.416 0 86.016-25.6 86.016-59.392 0-27.648-17.408-52.224-95.232-92.16-108.544-52.224-153.6-104.448-153.6-193.536 0-98.304 77.824-181.248 211.968-181.248 65.536 0 111.616 10.24 137.216 21.504 6.144 4.096 8.192 10.24 8.192 15.36v105.472c0 6.144-4.096 10.24-11.264 8.192-34.816-21.504-84.992-34.816-134.144-34.816z m-659.456 91.136c17.408 1.024 31.744 1.024 61.44 1.024 89.088 0 174.08-31.744 174.08-153.6 0-97.28-60.416-146.432-162.816-146.432-30.72 0-59.392 1.024-73.728 2.048l1.024 296.96zM28.672 95.232c0-5.12 10.24-9.216 17.408-9.216C95.232 83.968 167.936 81.92 243.712 81.92c211.968 0 294.912 116.736 294.912 265.216 0 194.56-141.312 278.528-314.368 278.528-29.696 0-39.936-1.024-60.416-1.024v293.888c0 6.144-2.048 9.216-9.216 9.216H36.864c-6.144 0-9.216-2.048-9.216-9.216l1.024-823.296z"
        :fill="accentColor"
      />
    </g>

    <!-- 5. 动态 PSD 扩展名文本 (字号高度充盈饱满，超出使用点省略) -->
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
    extension: "PSD",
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
    raw = "PSD";
  }

  raw = raw.toUpperCase().trim();

  if (raw.length <= 4) {
    return raw;
  }
  return raw.slice(0, 4) + ".";
});
</script>
