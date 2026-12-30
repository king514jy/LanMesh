<template>
  <Teleport to="body">
    <div
      v-if="group"
      class="fixed inset-0 z-[120] flex items-center justify-center bg-black/70 backdrop-blur-sm p-4"
      @click.self="emit('close')"
    >
      <div
        class="w-full max-w-4xl max-h-[88vh] flex flex-col rounded-2xl bg-white dark:bg-slate-900 border border-slate-200/80 dark:border-slate-700/80 shadow-2xl overflow-hidden"
      >
        <!-- 顶栏 -->
        <div
          class="flex items-center justify-between px-5 py-3.5 border-b border-slate-200/70 dark:border-slate-800"
        >
          <div class="flex items-center space-x-2.5 min-w-0">
            <span
              class="inline-flex items-center space-x-1 px-2 py-0.5 rounded-full bg-amber-500/15 text-amber-600 dark:text-amber-400 text-xs font-semibold shrink-0"
            >
              <Sparkles :size="13" />
              <span>连拍精选对比</span>
            </span>
            <h3 class="text-sm font-semibold text-slate-800 dark:text-slate-100 truncate">
              {{ primaryTitle }}
            </h3>
            <span class="text-xs text-slate-400 shrink-0">共 {{ group.member_count }} 张</span>
          </div>
          <button
            type="button"
            class="p-1.5 rounded-lg text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
            @click="emit('close')"
          >
            <X :size="18" />
          </button>
        </div>

        <!-- 组内同屏对比网格 -->
        <div class="flex-1 overflow-y-auto p-5">
          <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
            <div
              v-for="m in group.members"
              :key="m.file_hash"
              class="flex flex-col rounded-xl overflow-hidden border transition-all bg-slate-50/70 dark:bg-slate-800/50"
              :class="
                m.role === 'primary'
                  ? 'border-amber-400 ring-2 ring-amber-400/35 shadow-md'
                  : 'border-slate-200/80 dark:border-slate-700/70'
              "
            >
              <div class="relative aspect-[4/3] bg-slate-900/90 overflow-hidden group">
                <img
                  :src="getThumbUrl(m)"
                  :alt="m.file_name"
                  class="w-full h-full object-contain"
                  loading="lazy"
                />
                <!-- 角色角标 -->
                <div class="absolute top-2 left-2 flex items-center space-x-1">
                  <span
                    v-if="m.role === 'primary'"
                    class="px-2 py-0.5 rounded-md bg-amber-500 text-white text-[11px] font-bold shadow-sm flex items-center space-x-1"
                  >
                    <Sparkles :size="11" />
                    <span>精选</span>
                  </span>
                  <span
                    v-else
                    class="px-2 py-0.5 rounded-md bg-black/65 backdrop-blur-xs text-white text-[11px] font-medium"
                  >
                    备选{{ m.alt_index }}
                  </span>
                </div>
              </div>

              <div class="p-3 flex-1 flex flex-col justify-between space-y-2">
                <div>
                  <div
                    class="text-xs font-medium text-slate-800 dark:text-slate-100 truncate"
                    :title="m.file_name"
                  >
                    {{ m.file_name || m.file_hash.slice(0, 12) }}
                  </div>
                  <div class="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5 font-mono">
                    {{ formatBytes(m.size_bytes) }}
                  </div>
                  <div
                    v-if="m.diff_note"
                    class="mt-1.5 text-[11px] text-amber-700 dark:text-amber-300 bg-amber-500/10 rounded-md px-2 py-1"
                  >
                    {{ m.diff_note }}
                  </div>
                </div>

                <div class="pt-1 flex items-center justify-between">
                  <span
                    v-if="m.role === 'primary'"
                    class="text-[11px] font-medium text-amber-600 dark:text-amber-400"
                  >
                    当前代表帧
                  </span>
                  <button
                    v-else
                    type="button"
                    :disabled="busy"
                    class="w-full py-1.5 px-2.5 rounded-lg text-xs font-medium bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/25 disabled:opacity-50 transition-colors"
                    @click="handleSetPrimary(m.file_hash)"
                  >
                    设为精选
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- 底栏：清理备选释放空间 -->
        <div
          class="flex flex-wrap items-center justify-between gap-3 px-5 py-3 border-t border-slate-200/70 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-900/90"
        >
          <div class="text-xs text-slate-500 dark:text-slate-400">
            <span v-if="statusMsg" class="text-emerald-600 dark:text-emerald-400 font-medium">
              {{ statusMsg }}
            </span>
            <span v-else-if="hasLocalAlternate">
              可切换组内任意照片为「精选」，或清理 {{ alternateCount }} 张备选帧（预计释放
              {{ formatBytes(alternatesBytes) }}）
            </span>
            <span v-else>
              可切换组内任意照片为「精选」（WebDAV/网盘照片请在网盘端或右键菜单删除备选）
            </span>
          </div>

          <div class="flex items-center space-x-2">
            <button
              v-if="alternateCount > 0 && hasLocalAlternate && !confirmClean"
              type="button"
              :disabled="busy"
              class="inline-flex items-center space-x-1.5 px-3 py-1.5 rounded-lg text-xs font-medium bg-rose-500/10 text-rose-600 dark:text-rose-400 hover:bg-rose-500/20 disabled:opacity-50 transition-colors"
              @click="confirmClean = true"
            >
              <Trash2 :size="13" />
              <span>保留精选，清理 {{ alternateCount }} 张备选</span>
            </button>
            <template v-else-if="confirmClean">
              <button
                type="button"
                :disabled="busy"
                class="px-3 py-1.5 rounded-lg text-xs font-medium bg-rose-600 text-white hover:bg-rose-700 disabled:opacity-50 transition-colors"
                @click="handleCleanAlternates"
              >
                确认永久删除 {{ alternateCount }} 张备选
              </button>
              <button
                type="button"
                :disabled="busy"
                class="px-2.5 py-1.5 rounded-lg text-xs text-slate-500 hover:bg-slate-200/70 dark:hover:bg-slate-800"
                @click="confirmClean = false"
              >
                取消
              </button>
            </template>
            <button
              type="button"
              class="px-3 py-1.5 rounded-lg text-xs font-medium bg-slate-200/70 dark:bg-slate-800 text-slate-700 dark:text-slate-200 hover:bg-slate-300/70 dark:hover:bg-slate-700"
              @click="emit('close')"
            >
              关闭
            </button>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { ref, computed, watch } from "vue";
