<template>
  <!-- 1. 图片预览器 (基于 PhotoSwipe v5 深度定制的深暗玻璃拟物全屏画廊) -->
  <Teleport to="body">
    <div
      v-if="isPswpOpen"
      class="fixed inset-0 pointer-events-none z-[100002] flex flex-col justify-between p-4 sm:p-6 select-none font-sans"
    >
      <!-- 1.1 顶部浮动信息与控制栏 -->
      <header
        class="pointer-events-auto flex items-center justify-between mx-auto max-w-5xl w-full px-4 py-2.5 rounded-2xl bg-slate-950/75 dark:bg-black/80 backdrop-blur-xl border border-white/10 shadow-2xl transition-all"
        @click.stop
      >
        <!-- 左侧：文件基础信息与尺寸 -->
        <div class="flex items-center space-x-3 min-w-0">
          <div class="w-2 h-2 rounded-full bg-primary animate-pulse shrink-0"></div>
          <span
            class="text-sm font-medium text-white truncate max-w-[200px] sm:max-w-md"
            :title="currentImageFile?.name"
          >
            {{ currentImageFile?.name }}
          </span>
          <span class="text-xs text-slate-400 font-mono shrink-0 hidden sm:inline-block">
            {{ formatBytes(currentImageFile?.size || 0) }}
          </span>
          <span
            v-if="currentDimensions.w && currentDimensions.h"
            class="text-[11px] px-2 py-0.5 rounded-md bg-white/10 text-slate-300 font-mono shrink-0 hidden md:inline-block"
          >
            {{ currentDimensions.w }} × {{ currentDimensions.h }}
          </span>
        </div>

        <!-- 右侧：页码指示器与快捷关闭 -->
        <div class="flex items-center space-x-3 shrink-0">
          <div class="text-xs text-slate-300 font-mono px-2.5 py-1 rounded-lg bg-white/5 border border-white/10">
            <span class="text-primary font-bold">{{ currentIndex + 1 }}</span>
            <span class="text-slate-500 mx-1">/</span>
            <span>{{ imageList.length }}</span>
          </div>

          <button
            class="p-1.5 rounded-xl text-slate-300 hover:text-white hover:bg-white/10 transition-colors"
            :title="t('mediaPreview.closeEscTip')"
            @click="handleClose"
          >
            <X :size="18" />
          </button>
        </div>
      </header>

      <!-- 1.2 左右悬浮切换按钮 -->
      <div class="pointer-events-none absolute inset-y-0 inset-x-4 flex items-center justify-between">
        <button
          v-if="imageList.length > 1"
          class="pointer-events-auto w-11 h-11 rounded-full flex items-center justify-center bg-slate-950/70 hover:bg-primary/25 border border-white/10 text-slate-300 hover:text-primary transition-all duration-150 backdrop-blur-md shadow-xl active:scale-95"
          :title="t('mediaPreview.prevPhotoTip')"
          @click.stop="handlePrev"
        >
          <ChevronLeft :size="22" />
        </button>
        <div v-else></div>

        <button
          v-if="imageList.length > 1"
          class="pointer-events-auto w-11 h-11 rounded-full flex items-center justify-center bg-slate-950/70 hover:bg-primary/25 border border-white/10 text-slate-300 hover:text-primary transition-all duration-150 backdrop-blur-md shadow-xl active:scale-95"
          :title="t('mediaPreview.nextPhotoTip')"
          @click.stop="handleNext"
        >
          <ChevronRight :size="22" />
        </button>
      </div>

      <!-- 1.3 底部浮动区：操作工具栏 + 胶卷缩略图栏 (Viewer.js 风格) -->
      <footer
        class="pointer-events-auto flex flex-col items-center mx-auto max-w-4xl w-full space-y-3"
        @click.stop
      >
        <!-- 操作按钮群 (深暗磨砂 + 强调色激活) -->
        <div
          class="flex items-center space-x-1 sm:space-x-1.5 px-3 py-1.5 rounded-2xl bg-slate-950/80 dark:bg-black/85 backdrop-blur-xl border border-white/10 shadow-2xl text-slate-300"
        >
          <!-- 缩小 -->
          <button
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :title="t('mediaPreview.zoomOutTip')"
            @click="handleZoomOut"
          >
            <ZoomOut :size="17" />
          </button>

          <!-- 缩放重置/1:1 切换 -->
          <button
            class="px-2 py-1 rounded-xl text-xs font-mono hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :title="isActualSize ? t('mediaPreview.fitWindowTip') : t('mediaPreview.actualSizeTip')"
            @click="handleToggleActualSize"
          >
            {{ isActualSize ? t("mediaPreview.fitShort") : "1:1" }}
          </button>

          <!-- 放大 -->
          <button
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :title="t('mediaPreview.zoomInTip')"
            @click="handleZoomIn"
          >
            <ZoomIn :size="17" />
          </button>

          <div class="h-4 w-[1px] bg-white/15 mx-1"></div>

          <!-- 逆时针旋转 -->
          <button
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :title="t('mediaPreview.rotateLeftTip')"
            @click="handleRotateLeft"
          >
            <RotateCcw :size="17" />
          </button>

          <!-- 顺时针旋转 -->
          <button
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :title="t('mediaPreview.rotateRightTip')"
            @click="handleRotateRight"
          >
            <RotateCw :size="17" />
          </button>

          <!-- 水平镜像翻转 -->
          <button
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :class="{ 'text-primary bg-primary/20': isFlipped }"
            :title="t('mediaPreview.flipHTip')"
            @click="handleToggleFlip"
          >
            <FlipHorizontal :size="17" />
          </button>

          <!-- 插件声明的图片预览工具栏动作（如图片编辑插件的“编辑”） -->
          <template v-if="imagePluginActions.length > 0">
            <div class="h-4 w-[1px] bg-white/15 mx-1"></div>
            <button
              v-for="matched in imagePluginActions"
              :key="`${matched.plugin_id}:${matched.action.id}`"
              :disabled="matched.disabled"
              class="px-2.5 py-1.5 rounded-xl flex items-center space-x-1.5 text-xs font-medium transition-colors"
              :class="
                matched.disabled
                  ? 'text-slate-500 cursor-not-allowed opacity-50'
                  : 'text-emerald-300 hover:bg-primary/25 hover:text-white active:scale-95 cursor-pointer'
              "
              :title="
                matched.disabled
                  ? matched.disabled_reason || t('mediaPreview.readonlyDirTip')
                  : `${matched.action.label} (${matched.plugin_name})`
              "
              @click="handleTriggerImagePluginAction(matched)"
            >
              <component :is="resolvePreviewPluginIcon(matched.action.icon)" :size="15" />
              <span>{{ matched.action.label }}</span>
            </button>
          </template>

          <div class="h-4 w-[1px] bg-white/15 mx-1"></div>

          <!-- 定位本地目录 (仅本机文件展示) -->
          <button
            v-if="isLocalDevice"
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :title="t('mediaPreview.openFolderTip')"
            @click="handleOpenInFolder"
          >
            <FolderOpen :size="17" />
          </button>

          <!-- 复制链接 -->
          <button
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95 relative"
            :title="isCopied ? t('mediaPreview.copiedTip') : t('mediaPreview.copyDirectUrlTip')"
            @click="handleCopyLink"
          >
            <Check v-if="isCopied" :size="17" class="text-primary" />
            <Copy v-else :size="17" />
          </button>

          <!-- 原图下载 -->
          <button
            class="p-2 rounded-xl hover:bg-primary/25 hover:text-primary transition-colors active:scale-95"
            :title="t('mediaPreview.downloadOrigImgTip')"
            @click="handleDownload"
          >
            <Download :size="17" />
          </button>

          <!-- 全屏切换 -->
          <button
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :title="isFullscreen ? t('mediaPreview.exitFullscreenTip') : t('mediaPreview.fullscreenTip')"
            @click="handleToggleFullscreen"
          >
            <Minimize v-if="isFullscreen" :size="17" />
            <Maximize v-else :size="17" />
          </button>
        </div>

        <!-- 缩略图胶卷条 (Viewer.js 体验，窗口虚拟化切片，万张照片零卡顿) -->
        <div
          v-if="imageList.length > 1"
          ref="filmstripRef"
          class="flex items-center space-x-2.5 max-w-full overflow-x-auto py-2 px-3 rounded-2xl bg-slate-950/75 dark:bg-black/80 backdrop-blur-xl border border-white/10 shadow-2xl scrollbar-none"
        >
          <div
            v-for="entry in visibleImageFilmstrip"
            :key="entry.item.path"
            class="relative shrink-0 w-12 h-12 rounded-xl overflow-hidden cursor-pointer border-2 transition-all duration-200"
            :class="[
              entry.index === currentIndex
                ? 'border-primary shadow-primary-sm ring-2 ring-primary/40 scale-105 opacity-100'
                : 'border-white/10 opacity-40 hover:opacity-90 hover:border-white/40 scale-100'
            ]"
            :title="entry.item.name"
            @click="selectSlide(entry.index)"
          >
            <img
              :src="entry.item.thumbnail_url || getStreamUrl(entry.item)"
              :alt="entry.item.name"
              class="w-full h-full object-cover object-top select-none"
              loading="lazy"
              decoding="async"
            />
          </div>
        </div>
      </footer>
    </div>
  </Teleport>

  <!-- 2. 全屏深暗拟物视频播放器 (与图片画廊 100% 保持极致统一的高定视觉) -->
  <Teleport to="body">
    <div
      v-if="isVideoModalOpen"
      class="fixed inset-0 z-[100001] flex flex-col justify-between p-4 sm:p-6 select-none font-sans bg-slate-950/90 dark:bg-black/95 backdrop-blur-2xl transition-all"
    >
      <!-- 2.1 顶部浮动信息与控制栏 (深暗磨砂胶囊) -->
      <header
        class="pointer-events-auto flex items-center justify-between mx-auto max-w-5xl w-full px-4 py-2.5 rounded-2xl bg-slate-950/75 dark:bg-black/80 backdrop-blur-xl border border-white/10 shadow-2xl transition-all"
        @click.stop
      >
        <!-- 左侧：文件基础信息、大小与解码状态 -->
        <div class="flex items-center space-x-3 min-w-0">
          <div class="w-2 h-2 rounded-full bg-primary animate-pulse shrink-0"></div>
          <span
            class="text-sm font-medium text-white truncate max-w-[200px] sm:max-w-md"
            :title="currentVideoFile?.name"
          >
            {{ currentVideoFile?.name }}
          </span>
          <span class="text-xs text-slate-400 font-mono shrink-0 hidden sm:inline-block">
            {{ formatBytes(currentVideoFile?.size || 0) }}
          </span>
          <span
            v-if="!isPlayableInWeb || webDecodeError"
            class="text-[10px] font-mono px-2.5 py-0.5 rounded-full bg-emerald-500/20 text-emerald-400 border border-emerald-500/30 shrink-0 hidden md:inline-block"
          >
            {{ t('mediaPreview.hwPassThroughReady') }}
          </span>
          <span
            v-else
            class="text-[10px] font-mono px-2.5 py-0.5 rounded-full bg-white/10 text-slate-300 shrink-0 hidden md:inline-block"
          >
            {{ t('mediaPreview.webNativeRender') }}
          </span>
        </div>

        <!-- 右侧：外调专业播放器快捷胶囊 + 集数指示器 + 关闭按钮 -->
        <div class="flex items-center space-x-3 shrink-0">
          <!-- 专业播放器快捷呼出 -->
          <button
            class="flex items-center space-x-1.5 px-3 py-1.5 rounded-xl bg-white/5 hover:bg-white/10 text-xs text-slate-300 hover:text-white border border-white/10 transition-all active:scale-95"
            :class="{ 'text-primary border-primary/40 bg-primary/10 animate-pulse': fn.explorer.isExternalPlayerRunning }"
            :title="fn.explorer.isExternalPlayerRunning ? t('mediaPreview.extPlayerRunningTip') : t('mediaPreview.extPlayerIdleTip')"
            @click="handleLaunchProfessionalPlayer"
          >
            <MonitorPlay :size="14" class="text-primary" />
            <span class="hidden sm:inline">{{ fn.explorer.isExternalPlayerRunning ? t('mediaPreview.playingStatus') : t('mediaPreview.proPlayerBtn') }}</span>
          </button>

          <!-- 序号胶囊 -->
          <div v-if="videoList.length > 1" class="text-xs text-slate-300 font-mono px-2.5 py-1 rounded-lg bg-white/5 border border-white/10">
            <span class="text-primary font-bold">{{ currentVideoIndex + 1 }}</span>
            <span class="text-slate-500 mx-1">/</span>
            <span>{{ videoList.length }}</span>
          </div>

          <!-- 关闭按钮 -->
          <button
            class="p-1.5 rounded-xl text-slate-300 hover:text-white hover:bg-white/10 transition-colors"
            :title="t('mediaPreview.closeEscTip')"
            @click="isVideoModalOpen = false"
          >
            <X :size="18" />
          </button>
        </div>
      </header>

      <!-- 2.2 左右悬浮翻页按钮 -->
      <div class="pointer-events-none absolute inset-y-0 inset-x-4 flex items-center justify-between z-10">
        <button
          v-if="videoList.length > 1"
          class="pointer-events-auto w-11 h-11 rounded-full flex items-center justify-center bg-slate-950/70 hover:bg-primary/25 border border-white/10 text-slate-300 hover:text-primary transition-all duration-150 backdrop-blur-md shadow-xl active:scale-95 disabled:opacity-30 disabled:pointer-events-none"
          :disabled="currentVideoIndex === 0"
          :title="t('mediaPreview.prevVideoTip')"
          @click.stop="handlePrevVideo"
        >
          <ChevronLeft :size="22" />
        </button>
        <div v-else></div>

        <button
          v-if="videoList.length > 1"
          class="pointer-events-auto w-11 h-11 rounded-full flex items-center justify-center bg-slate-950/70 hover:bg-primary/25 border border-white/10 text-slate-300 hover:text-primary transition-all duration-150 backdrop-blur-md shadow-xl active:scale-95 disabled:opacity-30 disabled:pointer-events-none"
          :disabled="currentVideoIndex >= videoList.length - 1"
          :title="t('mediaPreview.nextVideoTip')"
          @click.stop="handleNextVideo"
        >
          <ChevronRight :size="22" />
        </button>
      </div>

      <!-- 2.3 中央视口舞台：自适应视频流或 8K 硬解胶囊 -->
      <main class="flex-1 flex items-center justify-center min-h-0 w-full p-2 sm:p-4 my-2 relative overflow-hidden">
        <!-- 模式 A：Webview2 可解码渲染模式 -->
        <template v-if="isPlayableInWeb && !webDecodeError">
          <div class="relative max-h-full max-w-5xl w-full flex items-center justify-center">
            <video
              v-if="currentVideoFile"
              :key="currentVideoFile.path"
              :src="getStreamUrl(currentVideoFile.path)"
              controls
              autoplay
              @error="handleVideoError"
              class="max-h-[72vh] max-w-full rounded-2xl shadow-2xl border border-white/10 bg-black/60 object-contain"
            ></video>
          </div>
        </template>

        <!-- 模式 B：8K / MKV / 解码受限 智能引导卡片 (深暗拟物霓虹质感) -->
        <template v-else>
          <div class="max-w-md w-full p-8 rounded-3xl bg-slate-950/80 backdrop-blur-2xl border border-emerald-500/25 shadow-2xl flex flex-col items-center text-center">
            <div class="relative mb-5">
              <div class="absolute -inset-4 rounded-full bg-primary/20 blur-xl animate-pulse"></div>
              <div class="relative w-20 h-20 rounded-2xl bg-gradient-to-br from-slate-900 to-slate-800 border border-emerald-500/30 flex items-center justify-center text-primary shadow-2xl">
                <Tv :size="40" />
              </div>
              <span class="absolute -bottom-1 -right-1 px-2 py-0.5 rounded-md text-[10px] font-bold bg-primary text-slate-950 shadow-md">
                {{ t('mediaPreview.heavy8kBadge') }}
              </span>
            </div>

            <h3 class="text-base font-semibold text-white mb-2">
              {{ isHeavyVideo(currentVideoFile).reason || t('mediaPreview.heavyDefaultReason') }}
            </h3>

            <p class="text-xs text-slate-400 leading-relaxed mb-6">
              {{
                webDecodeError ||
                t('mediaPreview.heavyDesc')
              }}
            </p>

            <button
              class="flex items-center justify-center space-x-2 w-full py-3 px-6 rounded-2xl text-sm font-semibold transition-all shadow-xl active:scale-95"
              :class="
                fn.explorer.isExternalPlayerRunning
                  ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/40 animate-pulse'
                  : 'bg-primary hover:bg-primary-hover text-slate-950 shadow-primary-sm hover:shadow-primary'
              "
              @click="handleLaunchProfessionalPlayer"
            >
              <MonitorPlay :size="18" />
              <span>{{ fn.explorer.isExternalPlayerRunning ? t('mediaPreview.extPlayerPlayingBtn') : t('mediaPreview.extPlayerLaunchBtn') }}</span>
            </button>

            <span class="text-[11px] text-slate-500 mt-4 font-mono">
              {{ t('mediaPreview.hwPassThroughNote') }}
            </span>
          </div>
        </template>
      </main>

      <!-- 2.4 底部浮动区：操作工具栏 + 视频缩略图胶卷条 -->
      <footer
        class="pointer-events-auto flex flex-col items-center mx-auto max-w-4xl w-full space-y-3 z-10"
        @click.stop
      >
        <!-- 操作按钮群 -->
        <div
          class="flex items-center space-x-1 sm:space-x-1.5 px-3 py-1.5 rounded-2xl bg-slate-950/80 dark:bg-black/85 backdrop-blur-xl border border-white/10 shadow-2xl text-slate-300"
        >
          <!-- 定位本地目录 (仅本机文件展示) -->
          <button
            v-if="isLocalDevice"
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :title="t('mediaPreview.openFolderTip')"
            @click="handleOpenVideoInFolder"
          >
            <FolderOpen :size="17" />
          </button>

          <!-- 复制链接 -->
          <button
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95 relative"
            :title="isVideoCopied ? t('mediaPreview.copiedTip') : t('mediaPreview.copyStreamUrlTip')"
            @click="handleCopyVideoLink"
          >
            <Check v-if="isVideoCopied" :size="17" class="text-primary" />
            <Copy v-else :size="17" />
          </button>

          <!-- 视频下载 -->
          <button
            class="p-2 rounded-xl hover:bg-primary/25 hover:text-primary transition-colors active:scale-95"
            :title="t('mediaPreview.downloadVideoTip')"
            @click="handleDownloadVideo"
          >
            <Download :size="17" />
          </button>

          <!-- 启动专业播放器 -->
          <button
            class="p-2 rounded-xl hover:bg-primary/25 hover:text-primary transition-colors active:scale-95"
            :title="t('mediaPreview.openProPlayerTip')"
            @click="handleLaunchProfessionalPlayer"
          >
            <MonitorPlay :size="17" />
          </button>

          <!-- 全屏切换 -->
          <button
            class="p-2 rounded-xl hover:bg-white/10 hover:text-white transition-colors active:scale-95"
            :title="isFullscreen ? t('mediaPreview.exitFullscreenTip') : t('mediaPreview.fullscreenTip')"
            @click="handleToggleFullscreen"
          >
            <Minimize v-if="isFullscreen" :size="17" />
            <Maximize v-else :size="17" />
          </button>
        </div>

        <!-- 视频胶卷缩略图条 (Viewer.js 体验，自动聚焦并跟随高亮) -->
        <div
          v-if="videoList.length > 1"
          ref="videoFilmstripRef"
          class="flex items-center space-x-2.5 max-w-full overflow-x-auto py-2 px-3 rounded-2xl bg-slate-950/75 dark:bg-black/80 backdrop-blur-xl border border-white/10 shadow-2xl scrollbar-none"
        >
          <div
            v-for="(item, index) in videoList"
            :key="item.path"
            class="relative shrink-0 w-14 h-12 rounded-xl overflow-hidden cursor-pointer border-2 transition-all duration-200 group bg-slate-900"
            :class="[
              index === currentVideoIndex
                ? 'border-primary shadow-primary-sm ring-2 ring-primary/40 scale-105 opacity-100'
                : 'border-white/10 opacity-40 hover:opacity-90 hover:border-white/40 scale-100'
            ]"
            :title="item.name"
            @click="selectVideo(index)"
          >
            <img
              v-if="item.thumbnail_url"
              :src="item.thumbnail_url"
              :alt="item.name"
              class="w-full h-full object-cover object-top select-none"
              loading="lazy"
            />
            <div v-else class="w-full h-full flex items-center justify-center bg-slate-900 text-slate-400">
              <Play :size="16" />
            </div>
            <!-- 小播放角标 -->
            <div class="absolute bottom-1 right-1 p-0.5 rounded bg-black/60 text-white/90">
              <Play :size="10" />
            </div>
          </div>
        </div>
      </footer>
    </div>
  </Teleport>

  <!-- 3. 全屏深暗拟物文档与归档预览器 (集成 FileViewer Apache-2.0 商业友好引擎，零 AGPL 污染) -->
  <Teleport to="body">
    <div
      v-if="isDocModalOpen && currentDocFile"
      class="fixed inset-0 z-[100001] flex flex-col justify-between p-3 sm:p-5 select-none font-sans bg-slate-950/90 dark:bg-black/95 backdrop-blur-2xl transition-all"
    >
      <!-- 3.1 顶部浮动控制胶囊 (与视频/画廊高度统一的设计语言) -->
      <header
        class="pointer-events-auto flex items-center justify-between mx-auto max-w-[96vw] 2xl:max-w-[98vw] w-full px-4 py-2.5 rounded-2xl bg-slate-950/75 dark:bg-black/80 backdrop-blur-xl border border-white/10 shadow-2xl transition-all"
        @click.stop
      >
        <!-- 左侧：状态圆点、文件名、大小与格式胶囊 -->
        <div class="flex items-center space-x-3 min-w-0">
          <div class="w-2 h-2 rounded-full bg-primary animate-pulse shrink-0"></div>
          <span
            class="text-sm font-medium text-white truncate max-w-[200px] sm:max-w-md"
            :title="currentDocFile.name"
          >
            {{ currentDocFile.name }}
          </span>
          <span class="text-xs text-slate-400 font-mono shrink-0 hidden sm:inline-block">
            {{ formatBytes(currentDocFile.size || 0) }}
          </span>
          <span
            class="text-[10px] font-mono px-2.5 py-0.5 rounded-full bg-white/10 text-slate-300 shrink-0 hidden md:inline-block"
          >
            {{ getDocFormatBadge(currentDocFile.name) }}
          </span>
        </div>

        <!-- 右侧：操作胶囊按钮组 -->
        <div class="flex items-center space-x-2 shrink-0">
          <!-- 在文件夹中定位 (仅本机) -->
          <button
            v-if="isLocalDevice"
            class="p-1.5 rounded-xl text-slate-300 hover:text-white hover:bg-white/10 transition-colors"
            :title="t('mediaPreview.openFolderTip')"
            @click="handleOpenDocInFolder"
          >
            <FolderOpen :size="18" />
          </button>

          <!-- 复制串流直链 -->
          <button
            class="p-1.5 rounded-xl text-slate-300 hover:text-white hover:bg-white/10 transition-colors relative"
            :title="isDocCopied ? t('mediaPreview.copiedDirectUrlTip') : t('mediaPreview.copyStreamUrlTip')"
            @click="handleCopyDocLink"
          >
            <Check v-if="isDocCopied" :size="18" class="text-primary" />
            <Copy v-else :size="18" />
          </button>

          <!-- 下载文件 -->
          <button
            class="p-1.5 rounded-xl text-slate-300 hover:text-white hover:bg-white/10 transition-colors"
            :title="t('mediaPreview.downloadOrigDocTip')"
            @click="handleDownloadDoc"
          >
            <Download :size="18" />
          </button>

          <!-- 全屏切换 -->
          <button
            class="p-1.5 rounded-xl text-slate-300 hover:text-white hover:bg-white/10 transition-colors"
            :title="isFullscreen ? t('mediaPreview.exitFullscreenTip') : t('mediaPreview.fullscreenTip')"
            @click="handleToggleFullscreen"
          >
            <Minimize v-if="isFullscreen" :size="18" />
            <Maximize v-else :size="18" />
          </button>

          <div class="w-px h-4 bg-white/10 mx-1"></div>

          <!-- 关闭按钮 -->
          <button
            class="p-1.5 rounded-xl text-slate-300 hover:text-white hover:bg-white/10 transition-colors"
            :title="t('mediaPreview.closePreviewEscTip')"
            @click="closeDocModal"
          >
            <X :size="18" />
          </button>
        </div>
      </header>

      <!-- 3.2 中央视口舞台：嵌入定制样式的 FileViewer 渲染引擎 (保持文档原色，充分舒展大屏幕视野) -->
      <main class="flex-1 w-full max-w-[96vw] 2xl:max-w-[98vw] mx-auto my-2 rounded-2xl overflow-hidden border border-white/15 shadow-2xl relative bg-white flex flex-col">
        <FileViewer
          :key="currentDocFile.path"
          :url="docStreamUrl"
          :filename="currentDocFile.name"
          :size="currentDocFile.size"
          :type="currentDocFile.mime_type"
          :options="viewerOptions"
          class="w-full h-full lanmesh-doc-viewer"
        />
      </main>
    </div>
  </Teleport>

  <!-- 4. 不支持直接内嵌渲染的格式弹窗 -->
  <Dialog
    v-model:visible="isUnsupportedModalOpen"
    modal
    :header="unsupportedFile?.name || t('mediaPreview.filePreviewDefaultHeader')"
    :style="{ width: '480px', maxWidth: '90vw' }"
    class="select-none"
  >
    <div class="text-center py-10 text-slate-400">
      <FileQuestion :size="52" class="mx-auto mb-3 text-slate-300 dark:text-slate-600" />
      <p class="text-sm font-medium text-slate-200">{{ t('mediaPreview.unsupportedFormatText') }}</p>
      <p class="text-xs text-slate-400 font-mono mt-1 break-all px-4">{{ unsupportedFile?.path }}</p>
    </div>

    <template #footer>
      <div class="flex items-center justify-between w-full">
        <span class="text-xs text-slate-400 font-mono">{{ formatBytes(unsupportedFile?.size || 0) }}</span>
        <div class="flex items-center space-x-2">
          <Button v-if="isLocalDevice" :label="t('mediaPreview.openFolderTip')" severity="secondary" size="small" @click="handleOpenUnsupportedInFolder" />
          <Button :label="t('common.close')" severity="primary" size="small" @click="isUnsupportedModalOpen = false" />
        </div>
      </div>
    </template>
  </Dialog>
