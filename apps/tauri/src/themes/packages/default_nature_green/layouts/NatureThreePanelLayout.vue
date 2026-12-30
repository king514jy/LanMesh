<template>
  <div
    class="nature-workspace relative flex h-screen w-screen select-none flex-col overflow-hidden text-slate-800 dark:text-slate-100"
  >
    <!-- 1. 草木绿自定义标题栏 -->
    <NatureTitleBar
      :fn="fn"
      @open-settings="settingsDialog?.open"
      @open-quick-transfer="showQuickTransferModal = true"
    />

    <!-- 2. 三栏协同工作空间 -->
    <div class="nature-workspace-body flex min-h-0 flex-1 overflow-hidden">
      <!-- 左栏：设备面板 -->
      <NatureDevicesPanel
        :fn="fn"
        @open-transfer="showQuickTransferModal = true"
        @open-settings="settingsDialog?.open"
        @open-share-manager="shareManageModal?.open"
        @open-mount-manager="(mount) => mountManageModal?.open(mount)"
        @open-reauth-modal="onOpenReauthModal"
      />

      <!-- 主栏：文件空间浏览区 -->
      <main
        ref="mainWorkspaceRef"
        class="nature-main relative flex min-w-0 flex-1 flex-col overflow-hidden"
      >
        <!-- 目录头部操作栏与面包屑 -->
        <NatureExplorerHeader
          v-if="!fn.kb.isHallOpen"
          :fn="fn"
          @open-share-manager="shareManageModal?.open"
          @open-knowledge-base="fn.kb.openHall()"
        />

        <!-- 快捷缩放微提示浮标 (Spacedrive / macOS 质感居中浮窗) -->
        <Transition
          enter-active-class="transition duration-150 ease-out"
          enter-from-class="opacity-0 scale-95 -translate-y-1"
          enter-to-class="opacity-100 scale-100 translate-y-0"
          leave-active-class="transition duration-200 ease-in"
          leave-from-class="opacity-100 scale-100"
          leave-to-class="opacity-0 scale-95"
        >
          <div
            v-if="showZoomIndicator"
            class="pointer-events-none absolute top-16 left-1/2 -translate-x-1/2 z-40 flex items-center space-x-2 px-3.5 py-1.5 rounded-full bg-slate-900/85 dark:bg-slate-800/90 text-white backdrop-blur-md shadow-lg border border-white/10 text-xs font-medium tracking-wide select-none"
          >
            <ZoomIn :size="13" class="text-primary-accent" />
            <template v-if="fn.explorer.isMusicFolder && fn.system.musicAutoDetect">
              <span>{{ t("threePanel.musicZoom", { pct: musicZoomPercent }) }}</span>
              <span class="text-[10px] text-primary-accent font-semibold">
                ({{ musicGridSizeValue >= 140 ? t('threePanel.portraitCover') : t('threePanel.compactRow') }})
              </span>
            </template>
            <template v-else-if="isAlbumModeActive && currentAlbumLayout !== 'normal'">
              <span>{{ t("threePanel.albumZoom", { pct: albumZoomPercent }) }}</span>
              <span class="text-[10px] text-slate-400 font-mono">({{ albumGridSizeValue }}px)</span>
            </template>
            <template v-else-if="fn.explorer.isMovieFolder">
              <span>{{ t("threePanel.movieZoom", { pct: fn.explorer.gridZoomPercent }) }}</span>
              <span class="text-[10px] text-amber-400 font-mono">({{ Math.round(fn.explorer.gridSize * 1.35) }}px)</span>
            </template>
            <template v-else-if="fn.explorer.isVideoFolder && fn.system.videoAutoDetect">
              <span>{{ t("threePanel.videoZoom", { pct: fn.explorer.gridZoomPercent }) }}</span>
              <span class="text-[10px] text-primary-accent font-mono">({{ Math.round(fn.explorer.gridSize * 1.85) }}px)</span>
            </template>
            <template v-else>
              <span>{{ t("threePanel.gridZoom", { pct: fn.explorer.gridZoomPercent }) }}</span>
              <span class="text-[10px] text-slate-400 font-mono">({{ fn.explorer.gridSize }}px)</span>
            </template>
          </div>
        </Transition>

        <!-- 主内容区域：根据当前层级动态切换【我喜欢的音乐】、【本机文件看板】与【深层目录浏览】 -->
        <div class="flex-1 min-h-0 overflow-hidden relative">
          <!-- K0. 知识大厅整页视图 (图二右侧整页替换，带返回共享空间按钮) -->
          <NatureKnowledgeBaseView
            v-if="fn.kb.isHallOpen"
            :fn="fn"
            @back-to-shares="fn.kb.closeHall()"
            @open-settings="(tab) => settingsDialog?.open(tab)"
          />

          <!-- A0. 媒体中心：【我喜欢的音乐】跨设备收藏聚合视图 -->
          <div
            v-else-if="activeMediaView === 'favorites'"
            class="h-full overflow-y-auto p-4 relative"
          >
            <!-- 顶部横幅与缩放控制栏 -->
            <div class="nature-media-toolbar mb-4 flex flex-wrap items-center justify-between gap-3 select-none">
              <div
                class="flex items-center space-x-3"
                :title="t('threePanel.favMusicTip')"
              >
                <div class="w-9 h-9 rounded-lg bg-rose-500/10 text-rose-600 dark:text-rose-400 flex items-center justify-center shrink-0">
                  <Heart :size="19" class="fill-current" />
                </div>
                <div class="flex items-center space-x-2">
                  <h2 class="text-sm font-bold text-slate-800 dark:text-slate-100">{{ t("sidebar.favoriteMusic") }}</h2>
                  <span class="text-xs font-mono px-2 py-0.5 rounded-full bg-rose-500/10 text-rose-500 font-semibold">
                    {{ favoriteTracksList.length }}
                  </span>
                </div>
              </div>

              <!-- 中间：音乐卡片独立缩放滑块 -->
              <div
                class="flex items-center space-x-2 px-3 py-1 rounded-full bg-white/60 dark:bg-slate-900/60 border border-white/80 dark:border-white/10 shadow-[0_2px_8px_-2px_rgba(0,0,0,0.03),inset_0_1px_0_rgba(255,255,255,0.85)] dark:shadow-none backdrop-blur-md"
                :title="t('threePanel.sliderMusicTip', { pct: musicZoomPercent })"
              >
                <button
                  class="text-slate-400 hover:text-primary transition-colors cursor-pointer p-0.5"
                  :title="t('threePanel.zoomOutCard')"
                  @click="stepMusicZoom(-8)"
                >
                  <ZoomOut :size="13" />
                </button>
                <div class="w-24 sm:w-32 px-1 flex items-center">
                  <Slider
                    v-model="musicGridSizeProxy"
                    :min="76"
                    :max="220"
                    :step="2"
                    class="w-full"
                  />
                </div>
                <button
                  class="text-slate-400 hover:text-primary transition-colors cursor-pointer p-0.5"
                  :title="t('threePanel.zoomInCard')"
                  @click="stepMusicZoom(8)"
                >
                  <ZoomIn :size="13" />
                </button>
                <button
                  class="text-[11px] font-mono font-semibold px-1.5 py-0.5 rounded-md transition-colors cursor-pointer min-w-[40px] text-center"
                  :class="
                    musicGridSizeValue !== 112
                      ? 'text-primary bg-primary-light hover:opacity-85'
                      : 'text-slate-400 hover:text-slate-600 dark:hover:text-slate-200'
                  "
                  :title="t('threePanel.resetZoomTip')"
                  @click="applyMusicGridSize(112)"
                >
                  {{ musicZoomPercent }}%
                </button>
              </div>

              <!-- 右侧：播放全部按钮 -->
              <button
                v-if="favoriteTracksList.length > 0"
                class="px-4 py-2 rounded-xl bg-primary hover:bg-primary-hover text-white text-xs font-semibold flex items-center space-x-1.5 shadow-primary-sm transition-all active:scale-95 cursor-pointer"
                @click="handlePlayAllFavorites"
              >
                <Play :size="14" class="fill-current" />
                <span>{{ t("threePanel.playAll") }}</span>
              </button>
            </div>

            <!-- 空收藏状态 -->
            <div
              v-if="favoriteTracksList.length === 0"
              class="flex flex-col items-center justify-center py-24 select-none text-center"
              :title="t('threePanel.favEmptyTip')"
            >
              <div class="w-12 h-12 rounded-2xl bg-rose-500/10 border border-rose-500/20 flex items-center justify-center text-rose-500 mb-2.5">
                <Heart :size="22" />
              </div>
              <p class="text-xs font-medium text-slate-400 dark:text-slate-500">{{ t("sidebar.toAdd") }}</p>
            </div>

            <!-- 收藏曲目自适应网格 -->
            <div
              v-else
              class="grid gap-3.5 transition-all duration-75"
              :style="{
                gridTemplateColumns:
                  musicGridSizeValue >= 140
                    ? `repeat(auto-fill, minmax(${Math.round(musicGridSizeValue * 1.15)}px, 1fr))`
                    : 'repeat(auto-fill, minmax(min(100%, 300px), 1fr))'
              }"
            >
              <NatureMusicCard
                v-for="fav in favoriteTracksList"
                :key="fav.id"
                :file="favToFileModel(fav)"
                :card-size="musicGridSizeValue"
                :is-playing="fn.audio.isPlaying && fn.audio.currentTrack?.path === fav.file_path"
                :is-favorited="true"
                :device-badge="getFavDeviceBadge(fav)"
                @open="handlePlayFavItem(fav)"
                @click="handlePlayFavItem(fav)"
                @toggle-favorite="handleRemoveFavItem(fav)"
                @contextmenu="(ev, file) => handleContextMenu(ev, file)"
              />
            </div>
          </div>

          <!-- A. 本机空间根视图：展示【本机文件接收与共享管理看板】(1:1 对齐 Flutter) -->
          <NatureLocalShareManagementView
            v-else-if="fn.devices.selectedDevice.is_local && !fn.explorer.currentPath"
            :fn="fn"
            @browse="handleOpenFolder"
          />

          <!-- A2. 远端对端根视图：展示【对端空间看板】(1:1 对齐 Flutter) -->
          <NaturePeerProfileView
            v-else-if="!fn.devices.selectedDevice.is_local && !fn.explorer.currentPath"
            :fn="fn"
            @browse="handleOpenFolder"
            @open-transfer="transferModal?.openWithFiles()"
          />

          <!-- B. 正在直读加载状态：居中大转圈 Loading 提示，0 阻塞响应双击操作，明确告知用户已进入目标目录 -->
          <div
            v-else-if="fn.explorer.isLoading"
            class="flex flex-col items-center justify-center h-full py-28 text-slate-400 select-none text-center"
          >
            <div class="w-10 h-10 border-[3px] border-primary border-t-transparent rounded-full animate-spin mb-3.5"></div>
            <span class="text-sm font-semibold text-slate-700 dark:text-slate-200">{{ t("threePanel.loadingDir") }}</span>
            <span v-if="fn.explorer.currentPath" class="text-xs text-slate-400 font-mono mt-1.5 truncate max-w-lg px-4" :title="fn.explorer.currentPath">
              {{ fn.explorer.currentPath }}
            </span>
          </div>

          <!-- C1. 相册多维画廊专属视图 (上方的子目录与 Menu 绝对固定不参与滚动；Menu 上带有“隐藏/显示目录”按钮) -->
          <div
            v-else-if="isAlbumModeActive && currentAlbumLayout !== 'normal' && (fn.explorer.filteredSubdirectories.length > 0 || fn.explorer.files.length > 0)"
            class="relative flex h-full flex-col overflow-hidden px-5 pb-3 pt-4"
            @dragover.prevent="isWindowDragOver = true"
            @dragleave.prevent="isWindowDragOver = false"
            @drop.prevent="handleWindowDrop"
          >
            <!-- 1. 上方子文件夹区域 (当且仅当有子文件夹且未被用户隐藏时展开展示，固定在上方不滚动) -->
            <div
              v-if="fn.explorer.filteredSubdirectories.length > 0 && showAlbumFolders"
              class="shrink-0 mb-3"
            >
              <div class="text-xs font-medium text-slate-500 dark:text-slate-400 mb-2 flex items-center space-x-1.5 select-none tracking-wide">
                <NatureFolderIcon :size="15" />
                <span>{{ t("threePanel.foldersCount", { count: fn.explorer.filteredSubdirectories.length }) }}</span>
              </div>
              <div
                class="grid gap-3 max-h-40 overflow-y-auto pr-1"
                :style="{
                  gridTemplateColumns: `repeat(auto-fill, minmax(${Math.round(fn.explorer.gridSize * 0.92)}px, ${Math.round(fn.explorer.gridSize * 1.06)}px))`
                }"
              >
                <NatureFolderCard
                  v-for="sub in fn.explorer.filteredSubdirectories"
                  :key="sub.path"
                  :folder="sub"
                  :card-size="fn.explorer.gridSize"
                  :is-selected="fn.explorer.selectedItemPaths.has(sub.path)"
                  @select="(path) => fn.explorer.selectSingle(path)"
                  @toggle-select="fn.explorer.toggleSelect"
                  @open="handleOpenFolder"
                  @contextmenu="handleFolderContextMenu"
                />
              </div>
            </div>

            <!-- 2. 相册专属 Header / Menu 控制栏 (固定在上方，绝不参与下方照片滚动！) -->
            <div
              class="nature-media-toolbar relative z-10 mb-3 flex shrink-0 flex-wrap items-center justify-between gap-3 select-none"
            >
              <!-- 左侧：相册画廊 (N) -->
              <div class="flex items-center space-x-2 shrink-0">
                <Image :size="16" class="text-primary" />
                <span class="text-[14px] font-bold text-slate-800 dark:text-slate-100">
                  {{ t("threePanel.albumGallery") }} ({{
                    fn.explorer.totalFiles > fn.explorer.filteredFiles.length && !fn.explorer.searchQuery
                      ? `${fn.explorer.filteredFiles.length} / ${fn.explorer.totalFiles}`
                      : fn.explorer.filteredFiles.length
                  }})
                </span>
              </div>

              <!-- 中间：5种排版切换胶囊 + 缩放滑块 + 【隐藏目录 / 显示目录】按钮 (有目录显示，没有目录就不显示) -->
              <div class="mr-auto flex flex-wrap items-center gap-2.5">
                <Select
                  :model-value="currentAlbumLayout"
                  :options="albumLayoutOptions"
                  option-label="label"
                  option-value="value"
                  :aria-label="t('album.layout')"
                  size="small"
                  scroll-height="260px"
                  @update:model-value="setAlbumLayout"
                />

                <!-- 相册独立缩放滑块 (宫格 / 瀑布流 / 时间轴下生效) -->
                <div
                  v-if="currentAlbumLayout !== 'coverflow' && currentAlbumLayout !== 'map'"
                  class="flex items-center space-x-2 px-3.5 py-1.5 rounded-full bg-white/60 dark:bg-slate-900/60 border border-white/80 dark:border-white/10 shadow-[0_2px_8px_-2px_rgba(0,0,0,0.03),inset_0_1px_0_rgba(255,255,255,0.85)] dark:shadow-none backdrop-blur-md"
                  :title="t('threePanel.sliderAlbumTip', { pct: albumZoomPercent })"
                >
                  <button
                    class="text-slate-400 hover:text-primary transition-colors cursor-pointer p-0.5"
                    :title="t('threePanel.zoomOutPhoto')"
                    @click="stepAlbumZoom(-12)"
                  >
                    <ZoomOut :size="15" />
                  </button>
                  <div class="w-20 sm:w-28 px-1 flex items-center">
                    <Slider
                      v-model="albumGridSizeProxy"
                      :min="88"
                      :max="260"
                      :step="4"
                      class="w-full"
                    />
                  </div>
                  <button
                    class="text-slate-400 hover:text-primary transition-colors cursor-pointer p-0.5"
                    :title="t('threePanel.zoomInPhoto')"
                    @click="stepAlbumZoom(12)"
                  >
                    <ZoomIn :size="15" />
                  </button>
                  <button
                    class="text-[13px] sm:text-[14px] font-mono font-semibold px-1.5 py-0.5 rounded-md transition-colors cursor-pointer min-w-[42px] text-center"
                    :class="
                      albumGridSizeValue !== 156
                        ? 'text-primary bg-primary-light hover:opacity-85'
                        : 'text-slate-400 hover:text-slate-600 dark:hover:text-slate-200'
                    "
                    :title="t('threePanel.resetZoomTip')"
                    @click="applyAlbumGridSize(156)"
                  >
                    {{ albumZoomPercent }}%
                  </button>
                </div>

                <!-- 核心：【隐藏目录 / 显示目录】按钮 (有目录显示，没有目录就不显示) -->
                <button
                  v-if="fn.explorer.filteredSubdirectories.length > 0"
                  class="flex items-center space-x-1.5 px-3 py-1.5 rounded-xl text-[14px] font-semibold border transition-all cursor-pointer shadow-2xs select-none"
                  :class="
                    showAlbumFolders
                      ? 'bg-white/60 dark:bg-slate-900/60 text-slate-700 dark:text-slate-200 border-white/80 dark:border-white/10 hover:text-primary hover:border-primary/40 backdrop-blur-md'
                      : 'bg-[color-mix(in_srgb,var(--theme-primary)_10%,transparent)] text-primary border-[color-mix(in_srgb,var(--theme-primary)_30%,transparent)] hover:bg-[color-mix(in_srgb,var(--theme-primary)_20%,transparent)]'
                  "
                  :title="showAlbumFolders ? t('threePanel.hideSubfoldersTip') : t('threePanel.showSubfoldersTip')"
                  @click="toggleAlbumFolders"
                >
                  <FolderMinus v-if="showAlbumFolders" :size="15" />
                  <FolderPlus v-else :size="15" />
                  <span>{{ showAlbumFolders ? t('album.hideFolders') : `${t('album.showFolders')} (${fn.explorer.filteredSubdirectories.length})` }}</span>
                </button>
              </div>

              <!-- 右侧：相册快捷筛选、「不是相册」排除与刷新 -->
              <div class="flex min-w-0 flex-wrap items-center gap-2 text-[14px]">
                <!-- 筛选：照片、视频 (默认都选中) -->
                <div class="flex items-center space-x-2.5 text-[13px] text-slate-600 dark:text-slate-300 font-medium mr-1 select-none">
                  <label class="flex items-center space-x-1.5 cursor-pointer hover:text-primary transition-colors">
                    <Checkbox
                      v-model="fn.explorer.albumFilterPhotos"
                      :binary="true"
                      size="small"
                    />
                    <span>{{ t('album.filterPhotos') }}</span>
                  </label>
                  <label class="flex items-center space-x-1.5 cursor-pointer hover:text-primary transition-colors">
                    <Checkbox
                      v-model="fn.explorer.albumFilterVideos"
                      :binary="true"
                      size="small"
                    />
                    <span>{{ t('album.filterVideos') }}</span>
                  </label>
                  <label
                    class="flex items-center space-x-1.5 cursor-pointer hover:text-primary transition-colors"
                    title="折叠连拍组备选照片，仅展示唯一「精选」代表帧"
                  >
                    <Checkbox
                      v-model="albumStackBursts"
                      :binary="true"
                      size="small"
                    />
                    <span>折叠连拍</span>
                  </label>
                </div>

                <button
                  class="px-2.5 py-1.5 rounded-lg text-slate-400 hover:text-rose-500 hover:bg-rose-500/10 transition-colors cursor-pointer flex items-center space-x-1.5"
                  :title="t('album.notAlbum')"
                  @click="handleMarkCurrentDirNotMedia('album')"
                >
                  <Ban :size="15" />
                  <span>{{ t('album.notAlbum') }}</span>
                </button>
                <button
                  class="p-1.5 rounded-lg text-slate-400 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors cursor-pointer"
                  :title="t('threePanel.rescanDirTip')"
                  @click="fn.explorer.refreshSilently(fn.devices.selectedDevice)"
                >
                  <RotateCw :size="15" />
                </button>
              </div>
            </div>

            <!-- 相册 Header 底部强调色半透明渐变微光线 (贴合主题，去除突兀色块) -->
            <div class="nature-media-divider mb-3 h-px w-full shrink-0" />

            <!-- 3. 下方相册照片画廊内容区 (上方的目录和 Menu 绝对不参与此处的滚动) -->
            <div
              ref="albumScrollRef"
              class="flex-1 min-h-0 w-full relative"
              :class="(currentAlbumLayout === 'coverflow' || currentAlbumLayout === 'map') ? 'overflow-hidden flex flex-col justify-between' : 'overflow-y-auto pr-1'"
              @scroll.passive="handleAlbumScroll"
            >
              <NatureAlbumGalleryView
                :fn="fn"
                :files="fn.explorer.filteredFiles"
                :layout-mode="currentAlbumLayout"
                :card-size="albumGridSizeValue"
                :stack-bursts="albumStackBursts"
                :selected-paths="fn.explorer.selectedItemPaths"
                :scroll-top="albumScrollTop"
                :viewport-height="albumViewportHeight"
                @open="handleOpenFile"
                @select="(file) => fn.explorer.selectSingle(file.path)"
                @toggle-select="fn.explorer.toggleSelect"
                @contextmenu="handleContextMenu"
              />

              <!-- 瀑布流 / 宫格 / 时间轴模式下的滚动加载更多条 -->
              <div
                v-if="currentAlbumLayout !== 'coverflow' && currentAlbumLayout !== 'map' && ((fn.explorer as any).isLoadingMore || (fn.explorer as any).hasMoreFiles)"
                class="py-5 flex items-center justify-center select-none"
              >
                <div
                  v-if="(fn.explorer as any).isLoadingMore"
                  class="flex items-center space-x-2 px-4 py-1.5 rounded-full bg-white/80 dark:bg-slate-800/80 border border-slate-200/70 dark:border-slate-700/70 text-xs text-slate-500 dark:text-slate-400 shadow-2xs"
                >
                  <Loader2 :size="13" class="animate-spin text-primary" />
                  <span>{{ t('album.loadingMore') }} ({{ fn.explorer.filteredFiles.length }} / {{ fn.explorer.totalFiles }})</span>
                </div>
                <button
                  v-else
                  class="px-4 py-1.5 rounded-full bg-white/75 dark:bg-slate-800/75 hover:bg-primary/10 hover:text-primary hover:border-primary/40 border border-slate-200/70 dark:border-slate-700/70 text-xs text-slate-500 dark:text-slate-400 transition-all cursor-pointer shadow-2xs"
                  @click="handleLoadMoreManual"
                >
                  {{ t("album.loadMore") }} ({{ fn.explorer.filteredFiles.length }} / {{ fn.explorer.totalFiles }})
                </button>
              </div>
            </div>

            <!-- 全局拖拽文件投放高亮提示遮罩 -->
            <div
              v-if="isWindowDragOver"
              class="absolute inset-2 bg-primary/10 dark:bg-primary-950/40 border-2 border-dashed border-primary rounded-3xl z-30 flex flex-col items-center justify-center pointer-events-none backdrop-blur-2xs"
            >
              <UploadCloud :size="48" class="text-primary animate-bounce mb-2" />
              <span class="text-sm font-medium text-primary dark:text-primary-200">
                {{ t("transfer.dropHint") }}
              </span>
            </div>
          </div>

          <!-- C1.5. 电影专属画廊视图 (上方子目录与标题行绝对固定不参与滚动，支持隐藏/显示目录) -->
          <div
            v-else-if="fn.explorer.isMovieFolder && (fn.explorer.filteredSubdirectories.length > 0 || fn.explorer.files.length > 0)"
            class="relative flex h-full flex-col overflow-hidden px-5 pb-3 pt-4"
            @dragover.prevent="isWindowDragOver = true"
            @dragleave.prevent="isWindowDragOver = false"
            @drop.prevent="handleWindowDrop"
          >
            <!-- 1. 上方子文件夹区域 (当且仅当有子文件夹且未被用户隐藏时展开展示，固定在上方不滚动) -->
            <div
              v-if="fn.explorer.filteredSubdirectories.length > 0 && showMovieFolders"
              class="shrink-0 mb-3"
            >
              <div class="text-xs font-medium text-slate-500 dark:text-slate-400 mb-2 flex items-center space-x-1.5 select-none tracking-wide">
                <NatureFolderIcon :size="15" />
                <span>{{ t("common.folders") }} ({{ fn.explorer.filteredSubdirectories.length }})</span>
              </div>
              <div
                class="grid gap-3 max-h-40 overflow-y-auto pr-1"
                :style="{
                  gridTemplateColumns: `repeat(auto-fill, minmax(${Math.round(fn.explorer.gridSize * 0.92)}px, ${Math.round(fn.explorer.gridSize * 1.06)}px))`
                }"
              >
                <NatureFolderCard
                  v-for="sub in fn.explorer.filteredSubdirectories"
                  :key="sub.path"
                  :folder="sub"
                  :card-size="fn.explorer.gridSize"
                  :is-selected="fn.explorer.selectedItemPaths.has(sub.path)"
                  @select="(path) => fn.explorer.selectSingle(path)"
                  @toggle-select="fn.explorer.toggleSelect"
                  @open="handleOpenFolder"
                  @contextmenu="handleFolderContextMenu"
                />
              </div>
            </div>

            <!-- 2. 电影画廊专属 Header / 控制栏 (固定在上方，绝不参与下方封面滚动！) -->
            <div
              class="nature-media-toolbar relative z-10 mb-3 flex shrink-0 flex-wrap items-center justify-between gap-3 select-none"
            >
              <!-- 左侧：电影画廊 (N) -->
              <div class="flex items-center space-x-2 shrink-0">
                <Film :size="16" class="text-amber-500" />
                <span class="text-[14px] font-bold text-slate-800 dark:text-slate-100">
                  {{ t("threePanel.movieGallery") }} ({{
                    fn.explorer.totalFiles > fn.explorer.filteredFiles.length && !fn.explorer.searchQuery
                      ? `${fn.explorer.filteredFiles.length} / ${fn.explorer.totalFiles}`
                      : fn.explorer.filteredFiles.length
                  }})
                </span>
              </div>

              <!-- 右侧控制区：隐藏/显示目录（有子目录才显示，无子目录不显示）+ 搜索封面 + 普通模式 + 不是影音 + 刷新，全部统一尺寸与字号 -->
              <div class="flex flex-wrap items-center gap-2 text-[14px] min-w-0">
                <!-- 【隐藏目录 / 显示目录】按钮 (严格要求：当前列表有子目录才显示，没有目录就不显示) -->
                <button
                  v-if="fn.explorer.filteredSubdirectories && fn.explorer.filteredSubdirectories.length > 0"
                  class="flex items-center space-x-1.5 px-3 py-1.5 rounded-xl text-[14px] font-semibold border transition-all cursor-pointer shadow-2xs select-none"
                  :class="
                    showMovieFolders
                      ? 'bg-white/60 dark:bg-slate-900/60 text-slate-700 dark:text-slate-200 border-white/80 dark:border-white/10 hover:text-primary hover:border-primary/40 backdrop-blur-md'
                      : 'bg-[color-mix(in_srgb,var(--theme-primary)_10%,transparent)] text-primary border-[color-mix(in_srgb,var(--theme-primary)_30%,transparent)] hover:bg-[color-mix(in_srgb,var(--theme-primary)_20%,transparent)]'
                  "
                  :title="showMovieFolders ? t('threePanel.hideSubfoldersTip') : t('threePanel.showSubfoldersTip')"
                  @click="toggleMovieFolders"
                >
                  <FolderMinus v-if="showMovieFolders" :size="15" />
                  <FolderPlus v-else :size="15" />
                  <span>{{ showMovieFolders ? t('album.hideFolders') : `${t('album.showFolders')} (${fn.explorer.filteredSubdirectories.length})` }}</span>
                </button>

                <!-- 【搜索封面】主按钮 + 提示 tooltip (字号尺寸与显示目录完全一致) -->
                <div class="flex items-center space-x-1.5">
                  <button
                    class="px-3 py-1.5 rounded-xl bg-primary text-white text-[14px] font-semibold hover:opacity-90 shadow-2xs flex items-center space-x-1.5 cursor-pointer transition-transform active:scale-95"
                    :title="t('threePanel.scrapeAllTip')"
                    @click="handleBatchAutoSearchPosters"
                  >
                    <Search :size="15" />
                    <span>{{ t("threePanel.searchCover") }}</span>
                  </button>

                  <!-- 全自动机制说明提示 (PrimeVue Tooltip) -->
                  <span
                    v-tooltip.bottom="{
                      value: t('threePanel.scrapeMechanismTip'),
                      pt: {
                        text: '!text-[12px] !leading-relaxed !max-w-[290px] !whitespace-pre-line'
                      }
                    }"
                    class="text-slate-400 hover:text-primary transition-colors cursor-help p-1 rounded-full hover:bg-slate-200/50 dark:hover:bg-slate-800 flex items-center justify-center"
                  >
                    <AlertCircle :size="15" />
                  </span>
                </div>

                <!-- 【普通模式】按钮 (字号尺寸与显示目录完全一致) -->
                <button
                  class="px-3 py-1.5 rounded-xl bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:text-primary border border-slate-200/80 dark:border-slate-700/80 text-[14px] font-semibold flex items-center space-x-1.5 cursor-pointer transition-colors shadow-2xs"
                  :title="t('threePanel.normalGridTip')"
                  @click="handleToggleCurrentMovieMode(false)"
                >
                  <span>{{ t("threePanel.normalMode") }}</span>
                </button>

                <!-- 【不是影音】按钮 (字号尺寸与显示目录完全一致) -->
                <button
                  class="px-3 py-1.5 rounded-xl text-slate-400 hover:text-rose-500 hover:bg-rose-500/10 transition-colors cursor-pointer flex items-center space-x-1.5 text-[14px] font-semibold"
                  :title="t('threePanel.notVideoTip')"
                  @click="handleMarkCurrentDirNotMedia('video')"
                >
                  <Ban :size="15" />
                  <span>{{ t("threePanel.notVideo") }}</span>
                </button>

                <!-- 刷新按钮 -->
                <button
                  class="p-1.5 rounded-xl text-slate-400 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors cursor-pointer flex items-center justify-center"
                  :title="t('threePanel.rescanDirTip')"
                  @click="fn.explorer.refreshSilently(fn.devices.selectedDevice)"
                >
                  <RotateCw :size="15" />
                </button>
              </div>
            </div>

            <!-- 3. 下方电影封面海报滚动区 (上方的目录和标题行绝对不参与此处的滚动) -->
            <div
              ref="movieScrollRef"
              class="flex-1 min-h-0 w-full relative overflow-y-auto pr-1"
              @scroll.passive="handleMovieScroll"
            >
              <!-- 2:3 纵向海报墙 -->
              <div
                class="grid gap-4 transition-all duration-75"
                :style="{
                  gridTemplateColumns: `repeat(auto-fill, minmax(${Math.max(140, Math.round(fn.explorer.gridSize * 1.35))}px, 1fr))`
                }"
              >
                <div
                  v-for="file in fn.explorer.filteredFiles"
                  :key="file.path"
                  class="nature-poster-card group relative flex flex-col overflow-hidden cursor-pointer select-none"
                  :class="[
                    fn.explorer.selectedItemPaths.has(file.path)
                      ? 'nature-poster-selected'
                      : ''
                  ]"
                  @click="handleItemClick($event, file.path)"
                  @dblclick="handleOpenFile(file)"
                  @contextmenu.prevent="handleContextMenu($event, file)"
                >
                  <!-- 2:3 纵向海报展示区 -->
                  <div class="nature-poster-art relative flex aspect-[2/3] w-full items-center justify-center overflow-hidden">
                    <img
                      v-if="file.thumbnail_url"
                      :src="file.thumbnail_url"
                      :key="file.path + (file.thumbnail_file || '')"
                      :alt="file.name"
                      class="absolute inset-0 h-full w-full object-cover object-center"
                      loading="lazy"
                      @error="(e) => (e.target as HTMLElement).style.display = 'none'"
                    />
                    <!-- 悬浮播放按钮微层 -->
                    <div
                      class="absolute inset-0 bg-black/40 opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center"
                      @click.stop="handleOpenFile(file)"
                    >
                      <div class="w-11 h-11 rounded-full bg-primary/90 text-white flex items-center justify-center shadow-lg transition-transform transform group-hover:scale-105">
                        <Play :size="18" class="fill-current ml-0.5" />
                      </div>
                    </div>

                    <!-- 悬浮右上角：搜索封面按钮 -->
                    <button
                      @click.stop="posterPickerModal?.open(file)"
                      class="absolute top-2.5 right-2.5 opacity-0 group-hover:opacity-100 focus-visible:opacity-100 transition-opacity duration-150 bg-black/80 hover:bg-primary text-white text-[13px] px-2.5 py-1.5 rounded-xl shadow-md flex items-center space-x-1.5 z-10 cursor-pointer backdrop-blur-md transition-colors"
                      :title="t('threePanel.matchOfficialPoster')"
                    >
                      <Image :size="14" />
                      <span class="font-medium text-[13px] leading-none">{{ t("threePanel.searchCover") }}</span>
                    </button>

                    <!-- 左下角格式角标 -->
                    <div class="absolute bottom-2 left-2 rounded bg-black/70 px-1.5 py-0.5 text-xs font-medium text-white opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
                      {{ file.name.split('.').pop()?.toUpperCase() }}
                    </div>

                    <!-- 悬浮右下角：详情按钮 -->
                    <button
                      @click.stop="fn.explorer.openMovieDetailDrawer(file)"
                      class="absolute bottom-2 right-2 opacity-0 group-hover:opacity-100 focus-visible:opacity-100 transition-opacity duration-150 bg-black/80 hover:bg-primary text-white text-[12px] px-2.5 py-1 rounded-lg shadow-md flex items-center space-x-1 z-10 cursor-pointer backdrop-blur-md transition-colors"
                      :title="t('threePanel.viewMovieDetailTip')"
                    >
                      <Info :size="13" />
                      <span class="font-medium text-[12px] leading-none">{{ t("common.details") }}</span>
                    </button>
                  </div>

                  <!-- 底部文字区 -->
                  <div class="nature-poster-caption flex-1">
                    <div
                      class="text-[14px] font-semibold text-slate-800 dark:text-slate-100 line-clamp-2 break-all group-hover:text-primary transition-colors leading-snug"
                      :title="file.name"
                    >
                      {{ file.movie_title || file.name.replace(/\.[^/.]+$/, '') }}
                    </div>
                  </div>
                </div>
              </div>

              <!-- 滚动加载更多条 -->
              <div
                v-if="((fn.explorer as any).isLoadingMore || (fn.explorer as any).hasMoreFiles)"
                class="py-5 flex items-center justify-center select-none"
              >
                <div
                  v-if="(fn.explorer as any).isLoadingMore"
                  class="flex items-center space-x-2 px-4 py-1.5 rounded-full bg-white/80 dark:bg-slate-800/80 border border-slate-200/70 dark:border-slate-700/70 text-xs text-slate-500 dark:text-slate-400 shadow-2xs"
                >
                  <Loader2 :size="13" class="animate-spin text-primary" />
                  <span>{{ t("threePanel.loadingProgress", { loaded: fn.explorer.filteredFiles.length, total: fn.explorer.totalFiles }) }}</span>
                </div>
                <button
                  v-else
                  class="px-4 py-1.5 rounded-full bg-white/75 dark:bg-slate-800/75 hover:bg-primary/10 hover:text-primary hover:border-primary/40 border border-slate-200/70 dark:border-slate-700/70 text-xs text-slate-500 dark:text-slate-400 transition-all cursor-pointer shadow-2xs"
                  @click="handleLoadMoreManual"
                >
                  {{ t("threePanel.loadMoreProgress", { loaded: fn.explorer.filteredFiles.length, total: fn.explorer.totalFiles }) }}
                </button>
              </div>
            </div>

            <!-- 全局拖拽文件投放高亮提示遮罩 -->
            <div
              v-if="isWindowDragOver"
              class="absolute inset-2 bg-primary/10 dark:bg-primary-950/40 border-2 border-dashed border-primary rounded-3xl z-30 flex flex-col items-center justify-center pointer-events-none backdrop-blur-2xs"
            >
              <UploadCloud :size="48" class="text-primary animate-bounce mb-2" />
              <span class="text-sm font-medium text-primary dark:text-primary-200">
                {{ t("transfer.dropHint") }}
              </span>
            </div>
          </div>

          <!-- C2. 经典/音乐/普通文件浏览状态 (或相册模式选『普通目录』排版) -->
          <div
            v-else
            ref="directoryScrollRef"
            class="nature-directory relative h-full overflow-y-auto px-5 py-4"
            @scroll.passive="handleDirectoryScroll"
            @dragover.prevent="isWindowDragOver = true"
            @dragleave.prevent="isWindowDragOver = false"
            @drop.prevent="handleWindowDrop"
          >
            <!-- 加载失败状态（超时或网络存储繁忙，绝不误报为空目录） -->
            <div
              v-if="fn.explorer.filteredSubdirectories.length === 0 && fn.explorer.filteredFiles.length === 0 && fn.explorer.browseError"
              class="flex flex-col items-center justify-center py-24 select-none text-center"
            >
              <div class="nature-empty-icon mb-4 flex h-16 w-16 items-center justify-center rounded-2xl text-amber-500">
                <AlertCircle :size="26" />
              </div>
              <p class="text-sm font-semibold text-slate-700 dark:text-slate-200 mb-1">{{ t("explorer.loadFailed") }}</p>
              <p class="text-xs text-slate-400 dark:text-slate-500 max-w-sm mb-4">{{ t("explorer.loadFailedTip") }}</p>
              <Button
                size="small"
                rounded
                outlined
                class="flex items-center space-x-1.5 px-3 py-1.5 text-xs font-semibold"
                @click="fn.explorer.activeMount ? fn.explorer.browseMount(fn.explorer.activeMount, fn.explorer.currentPath || '/') : fn.refreshAll()"
              >
                <RotateCw :size="14" />
                <span>{{ t("explorer.retryLoad") }}</span>
              </Button>
            </div>

            <!-- 空目录状态 (极简居中无泥灰色块) -->
            <div
              v-else-if="fn.explorer.filteredSubdirectories.length === 0 && fn.explorer.filteredFiles.length === 0"
              class="flex flex-col items-center justify-center py-24 select-none text-center"
            >
              <div class="nature-empty-icon mb-4 flex h-16 w-16 items-center justify-center rounded-2xl">
                <FolderOpen :size="26" />
              </div>
              <p class="text-sm font-semibold text-slate-700 dark:text-slate-200 mb-1">{{ t("explorer.emptyFolder") }}</p>
              <p class="text-xs text-slate-400 dark:text-slate-500 max-w-sm mb-4">{{ t("explorer.emptyFolderTip") }}</p>
              <Button
                size="small"
                rounded
                outlined
                class="flex items-center space-x-1.5 px-3 py-1.5 text-xs font-semibold"
                @click="showQuickTransferModal = true"
              >
                <Upload :size="14" />
                <span>{{ t("titleBar.quickTransfer") }}</span>
              </Button>
            </div>

            <!-- 实际内容区域 -->
            <div v-else>
              <!-- A. 网格视图 (对标 Spacedrive 现代桌面大卡片网格) -->
              <div v-if="fn.explorer.viewMode === 'grid'">
                <!-- 1. 文件夹分组 -->
                <div v-if="fn.explorer.filteredSubdirectories.length > 0" class="mb-5">
                  <div class="nature-directory-section-heading mb-2.5 flex items-center gap-2 text-xs font-semibold text-slate-600 dark:text-slate-300 select-none">
                    <NatureFolderIcon :size="16" />
                    <span>{{ t("common.folders") }} ({{ fn.explorer.filteredSubdirectories.length }})</span>
                  </div>
                  <div
                    class="grid gap-3.5 transition-all duration-75"
                    :style="{
                      gridTemplateColumns: `repeat(auto-fill, minmax(${Math.round(fn.explorer.gridSize * 0.92)}px, ${Math.round(fn.explorer.gridSize * 1.06)}px))`
                    }"
                  >
                    <NatureFolderCard
                      v-for="sub in fn.explorer.filteredSubdirectories"
                      :key="sub.path"
                      :folder="sub"
                      :card-size="fn.explorer.gridSize"
                      :is-selected="fn.explorer.selectedItemPaths.has(sub.path)"
                      @select="(path) => fn.explorer.selectSingle(path)"
                      @toggle-select="fn.explorer.toggleSelect"
                      @open="handleOpenFolder"
                      @contextmenu="handleFolderContextMenu"
                    />
                  </div>
                </div>

                <!-- 2. 直属文件分组 -->
                <div v-if="fn.explorer.filteredFiles.length > 0">
                  <div
                    class="text-xs font-medium text-slate-500 dark:text-slate-400 mb-3.5 flex items-center gap-3 select-none tracking-wide"
                    :class="{
                      'mt-6': fn.explorer.filteredSubdirectories.length > 0,
                      'nature-media-toolbar flex-wrap': fn.explorer.isMusicFolder && fn.system.musicAutoDetect
                    }"
                  >
                    <!-- 左侧：曲目列表 / 相册照片 / 电影画廊 / 视频列表 / 文件 (N) -->
                    <div class="flex items-center space-x-1.5 shrink-0">
                      <Music v-if="fn.explorer.isMusicFolder && fn.system.musicAutoDetect" :size="15" class="text-primary" />
                      <Image v-else-if="isAlbumModeActive" :size="15" class="text-primary" />
                      <Film v-else-if="fn.explorer.isMovieFolder" :size="15" class="text-amber-500" />
                      <Film v-else-if="fn.explorer.isVideoFolder && fn.system.videoAutoDetect" :size="15" class="text-primary" />
                      <FileText v-else :size="15" class="text-slate-500 dark:text-slate-400" />
                      <span>
                        {{
                          fn.explorer.isMusicFolder && fn.system.musicAutoDetect
                            ? t('threePanel.trackList')
                            : isAlbumModeActive
                              ? t('threePanel.albumGallery')
                              : fn.explorer.isMovieFolder
                                ? t('threePanel.movieGallery')
                                : fn.explorer.isVideoFolder && fn.system.videoAutoDetect
                                  ? t('threePanel.videoGallery')
                                  : t('threePanel.filesTab')
                        }}
                        ({{
                          fn.explorer.totalFiles > fn.explorer.filteredFiles.length && !fn.explorer.searchQuery
                            ? `${fn.explorer.filteredFiles.length} / ${fn.explorer.totalFiles}`
                            : fn.explorer.filteredFiles.length
                        }})
                      </span>
                    </div>
                    <!-- 仅在纯文件视图下，左侧标题与右侧自然由一条强调色渐变透明线延展 -->
                    <div
                      v-if="!isAlbumModeActive && !fn.explorer.isMovieFolder && !(fn.explorer.isVideoFolder && fn.system.videoAutoDetect) && !(fn.explorer.isMusicFolder && fn.system.musicAutoDetect)"
                      class="flex-1 h-px bg-gradient-to-r from-primary/35 via-primary/20 to-primary/5 dark:from-primary/45 dark:via-primary/25 dark:to-transparent rounded-full"
                    />

                    <!-- 中间 A：相册目录专属五种排版切换胶囊 + 相册独立缩放滑块 -->
                    <div
                      v-if="isAlbumModeActive"
                      class="flex flex-wrap items-center gap-2.5"
                    >
                      <Select
                        :model-value="currentAlbumLayout"
                        :options="albumLayoutOptions"
                        option-label="label"
                        option-value="value"
                        :aria-label="t('album.layout')"
                        size="small"
                        scroll-height="260px"
                        @update:model-value="setAlbumLayout"
                      />

                      <!-- 相册独立缩放滑块 (宫格 / 瀑布流 / 时间轴下生效) -->
                      <div
                        v-if="currentAlbumLayout !== 'coverflow' && currentAlbumLayout !== 'map' && currentAlbumLayout !== 'normal'"
                        class="flex items-center space-x-2 px-3.5 py-1.5 rounded-full bg-white/60 dark:bg-slate-900/60 border border-white/80 dark:border-white/10 shadow-[0_2px_8px_-2px_rgba(0,0,0,0.03),inset_0_1px_0_rgba(255,255,255,0.85)] dark:shadow-none backdrop-blur-md"
                        :title="t('threePanel.sliderAlbumTip', { pct: albumZoomPercent })"
                      >
                        <button
                          class="text-slate-400 hover:text-primary transition-colors cursor-pointer p-0.5"
                          :title="t('threePanel.zoomOutPhoto')"
                          @click="stepAlbumZoom(-12)"
                        >
                          <ZoomOut :size="15" />
                        </button>
                        <div class="w-20 sm:w-28 px-1 flex items-center">
                          <Slider
                            v-model="albumGridSizeProxy"
                            :min="88"
                            :max="260"
                            :step="4"
                            class="w-full"
                          />
                        </div>
                        <button
                          class="text-slate-400 hover:text-primary transition-colors cursor-pointer p-0.5"
                          :title="t('threePanel.zoomInPhoto')"
                          @click="stepAlbumZoom(12)"
                        >
                          <ZoomIn :size="15" />
                        </button>
                        <button
                          class="text-[13px] sm:text-[14px] font-mono font-semibold px-1.5 py-0.5 rounded-md transition-colors cursor-pointer min-w-[42px] text-center"
                          :class="
                            albumGridSizeValue !== 156
                              ? 'text-primary bg-primary-light hover:opacity-85'
                              : 'text-slate-400 hover:text-slate-600 dark:hover:text-slate-200'
                          "
                          :title="t('threePanel.resetZoomTip')"
                          @click="applyAlbumGridSize(156)"
                        >
                          {{ albumZoomPercent }}%
                        </button>
                      </div>
                    </div>

                    <!-- 中间 B：音乐页独立卡片缩放滑块 (左横卡 -> 右竖卡，独立记忆，支持拖动与 Ctrl+滚轮) -->
                    <div
                      v-else-if="fn.explorer.isMusicFolder && fn.system.musicAutoDetect"
                      class="flex items-center space-x-2 px-3 py-1 rounded-full bg-white/60 dark:bg-slate-900/60 border border-white/80 dark:border-white/10 shadow-[0_2px_8px_-2px_rgba(0,0,0,0.03),inset_0_1px_0_rgba(255,255,255,0.85)] dark:shadow-none backdrop-blur-md"
                      :title="t('threePanel.sliderMusicDetailTip', { pct: musicZoomPercent })"
                    >
                      <button
                        class="text-slate-400 hover:text-primary transition-colors cursor-pointer p-0.5"
                        :title="t('threePanel.zoomOutCard')"
                        @click="stepMusicZoom(-8)"
                      >
                        <ZoomOut :size="13" />
                      </button>

                      <div class="w-24 sm:w-32 px-1 flex items-center">
                        <Slider
                          v-model="musicGridSizeProxy"
                          :min="76"
                          :max="220"
                          :step="2"
                          class="w-full"
                        />
                      </div>

                      <button
                        class="text-slate-400 hover:text-primary transition-colors cursor-pointer p-0.5"
                        :title="t('threePanel.zoomInMusicDetailTip')"
                        @click="stepMusicZoom(8)"
                      >
                        <ZoomIn :size="13" />
                      </button>

                      <button
                        class="text-[11px] font-mono font-semibold px-1.5 py-0.5 rounded-md transition-colors cursor-pointer min-w-[40px] text-center"
                        :class="
                          musicGridSizeValue !== 112
                            ? 'text-primary bg-primary-light hover:opacity-85'
                            : 'text-slate-400 hover:text-slate-600 dark:hover:text-slate-200'
                        "
                        :title="t('threePanel.resetZoomTip')"
                        @click="applyMusicGridSize(112)"
                      >
                        {{ musicZoomPercent }}%
                      </button>
                    </div>

                    <!-- 右侧 A：相册快捷筛选、「不是相册」排除与刷新 -->
                    <div
                      v-if="isAlbumModeActive"
                      class="flex items-center space-x-1.5 text-[11px] shrink-0"
                    >
                      <!-- 筛选：照片、视频 (默认都选中) -->
                      <div class="flex items-center space-x-2 text-[11px] text-slate-600 dark:text-slate-300 font-medium mr-1 select-none">
                        <label class="flex items-center space-x-1 cursor-pointer hover:text-primary transition-colors">
                          <Checkbox
                            v-model="fn.explorer.albumFilterPhotos"
                            :binary="true"
                            size="small"
                          />
                          <span>{{ t('album.filterPhotos') }}</span>
                        </label>
                        <label class="flex items-center space-x-1 cursor-pointer hover:text-primary transition-colors">
                          <Checkbox
                            v-model="fn.explorer.albumFilterVideos"
                            :binary="true"
                            size="small"
                          />
                          <span>{{ t('album.filterVideos') }}</span>
                        </label>
                      </div>

                      <button
                        class="px-2 py-1 rounded-lg text-slate-400 hover:text-rose-500 hover:bg-rose-500/10 transition-colors cursor-pointer flex items-center space-x-1"
                        :title="t('threePanel.notAlbumTip')"
                        @click="handleMarkCurrentDirNotMedia('album')"
                      >
                        <Ban :size="12" />
                        <span>{{ t("threePanel.notAlbum") }}</span>
                      </button>
                      <button
                        class="p-1 rounded-md text-slate-400 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors cursor-pointer"
                        :title="t('threePanel.rescanDirTip')"
                        @click="fn.explorer.refreshSilently(fn.devices.selectedDevice)"
                      >
                        <RotateCw :size="12" />
                      </button>
                    </div>

                    <!-- 右侧 B：当前音乐处理/分析进度条、就绪状态与「不是音乐」快捷排除 -->
                    <div
                      v-else-if="fn.explorer.isMusicFolder && fn.system.musicAutoDetect"
                      class="flex items-center space-x-2 text-[11px] shrink-0"
                    >
                      <!-- A. 正在处理中 -->
                      <div
                        v-if="fn.explorer.musicSummary && (fn.explorer.musicSummary.is_processing || fn.explorer.musicSummary.pending_tasks > 0)"
                        class="flex items-center space-x-1.5 px-2.5 py-0.5 rounded-full text-primary shadow-2xs"
                        style="background-color: var(--theme-primary-10); border: 1px solid var(--theme-primary-20);"
                      >
                        <Loader2 class="animate-spin text-primary" :size="12" />
                        <span>
                          {{ t("threePanel.processingCovers", { done: fn.explorer.musicSummary.completed_tracks, total: fn.explorer.musicSummary.total_tracks }) }}
                        </span>
                        <!-- 迷你进度条 -->
                        <div class="w-12 h-1 rounded-full overflow-hidden ml-1" style="background-color: var(--theme-primary-20);">
                          <div
                            class="h-full bg-primary rounded-full transition-all duration-300"
                            :style="{
                              width: `${Math.round((fn.explorer.musicSummary.completed_tracks / Math.max(1, fn.explorer.musicSummary.total_tracks)) * 100)}%`
                            }"
                          ></div>
                        </div>
                      </div>

                      <!-- B. 全部就绪 -->
                      <div
                        v-else-if="fn.explorer.musicSummary"
                        class="flex items-center space-x-1 text-slate-400 dark:text-slate-500"
                      >
                        <CheckCircle2 class="text-primary" :size="12" />
                        <span>{{ t("threePanel.allReadyCount", { done: fn.explorer.musicSummary.completed_tracks, total: fn.explorer.musicSummary.total_tracks }) }}</span>
                      </div>

                      <button
                        class="px-2 py-1 rounded-lg text-slate-400 hover:text-rose-500 hover:bg-rose-500/10 transition-colors cursor-pointer flex items-center space-x-1"
                        :title="t('threePanel.notMusicTip')"
                        @click="handleMarkCurrentDirNotMedia('music')"
                      >
                        <Ban :size="12" />
                        <span>{{ t("threePanel.notMusic") }}</span>
                      </button>

                      <!-- 刷新 / 重新同步按钮 -->
                      <button
                        class="p-1 rounded-md text-slate-400 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors cursor-pointer"
                        :title="t('threePanel.rescanDirTip')"
                        @click="fn.explorer.refreshSilently(fn.devices.selectedDevice)"
                      >
                        <RotateCw :size="12" />
                      </button>
                    </div>

                    <!-- 右侧 C：电影画廊专属控制栏（【搜索封面】主按钮、【切回普通模式】、【不是影音】、刷新） -->
                    <div
                      v-else-if="fn.explorer.isMovieFolder"
                      class="flex items-center space-x-2 text-[12px] shrink-0"
                    >
                      <div class="flex items-center space-x-1.5">
                        <button
                          class="px-3 py-1 rounded-xl bg-primary text-white text-xs font-semibold hover:opacity-90 shadow-2xs flex items-center space-x-1.5 cursor-pointer transition-transform active:scale-95"
                          :title="t('threePanel.scrapeAllTip')"
                          @click="handleBatchAutoSearchPosters"
                        >
                          <Search :size="13" />
                          <span>{{ t("threePanel.searchCover") }}</span>
                        </button>

                        <!-- 全自动机制说明提示 (PrimeVue Tooltip) -->
                        <span
                          v-tooltip.bottom="{
                            value: t('threePanel.scrapeMechanismTip'),
                            pt: {
                              text: '!text-[12px] !leading-relaxed !max-w-[290px] !whitespace-pre-line'
                            }
                          }"
                          class="text-slate-400 hover:text-primary transition-colors cursor-help p-1 rounded-full hover:bg-slate-200/50 dark:hover:bg-slate-800 flex items-center justify-center"
                        >
                          <AlertCircle :size="15" />
                        </span>
                      </div>

                      <button
                        class="px-2.5 py-1 rounded-xl bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:text-primary border border-slate-200/80 dark:border-slate-700/80 text-xs font-medium flex items-center space-x-1 cursor-pointer transition-colors"
                        :title="t('threePanel.normalGridTip')"
                        @click="handleToggleCurrentMovieMode(false)"
                      >
                        <span>{{ t("threePanel.normalMode") }}</span>
                      </button>

                      <button
                        class="px-2 py-1 rounded-lg text-slate-400 hover:text-rose-500 hover:bg-rose-500/10 transition-colors cursor-pointer flex items-center space-x-1"
                        :title="t('threePanel.notVideoTip')"
                        @click="handleMarkCurrentDirNotMedia('video')"
                      >
                        <Ban :size="12" />
                        <span>{{ t("threePanel.notVideo") }}</span>
                      </button>

                      <button
                        class="p-1 rounded-md text-slate-400 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors cursor-pointer"
                        :title="t('threePanel.rescanDirTip')"
                        @click="fn.explorer.refreshSilently(fn.devices.selectedDevice)"
                      >
                        <RotateCw :size="12" />
                      </button>
                    </div>

                    <!-- 右侧 D：普通视频目录快捷控制栏（【标记为电影】、【不是影音】、刷新） -->
                    <div
                      v-else-if="fn.explorer.isVideoFolder && fn.system.videoAutoDetect"
                      class="flex items-center space-x-2 text-[12px] shrink-0"
                    >
                      <button
                        class="px-2.5 py-1 rounded-xl bg-amber-500/10 hover:bg-amber-500/20 text-amber-600 dark:text-amber-400 border border-amber-500/25 text-xs font-semibold flex items-center space-x-1 cursor-pointer transition-colors"
                        :title="t('threePanel.markAsMovieTip')"
                        @click="handleToggleCurrentMovieMode(true)"
                      >
                        <Film :size="13" />
                        <span>{{ t("threePanel.markAsMovie") }}</span>
                      </button>

                      <button
                        class="px-2 py-1 rounded-lg text-slate-400 hover:text-rose-500 hover:bg-rose-500/10 transition-colors cursor-pointer flex items-center space-x-1"
                        :title="t('threePanel.notVideoSimpleTip')"
                        @click="handleMarkCurrentDirNotMedia('video')"
                      >
                        <Ban :size="12" />
                        <span>{{ t("threePanel.notVideo") }}</span>
                      </button>

                      <button
                        class="p-1 rounded-md text-slate-400 hover:text-primary hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors cursor-pointer"
                        :title="t('threePanel.rescanDirTip')"
                        @click="fn.explorer.refreshSilently(fn.devices.selectedDevice)"
                      >
                        <RotateCw :size="12" />
                      </button>
                    </div>
                  </div>

                  <!-- 多媒体 Header 整行底部分割线 (在相册/影视等多媒体模式下优雅贯穿，强调色带透明度) -->
                  <div
                    v-if="isAlbumModeActive || fn.explorer.isMovieFolder || (fn.explorer.isVideoFolder && fn.system.videoAutoDetect) || (fn.explorer.isMusicFolder && fn.system.musicAutoDetect)"
                    class="nature-media-divider mb-3 h-px w-full shrink-0"
                  />

                  <!-- 模式 1: 音乐目录专属自适应唱片卡片流 (未达阈值保持固定列宽仅放大左侧封面；超过阈值自动转为上下竖版专辑卡) -->
                  <div
                    v-if="fn.explorer.isMusicFolder && fn.system.musicAutoDetect"
                    class="grid gap-3.5 transition-all duration-75"
                    :style="{
                      gridTemplateColumns:
                        musicGridSizeValue >= 140
                          ? `repeat(auto-fill, minmax(${Math.round(musicGridSizeValue * 1.15)}px, 1fr))`
                          : 'repeat(auto-fill, minmax(min(100%, 300px), 1fr))'
                    }"
                  >
                    <NatureMusicCard
                      v-for="file in fn.explorer.filteredFiles"
                      :key="file.path"
                      :file="file"
                      :card-size="musicGridSizeValue"
                      :is-selected="fn.explorer.selectedItemPaths.has(file.path)"
                      :is-playing="fn.audio.isPlaying && fn.audio.currentTrack?.path === file.path"
                      :is-favorited="isFileFavorited(file)"
                      @open="handleOpenFile"
                      @click="handleMusicCardClick"
                      @toggle-select="fn.explorer.toggleSelect"
                      @toggle-favorite="handleToggleFileFavorite"
                      @contextmenu="handleContextMenu"
                    />
                  </div>

                  <!-- 模式 1.5: 相册多维画廊视图 (支持宫格 / 瀑布流 / 3D CoverFlow / 时间轴；选『普通』时自动落入下方模式 2) -->
                  <NatureAlbumGalleryView
                    v-else-if="isAlbumModeActive && currentAlbumLayout !== 'normal'"
                    :fn="fn"
                    :files="fn.explorer.filteredFiles"
                    :layout-mode="currentAlbumLayout"
                    :card-size="albumGridSizeValue"
                    :stack-bursts="albumStackBursts"
                    :selected-paths="fn.explorer.selectedItemPaths"
                    :scroll-top="directoryScrollTop"
                    :viewport-height="directoryViewportHeight"
                    @open="handleOpenFile"
                    @select="(file) => fn.explorer.selectSingle(file.path)"
                    @toggle-select="fn.explorer.toggleSelect"
                    @contextmenu="handleContextMenu"
                  />

                  <!-- 模式 1.8: 电影专属画廊 (2:3 纵向海报墙) -->
                  <div
                    v-else-if="fn.explorer.isMovieFolder"
                    class="grid gap-4 transition-all duration-75"
                    :style="{
                      gridTemplateColumns: `repeat(auto-fill, minmax(${Math.max(140, Math.round(fn.explorer.gridSize * 1.35))}px, 1fr))`
                    }"
                  >
                    <div
                      v-for="file in fn.explorer.filteredFiles"
                      :key="file.path"
                      class="nature-poster-card group relative flex flex-col overflow-hidden cursor-pointer select-none"
                      :class="[
                        fn.explorer.selectedItemPaths.has(file.path)
                          ? 'nature-poster-selected'
                          : ''
                      ]"
                      @click="handleItemClick($event, file.path)"
                      @dblclick="handleOpenFile(file)"
                      @contextmenu.prevent="handleContextMenu($event, file)"
                    >
                      <!-- 2:3 纵向海报展示区 -->
                      <div class="nature-poster-art relative flex aspect-[2/3] w-full items-center justify-center overflow-hidden">
                        <img
                          v-if="file.thumbnail_url"
                          :src="file.thumbnail_url"
                          :key="file.path + (file.thumbnail_file || '')"
                          :alt="file.name"
                          class="absolute inset-0 h-full w-full object-cover object-center"
                          loading="lazy"
                          @error="(e) => (e.target as HTMLElement).style.display = 'none'"
                        />
                        <!-- 悬浮播放按钮微层 -->
                        <div
                          class="absolute inset-0 bg-black/40 opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center"
                          @click.stop="handleOpenFile(file)"
                        >
                          <div class="w-11 h-11 rounded-full bg-primary/90 text-white flex items-center justify-center shadow-lg transition-transform transform group-hover:scale-105">
                            <Play :size="18" class="fill-current ml-0.5" />
                          </div>
                        </div>

                        <!-- 悬浮右上角：搜索封面按钮 -->
                        <button
                          @click.stop="posterPickerModal?.open(file)"
                          class="absolute top-2.5 right-2.5 opacity-0 group-hover:opacity-100 focus-visible:opacity-100 transition-opacity duration-150 bg-black/80 hover:bg-primary text-white text-[13px] px-2.5 py-1.5 rounded-xl shadow-md flex items-center space-x-1.5 z-10 cursor-pointer backdrop-blur-md transition-colors"
                          :title="t('threePanel.matchOfficialPoster')"
                        >
                          <Image :size="14" />
                          <span class="font-medium text-[13px] leading-none">{{ t("threePanel.searchCover") }}</span>
                        </button>

                        <!-- 左下角格式角标 -->
                        <div class="absolute bottom-2 left-2 rounded bg-black/70 px-1.5 py-0.5 text-xs font-medium text-white opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
                          {{ file.name.split('.').pop()?.toUpperCase() }}
                        </div>

                        <!-- 悬浮右下角：详情按钮（位于封面下方，与搜索右对齐） -->
                        <button
                          @click.stop="fn.explorer.openMovieDetailDrawer(file)"
                          class="absolute bottom-2 right-2 opacity-0 group-hover:opacity-100 focus-visible:opacity-100 transition-opacity duration-150 bg-black/80 hover:bg-primary text-white text-[12px] px-2.5 py-1 rounded-lg shadow-md flex items-center space-x-1 z-10 cursor-pointer backdrop-blur-md transition-colors"
                          :title="t('threePanel.viewMovieDetailTip')"
                        >
                          <Info :size="13" />
                          <span class="font-medium text-[12px] leading-none">{{ t("common.details") }}</span>
                        </button>
                      </div>

                      <!-- 底部文字区 -->
                      <div class="nature-poster-caption flex-1">
                        <div
                          class="text-[14px] font-semibold text-slate-800 dark:text-slate-100 line-clamp-2 break-all group-hover:text-primary transition-colors leading-snug"
                          :title="file.name"
                        >
                          {{ file.movie_title || file.name.replace(/\.[^/.]+$/, '') }}
                        </div>
                      </div>
                    </div>
                  </div>

                  <!-- 模式 1.9: 大量视频普通模式 (16:9 宽屏自适应流) -->
                  <div
                    v-else-if="fn.explorer.isVideoFolder && fn.system.videoAutoDetect"
                    class="grid gap-3.5 transition-all duration-75"
                    :style="{
                      gridTemplateColumns: `repeat(auto-fill, minmax(${Math.max(200, Math.round(fn.explorer.gridSize * 1.85))}px, 1fr))`
                    }"
                  >
                    <div
                      v-for="file in fn.explorer.filteredFiles"
                      :key="file.path"
                      class="group relative flex flex-col rounded-2xl overflow-hidden border transition-all duration-150 cursor-pointer select-none shadow-2xs hover:shadow-xs"
                      :class="[
                        fn.explorer.selectedItemPaths.has(file.path)
                          ? 'border-primary bg-[var(--nature-accent-wash)]'
                          : 'bg-white/70 dark:bg-[var(--nature-surface)] border-slate-200/80 dark:border-[color:var(--nature-line)] hover:border-[var(--theme-primary-30)]'
                      ]"
                      @click="handleItemClick($event, file.path)"
                      @dblclick="handleOpenFile(file)"
                      @contextmenu.prevent="handleContextMenu($event, file)"
                    >
                      <!-- 16:9 宽屏视频封面 -->
                      <div class="w-full aspect-video relative bg-slate-900 flex items-center justify-center overflow-hidden">
                        <img
                          v-if="file.thumbnail_url"
                          :src="file.thumbnail_url"
                          :key="file.path + (file.thumbnail_file || '')"
                          :alt="file.name"
                          class="w-full h-full object-cover object-center transition-transform duration-200 group-hover:scale-102 block"
                          loading="lazy"
                        />
                        <div v-else class="flex flex-col items-center justify-center text-slate-500">
                          <template v-if="isVideoFile(file.name, file.mime_type) && file.thumbnail_file !== 'none'">
                            <Film :size="28" class="opacity-60 mb-1" />
                            <span v-if="file.thumbnail_file === 'FAILED'" class="text-[10px] text-slate-500">{{ t("threePanel.frameFailed") }}</span>
                            <span v-else class="text-[10px]">{{ t("threePanel.framePending") }}</span>
                          </template>
                          <template v-else>
                            <i :class="[getFileTypeInfo(file.name, file.mime_type).icon, getFileTypeInfo(file.name, file.mime_type).color, 'text-2xl mb-1']"></i>
                            <span class="text-[10px] uppercase font-mono text-slate-400">{{ file.name.split('.').pop() || 'FILE' }}</span>
                          </template>
                        </div>

                        <!-- 悬浮播放按钮微层 -->
                        <div
                          class="absolute inset-0 bg-black/35 opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center"
                          @click.stop="handleOpenFile(file)"
                        >
                          <div class="w-10 h-10 rounded-full bg-primary/90 text-white flex items-center justify-center shadow-lg transition-transform transform group-hover:scale-105">
                            <Play :size="16" class="fill-current ml-0.5" />
                          </div>
                        </div>

                        <!-- 右下角时长/大小胶囊 -->
                        <div class="absolute bottom-1.5 right-1.5 bg-black/75 backdrop-blur-xs text-white text-[10px] font-mono px-1.5 py-0.5 rounded flex items-center space-x-1">
                          <Play :size="8" class="fill-current opacity-80" />
                          <span>{{ formatBytes(file.size) }}</span>
                        </div>
                      </div>

                      <!-- 底部文字信息区 -->
                      <div class="p-2.5 flex flex-col justify-between flex-1">
                        <div
                          class="text-[14px] font-semibold text-slate-800 dark:text-slate-100 line-clamp-2 break-all group-hover:text-primary transition-colors leading-snug"
                          :title="file.name"
                        >
                          {{ file.name }}
                        </div>
                        <div class="flex items-center justify-between text-[11px] text-slate-400 dark:text-slate-400 mt-2">
                          <span class="font-mono text-[11px]">{{ formatDate(file.modified_at) }}</span>
                          <span class="font-mono text-[11px] uppercase font-semibold text-slate-400/80">{{ file.name.split('.').pop() }}</span>
                        </div>
                      </div>
                    </div>
                  </div>

                  <!-- 模式 2: 普通文件大网格卡片 -->
                  <div
                    v-else
                    class="grid gap-3.5 transition-all duration-75"
                    :style="{
                      gridTemplateColumns: `repeat(auto-fill, minmax(${Math.round(fn.explorer.gridSize * 0.92)}px, ${Math.round(fn.explorer.gridSize * 1.06)}px))`
                    }"
                  >
                    <NatureFileCard
                      v-for="file in fn.explorer.filteredFiles"
                      :key="file.path"
                      :file="file"
                      :card-size="fn.explorer.gridSize"
                      :is-selected="fn.explorer.selectedItemPaths.has(file.path)"
                      @open="handleOpenFile"
                      @select="(file) => fn.explorer.selectSingle(file.path)"
                      @toggle-select="fn.explorer.toggleSelect"
                      @contextmenu="handleContextMenu"
                      @match-poster="(file) => posterPickerModal?.open(file)"
                    />
                  </div>
                </div>
              </div>

              <!-- B. 经典传统列表视图 -->
              <div v-else class="space-y-4">
                <NatureFileTable
                  :folders="fn.explorer.filteredSubdirectories"
                  :files="fn.explorer.filteredFiles"
                  :selected-paths="fn.explorer.selectedItemPaths"
                  @open="handleOpenFile"
                  @select="(file) => fn.explorer.selectSingle(file.path)"
                  @toggle-select="fn.explorer.toggleSelect"
                  @select-all="fn.explorer.selectAll"
                  @clear-selection="fn.explorer.clearSelection"
                  @contextmenu="handleContextMenu"
                  @open-folder="handleOpenFolder"
                  @select-folder="fn.explorer.selectSingle"
                  @folder-contextmenu="handleFolderContextMenu"
                />
              </div>

              <!-- 底部流式分页加载状态条 (支持触底自动加载与点击加载；CoverFlow 全屏沉底模式下由画廊内部接管) -->
              <div
                v-if="!(isAlbumModeActive && (currentAlbumLayout === 'coverflow' || currentAlbumLayout === 'map')) && ((fn.explorer as any).isLoadingMore || (fn.explorer as any).hasMoreFiles)"
                class="py-5 flex items-center justify-center select-none"
              >
                <div
                  v-if="(fn.explorer as any).isLoadingMore"
                  class="flex items-center space-x-2 px-4 py-1.5 rounded-full bg-white/80 dark:bg-slate-800/80 border border-slate-200/70 dark:border-slate-700/70 text-xs text-slate-500 dark:text-slate-400 shadow-2xs"
                >
                  <Loader2 :size="13" class="animate-spin text-primary" />
                  <span>{{ t('album.loadingMore') }} ({{ fn.explorer.filteredFiles.length }} / {{ fn.explorer.totalFiles }})</span>
                </div>
                <button
                  v-else
                  class="px-4 py-1.5 rounded-full bg-white/75 dark:bg-slate-800/75 hover:bg-primary/10 hover:text-primary hover:border-primary/40 border border-slate-200/70 dark:border-slate-700/70 text-xs text-slate-500 dark:text-slate-400 transition-all cursor-pointer shadow-2xs"
                  @click="handleLoadMoreManual"
                >
                  {{ t("album.loadMore") }} ({{ fn.explorer.filteredFiles.length }} / {{ fn.explorer.totalFiles }})
                </button>
              </div>
            </div>

            <!-- 全局拖拽文件投放高亮提示遮罩 -->
            <div
              v-if="isWindowDragOver"
              class="absolute inset-2 bg-primary/10 dark:bg-primary-950/40 border-2 border-dashed border-primary rounded-3xl z-30 flex flex-col items-center justify-center pointer-events-none backdrop-blur-2xs"
            >
              <UploadCloud :size="48" class="text-primary animate-bounce mb-2" />
              <span class="text-sm font-medium text-primary dark:text-primary-200">
                {{ t("transfer.dropHint") }}
              </span>
            </div>
          </div>
        </div>
      </main>
    </div>

    <!-- 全局底部静默状态栏（承载所有后台线程 / 内容数据库长期任务） -->
    <NatureStatusBar :fn="fn" />

    <!-- 底部专属草木绿音频播放器 -->
    <NatureAudioPlayerBar :fn="fn" />

    <!-- 鼠标拉框多选高亮矩形 (Fixed 视口绝对覆盖，对标 Windows Explorer / macOS Finder) -->
    <div
      v-if="isSelecting"
      class="pointer-events-none fixed z-50 rounded-sm border border-primary/80 bg-primary/20 backdrop-blur-[0.5px] shadow-sm transition-none"
      :style="boxStyle"
    />

    <!-- 3. 左下角全局后台任务进度 Bar -->
    <NatureFloatingTaskBar :fn="fn" />

    <!-- 4. 右下角传输任务进度浮窗 -->
    <NatureTransferQueue :fn="fn" />

    <!-- 5. 右键上下文菜单 (动态类型插槽) -->
    <NatureFileContextMenu
      ref="contextMenu"
      @open="handleOpenFile"
      @send="handleSendFile"
      @download="handleDownloadFile"
      @delete="handleDeleteFile"
      @view-details="(file) => fn.audio.openDetails(file)"
      @play-next="handlePlayNext"
      @enqueue="handleEnqueue"
      @match-lyrics="(file) => fn.audio.loadLyricsForTrack(file)"
      @match-poster="(file) => posterPickerModal?.open(file)"
      @view-movie-details="(file) => fn.explorer.openMovieDetailDrawer(file)"
    />

    <!-- 5.5 文件夹右键上下文菜单 (支持手动设为相册/音乐目录或排除) -->
    <ContextMenu ref="folderContextMenuRef" :model="folderContextMenuItems" class="text-xs select-none" />

    <!-- 6. 音乐专属右侧详情抽屉 -->
    <NatureMusicDetailsDrawer :fn="fn" />

    <!-- 6.5 电影影视专属右侧详情抽屉 -->
    <NatureMovieDetailDrawer
      :fn="fn"
      @match-poster="(file) => posterPickerModal?.open(file)"
    />

    <!-- 7. 全窗沉浸式黑胶歌词播放器 -->
    <NatureFullScreenPlayer :fn="fn" />

    <!-- 7. 模态对话框群 -->
    <NatureMediaPreviewModal ref="mediaPreviewModal" :fn="fn" />
    <NatureTransferModal ref="transferModal" :fn="fn" />
    <NatureSettingsDialog ref="settingsDialog" :fn="fn" @open-mount-manager="(mount) => mountManageModal?.open(mount)" />
    <NatureShareManageModal ref="shareManageModal" :fn="fn" />
    <NatureMountManageModal ref="mountManageModal" :fn="fn" />
    <NaturePosterPickerModal ref="posterPickerModal" :fn="fn" />

    <!-- 7. 极简快传模态弹窗 (400x600 嵌入主界面) -->
    <Dialog
      v-model:visible="showQuickTransferModal"
      modal
      :closable="false"
      :showHeader="false"
      class="quick-transfer-modal"
      :style="{ width: 'min(460px, calc(100vw - 32px))', background: 'transparent', border: 'none', boxShadow: 'none' }"
    >
      <NatureMiniTransferWindow
        ref="miniTransferRef"
        :fn="fn"
        :is-modal="true"
        :initial-paths="draggedTransferPaths"
        :is-external-dragging="isWindowDragOver"
        @close="handleCloseQuickTransfer"
      />
    </Dialog>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted } from "vue";
