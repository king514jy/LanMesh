<template>
  <div class="w-full h-full p-1.5 select-none overflow-hidden flex items-center justify-center bg-transparent">
    <div
      class="w-full h-full flex items-center justify-between px-3.5 py-2 rounded-2xl border backdrop-blur-xl transition-all duration-300 shadow-xl cursor-pointer"
      :class="[
        isHovering
          ? 'scale-[1.02] ring-2'
          : 'bg-white/90 dark:bg-slate-900/90 shadow-slate-900/10'
      ]"
      :style="{
        borderColor: isHovering ? 'var(--theme-primary)' : 'var(--theme-primary-30)',
        backgroundColor: isHovering ? 'var(--theme-primary-light)' : undefined,
        boxShadow: isHovering ? '0 12px 28px -4px var(--theme-primary-glow)' : undefined,
        '--tw-ring-color': 'var(--theme-primary-30)'
      }"
      @click="handleManualExpand"
    >
      <!-- 左侧动效徽标（动态强调色） -->
      <div class="flex items-center space-x-3 min-w-0">
        <div
          class="w-10 h-10 rounded-xl flex items-center justify-center shrink-0 transition-transform duration-300 shadow-sm"
          :class="[
            isHovering
              ? 'scale-110 rotate-3 animate-pulse shadow-md'
              : ''
          ]"
          :style="isHovering ? {
            background: 'linear-gradient(135deg, var(--theme-primary) 0%, var(--theme-accent) 100%)',
            color: '#ffffff'
          } : {
            backgroundColor: 'var(--theme-primary-15)',
            color: 'var(--theme-primary)'
          }"
        >
          <UploadCloud :size="20" class="stroke-[2.2]" />
        </div>

        <!-- 中间说明文字 -->
        <div class="flex flex-col min-w-0">
          <div class="flex items-center space-x-1.5">
            <span class="text-xs font-bold text-slate-800 dark:text-slate-100 truncate">
              {{ isHovering ? t('dragCapsule.releaseToSend') : t('dragCapsule.dropToSend') }}
            </span>
            <span
              class="w-1.5 h-1.5 rounded-full animate-ping"
              :style="{ backgroundColor: 'var(--theme-primary)' }"
            ></span>
          </div>
          <span
            class="text-[10px] font-medium truncate mt-0.5"
            :style="{ color: 'var(--theme-primary)' }"
          >
            {{ t("dragCapsule.hint") }}
          </span>
        </div>
      </div>

      <!-- 右侧关闭按钮 -->
      <button
        type="button"
        @click.stop="handleDismiss"
        class="w-6 h-6 rounded-lg flex items-center justify-center text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 hover:bg-slate-200/50 dark:hover:bg-slate-800/60 transition-colors shrink-0 ml-2"
        :title="t('dragCapsule.closeCapsule')"
        :aria-label="t('dragCapsule.closeCapsule')"
      >
        <X :size="13" />
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted } from "vue";
import { UploadCloud, X } from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const isHovering = computed(() => props.fn.window.isCapsuleHovering);
let unlistenDragState: (() => void) | null = null;
let dismissTimer: any = null;

async function handleManualExpand() {
  await props.fn.window.expandMiniWindow();
}

async function handleDismiss() {
  if (dismissTimer) {
    clearTimeout(dismissTimer);
    dismissTimer = null;
  }
  await props.fn.window.closeMini();
}

onMounted(async () => {
  // 监听来自 Rust 的全局鼠标拖拽释放事件（外部释放自动退场）
  try {
    const { listen } = await import("@tauri-apps/api/event");
    unlistenDragState = await listen<boolean>("global-drag-state", (event) => {
      if (!event.payload) {
        if (dismissTimer) clearTimeout(dismissTimer);
        dismissTimer = setTimeout(() => {
          if (props.fn.window.capsuleMode === "capsule") {
            void props.fn.window.closeMini();
          }
        }, 350);
      }
    });
  } catch (err) {
    console.warn("[NatureDragCapsule] global-drag-state listen failed:", err);
  }
});

onUnmounted(() => {
  if (dismissTimer) {
    clearTimeout(dismissTimer);
    dismissTimer = null;
  }
  if (unlistenDragState) {
    unlistenDragState();
    unlistenDragState = null;
  }
});
</script>
