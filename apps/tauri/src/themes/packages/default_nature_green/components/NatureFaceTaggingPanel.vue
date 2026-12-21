<template>
  <div class="space-y-5 font-sans">
    <!-- 顶部说明与操作栏 -->
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 flex-1">
        <h3 class="flex items-center gap-2 text-base font-semibold text-slate-800 dark:text-slate-100">
          <Users :size="17" class="text-primary" />
          {{ t('faceTagging.title') }}
        </h3>
        <p class="mt-1 text-xs text-slate-500 dark:text-slate-400 leading-relaxed">
          {{ t('faceTagging.desc') }}
        </p>
      </div>

      <div class="flex items-center gap-2 shrink-0">
        <Button
          v-if="fn.ai.registeredPersons.length > 0 && fn.ai.faceEngineReady"
          size="small"
          severity="secondary"
          outlined
          class="text-xs py-1.5 px-3 font-normal flex items-center gap-1.5"
          @click="openTestDialog"
        >
          <ScanSearch :size="14" />
          <span>{{ t('faceTagging.testBtn') }}</span>
        </Button>
        <Button
          size="small"
          class="text-xs py-1.5 px-3 font-medium flex items-center gap-1.5"
          :disabled="!fn.ai.faceEngineReady"
          @click="openAddDialog()"
        >
          <UserPlus :size="14" />
          <span>{{ t('faceTagging.addPersonBtn') }}</span>
        </Button>
      </div>
    </div>

    <!-- 本地识别能力状态提示 -->
    <div
      v-if="!fn.ai.faceEngineReady"
      class="rounded-xl border border-amber-500/30 bg-amber-500/10 p-4 text-xs text-amber-900 dark:text-amber-200 space-y-3"
    >
      <div class="flex items-start justify-between gap-3">
        <div class="space-y-1">
          <div class="font-semibold flex items-center gap-1.5 text-sm text-amber-900 dark:text-amber-100">
            <DownloadCloud v-if="!fn.ai.isFaceModelDownloading" :size="16" class="text-amber-600 dark:text-amber-400" />
            <Loader2 v-else :size="16" class="text-amber-600 dark:text-amber-400 animate-spin" />
            <span v-if="fn.ai.isFaceModelDownloading">
              {{ fn.ai.faceModelStatus.state === 'extracting' ? t('faceTagging.extractingModel') : t('faceTagging.downloadingModel') }}
            </span>
            <span v-else-if="fn.ai.faceModelStatus.state === 'failed'">
              {{ t('faceTagging.downloadFailed') }}
            </span>
            <span v-else>
              {{ t('faceTagging.notDownloaded') }}
            </span>
          </div>
          <p class="leading-relaxed opacity-90 text-xs">
            <template v-if="fn.ai.isFaceModelDownloading">
              {{ t('faceTagging.downloadingDesc') }}
            </template>
            <template v-else-if="fn.ai.faceModelStatus.state === 'failed'">
              {{ t('faceTagging.downloadErrorDesc', { err: fn.ai.faceModelStatus.error_message || t('faceTagging.networkTimeout') }) }}
            </template>
            <template v-else>
              {{ t('faceTagging.notDownloadedDesc') }}
            </template>
          </p>
        </div>

        <!-- 操作按钮区 -->
        <div class="flex items-center gap-2 shrink-0">
          <template v-if="fn.ai.isFaceModelDownloading">
            <Button
              size="small"
              severity="danger"
              outlined
              class="text-xs py-1.5 px-3"
              @click="fn.ai.cancelFaceModelDownload(localEndpoint)"
            >
              {{ t('common.cancel') }}
            </Button>
          </template>
          <template v-else>
            <Button
              size="small"
              severity="warn"
              class="text-xs py-1.5 px-3 flex items-center gap-1.5 shadow-sm font-medium"
              :loading="fn.ai.faceLoading"
              @click="fn.ai.startFaceModelDownload(undefined, localEndpoint)"
            >
              <Download :size="14" />
              <span>{{ fn.ai.faceModelStatus.state === 'failed' ? t('faceTagging.retryDownloadBtn') : t('faceTagging.downloadBtn') }}</span>
            </Button>
          </template>
        </div>
      </div>

      <!-- 进度条（下载或解压中显示） -->
      <div v-if="fn.ai.isFaceModelDownloading" class="space-y-1.5 pt-1">
        <div class="w-full bg-amber-500/20 rounded-full h-2 overflow-hidden">
          <div
            class="bg-amber-500 h-2 rounded-full transition-all duration-300"
            :style="{ width: `${Math.max(5, fn.ai.faceModelStatus.progress_pct || 0)}%` }"
          ></div>
        </div>
        <div class="flex items-center justify-between text-[11px] text-amber-800/80 dark:text-amber-200/80 font-mono">
          <span>{{ fn.ai.faceModelStatus.speed_text || t('faceTagging.transferring') }}</span>
          <span>{{ fn.ai.faceModelStatus.progress_pct }}%</span>
        </div>
      </div>

      <!-- 辅助路径信息 -->
      <div class="flex flex-wrap items-center gap-2 pt-1 border-t border-amber-500/20">
        <span class="text-[11px] text-amber-800/70 dark:text-amber-300/70">{{ t('faceTagging.modelPathLabel') }}</span>
        <code class="px-2 py-0.5 rounded bg-white/70 dark:bg-slate-900/50 border border-amber-500/20 font-mono text-[11px] break-all select-text">
          {{ fn.ai.faceModelStatus.target_dir || fn.ai.faceModelsDir || "models/face" }}
        </code>
        <Button
          size="small"
          severity="secondary"
          text
          class="text-[11px] py-0.5 px-1.5"
          @click="handleCopyPath(fn.ai.faceModelStatus.target_dir || fn.ai.faceModelsDir || 'models/face')"
        >
          {{ t('faceTagging.copyBtn') }}
        </Button>
        <Button
          size="small"
          severity="secondary"
          text
          class="text-[11px] py-0.5 px-1.5"
          :loading="fn.ai.faceLoading"
          @click="fn.ai.loadRegisteredFaces(localEndpoint)"
        >
          {{ t('faceTagging.redetectBtn') }}
        </Button>
      </div>
    </div>

    <div
      v-else
      class="nature-ai-group rounded-xl border px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs"
    >
      <div class="flex items-center gap-2 text-slate-600 dark:text-slate-300">
        <span class="w-2 h-2 rounded-full bg-emerald-500 shrink-0"></span>
        <span v-if="fn.ai.registeredPersons.length === 0">
          {{ t('faceTagging.readyEmpty') }}
        </span>
        <span v-else>
          {{ t('faceTagging.readyWithCountPrefix') }}<strong>{{ fn.ai.registeredPersons.length }}</strong>{{ t('faceTagging.readyWithCountSuffix') }}
        </span>
      </div>
      <span class="text-[11px] text-slate-400 dark:text-slate-500">
        {{ t('faceTagging.localPrivacyNote') }}
      </span>
    </div>

    <!-- 空状态引导 -->
    <div
      v-if="fn.ai.registeredPersons.length === 0"
      class="nature-ai-group rounded-2xl border border-dashed p-8 text-center space-y-3"
    >
      <div class="w-12 h-12 mx-auto rounded-2xl bg-emerald-500/10 text-primary flex items-center justify-center">
        <Users :size="24" />
      </div>
      <div class="space-y-1">
        <div class="text-sm font-semibold text-slate-800 dark:text-slate-100">{{ t('faceTagging.emptyTitle') }}</div>
        <p class="text-xs text-slate-500 dark:text-slate-400 max-w-sm mx-auto leading-relaxed">
          {{ t('faceTagging.emptyDesc') }}
        </p>
      </div>
      <div class="pt-1">
        <Button
          size="small"
          class="text-xs py-1.5 px-4 font-medium inline-flex items-center gap-1.5"
          :disabled="!fn.ai.faceEngineReady"
          @click="openAddDialog()"
        >
          <UserPlus :size="14" />
          <span>{{ t('faceTagging.addFirstBtn') }}</span>
        </Button>
      </div>
    </div>

    <!-- 已标记人物列表（单列紧凑排版，头像点击可放大预览） -->
    <div v-else class="space-y-2.5">
      <div
        v-for="person in fn.ai.registeredPersons"
        :key="person.name"
        class="nature-ai-group rounded-xl border px-3.5 py-2.5 flex items-center justify-between gap-3 transition-all"
      >
        <div class="flex items-center gap-3 min-w-0 flex-1">
          <!-- 紧凑小头像（点击放大预览） -->
          <button
            type="button"
            class="w-11 h-11 rounded-full overflow-hidden shrink-0 border border-slate-200/80 dark:border-slate-700/80 bg-emerald-500/10 flex items-center justify-center transition-transform"
            :class="person.has_avatar ? 'cursor-pointer hover:scale-105 hover:ring-2 hover:ring-primary/40' : 'cursor-default'"
            :title="person.has_avatar ? t('faceTagging.zoomAvatarTip') : person.name"
            @click="openAvatarPreview(person)"
          >
            <img
              v-if="person.has_avatar"
              :src="avatarUrl(person.primary_id)"
              :alt="person.name"
              class="w-full h-full object-cover"
            />
            <span v-else class="text-sm font-bold text-primary">
              {{ person.name.slice(0, 1) }}
            </span>
          </button>

          <!-- 姓名、备注与参考照数量 -->
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2 min-w-0">
              <span class="font-semibold text-sm text-slate-800 dark:text-slate-100 truncate">
                {{ person.name }}
              </span>
              <Tag
                v-if="person.role"
                :value="person.role"
                severity="secondary"
                class="text-[11px] font-normal px-2 py-0.5 shrink-0"
              />
            </div>
            <div class="text-[11px] text-slate-400 dark:text-slate-500 mt-0.5">
              {{ t('faceTagging.sampleCount', { count: person.sample_count }) }}
            </div>
          </div>
        </div>

        <!-- 操作按钮 -->
        <div class="flex items-center gap-1 shrink-0">
          <Button
            size="small"
            severity="secondary"
            text
            class="w-8 h-8 p-0 flex items-center justify-center"
            :title="t('faceTagging.supplementTip')"
            @click="openAddDialog(person)"
          >
            <ImagePlus :size="15" />
          </Button>
          <Button
            size="small"
            severity="secondary"
            text
            class="w-8 h-8 p-0 flex items-center justify-center"
            :title="t('faceTagging.editPersonTip')"
            @click="openEditDialog(person)"
          >
            <Pencil :size="14" />
          </Button>
          <Button
            size="small"
            severity="danger"
            text
            class="w-8 h-8 p-0 flex items-center justify-center"
            :title="t('faceTagging.deletePersonTip')"
            @click="handleDeletePerson(person)"
          >
            <Trash2 :size="14" />
          </Button>
        </div>
      </div>
    </div>

    <!-- 头像放大预览弹窗 -->
    <Dialog
      v-model:visible="avatarPreviewVisible"
      modal
      dismissableMask
      :header="avatarPreviewTitle"
      :style="{ width: 'min(340px, calc(100vw - 2rem))' }"
      class="select-none font-sans"
    >
      <div v-if="avatarPreviewUrl" class="flex flex-col items-center py-2 space-y-2">
        <img
          :src="avatarPreviewUrl"
          :alt="avatarPreviewTitle"
          class="w-60 h-60 rounded-2xl object-cover border border-slate-200 dark:border-slate-700 shadow-sm"
        />
      </div>
    </Dialog>

    <!-- 添加 / 补充人物弹窗（支持单人照与合照点选） -->
    <Dialog
      v-model:visible="addDialogVisible"
      modal
      :header="supplementTarget ? t('faceTagging.supplementHeader', { name: supplementTarget.name }) : t('faceTagging.addHeader')"
      :style="{ width: 'min(540px, calc(100vw - 2rem))' }"
      class="select-none font-sans"
    >
      <div class="space-y-4 py-1 text-sm">
        <!-- 选图区 -->
        <div
          class="rounded-xl border-2 border-dashed border-slate-300/80 dark:border-slate-600/80 hover:border-primary/70 transition-colors p-5 text-center cursor-pointer bg-slate-50/60 dark:bg-slate-800/40 space-y-2"
          @click="triggerAddFileInput"
          @dragover.prevent
          @drop.prevent="handleAddFileDrop"
        >
          <input
            ref="addFileInputRef"
            type="file"
            accept="image/*"
            class="hidden"
            @change="handleAddFileSelected"
          />
          <div class="w-10 h-10 mx-auto rounded-xl bg-emerald-500/10 text-primary flex items-center justify-center">
            <Loader2 v-if="isDetecting" :size="20" class="animate-spin" />
            <Upload v-else :size="20" />
          </div>
          <div class="text-xs font-medium text-slate-700 dark:text-slate-200">
            {{ isDetecting ? t('faceTagging.detectingFaces') : t('faceTagging.dropPhotoHint') }}
          </div>
          <div class="text-[11px] text-slate-400">
            {{ t('faceTagging.photoFormatHint') }}
          </div>
        </div>

        <div v-if="detectError" class="text-xs text-rose-600 dark:text-rose-400 bg-rose-500/10 border border-rose-500/20 rounded-lg px-3 py-2">
          {{ detectError }}
        </div>

        <!-- 检测到的人脸选择区 -->
        <div v-if="detectedFaces.length > 0" class="space-y-2.5">
          <div class="flex items-center justify-between text-xs">
            <span class="font-medium text-slate-700 dark:text-slate-200">
              {{ detectedFaces.length === 1 ? t('faceTagging.singleFaceLocated') : t('faceTagging.multiFaceDetected', { count: detectedFaces.length }) }}
            </span>
            <span v-if="savedCandidateIds.size > 0" class="text-emerald-600 dark:text-emerald-400 font-medium">
              {{ t('faceTagging.groupSavedCount', { count: savedCandidateIds.size }) }}
            </span>
          </div>

          <div class="flex flex-wrap gap-2.5">
            <button
              v-for="(face, idx) in detectedFaces"
              :key="face.candidate_id"
              type="button"
              class="relative w-16 h-16 rounded-xl overflow-hidden border-2 transition-all cursor-pointer shrink-0"
              :class="
                selectedCandidateId === face.candidate_id
                  ? 'border-primary ring-2 ring-primary/30 scale-105'
                  : savedCandidateIds.has(face.candidate_id)
                    ? 'border-emerald-500/60 opacity-75'
                    : 'border-slate-200 dark:border-slate-700 hover:border-primary/50'
              "
              @click="selectCandidate(face.candidate_id)"
            >
              <img :src="face.preview_data_url" :alt="t('faceTagging.faceAlt', { idx: idx + 1 })" class="w-full h-full object-cover" />
              <span
                v-if="savedCandidateIds.has(face.candidate_id)"
                class="absolute bottom-0.5 right-0.5 w-4 h-4 rounded-full bg-emerald-500 text-white flex items-center justify-center shadow"
              >
                <Check :size="11" />
              </span>
            </button>
          </div>
        </div>

        <!-- 姓名与备注输入 -->
        <div v-if="selectedCandidateId" class="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-1">
          <div>
            <label for="face-person-name" class="block text-xs font-semibold text-slate-700 dark:text-slate-200 mb-1.5">
              {{ t('faceTagging.nameLabel') }} <span class="text-rose-500">*</span>
            </label>
            <InputText
              id="face-person-name"
              v-model="formName"
              :disabled="!!supplementTarget"
              :placeholder="t('faceTagging.namePlaceholder')"
              class="w-full text-sm py-1.5 px-3"
              @keydown.enter.prevent="handleSaveFace"
            />
          </div>
          <div>
            <div class="flex items-center gap-1.5 mb-1.5">
              <label for="face-person-role" class="text-xs font-semibold text-slate-700 dark:text-slate-200">
                {{ t('faceTagging.noteLabel') }}
              </label>
              <span
                v-tooltip.top="{
                  value: roleTooltipText,
                  showDelay: 100,
                  pt: { text: '!text-xs !leading-relaxed !max-w-[280px] !whitespace-pre-line' }
                }"
                class="inline-flex items-center justify-center w-4 h-4 rounded-full bg-slate-200 dark:bg-slate-700 text-slate-600 dark:text-slate-300 text-[11px] font-bold cursor-help hover:bg-emerald-100 hover:text-emerald-700 dark:hover:bg-emerald-950 dark:hover:text-emerald-300 transition-colors shrink-0"
                :title="roleTooltipText"
              >
                !
              </span>
            </div>
            <InputText
              id="face-person-role"
              v-model="formRole"
              :disabled="!!supplementTarget"
              :placeholder="t('faceTagging.notePlaceholder')"
              class="w-full text-sm py-1.5 px-3"
              @keydown.enter.prevent="handleSaveFace"
            />
          </div>
        </div>
      </div>

      <template #footer>
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="text-xs px-3" @click="addDialogVisible = false" />
        <Button
          size="small"
          class="text-xs px-4 font-normal flex items-center gap-1.5"
          :disabled="!selectedCandidateId || !formName.trim()"
          :loading="isSavingFace"
          @click="handleSaveFace"
        >
          <Check :size="14" />
          <span>{{ t('faceTagging.saveBtn') }}</span>
        </Button>
      </template>
    </Dialog>

    <!-- 编辑人物弹窗 -->
    <Dialog
      v-model:visible="editDialogVisible"
      modal
      :header="t('faceTagging.editHeader')"
      :style="{ width: 'min(420px, calc(100vw - 2rem))' }"
      class="select-none font-sans"
    >
      <div class="space-y-3.5 py-1 text-sm">
        <div>
          <label for="face-edit-name" class="block text-xs font-semibold text-slate-700 dark:text-slate-200 mb-1.5">{{ t('faceTagging.nameLabel') }}</label>
          <InputText id="face-edit-name" v-model="editName" :placeholder="t('faceTagging.namePlaceholder')" class="w-full text-sm py-1.5 px-3" />
        </div>
        <div>
          <div class="flex items-center gap-1.5 mb-1.5">
            <label for="face-edit-role" class="text-xs font-semibold text-slate-700 dark:text-slate-200">{{ t('faceTagging.noteLabel') }}</label>
            <span
              v-tooltip.top="{
                value: roleTooltipText,
                showDelay: 100,
                pt: { text: '!text-xs !leading-relaxed !max-w-[280px] !whitespace-pre-line' }
              }"
              class="inline-flex items-center justify-center w-4 h-4 rounded-full bg-slate-200 dark:bg-slate-700 text-slate-600 dark:text-slate-300 text-[11px] font-bold cursor-help hover:bg-emerald-100 hover:text-emerald-700 dark:hover:bg-emerald-950 dark:hover:text-emerald-300 transition-colors shrink-0"
              :title="roleTooltipText"
            >
              !
            </span>
          </div>
          <InputText id="face-edit-role" v-model="editRole" class="w-full text-sm py-1.5 px-3" :placeholder="t('faceTagging.notePlaceholder')" />
        </div>
      </div>
      <template #footer>
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="text-xs px-3" @click="editDialogVisible = false" />
        <Button size="small" class="text-xs px-4 font-normal" :loading="isUpdatingPerson" @click="handleUpdatePerson">
          <span>{{ t('faceTagging.saveBtn') }}</span>
        </Button>
      </template>
    </Dialog>

    <!-- 测试识别弹窗 -->
    <Dialog
      v-model:visible="testDialogVisible"
      modal
      :header="t('faceTagging.testHeader')"
      :style="{ width: 'min(520px, calc(100vw - 2rem))' }"
      class="select-none font-sans"
    >
      <div class="space-y-4 py-1 text-sm">
        <div
          class="rounded-xl border-2 border-dashed border-slate-300/80 dark:border-slate-600/80 hover:border-primary/70 transition-colors p-5 text-center cursor-pointer bg-slate-50/60 dark:bg-slate-800/40 space-y-2"
          @click="triggerTestFileInput"
        >
          <input
            ref="testFileInputRef"
            type="file"
            accept="image/*"
            class="hidden"
            @change="handleTestFileSelected"
          />
          <div class="w-10 h-10 mx-auto rounded-xl bg-emerald-500/10 text-primary flex items-center justify-center">
            <Loader2 v-if="isTesting" :size="20" class="animate-spin" />
            <ScanSearch v-else :size="20" />
          </div>
          <div class="text-xs font-medium text-slate-700 dark:text-slate-200">
            {{ isTesting ? t('faceTagging.testingMatch') : t('faceTagging.testSelectHint') }}
          </div>
        </div>

        <div v-if="testError" class="text-xs text-rose-600 dark:text-rose-400 bg-rose-500/10 border border-rose-500/20 rounded-lg px-3 py-2">
          {{ testError }}
        </div>

        <div v-if="testResults.length > 0" class="space-y-2">
          <div class="text-xs font-medium text-slate-600 dark:text-slate-300">
            {{ t('faceTagging.testResultCount', { count: testResults.length }) }}
          </div>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <div
              v-for="(item, idx) in testResults"
              :key="idx"
              class="rounded-xl border border-slate-200/80 dark:border-slate-700/80 p-2.5 flex items-center gap-3 bg-white/70 dark:bg-slate-800/50"
            >
              <img :src="item.preview_data_url" :alt="t('faceTagging.testResultAlt', { idx: idx + 1 })" class="w-12 h-12 rounded-full object-cover shrink-0 border border-slate-200 dark:border-slate-700" />
              <div class="min-w-0 flex-1 space-y-1">
                <div class="flex items-center gap-1.5">
                  <Tag
                    v-if="item.matched_name"
                    :value="item.matched_name"
                    severity="success"
                    class="text-xs font-medium"
                  />
                  <Tag
                    v-else
                    :value="t('faceTagging.unmatchedPerson')"
                    severity="secondary"
                    class="text-xs font-normal"
                  />
                </div>
                <div class="text-[11px] text-slate-400">
                  <span v-if="item.role">{{ item.role }} · </span>
                  {{ t('faceTagging.similarityLabel', { pct: Math.round(item.similarity * 100) }) }}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <template #footer>
        <Button :label="t('common.close')" severity="secondary" text size="small" class="text-xs px-3" @click="testDialogVisible = false" />
      </template>
    </Dialog>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, onUnmounted } from "vue";
