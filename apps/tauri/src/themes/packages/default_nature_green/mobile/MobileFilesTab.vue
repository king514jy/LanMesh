<template>
  <div class="flex flex-col h-full bg-[var(--nature-shell)]">
    <!-- 顶部栏：根目录显示来源切换；进入目录后显示 Vant 4 原生 NavBar 返回栏 -->
    <van-nav-bar
      v-if="fn.explorer.currentPath || fn.explorer.activeMount"
      class="sticky top-0 z-20 shrink-0"
      :title="currentFolderTitle"
      left-text="返回"
      left-arrow
      :border="true"
      @click-left="goBack"
    >
      <template #right>
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="w-8 h-8 rounded-full flex items-center justify-center text-slate-600 dark:text-slate-300 active:bg-[var(--nature-hover)]"
            :title="isWaterfall ? '切换为列表' : '切换为 2 列瀑布流'"
            @click="toggleViewStyle"
          >
            <ListIcon v-if="isWaterfall" :size="16" />
            <LayoutGrid v-else :size="16" />
          </button>
          <button
            type="button"
            class="w-8 h-8 rounded-full flex items-center justify-center text-slate-600 dark:text-slate-300 active:bg-[var(--nature-hover)]"
            title="回到根目录"
            @click="goRoot"
          >
            <Home :size="16" />
          </button>
        </div>
      </template>
    </van-nav-bar>

    <div
      v-else
      class="sticky top-0 z-20 flex items-center justify-between gap-2 px-3.5 h-12 bg-[var(--nature-surface)] shadow-[0_1px_0_var(--nature-line)]"
    >
      <button
        type="button"
        class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full bg-[var(--nature-surface-muted)] text-xs font-semibold text-slate-800 dark:text-slate-100 max-w-[60%] active:opacity-75"
        @click="sourcePickerOpen = true"
      >
        <HardDrive v-if="!fn.explorer.activeMount && fn.devices.selectedDevice.is_local" :size="13" class="text-primary shrink-0" />
        <Cloud v-else-if="fn.explorer.activeMount" :size="13" class="text-primary shrink-0" />
        <Monitor v-else :size="13" class="text-primary shrink-0" />
        <span class="truncate">{{ currentSourceLabel }}</span>
        <ChevronDown :size="13" class="text-slate-400 shrink-0" />
      </button>

      <div class="flex items-center gap-1">
        <button
          type="button"
          class="w-8 h-8 rounded-full flex items-center justify-center text-slate-600 dark:text-slate-300 active:bg-[var(--nature-hover)]"
          :title="isWaterfall ? '切换为列表' : '切换为 2 列瀑布流'"
          @click="toggleViewStyle"
        >
          <ListIcon v-if="isWaterfall" :size="16" />
          <LayoutGrid v-else :size="16" />
        </button>

        <button
          type="button"
          class="w-8 h-8 rounded-full flex items-center justify-center text-slate-600 dark:text-slate-300 active:bg-[var(--nature-hover)]"
          title="切换深浅模式"
          @click="themeManager.toggleDarkMode()"
        >
          <Sun v-if="themeManager.isDarkMode" :size="16" />
          <Moon v-else :size="16" />
        </button>

        <button
          type="button"
          class="w-8 h-8 rounded-full flex items-center justify-center text-slate-600 dark:text-slate-300 active:bg-[var(--nature-hover)]"
          title="切换电脑版"
          @click="switchToDesktopView"
        >
          <MonitorSmartphone :size="16" />
        </button>
      </div>
    </div>

    <!-- 搜索框 + 类型快捷筛选胶囊 -->
    <div class="shrink-0 bg-[var(--nature-surface)] pb-2.5 shadow-[0_1px_0_var(--nature-line)]">
      <van-search
        v-model="searchKeyword"
        placeholder="搜索当前目录文件名..."
        shape="round"
        background="transparent"
        :clearable="true"
        class="!py-1.5"
      />
      <div class="flex items-center gap-2 px-3.5 overflow-x-auto no-scrollbar">
        <button
          v-for="pill in filterPills"
          :key="pill.key"
          type="button"
          class="px-3.5 py-1 rounded-full text-xs font-medium shrink-0 transition-colors"
          :class="typeFilter === pill.key
            ? 'bg-[var(--nature-accent-wash)] text-primary font-semibold'
            : 'bg-[var(--nature-surface-muted)] text-slate-600 dark:text-slate-300'"
          @click="selectTypeFilter(pill.key)"
        >
          {{ pill.label }}
        </button>
      </div>
    </div>

    <!-- 面包屑导航（进入子目录后显示，支持点击任意上级目录跳转） -->
    <div
      v-if="fn.explorer.currentPath"
      class="shrink-0 flex items-center gap-1.5 px-3.5 py-2.5 bg-[var(--nature-surface-muted)] overflow-x-auto no-scrollbar text-xs"
    >
      <button
        type="button"
        class="shrink-0 text-primary font-medium active:opacity-70 py-0.5"
        @click="goRoot"
      >
        根目录
      </button>
      <template v-for="(crumb, idx) in fn.explorer.breadcrumbs" :key="crumb.path">
        <ChevronRight :size="13" class="text-slate-400 shrink-0" />
        <button
          type="button"
          class="shrink-0 max-w-[140px] truncate py-0.5"
          :class="idx === fn.explorer.breadcrumbs.length - 1
            ? 'font-semibold text-slate-800 dark:text-slate-100'
            : 'text-slate-500 dark:text-slate-400 active:opacity-70'"
          @click="enterFolder(crumb.path)"
        >
          {{ crumb.name }}
        </button>
      </template>
    </div>

    <!-- 主内容滚动区（下拉刷新） -->
    <div class="flex-1 overflow-y-auto pb-24">
      <van-pull-refresh v-model="pullRefreshing" @refresh="onPullRefresh">
        <!-- 情况 1：根目录（共享目录 + 本地索引目录 + 本机磁盘） -->
        <div v-if="!fn.explorer.currentPath && !fn.explorer.activeMount" class="py-3 space-y-4">
          <div
            v-if="fn.explorer.isLoading && rootShares.length === 0 && localDrives.length === 0"
            class="py-12 flex justify-center"
          >
            <van-loading size="22px" vertical>正在加载存储目录...</van-loading>
          </div>

          <template v-else>
            <!-- 1. 共享目录 -->
            <div v-if="rootShares.length > 0" class="space-y-1.5">
              <div class="px-4 text-[11px] font-semibold text-slate-400">共享目录</div>
              <van-cell-group inset>
                <van-cell
                  v-for="share in rootShares"
                  :key="share.path"
                  center
                  is-link
                  clickable
                  @click="enterFolder(share.path)"
                >
                  <template #icon>
                    <div class="w-10 h-10 flex items-center justify-center mr-2.5 shrink-0">
                      <NatureFolderIcon :size="34" />
                    </div>
                  </template>
                  <template #title>
                    <div class="text-sm font-semibold text-slate-800 dark:text-slate-100 truncate">
                      {{ share.alias || share.name || share.path }}
                    </div>
                  </template>
                  <template #label>
                    <div class="flex items-center gap-1.5 mt-0.5">
                      <van-tag :type="share.is_writable ? 'success' : 'default'" plain size="medium">
                        {{ share.is_writable ? '可读写' : '只读' }}
                      </van-tag>
                      <span class="text-[11px] text-slate-400 truncate">{{ share.path }}</span>
                    </div>
                  </template>
                </van-cell>
              </van-cell-group>
            </div>

            <!-- 2. 本地索引目录（仅本机展示） -->
            <div v-if="isLocalSelected && localIndexedDirs.length > 0" class="space-y-1.5">
              <div class="px-4 text-[11px] font-semibold text-slate-400">本地索引目录</div>
              <van-cell-group inset>
                <van-cell
                  v-for="dir in localIndexedDirs"
                  :key="dir.path"
                  center
                  is-link
                  clickable
                  @click="enterFolder(dir.path)"
                >
                  <template #icon>
                    <div class="w-9 h-9 rounded-xl bg-sky-500/12 text-sky-500 flex items-center justify-center mr-3 shrink-0">
                      <FolderSearch :size="18" />
                    </div>
                  </template>
                  <template #title>
                    <div class="text-sm font-semibold text-slate-800 dark:text-slate-100 truncate">
                      {{ dir.alias || dir.name || dir.path }}
                    </div>
                  </template>
                  <template #label>
                    <span class="text-[11px] text-slate-400 truncate">{{ dir.path }}</span>
                  </template>
                </van-cell>
              </van-cell-group>
            </div>

            <!-- 3. 本机磁盘盘符（仅本机展示） -->
            <div v-if="isLocalSelected && localDrives.length > 0" class="space-y-1.5">
              <div class="px-4 text-[11px] font-semibold text-slate-400">本机磁盘</div>
              <van-cell-group inset>
                <van-cell
                  v-for="drive in localDrives"
                  :key="drive.path"
                  center
                  is-link
                  clickable
                  @click="enterFolder(drive.path)"
                >
                  <template #icon>
                    <div class="w-9 h-9 rounded-xl bg-[var(--nature-accent-wash)] text-primary flex items-center justify-center mr-3 shrink-0">
                      <HardDrive :size="18" />
                    </div>
                  </template>
                  <template #title>
                    <div class="text-sm font-semibold text-slate-800 dark:text-slate-100 truncate">
                      {{ drive.name || drive.path }}
                    </div>
                  </template>
                  <template #value>
                    <span class="text-xs text-slate-400">可用 {{ formatBytes(drive.available_bytes) }}</span>
                  </template>
                </van-cell>
              </van-cell-group>
            </div>

            <van-empty
              v-if="rootShares.length === 0 && (!isLocalSelected || (localIndexedDirs.length === 0 && localDrives.length === 0))"
              description="暂无可用共享目录或磁盘"
            />
          </template>
        </div>

        <!-- 情况 2：目录内子文件夹 + 文件 -->
        <div v-else class="py-3 space-y-3">
          <div
            v-if="fn.explorer.isLoading && filteredFolders.length === 0 && filteredDisplayFiles.length === 0"
            class="py-12 flex justify-center"
          >
            <van-loading size="22px" vertical>正在加载目录...</van-loading>
          </div>

          <template v-else>
            <!-- 子文件夹列表 -->
            <van-cell-group v-if="filteredFolders.length > 0 && typeFilter === 'all'" inset>
              <van-cell
                v-for="dir in filteredFolders"
                :key="dir.path"
                center
                is-link
                clickable
                @click="enterFolder(dir.path)"
              >
                <template #icon>
                  <div class="w-10 h-10 flex items-center justify-center mr-2.5 shrink-0">
                    <NatureFolderIcon :size="34" :is-empty="dir.item_count === 0" />
                  </div>
                </template>
                <template #title>
                  <div class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate">
                    {{ dir.name }}
                  </div>
                </template>
                <template #value>
                  <span class="text-[11px] text-slate-400">{{ dir.item_count }} 项</span>
                </template>
              </van-cell>
            </van-cell-group>

            <!-- 空目录提示 -->
            <van-empty
              v-if="filteredFolders.length === 0 && filteredDisplayFiles.length === 0"
              description="当前条件下暂无文件"
            />

            <!-- 2 列原比例瀑布流模式（图片筛选或手动切换瀑布流） -->
            <div v-else-if="isWaterfall && waterfallFiles.length > 0" class="flex items-start gap-2.5 px-3.5">
              <div
                v-for="(col, colIdx) in waterfallColumns"
                :key="colIdx"
                class="flex-1 min-w-0 flex flex-col gap-2.5"
              >
                <div
                  v-for="file in col"
                  :key="file.id || file.path"
                  class="rounded-xl overflow-hidden bg-[var(--nature-surface)] shadow-sm"
                  @click="handleFileTap(file)"
                >
                  <div class="relative bg-[var(--nature-surface-muted)]">
                    <template v-if="getCardThumbUrl(file)">
                      <van-image
                        :src="getCardThumbUrl(file)"
                        fit="cover"
                        class="w-full block"
                        :style="{ aspectRatio: getWaterfallAspectRatioCss(file) }"
                        @error="markThumbFailed(file)"
                      />
                      <div
                        v-if="isVideoFile(file)"
                        class="pointer-events-none absolute inset-0 flex items-center justify-center"
                      >
                        <div class="w-9 h-9 rounded-full bg-black/50 text-white backdrop-blur-xs flex items-center justify-center border border-white/20">
                          <Play :size="16" class="ml-0.5 fill-white" />
                        </div>
                      </div>
                    </template>
                    <div
                      v-else
                      class="w-full aspect-square flex flex-col items-center justify-center p-3"
                    >
                      <MobileFileIcon :file="file" :size="44" />
                    </div>

                    <button
                      type="button"
                      class="absolute top-1.5 right-1.5 w-6 h-6 rounded-full bg-black/45 text-white flex items-center justify-center backdrop-blur-xs"
                      @click.stop="openFileActions(file)"
                    >
                      <MoreHorizontal :size="13" />
                    </button>
                  </div>
                  <div class="px-2.5 py-2">
                    <div class="text-[11px] font-medium text-slate-800 dark:text-slate-100 truncate">
                      {{ file.name }}
                    </div>
                    <div class="text-[10px] text-slate-400 mt-0.5">
                      {{ formatBytes(file.size) }}
                    </div>
                  </div>
                </div>
              </div>
            </div>

            <!-- 标准列表模式 -->
            <van-cell-group v-else-if="filteredDisplayFiles.length > 0" inset>
              <van-cell
                v-for="file in filteredDisplayFiles"
                :key="file.id || file.path"
                center
                clickable
                @click="handleFileTap(file)"
              >
                <template #icon>
                  <div class="relative w-10 h-10 rounded-lg overflow-hidden flex items-center justify-center mr-3 shrink-0">
                    <template v-if="getCardThumbUrl(file)">
                      <van-image
                        :src="getCardThumbUrl(file)"
                        fit="cover"
                        class="w-10 h-10 bg-[var(--nature-surface-muted)]"
                        @error="markThumbFailed(file)"
                      />
                      <div
                        v-if="isVideoFile(file)"
                        class="pointer-events-none absolute inset-0 flex items-center justify-center bg-black/20"
                      >
                        <Play :size="14" class="text-white fill-white" />
                      </div>
                    </template>
                    <MobileFileIcon v-else :file="file" :size="34" />
                  </div>
                </template>
                <template #title>
                  <div class="text-xs font-medium text-slate-800 dark:text-slate-100 truncate">
                    {{ file.name }}
                  </div>
                </template>
                <template #label>
                  <span class="text-[11px] text-slate-400">{{ formatBytes(file.size) }}</span>
                </template>
                <template #right-icon>
                  <button
                    type="button"
                    class="w-8 h-8 rounded-full flex items-center justify-center text-slate-400 active:bg-[var(--nature-hover)] shrink-0"
                    @click.stop="openFileActions(file)"
                  >
                    <MoreHorizontal :size="16" />
                  </button>
                </template>
              </van-cell>
            </van-cell-group>

            <!-- 加载更多 -->
            <div v-if="fn.explorer.hasMoreFiles" class="pt-2 flex justify-center">
              <van-button
                size="small"
                round
                plain
                type="primary"
                :loading="fn.explorer.isLoadingMore"
                @click="fn.explorer.loadMoreFiles()"
              >
                加载更多文件
              </van-button>
            </div>
          </template>
        </div>
      </van-pull-refresh>
    </div>

    <!-- 右下角悬浮上传按钮 -->
    <van-floating-bubble
      axis="xy"
      magnetic="x"
      :gap="18"
      :offset="bubbleOffset"
      @click="uploadSheetOpen = true"
    >
      <Plus :size="22" class="text-white" />
    </van-floating-bubble>

    <!-- 1. 顶部来源切换弹窗 -->
    <van-popup v-model:show="sourcePickerOpen" position="bottom" round safe-area-inset-bottom>
      <div class="py-4 space-y-3 max-h-[70vh] overflow-y-auto bg-[var(--nature-shell)]">
        <div class="px-4 text-sm font-bold text-slate-800 dark:text-slate-100">切换浏览来源</div>

        <div class="space-y-1.5">
          <div class="px-4 text-[11px] font-semibold text-slate-400">局域网设备</div>
          <van-cell-group inset>
            <van-cell
              v-for="dev in fn.devices.allDevices"
              :key="dev.id"
              center
              clickable
              @click="chooseDevice(dev)"
            >
              <template #icon>
                <HardDrive
                  v-if="dev.is_local"
                  :size="16"
                  class="mr-2.5 shrink-0"
                  :class="!fn.explorer.activeMount && fn.devices.selectedDevice.id === dev.id ? 'text-primary' : 'text-slate-400'"
                />
                <Monitor
                  v-else
                  :size="16"
                  class="mr-2.5 shrink-0"
                  :class="!fn.explorer.activeMount && fn.devices.selectedDevice.id === dev.id ? 'text-primary' : 'text-slate-400'"
                />
              </template>
              <template #title>
                <span
                  class="text-xs font-semibold"
                  :class="!fn.explorer.activeMount && fn.devices.selectedDevice.id === dev.id ? 'text-primary' : 'text-slate-800 dark:text-slate-100'"
                >
                  {{ dev.remark || dev.name }}
                </span>
              </template>
              <template #value>
                <van-tag
                  :type="dev.is_local ? 'primary' : dev.is_online ? 'success' : 'default'"
                  plain
                >
                  {{ dev.is_local ? '本机' : dev.is_online ? '在线' : '离线' }}
                </van-tag>
              </template>
            </van-cell>
          </van-cell-group>
        </div>

        <div v-if="fn.mounts.mounts.length > 0" class="space-y-1.5">
          <div class="px-4 text-[11px] font-semibold text-slate-400">已挂载存储（只读浏览）</div>
          <van-cell-group inset>
            <van-cell
              v-for="m in fn.mounts.mounts"
              :key="m.mount_id"
              center
              clickable
              @click="chooseMount(m)"
            >
              <template #icon>
                <Cloud
                  :size="16"
                  class="mr-2.5 shrink-0"
                  :class="fn.explorer.activeMount?.mount_id === m.mount_id ? 'text-primary' : 'text-slate-400'"
                />
              </template>
              <template #title>
                <span
                  class="text-xs font-semibold"
                  :class="fn.explorer.activeMount?.mount_id === m.mount_id ? 'text-primary' : 'text-slate-800 dark:text-slate-100'"
                >
                  {{ m.name }}
                </span>
              </template>
              <template #value>
                <van-tag plain type="default">{{ m.protocol.toUpperCase() }}</van-tag>
              </template>
            </van-cell>
          </van-cell-group>
        </div>
      </div>
    </van-popup>

    <!-- 2. 文件操作 ActionSheet -->
    <van-action-sheet
      v-model:show="fileActionSheetOpen"
      :actions="fileActions"
      cancel-text="取消"
      close-on-click-action
      @select="onSelectFileAction"
    />

    <!-- 3. 悬浮上传选择 ActionSheet -->
    <van-action-sheet
      v-model:show="uploadSheetOpen"
      :actions="uploadActions"
      cancel-text="取消"
      close-on-click-action
      @select="onSelectUploadAction"
    />

    <!-- 4. Vant 4 原生全屏大图预览 + 右上角圆形关闭按钮 + 底部「下载原图」按钮 -->
    <van-image-preview
      v-model:show="imagePreviewOpen"
      :images="previewImageUrls"
      :start-position="imagePreviewIndex"
      @change="onImagePreviewChange"
    >
      <template #cover>
        <div
          class="fixed top-4 right-4 z-10 pointer-events-none"
          style="padding-top: env(safe-area-inset-top);"
        >
          <button
            type="button"
            class="pointer-events-auto w-9 h-9 rounded-full bg-black/55 text-white backdrop-blur-md border border-white/15 flex items-center justify-center active:opacity-75"
            aria-label="关闭预览"
            @click="imagePreviewOpen = false"
          >
            <X :size="18" />
          </button>
        </div>
        <div
          class="fixed bottom-6 left-0 right-0 flex items-center justify-center gap-3 pointer-events-none"
          style="padding-bottom: env(safe-area-inset-bottom);"
        >
          <button
            type="button"
            class="pointer-events-auto inline-flex items-center gap-1.5 px-4 py-2 rounded-full bg-black/65 text-white text-xs font-medium backdrop-blur-md border border-white/15 active:opacity-80"
            @click="downloadCurrentPreviewImage"
          >
            <Download :size="14" />
            <span>下载原图</span>
          </button>
        </div>
      </template>
    </van-image-preview>

    <!-- 5. 视频轻量播放弹窗 -->
    <van-popup
      v-model:show="videoPreviewOpen"
      position="center"
      round
      class="w-[94vw] max-w-lg overflow-hidden !bg-black"
      @closed="videoPreviewUrl = ''"
    >
      <div class="flex flex-col bg-black text-white">
        <div class="flex items-center justify-between px-3.5 py-2.5 border-b border-white/10">
          <span class="text-xs font-medium truncate pr-3">{{ videoPreviewFile?.name }}</span>
          <button type="button" class="text-xs text-white/75 shrink-0" @click="videoPreviewOpen = false">
            关闭
          </button>
        </div>
        <video
          v-if="videoPreviewUrl"
          :src="videoPreviewUrl"
          controls
          playsinline
          autoplay
          class="w-full max-h-[65vh] bg-black"
          @error="videoPlayError = true"
        ></video>
        <div v-if="videoPlayError" class="p-3 bg-amber-500/15 text-amber-200 text-xs flex items-center justify-between gap-2">
          <span>当前浏览器不支持此视频编码，建议下载到本地播放器打开</span>
          <button
            type="button"
            class="px-2.5 py-1 rounded bg-primary text-white text-[11px] shrink-0"
            @click="videoPreviewFile && downloadFile(videoPreviewFile)"
          >
            下载视频
          </button>
        </div>
      </div>
    </van-popup>

    <!-- 6. 文本轻量阅读弹窗 -->
    <van-popup
      v-model:show="textPreviewOpen"
      position="bottom"
      round
      class="h-[80vh]"
    >
      <div class="flex flex-col h-full bg-[var(--nature-surface)]">
        <div class="flex items-center justify-between px-4 py-3 shadow-[0_1px_0_var(--nature-line)]">
          <span class="text-xs font-bold text-slate-800 dark:text-slate-100 truncate pr-3">
            {{ textPreviewFile?.name }}
          </span>
          <button type="button" class="text-xs text-primary font-medium shrink-0" @click="textPreviewOpen = false">
            关闭
          </button>
        </div>
        <pre class="flex-1 overflow-auto p-4 text-xs font-mono text-slate-700 dark:text-slate-200 whitespace-pre-wrap break-words leading-relaxed select-text">{{ textPreviewContent }}</pre>
      </div>
    </van-popup>
    <!-- 7. Office / PDF 文档全屏在线预览 -->
    <MobileDocPreviewPopup
      v-model:show="docPreviewOpen"
      :file="docPreviewFile"
      :stream-url="docPreviewUrl"
      @download="docPreviewFile && downloadFile(docPreviewFile)"
    />
  </div>