import { Sparkles, Trash2, X } from "lucide-vue-next";
import { ApiService } from "../../../../../core/services/api";
import { formatBytes } from "../../../../../core/utils/format";

export interface BurstGroupMemberUi {
  file_hash: string;
  role: "primary" | "alternate";
  alt_index: number;
  taken_at?: number | null;
  diff_note?: string | null;
  file_name: string;
  file_path: string;
  size_bytes: number;
  mount_id?: string | null;
  title?: string | null;
}

export interface BurstGroupUi {
  group_id: string;
  group_type: string;
  primary_hash: string;
  member_count: number;
  source: string;
  members: BurstGroupMemberUi[];
}

const props = defineProps<{
  group: BurstGroupUi | null;
  endpoint?: string;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "changed"): void;
}>();

const busy = ref(false);
const confirmClean = ref(false);
const statusMsg = ref("");

watch(
  () => props.group?.group_id,
  () => {
    confirmClean.value = false;
    statusMsg.value = "";
  }
);

const primaryTitle = computed(() => {
  if (!props.group) return "";
  const p = props.group.members.find((m) => m.role === "primary");
  return p?.title || p?.file_name || "连拍组";
});

const alternateCount = computed(
  () => props.group?.members.filter((m) => m.role === "alternate").length ?? 0
);

const alternatesBytes = computed(() =>
  (props.group?.members || [])
    .filter((m) => m.role === "alternate")
    .reduce((acc, m) => acc + (m.size_bytes || 0), 0)
);

const hasLocalAlternate = computed(() =>
  (props.group?.members || []).some((m) => m.role === "alternate" && !m.mount_id)
);

function getThumbUrl(m: BurstGroupMemberUi): string {
  if (m.mount_id && m.file_path) {
    return ApiService.getMountThumbnailUrl(m.mount_id, m.file_path);
  }
  return ApiService.getFileThumbnailUrl(m.file_hash, props.endpoint);
}

async function handleSetPrimary(newHash: string) {
  if (!props.group || busy.value) return;
  busy.value = true;
  statusMsg.value = "";
  try {
    const ok = await ApiService.setBurstGroupPrimary(
      newHash,
      props.group.group_id,
      props.endpoint
    );
    if (ok) {
      statusMsg.value = "已切换为组内唯一「精选」";
      emit("changed");
    }
  } finally {
    busy.value = false;
  }
}

async function handleCleanAlternates() {
  if (!props.group || busy.value) return;
  busy.value = true;
  statusMsg.value = "";
  try {
    const res = await ApiService.cleanBurstGroupAlternates(
      props.group.group_id,
      undefined,
      props.endpoint
    );
    if (res) {
      confirmClean.value = false;
      statusMsg.value = `已清理 ${res.deleted_count} 张备选，释放 ${formatBytes(res.freed_bytes)}`;
      emit("changed");
      emit("close");
    }
  } finally {
    busy.value = false;
  }
}
</script>