import {
  FileText,
  FolderOpen,
  UploadCloud,
  Loader2,
  Upload,
  Music,
  CheckCircle2,
  RotateCw,
  ZoomIn,
  ZoomOut,
  Heart,
  Play,
  Image,
  FolderMinus,
  FolderPlus,
  Ban,
  Film,
  Search,
  Info,
  AlertCircle,
} from "lucide-vue-next";
import Button from "primevue/button";
import Dialog from "primevue/dialog";
import Slider from "primevue/slider";
import Select from "primevue/select";
import ContextMenu from "primevue/contextmenu";
import Checkbox from "primevue/checkbox";
import { useToast } from "primevue/usetoast";

import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { DeviceModel, FileItemModel, FavoriteTrackItem, AlbumLayoutMode, SubdirectoryModel } from "../../../../core/types";
import { isAudioFile, isVideoFile, getFileTypeInfo } from "../../../../core/utils/mime";
import { formatBytes, formatDate } from "../../../../core/utils/format";
import { isZoomWheel, isModKey } from "../../../../core/utils/platform";
import { useSelectionBox } from "../composables/useSelectionBox";
import { useNatureI18n } from "../i18n";

import NatureTitleBar from "../components/NatureTitleBar.vue";
import NatureFloatingTaskBar from "../components/NatureFloatingTaskBar.vue";
import NatureStatusBar from "../components/NatureStatusBar.vue";
import NatureAudioPlayerBar from "../components/NatureAudioPlayerBar.vue";
import NatureMusicCard from "../components/NatureMusicCard.vue";
import NatureAlbumGalleryView from "../components/NatureAlbumGalleryView.vue";
import NatureMusicDetailsDrawer from "../components/NatureMusicDetailsDrawer.vue";
import NatureFullScreenPlayer from "../components/NatureFullScreenPlayer.vue";
import NatureDevicesPanel from "../components/NatureDevicesPanel.vue";
import NatureExplorerHeader from "../components/NatureExplorerHeader.vue";
import NatureLocalShareManagementView from "../components/NatureLocalShareManagementView.vue";
import NaturePeerProfileView from "../components/NaturePeerProfileView.vue";
import NatureFolderIcon from "../icons/NatureFolderIcon.vue";
import NatureFolderCard from "../components/NatureFolderCard.vue";
import NatureFileCard from "../components/NatureFileCard.vue";
import NatureFileTable from "../components/NatureFileTable.vue";
import NatureFileContextMenu from "../components/NatureFileContextMenu.vue";
import NatureMediaPreviewModal from "../components/NatureMediaPreviewModal.vue";
import NatureTransferModal from "../components/NatureTransferModal.vue";
import NatureTransferQueue from "../components/NatureTransferQueue.vue";
import NatureSettingsDialog from "../components/NatureSettingsDialog.vue";
import NatureShareManageModal from "../components/NatureShareManageModal.vue";
import NatureKnowledgeBaseView from "../components/NatureKnowledgeBaseView.vue";
import NatureMountManageModal from "../components/NatureMountManageModal.vue";
import NaturePosterPickerModal from "../components/NaturePosterPickerModal.vue";
import NatureMovieDetailDrawer from "../components/NatureMovieDetailDrawer.vue";
import NatureMiniTransferWindow from "../components/NatureMiniTransferWindow.vue";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const { t } = useNatureI18n();