</template>

<script setup lang="ts">
import { ref, reactive, computed, onMounted, onBeforeUnmount, watch, defineAsyncComponent } from "vue";
import axios from "axios";
import {
  NavBar as VanNavBar,
  Search as VanSearch,
  PullRefresh as VanPullRefresh,
  CellGroup as VanCellGroup,
  Cell as VanCell,
  Tag as VanTag,
  Empty as VanEmpty,
  Loading as VanLoading,
  Image as VanImage,
  ImagePreview as VanImagePreview,
  Popup as VanPopup,
  ActionSheet as VanActionSheet,
  FloatingBubble as VanFloatingBubble,
  Button as VanButton,
  showToast,
  showDialog,
} from "vant";
import {
  HardDrive,
  Cloud,
  Monitor,
  ChevronDown,
  ChevronRight,
  Home,
  LayoutGrid,
  List as ListIcon,
  Sun,
  Moon,
  MonitorSmartphone,
  FolderSearch,
  MoreHorizontal,
  Plus,
  Download,
  Play,
  X,
} from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { DeviceModel, FileItemModel } from "../../../../core/types";
import { ApiService } from "../../../../core/services/api";
import { formatBytes } from "../../../../core/utils/format";
import { useThemeManager } from "../../../theme_manager";
import NatureFolderIcon from "../icons/NatureFolderIcon.vue";
import MobileFileIcon from "./MobileFileIcon.vue";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const MobileDocPreviewPopup = defineAsyncComponent(() => import("./MobileDocPreviewPopup.vue"));

