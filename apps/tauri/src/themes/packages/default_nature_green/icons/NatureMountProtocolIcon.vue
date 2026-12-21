<template>
  <div
    class="inline-flex items-center justify-center shrink-0 select-none"
    :style="{ width: resolvedSize, height: resolvedSize }"
  >
    <!-- 1. 百度网盘：品牌彩色 SVG -->
    <img
      v-if="normalizedProtocol === 'baidu'"
      :src="baiduSvg"
      :alt="t('mountIcon.baidu')"
      class="w-full h-full object-contain pointer-events-none"
    />

    <!-- 2. 阿里云盘：品牌彩色 SVG -->
    <img
      v-else-if="normalizedProtocol === 'aliyun' || normalizedProtocol === 'aliyundrive' || normalizedProtocol === 'alipan'"
      :src="aliyunSvg"
      :alt="t('mountIcon.aliyun')"
      class="w-full h-full object-contain pointer-events-none"
    />

    <!-- 3. 夸克网盘：品牌彩色 SVG -->
    <img
      v-else-if="normalizedProtocol === 'quark'"
      :src="quarkSvg"
      :alt="t('mountIcon.quark')"
      class="w-full h-full object-contain pointer-events-none"
    />

    <!-- 3. WebDAV / SMB：采用 currentColor 自适应当前父级文本颜色，与 PC / 手机保持 100% 相同状态色 -->
    <svg
      v-else-if="normalizedProtocol === 'webdav' || normalizedProtocol === 'smb' || normalizedProtocol === 'samba'"
      viewBox="0 0 1024 1024"
      fill="currentColor"
      class="w-full h-full pointer-events-none shrink-0"
    >
      <path d="M1024 896H608v-64h352V64H653.248l-128 128H64v640h352v64H0V128h498.752l128-128H1024z m-192 64h64v64h-64z m128 0h64v64h-64zM0 960h64v64H0z m128 0h64v64h-64zM256 960h512v64H256z" />
      <path d="M480 832h64v192h-64zM32 704h960v64H32z" />
    </svg>

    <!-- 4. 默认兜底图标 -->
    <Server
      v-else
      :size="iconPixelSize"
      class="shrink-0"
    />
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { Server } from "lucide-vue-next";
import baiduSvg from "./mount/baidu.svg";
import aliyunSvg from "./mount/aliyun.svg";
import quarkSvg from "./mount/quark.svg";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = withDefaults(
  defineProps<{
    protocol?: string;
    size?: number | string;
  }>(),
  {
    protocol: "webdav",
    size: 20,
  }
);

const normalizedProtocol = computed(() => {
  return (props.protocol || "").toLowerCase().trim();
});

const resolvedSize = computed(() => {
  return typeof props.size === "number" ? `${props.size}px` : props.size;
});

const iconPixelSize = computed(() => {
  if (typeof props.size === "number") return props.size;
  const parsed = parseInt(props.size, 10);
  return isNaN(parsed) ? 20 : parsed;
});
</script>

