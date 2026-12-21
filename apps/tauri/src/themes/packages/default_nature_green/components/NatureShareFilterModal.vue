<template>
  <Dialog
    :visible="visible"
    modal
    :header="t('localShare.filterSettingsTitle')"
    :style="{ width: '560px' }"
    class="select-none"
    @update:visible="$emit('update:visible', $event)"
  >
    <div class="space-y-4 py-1 text-sm text-slate-700 dark:text-slate-200">
      <!-- 顶部目录标识与生效说明 -->
      <div class="flex items-center justify-between px-3 py-2 rounded-xl bg-slate-50 dark:bg-slate-800/60 border border-slate-200/70 dark:border-slate-700/60">
        <div class="flex items-center space-x-2 min-w-0 pr-2">
          <Folder :size="16" class="text-primary shrink-0" />
          <span class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate" :title="share?.path">
            {{ share?.name || share?.path }}
          </span>
          <span class="text-[11px] text-slate-400 font-mono truncate hidden sm:inline" :title="share?.path">
            ({{ share?.path }})
          </span>
        </div>
        <div
          v-tooltip.top="t('localShare.filterSettingsDesc')"
          class="flex items-center space-x-1 text-slate-400 hover:text-primary transition-colors cursor-help shrink-0"
        >
          <HelpCircle :size="13" />
          <span class="text-[11px]">{{ t("shareFilter.noteBadge") }}</span>
        </div>
      </div>

      <!-- 模块 1：排除子目录 -->
      <section class="space-y-1.5">
        <div class="flex items-center justify-between">
          <div class="flex items-center space-x-1.5">
            <FolderX :size="15" class="text-amber-500" />
            <label class="text-xs font-semibold text-slate-800 dark:text-slate-100">
              {{ t("localShare.ignoredSubdirs") }}
            </label>
            <div
              v-tooltip.top="t('localShare.selectSubdirsTip')"
              class="w-4 h-4 rounded-full bg-slate-100 dark:bg-slate-800 text-slate-400 hover:text-primary flex items-center justify-center cursor-help transition-colors"
            >
              <HelpCircle :size="12" />
            </div>
          </div>
          <span v-if="selectedKeysCount > 0" class="text-[11px] text-primary font-medium">
            {{ t("shareFilter.excludedSubdirsCount", { count: selectedKeysCount }) }}
          </span>
        </div>

        <div class="relative">
          <TreeSelect
            v-model="selectedSubdirKeys"
            :options="treeNodes"
            selectionMode="checkbox"
            :placeholder="t('localShare.selectSubdirsToIgnore')"
            class="w-full text-xs"
            :loading="isLoadingTree"
            display="chip"
            @node-expand="onNodeExpand"
          />
        </div>
      </section>

      <!-- 模块 2：常用过滤项（开关卡片，副说明收进 tooltip） -->
      <section class="space-y-2">
        <label class="text-xs font-semibold text-slate-800 dark:text-slate-100 flex items-center space-x-1.5">
          <SlidersHorizontal :size="15" class="text-primary" />
          <span>{{ t("localShare.presetEnums") }}</span>
        </label>

        <div class="grid grid-cols-2 gap-2">
          <!-- 隐藏文件/文件夹 -->
          <div
            v-tooltip.top="t('localShare.enumHiddenDesc')"
            class="flex items-center justify-between px-3 py-2 rounded-xl border border-slate-200/80 dark:border-slate-700/80 bg-slate-50/50 dark:bg-slate-800/40 hover:border-primary/40 transition-colors cursor-pointer select-none"
            @click="toggleEnum('hidden', !isEnumActive('hidden'))"
          >
            <div class="flex items-center space-x-2 min-w-0 pr-2">
              <EyeOff :size="14" class="text-slate-400 shrink-0" />
              <span class="text-xs font-medium text-slate-800 dark:text-slate-200 truncate">
                {{ t("localShare.enumHidden") }}
              </span>
            </div>
            <ToggleSwitch
              :modelValue="isEnumActive('hidden')"
              class="shrink-0"
              @click.stop
              @update:modelValue="toggleEnum('hidden', $event)"
            />
          </div>

          <!-- 系统保护文件 -->
          <div
            v-tooltip.top="t('localShare.enumSystemDesc')"
            class="flex items-center justify-between px-3 py-2 rounded-xl border border-slate-200/80 dark:border-slate-700/80 bg-slate-50/50 dark:bg-slate-800/40 hover:border-primary/40 transition-colors cursor-pointer select-none"
            @click="toggleEnum('system', !isEnumActive('system'))"
          >
            <div class="flex items-center space-x-2 min-w-0 pr-2">
              <ShieldAlert :size="14" class="text-slate-400 shrink-0" />
              <span class="text-xs font-medium text-slate-800 dark:text-slate-200 truncate">
                {{ t("localShare.enumSystem") }}
              </span>
            </div>
            <ToggleSwitch
              :modelValue="isEnumActive('system')"
              class="shrink-0"
              @click.stop
              @update:modelValue="toggleEnum('system', $event)"
            />
          </div>

          <!-- 开发构建缓存 -->
          <div
            v-tooltip.top="t('localShare.enumDevBuildDesc')"
            class="flex items-center justify-between px-3 py-2 rounded-xl border border-slate-200/80 dark:border-slate-700/80 bg-slate-50/50 dark:bg-slate-800/40 hover:border-primary/40 transition-colors cursor-pointer select-none"
            @click="toggleEnum('dev_build', !isEnumActive('dev_build'))"
          >
            <div class="flex items-center space-x-2 min-w-0 pr-2">
              <Layers :size="14" class="text-slate-400 shrink-0" />
              <span class="text-xs font-medium text-slate-800 dark:text-slate-200 truncate">
                {{ t("localShare.enumDevBuild") }}
              </span>
            </div>
            <ToggleSwitch
              :modelValue="isEnumActive('dev_build')"
              class="shrink-0"
              @click.stop
              @update:modelValue="toggleEnum('dev_build', $event)"
            />
          </div>

          <!-- 临时与锁文件 -->
          <div
            v-tooltip.top="t('localShare.enumTempDesc')"
            class="flex items-center justify-between px-3 py-2 rounded-xl border border-slate-200/80 dark:border-slate-700/80 bg-slate-50/50 dark:bg-slate-800/40 hover:border-primary/40 transition-colors cursor-pointer select-none"
            @click="toggleEnum('temp', !isEnumActive('temp'))"
          >
            <div class="flex items-center space-x-2 min-w-0 pr-2">
              <Clock :size="14" class="text-slate-400 shrink-0" />
              <span class="text-xs font-medium text-slate-800 dark:text-slate-200 truncate">
                {{ t("localShare.enumTemp") }}
              </span>
            </div>
            <ToggleSwitch
              :modelValue="isEnumActive('temp')"
              class="shrink-0"
              @click.stop
              @update:modelValue="toggleEnum('temp', $event)"
            />
          </div>
        </div>
      </section>

      <!-- 模块 3：自定义匹配规则 -->
      <section class="space-y-1.5">
        <div class="flex items-center space-x-1.5">
          <FileCode :size="15" class="text-indigo-500" />
          <label class="text-xs font-semibold text-slate-800 dark:text-slate-100">
            {{ t("localShare.customRules") }}
          </label>
          <div
            v-tooltip.top="t('localShare.customRulesTip')"
            class="w-4 h-4 rounded-full bg-slate-100 dark:bg-slate-800 text-slate-400 hover:text-primary flex items-center justify-center cursor-help transition-colors"
          >
            <HelpCircle :size="12" />
          </div>
        </div>

        <!-- 规则输入框 -->
        <div class="flex items-center space-x-2">
          <InputText
            v-model="newRuleText"
            :placeholder="t('localShare.customRulesPlaceholder')"
            class="flex-1 text-xs px-3 py-1.5"
            @keydown.enter.prevent="addCustomRule"
          />
          <Button
            size="small"
            class="text-xs px-3 py-1.5 flex items-center space-x-1 shrink-0"
            :disabled="!newRuleText.trim()"
            @click="addCustomRule"
          >
            <Plus :size="13" />
            <span>{{ t("localShare.addRule") }}</span>
          </Button>
        </div>

        <!-- 规则标签列表 -->
        <div
          class="min-h-[46px] max-h-[96px] overflow-y-auto p-2 rounded-xl border border-slate-200/80 dark:border-slate-700/80 bg-slate-50/30 dark:bg-slate-800/20 flex flex-wrap gap-1.5 items-center"
        >
          <template v-if="customRulesList.length > 0">
            <div
              v-for="(rule, idx) in customRulesList"
              :key="idx"
              class="inline-flex items-center space-x-1.5 px-2 py-0.5 rounded-lg text-xs font-mono border"
              :class="
                rule.startsWith('!')
                  ? 'bg-emerald-50 text-emerald-700 border-emerald-200 dark:bg-emerald-950/40 dark:text-emerald-300 dark:border-emerald-800'
                  : 'bg-slate-100 text-slate-700 border-slate-300/80 dark:bg-slate-700 dark:text-slate-200 dark:border-slate-600'
              "
            >
              <span>{{ rule }}</span>
              <button
                type="button"
                class="hover:text-rose-500 transition-colors ml-0.5 cursor-pointer"
                @click="removeCustomRule(idx)"
              >
                <X :size="12" />
              </button>
            </div>
          </template>
          <span v-else class="text-xs text-slate-400 italic px-1">
            {{ t("localShare.noRulesYet") }}
          </span>
        </div>
      </section>
    </div>

    <template #footer>
      <div class="flex items-center justify-end space-x-2 pt-2">
        <Button
          :label="t('common.cancel')"
          severity="secondary"
          text
          size="small"
          class="text-xs! px-3! py-1.5!"
          @click="$emit('update:visible', false)"
        />
        <Button
          :label="t('common.confirm')"
          size="small"
          class="text-xs! px-4! py-1.5!"
          :loading="isSaving"
          @click="saveFilterSettings"
        />
      </div>
    </template>
  </Dialog>
