<template>
  <aside class="nature-sidebar relative flex min-h-0 shrink-0 select-none flex-col overflow-hidden">
    <!-- 顶部方案 A：双视图分段切换胶囊【设备节点 | 媒体中心】 (液态凹槽 + 悬浮白玉切片质感) -->
    <div class="nature-sidebar-switch mb-4 flex items-center gap-1 p-1">
      <button
        class="flex-1 flex items-center justify-center space-x-1.5 py-1.5 px-2 rounded-lg text-xs font-semibold transition-all cursor-pointer whitespace-nowrap"
        :class="
          currentSidebarTab === 'devices'
            ? 'nature-sidebar-tab-active'
            : 'text-slate-500 dark:text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-white/40 dark:hover:bg-white/[0.03]'
        "
        :aria-pressed="currentSidebarTab === 'devices'"
        @click="setSidebarTab('devices')"
      >
        <Radio :size="14" :class="currentSidebarTab === 'devices' ? 'text-primary' : ''" class="shrink-0" />
        <span class="whitespace-nowrap">{{ t("sidebar.allDevices") }}</span>
        <span
          class="text-xs font-mono px-1.5 py-0.2 rounded-full shrink-0"
          :class="
            currentSidebarTab === 'devices'
              ? 'bg-primary/15 text-primary font-bold'
              : 'bg-black/[0.05] dark:bg-white/[0.08] text-slate-500 dark:text-slate-400'
          "
        >
          {{ fn.devices.allDevices.length }}
        </span>
      </button>

      <button
        class="flex-1 flex items-center justify-center space-x-1.5 py-1.5 px-2 rounded-lg text-xs font-semibold transition-all cursor-pointer whitespace-nowrap"
        :class="
          currentSidebarTab === 'media'
            ? 'nature-sidebar-tab-active'
            : 'text-slate-500 dark:text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-white/40 dark:hover:bg-white/[0.03]'
        "
        :aria-pressed="currentSidebarTab === 'media'"
        @click="setSidebarTab('media')"
      >
        <Sparkles :size="14" :class="currentSidebarTab === 'media' ? 'text-primary' : ''" class="shrink-0" />
        <span class="whitespace-nowrap">{{ t("sidebar.mediaHub") }}</span>
        <span
          v-if="totalMediaCount > 0"
          class="text-xs font-mono px-1.5 py-0.2 rounded-full shrink-0"
          :class="
            currentSidebarTab === 'media'
              ? 'bg-primary/15 text-primary font-bold'
              : 'bg-black/[0.05] dark:bg-white/[0.08] text-slate-500 dark:text-slate-400'
          "
        >
          {{ totalMediaCount }}
        </span>
      </button>
    </div>

    <!-- ==================== Tab 1: 设备节点列表视图 ==================== -->
    <template v-if="currentSidebarTab === 'devices'">
      <!-- 头部：协同设备标题与刷新按钮 -->
      <div class="flex items-center justify-between px-1 mb-2">
        <div class="flex items-center space-x-1.5 text-xs font-semibold text-slate-400 dark:text-slate-500 uppercase tracking-wider">
          <span>{{ t("sidebar.lanNodes") }}</span>
        </div>
        <Button
          text
          rounded
          severity="secondary"
          size="small"
          class="!w-6 !h-6 !p-0 flex items-center justify-center text-slate-400 hover:text-slate-600 dark:hover:text-slate-300"
          :class="{ 'animate-spin': fn.devices.isLoading }"
          @click="handleRefreshAll"
          :title="t('devicesPanel.refreshTip')"
        >
          <RefreshCw :size="12" />
        </Button>
      </div>

      <!-- 列表区域 -->
      <ScrollPanel class="flex-1 min-h-0 sidebar-scrollpanel">
        <div class="nature-sidebar-list space-y-2.5 py-0.5">
          <!-- 1. 本机节点 -->
        <div class="space-y-1.5">
          <div class="text-xs font-semibold text-slate-400 dark:text-slate-500 px-1">{{ t("sidebar.localSpace") }}</div>
          <NatureDeviceCard
            :device="fn.devices.localDevice"
            :is-selected="isLocalSelected && activeMediaView === 'none'"
            @select="handleSelectDevice"
            @contextmenu="handleDeviceContextMenu($event, fn.devices.localDevice)"
            @open-settings="emit('openSettings')"
          />

          <!-- 树状快速访问子列表 (Finder / Spacedrive 风格直达空间，对齐 Flutter) -->
          <div
            v-if="isLocalSelected"
            class="ml-3 pl-2.5 my-1 border-l-2 border-primary/30 space-y-1 transition-all duration-150 select-none"
          >
            <!-- 空间看板入口 -->
            <div
              @click="handleNavigateToRoot(fn.devices.localDevice)"
              class="flex items-center space-x-2 px-2 py-1.5 rounded-lg text-xs cursor-pointer transition-colors"
              :class="[
                !fn.explorer.currentPath && activeMediaView === 'none'
                  ? 'bg-primary/15 text-primary font-medium dark:bg-primary-950/60'
                  : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-primary'
              ]"
            >
              <LayoutDashboard :size="14" class="shrink-0" />
              <span class="truncate flex-1">{{ t("sidebar.sharedDirs") }}</span>
            </div>

            <!-- 分组 1：局域网共享目录 -->
            <div class="pt-1">
              <div class="flex items-center justify-between px-2 py-0.5 text-[11px] font-semibold text-slate-400 dark:text-slate-500">
                <span>{{ t("localSpace.sidebarLanShared") }}</span>
                <button
                  @click.stop="handlePickAndAddShare"
                  class="p-0.5 rounded hover:text-primary hover:bg-black/[0.04] dark:hover:bg-white/[0.06] cursor-pointer"
                  :title="t('sidebar.addShareMenu')"
                >
                  <Plus :size="12" />
                </button>
              </div>
              <div
                v-for="share in fn.explorer.sharedDirs"
                :key="share.path"
                @click="handleSelectShare(fn.devices.localDevice, share.path)"
                class="flex items-center space-x-2 px-2 py-1.5 rounded-lg text-xs cursor-pointer transition-colors group/item"
                :class="[
                  fn.explorer.currentPath === share.path && activeMediaView === 'none'
                    ? 'bg-primary/15 text-primary font-medium dark:bg-primary-950/60'
                    : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-primary'
                ]"
              >
                <FolderOpen
                  v-if="fn.explorer.currentPath === share.path && activeMediaView === 'none'"
                  :size="14"
                  class="shrink-0 text-primary"
                />
                <Folder
                  v-else
                  :size="14"
                  class="shrink-0 text-slate-400 group-hover/item:text-primary"
                />
                <span class="truncate flex-1 font-mono text-xs" :title="share.path">
                  {{ getShareDisplayName(share) }}
                </span>
                <span
                  v-if="fn.explorer.shareFileCounts[share.path] !== undefined && fn.explorer.shareFileCounts[share.path] > 0"
                  class="text-xs font-mono px-1.5 py-0.2 rounded-full shrink-0"
                  :class="[
                    fn.explorer.currentPath === share.path && activeMediaView === 'none'
                      ? 'bg-primary/20 text-primary font-semibold'
                      : 'bg-slate-100 dark:bg-slate-800 text-slate-400'
                  ]"
                >
                  {{ fn.explorer.shareFileCounts[share.path] }}
                </span>
              </div>
            </div>

            <!-- 分组 2：本机私密索引目录（不共享） -->
            <div class="pt-1.5">
              <div class="flex items-center justify-between px-2 py-0.5 text-[11px] font-semibold text-slate-400 dark:text-slate-500">
                <span>{{ t("localSpace.sidebarLocalIndexed") }}</span>
                <button
                  @click.stop="handlePickAndAddIndexedDir"
                  class="p-0.5 rounded hover:text-primary hover:bg-black/[0.04] dark:hover:bg-white/[0.06] cursor-pointer"
                  :title="t('localSpace.addIndexedDir')"
                >
                  <Plus :size="12" />
                </button>
              </div>
              <div
                v-for="dir in fn.explorer.localIndexedDirs"
                :key="dir.path"
                @click="handleSelectShare(fn.devices.localDevice, dir.path)"
                class="flex items-center space-x-2 px-2 py-1.5 rounded-lg text-xs cursor-pointer transition-colors group/item"
                :class="[
                  fn.explorer.currentPath === dir.path && activeMediaView === 'none'
                    ? 'bg-primary/15 text-primary font-medium dark:bg-primary-950/60'
                    : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-primary'
                ]"
              >
                <Database
                  :size="14"
                  class="shrink-0"
                  :class="fn.explorer.currentPath === dir.path && activeMediaView === 'none' ? 'text-primary' : 'text-slate-400 group-hover/item:text-primary'"
                />
                <span class="truncate flex-1 font-mono text-xs" :title="dir.path">
                  {{ getShareDisplayName(dir) }}
                </span>
                <span
                  v-if="fn.explorer.shareFileCounts[dir.path] !== undefined && fn.explorer.shareFileCounts[dir.path] > 0"
                  class="text-xs font-mono px-1.5 py-0.2 rounded-full shrink-0"
                  :class="[
                    fn.explorer.currentPath === dir.path && activeMediaView === 'none'
                      ? 'bg-primary/20 text-primary font-semibold'
                      : 'bg-slate-100 dark:bg-slate-800 text-slate-400'
                  ]"
                >
                  {{ fn.explorer.shareFileCounts[dir.path] }}
                </span>
              </div>
              <div
                v-if="fn.explorer.localIndexedDirs.length === 0"
                @click="handlePickAndAddIndexedDir"
                class="flex items-center space-x-2 px-2 py-1.5 rounded-lg text-xs text-slate-400 hover:text-primary hover:bg-slate-100/70 dark:hover:bg-slate-800/70 cursor-pointer transition-colors"
              >
                <FolderPlus :size="14" class="shrink-0" />
                <span class="truncate">{{ t("localSpace.addIndexedDir") }}</span>
              </div>
            </div>

            <!-- 分组 3：本机磁盘（免索引实时直读） -->
            <div v-if="fn.explorer.localDrives.length > 0" class="pt-1.5">
              <button
                type="button"
                @click="showLocalDrives = !showLocalDrives"
                class="w-full flex items-center justify-between px-2 py-0.5 text-[11px] font-semibold text-slate-400 dark:text-slate-500 hover:text-primary cursor-pointer"
              >
                <span>{{ t("localSpace.sidebarLocalDrives") }}</span>
                <ChevronDown v-if="showLocalDrives" :size="12" />
                <ChevronRight v-else :size="12" />
              </button>
              <div v-if="showLocalDrives" class="space-y-0.5 mt-0.5">
                <div
                  v-for="drive in fn.explorer.localDrives"
                  :key="drive.path"
                  @click="handleSelectShare(fn.devices.localDevice, drive.path)"
                  class="flex items-center space-x-2 px-2 py-1.5 rounded-lg text-xs cursor-pointer transition-colors group/item"
                  :class="[
                    fn.explorer.currentPath === drive.path && activeMediaView === 'none'
                      ? 'bg-primary/15 text-primary font-medium dark:bg-primary-950/60'
                      : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-primary'
                  ]"
                >
                  <HardDrive
                    :size="14"
                    class="shrink-0"
                    :class="fn.explorer.currentPath === drive.path && activeMediaView === 'none' ? 'text-primary' : 'text-slate-400 group-hover/item:text-primary'"
                  />
                  <span class="truncate flex-1 text-xs" :title="drive.path">
                    {{ drive.name }}
                  </span>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- 2. 局域网协同节点 -->
        <div class="space-y-1.5 pt-2">
          <div class="text-xs font-semibold text-slate-400 dark:text-slate-500 px-1 flex items-center justify-between">
            <div class="flex items-center space-x-1">
              <span>{{ t("sidebar.lanPeers") }}</span>
              <button
                @click="handleRescanPeers"
                :disabled="isRescanning"
                class="p-0.5 rounded-md text-slate-400 hover:text-primary transition-colors cursor-pointer hover:bg-black/[0.04] dark:hover:bg-white/[0.06] disabled:opacity-50"
                :title="t('devicesPanel.scanAllTip')"
              >
                <RefreshCw :size="12" :class="{ 'animate-spin': isRescanning }" />
              </button>
              <button
                @click="showConnectDialog = true"
                class="p-0.5 rounded-md text-slate-400 hover:text-primary transition-colors cursor-pointer hover:bg-black/[0.04] dark:hover:bg-white/[0.06]"
                :title="t('devicesPanel.addManualTip')"
              >
                <Plus :size="13" />
              </button>
            </div>
            <span class="text-xs">{{ fn.devices.peers.length }} {{ t("sidebar.peersCount") }}</span>
          </div>

          <!-- Windows 防火墙未放行专用网络警告卡片与一键放通引导 -->
          <div
            v-if="fn.system.firewallStatus?.checked && fn.system.firewallStatus?.isWindows && !fn.system.firewallStatus?.allowed"
            class="p-2.5 rounded-xl bg-amber-500/10 border border-amber-500/25 text-amber-700 dark:text-amber-400 text-xs flex flex-col gap-1.5 shadow-xs transition-all"
          >
            <div class="flex items-center gap-1.5 font-semibold">
              <ShieldAlert :size="15" class="shrink-0 text-amber-500" />
              <span>{{ t("devicesPanel.firewallWarnTitle") }}</span>
            </div>
            <p class="text-[11px] leading-tight text-slate-500 dark:text-slate-400">
              {{ t("devicesPanel.firewallWarnDesc") }}
            </p>
            <div class="flex justify-end pt-0.5">
              <button
                @click="handleAuthorizeFirewall"
                :disabled="isAuthorizingFirewall"
                class="px-2.5 py-1 rounded-lg bg-amber-500 hover:bg-amber-600 text-white font-medium text-[11px] transition-all cursor-pointer shadow-xs disabled:opacity-50"
              >
                {{ isAuthorizingFirewall ? t("devicesPanel.authorizingFirewall") : t("devicesPanel.authorizeFirewallBtn") }}
              </button>
            </div>
          </div>

          <div v-if="fn.devices.peers.length === 0" class="py-6 text-center text-xs text-slate-400 dark:text-slate-500 border border-dashed border-black/[0.06] dark:border-white/[0.08] rounded-xl bg-white/25 dark:bg-white/[0.02] backdrop-blur-xs">
            <WifiOff :size="20" class="mx-auto mb-1 text-slate-300 dark:text-slate-600" />
            <span>{{ t("sidebar.searchingPeers") }}</span>
          </div>

          <div v-for="peer in fn.devices.peers" :key="peer.id" class="space-y-1">
            <NatureDeviceCard
              :device="peer"
              :is-selected="!fn.explorer.activeMount && fn.devices.selectedDeviceId === peer.id && activeMediaView === 'none'"
              @select="handleSelectDevice"
              @contextmenu="handleDeviceContextMenu($event, peer)"
            />

            <!-- 对端设备选中的树状快速访问子列表 -->
            <div
              v-if="!fn.explorer.activeMount && fn.devices.selectedDeviceId === peer.id"
              class="ml-3 pl-2.5 my-1 border-l-2 border-primary/30 space-y-1 transition-all duration-150 select-none"
            >
              <!-- 设备主页 -->
              <div
                @click="handleNavigateToRoot(peer)"
                class="flex items-center space-x-2 px-2 py-1.5 rounded-lg text-xs cursor-pointer transition-colors"
                :class="[
                  !fn.explorer.currentPath && activeMediaView === 'none'
                    ? 'bg-primary/15 text-primary font-medium dark:bg-primary-950/60'
                    : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-primary'
                ]"
              >
                <LayoutDashboard :size="14" class="shrink-0" />
                <span class="truncate flex-1">{{ t("devicesPanel.deviceHome") }}</span>
              </div>

              <!-- 对端共享目录列表 -->
              <div
                v-for="share in fn.explorer.shares"
                :key="share.path"
                @click="handleSelectShare(peer, share.path)"
                class="flex items-center space-x-2 px-2 py-1.5 rounded-lg text-xs cursor-pointer transition-colors group/item"
                :class="[
                  fn.explorer.currentPath === share.path && activeMediaView === 'none'
                    ? 'bg-primary/15 text-primary font-medium dark:bg-primary-950/60'
                    : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-primary'
                ]"
              >
                <FolderOpen
                  v-if="fn.explorer.currentPath === share.path && activeMediaView === 'none'"
                  :size="14"
                  class="shrink-0 text-primary"
                />
                <Folder
                  v-else
                  :size="14"
                  class="shrink-0 text-slate-400 group-hover/item:text-primary"
                />
                <span class="truncate flex-1 font-mono text-[12px]" :title="share.path">
                  {{ getShareDisplayName(share) }}
                </span>
                <span
                  v-if="fn.explorer.shareFileCounts[share.path] !== undefined && fn.explorer.shareFileCounts[share.path] > 0"
                  class="text-[10px] font-mono px-1.5 py-0.2 rounded-full shrink-0"
                  :class="[
                    fn.explorer.currentPath === share.path && activeMediaView === 'none'
                      ? 'bg-primary/20 text-primary font-semibold'
                      : 'bg-slate-100 dark:bg-slate-800 text-slate-400'
                  ]"
                >
                  {{ fn.explorer.shareFileCounts[share.path] }}
                </span>
              </div>
            </div>
          </div>
        </div>

        <!-- 3. 外部网络存储 -->
        <div class="space-y-1.5 pt-2">
          <div class="text-xs font-semibold text-slate-400 dark:text-slate-500 px-1 flex items-center justify-between">
            <span class="flex items-center space-x-1">
              <Server :size="13" class="text-primary" />
              <span>{{ t("devicesPanel.networkStorage") }}</span>
            </span>
            <Button
              text
              rounded
              size="small"
              class="!w-5 !h-5 !p-0 text-slate-400 hover:text-primary flex items-center justify-center cursor-pointer"
              :title="t('devicesPanel.manageMountTip')"
              @click="emit('openMountManager')"
            >
              <Plus :size="12" />
            </Button>
          </div>

          <div
            v-if="fn.mounts.mounts.length === 0"
            @click="emit('openMountManager')"
            class="py-3 px-2 text-center text-[11px] text-slate-400 dark:text-slate-500 border border-dashed border-black/[0.06] dark:border-white/[0.08] rounded-xl bg-white/25 dark:bg-white/[0.02] backdrop-blur-xs hover:border-primary/50 hover:text-primary cursor-pointer transition-colors"
          >
            <span>{{ t("devicesPanel.addMountBtn") }}</span>
          </div>

          <div v-for="mount in fn.mounts.mounts" :key="mount.mount_id" class="space-y-1">
            <div
              @click="handleSelectMount(mount)"
              class="group relative flex items-center p-3 rounded-xl border transition-all cursor-pointer select-none"
              :class="[
                fn.explorer.activeMount?.mount_id === mount.mount_id && activeMediaView === 'none'
                  ? 'bg-[var(--nature-accent-wash)] border-transparent'
                  : 'bg-white/40 dark:bg-white/[0.04] backdrop-blur-md border border-black/[0.04] dark:border-white/[0.08] shadow-[0_2px_8px_-2px_rgba(0,0,0,0.02),inset_0_1px_0_rgba(255,255,255,0.7)] hover:bg-white/70 dark:hover:bg-white/[0.08] hover:border-primary/40 hover:shadow-[0_4px_16px_-2px_rgba(0,0,0,0.04),inset_0_1px_0_rgba(255,255,255,0.9)] dark:shadow-none dark:hover:shadow-none'
              ]"
            >
              <!-- 图标容器 -->
              <div
                class="w-10 h-10 rounded-xl flex items-center justify-center shrink-0 mr-3 transition-colors"
                :class="[
                  fn.explorer.activeMount?.mount_id === mount.mount_id && activeMediaView === 'none'
                    ? 'bg-primary text-white shadow-sm shadow-primary/30'
                    : 'bg-black/[0.04] dark:bg-white/[0.06] text-slate-600 dark:text-slate-300 group-hover:bg-primary/10 dark:group-hover:bg-primary-950/50 group-hover:text-primary'
                ]"
              >
                <NatureMountProtocolIcon :protocol="mount.protocol" :size="20" />
              </div>

              <div class="flex-1 min-w-0 pr-1">
                <div class="flex items-center mb-1 leading-5">
                  <span
                    class="font-semibold text-[14px] truncate"
                    :class="[
                      fn.explorer.activeMount?.mount_id === mount.mount_id && activeMediaView === 'none'
                        ? 'text-slate-900 dark:text-slate-100'
                        : 'text-slate-700 dark:text-slate-200'
                    ]"
                    :title="mount.name"
                  >
                    {{ mount.name }}
                  </span>
                </div>
                <!-- 在线展示原地址，离线展示温馨明确的检查提示（超长省略，鼠标移上展示全文） -->
                <div
                  v-if="mount.status === 'offline' || mount.status === 'error' || mount.status === 'auth_expired'"
                  class="text-xs text-rose-500/90 dark:text-rose-400/90 font-medium truncate"
                  :title="getMountOfflineTooltip(mount)"
                >
                  {{ getMountOfflineDisplay(mount) }}
                </div>
                <div
                  v-else
                  class="text-xs text-slate-400 font-mono truncate"
                  :title="mount.endpoint_url"
                >
                  {{ mount.endpoint_url }}
                </div>
              </div>

              <!-- 右侧快捷管理按钮与状态指示灯 -->
              <div class="flex items-center space-x-1 shrink-0 ml-1">
                <Button
                  text
                  rounded
                  severity="secondary"
                  size="small"
                  class="w-6 h-6 p-0 text-slate-400 hover:text-primary flex items-center justify-center shrink-0"
                  :class="fn.explorer.activeMount?.mount_id === mount.mount_id && activeMediaView === 'none' ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'"
                  :title="t('devicesPanel.mountSettingsTip')"
                  @click.stop="emit('openMountManager', mount)"
                >
                  <Settings :size="12" />
                </Button>
              </div>

              <!-- 在线/离线/授权失效状态指示圆点（右上角） -->
              <span
                class="absolute top-2 right-2 w-2 h-2 rounded-full transition-colors"
                :class="[
                  mount.status === 'active'
                    ? 'bg-[#22c55e] shadow-[0_0_0_2px_rgba(34,197,94,0.18)]'
                    : mount.status === 'auth_expired'
                    ? 'bg-amber-500 shadow-[0_0_0_2px_rgba(245,158,11,0.25)] animate-pulse'
                    : 'bg-rose-500 shadow-[0_0_0_2px_rgba(244,63,94,0.25)]'
                ]"
                :title="
                  mount.status === 'active'
                    ? t('sidebar.online')
                    : mount.status === 'auth_expired'
                    ? t('devicesPanel.authExpiredClickReauth')
                    : getMountOfflineTooltip(mount)
                "
              ></span>
            </div>

            <!-- WebDAV 选中时的树状快速访问子列表（与本机、对端节点完全对齐） -->
            <div
              v-if="fn.explorer.activeMount?.mount_id === mount.mount_id && activeMediaView === 'none'"
              class="ml-3 pl-2.5 my-1 border-l border-[color:var(--theme-primary-30)] space-y-1 transition-all duration-150 select-none"
            >
              <div
                @click="handleSelectMount(mount)"
                class="flex items-center space-x-2 px-2 py-1.5 rounded-lg text-xs cursor-pointer transition-colors"
                :class="[
                  fn.explorer.currentPath === '/'
                    ? 'bg-[var(--nature-accent-wash)] text-slate-800 dark:text-slate-100 font-medium'
                    : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-primary'
                ]"
              >
                <LayoutDashboard :size="14" class="shrink-0" />
                <span class="truncate flex-1">{{ t("devicesPanel.mountRoot") }}</span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </ScrollPanel>
    </template>

    <!-- ==================== Tab 2: 媒体中心视图 (跨设备音乐/收藏/相册聚合) ==================== -->
    <template v-else>
      <ScrollPanel class="flex-1 min-h-0 sidebar-scrollpanel">
        <div class="nature-sidebar-list space-y-4 py-0.5">
          <!-- 1. 音乐专区 -->
        <div class="space-y-1">
          <div class="flex items-center justify-between px-1">
            <div class="flex items-center space-x-1.5 text-xs font-semibold text-slate-500 dark:text-slate-400">
              <Music :size="13" class="text-primary" />
              <span>{{ t("sidebar.musicLib") }}</span>
            </div>
            <span class="text-xs tabular-nums text-slate-500 dark:text-slate-400">{{ discoveredMusicList.length }}</span>
          </div>

          <!-- 1.1 我喜欢的音乐 (跨设备本机 SQLite 持久化) -->
          <div
            class="nature-library-item group"
            :class="
              activeMediaView === 'favorites'
                ? 'nature-library-item-active'
                : ''
            "
            :title="t('sidebar.musicDirHint')"
            @click="handleOpenFavorites"
          >
            <div
              class="nature-library-cover"
              :class="
                activeMediaView === 'favorites'
                  ? 'bg-rose-500 text-white'
                  : 'bg-rose-500/12 text-rose-500 group-hover:bg-rose-500 group-hover:text-white transition-colors'
              "
            >
              <Heart :size="20" class="fill-current" />
            </div>
            <div class="flex-1 min-w-0 flex items-center justify-between">
              <div class="min-w-0">
                <div class="text-sm font-semibold text-slate-800 dark:text-slate-100 truncate">
                  {{ t("sidebar.favoriteMusic") }}
                </div>
              </div>
              <span
                class="text-xs font-mono px-2 py-0.5 rounded-full shrink-0"
                :class="
                  activeMediaView === 'favorites'
                    ? 'bg-primary text-white font-bold'
                    : 'bg-slate-100 dark:bg-slate-700/80 text-slate-500 dark:text-slate-300'
                "
              >
                {{ favoriteTracksList.length }}
              </span>
            </div>
          </div>

          <!-- 1.2 已发现的音乐目录列表 (浏览本机或 NAS 音乐目录时自动沉淀) -->
          <div class="pt-1.5 space-y-1">
            <div
              v-if="discoveredMusicList.length === 0"
              class="py-3 px-3 text-center text-xs text-slate-400 dark:text-slate-500 border border-dashed border-slate-200/80 dark:border-slate-800 rounded-xl bg-white/40 dark:bg-slate-800/30 cursor-help"
              :title="t('sidebar.musicDirHint')"
            >
              {{ t("sidebar.toAdd") }}
            </div>

            <div
              v-for="dir in discoveredMusicList"
              :key="dir.id"
              class="nature-library-item group"
              :class="
                activeMediaView === 'none' &&
                fn.explorer.currentPath === dir.dir_path &&
                (dir.mount_id ? fn.explorer.activeMount?.mount_id === dir.mount_id : !fn.explorer.activeMount)
                  ? 'nature-library-item-active'
                  : ''
              "
              @click="handleNavigateMediaDir(dir)"
              @contextmenu.prevent="handleMediaDirContextMenu($event, dir)"
            >
              <div class="nature-library-cover">
                <Disc3 :size="20" class="text-primary/70" />
                <img
                  v-if="dir.cover_url"
                  :key="dir.cover_url"
                  :src="dir.cover_url"
                  :alt="dir.dir_name"
                  class="absolute inset-0 h-full w-full select-none object-cover"
                  loading="lazy"
                  @error="($event.target as HTMLImageElement).style.display = 'none'"
                />
              </div>

              <!-- 右侧文字与标签区 -->
              <div class="flex-1 min-w-0 flex flex-col justify-center">
                <div class="flex items-center space-x-1.5">
                  <span class="text-sm font-semibold text-slate-800 dark:text-slate-100 truncate group-hover:text-primary transition-colors" :title="dir.dir_path">
                    {{ dir.dir_name }}
                  </span>
                </div>
                <div class="flex items-center space-x-1.5 mt-1 text-xs text-slate-500 dark:text-slate-400">
                  <span
                    class="px-1.5 py-0.2 rounded font-medium text-xs leading-tight truncate min-w-0 max-w-[110px]"
                    :class="
                      dir.mount_id
                        ? 'bg-sky-500/10 text-sky-600 dark:text-sky-400'
                        : dir.is_local
                          ? 'bg-primary/10 text-primary'
                          : 'bg-amber-500/10 text-amber-600 dark:text-amber-400'
                    "
                    :title="dir.mount_id ? t('devicesPanel.mountPointTip', { label: getLiveDeviceLabel(dir) }) : (dir.device_mac ? t('devicesPanel.peerMacTip', { mac: dir.device_mac }) : dir.device_name)"
                  >
                    {{ getLiveDeviceLabel(dir) }}
                  </span>
                  <span>·</span>
                  <span class="tabular-nums shrink-0 text-xs">{{ t("devicesPanel.tracksCount", { count: dir.item_count }) }}</span>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- 2. 相册专区 (浏览本机或 NAS 相册目录时自动沉淀，支持右键「不是相册」) -->
        <div class="nature-library-section space-y-1 pt-3">
          <div
            class="flex items-center justify-between px-1"
            :title="t('devicesPanel.albumZoneHint')"
          >
            <div class="flex items-center space-x-1.5 text-xs font-semibold text-slate-500 dark:text-slate-400">
              <Image :size="14" class="text-primary" />
              <span>{{ t("devicesPanel.albumZone") }}</span>
            </div>
            <span class="text-xs font-mono text-slate-400 dark:text-slate-500">{{ discoveredAlbumList.length }}</span>
          </div>

          <div
            v-if="discoveredAlbumList.length === 0"
            class="py-3 px-3 text-center text-xs text-slate-400 dark:text-slate-500 border border-dashed border-slate-200/80 dark:border-slate-800 rounded-xl bg-white/40 dark:bg-slate-800/30 cursor-help"
            :title="t('sidebar.albumDirHint')"
          >
            {{ t("sidebar.toAdd") }}
          </div>

          <div
            v-for="album in discoveredAlbumList"
            :key="album.id"
            class="nature-library-item group"
            :class="
              activeMediaView === 'none' &&
              fn.explorer.currentPath === album.dir_path &&
              (album.mount_id ? fn.explorer.activeMount?.mount_id === album.mount_id : !fn.explorer.activeMount)
                ? 'nature-library-item-active'
                : ''
            "
            @click="handleNavigateMediaDir(album)"
            @contextmenu.prevent="handleMediaDirContextMenu($event, album)"
          >
            <div class="nature-library-cover">
              <Image :size="20" class="text-primary/70" />
              <img
                v-if="album.cover_url"
                :key="album.cover_url"
                :src="album.cover_url"
                :alt="album.dir_name"
                class="absolute inset-0 h-full w-full select-none object-cover"
                loading="lazy"
                @error="($event.target as HTMLImageElement).style.display = 'none'"
              />
            </div>

            <!-- 右侧文字与标签区 -->
            <div class="flex-1 min-w-0 flex flex-col justify-center">
              <div class="flex items-center space-x-1.5">
                <span class="text-sm font-semibold text-slate-800 dark:text-slate-100 truncate group-hover:text-primary transition-colors" :title="album.dir_path">
                  {{ album.dir_name }}
                </span>
              </div>
              <div class="flex items-center space-x-1.5 mt-1 text-xs text-slate-500 dark:text-slate-400">
                <span
                  class="px-1.5 py-0.2 rounded font-medium text-xs leading-tight truncate min-w-0 max-w-[110px]"
                  :class="
                    album.mount_id
                      ? 'bg-sky-500/10 text-sky-600 dark:text-sky-400'
                      : album.is_local
                        ? 'bg-primary/10 text-primary'
                        : 'bg-amber-500/10 text-amber-600 dark:text-amber-400'
                  "
                  :title="album.mount_id ? t('devicesPanel.mountPointTip', { label: getLiveDeviceLabel(album) }) : (album.device_mac ? t('devicesPanel.peerMacTip', { mac: album.device_mac }) : album.device_name)"
                >
                  {{ getLiveDeviceLabel(album) }}
                </span>
                <span>·</span>
                <span class="tabular-nums shrink-0 text-xs">{{ t("devicesPanel.photosCount", { count: album.item_count }) }}</span>
              </div>
            </div>
          </div>
        </div>

        <!-- 3. 影音专区 (浏览本机或 NAS 视频目录时自动收录，支持右键「标记为电影」与「不是影音」) -->
        <div class="nature-library-section space-y-1 pt-3">
          <div
            class="flex items-center justify-between px-1"
            :title="t('devicesPanel.videoZoneHint')"
          >
            <div class="flex items-center space-x-1.5 text-xs font-semibold text-slate-500 dark:text-slate-400">
              <Film :size="14" class="text-primary" />
              <span>{{ t("devicesPanel.videoZone") }}</span>
            </div>
            <span class="text-xs font-mono text-slate-400 dark:text-slate-500">{{ discoveredVideoList.length }}</span>
          </div>

          <div
            v-if="discoveredVideoList.length === 0"
            class="py-3 px-3 text-center text-xs text-slate-400 dark:text-slate-500 border border-dashed border-slate-200/80 dark:border-slate-800 rounded-xl bg-white/40 dark:bg-slate-800/30 cursor-help"
            :title="t('devicesPanel.videoZoneEmptyHint')"
          >
            {{ t("sidebar.toAdd") }}
          </div>

          <div
            v-for="videoDir in discoveredVideoList"
            :key="videoDir.id"
            class="nature-library-item group"
            :class="
              activeMediaView === 'none' &&
              fn.explorer.currentPath === videoDir.dir_path &&
              (videoDir.mount_id ? fn.explorer.activeMount?.mount_id === videoDir.mount_id : !fn.explorer.activeMount)
                ? 'nature-library-item-active'
                : ''
            "
            @click="handleNavigateMediaDir(videoDir)"
            @contextmenu.prevent="handleMediaDirContextMenu($event, videoDir)"
          >
            <div class="nature-library-cover">
              <Film :size="20" class="text-primary/70" />
              <img
                v-if="videoDir.cover_url"
                :key="videoDir.cover_url"
                :src="videoDir.cover_url"
                :alt="videoDir.dir_name"
                class="absolute inset-0 h-full w-full select-none object-cover"
                loading="lazy"
                @error="($event.target as HTMLImageElement).style.display = 'none'"
              />
            </div>

            <!-- 右侧文字与标签区 -->
            <div class="flex-1 min-w-0 flex flex-col justify-center">
              <div class="flex items-center space-x-1.5">
                <span class="text-sm font-semibold text-slate-800 dark:text-slate-100 truncate group-hover:text-primary transition-colors" :title="videoDir.dir_path">
                  {{ videoDir.dir_name }}
                </span>
                <span
                  v-if="videoDir.is_movie"
                  class="px-1 py-0.2 rounded text-[10px] font-semibold bg-amber-500/15 text-amber-600 dark:text-amber-400 border border-amber-500/20 shrink-0 leading-none"
                  :title="t('devicesPanel.movieBadgeTip')"
                >
                  {{ t("devicesPanel.movieBadge") }}
                </span>
              </div>
              <div class="flex items-center space-x-1.5 mt-1 text-xs text-slate-500 dark:text-slate-400">
                <span
                  class="px-1.5 py-0.2 rounded font-medium text-xs leading-tight truncate min-w-0 max-w-[110px]"
                  :class="
                    videoDir.mount_id
                      ? 'bg-sky-500/10 text-sky-600 dark:text-sky-400'
                      : videoDir.is_local
                        ? 'bg-primary/10 text-primary'
                        : 'bg-amber-500/10 text-amber-600 dark:text-amber-400'
                  "
                  :title="videoDir.mount_id ? t('devicesPanel.mountPointTip', { label: getLiveDeviceLabel(videoDir) }) : (videoDir.device_mac ? t('devicesPanel.peerMacTip', { mac: videoDir.device_mac }) : videoDir.device_name)"
                >
                  {{ getLiveDeviceLabel(videoDir) }}
                </span>
                <span>·</span>
                <span class="tabular-nums shrink-0 text-xs">{{ t("devicesPanel.moviesCount", { count: videoDir.item_count }) }}</span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </ScrollPanel>
    </template>

    <!-- PrimeVue 规范右键菜单 (对齐 Flutter 行为：修改本机名 / 修改备注 / 投送 / 测试连通 / 移除) -->
    <ContextMenu ref="deviceContextMenu" :model="contextMenuItems" class="text-xs select-none" />

    <!-- 模态框 1：修改本机名称 -->
    <Dialog
      v-model:visible="showRenameLocalDialog"
      modal
      :header="t('devicesPanel.renameLocalHeader')"
      :style="{ width: '380px' }"
    >
      <div class="space-y-2 py-1">
        <label class="block text-xs text-slate-500 font-medium">{{ t("devicesPanel.renameLocalLabel") }}</label>
        <InputText
          v-model="tempLocalName"
          autofocus
          :placeholder="t('devicesPanel.renameLocalPlaceholder')"
          class="w-full text-xs"
          @keydown.enter="saveLocalName"
        />
      </div>
      <template #footer>
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="text-xs! px-3! py-1.5!" @click="showRenameLocalDialog = false" />
        <Button size="small" class="text-xs! px-3.5! py-1.5! flex items-center space-x-1" @click="saveLocalName">
          <Check :size="13" />
          <span>{{ t("common.save") }}</span>
        </Button>
      </template>
    </Dialog>

    <!-- 模态框 2：设置对等端备注 -->
    <Dialog
      v-model:visible="showRemarkDialog"
      modal
      :header="t('devicesPanel.setRemarkHeader')"
      :style="{ width: '400px' }"
    >
      <div class="space-y-2.5 py-1">
        <div class="text-xs text-slate-400">
          {{ t("devicesPanel.originalLanName") }}<span class="font-semibold text-slate-700 dark:text-slate-200 font-mono">{{ targetDevice?.name }}</span>
        </div>
        <InputText
          v-model="tempRemark"
          autofocus
          :placeholder="t('devicesPanel.remarkPlaceholder')"
          class="w-full text-xs"
          @keydown.enter="savePeerRemark"
        />
      </div>
      <template #footer>
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="text-xs! px-3! py-1.5!" @click="showRemarkDialog = false" />
        <Button size="small" class="text-xs! px-3.5! py-1.5! flex items-center space-x-1" @click="savePeerRemark">
          <Check :size="13" />
          <span>{{ t("common.save") }}</span>
        </Button>
      </template>
    </Dialog>

    <!-- 模态框 3：移除对等端确认 -->
    <Dialog
      v-model:visible="showRemoveConfirmDialog"
      modal
      :header="t('devicesPanel.removeDeviceHeader')"
      :style="{ width: '380px' }"
    >
      <div class="py-2 text-xs text-slate-600 dark:text-slate-300">
        {{ t("devicesPanel.removeDeviceConfirmPrefix") }}<strong class="text-slate-900 dark:text-white">{{ targetDevice?.remark || targetDevice?.name }}</strong>{{ t("devicesPanel.removeDeviceConfirmSuffix") }}
      </div>
      <template #footer>
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="text-xs! px-3! py-1.5!" @click="showRemoveConfirmDialog = false" />
        <Button :label="t('devicesPanel.confirmRemoveBtn')" severity="danger" size="small" class="text-xs! px-3! py-1.5!" @click="confirmRemovePeer" />
      </template>
    </Dialog>

    <!-- 模态框 4：手动通过 IP 连接对话框 -->
    <Dialog
      v-model:visible="showConnectDialog"
      modal
      :header="t('devicesPanel.manualConnectHeader')"
      :style="{ width: '380px' }"
    >
      <div class="space-y-3 py-1">
        <div>
          <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">{{ t("devicesPanel.peerIpLabel") }}</label>
          <InputText v-model="targetIp" :placeholder="t('devicesPanel.peerIpPlaceholder')" class="w-full text-xs" />
        </div>
        <div>
          <label class="block text-xs font-medium text-slate-600 dark:text-slate-300 mb-1">{{ t("devicesPanel.peerPortLabel") }}</label>
          <InputText v-model="targetPort" placeholder="16850" class="w-full text-xs" />
        </div>
      </div>
      <template #footer>
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="text-xs! px-3! py-1.5!" @click="showConnectDialog = false" />
        <Button size="small" class="text-xs! px-3.5! py-1.5! flex items-center space-x-1" :loading="isConnecting" @click="handleConnectPeer">
          <Check :size="13" />
          <span>{{ t("devicesPanel.connectBtn") }}</span>
        </Button>
      </template>
    </Dialog>
  </aside>
