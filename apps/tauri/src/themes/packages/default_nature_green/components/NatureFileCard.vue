<template>
  <div
    :data-selectable-path="file.path"
    @click="handleClick"
    @dblclick="emit('open', file)"
    @contextmenu.prevent="emit('contextmenu', $event, file)"
    class="nature-grid-item group relative w-full p-2 rounded-xl border transition-colors duration-150 cursor-pointer select-none flex flex-col items-center justify-start"
    :class="[
      isSelected
        ? 'nature-grid-item-active'
        : 'border-transparent'
    ]"
    v-tooltip.bottom="{ value: fileTooltip, showDelay: 400 }"
  >
    <!-- 上半部分：大号图标 / 媒体缩略图 (无底框色块，居中自由舒展，对标 Spacedrive) -->
    <div
      class="w-full flex items-center justify-center shrink-0 relative"
      :style="{ height: `${iconBoxHeight}px` }"
    >
      <!-- 1. 真实多媒体缩略图 (圆角方块，带微投影和边框) -->
      <div
        v-if="file.thumbnail_url && !imgError"
        class="rounded-xl overflow-hidden border border-slate-200/90 dark:border-slate-700/90 shadow-xs relative bg-slate-100 dark:bg-slate-800 flex items-center justify-center shrink-0"
        :style="{ width: `${thumbSize}px`, height: `${thumbSize}px` }"
      >
        <img
          :src="effectiveThumbUrl"
          :alt="file.name"
          class="smooth-thumb-img w-full h-full object-cover object-top select-none"
          loading="lazy"
          decoding="async"
          @error="handleImgError"
        />
        <!-- 视频角标 (右下角半透明胶囊) -->
        <div
          v-if="typeInfo.category === 'video'"
          class="absolute bottom-1 right-1 bg-black/75 backdrop-blur-xs text-white rounded px-1.5 py-0.5 flex items-center shadow-xs"
        >
          <Play :size="9" class="fill-current" />
        </div>
      </div>

      <!-- 2. 压缩包专属动态大图标 -->
      <NatureArchiveIcon
        v-else-if="typeInfo.category === 'archive'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 3. 可执行应用程序专属动态大图标 (带齿轮联动、横幅与动态扩展名) -->
      <NatureExecutableIcon
        v-else-if="typeInfo.category === 'executable'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 4. 代码类源码文件专属动态大图标 (带 3D 括号、横幅与动态扩展名) -->
      <NatureCodeIcon
        v-else-if="typeInfo.category === 'code'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 5. 数据库存储类文件专属动态大图标 (带 3 层存储柱体、横幅与动态扩展名) -->
      <NatureDatabaseIcon
        v-else-if="typeInfo.category === 'database'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 6. Word 文档专属动态大图标 -->
      <NatureWordIcon
        v-else-if="typeInfo.category === 'word'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 7. Excel 电子表格专属动态大图标 -->
      <NatureExcelIcon
        v-else-if="typeInfo.category === 'excel'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 8. PDF 文档专属动态大图标 -->
      <NaturePdfIcon
        v-else-if="typeInfo.category === 'pdf'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 9. PPT 演示文稿专属动态大图标 -->
      <NaturePptIcon
        v-else-if="typeInfo.category === 'presentation'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 10. Photoshop 设计文件专属动态大图标 (Ps) -->
      <NaturePsdIcon
        v-else-if="typeInfo.category === 'psd'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 10. Illustrator 设计文件专属动态大图标 (Ai) -->
      <NatureAiIcon
        v-else-if="typeInfo.category === 'ai'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 11. CorelDRAW 设计文件专属动态大图标 (CDR) -->
      <NatureCdrIcon
        v-else-if="typeInfo.category === 'cdr'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 12. AutoCAD 设计工程文件专属动态大图标 (CAD) -->
      <NatureCadIcon
        v-else-if="typeInfo.category === 'cad'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 13. 音频音乐专属动态大图标 (黑胶唱片) -->
      <NatureAudioIcon
        v-else-if="typeInfo.category === 'audio'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 14. 虚拟光盘与系统镜像专属动态大图标 (光盘) -->
      <NatureDiskIcon
        v-else-if="typeInfo.category === 'disk'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 15. 3D 建模工程专属动态大图标 (3D旋转) -->
      <NatureModel3dIcon
        v-else-if="typeInfo.category === 'model3d'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 16. 视频工程专属动态大图标 (场记牌) -->
      <NatureVideoProjectIcon
        v-else-if="typeInfo.category === 'videoproj'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 17. 电子书专属动态大图标 (书本) -->
      <NatureEbookIcon
        v-else-if="typeInfo.category === 'ebook'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 18. 字体资产专属动态大图标 (字体字模) -->
      <NatureFontIcon
        v-else-if="typeInfo.category === 'font'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 19. 种子下载文件专属动态大图标 (BT) -->
      <NatureTorrentIcon
        v-else-if="typeInfo.category === 'torrent'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 20. 安全证书与密钥凭据专属动态大图标 (安全盾) -->
      <NatureCertificateIcon
        v-else-if="typeInfo.category === 'certificate'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 21. 相机原生 RAW 摄影资产专属动态大图标 (相机) -->
      <NatureRawPhotoIcon
        v-else-if="typeInfo.category === 'rawphoto'"
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 22. 匹配不到的默认文件图标 (统一框架，文件.svg 图案，带横幅与动态扩展名) -->
      <NatureDefaultFileIcon
        v-else
        :name="file.name"
        :size="iconSize"
        class="transition-transform duration-150 group-hover:scale-105"
      />

      <!-- 勾选指示器 (浮动在左上角，hover 或已选中时显示) -->
      <button
        type="button"
        class="absolute -top-1 -left-1 z-10 rounded-md transition-opacity focus-visible:opacity-100"
        :class="isSelected ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'"
        :aria-label="t('common.selectNamedItem', { name: file.name })"
        :aria-pressed="isSelected"
        @click.stop="emit('toggleSelect', file.path)"
        @dblclick.stop
      >
        <span
          class="flex h-5 w-5 items-center justify-center rounded-md shadow-xs transition-colors"
          :class="[
            isSelected
              ? 'bg-primary text-white'
              : 'bg-white/95 dark:bg-slate-800 border border-slate-300 dark:border-slate-600 hover:border-primary text-slate-400'
          ]"
        >
          <Check :size="11" stroke-width="3" aria-hidden="true" />
        </span>
      </button>
    </div>

    <!-- 下半部分：文件名 (最多两行，居中对齐，选中时展现 Spacedrive 标志性高亮胶囊) -->
    <div class="w-full mt-1.5 flex items-start justify-center text-center">
      <span
        class="min-w-0 [overflow-wrap:anywhere] transition-colors px-1.5 py-0.5 rounded-md"
        :class="[
          cardSize < 90 ? 'text-xs leading-[1.3] line-clamp-1' : 'text-xs leading-[1.4] line-clamp-2',
          isSelected
            ? 'bg-primary text-white font-medium shadow-xs'
            : 'text-slate-700 dark:text-slate-200 group-hover:text-primary dark:group-hover:text-primary-300 font-medium'
        ]"
      >
        {{ file.name }}
      </span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch } from "vue";