const toast = useToast();

const contextMenu = ref();
const folderContextMenuRef = ref();
const folderContextMenuItems = ref<any[]>([]);
const mediaPreviewModal = ref();
const albumStackBursts = ref<boolean>(true);
const transferModal = ref();
const settingsDialog = ref();
const shareManageModal = ref();
const mountManageModal = ref();
function onOpenReauthModal(mount: any) {
  mountManageModal.value?.openReauthModal?.(mount);
}
const posterPickerModal = ref();
const showQuickTransferModal = ref(false);
const miniTransferRef = ref();
const draggedTransferPaths = ref<string[]>([]);

function handleCloseQuickTransfer() {
  showQuickTransferModal.value = false;
  draggedTransferPaths.value = [];
}

watch(showQuickTransferModal, (visible) => {
  if (!visible) {
    draggedTransferPaths.value = [];
  }
});

async function handleGlobalFilesDrop(paths: string[]) {
  if (!paths || paths.length === 0) return;

  // 1. 如果已开启投送文件弹窗，直接追加到待投送列表
  if (showQuickTransferModal.value) {
    if (miniTransferRef.value?.addPaths) {
      miniTransferRef.value.addPaths(paths);
    } else {
      draggedTransferPaths.value = [...draggedTransferPaths.value, ...paths];
    }
    return;
  }

  // 2. 如果当前处于【本机文件接收与共享管理看板】视图，尝试作为添加共享文件夹
  if (props.fn.devices.selectedDevice.is_local && !props.fn.explorer.currentPath) {
    let added = 0;
    for (const p of paths) {
      if (p) {
        const ok = await props.fn.explorer.addShare(p, props.fn.devices.selectedDevice);
        if (ok) added++;
      }
    }
    if (added > 0) {
      props.fn.devices.localDevice.shared_count = props.fn.explorer.shares.length;
      toast.add({
        severity: "success",
        summary: t("threePanel.addedFoldersToast", { count: added }),
        life: 2500,
      });
      return;
    }
  }

  // 3. 其它场景：自动呼出“投送文件”弹窗，并将拖入项加入
  draggedTransferPaths.value = [...paths];
  showQuickTransferModal.value = true;
}