import Button from "primevue/button";
import Dialog from "primevue/dialog";
import InputText from "primevue/inputtext";
import Tag from "primevue/tag";
import { useToast } from "primevue/usetoast";
import {
  Users,
  UserPlus,
  ScanSearch,
  ImagePlus,
  Pencil,
  Trash2,
  Upload,
  Check,
  Loader2,
  Download,
  DownloadCloud,
} from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const toast = useToast();
const localEndpoint = computed(() => props.fn.devices.localDevice.endpoint);
const roleTooltipText = computed(() => t("faceTagging.roleHelpText"));

function avatarUrl(primaryId: number): string {
  return props.fn.ai.getFaceAvatarUrl(primaryId, localEndpoint.value);
}

// ==================== 头像放大预览 ====================
const avatarPreviewVisible = ref(false);
const avatarPreviewUrl = ref("");
const avatarPreviewTitle = ref("");

function openAvatarPreview(person: { name: string; role: string | null; primary_id: number; has_avatar: boolean }) {
  if (!person.has_avatar) return;
  avatarPreviewUrl.value = avatarUrl(person.primary_id);
  avatarPreviewTitle.value = person.role ? `${person.name}（${person.role}）` : person.name;
  avatarPreviewVisible.value = true;
}

async function handleCopyPath(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast.add({ severity: "success", summary: t("faceTagging.copiedPath"), detail: text, life: 2500 });
  } catch {
    toast.add({ severity: "warn", summary: t("faceTagging.copyFailed"), detail: t("faceTagging.copyManual"), life: 2500 });
  }
}