</template>

<script setup lang="ts">
import { ref, computed, onMounted } from "vue";
import {
  Radio,
  RefreshCw,
  WifiOff,
  Plus,
  LayoutDashboard,
  Folder,
  FolderOpen,
  FolderPlus,
  Check,
  Sparkles,
  Music,
  Heart,
  Disc3,
  Image,
  Film,
  Server,
  Settings,
  ShieldAlert,
  Database,
  HardDrive,
  ChevronRight,
  ChevronDown,
} from "lucide-vue-next";
import ScrollPanel from "primevue/scrollpanel";
import Dialog from "primevue/dialog";
import InputText from "primevue/inputtext";
import Button from "primevue/button";
import ContextMenu from "primevue/contextmenu";
import { useToast } from "primevue/usetoast";
import NatureMountProtocolIcon from "../icons/NatureMountProtocolIcon.vue";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type { DeviceModel, DiscoveredMediaDirItem, StorageMountDto } from "../../../../core/types";
import NatureDeviceCard from "./NatureDeviceCard.vue";
import { useNatureI18n } from "../i18n";
import { formatShareDisplayName } from "../../../../core/utils/format";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const { t } = useNatureI18n();

const emit = defineEmits<{
  (e: "openTransfer"): void;
  (e: "openSettings"): void;
  (e: "openShareManager"): void;
  (e: "openMountManager", mount?: StorageMountDto): void;
  (e: "openReauthModal", mount: StorageMountDto): void;
}>();