</template>

<script setup lang="ts">
import { ref, computed, nextTick, onMounted, onBeforeUnmount } from "vue";
import Dialog from "primevue/dialog";
import Button from "primevue/button";
import { useToast } from "primevue/usetoast";
import {
  X,
  ChevronLeft,
  ChevronRight,
  ZoomIn,
  ZoomOut,
  RotateCw,
  RotateCcw,
  FlipHorizontal,
  FolderOpen,
  Copy,
  Check,
  Download,
  Maximize,
  Minimize,
  FileQuestion,
  Play,
  Tv,
  MonitorPlay,
  Pencil,
  Sliders,
  Wand2,
  Image as ImageIcon,
  Scissors,
  Puzzle,
} from "lucide-vue-next";
import PhotoSwipe from "photoswipe";
import "photoswipe/dist/photoswipe.css";

// 引入商业友好 (Apache-2.0) 标准文档预览引擎
import { FileViewer } from "@file-viewer/vue3";
import "@file-viewer/vue3/dist/file-viewer3.css";
import standardRenderers from "@file-viewer/preset-standard";

import type { FileItemModel, MatchedPluginFileAction } from "../../../../core/types";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();
import { formatBytes } from "../../../../core/utils/format";
import { isAudioFile } from "../../../../core/utils/mime";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const toast = useToast();

