<template>
  <div class="nature-file-table overflow-x-auto rounded-xl border select-none">
    <table class="w-full min-w-[620px] table-fixed border-collapse text-left">
      <thead>
        <tr class="border-b border-black/[0.04] dark:border-white/[0.06] nature-file-table-header text-xs font-semibold text-slate-500 dark:text-slate-400">
          <th class="w-12 px-3 py-2.5 text-center">
            <Checkbox
              :binary="true"
              :modelValue="isAllSelected"
              :aria-label="t('common.selectAll')"
              @update:modelValue="toggleSelectAll"
            />
          </th>
          <th class="px-3 py-2">{{ t("fileTable.name") }}</th>
          <th class="w-24 px-3 py-2.5">{{ t("fileTable.size") }}</th>
          <th class="w-28 px-3 py-2.5">{{ t("fileTable.type") }}</th>
          <th class="w-40 px-3 py-2.5">{{ t("fileTable.modifiedAt") }}</th>
          <th class="w-20 px-3 py-2.5 text-right">{{ t("fileTable.actions") }}</th>
        </tr>
      </thead>
      <tbody class="divide-y divide-black/[0.03] dark:divide-white/[0.04] text-[14px]">
        <tr
          v-for="folder in folders"
          :key="folder.path"
          :data-selectable-path="folder.path"
          class="nature-directory-row cursor-pointer"
          :class="{ 'nature-directory-row-selected': selectedPaths.has(folder.path) }"
          @click="isModKey($event) ? emit('toggleSelect', folder.path) : emit('selectFolder', folder.path)"
          @dblclick="emit('openFolder', folder.path)"
          @contextmenu.prevent="emit('folderContextmenu', $event, folder)"
        >
          <td class="px-3 py-2 text-center" @click.stop @dblclick.stop>
            <Checkbox
              binary
              :model-value="selectedPaths.has(folder.path)"
              :aria-label="t('common.selectNamedItem', { name: folder.name })"
              @update:model-value="emit('toggleSelect', folder.path)"
            />
          </td>
          <td class="px-3 py-2 font-medium">
            <div class="flex items-center gap-2.5">
              <NatureFolderIcon :size="32" :is-empty="folder.item_count === 0" />
              <span class="min-w-0 truncate" :title="folder.name">{{ folder.name }}</span>
              <span class="shrink-0 text-xs tabular-nums text-slate-500 dark:text-slate-400">{{ folder.item_count }} {{ t("common.items") }}</span>
            </div>
          </td>
          <td class="px-3 py-2 text-xs tabular-nums text-slate-500 dark:text-slate-400">—</td>
          <td class="px-3 py-2 text-xs text-slate-500 dark:text-slate-400">{{ t("common.folders") }}</td>
          <td class="px-3 py-2 text-xs tabular-nums text-slate-500 dark:text-slate-400">—</td>
          <td class="px-3 py-2 text-right">
            <Button
              text rounded severity="secondary" size="small"
              class="w-6 h-6 p-0 inline-flex items-center justify-center"
              :aria-label="t('common.itemActions', { name: folder.name })"
              @click.stop="emit('folderContextmenu', $event, folder)"
              @dblclick.stop
            >
              <MoreVertical :size="13" />
            </Button>
          </td>
        </tr>
        <tr
          v-for="file in files"
          :key="file.path"
          :data-selectable-path="file.path"
          @click="handleRowClick($event, file)"
          @dblclick="emit('open', file)"
          @contextmenu.prevent="emit('contextmenu', $event, file)"
          class="nature-directory-row group cursor-pointer"
          :class="{ 'nature-directory-row-selected': selectedPaths.has(file.path) }"
        >
          <td class="px-3 py-2 text-center" @click.stop>
            <Checkbox
              :binary="true"
              :modelValue="selectedPaths.has(file.path)"
              :aria-label="t('common.selectNamedItem', { name: file.name })"
              @update:modelValue="emit('toggleSelect', file.path)"
            />
          </td>
          <td class="px-3 py-2 font-medium text-slate-800 dark:text-slate-100">
            <div class="flex items-center space-x-2.5">
              <div
                v-if="file.thumbnail_url && !failedThumbs.has(file.path)"
                class="w-8 h-8 rounded-lg overflow-hidden border border-slate-200/90 dark:border-slate-700 shadow-2xs relative bg-slate-100 dark:bg-slate-800 shrink-0 flex items-center justify-center"
              >
                <img
                  :src="file.thumbnail_url"
                  :alt="file.name"
                  class="w-full h-full object-cover object-top"
                  loading="lazy"
                  @error="failedThumbs.add(file.path)"
                />
                <div
                  v-if="getType(file).category === 'video'"
                  class="absolute bottom-0.5 right-0.5 bg-black/75 text-white rounded p-0.5 flex items-center"
                >
                  <Play :size="8" class="fill-current" />
                </div>
              </div>
              <div
                v-else
                class="w-8 h-8 rounded-lg flex items-center justify-center shrink-0"
              >
                <!-- 压缩包专属动态图标 (带拉链、横幅与动态扩展名) -->
                <NatureArchiveIcon
                  v-if="getType(file).category === 'archive'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 可执行程序专属动态图标 (带齿轮联动、横幅与动态扩展名) -->
                <NatureExecutableIcon
                  v-else-if="getType(file).category === 'executable'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 代码类源码文件专属动态图标 (带 3D 括号、横幅与动态扩展名) -->
                <NatureCodeIcon
                  v-else-if="getType(file).category === 'code'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 数据库存储类文件专属动态图标 (带 3 层存储柱体、横幅与动态扩展名) -->
                <NatureDatabaseIcon
                  v-else-if="getType(file).category === 'database'"
                  :name="file.name"
                  :size="26"
                />

                <!-- Word 文档专属动态图标 -->
                <NatureWordIcon
                  v-else-if="getType(file).category === 'word'"
                  :name="file.name"
                  :size="26"
                />

                <!-- Excel 电子表格专属动态图标 -->
                <NatureExcelIcon
                  v-else-if="getType(file).category === 'excel'"
                  :name="file.name"
                  :size="26"
                />

                <!-- PDF 文档专属动态图标 -->
                <NaturePdfIcon
                  v-else-if="getType(file).category === 'pdf'"
                  :name="file.name"
                  :size="26"
                />

                <!-- PPT 演示文稿专属动态图标 -->
                <NaturePptIcon
                  v-else-if="getType(file).category === 'presentation'"
                  :name="file.name"
                  :size="26"
                />

                <!-- Photoshop 设计文件专属动态图标 (Ps) -->
                <NaturePsdIcon
                  v-else-if="getType(file).category === 'psd'"
                  :name="file.name"
                  :size="26"
                />

                <!-- Illustrator 设计文件专属动态图标 (Ai) -->
                <NatureAiIcon
                  v-else-if="getType(file).category === 'ai'"
                  :name="file.name"
                  :size="26"
                />

                <!-- CorelDRAW 设计文件专属动态图标 (CDR) -->
                <NatureCdrIcon
                  v-else-if="getType(file).category === 'cdr'"
                  :name="file.name"
                  :size="26"
                />

                <!-- AutoCAD 设计工程文件专属动态图标 (CAD) -->
                <NatureCadIcon
                  v-else-if="getType(file).category === 'cad'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 音频音乐专属动态图标 (黑胶唱片) -->
                <NatureAudioIcon
                  v-else-if="getType(file).category === 'audio'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 虚拟光盘与系统镜像专属动态图标 (光盘) -->
                <NatureDiskIcon
                  v-else-if="getType(file).category === 'disk'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 3D 建模工程专属动态图标 (3D旋转) -->
                <NatureModel3dIcon
                  v-else-if="getType(file).category === 'model3d'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 视频工程专属动态图标 (场记牌) -->
                <NatureVideoProjectIcon
                  v-else-if="getType(file).category === 'videoproj'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 电子书专属动态图标 (书本) -->
                <NatureEbookIcon
                  v-else-if="getType(file).category === 'ebook'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 字体资产专属动态图标 (字体字模) -->
                <NatureFontIcon
                  v-else-if="getType(file).category === 'font'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 种子下载文件专属动态图标 (BT) -->
                <NatureTorrentIcon
                  v-else-if="getType(file).category === 'torrent'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 安全证书与密钥凭据专属动态图标 (安全盾) -->
                <NatureCertificateIcon
                  v-else-if="getType(file).category === 'certificate'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 相机原生 RAW 摄影资产专属动态图标 (相机) -->
                <NatureRawPhotoIcon
                  v-else-if="getType(file).category === 'rawphoto'"
                  :name="file.name"
                  :size="26"
                />

                <!-- 默认匹配不到的文件统一兜底图标 (文件.svg 样式) -->
                <NatureDefaultFileIcon
                  v-else
                  :name="file.name"
                  :size="26"
                />
              </div>
              <span class="min-w-0 truncate" :title="file.name">{{ file.name }}</span>
            </div>
          </td>
          <td class="whitespace-nowrap px-3 py-2 text-xs tabular-nums text-slate-500 dark:text-slate-400">
            {{ formatBytes(file.size) }}
          </td>
          <td class="truncate px-3 py-2 text-xs text-slate-500 dark:text-slate-400" :title="file.mime_type">
            {{ file.mime_type?.split('/')[1] || file.mime_type || '—' }}
          </td>
          <td class="whitespace-nowrap px-3 py-2 text-xs tabular-nums text-slate-500 dark:text-slate-400">
            {{ formatDate(file.modified_at) }}
          </td>
          <td class="px-3 py-2 text-right">
            <Button
              text
              rounded
              severity="secondary"
              size="small"
              class="w-6 h-6 p-0 text-slate-400 hover:text-slate-600 inline-flex items-center justify-center"
              :aria-label="t('common.itemActions', { name: file.name })"
              @click.stop="emit('contextmenu', $event, file)"
            >
              <MoreVertical :size="13" />
            </Button>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>