// ==================== 添加 / 补充人物弹窗 ====================
const addDialogVisible = ref(false);
const supplementTarget = ref<{ name: string; role: string | null } | null>(null);
const addFileInputRef = ref<HTMLInputElement | null>(null);
const isDetecting = ref(false);
const detectError = ref<string | null>(null);
const detectedFaces = ref<Array<{ candidate_id: string; score: number; preview_data_url: string }>>([]);
const selectedCandidateId = ref<string | null>(null);
const savedCandidateIds = ref<Set<string>>(new Set());
const formName = ref("");
const formRole = ref("");
const isSavingFace = ref(false);

function openAddDialog(existing?: { name: string; role: string | null }) {
  supplementTarget.value = existing ? { name: existing.name, role: existing.role } : null;
  formName.value = existing?.name || "";
  formRole.value = existing?.role || "";
  detectError.value = null;
  detectedFaces.value = [];
  selectedCandidateId.value = null;
  savedCandidateIds.value = new Set();
  addDialogVisible.value = true;
}

function triggerAddFileInput() {
  addFileInputRef.value?.click();
}

function handleAddFileDrop(e: DragEvent) {
  const file = e.dataTransfer?.files?.[0];
  if (file) runFaceDetect(file);
}

function handleAddFileSelected(e: Event) {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (file) runFaceDetect(file);
}