</template>

<script setup lang="ts">
import { ref, watch, computed } from "vue";
import Dialog from "primevue/dialog";
import Button from "primevue/button";
import TreeSelect from "primevue/treeselect";
import ToggleSwitch from "primevue/toggleswitch";
import InputText from "primevue/inputtext";
import {
  Folder,
  FolderX,
  SlidersHorizontal,
  FileCode,
  Plus,
  X,
  HelpCircle,
  EyeOff,
  ShieldAlert,
  Layers,
  Clock,
} from "lucide-vue-next";
import { useToast } from "primevue/usetoast";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { ShareFolderModel, ShareFilterConfig, SubdirTreeNode } from "../../../../core/types";
import { useNatureI18n } from "../i18n";

const props = defineProps<{
  visible: boolean;
  share: ShareFolderModel | null;
  fn: AppFunctionContext;
}>();

const emit = defineEmits<{
  (e: "update:visible", val: boolean): void;
  (e: "saved"): void;
}>();

const { t } = useNatureI18n();
const toast = useToast();

const isSaving = ref(false);
const isLoadingTree = ref(false);
const treeNodes = ref<SubdirTreeNode[]>([]);
const selectedSubdirKeys = ref<Record<string, { checked: boolean; partialChecked: boolean }>>({});
const activeEnums = ref<Set<string>>(new Set(["hidden", "system", "dev_build", "temp"]));
const customRulesList = ref<string[]>([]);
const newRuleText = ref("");