const emit = defineEmits<{
  (e: "pickUpload", mode: "media" | "any"): void;
  (e: "playAudio", file: FileItemModel): void;
}>();

const themeManager = useThemeManager();

const searchKeyword = ref("");
const typeFilter = ref<"all" | "image" | "video" | "audio">("all");
const viewStyle = ref<"list" | "waterfall">("list");
const pullRefreshing = ref(false);
const sourcePickerOpen = ref(false);

const uploadSheetOpen = ref(false);
const fileActionSheetOpen = ref(false);
const activeActionFile = ref<FileItemModel | null>(null);

const imagePreviewOpen = ref(false);
const imagePreviewIndex = ref(0);

const videoPreviewOpen = ref(false);
const videoPreviewFile = ref<FileItemModel | null>(null);
const videoPreviewUrl = ref("");
const videoPlayError = ref(false);

const textPreviewOpen = ref(false);
const textPreviewFile = ref<FileItemModel | null>(null);
const textPreviewContent = ref("");

const docPreviewOpen = ref(false);
const docPreviewFile = ref<FileItemModel | null>(null);
const docPreviewUrl = ref("");

const bubbleOffset = computed(() => {
  if (typeof window === "undefined") return { x: 300, y: 500 };
  return {
    x: Math.max(16, window.innerWidth - 72),
    y: Math.max(120, window.innerHeight - 138),
  };
});