async function runFaceDetect(file: File) {
  isDetecting.value = true;
  detectError.value = null;
  detectedFaces.value = [];
  selectedCandidateId.value = null;
  savedCandidateIds.value = new Set();

  try {
    const res = await props.fn.ai.detectFacesInPhoto(file, localEndpoint.value);
    if (!res.success) {
      detectError.value = res.message || t("faceTagging.detectPhotoFailed");
      return;
    }
    if (res.faces.length === 0) {
      detectError.value = t("faceTagging.noClearFace");
      return;
    }
    detectedFaces.value = res.faces;
    selectedCandidateId.value = res.faces[0].candidate_id;
  } finally {
    isDetecting.value = false;
  }
}

async function runFaceDetectByPath(imagePath: string) {
  isDetecting.value = true;
  detectError.value = null;
  detectedFaces.value = [];
  selectedCandidateId.value = null;
  savedCandidateIds.value = new Set();

  try {
    const res = await props.fn.ai.detectFacesInPath(imagePath, localEndpoint.value);
    if (!res.success) {
      detectError.value = res.message || t("faceTagging.detectPhotoFailed");
      return;
    }
    if (res.faces.length === 0) {
      detectError.value = t("faceTagging.noClearFace");
      return;
    }
    detectedFaces.value = res.faces;
    selectedCandidateId.value = res.faces[0].candidate_id;
  } finally {
    isDetecting.value = false;
  }
}

