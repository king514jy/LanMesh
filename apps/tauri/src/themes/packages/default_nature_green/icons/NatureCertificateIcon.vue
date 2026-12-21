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

    <!-- 4. 上方空间区域水平居中的安全护盾/密匙图标 (亮强调色联动) -->
    <g transform="translate(500, 390) scale(0.36) translate(-512, -512)">
      <path
        d="M512 1024c-156.797648 0-447.99328-229.372559-447.99328-446.457303V163.34091c0-10.239846 8.319875-17.919731 19.263711-18.431724l25.535617-0.511992c1.023985 0 100.478493-2.047969 203.132953-41.98337C416.64143 61.454438 484.480413 14.351145 485.376399 13.839152l15.167773-10.239846A21.631676 21.631676 0 0 1 512 0.01536a17.919731 17.919731 0 0 1 11.519827 3.583946l15.039775 10.751839c0.511992 0.511992 68.798968 47.615286 174.013389 88.574671 64.959026 24.575631 133.565997 38.783418 203.132953 41.98337l24.959626 0.511993c10.495843 0 19.32771 8.191877 19.32771 18.431723v414.201787C959.99328 794.627441 668.797648 1024 512 1024z m379.258311-812.531812c-38.591421-3.071954-119.870202-12.799808-203.708944-45.567317A987.825183 987.825183 0 0 1 512 78.350185c-26.047609 16.383754-89.086664 54.271186-175.549367 87.550686-83.838742 32.767508-164.605531 42.495363-203.708944 45.567317v366.074509c0 169.98145 253.692195 378.362325 379.258311 378.362324 48.447273 0 143.229852-38.911416 235.964461-123.902141 89.598656-81.918771 143.293851-177.149343 143.29385-254.460183v-366.074509z m-415.225771 435.705464a34.175487 34.175487 0 0 1-48.959266 0l-103.678445-102.398464a33.599496 33.599496 0 0 1-0.511992-48.127278 35.071474 35.071474 0 0 1 48.959265-0.511992l0.575992 0.511992 79.166812 78.334825 199.485008-197.629035a34.879477 34.879477 0 0 1 48.447273-0.511993l0.511993 0.511993a33.663495 33.663495 0 0 1 0 48.127278l-223.99664 221.692674z"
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
    extension: "KEY",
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
    raw = "KEY";
  }

  raw = raw.toUpperCase().trim();

  if (raw.length <= 4) {
    return raw;
  }
  return raw.slice(0, 4) + ".";
});
</script>