const filterPills: { key: "all" | "image" | "video" | "audio"; label: string }[] = [
  { key: "all", label: "全部" },
  { key: "image", label: "图片" },
  { key: "video", label: "视频" },
  { key: "audio", label: "音频" },
];

const isLocalSelected = computed(
  () => !props.fn.explorer.activeMount && props.fn.devices.selectedDevice.is_local
);

const rootShares = computed(() =>
  isLocalSelected.value ? props.fn.explorer.sharedDirs : props.fn.explorer.shares
);

const localIndexedDirs = computed(() => props.fn.explorer.localIndexedDirs || []);
const allowedMobileDrives = ref<string[]>([]);

function normDrivePath(p: string): string {
  return (p || "").trim().replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
}

const localDrives = computed(() => {
  const drives = props.fn.explorer.localDrives || [];
  if (allowedMobileDrives.value.length === 0) return [];
  const allowedSet = new Set(allowedMobileDrives.value.map(normDrivePath));
  return drives.filter((d) => allowedSet.has(normDrivePath(d.path)));
});

async function refreshAllowedDrives() {
  const cfg = await ApiService.fetchMobileAccessConfig();
  allowedMobileDrives.value = cfg.allowed_drives || [];
}

const currentFolderTitle = computed(() => {
  const crumbs = props.fn.explorer.breadcrumbs || [];
  if (crumbs.length > 0) {
    return crumbs[crumbs.length - 1].name;
  }
  if (props.fn.explorer.activeMount) {
    return props.fn.explorer.activeMount.name;
  }
  const p = props.fn.explorer.currentPath || "";
  const parts = p.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] || p || "目录";
});