const selectedKeysCount = computed(() => {
  return Object.values(selectedSubdirKeys.value).filter((v) => v.checked).length;
});

watch(
  () => props.visible,
  async (newVal) => {
    if (newVal && props.share) {
      initFromShare(props.share);
      await loadSubdirsTree();
    }
  }
);

function initFromShare(share: ShareFolderModel) {
  const filter = share.filter || {
    ignored_subdirs: [],
    ignored_enums: ["hidden", "system", "dev_build", "temp"],
    custom_rules: [],
  };

  // 1. 回显子目录勾选
  const keysMap: Record<string, { checked: boolean; partialChecked: boolean }> = {};
  for (const sub of filter.ignored_subdirs || []) {
    keysMap[sub] = { checked: true, partialChecked: false };
  }
  selectedSubdirKeys.value = keysMap;

  // 2. 回显常规枚举
  activeEnums.value = new Set(filter.ignored_enums || ["hidden", "system", "dev_build", "temp"]);

  // 3. 回显自定义规则
  customRulesList.value = [...(filter.custom_rules || [])];
  newRuleText.value = "";
}

function isSystemOrHiddenDir(name: string): boolean {
  const lower = (name || "").toLowerCase();
  return (
    lower.startsWith(".") ||
    lower.startsWith("$") ||
    lower.startsWith("found.") ||
    lower === "system volume information" ||
    lower === "recovery"
  );
}

