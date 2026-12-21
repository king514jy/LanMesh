<template>
  <div class="flex flex-col h-full bg-[var(--nature-shell)]">
    <!-- 顶部栏 -->
    <div class="sticky top-0 z-20 flex items-center justify-between px-4 h-12 bg-[var(--nature-surface)] shadow-[0_1px_0_var(--nature-line)]">
      <span class="text-sm font-bold text-slate-800 dark:text-slate-100">文字快传（剪贴板）</span>
      <button
        type="button"
        class="inline-flex items-center gap-1 text-xs text-primary font-medium active:opacity-70"
        :disabled="loading"
        @click="refreshClipboard"
      >
        <RotateCcw :size="13" :class="{ 'animate-spin': loading }" />
        <span>刷新同步</span>
      </button>
    </div>

    <!-- 内容区 -->
    <div class="flex-1 overflow-y-auto py-3.5 space-y-4 pb-36">
      <!-- 来自电脑的当前剪贴板 -->
      <van-cell-group inset>
        <div class="p-4 space-y-2.5">
          <div class="flex items-center justify-between">
            <span class="text-xs font-semibold text-slate-500 dark:text-slate-400">来自电脑的剪贴板</span>
            <van-tag v-if="remoteTypeLabel" type="primary" plain>{{ remoteTypeLabel }}</van-tag>
          </div>

          <div v-if="remoteText" class="space-y-2.5">
            <div class="rounded-xl bg-[var(--nature-surface-muted)] p-3 text-xs text-slate-800 dark:text-slate-100 whitespace-pre-wrap break-all select-text max-h-48 overflow-y-auto leading-relaxed">
              {{ remoteText }}
            </div>
            <div class="flex justify-end">
              <van-button type="primary" size="small" round @click="copyText(remoteText)">
                <span class="inline-flex items-center gap-1 px-1">
                  <Copy :size="13" />
                  <span>一键复制</span>
                </span>
              </van-button>
            </div>
          </div>

          <div v-else-if="remoteFileHint" class="text-xs text-slate-500 dark:text-slate-400 py-2">
            电脑剪贴板当前内容：{{ remoteFileHint }}
          </div>

          <van-empty v-else description="电脑剪贴板暂无文本内容" class="!py-4" />
        </div>
      </van-cell-group>

      <!-- 本次会话快传记录 -->
      <div v-if="history.length > 0" class="space-y-1.5">
        <div class="text-[11px] font-semibold text-slate-400 px-4">
          本次会话记录
        </div>
        <van-cell-group inset>
          <div
            v-for="item in history"
            :key="item.id"
            class="px-4 py-3 space-y-1.5 border-b last:border-b-0 border-[color:var(--nature-line)]"
          >
            <div class="flex items-center justify-between text-[11px] text-slate-400">
              <span>{{ item.direction === 'to_pc' ? '手机 → 电脑' : '电脑 → 手机' }}</span>
              <span>{{ item.time }}</span>
            </div>
            <div class="text-xs text-slate-700 dark:text-slate-200 whitespace-pre-wrap break-all select-text line-clamp-4">
              {{ item.text }}
            </div>
            <div class="flex justify-end">
              <button
                type="button"
                class="text-[11px] text-primary font-medium active:opacity-70"
                @click="copyText(item.text)"
              >
                复制
              </button>
            </div>
          </div>
        </van-cell-group>
      </div>
    </div>

    <!-- 固定底部输入框（在 Tabbar 上方） -->
    <div
      class="fixed left-0 right-0 z-20 bg-[var(--nature-surface)] shadow-[0_-1px_0_var(--nature-line)] px-3 py-2.5 flex items-end gap-2"
      style="bottom: calc(50px + env(safe-area-inset-bottom));"
    >
      <textarea
        v-model="draftText"
        rows="1"
        placeholder="输入要发给电脑的文字或链接..."
        class="flex-1 resize-none rounded-xl bg-[var(--nature-surface-muted)] px-3 py-2 text-xs text-slate-800 dark:text-slate-100 outline-none max-h-24 leading-relaxed"
      ></textarea>
      <van-button
        type="primary"
        size="small"
        round
        :loading="sending"
        :disabled="!draftText.trim()"
        class="shrink-0"
        @click="sendToPc"
      >
        <span class="inline-flex items-center gap-1 px-1">
          <Send :size="13" />
          <span>发送</span>
        </span>
      </van-button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted } from "vue";
import {
  Button as VanButton,
  CellGroup as VanCellGroup,
  Tag as VanTag,
  Empty as VanEmpty,
  showToast,
} from "vant";
import { Copy, RotateCcw, Send } from "lucide-vue-next";
import { ApiService } from "../../../../core/services/api";

interface ClipboardHistoryItem {
  id: string;
  direction: "to_pc" | "from_pc";
  text: string;
  time: string;
}

const loading = ref(false);
const sending = ref(false);
const remoteType = ref<string>("");
const remoteText = ref("");
const remoteFileHint = ref("");
const draftText = ref("");
const history = ref<ClipboardHistoryItem[]>([]);

const remoteTypeLabel = computed(() => {
  if (remoteType.value === "text") return "文本";
  if (remoteType.value === "image") return "截图";
  if (remoteType.value === "files") return "文件";
  return "";
});

function formatNow() {
  const d = new Date();
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

async function refreshClipboard() {
  loading.value = true;
  try {
    const res = await ApiService.fetchClipboardContent();
    if (!res) {
      remoteType.value = "";
      remoteText.value = "";
      remoteFileHint.value = "";
      return;
    }
    remoteType.value = res.content_type;
    if (res.content_type === "text" && res.text) {
      remoteText.value = res.text;
      remoteFileHint.value = "";
    } else if (res.content_type === "image" || res.content_type === "files") {
      remoteText.value = "";
      remoteFileHint.value = res.file_name || `${res.files?.length || 1} 个文件`;
    } else {
      remoteText.value = "";
      remoteFileHint.value = "";
    }
  } finally {
    loading.value = false;
  }
}

async function sendToPc() {
  const text = draftText.value.trim();
  if (!text) return;
  sending.value = true;
  try {
    const ok = await ApiService.setClipboardText(text, "Mobile Web");
    if (ok) {
      history.value.unshift({
        id: `${Date.now()}`,
        direction: "to_pc",
        text,
        time: formatNow(),
      });
      draftText.value = "";
      showToast("已发送到电脑剪贴板");
    } else {
      showToast("发送失败，请检查网络连接");
    }
  } finally {
    sending.value = false;
  }
}

async function copyText(text: string) {
  if (!text) return;
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      showToast("已复制到手机剪贴板");
      return;
    }
  } catch (_) {}

  try {
    const textarea = document.createElement("textarea");
    textarea.value = text;
    textarea.setAttribute("readonly", "");
    textarea.style.position = "fixed";
    textarea.style.top = "-9999px";
    document.body.appendChild(textarea);
    textarea.select();
    textarea.setSelectionRange(0, text.length);
    const ok = document.execCommand("copy");
    document.body.removeChild(textarea);
    showToast(ok ? "已复制到手机剪贴板" : "复制失败，请长按文本手动复制");
  } catch {
    showToast("复制失败，请长按文本手动复制");
  }
}

onMounted(() => {
  void refreshClipboard();
});
</script>