<script setup lang="ts">
import { computed, reactive } from "vue";
import Checkbox from "primevue/checkbox";
import Button from "primevue/button";
import { MoreVertical, Play } from "lucide-vue-next";
import type { FileItemModel, SubdirectoryModel } from "../../../../core/types";
import NatureFolderIcon from "../icons/NatureFolderIcon.vue";
import { formatBytes, formatDate } from "../../../../core/utils/format";
import { natureT as t } from "../i18n";
import { getFileTypeInfo } from "../../../../core/utils/mime";
import { isModKey } from "../../../../core/utils/platform";
import NatureArchiveIcon from "../icons/NatureArchiveIcon.vue";
import NatureExecutableIcon from "../icons/NatureExecutableIcon.vue";
import NatureCodeIcon from "../icons/NatureCodeIcon.vue";
import NatureDatabaseIcon from "../icons/NatureDatabaseIcon.vue";
import NatureWordIcon from "../icons/NatureWordIcon.vue";
import NatureExcelIcon from "../icons/NatureExcelIcon.vue";
import NaturePdfIcon from "../icons/NaturePdfIcon.vue";
import NaturePptIcon from "../icons/NaturePptIcon.vue";
import NaturePsdIcon from "../icons/NaturePsdIcon.vue";
import NatureAiIcon from "../icons/NatureAiIcon.vue";
import NatureCdrIcon from "../icons/NatureCdrIcon.vue";
import NatureCadIcon from "../icons/NatureCadIcon.vue";
import NatureAudioIcon from "../icons/NatureAudioIcon.vue";
import NatureDiskIcon from "../icons/NatureDiskIcon.vue";
import NatureModel3dIcon from "../icons/NatureModel3dIcon.vue";
import NatureVideoProjectIcon from "../icons/NatureVideoProjectIcon.vue";
import NatureEbookIcon from "../icons/NatureEbookIcon.vue";
import NatureFontIcon from "../icons/NatureFontIcon.vue";
import NatureTorrentIcon from "../icons/NatureTorrentIcon.vue";
import NatureCertificateIcon from "../icons/NatureCertificateIcon.vue";
import NatureRawPhotoIcon from "../icons/NatureRawPhotoIcon.vue";
import NatureDefaultFileIcon from "../icons/NatureDefaultFileIcon.vue";