async function loadSubdirsTree() {
  if (!props.share) return;
  isLoadingTree.value = true;
  try {
    const nodes = await props.fn.explorer.fetchSubdirsTree(
      props.share.path,
      undefined,
      props.fn.devices.selectedDevice
    );
    treeNodes.value = nodes.filter((n) => !isSystemOrHiddenDir(n.label));
  } catch (e: any) {
    console.error("Failed to load subdirs tree:", e);
  } finally {
    isLoadingTree.value = false;
  }
}

async function onNodeExpand(node: any) {
  if (node.children && node.children.length > 0) return;
  if (!props.share) return;
  try {
    const subNodes = await props.fn.explorer.fetchSubdirsTree(
      props.share.path,
      node.key,
      props.fn.devices.selectedDevice
    );
    node.children = subNodes.filter((n) => !isSystemOrHiddenDir(n.label));
  } catch (e) {
    console.error("Failed to load node children:", e);
  }
}

function isEnumActive(key: string): boolean {
  return activeEnums.value.has(key);
}

function toggleEnum(key: string, val: boolean) {
  if (val) {
    activeEnums.value.add(key);
  } else {
    activeEnums.value.delete(key);
  }
}

function addCustomRule() {
  const trimmed = newRuleText.value.trim();
  if (!trimmed) return;
  if (!customRulesList.value.includes(trimmed)) {
    customRulesList.value.push(trimmed);
  }
  newRuleText.value = "";
}

function removeCustomRule(index: number) {
  customRulesList.value.splice(index, 1);
}

async function saveFilterSettings() {
  if (!props.share) return;
  isSaving.value = true;
  try {
    const ignoredSubdirs = Object.entries(selectedSubdirKeys.value)
      .filter(([_, v]) => v.checked)
      .map(([k]) => k);

    const filterConfig: ShareFilterConfig = {
      ignored_subdirs: ignoredSubdirs,
      ignored_enums: Array.from(activeEnums.value),
      custom_rules: customRulesList.value,
    };

    const ok = await props.fn.explorer.updateShareFilter(
      props.share.path,
      filterConfig,
      props.fn.devices.selectedDevice
    );

    if (ok) {
      toast.add({
        severity: "success",
        summary: t("common.saved"),
        detail: t("localShare.saveFilterSuccess"),
        life: 2500,
      });
      emit("update:visible", false);
      emit("saved");
    } else {
      toast.add({
        severity: "error",
        summary: t("common.error"),
        detail: t("shareFilter.saveFailedDetail"),
        life: 2500,
      });
    }
  } catch (e: any) {
    toast.add({
      severity: "error",
      summary: t("common.error"),
      detail: e?.message || t("shareFilter.networkFailedDetail"),
      life: 2500,
    });
  } finally {
    isSaving.value = false;
  }
}
</script>