async function handleRefreshAll() {
  await Promise.allSettled([
    props.fn.devices.fetchPeers(),
    props.fn.mounts.loadMounts(),
  ]);
}

onMounted(() => {
  if (props.fn.mounts.mounts.length === 0) {
    props.fn.mounts.loadMounts();
  }
  // 600ms 后静默重载一次挂载点状态，确保捕获到开机启动时后端异步探活完成的最新状态
  setTimeout(() => {
    props.fn.mounts.loadMounts();
  }, 600);
});

function handleSelectMount(mount: StorageMountDto) {
  if (mount.status === "auth_expired") {
    emit("openReauthModal", mount);
    return;
  }
  if (typeof props.fn.selectMountAndBrowse === "function") {
    props.fn.selectMountAndBrowse(mount, "/");
  } else {
    props.fn.mounts.activeMount = mount;
    props.fn.explorer.browseMount(mount, "/");
  }
}

function isCloudStorage(protocol?: string): boolean {
  const p = (protocol || "").toLowerCase();
  return p === "baidu" || p === "aliyun" || p === "aliyundrive" || p === "alipan";
}

function getMountHostOrIp(url: string): string {
  if (!url) return "";
  try {
    const parsed = new URL(url);
    return parsed.host || parsed.hostname || url;
  } catch {
    const m = url.match(/(?:https?:\/\/)?([0-9a-zA-Z.-]+(?::[0-9]+)?)/);
    return m ? m[1] : url;
  }
}

