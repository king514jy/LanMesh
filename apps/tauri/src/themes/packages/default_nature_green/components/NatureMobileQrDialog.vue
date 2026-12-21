<template>
  <Dialog
    v-model:visible="visible"
    modal
    :draggable="false"
    :dismissableMask="true"
    header="手机扫码浏览与互传"
    class="w-[400px] max-w-[92vw]"
  >
    <div class="space-y-4 text-xs text-slate-600 dark:text-slate-300 select-none">
      <!-- 二维码展示卡片 -->
      <div class="flex flex-col items-center justify-center rounded-2xl border border-slate-200/80 dark:border-slate-700/80 bg-slate-50/70 dark:bg-slate-900/50 p-5">
        <div class="rounded-xl bg-white p-3 shadow-sm border border-slate-100">
          <img
            v-if="qrDataUrl"
            :src="qrDataUrl"
            alt="LanMesh Mobile QR Code"
            class="w-44 h-44 block"
          />
          <div
            v-else
            class="w-44 h-44 flex items-center justify-center text-slate-400 text-xs"
          >
            正在生成二维码...
          </div>
        </div>
        <p class="mt-3 text-[12px] font-medium text-slate-700 dark:text-slate-200">
          使用手机浏览器或微信扫一扫，即可访问本机文件
        </p>
      </div>

      <!-- 局域网地址选择与复制 -->
      <div class="space-y-2">
        <div class="flex items-center justify-between">
          <span class="font-medium text-slate-700 dark:text-slate-200">局域网访问地址</span>
          <button
            type="button"
            class="inline-flex items-center gap-1 text-[11px] text-primary hover:underline cursor-pointer"
            :disabled="refreshing"
            @click="refreshIps"
          >
            <RotateCcw :size="11" :class="{ 'animate-spin': refreshing }" />
            <span>刷新网卡 IP</span>
          </button>
        </div>

        <div v-if="ipOptions.length > 1" class="flex items-center gap-2">
          <span class="text-[11px] text-slate-400 shrink-0">切换网卡：</span>
          <select
            v-model="selectedIp"
            class="flex-1 h-8 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 px-2.5 text-xs text-slate-800 dark:text-slate-100 outline-none focus:border-primary"
          >
            <option v-for="ip in ipOptions" :key="ip" :value="ip">
              {{ ip }}
            </option>
          </select>
        </div>

        <div class="flex items-center gap-2">
          <code class="flex-1 px-2.5 py-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-900 font-mono text-[11px] text-slate-800 dark:text-slate-100 select-text truncate">
            {{ mobileUrl }}
          </code>
          <Button
            size="small"
            severity="secondary"
            outlined
            class="!text-xs !py-1.5 !px-3 shrink-0"
            @click="copyUrl"
          >
            <Copy :size="13" class="mr-1" />
            <span>复制</span>
          </Button>
        </div>
      </div>

      <!-- 额外开放本机盘符 -->
      <div v-if="localDrives.length > 0" class="space-y-2">
        <div class="flex items-center justify-between">
          <span class="font-medium text-slate-700 dark:text-slate-200">额外开放本机盘符</span>
          <span class="text-[11px] text-slate-400">
            {{ driveSyncMsg || '默认仅开放共享目录' }}
          </span>
        </div>
        <div class="grid grid-cols-2 gap-1.5">
          <button
            v-for="drive in localDrives"
            :key="drive.path"
            type="button"
            class="flex items-center gap-2 px-2.5 py-1.5 rounded-lg border text-left transition-all cursor-pointer"
            :class="isDriveSelected(drive.path)
              ? 'border-primary bg-primary/10 text-primary'
              : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-700 dark:text-slate-200 hover:border-slate-300 dark:hover:border-slate-600'"
            @click="toggleDrive(drive.path)"
          >
            <span
              class="w-4 h-4 rounded flex items-center justify-center border shrink-0 transition-colors"
              :class="isDriveSelected(drive.path)
                ? 'bg-primary border-primary text-white'
                : 'border-slate-300 dark:border-slate-600'"
            >
              <Check v-if="isDriveSelected(drive.path)" :size="11" />
            </span>
            <span class="text-[11px] font-semibold truncate">{{ drive.name || drive.path }}</span>
          </button>
        </div>
      </div>

      <!-- 使用提示 -->
      <div class="rounded-xl border border-slate-200/70 dark:border-slate-700/70 bg-slate-50/60 dark:bg-slate-800/40 p-3 space-y-1.5 text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
        <div class="font-semibold text-slate-700 dark:text-slate-200 flex items-center gap-1.5">
          <Smartphone :size="13" class="text-primary" />
          <span>使用提示</span>
        </div>
        <p>1. 请确保手机与电脑连接在<strong>同一路由器 / 同一局域网网段</strong>（若电脑接光猫、手机连未开中继的路由器将无法访问）。</p>
        <p>2. 若手机无法打开，请检查本机防火墙是否已放行端口 <code class="font-mono">{{ currentPort }}</code>。</p>
      </div>
    </div>
  </Dialog>