const isWindowDragOver = ref(false);
const mainWorkspaceRef = ref<HTMLElement | null>(null);
const showZoomIndicator = ref(false);
let zoomTimer: number | null = null;

// 相册模式状态与 5 种排版切换控制
const isAlbumModeActive = computed<boolean>(() => {
  const exp = props.fn.explorer as any;
  const sys = props.fn.system as any;
  const autoDetect = sys.albumAutoDetect !== undefined ? sys.albumAutoDetect : true;
  return !!exp.isAlbumFolder && autoDetect;
});

const albumLayoutOptions = computed<{ label: string; value: AlbumLayoutMode }[]>(() => [
  { label: t("album.layoutGrid"), value: "grid" },
  { label: t("album.layoutMasonry"), value: "masonry" },
  { label: t("album.layoutCoverflow"), value: "coverflow" },
  { label: t("album.layoutTimeline"), value: "timeline" },
  { label: t("album.layoutMap"), value: "map" },
  { label: t("album.layoutNormal"), value: "normal" },
]);

const fallbackAlbumLayout = ref<AlbumLayoutMode>("grid");
const currentAlbumLayout = computed<AlbumLayoutMode>(() => {
  const exp = props.fn.explorer as any;
  return exp.albumLayoutMode || fallbackAlbumLayout.value;
});