function getMountOfflineDisplay(mount: StorageMountDto): string {
  if (isCloudStorage(mount.protocol)) {
    if (mount.status === "auth_expired") {
      return t("devicesPanel.mountAuthExpired");
    }
    return t("devicesPanel.cloudDisconnected");
  }
  return t("devicesPanel.mountOffline", { host: getMountHostOrIp(mount.endpoint_url) });
}

function getMountOfflineTooltip(mount: StorageMountDto): string {
  if (isCloudStorage(mount.protocol)) {
    const base = mount.status === "auth_expired" ? t("devicesPanel.mountAuthExpired") : t("devicesPanel.cloudErrorBase");
    return mount.last_error ? `${base}${t("devicesPanel.detailSuffix", { err: mount.last_error })}` : base;
  }
  const host = getMountHostOrIp(mount.endpoint_url);
  const base = t("devicesPanel.mountOfflineFull", { host });
  return mount.last_error ? `${base}${t("devicesPanel.detailSuffix", { err: mount.last_error })}` : base;
}

const toast = useToast();
const deviceContextMenu = ref();
const targetDevice = ref<DeviceModel | null>(null);
const contextMenuItems = ref<any[]>([]);

// 兼容 HMR 热更新的侧边栏 Tab 与媒体中心状态访问
const localTabFallback = ref<"devices" | "media">("devices");
const currentSidebarTab = computed(() => {
  const exp = props.fn.explorer as any;
  return exp.sidebarTab !== undefined ? exp.sidebarTab : localTabFallback.value;
});