// 状态管理
const isPswpOpen = ref(false);
const currentIndex = ref(0);
const isVideoModalOpen = ref(false);
const isUnsupportedModalOpen = ref(false);
const currentVideoFile = ref<FileItemModel | null>(null);
const unsupportedFile = ref<FileItemModel | null>(null);

// 文档与归档预览状态 (Apache-2.0 商业友好标准版引擎)
const isDocModalOpen = ref(false);
const currentDocFile = ref<FileItemModel | null>(null);
const isDocCopied = ref(false);
const docStreamUrl = computed(() => {
  return currentDocFile.value ? getStreamUrl(currentDocFile.value) : "";
});
const viewerOptions = computed(() => ({
  preset: standardRenderers,
  theme: "light" as const,
  styleIsolation: "none" as const,
  assetBaseUrl: "/file-viewer/",
  ui: {
    density: "comfortable" as const,
  },
  toolbar: {
    position: "bottom-right" as const,
    download: false,
    exportHtml: false,
    theme: false,
    print: true,
    zoom: true,
    search: true,
  },
  pdf: {
    darkMode: false,
    navigation: true,
    defaultNavigationVisible: false,
  },
}));

// 视频分流与列表状态
const isPlayableInWeb = ref(true);
const webDecodeError = ref<string | null>(null);
const videoList = ref<FileItemModel[]>([]);
const currentVideoIndex = ref(0);
const isVideoCopied = ref(false);
const videoFilmstripRef = ref<HTMLElement | null>(null);