function selectCandidate(candidateId: string) {
  selectedCandidateId.value = candidateId;
  if (!supplementTarget.value) {
    formName.value = "";
    formRole.value = "";
  }
}

async function handleSaveFace() {
  if (!selectedCandidateId.value || !formName.value.trim()) return;
  isSavingFace.value = true;
  try {
    const res = await props.fn.ai.registerFaceCandidate(
      {
        candidate_id: selectedCandidateId.value,
        name: formName.value.trim(),
        role: formRole.value.trim() || undefined,
      },
      localEndpoint.value
    );
    if (res.success) {
      toast.add({
        severity: "success",
        summary: supplementTarget.value ? t("faceTagging.supplementedToast") : t("faceTagging.taggedToast"),
        detail: t("faceTagging.savedPersonDetail", { name: formName.value.trim() }),
        life: 2500,
      });

      const nextSaved = new Set(savedCandidateIds.value);
      nextSaved.add(selectedCandidateId.value);
      savedCandidateIds.value = nextSaved;

      // 如果是补充参考照或单人照，直接关闭弹窗；如果是合照且还有未标记的人脸，自动跳到下一张脸方便连续标完
      const nextUnmarked = detectedFaces.value.find((f) => !nextSaved.has(f.candidate_id));
      if (supplementTarget.value || !nextUnmarked) {
        addDialogVisible.value = false;
      } else {
        selectedCandidateId.value = nextUnmarked.candidate_id;
        formName.value = "";
        formRole.value = "";
      }
    } else {
      toast.add({
        severity: "error",
        summary: t("faceTagging.saveFailed"),
        detail: res.message || t("faceTagging.pleaseRetry"),
        life: 3000,
      });
    }
  } finally {
    isSavingFace.value = false;
  }
}