function setSidebarTab(tab: "devices" | "media") {
  const exp = props.fn.explorer as any;
  if (exp.sidebarTab !== undefined) {
    exp.sidebarTab = tab;
  } else {
    localTabFallback.value = tab;
  }
}

const activeMediaView = computed(() => {
  const exp = props.fn.explorer as any;
  return exp.activeMediaView || "none";
});

const favoriteTracksList = computed(() => {
  const audio = props.fn.audio as any;
  return Array.isArray(audio.favoriteTracks) ? audio.favoriteTracks : [];
});

const discoveredMusicList = computed<DiscoveredMediaDirItem[]>(() => {
  const exp = props.fn.explorer as any;
  if (Array.isArray(exp.discoveredMusicDirs)) return exp.discoveredMusicDirs;
  if (Array.isArray(exp.discoveredMediaDirs)) {
    return exp.discoveredMediaDirs.filter((d: any) => d.media_type === "music" && !d.is_excluded);
  }
  return [];
});

const discoveredAlbumList = computed<DiscoveredMediaDirItem[]>(() => {
  const exp = props.fn.explorer as any;
  if (Array.isArray(exp.discoveredAlbumDirs)) return exp.discoveredAlbumDirs;
  if (Array.isArray(exp.discoveredMediaDirs)) {
    return exp.discoveredMediaDirs.filter((d: any) => d.media_type === "album" && !d.is_excluded);
  }
  return [];
});