// 缩放、旋转与翻转交互状态
const isActualSize = ref(false);
const currentRotation = ref(0);
const isFlipped = ref(false);
const isCopied = ref(false);
const isFullscreen = ref(false);
const currentDimensions = ref<{ w: number; h: number }>({ w: 0, h: 0 });

const filmstripRef = ref<HTMLElement | null>(null);
let pswpInstance: PhotoSwipe | null = null;
const dimensionCache = new Map<string, { w: number; h: number }>();

// 设备感知：是否为本机
const isLocalDevice = computed(() => {
  const dev = props.fn.devices.selectedDevice;
  return !dev || dev.is_local === true;
});

// 筛选当前目录下的图片文件列表
const imageList = ref<FileItemModel[]>([]);

const currentImageFile = computed<FileItemModel | null>(() => {
  return imageList.value[currentIndex.value] || null;
});

// 动态匹配当前预览图片可用的插件动作（由插件 manifest.toml [[triggers.file_actions]] 声明）
const imagePluginActions = computed<MatchedPluginFileAction[]>(() => {
  const activeMount = props.fn.explorer.activeMount;
  const isMountFile = Boolean(currentImageFile.value?.mount_id || activeMount);
  const isLocal = !isMountFile && isLocalDevice.value;
  const isWritable = isMountFile
    ? activeMount
      ? !activeMount.is_readonly
      : currentImageFile.value?.is_writable !== false
    : isLocal
      ? true
      : props.fn.explorer.isWritable;
  return props.fn.plugin.getFileActionsForFile(
    currentImageFile.value,
    "preview_toolbar",
    isLocal,
    isWritable
  );
});