function setAlbumLayout(mode: AlbumLayoutMode) {
  fallbackAlbumLayout.value = mode;
  const exp = props.fn.explorer as any;
  if (typeof exp.setAlbumLayoutMode === "function") {
    exp.setAlbumLayoutMode(mode);
  } else if (exp.albumLayoutMode !== undefined) {
    exp.albumLayoutMode = mode;
  }
}

const fallbackAlbumSize = ref<number>(156);
const albumGridSizeValue = computed<number>(() => {
  const exp = props.fn.explorer as any;
  return typeof exp.albumGridSize === "number" ? exp.albumGridSize : fallbackAlbumSize.value;
});

const albumZoomPercent = computed<number>(() => {
  return Math.round((albumGridSizeValue.value / 156) * 100);
});

function applyAlbumGridSize(val: number) {
  const clamped = Math.min(260, Math.max(88, Math.round(val)));
  fallbackAlbumSize.value = clamped;
  const exp = props.fn.explorer as any;
  if (typeof exp.setAlbumGridSize === "function") {
    exp.setAlbumGridSize(clamped);
  }
  if (typeof exp.albumGridSize === "number") {
    exp.albumGridSize = clamped;
  }
}

function stepAlbumZoom(delta: number) {
  const cur = albumGridSizeValue.value;
  const next = cur + delta;
  if ((cur < 156 && next >= 156) || (cur > 156 && next <= 156) || Math.abs(next - 156) <= 8) {
    applyAlbumGridSize(156);
  } else {
    applyAlbumGridSize(next);
  }
  triggerZoomIndicator();
}