const discoveredVideoList = computed<DiscoveredMediaDirItem[]>(() => {
  const exp = props.fn.explorer as any;
  if (Array.isArray(exp.discoveredVideoDirs)) return exp.discoveredVideoDirs;
  if (Array.isArray(exp.discoveredMediaDirs)) {
    return exp.discoveredMediaDirs.filter(
      (d: any) => (d.media_type === "video" || d.media_type === "movie") && !d.is_excluded
    );
  }
  return [];
});

const totalMediaCount = computed(() => {
  return (
    favoriteTracksList.value.length +
    discoveredMusicList.value.length +
    discoveredAlbumList.value.length +
    discoveredVideoList.value.length
  );
});

function handleOpenFavorites() {
  const exp = props.fn.explorer as any;
  if (typeof exp.openFavoritesView === "function") {
    exp.openFavoritesView();
  } else {
    exp.activeMediaView = "favorites";
  }
}

function handleNavigateMediaDir(item: DiscoveredMediaDirItem) {
  const exp = props.fn.explorer as any;
  if (typeof exp.navigateToDiscoveredMediaDir === "function") {
    exp.navigateToDiscoveredMediaDir(item);
  }
}

function handleMediaDirContextMenu(event: MouseEvent, item: DiscoveredMediaDirItem) {
  const exp = props.fn.explorer as any;
  const isAlbum = item.media_type === "album";
  const isVideo = item.media_type === "video" || item.media_type === "movie";
  const items: any[] = [
    {
      label: isAlbum ? t("contextMenu.open") : t("contextMenu.open"),
      icon: isAlbum ? "pi pi-images" : "pi pi-folder-open",
      command: () => {
        if (isAlbum && exp.albumLayoutMode === "normal" && typeof exp.setAlbumLayoutMode === "function") {
          exp.setAlbumLayoutMode("grid");
        }
        handleNavigateMediaDir(item);
      },
    },
  ];

  if (isAlbum) {
    items.push(
      {
        label: t("contextMenu.openAsMasonry"),
        icon: "pi pi-th-large",
        command: () => {
          exp.setAlbumLayoutMode?.("masonry");
          handleNavigateMediaDir(item);
        },
      },
      {
        label: t("contextMenu.openAsCoverflow"),
        icon: "pi pi-clone",
        command: () => {
          exp.setAlbumLayoutMode?.("coverflow");
          handleNavigateMediaDir(item);
        },
      },
      {
        label: t("contextMenu.openAsTimeline"),
        icon: "pi pi-calendar",
        command: () => {
          exp.setAlbumLayoutMode?.("timeline");
          handleNavigateMediaDir(item);
        },
      },
      {
        label: t("contextMenu.openAsMap"),
        icon: "pi pi-map-marker",
        command: () => {
          exp.setAlbumLayoutMode?.("map");
          handleNavigateMediaDir(item);
        },
      }
    );
  }

  if (isVideo) {
    if (!item.is_movie) {
      items.push({
        label: t("devicesPanel.markAsMovie"),
        icon: "pi pi-video",
        command: async () => {
          await exp.markDirectoryAsMovie(item, true);
          toast.add({
            severity: "success",
            summary: t("devicesPanel.setMovieGalleryToast"),
            detail: item.dir_name,
            life: 2500,
          });
        },
      });
    } else {
      items.push({
        label: t("devicesPanel.unmarkMovie"),
        icon: "pi pi-undo",
        command: async () => {
          await exp.markDirectoryAsMovie(item, false);
          toast.add({
            severity: "info",
            summary: t("devicesPanel.restoredVideoToast"),
            detail: item.dir_name,
            life: 2500,
          });
        },
      });
    }
  }

  if (item.is_local) {
    items.push({
      label: t("contextMenu.openInExplorer"),
      icon: "pi pi-external-link",
      command: () => {
        props.fn.explorer.openInExplorer(item.dir_path);
      },
    });
  }

  items.push(
    { separator: true },
    {
      label: isAlbum ? t("album.notAlbum") : isVideo ? t("threePanel.notVideo") : t("common.remove"),
      icon: "pi pi-ban",
      class: "text-rose-500!",
      command: async () => {
        const typeKey = isAlbum ? "album" : isVideo ? "video" : "music";
        await exp.markDirectoryNotMedia?.(typeKey, item);
        toast.add({
          severity: "info",
          summary: isAlbum ? t("album.notAlbum") : isVideo ? t("threePanel.notVideo") : t("common.remove"),
          detail: item.dir_name,
          life: 3000,
        });
      },
    }
  );

  contextMenuItems.value = items;
  deviceContextMenu.value.show(event);
}