function resolvePreviewPluginIcon(icon?: string | null) {
  switch ((icon || "").trim().toLowerCase()) {
    case "pencil":
    case "edit":
      return Pencil;
    case "sliders":
      return Sliders;
    case "wand":
      return Wand2;
    case "image":
      return ImageIcon;
    case "scissors":
      return Scissors;
    default:
      return Puzzle;
  }
}

async function handleTriggerImagePluginAction(matched: MatchedPluginFileAction) {
  if (matched.disabled) return;
  const file = currentImageFile.value;
  if (!file) return;

  const selectedDevice = props.fn.devices.selectedDevice;
  const activeMount = props.fn.explorer.activeMount;
  const isMountFile = Boolean(file.mount_id || activeMount);
  const mountId = file.mount_id || activeMount?.mount_id;
  const isLocal = !isMountFile && isLocalDevice.value;
  const isWritable = isMountFile
    ? activeMount
      ? !activeMount.is_readonly
      : file.is_writable !== false
    : isLocal
      ? true
      : props.fn.explorer.isWritable;
  if (!isLocal) {
    toast.add({
      severity: "info",
      summary: isMountFile ? t("mediaPreview.fetchingMountFile") : t("mediaPreview.preparingLanFile"),
      detail: t("mediaPreview.openingWithPlugin", { name: matched.plugin_name, file: file.name }),
      life: 2200,
    });
  }

  const res = await props.fn.plugin.triggerFileAction(matched, file, {
    surface: "preview_toolbar",
    fileUrl: !isLocal ? getStreamUrl(file) : undefined,
    sourceEndpoint: isMountFile ? undefined : selectedDevice?.endpoint,
    localDaemonEndpoint: props.fn.devices.localDevice?.endpoint,
    isRemote: !isLocal,
    isReadonly: !isLocal && !isWritable,
    remoteFilePath: !isLocal ? file.path : undefined,
    mountId,
    dirPath: isMountFile ? props.fn.explorer.currentPath || "/" : undefined,
  });

  if (!res.success) {
    toast.add({
      severity: "warn",
      summary: t("mediaPreview.launchPluginFailed", { name: matched.plugin_name }),
      detail: res.message,
      life: 3000,
    });
  }
}

// 预览底部胶卷条窗口虚拟化切片（仅渲染当前焦点前后 35 张）
const visibleImageFilmstrip = computed(() => {
  const center = currentIndex.value;
  const radius = 35;
  const start = Math.max(0, center - radius);
  const end = Math.min(imageList.value.length - 1, center + radius);
  const list: { item: FileItemModel; index: number }[] = [];
  for (let i = start; i <= end; i++) {
    list.push({ item: imageList.value[i], index: i });
  }
  return list;
});

function isImage(f: FileItemModel): boolean {
  const mime = (f.mime_type || "").toLowerCase();
  const ext = f.name.split(".").pop()?.toLowerCase() || "";
  return (
    mime.startsWith("image/") ||
    ["jpg", "jpeg", "png", "webp", "gif", "svg", "bmp", "ico", "avif", "tiff", "psd", "psb"].includes(ext)
  );
}

function isVideo(f: FileItemModel): boolean {
  const mime = (f.mime_type || "").toLowerCase();
  const ext = f.name.split(".").pop()?.toLowerCase() || "";
  return (
    mime.startsWith("video/") ||
    ["mp4", "webm", "ogg", "mov", "mkv", "avi", "flv", "ts", "wmv", "rmvb"].includes(ext)
  );
}

// 判断是否为需要专业硬解的高负载/特殊封装视频
function isHeavyVideo(f?: FileItemModel | null): { isHeavy: boolean; reason: string } {
  if (!f) return { isHeavy: false, reason: "" };
  const name = f.name.toLowerCase();
  const ext = name.split(".").pop() || "";

  // 1. 常见 Webview2 不支持的封装格式
  if (["mkv", "avi", "wmv", "flv", "ts", "vob", "rmvb", "m2ts"].includes(ext)) {
    return { isHeavy: true, reason: t("mediaPreview.heavyContainerReason", { ext: ext.toUpperCase() }) };
  }

  // 2. 8K 或超高码率特征标识（文件名/元数据）
  if (name.includes("8k") || name.includes("4320p") || name.includes("uhd-8k")) {
    return { isHeavy: true, reason: t("mediaPreview.heavy8kReason") };
  }

  // 3. 高动态 HDR 或 10-bit 标识
  if (name.includes("10bit") || name.includes("hdr10") || name.includes("dts-hd") || name.includes("truehd")) {
    return { isHeavy: true, reason: t("mediaPreview.heavyHdrReason") };
  }

  return { isHeavy: false, reason: "" };
}

function handleVideoError() {
  isPlayableInWeb.value = false;
  webDecodeError.value = t("mediaPreview.webDecodeLimited");
}

async function handleLaunchProfessionalPlayer() {
  if (!currentVideoFile.value) return;
  await props.fn.explorer.launchProfessionalPlayer(currentVideoFile.value, props.fn.devices.selectedDevice);
}

function selectVideo(index: number) {
  if (index < 0 || index >= videoList.value.length) return;
  currentVideoIndex.value = index;
  const target = videoList.value[index];
  currentVideoFile.value = target;

  const heavyCheck = isHeavyVideo(target);
  if (heavyCheck.isHeavy) {
    isPlayableInWeb.value = false;
    webDecodeError.value = null;
  } else {
    isPlayableInWeb.value = true;
    webDecodeError.value = null;
  }

  // 如果外部播放器正在运行，切下一个时联动切换播放
  if (props.fn.explorer.isExternalPlayerRunning) {
    props.fn.explorer.launchProfessionalPlayer(target, props.fn.devices.selectedDevice);
  }

  // 胶卷滚动跟随
  nextTick(() => {
    if (videoFilmstripRef.value) {
      const activeEl = videoFilmstripRef.value.children[index] as HTMLElement;
      if (activeEl) {
        activeEl.scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
      }
    }
  });
}

function handleOpenVideoInFolder() {
  const curr = currentVideoFile.value;
  if (!curr) return;
  props.fn.explorer.openInExplorer(curr.path);
}

async function handleCopyVideoLink() {
  const curr = currentVideoFile.value;
  if (!curr) return;
  const url = getStreamUrl(curr.path);
  try {
    await navigator.clipboard.writeText(url);
    isVideoCopied.value = true;
    setTimeout(() => {
      isVideoCopied.value = false;
    }, 2000);
  } catch (_) {}
}

function handlePrevVideo() {
  if (currentVideoIndex.value > 0) {
    selectVideo(currentVideoIndex.value - 1);
  }
}

function handleNextVideo() {
  if (currentVideoIndex.value < videoList.value.length - 1) {
    selectVideo(currentVideoIndex.value + 1);
  }
}

function getStreamUrl(file: FileItemModel | string): string {
  return props.fn.explorer.getFileStreamUrl(file as any, props.fn.devices.selectedDevice);
}

// 尺寸探测辅助函数
function probeDimensions(src: string): Promise<{ w: number; h: number }> {
  if (dimensionCache.has(src)) {
    return Promise.resolve(dimensionCache.get(src)!);
  }
  return new Promise((resolve) => {
    const img = new Image();
    img.src = src;
    if (img.complete && img.naturalWidth) {
      const res = { w: img.naturalWidth, h: img.naturalHeight };
      dimensionCache.set(src, res);
      resolve(res);
    } else {
      img.onload = () => {
        const res = { w: img.naturalWidth || 1920, h: img.naturalHeight || 1080 };
        dimensionCache.set(src, res);
        resolve(res);
      };
      img.onerror = () => {
        const fallback = { w: 1920, h: 1080 };
        resolve(fallback);
      };
    }
  });
}