const albumGridSizeProxy = computed<number>({
  get: () => albumGridSizeValue.value,
  set: (val: number) => {
    applyAlbumGridSize(val);
    triggerZoomIndicator();
  },
});

// 相册视图下是否展开显示上方的子文件夹列表（支持用户在 Menu 栏上一键收起/展开，记忆偏好）
const showAlbumFolders = ref<boolean>(
  (() => {
    try {
      const saved = localStorage.getItem("lanmesh_show_album_folders");
      return saved !== null ? saved === "true" : true;
    } catch (_) {
      return true;
    }
  })()
);

function toggleAlbumFolders() {
  showAlbumFolders.value = !showAlbumFolders.value;
  try {
    localStorage.setItem("lanmesh_show_album_folders", String(showAlbumFolders.value));
  } catch (_) {}
}

const albumScrollRef = ref<HTMLElement | null>(null);
const albumScrollTop = ref<number>(0);
const albumViewportHeight = ref<number>(800);
let albumScrollRafId: number | null = null;

function handleAlbumScroll(e: Event) {
  const el = (e.target as HTMLElement) || albumScrollRef.value;
  if (!el) return;
  if (albumScrollRafId !== null) return;
  albumScrollRafId = window.requestAnimationFrame(() => {
    albumScrollRafId = null;
    albumScrollTop.value = el.scrollTop;
    albumViewportHeight.value = el.clientHeight || 800;

    const exp = props.fn.explorer as any;
    if (exp.hasMoreFiles && !exp.isLoadingMore) {
      const remainingBottom = el.scrollHeight - (el.scrollTop + el.clientHeight);
      if (remainingBottom < Math.max(900, el.clientHeight * 1.5)) {
        exp.loadMoreFiles?.(props.fn.devices.selectedDevice);
      }
    }
  });
}