// 依据挂载点或对端 MAC 地址 / node_id 实时匹配最新设备/挂载备注名（若用户后续修改了名称，媒体中心自动同步展示最新备注）
function getLiveDeviceLabel(item: DiscoveredMediaDirItem): string {
  if (item.mount_id || item.device_id.startsWith("mount:")) {
    const targetMountId = item.mount_id || item.device_id.replace(/^mount:/, "");
    const matched = props.fn.mounts.mounts.find((m) => m.mount_id === targetMountId);
    if (matched) {
      return matched.name;
    }
    return item.device_name || t("device.networkMount");
  }
  if (item.is_local) return t("sidebar.local");
  const mac = (item.device_mac || "").trim().toUpperCase();
  const matched = props.fn.devices.allDevices.find(
    (d) => (mac && (d.mac_address || "").trim().toUpperCase() === mac) || d.id === item.device_id
  );
  if (matched) {
    return matched.remark || matched.name || item.device_name;
  }
  return item.device_name || t("sidebar.lanPeers");
}

const isLocalSelected = computed(() => {
  return (
    !props.fn.explorer.activeMount &&
    (props.fn.devices.selectedDeviceId === "local" || props.fn.devices.selectedDevice?.is_local === true)
  );
});

const handleNavigateToRoot = (dev: DeviceModel) => {
  const exp = props.fn.explorer as any;
  if (exp.activeMediaView !== undefined) exp.activeMediaView = "none";
  props.fn.explorer.currentPath = "";
  props.fn.explorer.loadShares(dev);
};

const handleSelectShare = (dev: DeviceModel, sharePath: string) => {
  props.fn.selectDeviceAndBrowse(dev, sharePath);
};

const getShareDisplayName = (share: any) => {
  return formatShareDisplayName(share.path, share.alias || share.name);
};

const showLocalDrives = ref(true);

const handlePickAndAddIndexedDir = async () => {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("localSpace.addIndexedDir"),
    });
    if (selected && typeof selected === "string") {
      const ok = await props.fn.explorer.addIndexedDir(selected, props.fn.devices.localDevice);
      if (ok) {
        toast.add({
          severity: "success",
          summary: t("localSpace.addedIndexedToast"),
          detail: selected,
          life: 2500,
        });
      } else {
        toast.add({
          severity: "warn",
          summary: t("shareManage.addFailed"),
          detail: props.fn.explorer.lastActionError || selected,
          life: 4500,
        });
      }
    }
  } catch (e: any) {
    toast.add({
      severity: "error",
      summary: t("common.error"),
      detail: e?.message || String(e),
      life: 3000,
    });
  }
};