// 仅允许 Apache-2.0 商业友好许可格式，绝不引入 AGPL 的 CAD 模块
const STANDARD_COMMERCIAL_DOCUMENT_EXTENSIONS = new Set([
  // 办公文档
  "pdf", "ofd",
  "docx", "doc", "dotx",
  "xlsx", "xls", "xltx", "csv",
  "pptx", "ppt", "potx",
  // 纯文本、配置与现代代码
  "txt", "md", "markdown", "log", "json", "xml", "yaml", "yml", "toml", "ini", "conf",
  "js", "jsx", "ts", "tsx", "vue", "html", "htm", "css", "scss", "less",
  "rs", "py", "go", "java", "c", "cpp", "h", "hpp", "cs", "sql", "sh", "bash", "bat", "ps1",
  // 归档压缩包
  "zip", "rar", "7z", "tar", "gz", "bz2", "xz",
  // 邮件
  "eml", "msg",
]);

function isDocumentOrArchive(f: FileItemModel): boolean {
  const ext = f.name.split(".").pop()?.toLowerCase() || "";
  return STANDARD_COMMERCIAL_DOCUMENT_EXTENSIONS.has(ext);
}

function getDocFormatBadge(filename?: string): string {
  if (!filename) return t("mediaPreview.docDefault");
  const ext = filename.split(".").pop()?.toLowerCase() || "";
  if (["pdf"].includes(ext)) return t("mediaPreview.docPdf");
  if (["ofd"].includes(ext)) return t("mediaPreview.docOfd");
  if (["docx", "doc", "dotx"].includes(ext)) return t("mediaPreview.docWord");
  if (["xlsx", "xls", "xltx", "csv"].includes(ext)) return t("mediaPreview.docExcel");
  if (["pptx", "ppt", "potx"].includes(ext)) return t("mediaPreview.docPpt");
  if (["zip", "rar", "7z", "tar", "gz", "bz2", "xz"].includes(ext)) return t("mediaPreview.docArchive");
  if (["eml", "msg"].includes(ext)) return t("mediaPreview.docEmail");
  if (["md", "markdown"].includes(ext)) return "Markdown";
  if (["json", "xml", "yaml", "yml", "toml"].includes(ext)) return t("mediaPreview.docData");
  if (["rs", "ts", "js", "py", "go", "c", "cpp", "java", "vue", "html", "css"].includes(ext)) return t("mediaPreview.docCode");
  return t("mediaPreview.docText");
}

function closeDocModal() {
  isDocModalOpen.value = false;
  currentDocFile.value = null;
}

function handleOpenDocInFolder() {
  const curr = currentDocFile.value;
  if (!curr) return;
  props.fn.explorer.openInExplorer(curr.path);
}

async function handleCopyDocLink() {
  const curr = currentDocFile.value;
  if (!curr) return;
  const url = getStreamUrl(curr);
  try {
    await navigator.clipboard.writeText(url);
    isDocCopied.value = true;
    setTimeout(() => {
      isDocCopied.value = false;
    }, 2000);
  } catch (_) {}
}

function handleDownloadDoc() {
  const curr = currentDocFile.value;
  if (!curr) return;
  const url = getStreamUrl(curr);
  const a = document.createElement("a");
  a.href = url;
  a.download = curr.name;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
}

let hasCustomList = false;

// 打开入口函数
async function open(target: FileItemModel, customList?: FileItemModel[]) {
  if (isAudioFile(target.name, target.mime_type)) {
    const allCandidates = (customList && customList.length > 0 ? customList : null) || props.fn.explorer.filteredFiles || props.fn.explorer.files || [];
    const audioCandidates = allCandidates.filter((f: FileItemModel) => isAudioFile(f.name, f.mime_type));
    props.fn.audio.playFile(target, audioCandidates, props.fn.devices.selectedDevice);
  } else if (isImage(target)) {
    await openPhotoSwipeGallery(target, customList);
  } else if (isVideo(target)) {
    const allFiles = (customList && customList.length > 0 ? customList : null) || props.fn.explorer.filteredFiles || props.fn.explorer.files || [];
    const videos = allFiles.filter(isVideo);
    if (!videos.some((v: FileItemModel) => v.path === target.path)) {
      videos.unshift(target);
    }
    videoList.value = videos;
    const idx = videos.findIndex((v: FileItemModel) => v.path === target.path);
    currentVideoIndex.value = idx >= 0 ? idx : 0;
    selectVideo(currentVideoIndex.value);
    isVideoModalOpen.value = true;
  } else if (isDocumentOrArchive(target)) {
    currentDocFile.value = target;
    isDocModalOpen.value = true;
  } else {
    unsupportedFile.value = target;
    isUnsupportedModalOpen.value = true;
  }
}