let isHandlingPopState = false;
let isSyncingPreviewHistory = false;

const anyPreviewOpen = computed(
  () => imagePreviewOpen.value || videoPreviewOpen.value || textPreviewOpen.value || docPreviewOpen.value
);

watch(anyPreviewOpen, (open, prevOpen) => {
  if (typeof window === "undefined") return;
  if (isHandlingPopState) return;
  if (open && !prevOpen) {
    if (!window.history.state?.preview) {
      window.history.pushState(
        {
          lanmeshMobile: true,
          preview: true,
          path: props.fn.explorer.currentPath || "",
          mountId: props.fn.explorer.activeMount?.mount_id || null,
        },
        ""
      );
    }
  } else if (!open && prevOpen) {
    if (window.history.state?.preview) {
      isSyncingPreviewHistory = true;
      window.history.back();
    }
  }
});

async function onPopState(e: PopStateEvent) {
  if (isSyncingPreviewHistory) {
    isSyncingPreviewHistory = false;
    return;
  }
  isHandlingPopState = true;
  try {
    if (anyPreviewOpen.value) {
      imagePreviewOpen.value = false;
      videoPreviewOpen.value = false;
      textPreviewOpen.value = false;
      docPreviewOpen.value = false;
      return;
    }

    const st = e.state;
    if (st && st.lanmeshMobile && st.path) {
      await enterFolder(st.path, false);
    } else if (props.fn.explorer.currentPath) {
      props.fn.explorer.currentPath = "";
      await props.fn.explorer.loadShares(props.fn.devices.selectedDevice);
    }
  } finally {
    setTimeout(() => {
      isHandlingPopState = false;
    }, 0);
  }
}