const props = defineProps<{
  folders: SubdirectoryModel[];
  files: FileItemModel[];
  selectedPaths: Set<string>;
}>();

const failedThumbs = reactive(new Set<string>());

const emit = defineEmits<{
  (e: "open", file: FileItemModel): void;
  (e: "openFolder", path: string): void;
  (e: "selectFolder", path: string): void;
  (e: "folderContextmenu", ev: MouseEvent, folder: SubdirectoryModel): void;
  (e: "select", file: FileItemModel, ev: MouseEvent): void;
  (e: "toggleSelect", path: string): void;
  (e: "selectAll"): void;
  (e: "clearSelection"): void;
  (e: "contextmenu", ev: MouseEvent, file: FileItemModel): void;
}>();

const handleRowClick = (e: MouseEvent, file: FileItemModel) => {
  if (isModKey(e)) {
    emit("toggleSelect", file.path);
  } else {
    emit("select", file, e);
  }
};

const getType = (file: FileItemModel) => getFileTypeInfo(file.name, file.mime_type);

const isAllSelected = computed(
  () => props.files.length + props.folders.length > 0
    && props.files.every((file) => props.selectedPaths.has(file.path))
    && props.folders.every((folder) => props.selectedPaths.has(folder.path))
);

const toggleSelectAll = () => {
  if (isAllSelected.value) {
    emit("clearSelection");
  } else {
    emit("selectAll");
  }
};
</script>