// 电影画廊视图下是否展开显示上方的子文件夹列表（支持在 Header 上一键收起/展开，记忆偏好）
const showMovieFolders = ref<boolean>(
  (() => {
    try {
      const saved = localStorage.getItem("lanmesh_show_movie_folders");
      return saved !== null ? saved === "true" : true;
    } catch (_) {
      return true;
    }
  })()
);

function toggleMovieFolders() {
  showMovieFolders.value = !showMovieFolders.value;
  try {
    localStorage.setItem("lanmesh_show_movie_folders", String(showMovieFolders.value));
  } catch (_) {}
}

const movieScrollRef = ref<HTMLElement | null>(null);
const movieScrollTop = ref<number>(0);
const movieViewportHeight = ref<number>(800);
let movieScrollRafId: number | null = null;

function handleMovieScroll(e: Event) {
  const el = (e.target as HTMLElement) || movieScrollRef.value;
  if (!el) return;
  if (movieScrollRafId !== null) return;
  movieScrollRafId = window.requestAnimationFrame(() => {
    movieScrollRafId = null;
    movieScrollTop.value = el.scrollTop;
    movieViewportHeight.value = el.clientHeight || 800;

    const exp = props.fn.explorer as any;
    if (exp.hasMoreFiles && !exp.isLoadingMore) {
      const remainingBottom = el.scrollHeight - (el.scrollTop + el.clientHeight);
      if (remainingBottom < Math.max(900, el.clientHeight * 1.5)) {
        exp.loadMoreFiles?.(props.fn.devices.selectedDevice);
      }
    }
  });
}

async function handleMarkCurrentDirNotMedia(mediaType: "music" | "album" | "video") {
  const dirPath = props.fn.explorer.currentPath;
  if (!dirPath) return;
  const exp = props.fn.explorer as any;
  await exp.markDirectoryNotMedia?.(
    mediaType,
    dirPath,
    exp.activeMount ? undefined : props.fn.devices.selectedDevice,
    exp.activeMount || undefined
  );
  const typeText = mediaType === "album" ? t("threePanel.notAlbum") : mediaType === "video" ? t("threePanel.notVideo") : t("threePanel.notMusic");
  toast.add({
    severity: "info",
    summary: t("threePanel.markedAsType", { type: typeText }),
    detail: t("threePanel.restoredNormalView"),
    life: 3000,
  });
}

async function handleToggleCurrentMovieMode(isMovie: boolean) {
  const dirPath = props.fn.explorer.currentPath;
  if (!dirPath) return;
  const exp = props.fn.explorer as any;
  const target = exp.discoveredVideoDirs?.find((d: any) => d.dir_path === dirPath) || {
    id: `video::${dirPath}`,
    dir_path: dirPath,
    dir_name: dirPath.split(/[/\\]/).pop() || dirPath,
    media_type: "video",
    is_local: !exp.activeMount && props.fn.devices.selectedDevice.is_local,
    device_id: props.fn.devices.selectedDevice.id,
    device_name: props.fn.devices.selectedDevice.name,
    item_count: props.fn.explorer.filteredFiles.length,
    is_movie: isMovie,
    updated_at: Date.now(),
  };
  await exp.markDirectoryAsMovie?.(target, isMovie);
  toast.add({
    severity: isMovie ? "success" : "info",
    summary: isMovie ? t("threePanel.movieModeEnabled") : t("threePanel.normalVideoModeEnabled"),
    detail: dirPath,
    life: 2500,
  });
}

async function handleBatchAutoSearchPosters() {
  const exp = props.fn.explorer as any;
  const count = await exp.batchAutoPostersForCurrentDir?.();
  if (count && count > 0) {
    toast.add({
      severity: "info",
      summary: t("threePanel.addedToBgScrape"),
      detail: t("threePanel.scrapingCountDetail", { count }),
      life: 3000,
    });
  } else {
    toast.add({
      severity: "success",
      summary: t("threePanel.allMatchedTitle"),
      detail: t("threePanel.allMatchedDetail"),
      life: 2500,
    });
  }
}

const handleItemClick = (e: MouseEvent, path: string) => {
  if (isModKey(e)) {
    props.fn.explorer.toggleSelect(path);
  } else {
    props.fn.explorer.selectSingle(path);
  }
};

async function handleDownloadFolder(folder: SubdirectoryModel, dev: DeviceModel) {
  toast.add({
    severity: "info",
    summary: t("threePanel.startDownloadFolder"),
    detail: t("threePanel.downloadingFolderDetail", { name: folder.name }),
    life: 3000,
  });
  try {
    const res = await props.fn.transfers.pullFolder({
      remoteIp: dev.ip,
      remotePort: dev.port,
      candidateIps: (dev as any).candidate_ips,
      remoteFolderPath: folder.path,
      folderName: folder.name,
      peerName: dev.remark || dev.name,
    });
    if (res?.success && res?.data) {
      toast.add({
        severity: "success",
        summary: t("threePanel.folderDownloadDone"),
        detail: t("threePanel.folderDownloadDoneDetail", { name: res.data.folder_name, path: res.data.saved_to, count: res.data.total_files }),
        life: 4500,
      });
    } else {
      toast.add({
        severity: "error",
        summary: t("threePanel.folderDownloadFailed"),
        detail: res?.message || t("threePanel.checkPeerOnline"),
        life: 4500,
      });
    }
  } catch (err: any) {
    toast.add({
      severity: "error",
      summary: t("threePanel.folderDownloadFailed"),
      detail: err?.response?.data?.message || err?.message || t("threePanel.checkPeerOnline"),
      life: 4500,
    });
  }
}

function handleFolderContextMenu(ev: MouseEvent, folder: SubdirectoryModel) {
  if (!props.fn.explorer.selectedItemPaths.has(folder.path)) {
    props.fn.explorer.selectSingle(folder.path);
  }
  const exp = props.fn.explorer as any;
  const dev = props.fn.devices.selectedDevice;
  const items: any[] = [
    {
      label: t("threePanel.openFolder"),
      icon: "pi pi-folder-open",
      command: () => handleOpenFolder(folder.path),
    },
  ];

  if (dev && !dev.is_local && !exp.activeMount) {
    items.push({
      label: t("contextMenu.download"),
      icon: "pi pi-download",
      command: () => void handleDownloadFolder(folder, dev),
    });
  }

  if (dev?.is_local && !exp.activeMount) {
    const managed = exp.getPathManagedStatus?.(folder.path);
    items.push({ separator: true });
    if (!managed || managed.status === "unindexed") {
      items.push(
        {
          label: t("localSpace.addToIndexedMenu"),
          icon: "pi pi-database",
          command: async () => {
            const ok = await exp.addIndexedDir?.(folder.path, dev);
            if (ok) {
              toast.add({
                severity: "success",
                summary: t("localSpace.addedIndexedToast"),
                detail: folder.name,
                life: 2500,
              });
            } else {
              toast.add({
                severity: "warn",
                summary: t("shareManage.addFailed"),
                detail: exp.lastActionError || folder.name,
                life: 4500,
              });
            }
          },
        },
        {
          label: t("localSpace.setAsLanShareMenu"),
          icon: "pi pi-share-alt",
          command: async () => {
            const ok = await exp.addShare?.(folder.path, dev, true);
            if (ok) {
              toast.add({
                severity: "success",
                summary: t("localSpace.addedSharedToast"),
                detail: folder.name,
                life: 2500,
              });
            } else {
              toast.add({
                severity: "warn",
                summary: t("shareManage.addFailed"),
                detail: exp.lastActionError || folder.name,
                life: 4500,
              });
            }
          },
        }
      );
    } else if (managed.status === "local_indexed" && managed.isExactRoot) {
      items.push(
        {
          label: t("localSpace.setAsLanShareMenu"),
          icon: "pi pi-share-alt",
          command: async () => {
            const ok = await exp.updateShareVisibility?.(folder.path, true, dev);
            if (ok) {
              toast.add({
                severity: "success",
                summary: t("localSpace.switchedToSharedToast"),
                detail: folder.name,
                life: 2500,
              });
            }
          },
        },
        {
          label: t("localSpace.removeFromIndexedMenu"),
          icon: "pi pi-trash",
          command: async () => {
            const ok = await exp.removeShare?.(folder.path, dev, false);
            if (ok) {
              toast.add({
                severity: "info",
                summary: t("localSpace.removedIndexedToast"),
                detail: folder.name,
                life: 2500,
              });
            }
          },
        }
      );
    } else if (!managed.isExactRoot) {
      items.push({
        label:
          managed.status === "shared"
            ? t("localSpace.alreadySharedByParent")
            : t("localSpace.alreadyIndexedByParent"),
        icon: "pi pi-check-circle",
        disabled: true,
      });
    }
  }

  items.push(
    { separator: true },
    {
      label: t("threePanel.setAsAlbumDir"),
      icon: "pi pi-images",
      command: async () => {
        await exp.restoreOrForceMediaDir?.("album", folder.path, dev);
        toast.add({
          severity: "success",
          summary: t("threePanel.setAsAlbumSuccess"),
          detail: t("threePanel.setAsAlbumDetail", { name: folder.name }),
          life: 2500,
        });
      },
    },
    {
      label: t("threePanel.setAsMusicDir"),
      icon: "pi pi-volume-up",
      command: async () => {
        await exp.restoreOrForceMediaDir?.("music", folder.path, dev);
        toast.add({
          severity: "success",
          summary: t("threePanel.setAsMusicSuccess"),
          detail: t("threePanel.setAsMusicDetail", { name: folder.name }),
          life: 2500,
        });
      },
    },
    { separator: true },
    {
      label: t("threePanel.notAlbum"),
      icon: "pi pi-ban",
      command: async () => {
        await exp.markDirectoryNotMedia?.("album", folder.path, dev);
        toast.add({
          severity: "info",
          summary: t("threePanel.markedAsType", { type: t("threePanel.notAlbum") }),
          detail: t("threePanel.markedNotAlbumDetail", { name: folder.name }),
          life: 2500,
        });
      },
    },
    {
      label: t("threePanel.notMusic"),
      icon: "pi pi-ban",
      command: async () => {
        await exp.markDirectoryNotMedia?.("music", folder.path, dev);
        toast.add({
          severity: "info",
          summary: t("threePanel.markedAsType", { type: t("threePanel.notMusic") }),
          detail: t("threePanel.markedNotMusicDetail", { name: folder.name }),
          life: 2500,
        });
      },
    }
  );
  folderContextMenuItems.value = items;
  folderContextMenuRef.value?.show(ev);
}

// 音乐页独立缩放状态（兼容 HMR 热更新期间旧 Store 单例尚未挂载 musicGridSize 的情况）
const fallbackMusicSize = ref<number>(
  (() => {
    try {
      const saved = Number(localStorage.getItem("lanmesh_music_grid_size"));
      if (!isNaN(saved) && saved >= 76 && saved <= 220) return saved;
    } catch (_) {}
    return 112;
  })()
);

const musicGridSizeValue = computed<number>(() => {
  const storeVal = props.fn.explorer.musicGridSize;
  return typeof storeVal === "number" ? storeVal : fallbackMusicSize.value;
});

const musicZoomPercent = computed<number>(() => {
  return Math.round((musicGridSizeValue.value / 112) * 100);
});

function applyMusicGridSize(val: number) {
  const clamped = Math.min(220, Math.max(76, Math.round(val)));
  fallbackMusicSize.value = clamped;
  if (typeof props.fn.explorer.setMusicGridSize === "function") {
    props.fn.explorer.setMusicGridSize(clamped);
  }
  if (typeof props.fn.explorer.musicGridSize === "number") {
    props.fn.explorer.musicGridSize = clamped;
  }
  try {
    localStorage.setItem("lanmesh_music_grid_size", String(clamped));
  } catch (_) {}
}