onMounted(() => {
  void refreshAllowedDrives();
  window.addEventListener("popstate", onPopState);
});

onBeforeUnmount(() => {
  window.removeEventListener("popstate", onPopState);
});

const currentSourceLabel = computed(() => {
  if (props.fn.explorer.activeMount) {
    return props.fn.explorer.activeMount.name;
  }
  const dev = props.fn.devices.selectedDevice;
  return dev.is_local ? `本机 · ${dev.name}` : dev.remark || dev.name;
});

const isWaterfall = computed(() => viewStyle.value === "waterfall" || typeFilter.value === "image");

function isImageFile(file: FileItemModel): boolean {
  const mime = (file.mime_type || "").toLowerCase();
  if (mime.startsWith("image/")) return true;
  return /\.(jpg|jpeg|png|gif|webp|bmp|heic|avif|svg|ico|tif|tiff|psd|psb)$/i.test(file.name);
}

function isVideoFile(file: FileItemModel): boolean {
  const mime = (file.mime_type || "").toLowerCase();
  if (mime.startsWith("video/")) return true;
  return /\.(mp4|mov|webm|mkv|avi|m4v|flv)$/i.test(file.name);
}

function isAudioFile(file: FileItemModel): boolean {
  const mime = (file.mime_type || "").toLowerCase();
  if (mime.startsWith("audio/")) return true;
  return /\.(mp3|flac|wav|aac|m4a|ogg|opus)$/i.test(file.name);
}

function isTextFile(file: FileItemModel): boolean {
  const mime = (file.mime_type || "").toLowerCase();
  if (mime.startsWith("text/") || mime === "application/json") return true;
  return /\.(txt|md|json|yaml|yml|toml|log|csv|xml|ts|js|vue|rs|py|css|html)$/i.test(file.name);
}

function isDocumentFile(file: FileItemModel): boolean {
  const mime = (file.mime_type || "").toLowerCase();
  if (
    mime === "application/pdf" ||
    mime.includes("wordprocessingml") ||
    mime.includes("spreadsheetml") ||
    mime.includes("presentationml") ||
    mime === "application/msword" ||
    mime === "application/vnd.ms-excel" ||
    mime === "application/vnd.ms-powerpoint"
  ) {
    return true;
  }
  return /\.(pdf|docx|doc|xlsx|xls|pptx|ppt|ofd|rtf|odt|ods|odp|epub|eml|msg|zip|rar|7z|tar|gz)$/i.test(file.name);
}