const handlePickAndAddShare = async () => {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("devicesPanel.pickShareTitle"),
    });

    if (selected && typeof selected === "string") {
      const ok = await props.fn.explorer.addShare(selected, props.fn.devices.localDevice);
      if (ok) {
        toast.add({ severity: "success", summary: t("devicesPanel.addShareSuccess"), detail: selected, life: 3000 });
        props.fn.explorer.browse(props.fn.devices.localDevice, selected);
      } else {
        toast.add({
          severity: "warn",
          summary: t("devicesPanel.addShareFailed"),
          detail: props.fn.explorer.lastActionError || selected,
          life: 4500,
        });
      }
    }
  } catch (_) {
    emit("openShareManager");
  }
};

const showRenameLocalDialog = ref(false);
const tempLocalName = ref("");

const showRemarkDialog = ref(false);
const tempRemark = ref("");

const showRemoveConfirmDialog = ref(false);

const showConnectDialog = ref(false);
const targetIp = ref("");
const targetPort = ref("16850");
const isConnecting = ref(false);
const isRescanning = ref(false);

const handleRescanPeers = async () => {
  if (isRescanning.value) return;
  isRescanning.value = true;
  try {
    if (props.fn.devices.rescanPeers) {
      await props.fn.devices.rescanPeers();
    } else {
      await props.fn.devices.fetchPeers();
    }
    toast.add({
      severity: "success",
      summary: t("devicesPanel.scanComplete"),
      detail: t("devicesPanel.scanCompleteDetail"),
      life: 2500,
    });
  } catch (_) {
    await props.fn.devices.fetchPeers();
  } finally {
    isRescanning.value = false;
  }
};

const handleSelectDevice = (dev: DeviceModel) => {
  props.fn.selectDeviceAndBrowse(dev);
};

// 触发设备右键菜单（完全遵循 PrimeVue ContextMenu 标准规范与 Flutter 体验）
const handleDeviceContextMenu = (event: MouseEvent, dev: DeviceModel) => {
  targetDevice.value = dev;

  if (dev.is_local) {
    contextMenuItems.value = [
      {
        label: t("devicesPanel.renameLocalHeader"),
        icon: "pi pi-pencil",
        command: () => {
          tempLocalName.value = dev.name;
          showRenameLocalDialog.value = true;
        },
      },
    ];
  } else {
    contextMenuItems.value = [
      {
        label: dev.remark ? t("devicesPanel.editRemarkMenu") : t("devicesPanel.setRemarkHeader"),
        icon: "pi pi-pencil",
        command: () => {
          tempRemark.value = dev.remark || "";
          showRemarkDialog.value = true;
        },
      },
      {
        label: t("devicesPanel.sendFilesToPeer"),
        icon: "pi pi-upload",
        command: () => {
          props.fn.selectDeviceAndBrowse(dev);
          emit("openTransfer");
        },
      },
      {
        label: t("devicesPanel.testConnectivity"),
        icon: "pi pi-bolt",
        command: async () => {
          try {
            const ms = await props.fn.devices.pingDevice(dev);
            toast.add({
              severity: "success",
              summary: t("devicesPanel.pingSuccess"),
              detail: t("devicesPanel.pingSuccessDetail", { name: dev.remark || dev.name, ms }),
              life: 2500,
            });
          } catch (_) {
            toast.add({
              severity: "error",
              summary: t("devicesPanel.pingTimeout"),
              detail: t("devicesPanel.pingTimeoutDetail", { ip: dev.ip, port: dev.port }),
              life: 3500,
            });
          }
        },
      },
      {
        separator: true,
      },
      {
        label: t("devicesPanel.removeDeviceHeader"),
        icon: "pi pi-trash",
        class: "text-rose-500!",
        command: () => {
          showRemoveConfirmDialog.value = true;
        },
      },
    ];
  }

  deviceContextMenu.value.show(event);
};

// 保存本机名称
const saveLocalName = async () => {
  const name = tempLocalName.value.trim();
  if (!name) return;
  showRenameLocalDialog.value = false;
  const ok = await props.fn.devices.renameLocalDevice(name);
  if (ok) {
    toast.add({
      severity: "success",
      summary: t("devicesPanel.localNameUpdated"),
      detail: name,
      life: 2500,
    });
  } else {
    toast.add({
      severity: "error",
      summary: t("devicesPanel.updateFailed"),
      life: 2500,
    });
  }
};

// 保存对端备注
const savePeerRemark = async () => {
  if (!targetDevice.value) return;
  const remark = tempRemark.value.trim();
  const dev = targetDevice.value;
  showRemarkDialog.value = false;

  const ok = await props.fn.devices.setPeerRemark(dev.id, remark);
  if (ok) {
    toast.add({
      severity: "success",
      summary: t("devicesPanel.remarkUpdated"),
      detail: remark ? t("devicesPanel.remarkTaggedDetail", { remark }) : t("devicesPanel.remarkClearedDetail"),
      life: 2500,
    });
  } else {
    toast.add({
      severity: "error",
      summary: t("devicesPanel.saveRemarkFailed"),
      life: 2500,
    });
  }
};

// 确认移除对端设备
const confirmRemovePeer = async () => {
  if (!targetDevice.value) return;
  const dev = targetDevice.value;
  showRemoveConfirmDialog.value = false;

  const ok = await props.fn.devices.removePeer(dev.id);
  if (ok) {
    toast.add({
      severity: "info",
      summary: t("devicesPanel.deviceRemoved"),
      detail: dev.remark || dev.name,
      life: 2500,
    });
  } else {
    toast.add({
      severity: "error",
      summary: t("devicesPanel.removeFailed"),
      life: 2500,
    });
  }
};

const handleConnectPeer = async () => {
  if (!targetIp.value.trim()) {
    toast.add({ severity: "warn", summary: t("devicesPanel.enterIpWarn"), life: 2500 });
    return;
  }
  isConnecting.value = true;
  try {
    const port = parseInt(targetPort.value.trim() || "16850", 10);
    const ok = await props.fn.devices.connectPeer(targetIp.value.trim(), port);
    if (ok) {
      toast.add({ severity: "success", summary: t("devicesPanel.connectSuccess"), detail: t("devicesPanel.connectSuccessDetail", { ip: targetIp.value }), life: 3000 });
      showConnectDialog.value = false;
      targetIp.value = "";
    } else {
      toast.add({ severity: "error", summary: t("devicesPanel.connectFailed"), detail: t("devicesPanel.connectFailedDetail"), life: 4000 });
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("devicesPanel.networkError"), detail: e.message, life: 4000 });
  } finally {
    isConnecting.value = false;
  }
};

const isAuthorizingFirewall = ref(false);
const handleAuthorizeFirewall = async () => {
  isAuthorizingFirewall.value = true;
  try {
    const ok = await props.fn.system.authorizeFirewall();
    if (ok) {
      toast.add({
        severity: "success",
        summary: t("devicesPanel.firewallAuthorized"),
        detail: t("devicesPanel.firewallAuthorizedDetail"),
        life: 4000,
      });
    } else {
      toast.add({
        severity: "warn",
        summary: t("devicesPanel.firewallNotEffective"),
        detail: t("devicesPanel.firewallNotEffectiveDetail"),
        life: 5000,
      });
    }
  } catch (e: any) {
    toast.add({
      severity: "error",
      summary: t("devicesPanel.firewallAuthFailed"),
      detail: e?.message || t("devicesPanel.firewallAuthFailedDetail"),
      life: 4000,
    });
  } finally {
    isAuthorizingFirewall.value = false;
  }
};
</script>