function stepMusicZoom(delta: number) {
  const cur = musicGridSizeValue.value;
  const next = cur + delta;
  if ((cur < 112 && next >= 112) || (cur > 112 && next <= 112) || Math.abs(next - 112) <= 6) {
    applyMusicGridSize(112);
  } else {
    applyMusicGridSize(next);
  }
  triggerZoomIndicator();
}

const musicGridSizeProxy = computed<number>({
  get: () => musicGridSizeValue.value,
  set: (val: number) => {
    applyMusicGridSize(val);
    triggerZoomIndicator();
  },
});

const activeMediaView = computed(() => {
  const exp = props.fn.explorer as any;
  return exp.activeMediaView || "none";
});

const favoriteTracksList = computed<FavoriteTrackItem[]>(() => {
  const audio = props.fn.audio as any;
  return Array.isArray(audio.favoriteTracks) ? audio.favoriteTracks : [];
});

function isFileFavorited(file: FileItemModel): boolean {
  const audio = props.fn.audio as any;
  if (typeof audio.isTrackFavorited === "function") {
    return audio.isTrackFavorited(file, props.fn.devices.selectedDevice);
  }
  return false;
}

function handleToggleFileFavorite(file: FileItemModel) {
  const audio = props.fn.audio as any;
  if (typeof audio.toggleFavorite === "function") {
    audio.toggleFavorite(file, props.fn.devices.selectedDevice);
  }
}

function favToFileModel(fav: FavoriteTrackItem): FileItemModel {
  const audio = props.fn.audio as any;
  if (typeof audio.favoriteItemToFileModel === "function") {
    return audio.favoriteItemToFileModel(fav);
  }
  return {
    id: fav.id,
    name: fav.file_name,
    path: fav.file_path,
    size: fav.file_size,
    mime_type: fav.mime_type,
    hash: fav.file_hash,
    modified_at: fav.created_at,
    thumbnail_url: fav.thumbnail_url,
    associated_lrc: fav.associated_lrc,
    has_lyrics: !!fav.associated_lrc,
    music_meta: {
      title: fav.title,
      artist: fav.artist,
      album: fav.album,
      duration: fav.duration,
      format: fav.format,
      bitrate: fav.bitrate,
      has_lyrics: !!fav.associated_lrc,
      associated_lrc: fav.associated_lrc,
    },
  };
}

function handlePlayFavItem(fav: FavoriteTrackItem) {
  const audio = props.fn.audio as any;
  if (typeof audio.playFavoriteTrack === "function") {
    audio.playFavoriteTrack(fav);
  }
}

function handlePlayAllFavorites() {
  const audio = props.fn.audio as any;
  if (typeof audio.playAllFavorites === "function") {
    audio.playAllFavorites();
  }
}

function handleRemoveFavItem(fav: FavoriteTrackItem) {
  const audio = props.fn.audio as any;
  const fileModel = favToFileModel(fav);
  if (typeof audio.toggleFavorite === "function") {
    audio.toggleFavorite(fileModel, audio.resolveDeviceForFavorite?.(fav));
  }
}

function getFavDeviceBadge(fav: FavoriteTrackItem): string {
  if (fav.is_local) return t("device.localShort");
  const mac = (fav.device_mac || "").trim().toUpperCase();
  const matched = props.fn.devices.allDevices.find(
    (d) => (mac && (d.mac_address || "").trim().toUpperCase() === mac) || d.id === fav.device_id
  );
  if (matched) {
    return matched.remark || matched.name || fav.device_name;
  }
  return fav.device_name || t("threePanel.remoteNodeFallback");
}

function triggerZoomIndicator() {
  showZoomIndicator.value = true;
  if (zoomTimer) {
    clearTimeout(zoomTimer);
  }
  zoomTimer = window.setTimeout(() => {
    showZoomIndicator.value = false;
    zoomTimer = null;
  }, 900);
}

function handleMainWheel(e: WheelEvent) {
  if (isZoomWheel(e)) {
    // 拦截 WebView 整页缩放行为，转化为目录网格缩放（Windows: Ctrl+滚轮，macOS: ⌘+滚轮 / 触控板捏合）
    e.preventDefault();
    if (props.fn.explorer.isMusicFolder && props.fn.system.musicAutoDetect) {
      if (e.deltaY < 0) {
        stepMusicZoom(8);
      } else if (e.deltaY > 0) {
        stepMusicZoom(-8);
      }
      return;
    }
    if (isAlbumModeActive.value && currentAlbumLayout.value !== "normal" && currentAlbumLayout.value !== "coverflow" && currentAlbumLayout.value !== "map") {
      if (e.deltaY < 0) {
        stepAlbumZoom(12);
      } else if (e.deltaY > 0) {
        stepAlbumZoom(-12);
      }
      return;
    }
    if (e.deltaY < 0) {
      props.fn.explorer.zoomIn();
    } else if (e.deltaY > 0) {
      props.fn.explorer.zoomOut();
    }
  }
}

const directoryScrollRef = ref<HTMLElement | null>(null);

const { isSelecting, boxStyle } = useSelectionBox({
  containerRef: directoryScrollRef,
  getSelectedPaths: () => props.fn.explorer.selectedItemPaths,
  onSelectionChange: (paths) => {
    props.fn.explorer.selectedItemPaths.clear();
    for (const p of paths) {
      props.fn.explorer.selectedItemPaths.add(p);
    }
  },
  clearSelection: () => props.fn.explorer.clearSelection(),
});
const directoryScrollTop = ref<number>(0);
const directoryViewportHeight = ref<number>(800);
let scrollRafId: number | null = null;

function handleDirectoryScroll(e: Event) {
  const el = (e.target as HTMLElement) || directoryScrollRef.value;
  if (!el) return;
  if (scrollRafId !== null) return;
  scrollRafId = window.requestAnimationFrame(() => {
    scrollRafId = null;
    directoryScrollTop.value = el.scrollTop;
    directoryViewportHeight.value = el.clientHeight || 800;

    // 距离底部不足 1.5 屏高度时，静默预加载下一页
    const exp = props.fn.explorer as any;
    if (exp.hasMoreFiles && !exp.isLoadingMore) {
      const remainingBottom = el.scrollHeight - (el.scrollTop + el.clientHeight);
      if (remainingBottom < Math.max(900, el.clientHeight * 1.5)) {
        exp.loadMoreFiles?.(props.fn.devices.selectedDevice);
      }
    }
  });
}

function handleLoadMoreManual() {
  const exp = props.fn.explorer as any;
  exp.loadMoreFiles?.(props.fn.devices.selectedDevice);
}

watch(
  () => [props.fn.devices.selectedDevice, props.fn.explorer.currentPath],
  () => {
    props.fn.kb.closeHall();
  }
);

watch(
  () => props.fn.explorer.currentPath,
  () => {
    directoryScrollTop.value = 0;
    albumScrollTop.value = 0;
    if (directoryScrollRef.value) {
      directoryScrollRef.value.scrollTop = 0;
      directoryViewportHeight.value = directoryScrollRef.value.clientHeight || 800;
    }
    if (albumScrollRef.value) {
      albumScrollRef.value.scrollTop = 0;
      albumViewportHeight.value = albumScrollRef.value.clientHeight || 800;
    }
    movieScrollTop.value = 0;
    if (movieScrollRef.value) {
      movieScrollRef.value.scrollTop = 0;
      movieViewportHeight.value = movieScrollRef.value.clientHeight || 800;
    }
  }
);

// 无论滚轮还是键盘快捷键触发缩放，统一由 Store 状态变化驱动提示浮标
watch(
  () => [props.fn.explorer.gridSize, props.fn.explorer.musicGridSize, (props.fn.explorer as any).albumGridSize],
  () => triggerZoomIndicator()
);

// 监听电影封面自动化批量任务完成状态，静默刷新当前视图以展示最新海报
watch(
  () => props.fn.tasks?.activeTask?.status,
  (newStatus, oldStatus) => {
    if (
      props.fn.tasks?.activeTask?.task_id === "movie_enrich_batch" &&
      newStatus === "completed" &&
      oldStatus !== "completed"
    ) {
      props.fn.explorer.refreshSilently?.(props.fn.devices.selectedDevice);
    }
  }
);

let unlistenMainDragDrop: (() => void | Promise<void>) | null = null;

onMounted(async () => {
  const el = mainWorkspaceRef.value;
  if (el) {
    // 绑定 passive: false 确保 preventDefault 能够阻断 WebView 默认缩放
    el.addEventListener("wheel", handleMainWheel, { passive: false });
  }
  if (directoryScrollRef.value) {
    directoryViewportHeight.value = directoryScrollRef.value.clientHeight || 800;
  }

  // 接管主窗口原生文件拖拽事件 (Tauri v2 Drag & Drop)
  try {
    const { getCurrentWebview } = await import("@tauri-apps/api/webview");
    unlistenMainDragDrop = await getCurrentWebview().onDragDropEvent((event) => {
      // 添加/测试人脸弹窗打开时，禁用全局“投送文件”拖拽拦截，将拖入的照片直接交给当前人脸弹窗处理
      if (props.fn.ai.isFaceDropActive) {
        isWindowDragOver.value = false;
        if (event.payload.type === "drop") {
          const droppedPaths = event.payload.paths;
          if (droppedPaths && droppedPaths.length > 0) {
            props.fn.ai.handleFaceDrop(droppedPaths);
          }
        }
        return;
      }

      if (event.payload.type === "enter" || event.payload.type === "over") {
        isWindowDragOver.value = true;
      } else if (event.payload.type === "leave") {
        isWindowDragOver.value = false;
      } else if (event.payload.type === "drop") {
        isWindowDragOver.value = false;
        const droppedPaths = event.payload.paths;
        if (droppedPaths && droppedPaths.length > 0) {
          handleGlobalFilesDrop(droppedPaths);
        }
      }
    });
  } catch (err) {
    console.warn("Main window onDragDropEvent register failed:", err);
  }
});

onUnmounted(() => {
  if (unlistenMainDragDrop) {
    unlistenMainDragDrop();
    unlistenMainDragDrop = null;
  }
  const el = mainWorkspaceRef.value;
  if (el) {
    el.removeEventListener("wheel", handleMainWheel);
  }
  if (zoomTimer) {
    clearTimeout(zoomTimer);
  }
  if (scrollRafId !== null) {
    window.cancelAnimationFrame(scrollRafId);
    scrollRafId = null;
  }
  if (albumScrollRafId !== null) {
    window.cancelAnimationFrame(albumScrollRafId);
    albumScrollRafId = null;
  }
  if (movieScrollRafId !== null) {
    window.cancelAnimationFrame(movieScrollRafId);
    movieScrollRafId = null;
  }
});

const handleOpenFolder = (path: string) => {
  props.fn.kb.closeHall();
  if (props.fn.explorer.activeMount) {
    props.fn.explorer.browseMount(props.fn.explorer.activeMount, path);
    return;
  }
  props.fn.explorer.browse(props.fn.devices.selectedDevice, path);
};

const handleOpenFile = (file: FileItemModel, contextFiles?: FileItemModel[]) => {
  if (isAudioFile(file.name, file.mime_type)) {
    const allCandidates = (contextFiles || (props.fn.explorer.filteredFiles.length > 0 ? props.fn.explorer.filteredFiles : props.fn.explorer.files)) || [];
    const audioCandidates = allCandidates.filter((f: any) => isAudioFile(f.name, f.mime_type));
    props.fn.audio.playFile(file, audioCandidates, props.fn.devices.selectedDevice);
    return;
  }
  mediaPreviewModal.value?.open(file, contextFiles);
};

const handleMusicCardClick = (file: FileItemModel) => {
  if (props.fn.system.musicClickAction === "details") {
    props.fn.audio.openDetails(file);
  } else {
    handleOpenFile(file);
  }
};

const handlePlayNext = (file: FileItemModel) => {
  props.fn.audio.insertNext(file, props.fn.devices.selectedDevice);
  toast.add({
    severity: "success",
    summary: t("threePanel.playNextToast"),
    detail: file.name,
    life: 2000,
  });
};

const handleEnqueue = (file: FileItemModel) => {
  props.fn.audio.enqueue(file, props.fn.devices.selectedDevice);
  toast.add({
    severity: "info",
    summary: t("threePanel.addedToQueueToast"),
    detail: file.name,
    life: 2000,
  });
};

const handleContextMenu = (ev: MouseEvent, file: FileItemModel, burstGroupFiles?: FileItemModel[]) => {
  if (!props.fn.explorer.selectedItemPaths.has(file.path)) {
    props.fn.explorer.selectSingle(file.path);
  }
  contextMenu.value?.show(ev, file, burstGroupFiles);
};

const handleSendFile = (_file: FileItemModel) => {
  showQuickTransferModal.value = true;
};

const handleDownloadFile = (file: FileItemModel) => {
  const downloadUrl = props.fn.explorer.getFileStreamUrl(file.path, props.fn.devices.selectedDevice);
  window.open(downloadUrl, "_blank");
};

const handleDeleteFile = async (file: FileItemModel) => {
  const ok = await props.fn.explorer.deleteFile(file.path, props.fn.devices.selectedDevice);
  if (ok) {
    toast.add({
      severity: "info",
      summary: t("threePanel.fileDeletedToast"),
      detail: file.name,
      life: 2500,
    });
  } else {
    toast.add({
      severity: "error",
      summary: t("threePanel.deleteFailedToast"),
      detail: t("threePanel.deleteRejectedDetail"),
      life: 3000,
    });
  }
};

const handleWindowDrop = (e: DragEvent) => {
  isWindowDragOver.value = false;
  if (e.dataTransfer?.files && e.dataTransfer.files.length > 0) {
    const paths: string[] = [];
    for (let i = 0; i < e.dataTransfer.files.length; i++) {
      const p = (e.dataTransfer.files[i] as any).path;
      if (p) paths.push(p);
    }
    if (paths.length > 0) {
      handleGlobalFilesDrop(paths);
    }
  }
};
</script>

<style src="../workspace.css"></style>