</template>

<script setup lang="ts">
import { ref, computed, watch } from "vue";
import Dialog from "primevue/dialog";
import Button from "primevue/button";
import { useToast } from "primevue/usetoast";
import { Copy, RotateCcw, Smartphone, Check } from "lucide-vue-next";
import QRCode from "qrcode";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { ApiService } from "../../../../core/services/api";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const toast = useToast();
const visible = ref(false);
const refreshing = ref(false);
const selectedIp = ref("");
const qrDataUrl = ref("");
const selectedDrives = ref<string[]>([]);
const driveSyncMsg = ref("");

const localDrives = computed(() => props.fn.explorer.localDrives || []);

function normDrive(p: string): string {
  return (p || "").trim().replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
}

function isDriveSelected(path: string): boolean {
  const n = normDrive(path);
  return selectedDrives.value.some((d) => normDrive(d) === n);
}

async function toggleDrive(path: string) {
  const n = normDrive(path);
  if (isDriveSelected(path)) {
    selectedDrives.value = selectedDrives.value.filter((d) => normDrive(d) !== n);
  } else {
    selectedDrives.value = [...selectedDrives.value, path];
  }
  const ok = await ApiService.updateMobileAccessConfig(selectedDrives.value);
  driveSyncMsg.value = ok ? "已同步，手机刷新生效" : "同步失败";
  setTimeout(() => {
    driveSyncMsg.value = "";
  }, 2500);
}

const currentPort = computed(() => props.fn.devices.localDevice.port || ApiService.getPort() || 16850);

const ipOptions = computed<string[]>(() => {
  const cands = props.fn.devices.candidateLanIps || [];
  const primary = props.fn.devices.localDevice.ip;
  const merged = Array.from(new Set([...cands, ...(primary && primary !== "127.0.0.1" ? [primary] : [])]));
  return merged.length > 0 ? merged : ["127.0.0.1"];
});

const mobileUrl = computed(() => `http://${selectedIp.value || ipOptions.value[0]}:${currentPort.value}/?view=mobile`);

async function renderQr() {
  try {
    qrDataUrl.value = await QRCode.toDataURL(mobileUrl.value, {
      width: 240,
      margin: 1,
      color: {
        dark: "#0f172a",
        light: "#ffffff",
      },
    });
  } catch (e) {
    console.warn("[MobileQrDialog] QRCode generation failed:", e);
    qrDataUrl.value = "";
  }
}

watch(
  ipOptions,
  (list) => {
    if (!selectedIp.value || !list.includes(selectedIp.value)) {
      selectedIp.value = list[0] || "127.0.0.1";
    }
  },
  { immediate: true }
);

watch(
  [mobileUrl, visible],
  ([, isOpen]) => {
    if (isOpen) {
      void renderQr();
    }
  },
  { immediate: true }
);

async function refreshIps() {
  refreshing.value = true;
  try {
    await props.fn.devices.fetchLocalStatus();
    if (!selectedIp.value || !ipOptions.value.includes(selectedIp.value)) {
      selectedIp.value = ipOptions.value[0] || "127.0.0.1";
    }
    await renderQr();
  } finally {
    refreshing.value = false;
  }
}

async function copyUrl() {
  try {
    await navigator.clipboard.writeText(mobileUrl.value);
    toast.add({
      severity: "success",
      summary: "已复制局域网地址",
      detail: mobileUrl.value,
      life: 2500,
    });
  } catch {
    toast.add({
      severity: "warn",
      summary: "复制失败",
      detail: "请手动选中地址文本进行复制",
      life: 2500,
    });
  }
}

function open() {
  visible.value = true;
  void refreshIps();
  void props.fn.explorer.loadLocalDrives(props.fn.devices.localDevice);
  void ApiService.fetchMobileAccessConfig().then((cfg) => {
    selectedDrives.value = cfg.allowed_drives || [];
  });
}

function close() {
  visible.value = false;
}

defineExpose({ open, close });
</script>