// 启动 PhotoSwipe
async function openPhotoSwipeGallery(target: FileItemModel, customList?: FileItemModel[]) {
  // 0. 清理旧实例
  if (pswpInstance) {
    try {
      pswpInstance.destroy();
    } catch (_) {}
    pswpInstance = null;
  }

  // 1. 获取图片列表（若由地图聚类卡片等特定集合触发，则严格使用该集合的照片列表）
  hasCustomList = Array.isArray(customList) && customList.length > 0;
  const allFiles = hasCustomList
    ? customList!
    : (props.fn.explorer.filteredFiles || props.fn.explorer.files || []);
  const images = allFiles.filter(isImage);

  // 兜底：如果列表为空或没包含当前选中的图片
  if (!images.some((i: FileItemModel) => i.path === target.path)) {
    images.unshift(target);
  }
  imageList.value = images;

  // 2. 找到初始索引并探知尺寸
  const targetIdx = images.findIndex((i: FileItemModel) => i.path === target.path);
  const initialIndex = targetIdx >= 0 ? targetIdx : 0;
  currentIndex.value = initialIndex;

  const targetUrl = getStreamUrl(target);
  const targetDim =
    target.image_width && target.image_height && target.image_width > 0 && target.image_height > 0
      ? { w: target.image_width, h: target.image_height }
      : await probeDimensions(targetUrl);
  currentDimensions.value = targetDim;

  // 仅预热当前焦点前后各 2 张邻近图片的尺寸，严禁全量并发拉取原图流
  for (let i = Math.max(0, initialIndex - 2); i <= Math.min(images.length - 1, initialIndex + 2); i++) {
    const neighbor = images[i];
    if (neighbor.image_width && neighbor.image_height && neighbor.image_width > 0 && neighbor.image_height > 0) {
      dimensionCache.set(getStreamUrl(neighbor), { w: neighbor.image_width, h: neighbor.image_height });
    } else {
      probeDimensions(getStreamUrl(neighbor));
    }
  }

  // 3. 构建 PhotoSwipe dataSource (优先采用后端秒级探头返回的真实大图尺寸)
  const dataSource = images.map((imgItem: FileItemModel) => {
    const url = getStreamUrl(imgItem);
    if (imgItem.image_width && imgItem.image_height && imgItem.image_width > 0 && imgItem.image_height > 0) {
      dimensionCache.set(url, { w: imgItem.image_width, h: imgItem.image_height });
    }
    const cached = dimensionCache.get(url);
    return {
      src: url,
      msrc: imgItem.thumbnail_url || url,
      width: cached?.w || (imgItem.path === target.path ? targetDim.w : (imgItem.image_width || 1200)),
      height: cached?.h || (imgItem.path === target.path ? targetDim.h : (imgItem.image_height || 800)),
      alt: imgItem.name,
      originalFile: imgItem,
    };
  });

  // 4. 初始化实例
  pswpInstance = new PhotoSwipe({
    dataSource,
    index: initialIndex,
    bgOpacity: 0.95,
    wheelToZoom: true,
    closeOnVerticalDrag: true,
    padding: { top: 60, bottom: 100, left: 20, right: 20 },
    // 关键优化：小图以 1:1 原始尺寸呈现，绝不暴力放大数倍造成马赛克虚焦；大图自适应屏幕
    initialZoomLevel: (zoomLevelObject) => {
      return Math.min(1, zoomLevelObject.fit);
    },
    secondaryZoomLevel: (zoomLevelObject) => {
      const initial = Math.min(1, zoomLevelObject.fit);
      return initial < 1 ? 1 : Math.min(2.5, zoomLevelObject.fit * 1.5);
    },
    maxZoomLevel: (zoomLevelObject) => {
      const initial = Math.min(1, zoomLevelObject.fit);
      return Math.max(2, initial * 3);
    },
  });

  // 监听动态数据加载，补充尺寸
  pswpInstance.on("gettingData", (e) => {
    const { data } = e;
    if (data.src && !dimensionCache.has(data.src)) {
      probeDimensions(data.src).then((dim) => {
        data.width = dim.w;
        data.height = dim.h;
      });
    }
  });

  // 监听幻灯片切换
  pswpInstance.on("change", () => {
    if (!pswpInstance) return;
    const idx = pswpInstance.currIndex;
    currentIndex.value = idx;
    currentRotation.value = 0;
    isFlipped.value = false;
    // 若图片本身小于屏幕尺寸，初次以 1:1 打开，直接标记为实际尺寸
    isActualSize.value = pswpInstance.currSlide ? pswpInstance.currSlide.zoomLevels.fit >= 1 : false;

    // 更新当前宽高
    const currData = pswpInstance.currSlide?.data;
    if (currData?.src) {
      const cached = dimensionCache.get(currData.src);
      if (cached) {
        currentDimensions.value = cached;
      } else {
        probeDimensions(currData.src).then((dim) => {
          currentDimensions.value = dim;
        });
      }
    }

    // 预热前后各 2 张邻居尺寸
    for (let i = Math.max(0, idx - 2); i <= Math.min(imageList.value.length - 1, idx + 2); i++) {
      const nb = imageList.value[i];
      if (nb && !nb.image_width) {
        probeDimensions(getStreamUrl(nb));
      }
    }

    // 若翻页接近已加载页末尾，且处于全目录浏览状态（非地图聚类等指定子集），自动触发下一页流式分页加载并动态追加至 PhotoSwipe 数据源
    const exp = props.fn.explorer as any;
    if (!hasCustomList && idx >= imageList.value.length - 12 && exp.hasMoreFiles && !exp.isLoadingMore) {
      exp.loadMoreFiles?.(props.fn.devices.selectedDevice).then((loaded: boolean) => {
        if (loaded && pswpInstance) {
          const updatedAll = (props.fn.explorer.files || []).filter(isImage);
          const existingSet = new Set(imageList.value.map((it: FileItemModel) => it.path));
          const appended = updatedAll.filter((it: FileItemModel) => !existingSet.has(it.path));
          if (appended.length > 0) {
            imageList.value.push(...appended);
            const ds = pswpInstance.options.dataSource as any[];
            if (Array.isArray(ds)) {
              for (const imgItem of appended) {
                const url = getStreamUrl(imgItem);
                const w = imgItem.image_width || 1920;
                const h = imgItem.image_height || 1080;
                if (imgItem.image_width && imgItem.image_height) {
                  dimensionCache.set(url, { w, h });
                }
                ds.push({
                  src: url,
                  msrc: imgItem.thumbnail_url || url,
                  width: w,
                  height: h,
                  alt: imgItem.name,
                  originalFile: imgItem,
                });
              }
            }
          }
        }
      });
    }

    scrollActiveThumbnailIntoView(idx);
  });

  // 监听关闭
  pswpInstance.on("close", () => {
    isPswpOpen.value = false;
    currentRotation.value = 0;
    isFlipped.value = false;
  });

  pswpInstance.on("destroy", () => {
    pswpInstance = null;
    isPswpOpen.value = false;
    hasCustomList = false;
    imageList.value = [];
  });

  pswpInstance.init();
  isPswpOpen.value = true;

  // 触发胶卷居中
  scrollActiveThumbnailIntoView(initialIndex);
}

// 缩略图胶卷平滑居中滚动
function scrollActiveThumbnailIntoView(index: number) {
  nextTick(() => {
    if (!filmstripRef.value) return;
    const thumbEl = filmstripRef.value.children[index] as HTMLElement | undefined;
    if (thumbEl) {
      thumbEl.scrollIntoView({
        behavior: "smooth",
        inline: "center",
        block: "nearest",
      });
    }
  });
}

function selectSlide(index: number) {
  if (!pswpInstance) return;
  pswpInstance.goTo(index);
}

// 交互操作逻辑
function handlePrev() {
  pswpInstance?.prev();
}

function handleNext() {
  pswpInstance?.next();
}

function handleClose() {
  pswpInstance?.close();
}

function handleZoomIn() {
  if (!pswpInstance?.currSlide) return;
  const currentZoom = pswpInstance.currSlide.currZoomLevel;
  pswpInstance.zoomTo(currentZoom * 1.3, { x: window.innerWidth / 2, y: window.innerHeight / 2 }, 250);
}

function handleZoomOut() {
  if (!pswpInstance?.currSlide) return;
  const currentZoom = pswpInstance.currSlide.currZoomLevel;
  const minZoom = pswpInstance.currSlide.zoomLevels.min;
  pswpInstance.zoomTo(Math.max(currentZoom / 1.3, minZoom), { x: window.innerWidth / 2, y: window.innerHeight / 2 }, 250);
}

function handleToggleActualSize() {
  if (!pswpInstance?.currSlide) return;
  const fitZoom = pswpInstance.currSlide.zoomLevels.fit;
  const currentZoom = pswpInstance.currSlide.currZoomLevel;
  if (Math.abs(currentZoom - 1) < 0.05) {
    pswpInstance.zoomTo(fitZoom, { x: window.innerWidth / 2, y: window.innerHeight / 2 }, 250);
    isActualSize.value = false;
  } else {
    pswpInstance.zoomTo(1, { x: window.innerWidth / 2, y: window.innerHeight / 2 }, 250);
    isActualSize.value = true;
  }
}

function applyTransform() {
  if (!pswpInstance?.currSlide?.content?.element) return;
  const el = pswpInstance.currSlide.content.element as HTMLElement;
  const scaleX = isFlipped.value ? -1 : 1;
  el.style.transform = `rotate(${currentRotation.value}deg) scaleX(${scaleX})`;
  el.style.transition = "transform 0.25s cubic-bezier(0.4, 0, 0.2, 1)";
}

function handleRotateLeft() {
  currentRotation.value = (currentRotation.value - 90) % 360;
  applyTransform();
}

function handleRotateRight() {
  currentRotation.value = (currentRotation.value + 90) % 360;
  applyTransform();
}

function handleToggleFlip() {
  isFlipped.value = !isFlipped.value;
  applyTransform();
}

function handleOpenInFolder() {
  const curr = currentImageFile.value;
  if (!curr) return;
  props.fn.explorer.openInExplorer(curr.path);
}

async function handleCopyLink() {
  const curr = currentImageFile.value;
  if (!curr) return;
  const url = getStreamUrl(curr);
  try {
    await navigator.clipboard.writeText(url);
    isCopied.value = true;
    setTimeout(() => {
      isCopied.value = false;
    }, 2000);
  } catch (_) {}
}

function handleDownload() {
  const curr = currentImageFile.value;
  if (!curr) return;
  const url = getStreamUrl(curr);
  const a = document.createElement("a");
  a.href = url;
  a.download = curr.name;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
}

function handleDownloadVideo() {
  if (!currentVideoFile.value) return;
  const url = getStreamUrl(currentVideoFile.value.path);
  const a = document.createElement("a");
  a.href = url;
  a.download = currentVideoFile.value.name;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
}