function canPreviewFile(file: FileItemModel | null): boolean {
  if (!file) return false;
  return (
    isImageFile(file) ||
    isVideoFile(file) ||
    isAudioFile(file) ||
    isDocumentFile(file) ||
    isTextFile(file)
  );
}

const filteredFolders = computed(() => {
  const q = searchKeyword.value.trim().toLowerCase();
  const list = props.fn.explorer.subdirectories || [];
  if (!q) return list;
  return list.filter((d) => d.name.toLowerCase().includes(q));
});

const filteredDisplayFiles = computed(() => {
  const q = searchKeyword.value.trim().toLowerCase();
  return (props.fn.explorer.files || []).filter((f) => {
    if (q && !f.name.toLowerCase().includes(q)) return false;
    if (typeFilter.value === "image") return isImageFile(f);
    if (typeFilter.value === "video") return isVideoFile(f);
    if (typeFilter.value === "audio") return isAudioFile(f);
    return true;
  });
});

const waterfallFiles = computed(() => filteredDisplayFiles.value);

function getAspectRatioValue(file: FileItemModel): number {
  const w = file.image_width || file.photo_meta?.width;
  const h = file.image_height || file.photo_meta?.height;
  if (w && h && w > 0 && h > 0) {
    return Math.min(2.2, Math.max(0.45, w / h));
  }
  return 1;
}

function getWaterfallAspectRatioCss(file: FileItemModel): string {
  const w = file.image_width || file.photo_meta?.width;
  const h = file.image_height || file.photo_meta?.height;
  if (w && h && w > 0 && h > 0) {
    return `${w} / ${h}`;
  }
  return isVideoFile(file) ? "16 / 9" : "1 / 1";
}

const failedThumbs = reactive(new Set<string>());

function markThumbFailed(file: FileItemModel) {
  if (file.path) {
    failedThumbs.add(file.path);
  }
}

function getCardThumbUrl(file: FileItemModel): string {
  if (!file || failedThumbs.has(file.path)) return "";
  if (file.thumbnail_url) return file.thumbnail_url;
  const endpoint = props.fn.devices.selectedDevice.endpoint || ApiService.getBaseUrl();
  if (file.hash && !props.fn.explorer.activeMount && (isImageFile(file) || isVideoFile(file))) {
    return ApiService.getFileThumbnailUrl(file.hash, endpoint);
  }
  if (isImageFile(file)) {
    return props.fn.explorer.getFileStreamUrl(file, props.fn.devices.selectedDevice);
  }
  return "";
}

const waterfallColumns = computed<[FileItemModel[], FileItemModel[]]>(() => {
  const left: FileItemModel[] = [];
  const right: FileItemModel[] = [];
  let leftHeight = 0;
  let rightHeight = 0;

  for (const file of waterfallFiles.value) {
    const ratio = getAspectRatioValue(file);
    const estHeight = 1 / ratio;
    if (leftHeight <= rightHeight) {
      left.push(file);
      leftHeight += estHeight;
    } else {
      right.push(file);
      rightHeight += estHeight;
    }
  }
  return [left, right];
});

const previewImageFiles = computed(() =>
  filteredDisplayFiles.value.filter((f) => isImageFile(f))
);

const previewImageUrls = computed(() =>
  previewImageFiles.value.map((f) =>
    props.fn.explorer.getFileStreamUrl(f, props.fn.devices.selectedDevice)
  )
);

function selectTypeFilter(key: "all" | "image" | "video" | "audio") {
  typeFilter.value = key;
}

function toggleViewStyle() {
  viewStyle.value = isWaterfall.value ? "list" : "waterfall";
  if (viewStyle.value === "list" && typeFilter.value === "image") {
    typeFilter.value = "all";
  }
}

function switchToDesktopView() {
  const url = new URL(window.location.href);
  url.searchParams.set("view", "desktop");
  window.location.href = url.toString();
}

async function goRoot() {
  if (props.fn.explorer.activeMount) {
    await props.fn.explorer.browseMount(props.fn.explorer.activeMount, "/");
  } else {
    props.fn.explorer.currentPath = "";
    await props.fn.explorer.loadShares(props.fn.devices.selectedDevice);
  }
}

async function enterFolder(path: string, pushHistory = true) {
  await props.fn.explorer.browse(props.fn.devices.selectedDevice, path);
  if (pushHistory && !isHandlingPopState && typeof window !== "undefined") {
    window.history.pushState(
      {
        lanmeshMobile: true,
        path,
        mountId: props.fn.explorer.activeMount?.mount_id || null,
      },
      ""
    );
  }
}

function goBack() {
  if (typeof window !== "undefined" && window.history.state?.lanmeshMobile) {
    window.history.back();
    return;
  }
  if (props.fn.explorer.parentPath) {
    void enterFolder(props.fn.explorer.parentPath, false);
  } else {
    void goRoot();
  }
}

