<template>
  <div
    @click="emit('select', device)"
    @contextmenu.prevent="emit('contextmenu', $event, device)"
    class="nature-device group relative flex cursor-pointer select-none items-center rounded-xl px-2.5 py-2.5"
    :class="{ 'nature-device-active': isSelected }"
  >
    <div
      class="w-9 h-9 rounded-lg flex items-center justify-center shrink-0 mr-2.5 transition-colors"
      :class="[
        isSelected
          ? 'nature-device-icon-active'
          : 'bg-black/[0.04] dark:bg-white/[0.06] text-slate-600 dark:text-slate-300 group-hover:bg-primary/10 dark:group-hover:bg-primary-950/50 group-hover:text-primary'
      ]"
    >
      <Laptop v-if="device.os_type === 'macos'" :size="18" />
      <Monitor v-else-if="device.os_type === 'windows'" :size="18" />
      <Smartphone v-else-if="device.os_type === 'android' || device.os_type === 'ios'" :size="18" />
      <Server v-else :size="18" />
    </div>

    <div class="flex-1 min-w-0 pr-1">
      <div class="flex items-baseline mb-1 min-w-0 leading-5" :title="fullNameTooltip">
        <template v-if="hasRemark">
          <span class="font-semibold text-sm text-slate-800 dark:text-slate-100 truncate shrink min-w-0">
            {{ device.remark }}
          </span>
          <span class="text-xs font-normal text-slate-400 dark:text-slate-500 ml-1 shrink-0 truncate max-w-[140px]">
            ({{ device.name }})
          </span>
        </template>
        <template v-else>
          <span class="font-semibold text-sm text-slate-800 dark:text-slate-100 truncate">
            {{ device.name || device.remark || "" }}
          </span>
        </template>
      </div>

      <div class="flex items-center text-xs text-slate-400 dark:text-slate-500 min-w-0">
        <span class="font-mono text-xs truncate" :title="device.ip">{{ device.ip }}</span>
      </div>
    </div>

    <!-- 右侧快捷操作与状态区 -->
    <div class="flex items-center space-x-1 shrink-0 ml-1">
      <!-- 本机快捷设置按钮 (齿轮) -->
      <Button
        v-if="device.is_local"
        text
        rounded
        severity="secondary"
        size="small"
        class="w-6 h-6 p-0 text-slate-400 hover:text-primary flex items-center justify-center shrink-0"
        :class="isSelected ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'"
        :title="t('common.settings')"
        @click.stop="emit('openSettings')"
      >
        <Settings :size="13" />
      </Button>
    </div>

    <!-- 在线/离线状态指示圆点（固定右上角；颜色固定为语义色，不随主题变化） -->
    <span
      class="absolute top-2 right-2 w-2 h-2 rounded-full transition-colors"
      :class="device.is_online
        ? 'bg-[#22c55e] shadow-[0_0_0_2px_rgba(34,197,94,0.18)]'
        : 'bg-[#cbd5e1] dark:bg-[#64748b]'"
      :title="device.is_online ? t('sidebar.online') : t('sidebar.offline')"
    ></span>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import Button from "primevue/button";
import { Monitor, Laptop, Smartphone, Server, Settings } from "lucide-vue-next";
import type { DeviceModel } from "../../../../core/types";
import { useI18n } from "../../../../core/i18n";

const { t } = useI18n();

const props = defineProps<{
  device: DeviceModel;
  isSelected: boolean;
}>();

const emit = defineEmits<{
  (e: "select", dev: DeviceModel): void;
  (e: "contextmenu", event: MouseEvent, dev: DeviceModel): void;
  (e: "openSettings"): void;
}>();

const hasRemark = computed(() => {
  return Boolean(
    props.device.remark &&
    props.device.name &&
    props.device.remark.trim() !== "" &&
    props.device.remark.trim() !== props.device.name.trim()
  );
});

const fullNameTooltip = computed(() => {
  if (hasRemark.value) {
    return `${props.device.remark} (${props.device.name})`;
  }
  return props.device.remark || props.device.name || "";
});
</script>