function handleOpenUnsupportedInFolder() {
  if (!unsupportedFile.value) return;
  props.fn.explorer.openInExplorer(unsupportedFile.value.path);
}

async function handleToggleFullscreen() {
  if (!document.fullscreenElement) {
    await document.documentElement.requestFullscreen();
    isFullscreen.value = true;
  } else {
    await document.exitFullscreen();
    isFullscreen.value = false;
  }
}

function handleGlobalKeydown(e: KeyboardEvent) {
  if (isDocModalOpen.value && e.key === "Escape") {
    closeDocModal();
    return;
  }
  if (!isVideoModalOpen.value) return;
  if (e.key === "Escape") {
    isVideoModalOpen.value = false;
  } else if (e.key === "ArrowLeft") {
    handlePrevVideo();
  } else if (e.key === "ArrowRight") {
    handleNextVideo();
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleGlobalKeydown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleGlobalKeydown);
  if (pswpInstance) {
    pswpInstance.destroy();
    pswpInstance = null;
  }
});

defineExpose({
  open,
});
</script>

<style>
/* 隐藏 PhotoSwipe 默认自带的经典控件，全面接管为我们的现代高定浮动 UI */
.pswp__top-bar,
.pswp__button--close,
.pswp__button--zoom,
.pswp__button--arrow,
.pswp__counter {
  display: none !important;
}

/* 赋予背景极致深暗与自然主题氛围 */
.pswp {
  --pswp-bg: rgba(6, 10, 6, 0.94);
  --pswp-root-z-index: 100000;
}

/* 缩略图横向滚动条隐藏 */
.scrollbar-none::-webkit-scrollbar {
  display: none;
}
.scrollbar-none {
  -ms-overflow-style: none;
  scrollbar-width: none;
}

/* LanMesh 高定文档预览引擎主题化 (自然绿设计系统 + 保持 Office/PDF 文档真实本色) */
.lanmesh-doc-viewer {
  --file-viewer-primary: var(--primary, #5e9142);
  --file-viewer-primary-hover: #4d7736;
  --file-viewer-radius: 1rem;
  --file-viewer-bg: #ffffff;
  --file-viewer-content-bg: #ffffff;
  --file-viewer-render-surface-background: #ffffff;
  --file-viewer-text: #172033;
  background-color: #ffffff !important;
  color: #172033 !important;
}

/* 浮动操作栏：居中极简磨砂暗黑胶囊药丸 (彻底消除顶部占据整行的巨大空白 bar) */
.lanmesh-doc-viewer .file-viewer-web-toolbar[data-toolbar-position="bottom-right"],
.lanmesh-doc-viewer .file-viewer-web-toolbar,
.lanmesh-doc-viewer .viewer-actions {
  position: absolute !important;
  left: 50% !important;
  right: auto !important;
  bottom: 22px !important;
  top: auto !important;
  transform: translateX(-50%) !important;
  width: auto !important;
  max-width: min(92vw, 760px) !important;
  min-height: 42px !important;
  padding: 4px 10px !important;
  border-radius: 9999px !important;
  background: rgba(15, 23, 42, 0.88) !important;
  backdrop-filter: blur(20px) !important;
  -webkit-backdrop-filter: blur(20px) !important;
  border: 1px solid rgba(255, 255, 255, 0.16) !important;
  box-shadow: 0 16px 40px rgba(0, 0, 0, 0.4) !important;
  display: inline-flex !important;
  align-items: center !important;
  justify-content: center !important;
  gap: 8px !important;
  z-index: 50 !important;
  border-bottom: none !important;
}

/* 工具分组微胶囊 (搜索分组、缩放分组) */
.lanmesh-doc-viewer .file-viewer-web-toolbar-group,
.lanmesh-doc-viewer .viewer-actions-group {
  display: inline-flex !important;
  align-items: center !important;
  background: rgba(255, 255, 255, 0.08) !important;
  border: 1px solid rgba(255, 255, 255, 0.12) !important;
  border-radius: 9999px !important;
  padding: 2px 6px !important;
  gap: 3px !important;
  flex-shrink: 0 !important;
}

/* 搜索输入框 */
.lanmesh-doc-viewer .file-viewer-web-search input,
.lanmesh-doc-viewer .viewer-search-input {
  background: transparent !important;
  background-color: transparent !important;
  border: none !important;
  outline: none !important;
  box-shadow: none !important;
  color: #ffffff !important;
  font-size: 13px !important;
  line-height: 24px !important;
  height: 26px !important;
  padding: 0 8px !important;
  width: 110px !important;
  min-width: 80px !important;
  transition: width 0.25s ease !important;
}

.lanmesh-doc-viewer .file-viewer-web-search input:focus,
.lanmesh-doc-viewer .viewer-search-input:focus {
  width: 160px !important;
}

.lanmesh-doc-viewer .file-viewer-web-search input::placeholder,
.lanmesh-doc-viewer .viewer-search-input::placeholder {
  color: rgba(255, 255, 255, 0.45) !important;
}

/* 搜索结果未输入时优雅折叠翻页箭头和计数 */
.lanmesh-doc-viewer .file-viewer-web-search:has(input:placeholder-shown) .file-viewer-web-search-count,
.lanmesh-doc-viewer .file-viewer-web-search:has(input:placeholder-shown) button[data-viewer-toolbar-key="search-previous"],
.lanmesh-doc-viewer .file-viewer-web-search:has(input:placeholder-shown) button[data-viewer-toolbar-key="search-next"],
.lanmesh-doc-viewer .file-viewer-web-search:has(input:placeholder-shown) button[data-viewer-toolbar-key="search-clear"] {
  display: none !important;
}

/* 浮动工具栏内所有按钮 */
.lanmesh-doc-viewer .file-viewer-web-toolbar button,
.lanmesh-doc-viewer .viewer-actions button {
  background: transparent !important;
  color: rgba(255, 255, 255, 0.85) !important;
  border: none !important;
  border-radius: 9999px !important;
  font-size: 12px !important;
  font-weight: 600 !important;
  cursor: pointer !important;
  transition: all 0.15s ease !important;
  padding: 0 8px !important;
  height: 26px !important;
  min-width: 28px !important;
  display: inline-flex !important;
  align-items: center !important;
  justify-content: center !important;
}

.lanmesh-doc-viewer .file-viewer-web-toolbar button:hover:not(:disabled),
.lanmesh-doc-viewer .viewer-actions button:hover:not(:disabled) {
  background: rgba(94, 145, 66, 0.35) !important;
  color: #ffffff !important;
}

.lanmesh-doc-viewer .file-viewer-web-toolbar button:disabled,
.lanmesh-doc-viewer .viewer-actions button:disabled {
  opacity: 0.3 !important;
  cursor: not-allowed !important;
}

/* 搜索结果命中指示徽章 (如 1/5) */
.lanmesh-doc-viewer .file-viewer-web-search-count,
.lanmesh-doc-viewer .viewer-search-count {
  display: inline-flex !important;
  align-items: center !important;
  font-family: ui-monospace, SFMono-Regular, monospace !important;
  font-size: 11px !important;
  font-weight: 600 !important;
  color: rgba(255, 255, 255, 0.9) !important;
  background: rgba(255, 255, 255, 0.14) !important;
  padding: 1px 7px !important;
  border-radius: 6px !important;
  margin: 0 2px !important;
  white-space: nowrap !important;
  min-width: auto !important;
}

/* 缩放读数 */
.lanmesh-doc-viewer .file-viewer-web-zoom-meter,
.lanmesh-doc-viewer .viewer-zoom-meter {
  font-family: ui-monospace, SFMono-Regular, monospace !important;
  font-size: 12px !important;
  font-weight: 600 !important;
  color: rgba(255, 255, 255, 0.95) !important;
  min-width: 44px !important;
  text-align: center !important;
  padding: 0 4px !important;
}
</style>