// ==================== 编辑人物弹窗 ====================
const editDialogVisible = ref(false);
const editingOldName = ref("");
const editName = ref("");
const editRole = ref("");
const isUpdatingPerson = ref(false);

function openEditDialog(person: { name: string; role: string | null }) {
  editingOldName.value = person.name;
  editName.value = person.name;
  editRole.value = person.role || "";
  editDialogVisible.value = true;
}

async function handleUpdatePerson() {
  if (!editName.value.trim()) {
    toast.add({ severity: "warn", summary: t("faceTagging.tipTitle"), detail: t("faceTagging.nameRequired"), life: 2500 });
    return;
  }
  isUpdatingPerson.value = true;
  try {
    const res = await props.fn.ai.updateFacePerson(
      {
        old_name: editingOldName.value,
        new_name: editName.value.trim(),
        role: editRole.value.trim() || undefined,
      },
      localEndpoint.value
    );
    if (res.success) {
      toast.add({ severity: "success", summary: t("faceTagging.updatedToast"), life: 2500 });
      editDialogVisible.value = false;
    } else {
      toast.add({ severity: "error", summary: t("faceTagging.updateFailed"), detail: res.message, life: 3000 });
    }
  } finally {
    isUpdatingPerson.value = false;
  }
}

async function handleDeletePerson(person: { name: string }) {
  if (!confirm(t("faceTagging.confirmDelete", { name: person.name }))) return;
  const res = await props.fn.ai.deleteFacePerson(person.name, localEndpoint.value);
  if (res.success) {
    toast.add({ severity: "success", summary: t("faceTagging.removedToast"), detail: person.name, life: 2500 });
  } else {
    toast.add({ severity: "error", summary: t("faceTagging.removeFailed"), detail: res.message, life: 3000 });
  }
}