import { Check, Play } from "lucide-vue-next";
import type { FileItemModel } from "../../../../core/types";
import { formatBytes, formatDate } from "../../../../core/utils/format";
import { getFileTypeInfo } from "../../../../core/utils/mime";
import { isModKey } from "../../../../core/utils/platform";
import { natureT as t } from "../i18n";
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

const props = withDefaults(
  defineProps<{
    file: FileItemModel;
    isSelected: boolean;
    cardSize?: number;
  }>(),
  {
    cardSize: 112,
  }
);

const iconBoxHeight = computed(() => Math.round(props.cardSize * 0.65));
const iconSize = computed(() => Math.round(props.cardSize * 0.58));
const thumbSize = computed(() => Math.round(props.cardSize * 0.60));

const imgError = ref(false);
const retryCount = ref(0);
let retryTimer: ReturnType<typeof setTimeout> | null = null;

const effectiveThumbUrl = computed(() => {
  if (!props.file.thumbnail_url) return "";
  const ver = (props.file as any)?.thumbnail_version || retryCount.value;
  if (!ver) return props.file.thumbnail_url;
  const sep = props.file.thumbnail_url.includes("?") ? "&" : "?";
  return `${props.file.thumbnail_url}${sep}v=${ver}`;
});

watch(
  () => [props.file.thumbnail_url, (props.file as any)?.thumbnail_version, props.file.path],
  () => {
    imgError.value = false;
    retryCount.value = 0;
    if (retryTimer) {
      clearTimeout(retryTimer);
      retryTimer = null;
    }
  }
);

function handleImgError() {
  imgError.value = true;
  if (retryCount.value < 3) {
    if (retryTimer) clearTimeout(retryTimer);
    retryTimer = setTimeout(() => {
      retryCount.value++;
      imgError.value = false;
    }, 2500);
  }
}

const emit = defineEmits<{
  (e: "open", file: FileItemModel): void;
  (e: "select", file: FileItemModel, ev: MouseEvent): void;
  (e: "toggleSelect", path: string): void;
  (e: "contextmenu", ev: MouseEvent, file: FileItemModel): void;
  (e: "matchPoster", file: FileItemModel): void;
}>();

const typeInfo = computed(() => getFileTypeInfo(props.file.name, props.file.mime_type));

const fileTooltip = computed(() => {
  return t("fileCard.tooltip", {
    name: props.file.name,
    size: formatBytes(props.file.size),
    date: formatDate(props.file.modified_at),
  });
});

const handleClick = (e: MouseEvent) => {
  if (isModKey(e)) {
    emit("toggleSelect", props.file.path);
  } else {
    emit("select", props.file, e);
  }
};
</script>

<style scoped>
.smooth-thumb-img {
  image-rendering: auto;
  image-rendering: smooth;
  image-rendering: high-quality;
  filter: blur(0.2px);
}
</style>