async function onPullRefresh() {
  try {
    if (props.fn.explorer.currentPath) {
      await props.fn.explorer.browse(props.fn.devices.selectedDevice, props.fn.explorer.currentPath);
    } else if (props.fn.explorer.activeMount) {
      await props.fn.explorer.browseMount(props.fn.explorer.activeMount, "/");
    } else {
      await Promise.allSettled([
        props.fn.explorer.loadShares(props.fn.devices.selectedDevice),
        isLocalSelected.value ? props.fn.explorer.loadLocalDrives(props.fn.devices.localDevice) : Promise.resolve(),
        refreshAllowedDrives(),
      ]);
    }
  } finally {
    pullRefreshing.value = false;
  }
}

async function chooseDevice(dev: DeviceModel) {
  sourcePickerOpen.value = false;
  await props.fn.selectDeviceAndBrowse(dev);
  if (dev.is_local) {
    void props.fn.explorer.loadLocalDrives(dev);
  }
}

async function chooseMount(mount: any) {
  sourcePickerOpen.value = false;
  await props.fn.selectMountAndBrowse(mount, "/");
}

function downloadFile(file: FileItemModel) {
  const streamUrl = props.fn.explorer.getFileStreamUrl(file, props.fn.devices.selectedDevice);
  const sep = streamUrl.includes("?") ? "&" : "?";
  const downloadUrl = `${streamUrl}${sep}inline=false&download=1`;
  const a = document.createElement("a");
  a.href = downloadUrl;
  a.download = file.name;
  a.rel = "noopener";
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  showToast(`开始下载：${file.name}`);
}

async function handleFileTap(file: FileItemModel, fromActionSheet = false) {
  if (isImageFile(file)) {
    const idx = previewImageFiles.value.findIndex((f) => f.path === file.path);
    imagePreviewIndex.value = idx >= 0 ? idx : 0;
    imagePreviewOpen.value = true;
    return;
  }

  if (isVideoFile(file)) {
    videoPlayError.value = false;
    videoPreviewFile.value = file;
    videoPreviewUrl.value = props.fn.explorer.getFileStreamUrl(file, props.fn.devices.selectedDevice);
    videoPreviewOpen.value = true;
    return;
  }

  if (isAudioFile(file)) {
    emit("playAudio", file);
    return;
  }

  if (isDocumentFile(file)) {
    docPreviewFile.value = file;
    docPreviewUrl.value = props.fn.explorer.getFileStreamUrl(file, props.fn.devices.selectedDevice);
    docPreviewOpen.value = true;
    return;
  }

  if (isTextFile(file)) {
    if (file.size > 2 * 1024 * 1024) {
      showToast("文本文件较大，请下载后查看");
      downloadFile(file);
      return;
    }
    try {
      const url = props.fn.explorer.getFileStreamUrl(file, props.fn.devices.selectedDevice);
      const res = await axios.get<string>(url, { responseType: "text", timeout: 8000 });
      textPreviewFile.value = file;
      textPreviewContent.value = typeof res.data === "string" ? res.data : JSON.stringify(res.data, null, 2);
      textPreviewOpen.value = true;
    } catch {
      showToast("读取失败，尝试直接下载");
      downloadFile(file);
    }
    return;
  }

  if (fromActionSheet) {
    showToast("该格式暂不支持在线预览，请下载查看");
    return;
  }
  openFileActions(file);
}

function onImagePreviewChange(index: number) {
  imagePreviewIndex.value = index;
}

function downloadCurrentPreviewImage() {
  const file = previewImageFiles.value[imagePreviewIndex.value];
  if (file) {
    downloadFile(file);
  }
}

const fileActions = computed(() => {
  const actions: { name: string; key: string }[] = [];
  if (canPreviewFile(activeActionFile.value)) {
    actions.push({ name: "在线预览", key: "preview" });
  }
  actions.push(
    { name: "下载到手机", key: "download" },
    { name: "复制局域网直链", key: "copy" },
    { name: "文件信息", key: "info" }
  );
  return actions;
});

const uploadActions = [
  { name: "从相册选择照片 / 视频", key: "media" },
  { name: "选择手机文件", key: "any" },
];

function openFileActions(file: FileItemModel) {
  activeActionFile.value = file;
  fileActionSheetOpen.value = true;
}

async function onSelectFileAction(action: { key: string }) {
  const file = activeActionFile.value;
  if (!file) return;

  if (action.key === "preview") {
    await handleFileTap(file, true);
  } else if (action.key === "download") {
    downloadFile(file);
  } else if (action.key === "copy") {
    const url = props.fn.explorer.getFileStreamUrl(file, props.fn.devices.selectedDevice);
    try {
      if (navigator.clipboard && window.isSecureContext) {
        await navigator.clipboard.writeText(url);
      } else {
        const ta = document.createElement("textarea");
        ta.value = url;
        ta.style.position = "fixed";
        ta.style.top = "-9999px";
        document.body.appendChild(ta);
        ta.select();
        document.execCommand("copy");
        document.body.removeChild(ta);
      }
      showToast("已复制直链");
    } catch {
      showToast("复制失败");
    }
  } else if (action.key === "info") {
    void showDialog({
      title: file.name,
      message: `大小：${formatBytes(file.size)}\n路径：${file.path}`,
      confirmButtonText: "知道了",
    });
  }
}

function onSelectUploadAction(action: { key: string }) {
  if (action.key === "media" || action.key === "any") {
    emit("pickUpload", action.key);
  }
}
</script>

<style scoped>
.no-scrollbar::-webkit-scrollbar {
  display: none;
}
.no-scrollbar {
  -ms-overflow-style: none;
  scrollbar-width: none;
}
</style>
