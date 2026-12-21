<template>
  <component
    :is="iconComponent"
    :name="file.name"
    :size="size"
  />
</template>

<script setup lang="ts">
import { computed } from "vue";
import type { FileItemModel } from "../../../../core/types";
import { getFileTypeInfo } from "../../../../core/utils/mime";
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
    size?: number;
  }>(),
  { size: 32 }
);

const ICON_MAP: Record<string, any> = {
  archive: NatureArchiveIcon,
  executable: NatureExecutableIcon,
  code: NatureCodeIcon,
  database: NatureDatabaseIcon,
  word: NatureWordIcon,
  excel: NatureExcelIcon,
  pdf: NaturePdfIcon,
  presentation: NaturePptIcon,
  psd: NaturePsdIcon,
  ai: NatureAiIcon,
  cdr: NatureCdrIcon,
  cad: NatureCadIcon,
  audio: NatureAudioIcon,
  disk: NatureDiskIcon,
  model3d: NatureModel3dIcon,
  videoproj: NatureVideoProjectIcon,
  ebook: NatureEbookIcon,
  font: NatureFontIcon,
  torrent: NatureTorrentIcon,
  certificate: NatureCertificateIcon,
  rawphoto: NatureRawPhotoIcon,
};

const iconComponent = computed(() => {
  const info = getFileTypeInfo(props.file.name, props.file.mime_type);
  return ICON_MAP[info.category] || NatureDefaultFileIcon;
});
</script>