// ==================== 测试识别弹窗 ====================
const testDialogVisible = ref(false);
const testFileInputRef = ref<HTMLInputElement | null>(null);
const isTesting = ref(false);
const testError = ref<string | null>(null);
const testResults = ref<
  Array<{
    matched_name: string | null;
    role: string | null;
    similarity: number;
    preview_data_url: string;
  }>
>([]);

function openTestDialog() {
  testError.value = null;
  testResults.value = [];
  testDialogVisible.value = true;
}

function triggerTestFileInput() {
  testFileInputRef.value?.click();
}

async function handleTestFileSelected(e: Event) {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (!file) return;

  isTesting.value = true;
  testError.value = null;
  testResults.value = [];
  try {
    const res = await props.fn.ai.testFacesInPhoto(file, localEndpoint.value);
    if (!res.success) {
      testError.value = res.message || t("faceTagging.recognizeFailed");
      return;
    }
    if (res.faces.length === 0) {
      testError.value = t("faceTagging.noFaceDetected");
      return;
    }
    testResults.value = res.faces;
  } finally {
    isTesting.value = false;
  }
}

async function runFaceTestByPath(imagePath: string) {
  isTesting.value = true;
  testError.value = null;
  testResults.value = [];
  try {
    const res = await props.fn.ai.testFacesInPath(imagePath, localEndpoint.value);
    if (!res.success) {
      testError.value = res.message || t("faceTagging.recognizeFailed");
      return;
    }
    if (res.faces.length === 0) {
      testError.value = t("faceTagging.noFaceDetected");
      return;
    }
    testResults.value = res.faces;
  } finally {
    isTesting.value = false;
  }
}

// 当“添加人物”或“测试识别”弹窗打开时，接管桌面端原生文件拖拽并禁止触发全局“投送文件”弹窗
watch([addDialogVisible, testDialogVisible], ([addOpen, testOpen]) => {
  if (addOpen) {
    props.fn.ai.setFaceDropHandler((paths) => {
      if (paths[0]) runFaceDetectByPath(paths[0]);
    });
  } else if (testOpen) {
    props.fn.ai.setFaceDropHandler((paths) => {
      if (paths[0]) runFaceTestByPath(paths[0]);
    });
  } else {
    props.fn.ai.setFaceDropHandler(null);
  }
});

onUnmounted(() => {
  props.fn.ai.setFaceDropHandler(null);
});
</script>
