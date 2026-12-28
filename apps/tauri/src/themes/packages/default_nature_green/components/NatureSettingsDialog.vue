<template>
  <Drawer
    v-model:visible="visible"
    position="right"
    :style="{ width: 'min(780px, 100vw)' }"
    class="nature-settings-drawer select-none"
    maskClass="nature-settings-mask"
    aria-labelledby="nature-settings-title"
    :modal="true"
    :dismissable="true"
  >
    <template #header>
      <div class="flex items-center gap-3">
        <span class="nature-settings-icon" aria-hidden="true"><Sliders :size="19" /></span>
        <h1 id="nature-settings-title" class="text-lg font-semibold text-slate-900 dark:text-slate-100">{{ t("settings.title") }}</h1>
      </div>
    </template>

    <div class="nature-settings-layout">
      <nav class="nature-settings-navigation" aria-labelledby="nature-settings-title">
        <button
          v-for="tab in tabOptions"
          :key="tab.value"
          type="button"
          @click="activeTab = tab.value"
          class="nature-settings-section-button"
          :aria-pressed="activeTab === tab.value"
        >
          <component :is="tab.icon" :size="16" aria-hidden="true" />
          <span>{{ tab.label }}</span>
        </button>
      </nav>

      <section ref="settingsContent" class="nature-settings-content" aria-labelledby="nature-settings-section-title">
        <h2 id="nature-settings-section-title" class="mb-5 text-lg font-semibold text-slate-900 dark:text-slate-100">
          {{ tabOptions.find((tab) => tab.value === activeTab)?.label }}
        </h2>
          <div v-show="activeTab === 'general'" class="space-y-5">
            <section aria-labelledby="nature-language-settings">
              <h3 id="nature-language-settings" class="nature-settings-group-title">{{ t("settings.groupLanguage") }}</h3>
              <div class="nature-settings-group">
                <div class="nature-settings-field" role="group" aria-labelledby="nature-language-label">
                  <div class="flex items-center gap-2 mb-1.5">
                    <Globe :size="15" class="text-emerald-600 dark:text-emerald-400 shrink-0" />
                    <label id="nature-language-label" class="nature-settings-label mb-0">{{ t("settings.language") }}</label>
                  </div>
                  <div class="grid grid-cols-3 gap-2">
                    <button
                      type="button"
                      class="nature-settings-choice justify-center py-2"
                      :aria-pressed="props.fn.system.languagePreference === 'auto'"
                      @click="props.fn.system.setLanguagePreference('auto')"
                    >
                      <span class="nature-settings-label text-xs">{{ t("settings.langAuto") }}</span>
                    </button>
                    <button
                      type="button"
                      class="nature-settings-choice justify-center py-2"
                      :aria-pressed="props.fn.system.languagePreference === 'zh-CN'"
                      @click="props.fn.system.setLanguagePreference('zh-CN')"
                    >
                      <span class="nature-settings-label text-xs">{{ t("settings.langZh") }}</span>
                    </button>
                    <button
                      type="button"
                      class="nature-settings-choice justify-center py-2"
                      :aria-pressed="props.fn.system.languagePreference === 'en-US'"
                      @click="props.fn.system.setLanguagePreference('en-US')"
                    >
                      <span class="nature-settings-label text-xs">{{ t("settings.langEn") }}</span>
                    </button>
                  </div>
                  <p class="nature-settings-hint mt-1.5">{{ t("settings.languageHint") }}</p>
                </div>
              </div>
            </section>

            <section aria-labelledby="nature-device-settings">
              <h3 id="nature-device-settings" class="nature-settings-group-title">{{ t("settings.groupDevice") }}</h3>
              <div class="nature-settings-group">
                <div class="nature-settings-field">
                  <label for="nature-node-name" class="nature-settings-label">{{ t("settings.nodeName") }}</label>
                  <div class="flex items-center gap-2">
                    <InputText id="nature-node-name" v-model="localNodeName" class="min-w-0 flex-1" />
                    <Button :label="t('settings.saveName')" severity="secondary" outlined size="small" class="shrink-0" @click="saveNodeName" />
                  </div>
                </div>

                <div class="nature-settings-field">
                  <label for="nature-inbox-dir" class="nature-settings-label">{{ t("settings.inboxDir") }}</label>
                  <div class="flex items-center gap-2">
                    <InputText id="nature-inbox-dir" v-model="inboxDir" class="min-w-0 flex-1 font-mono" placeholder="Downloads/LanMesh" />
                    <Button severity="secondary" outlined size="small" class="shrink-0 self-stretch" @click="pickInboxDir" :title="t('settingsExt.selectFolder')" :aria-label="t('settingsExt.selectFolder')">
                      <FolderOpen :size="16" />
                    </Button>
                  </div>
                  <p class="nature-settings-hint">{{ t("settings.inboxDirHint") }}</p>
                </div>

                <div class="nature-settings-field">
                  <div class="flex items-center justify-between mb-1.5">
                    <div class="flex items-center gap-1.5">
                      <label class="nature-settings-label mb-0">{{ t("settings.dataDir") }}</label>
                      <button
                        type="button"
                        class="p-0.5 text-slate-400 hover:text-emerald-600 dark:hover:text-emerald-400 rounded transition-colors cursor-pointer"
                        @click="refreshStorageStats"
                        :title="t('settings.refreshStorageStats')"
                        :disabled="isRefreshingStorage"
                      >
                        <RefreshCw :size="13" :class="isRefreshingStorage ? 'animate-spin text-emerald-600' : ''" />
                      </button>
                    </div>
                    <span v-if="props.fn.system.storageStats" class="text-xs font-semibold text-emerald-600 dark:text-emerald-400 bg-emerald-50 dark:bg-emerald-950/40 px-2 py-0.5 rounded border border-emerald-200/50 dark:border-emerald-800/40">
                      {{ t("settings.usedSpace", { size: formatBytes(props.fn.system.storageStats.total_used_bytes) }) }}
                    </span>
                  </div>
                  <div class="flex items-center gap-2">
                    <InputText :value="props.fn.system.storageStats?.current_data_dir || t('settingsExt.reading')" readonly class="min-w-0 flex-1 font-mono text-xs bg-slate-50 dark:bg-zinc-800/50" />
                    <Button severity="secondary" outlined size="small" class="shrink-0 self-stretch" @click="openDataDirInExplorer" :title="t('settingsExt.openInExplorer')" :aria-label="t('settingsExt.openInExplorer')">
                      <FolderOpen :size="16" />
                    </Button>
                    <Button :label="t('settings.changeStorageLocation')" severity="secondary" outlined size="small" class="shrink-0 font-medium self-stretch" @click="openMigrationModal" />
                  </div>
                  <div v-if="props.fn.system.storageStats" class="mt-2 text-xs text-slate-500 dark:text-zinc-400 flex flex-wrap items-center gap-x-4 gap-y-1">
                    <span>{{ t("settings.dbSize", { size: "" }) }}<strong class="text-slate-700 dark:text-zinc-200">{{ formatBytes(props.fn.system.storageStats.core_db_bytes + props.fn.system.storageStats.content_db_bytes) }}</strong></span>
                    <span>{{ t("settings.thumbCacheSize", { size: "" }) }}<strong class="text-slate-700 dark:text-zinc-200">{{ formatBytes(props.fn.system.storageStats.thumbnails_bytes) }}</strong></span>
                    <span>{{ t("settings.diskAvailable", { size: "" }) }}<strong class="text-slate-700 dark:text-zinc-200">{{ formatBytes(props.fn.system.storageStats.disk_free_bytes) }}</strong></span>
                  </div>
                  <p class="nature-settings-hint mt-1.5">
                    {{ t("settings.dataDirDesc") }}
                  </p>
                </div>
              </div>
            </section>

            <section aria-labelledby="nature-lifecycle-settings">
              <h3 id="nature-lifecycle-settings" class="nature-settings-group-title">{{ t("settings.groupLifecycle") }}</h3>
              <div class="nature-settings-group">
                <div class="nature-settings-field flex items-center justify-between gap-4">
                  <div>
                    <label for="nature-settings-autostart" class="nature-settings-label">{{ t("settings.autostart") }}</label>
                    <p class="nature-settings-hint">{{ t("settings.autostartDesc") }}</p>
                  </div>
                  <ToggleSwitch v-model="autostart" inputId="nature-settings-autostart" class="shrink-0" />
                </div>

                <div class="nature-settings-field" role="group" aria-labelledby="nature-settings-close-action">
                  <p id="nature-settings-close-action" class="nature-settings-label">{{ t("settings.closeAction") }}</p>
                  <div class="nature-settings-choices">
                    <button type="button" class="nature-settings-choice" :aria-pressed="closeAction === 'tray'" @click="closeAction = 'tray'">
                      <ShieldCheck :size="18" class="shrink-0" aria-hidden="true" />
                      <span>
                        <span class="nature-settings-label">{{ t("settings.closeToTray") }}</span>
                        <span class="nature-settings-hint">{{ t("settings.closeToTrayDesc") }}</span>
                      </span>
                    </button>
                    <button type="button" class="nature-settings-choice" :aria-pressed="closeAction === 'exit'" @click="closeAction = 'exit'">
                      <Power :size="18" class="shrink-0" aria-hidden="true" />
                      <span>
                        <span class="nature-settings-label">{{ t("settings.closeExit") }}</span>
                        <span class="nature-settings-hint">{{ t("settings.closeExitDesc") }}</span>
                      </span>
                    </button>
                  </div>
                </div>
              </div>
            </section>

            <!-- 桌面拖拽极速传送 -->
            <section aria-labelledby="nature-transfer-capsule-settings">
              <h3 id="nature-transfer-capsule-settings" class="nature-settings-group-title">{{ t("settingsExt.dragTransferTitle") }}</h3>
              <div class="nature-settings-group">
                <div class="nature-settings-field flex items-center justify-between gap-4">
                  <div>
                    <label for="nature-settings-drag-sensing" class="nature-settings-label">{{ t("settingsExt.dragCapsuleLabel") }}</label>
                    <p class="nature-settings-hint">{{ t("settingsExt.dragCapsuleDesc") }}</p>
                  </div>
                  <ToggleSwitch
                    inputId="nature-settings-drag-sensing"
                    v-model="dragSensing"
                    class="shrink-0"
                    @update:modelValue="toggleDragSensing"
                  />
                </div>
              </div>
            </section>

            <!-- 局域网协同加速 -->
            <section aria-labelledby="nature-compute-settings">
              <h3 id="nature-compute-settings" class="nature-settings-group-title">{{ t("settingsExt.collabTitle") }}</h3>
              <div class="nature-settings-group space-y-3">
                <div class="nature-settings-field flex items-center justify-between gap-4">
                  <div class="space-y-1 min-w-0 flex-1">
                    <div class="flex items-center gap-2">
                      <label class="nature-settings-label !mb-0 cursor-pointer" for="nature-enable-compute">
                        {{ t("settingsExt.collabLabel") }}
                      </label>
                      <span
                        v-if="!canAssist"
                        class="text-[10px] text-amber-700 dark:text-amber-400 bg-amber-500/10 border border-amber-500/20 px-1.5 py-0.5 rounded font-medium"
                      >
                        {{ t("settingsExt.collabUnavailable") }}
                      </span>
                      <span
                        v-else-if="assistMode === 'cloud'"
                        class="text-[10px] text-sky-600 dark:text-sky-400 bg-sky-500/10 border border-sky-500/20 px-1.5 py-0.5 rounded font-medium"
                      >
                        {{ t("settingsExt.collabUsingCloud") }}
                      </span>
                    </div>
                    <!-- 动态说明文字：根据本地显卡 / 云端接口 / 性能不足自适应通俗说明 -->
                    <p v-if="!canAssist" class="text-xs text-amber-700/90 dark:text-amber-400/90 leading-relaxed">
                      {{ t("settingsExt.collabLowPerfWarn") }}
                    </p>
                    <p v-else-if="assistMode === 'cloud'" class="text-xs text-sky-700 dark:text-sky-300 leading-relaxed">
                      {{ t("settingsExt.collabCloudDesc") }}
                    </p>
                    <p v-else class="nature-settings-hint">
                      {{ t("settingsExt.collabLocalDesc") }}
                    </p>
                  </div>
                  <ToggleSwitch
                    id="nature-enable-compute"
                    class="shrink-0"
                    :disabled="!canAssist"
                    :modelValue="canAssist && fn.system.enableCompute"
                    @update:modelValue="toggleComputeWorker"
                  />
                </div>

                <!-- 硬件状态与智能守护说明 (左右下增加精致内边距) -->
                <div class="px-3.5 pb-3 pt-2.5 border-t border-black/[0.04] dark:border-white/[0.05] flex flex-wrap items-center justify-between gap-2 text-xs text-slate-500 dark:text-slate-400">
                  <div
                    class="flex items-center gap-1.5 cursor-help hover:opacity-90 transition-opacity py-0.5 rounded select-none group"
                    v-tooltip.top="{
                      value: hardwareTooltipText,
                      showDelay: 100,
                      pt: {
                        text: '!text-[12px] !leading-relaxed !max-w-[400px] !whitespace-pre-line'
                      }
                    }"
                    :title="hardwareTooltipText"
                  >
                    <Cpu :size="14" class="text-primary shrink-0 group-hover:scale-105 transition-transform" />
                    <span>{{ t("settingsExt.localDeviceLabel") }}</span>
                    <span
                      v-if="isAssisting"
                      class="text-[11px] text-amber-600 dark:text-amber-400 bg-amber-500/10 border border-amber-500/20 px-2 py-0.5 rounded font-medium inline-flex items-center gap-1.5 animate-pulse"
                    >
                      <RotateCw :size="12" class="animate-spin text-amber-500" />
                      {{ t("settingsExt.assistingNow") }}
                    </span>
                    <span
                      v-else-if="assistMode === 'local'"
                      class="text-[11px] text-emerald-600 dark:text-emerald-400 bg-emerald-500/10 border border-emerald-500/20 px-1.5 py-0.5 rounded font-medium inline-flex items-center gap-0.5"
                    >
                      {{ t("settingsExt.localPowerReady") }}
                    </span>
                    <span
                      v-else-if="assistMode === 'cloud'"
                      class="text-[11px] text-sky-600 dark:text-sky-400 bg-sky-500/10 border border-sky-500/20 px-1.5 py-0.5 rounded font-medium inline-flex items-center gap-0.5"
                    >
                      {{ t("settingsExt.cloudAiConnected") }}
                    </span>
                    <span
                      v-else
                      class="text-[11px] text-slate-500 dark:text-slate-400 bg-slate-100 dark:bg-slate-800 border border-slate-200 dark:border-slate-700 px-1.5 py-0.5 rounded font-medium"
                    >
                      {{ t("settingsExt.localPowerLow") }}
                    </span>
                  </div>

                  <span
                    v-if="canAssist"
                    class="text-[11px] text-emerald-600 dark:text-emerald-400 font-medium bg-emerald-500/10 px-2 py-0.5 rounded-full"
                  >
                    {{ t("settingsExt.idleGuardTip") }}
                  </span>
                  <span
                    v-else
                    class="text-[11px] text-slate-400 dark:text-slate-500 bg-slate-100 dark:bg-slate-800 px-2 py-0.5 rounded-full"
                  >
                    {{ t("settingsExt.cloudConfigTip") }}
                  </span>
                </div>
              </div>
            </section>

            <section aria-labelledby="nature-version-settings">
              <h3 id="nature-version-settings" class="nature-settings-group-title">{{ t("settings.aboutTitle") }}</h3>
              <div class="nature-settings-group">
                <div class="nature-settings-field flex items-center justify-between gap-4">
                  <div>
                    <div class="flex items-center gap-2">
                      <span class="nature-settings-label !mb-0">{{ t("settings.version") }}</span>
                      <Tag :value="'v' + (fn.system.appVersion || '1.0.8')" severity="success" class="font-mono text-xs rounded-full px-2 py-0.5" />
                    </div>
                    <p class="nature-settings-hint">{{ t("settings.aboutDesc") }}</p>
                  </div>
                  <Button
                    :label="t('settings.checkUpdate')"
                    severity="secondary"
                    outlined
                    size="small"
                    class="shrink-0 text-xs px-3.5 py-1.5 rounded-xl font-normal flex items-center gap-1.5"
                    :loading="isCheckingUpdate"
                    @click="handleCheckUpdate"
                  >
                    <template #icon>
                      <RefreshCw :size="14" />
                    </template>
                  </Button>
                </div>
              </div>
            </section>

            <!-- 外部存储与网盘（WebDAV / 百度网盘 / 阿里云盘）索引与 MCP 读取权限 -->
            <section>
              <div class="flex items-center justify-between mb-2">
                <h3 class="nature-settings-group-title !mb-0">{{ t("localSpace.mountSearchTitle") }}</h3>
                <Button
                  size="small"
                  severity="secondary"
                  outlined
                  class="text-xs px-2.5 py-1"
                  @click="emit('openMountManager')"
                >
                  <span>{{ t("localSpace.mountSearchManageBtn") }}</span>
                </Button>
              </div>
              <p class="nature-settings-hint mb-2.5">{{ t("localSpace.mountSearchTip") }}</p>

              <div v-if="props.fn.mounts.mounts.length === 0" class="nature-settings-group">
                <div class="nature-settings-field text-xs text-slate-400">
                  {{ t("localSpace.mountSearchEmpty") }}
                </div>
              </div>

              <div v-else class="space-y-3">
                <div
                  v-for="mount in props.fn.mounts.mounts"
                  :key="mount.mount_id"
                  class="nature-settings-group"
                >
                  <div class="nature-settings-field flex items-center justify-between gap-2 pb-2 border-b border-black/[0.05] dark:border-white/[0.06]">
                    <div class="flex items-center gap-2 min-w-0">
                      <NatureMountProtocolIcon :protocol="mount.protocol" :size="18" class="shrink-0" />
                      <span class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate">{{ mount.name }}</span>
                      <span class="px-1.5 py-0.5 rounded text-[10px] uppercase font-mono font-bold bg-primary/10 text-primary shrink-0">
                        {{ mount.protocol }}
                      </span>
                    </div>
                    <span
                      class="w-2 h-2 rounded-full shrink-0"
                      :class="mount.status === 'active' ? 'bg-emerald-500' : mount.status === 'auth_expired' ? 'bg-amber-500' : 'bg-rose-500'"
                      :title="mount.status"
                    ></span>
                  </div>

                  <div class="nature-settings-field flex items-center justify-between gap-4">
                    <div class="min-w-0">
                      <label class="nature-settings-label">{{ t("localSpace.mountAllowIndexLabel") }}</label>
                      <p class="nature-settings-hint">{{ t("localSpace.mountAllowIndexHint") }}</p>
                    </div>
                    <ToggleSwitch
                      :modelValue="mount.allow_index_search ?? true"
                      :disabled="Boolean(updatingMountIds[mount.mount_id])"
                      class="shrink-0"
                      @update:modelValue="(val: boolean) => toggleMountPermission(mount, 'allow_index_search', val)"
                    />
                  </div>

                  <div class="nature-settings-field flex items-center justify-between gap-4">
                    <div class="min-w-0">
                      <label class="nature-settings-label">{{ t("localSpace.mountAllowMcpLabel") }}</label>
                      <p class="nature-settings-hint">{{ t("localSpace.mountAllowMcpHint") }}</p>
                    </div>
                    <ToggleSwitch
                      :modelValue="mount.allow_mcp_read ?? false"
                      :disabled="Boolean(updatingMountIds[mount.mount_id])"
                      class="shrink-0"
                      @update:modelValue="(val: boolean) => toggleMountPermission(mount, 'allow_mcp_read', val)"
                    />
                  </div>
                </div>
              </div>
            </section>
          </div>

          <!-- ==================== 1.5 本地搜索设置（除共享和深度解析以外的本机目录） ==================== -->
          <div v-show="activeTab === 'local_search'" class="space-y-5">
            <section>
              <h3 class="nature-settings-group-title">{{ t("localSpace.quickSearchTitle") }}</h3>
              <div class="nature-settings-group">
                <div class="nature-settings-field flex items-center justify-between gap-4">
                  <div class="min-w-0">
                    <label class="nature-settings-label">{{ t("localSpace.quickSearchEnabled") }}</label>
                    <p class="nature-settings-hint">{{ t("localSpace.quickSearchTip") }}</p>
                  </div>
                  <ToggleSwitch
                    :modelValue="quickIndexStatus?.config.enabled ?? false"
                    :disabled="!quickIndexStatus"
                    class="shrink-0"
                    @update:modelValue="toggleQuickIndexEnabled"
                  />
                </div>

                <div v-if="quickIndexStatus" class="nature-settings-field flex flex-wrap items-center justify-between gap-3">
                  <div class="space-y-1">
                    <div class="text-xs font-medium text-slate-700 dark:text-slate-200">
                      {{
                        t("localSpace.quickSearchStats", {
                          files: quickIndexStatus.stats.total_files.toLocaleString(),
                          dirs: quickIndexStatus.stats.total_dirs.toLocaleString(),
                          size: formatBytes(quickIndexStatus.stats.db_size_bytes),
                        })
                      }}
                    </div>
                    <p class="nature-settings-hint">
                      {{
                        quickIndexStatus.stats.last_reconciled_at
                          ? t("localSpace.quickSearchLastSync", {
                              time: new Date(quickIndexStatus.stats.last_reconciled_at).toLocaleString(),
                            })
                          : t("localSpace.quickSearchNeverSynced")
                      }}
                    </p>
                  </div>
                  <Button
                    size="small"
                    severity="secondary"
                    outlined
                    :disabled="!quickIndexStatus.config.enabled || quickIndexRefreshing"
                    class="shrink-0 text-xs px-3 py-1.5"
                    @click="handleRefreshQuickIndex"
                  >
                    <RefreshCw :size="13" class="mr-1.5" :class="{ 'animate-spin': quickIndexRefreshing }" />
                    <span>{{ t("localSpace.quickSearchRefreshNow") }}</span>
                  </Button>
                </div>
              </div>
            </section>

            <section v-if="quickIndexStatus">
              <h3 class="nature-settings-group-title">{{ t("localSpace.quickSearchSystemDirs") }}</h3>
              <div class="nature-settings-group">
                <div class="nature-settings-field">
                  <div class="flex flex-wrap gap-2">
                    <label
                      v-for="opt in quickSystemScopes"
                      :key="opt.key"
                      class="inline-flex items-center gap-1.5 rounded-lg border border-black/[0.08] dark:border-white/[0.1] px-2.5 py-1.5 text-xs cursor-pointer select-none hover:border-primary/40"
                    >
                      <Checkbox
                        :modelValue="quickIndexStatus.config.system_whitelist.includes(opt.key)"
                        :binary="true"
                        @update:modelValue="toggleQuickSystemScope(opt.key)"
                      />
                      <span>{{ opt.label }}</span>
                    </label>
                  </div>
                </div>

                <div v-if="quickIndexStatus.available_drives.length > 0" class="nature-settings-field">
                  <label class="nature-settings-label">{{ t("localSpace.quickSearchDriveDirs") }}</label>
                  <div class="flex flex-wrap gap-2 mt-1.5">
                    <label
                      v-for="drv in quickIndexStatus.available_drives"
                      :key="drv"
                      class="inline-flex items-center gap-1.5 rounded-lg border border-black/[0.08] dark:border-white/[0.1] px-2.5 py-1.5 text-xs font-mono cursor-pointer select-none hover:border-primary/40"
                    >
                      <Checkbox
                        :modelValue="isQuickDriveChecked(drv)"
                        :binary="true"
                        @update:modelValue="toggleQuickDrive(drv)"
                      />
                      <span>{{ drv }}</span>
                    </label>
                  </div>
                </div>

                <div class="nature-settings-field">
                  <div class="flex items-center justify-between mb-1.5">
                    <label class="nature-settings-label mb-0">{{ t("localSpace.quickSearchExcludeDirs") }}</label>
                    <Button
                      size="small"
                      severity="secondary"
                      outlined
                      class="text-xs px-2.5 py-1"
                      @click="pickAndAddQuickExclude"
                    >
                      <Plus :size="12" class="mr-1" />
                      <span>{{ t("localSpace.quickSearchAddExclude") }}</span>
                    </Button>
                  </div>
                  <div v-if="quickIndexStatus.config.exclude_dirs.length === 0" class="nature-settings-hint">
                    {{ t("localSpace.quickSearchNoExcludes") }}
                  </div>
                  <div v-else class="flex flex-wrap gap-1.5">
                    <span
                      v-for="ex in quickIndexStatus.config.exclude_dirs"
                      :key="ex"
                      class="inline-flex items-center gap-1.5 rounded-md bg-black/[0.04] dark:bg-white/[0.06] px-2.5 py-1 text-[11px] font-mono text-slate-600 dark:text-slate-300"
                    >
                      <span class="truncate max-w-[260px]" :title="ex">{{ ex }}</span>
                      <button
                        type="button"
                        @click="removeQuickExclude(ex)"
                        class="text-slate-400 hover:text-rose-500 cursor-pointer"
                      >
                        <Trash2 :size="12" />
                      </button>
                    </span>
                  </div>
                </div>
              </div>
            </section>

            <!-- 外部存储与网盘（WebDAV / 百度网盘 / 阿里云盘）索引与 MCP 读取权限 -->
            <section>
              <div class="flex items-center justify-between mb-2">
                <h3 class="nature-settings-group-title !mb-0">{{ t("localSpace.mountSearchTitle") }}</h3>
                <Button
                  size="small"
                  severity="secondary"
                  outlined
                  class="text-xs px-2.5 py-1"
                  @click="emit('openMountManager')"
                >
                  <span>{{ t("localSpace.mountSearchManageBtn") }}</span>
                </Button>
              </div>
              <p class="nature-settings-hint mb-2.5">{{ t("localSpace.mountSearchTip") }}</p>

              <div v-if="props.fn.mounts.mounts.length === 0" class="nature-settings-group">
                <div class="nature-settings-field text-xs text-slate-400">
                  {{ t("localSpace.mountSearchEmpty") }}
                </div>
              </div>

              <div v-else class="space-y-3">
                <div
                  v-for="mount in props.fn.mounts.mounts"
                  :key="mount.mount_id"
                  class="nature-settings-group"
                >
                  <div class="nature-settings-field flex items-center justify-between gap-2 pb-2 border-b border-black/[0.05] dark:border-white/[0.06]">
                    <div class="flex items-center gap-2 min-w-0">
                      <NatureMountProtocolIcon :protocol="mount.protocol" :size="18" class="shrink-0" />
                      <span class="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate">{{ mount.name }}</span>
                      <span class="px-1.5 py-0.5 rounded text-[10px] uppercase font-mono font-bold bg-primary/10 text-primary shrink-0">
                        {{ mount.protocol }}
                      </span>
                    </div>
                    <span
                      class="w-2 h-2 rounded-full shrink-0"
                      :class="mount.status === 'active' ? 'bg-emerald-500' : mount.status === 'auth_expired' ? 'bg-amber-500' : 'bg-rose-500'"
                      :title="mount.status"
                    ></span>
                  </div>

                  <div class="nature-settings-field flex items-center justify-between gap-4">
                    <div class="min-w-0">
                      <label class="nature-settings-label">{{ t("localSpace.mountAllowIndexLabel") }}</label>
                      <p class="nature-settings-hint">{{ t("localSpace.mountAllowIndexHint") }}</p>
                    </div>
                    <ToggleSwitch
                      :modelValue="mount.allow_index_search ?? true"
                      :disabled="Boolean(updatingMountIds[mount.mount_id])"
                      class="shrink-0"
                      @update:modelValue="(val: boolean) => toggleMountPermission(mount, 'allow_index_search', val)"
                    />
                  </div>

                  <div class="nature-settings-field flex items-center justify-between gap-4">
                    <div class="min-w-0">
                      <label class="nature-settings-label">{{ t("localSpace.mountAllowMcpLabel") }}</label>
                      <p class="nature-settings-hint">{{ t("localSpace.mountAllowMcpHint") }}</p>
                    </div>
                    <ToggleSwitch
                      :modelValue="mount.allow_mcp_read ?? false"
                      :disabled="Boolean(updatingMountIds[mount.mount_id])"
                      class="shrink-0"
                      @update:modelValue="(val: boolean) => toggleMountPermission(mount, 'allow_mcp_read', val)"
                    />
                  </div>
                </div>
              </div>
            </section>
          </div>

          <!-- ==================== 2. 快捷键设置 (分二级Menu: 系统 / 插件，插件下使用手风琴组件) ==================== -->
          <div v-show="activeTab === 'shortcuts'" class="space-y-4 text-sm font-sans">
            <!-- 二级导航 Menu: 系统 / 插件 (大圆角分段胶囊) -->
            <div class="flex items-center justify-center pb-1">
              <div class="max-w-[280px] w-full p-1 rounded-2xl bg-black/[0.04] dark:bg-white/[0.05] border border-black/[0.03] dark:border-white/[0.06] flex space-x-1 shadow-inner">
                <button
                  type="button"
                  @click="shortcutCategory = 'system'"
                  class="flex-1 flex items-center justify-center space-x-1.5 py-1.5 px-3 rounded-xl text-xs font-medium transition-all cursor-pointer"
                  :class="shortcutCategory === 'system'
                    ? 'bg-white dark:bg-slate-800 text-primary shadow-xs font-semibold'
                    : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'"
                >
                  <Sliders :size="14" />
                  <span>{{ t("settingsExt.systemShortcuts") }}</span>
                </button>
                <button
                  type="button"
                  @click="shortcutCategory = 'plugins'"
                  class="flex-1 flex items-center justify-center space-x-1.5 py-1.5 px-3 rounded-xl text-xs font-medium transition-all cursor-pointer"
                  :class="shortcutCategory === 'plugins'
                    ? 'bg-white dark:bg-slate-800 text-primary shadow-xs font-semibold'
                    : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'"
                >
                  <Blocks :size="14" />
                  <span>{{ t("settingsExt.pluginShortcuts") }}</span>
                </button>
              </div>
            </div>

            <!-- 二级视图 A：插件快捷键 (采用手风琴组件逐个放置) -->
            <div v-show="shortcutCategory === 'plugins'" class="space-y-3.5">
              <Accordion :value="expandedPluginIds" multiple class="space-y-3.5">
                <AccordionPanel
                  v-for="plugin in fn.plugin.plugins"
                  :key="plugin.id"
                  :value="plugin.id"
                  class="!border !border-black/[0.06] dark:!border-white/[0.08] !rounded-2xl !overflow-hidden !bg-white/60 dark:!bg-slate-900/40 !backdrop-blur-md !shadow-xs mb-3.5 transition-all"
                >
                  <AccordionHeader class="!p-4 hover:!bg-white/80 dark:hover:!bg-slate-800/60 transition-colors">
                    <div class="flex items-center space-x-3.5 min-w-0 pr-2">
                      <div class="w-10 h-10 rounded-xl bg-emerald-500/10 dark:bg-emerald-500/20 text-emerald-600 dark:text-emerald-400 flex items-center justify-center shrink-0 border border-emerald-500/20">
                        <Camera v-if="plugin.id === 'com.lanmesh.screenshot'" :size="20" />
                        <Puzzle v-else :size="20" />
                      </div>
                      <div class="text-left min-w-0">
                        <div class="flex items-center space-x-2">
                          <span class="font-semibold text-slate-800 dark:text-slate-100 text-base">{{ plugin.name }}</span>
                          <Tag :value="'v' + plugin.version" severity="secondary" class="font-mono text-xs rounded-full" />
                          <Tag :value="plugin.category" severity="secondary" class="text-xs rounded-full" />
                        </div>
                        <div class="text-xs text-slate-500 dark:text-slate-400 truncate mt-0.5 max-w-[280px]">
                          {{ plugin.description }}
                        </div>
                      </div>
                    </div>

                    <!-- 状态与快捷键徽标 -->
                    <div class="flex items-center space-x-2.5 shrink-0 ml-auto mr-2" @click.stop>
                      <Tag
                        v-if="plugin.hotkeys?.length"
                        :severity="plugin.hotkeys[0]?.current_key ? 'success' : 'secondary'"
                        :value="plugin.hotkeys[0]?.current_key || (plugin.hotkeys[0]?.conflict_with ? t('settingsExt.conflictCleared') : t('settingsExt.notSet'))"
                        class="font-mono text-xs font-semibold px-2.5 py-0.5 rounded-full"
                      />
                      <ToggleSwitch
                        v-if="plugin.hotkeys?.length"
                        class="shrink-0"
                        :modelValue="plugin.hotkeys[0]?.enabled"
                        @update:modelValue="(val: boolean) => toggleHotkeyEnabled(plugin.id, plugin.hotkeys[0].id, val, plugin.hotkeys[0].current_key)"
                      />
                    </div>
                  </AccordionHeader>

                  <AccordionContent class="!p-5 !pt-1">
                    <div class="space-y-4 pt-1">
                      <!-- 简介 -->
                      <div class="p-3.5 rounded-xl bg-black/[0.02] dark:bg-white/[0.03] text-sm text-slate-600 dark:text-slate-300 leading-relaxed border border-black/[0.04] dark:border-white/[0.04]">
                        {{ plugin.description }}
                      </div>

                      <!-- 插件专属快捷键设置卡片 -->
                      <div
                        v-for="hotkey in plugin.hotkeys"
                        :key="hotkey.id"
                        class="p-4 rounded-xl bg-white/70 dark:bg-slate-800/60 border border-slate-200/80 dark:border-slate-700/80 backdrop-blur-xs space-y-3"
                        :class="{ 'border-amber-400/80 dark:border-amber-500/80 bg-amber-50/40 dark:bg-amber-950/20': !!hotkey.conflict_with }"
                      >
                        <div class="flex items-center justify-between">
                          <div>
                            <div class="font-medium text-slate-800 dark:text-slate-100 text-sm flex items-center space-x-2">
                              <span>{{ hotkey.name }}</span>
                            </div>
                            <div v-if="hotkey.description" class="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
                              {{ hotkey.description }}
                            </div>
                          </div>
                          <div class="flex items-center space-x-2">
                            <Tag
                              :severity="hotkey.current_key ? 'success' : 'secondary'"
                              :value="hotkey.current_key || (hotkey.conflict_with ? t('settingsExt.autoCleared') : t('settingsExt.notSet'))"
                              class="font-mono text-xs font-semibold px-2.5 py-0.5 rounded-full"
                            />
                          </div>
                        </div>

                        <!-- 冲突提示 -->
                        <div
                          v-if="hotkey.conflict_with"
                          class="flex items-center space-x-2 p-2.5 rounded-xl bg-amber-500/10 text-amber-700 dark:text-amber-300 text-xs border border-amber-500/30"
                        >
                          <AlertTriangle :size="15" class="shrink-0 text-amber-600 dark:text-amber-400" />
                          <span class="leading-normal">
                            <strong>{{ t("settingsExt.shortcutConflictPrefix") }}</strong>{{ t("settingsExt.shortcutConflictBody", { holder: hotkey.conflict_with }) }}
                          </span>
                        </div>

                        <div class="flex items-center justify-between pt-1 border-t border-slate-100 dark:border-slate-700/50">
                          <div class="text-xs text-slate-500 dark:text-slate-400">
                            {{ t("settingsExt.defaultShortcut") }}<span class="font-mono font-medium text-slate-700 dark:text-slate-300">{{ hotkey.default_key }}</span>
                          </div>
                          <div class="flex items-center space-x-2">
                            <Button
                              :label="t('settingsExt.customShortcut')"
                              severity="secondary"
                              outlined
                              size="small"
                              class="text-xs py-1.5 px-3 rounded-xl font-normal"
                              @click="openHotkeyEditor(plugin.id, hotkey.id, hotkey.name, hotkey.current_key)"
                            />
                            <Button
                              v-if="plugin.id === 'com.lanmesh.screenshot'"
                              :label="t('settingsExt.testScreenshot')"
                              severity="secondary"
                              outlined
                              size="small"
                              class="text-xs py-1.5 px-3 rounded-xl font-normal flex items-center space-x-1.5"
                              :loading="isTestingScreenshot"
                              @click="handleTestScreenshot"
                            >
                              <template #icon>
                                <Camera :size="14" />
                              </template>
                            </Button>
                          </div>
                        </div>
                      </div>

                      <!-- 插件运行时交互按键（圆角无方块卡片） -->
                      <div v-if="plugin.id === 'com.lanmesh.screenshot'" class="space-y-2 pt-1">
                        <div class="text-xs font-medium text-slate-600 dark:text-slate-400 px-1">{{ t("settingsExt.screenshotBuiltinsTitle") }}</div>
                        <div class="grid grid-cols-2 gap-2 text-xs">
                          <div class="flex items-center justify-between p-2.5 rounded-xl bg-white/50 dark:bg-slate-800/40 border border-slate-200/60 dark:border-slate-700/60">
                            <span class="text-slate-700 dark:text-slate-300">{{ t("settingsExt.copyColorAtCursor") }}</span>
                            <kbd class="px-2 py-0.5 rounded-lg bg-white dark:bg-slate-700 border border-slate-200 dark:border-slate-600 font-mono text-xs font-semibold shadow-xs">C</kbd>
                          </div>
                          <div class="flex items-center justify-between p-2.5 rounded-xl bg-white/50 dark:bg-slate-800/40 border border-slate-200/60 dark:border-slate-700/60">
                            <span class="text-slate-700 dark:text-slate-300">{{ t("settingsExt.finishAndCopy") }}</span>
                            <kbd class="px-2 py-0.5 rounded-lg bg-white dark:bg-slate-700 border border-slate-200 dark:border-slate-600 font-mono text-xs font-semibold shadow-xs">Enter</kbd>
                          </div>
                          <div class="flex items-center justify-between p-2.5 rounded-xl bg-white/50 dark:bg-slate-800/40 border border-slate-200/60 dark:border-slate-700/60">
                            <span class="text-slate-700 dark:text-slate-300">{{ t("settingsExt.undoAnnotation") }}</span>
                            <kbd class="px-2 py-0.5 rounded-lg bg-white dark:bg-slate-700 border border-slate-200 dark:border-slate-600 font-mono text-xs font-semibold shadow-xs">Ctrl + Z</kbd>
                          </div>
                          <div class="flex items-center justify-between p-2.5 rounded-xl bg-white/50 dark:bg-slate-800/40 border border-slate-200/60 dark:border-slate-700/60">
                            <span class="text-slate-700 dark:text-slate-300">{{ t("settingsExt.cancelSelectionExit") }}</span>
                            <span class="flex items-center space-x-1">
                              <kbd class="px-1.5 py-0.5 rounded-lg bg-white dark:bg-slate-700 border border-slate-200 dark:border-slate-600 font-mono text-xs font-semibold shadow-xs">ESC</kbd>
                              <span class="text-xs text-slate-400">{{ t("settingsExt.orRightClick") }}</span>
                            </span>
                          </div>
                        </div>
                      </div>
                    </div>
                  </AccordionContent>
                </AccordionPanel>
              </Accordion>
            </div>

            <!-- 二级视图 B：系统通用快捷键 -->
            <div v-show="shortcutCategory === 'system'" class="space-y-3">
              <!-- 极简快传小窗全局快捷键 -->
              <div class="p-4 rounded-2xl bg-white/70 dark:bg-slate-800/60 border border-slate-200/80 dark:border-slate-700/80 backdrop-blur-xs space-y-3">
                <div class="flex items-center justify-between gap-3">
                  <div class="min-w-0">
                    <div class="text-sm font-medium text-slate-800 dark:text-slate-100">
                      {{ t("settingsExt.miniWindowShortcutTitle") }}
                    </div>
                    <div class="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
                      {{ t("settingsExt.miniWindowShortcutDesc") }}
                    </div>
                  </div>
                  <div class="flex items-center space-x-2.5 shrink-0">
                    <Tag
                      :severity="fn.system.miniWindowHotkey ? 'success' : 'secondary'"
                      :value="fn.system.miniWindowHotkey || t('settingsExt.notSet')"
                      class="font-mono text-xs font-semibold px-2.5 py-0.5 rounded-full"
                    />
                    <ToggleSwitch
                      :modelValue="!!fn.system.miniWindowHotkey"
                      @update:modelValue="toggleMiniWindowHotkeyEnabled"
                    />
                  </div>
                </div>
                <div class="flex items-center justify-between pt-2 border-t border-slate-100 dark:border-slate-700/50">
                  <div class="text-xs text-slate-500 dark:text-slate-400">
                    {{ t("settingsExt.defaultShortcut") }}<span class="font-mono font-medium text-slate-700 dark:text-slate-300">Ctrl+`</span>
                  </div>
                  <div class="flex items-center space-x-2">
                    <Button
                      v-if="fn.system.miniWindowHotkey !== 'Ctrl+`'"
                      :label="t('settingsExt.resetDefaultShortcut')"
                      severity="secondary"
                      text
                      size="small"
                      class="text-xs py-1.5 px-2.5 rounded-xl font-normal"
                      @click="resetMiniWindowHotkey"
                    />
                    <Button
                      :label="t('settingsExt.customShortcut')"
                      severity="secondary"
                      outlined
                      size="small"
                      class="text-xs py-1.5 px-3 rounded-xl font-normal"
                      @click="openMiniWindowHotkeyEditor"
                    />
                  </div>
                </div>
              </div>

              <div class="space-y-2 text-xs">
                <div class="flex items-center justify-between p-3.5 rounded-2xl bg-white/60 dark:bg-slate-800/50 border border-slate-200/70 dark:border-slate-700/70 backdrop-blur-xs">
                  <div>
                    <div class="text-sm font-medium text-slate-800 dark:text-slate-200">{{ t("settingsExt.escCloseDesc") }}</div>
                    <div class="text-xs text-slate-400 mt-0.5">{{ t("settingsExt.escCloseHint") }}</div>
                  </div>
                  <kbd class="px-3 py-1 rounded-lg bg-white/90 dark:bg-slate-700 border border-slate-300 dark:border-slate-600 font-mono text-xs font-semibold shadow-xs">ESC</kbd>
                </div>

                <div class="flex items-center justify-between p-3.5 rounded-2xl bg-white/60 dark:bg-slate-800/50 border border-slate-200/70 dark:border-slate-700/70 backdrop-blur-xs">
                  <div>
                    <div class="text-sm font-medium text-slate-800 dark:text-slate-200">{{ t("settingsExt.spacePlayDesc") }}</div>
                    <div class="text-xs text-slate-400 mt-0.5">{{ t("settingsExt.spacePlayHint") }}</div>
                  </div>
                  <kbd class="px-3 py-1 rounded-lg bg-white/90 dark:bg-slate-700 border border-slate-300 dark:border-slate-600 font-mono text-xs font-semibold shadow-xs">Space</kbd>
                </div>

                <div class="flex items-center justify-between p-3.5 rounded-2xl bg-white/60 dark:bg-slate-800/50 border border-slate-200/70 dark:border-slate-700/70 backdrop-blur-xs">
                  <div>
                    <div class="text-sm font-medium text-slate-800 dark:text-slate-200">{{ t("settingsExt.arrowPreviewDesc") }}</div>
                    <div class="text-xs text-slate-400 mt-0.5">{{ t("settingsExt.arrowPreviewHint") }}</div>
                  </div>
                  <div class="flex items-center space-x-1.5">
                    <kbd class="px-2.5 py-1 rounded-lg bg-white/90 dark:bg-slate-700 border border-slate-300 dark:border-slate-600 font-mono text-xs font-semibold shadow-xs">←</kbd>
                    <kbd class="px-2.5 py-1 rounded-lg bg-white/90 dark:bg-slate-700 border border-slate-300 dark:border-slate-600 font-mono text-xs font-semibold shadow-xs">→</kbd>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <!-- ==================== 3. 插件管理 ==================== -->
          <div v-show="activeTab === 'plugins'" class="space-y-4 text-sm font-sans">
            <!-- 顶部轻量子菜单：所有 / 已安装 (使用大圆角 SelectButton) -->
            <div class="flex items-center justify-between pb-1">
              <SelectButton
                v-model="pluginFilterTab"
                :options="pluginFilterOptions"
                optionLabel="label"
                optionValue="value"
                :allowEmpty="false"
                class="plugin-filter-selectbutton text-sm rounded-xl"
              />
            </div>

            <!-- 插件卡片列表 -->
            <div class="space-y-3.5">
              <div
                v-if="displayedPlugins.length === 0"
                class="py-12 text-center text-slate-400 dark:text-slate-500 text-sm"
              >
                {{ t("settingsExt.noPlugins") }}
              </div>
              <div
                v-for="plugin in displayedPlugins"
                :key="plugin.id"
                class="p-4 rounded-2xl bg-white/60 dark:bg-slate-800/50 border border-slate-200/70 dark:border-slate-700/70 hover:border-slate-300 dark:hover:border-slate-600 backdrop-blur-xs transition-all space-y-3.5 shadow-xs"
              >
                <div class="flex items-start justify-between gap-3">
                  <div class="flex items-start space-x-3.5">
                    <div class="w-11 h-11 rounded-2xl bg-emerald-500/10 dark:bg-emerald-500/20 text-emerald-600 dark:text-emerald-400 flex items-center justify-center shrink-0 border border-emerald-500/20">
                      <Camera v-if="plugin.id === 'com.lanmesh.screenshot'" :size="22" />
                      <Puzzle v-else :size="22" />
                    </div>
                    <div>
                      <div class="flex items-center space-x-2">
                        <span class="font-semibold text-slate-800 dark:text-slate-100 text-base leading-snug">{{ plugin.name }}</span>
                        <Tag :value="'v' + plugin.version" severity="secondary" class="font-mono text-xs rounded-full" />
                      </div>
                      <div class="text-sm text-slate-600 dark:text-slate-300 mt-1 leading-relaxed">
                        {{ plugin.description }}
                      </div>
                    </div>
                  </div>

                  <!-- 状态徽标 -->
                  <div class="flex flex-col items-end space-y-1 shrink-0">
                    <Tag
                      v-if="plugin.status === 'active'"
                      :value="t('settings.toolsInstalled')"
                      severity="success"
                      icon="pi pi-check"
                      class="text-xs rounded-full"
                    />
                    <Tag
                      v-else
                      :value="t('settingsExt.freeTag')"
                      severity="secondary"
                      class="text-xs rounded-full"
                    />
                  </div>
                </div>

                <!-- 插件类型与快捷键/关联入口胶囊 -->
                <div class="flex flex-wrap items-center gap-2 pt-0.5 text-xs">
                  <Tag :value="t('settingsExt.categoryPrefix') + plugin.category" severity="secondary" class="text-xs rounded-full" />
                  <Tag
                    v-if="plugin.hotkeys?.length"
                    :value="t('settingsExt.wakeHotkeyPrefix') + (plugin.hotkeys[0]?.current_key || plugin.hotkeys[0]?.default_key)"
                    severity="secondary"
                    class="font-mono text-xs rounded-full"
                  />
                  <Tag
                    v-if="plugin.file_actions?.length"
                    :value="t('settingsExt.fileMenuPrefix') + plugin.file_actions.map((a) => a.label).join(' / ')"
                    severity="secondary"
                    class="text-xs rounded-full"
                  />
                </div>

                <!-- 操作栏 -->
                <div class="flex items-center justify-end space-x-2.5 pt-2.5 border-t border-slate-200/60 dark:border-slate-700/60">
                  <template v-if="plugin.status === 'active'">
                    <Button
                      v-if="!plugin.is_builtin"
                      :label="t('settingsExt.uninstall')"
                      icon="pi pi-trash"
                      severity="danger"
                      text
                      size="small"
                      class="text-xs py-1.5 px-3 rounded-xl font-normal"
                      @click="handleUninstallPlugin(plugin)"
                    />
                    <Button
                      v-if="plugin.hotkeys?.length"
                      :label="t('settingsExt.shortcutSettings')"
                      severity="secondary"
                      text
                      size="small"
                      class="text-xs py-1.5 px-3 rounded-xl font-normal"
                      @click="() => { activeTab = 'shortcuts'; shortcutCategory = 'plugins'; }"
                    >
                      <template #icon>
                        <Keyboard :size="15" class="mr-1" />
                      </template>
                    </Button>
                    <Button
                      :label="t('settingsExt.launchTest')"
                      severity="primary"
                      size="small"
                      class="text-xs py-1.5 px-4 rounded-xl font-normal"
                      @click="handleTriggerPlugin(plugin.id)"
                    >
                      <template #icon>
                        <Play :size="15" class="mr-1" />
                      </template>
                    </Button>
                  </template>
                  <template v-else>
                    <Button
                      :label="t('settingsExt.downloadInstall')"
                      severity="primary"
                      size="small"
                      class="text-xs py-1.5 px-4 rounded-xl font-normal"
                      :loading="fn.plugin.installingIds.has(plugin.id)"
                      @click="handleInstallPlugin(plugin)"
                    >
                      <template #icon>
                        <Download :size="15" class="mr-1" />
                      </template>
                    </Button>
                  </template>
                </div>
              </div>

              <!-- 更多插件开发中提示（仅在“所有插件”视图底部展示） -->
              <div
                v-if="pluginFilterTab === 'all'"
                class="py-5 px-4 rounded-2xl border border-dashed border-slate-200/90 dark:border-slate-700/80 bg-white/30 dark:bg-slate-800/20 text-center text-xs text-slate-400 dark:text-slate-500 flex items-center justify-center gap-1.5"
              >
                <Sparkles :size="14" class="text-emerald-500/70 dark:text-emerald-400/70 shrink-0" />
                <span>{{ t("settingsExt.morePluginsDeveloping") }}</span>
              </div>
            </div>
          </div>

          <!-- ==================== 3.5 辅助工具（按需下载外部增强组件） ==================== -->
          <div v-show="activeTab === 'tools'" class="space-y-4 text-sm font-sans">
            <div class="p-3.5 rounded-2xl border border-emerald-200/70 dark:border-emerald-800/40 bg-emerald-50/70 dark:bg-emerald-950/25 flex items-center justify-between gap-3">
              <div class="space-y-0.5">
                <div class="text-xs font-semibold text-emerald-900 dark:text-emerald-200">{{ t("settings.toolsBannerTitle") }}</div>
                <div class="text-[11px] text-emerald-800/80 dark:text-emerald-300/80 leading-relaxed">
                  {{ t("settings.toolsBannerDesc") }}
                </div>
              </div>
              <Button
                severity="secondary"
                outlined
                size="small"
                class="shrink-0 text-xs"
                :loading="props.fn.system.isLoadingAuxTools"
                @click="props.fn.system.fetchAuxTools()"
              >
                <RefreshCw :size="13" class="mr-1" />
                {{ t("settings.toolsRefresh") }}
              </Button>
            </div>

            <div class="space-y-3">
              <div
                v-for="tool in props.fn.system.auxTools"
                :key="tool.id"
                class="p-4 rounded-2xl border border-slate-200/70 dark:border-slate-700/70 bg-white/60 dark:bg-slate-800/50 backdrop-blur-xs space-y-3"
              >
                <div class="flex items-start justify-between gap-3">
                  <div class="min-w-0 flex-1 space-y-1">
                    <div class="flex items-center gap-2 flex-wrap">
                      <span class="font-semibold text-slate-900 dark:text-slate-100">{{ tool.name }}</span>
                      <Tag
                        v-if="tool.installed"
                        :value="t('settings.toolsInstalled')"
                        severity="success"
                        class="text-[10px] py-0 px-1.5"
                      />
                      <Tag
                        v-else-if="tool.state === 'downloading' || tool.state === 'extracting'"
                        :value="tool.state === 'extracting' ? t('settings.toolsExtracting') : t('settings.toolsDownloading')"
                        severity="info"
                        class="text-[10px] py-0 px-1.5"
                      />
                      <Tag
                        v-else-if="!tool.configured"
                        :value="t('settings.toolsUnconfigured')"
                        severity="warn"
                        class="text-[10px] py-0 px-1.5"
                      />
                      <span class="text-[11px] text-slate-400 dark:text-slate-500">{{ tool.size_hint }}</span>
                    </div>
                    <p class="text-xs text-slate-500 dark:text-slate-400 leading-relaxed">{{ tool.description }}</p>
                  </div>

                  <div class="flex items-center gap-2 shrink-0">
                    <Button
                      v-if="tool.state === 'downloading' || tool.state === 'extracting'"
                      size="small"
                      severity="danger"
                      outlined
                      class="text-xs py-1 px-2.5"
                      @click="props.fn.system.cancelAuxToolDownload(tool.id)"
                    >
                      {{ t("settings.toolsCancel") }}
                    </Button>
                    <template v-else-if="tool.installed">
                      <span class="inline-flex items-center gap-1 text-xs text-emerald-600 dark:text-emerald-400 font-medium">
                        <CheckCircle2 :size="14" />
                        {{ t("settings.toolsAvailable") }}
                      </span>
                      <Button
                        v-if="tool.can_uninstall"
                        size="small"
                        severity="secondary"
                        text
                        class="text-xs py-1 px-2 text-slate-500 hover:text-rose-600"
                        @click="handleUninstallAuxTool(tool)"
                      >
                        <Trash2 :size="13" class="mr-1" />
                        {{ t("settings.toolsClean") }}
                      </Button>
                    </template>
                    <template v-else>
                      <Button
                        size="small"
                        severity="secondary"
                        outlined
                        :loading="importingAuxToolId === tool.id"
                        :disabled="importingAuxToolId !== null"
                        class="text-xs py-1 px-2.5 whitespace-nowrap"
                        @click="handleImportAuxTool(tool)"
                      >
                        <FolderOpen :size="13" class="mr-1" />
                        {{ t("settings.toolsImportZip") }}
                      </Button>
                      <Button
                        size="small"
                        :severity="tool.configured ? 'success' : 'secondary'"
                        :outlined="!tool.configured"
                        :disabled="!tool.configured || importingAuxToolId !== null"
                        class="text-xs py-1 px-3 whitespace-nowrap"
                        @click="handleDownloadAuxTool(tool)"
                      >
                        <Download :size="13" class="mr-1" />
                        {{ tool.state === 'failed' ? t('settings.toolsRetry') : (tool.configured ? t('settings.toolsDownload') : t('settings.toolsNoUrl')) }}
                      </Button>
                    </template>
                  </div>
                </div>

                <!-- 下载进度条 -->
                <div v-if="tool.state === 'downloading' || tool.state === 'extracting'" class="space-y-1.5 pt-1">
                  <div class="w-full bg-slate-200/70 dark:bg-slate-700/60 rounded-full h-1.5 overflow-hidden">
                    <div
                      class="bg-emerald-500 h-1.5 rounded-full transition-all duration-300"
                      :style="{ width: `${Math.max(5, tool.progress_pct || 0)}%` }"
                    ></div>
                  </div>
                  <div class="flex items-center justify-between text-[11px] text-slate-500 dark:text-slate-400 font-mono">
                    <span class="inline-flex items-center gap-1">
                      <Loader2 :size="11" class="animate-spin text-emerald-500" />
                      {{ tool.speed_text || t('settingsExt.connectingDot') }}
                    </span>
                    <span>{{ tool.progress_pct }}%</span>
                  </div>
                </div>

                <!-- 错误提示 -->
                <div
                  v-if="tool.state === 'failed' && tool.error_message"
                  class="text-[11px] text-rose-600 dark:text-rose-400 bg-rose-50 dark:bg-rose-950/30 border border-rose-200/70 dark:border-rose-900/40 rounded-lg px-2.5 py-1.5"
                >
                  {{ tool.error_message }}
                </div>

                <!-- 保存位置 -->
                <div class="text-[11px] text-slate-400 dark:text-slate-500 flex items-center gap-1.5 truncate">
                  <span>{{ t("settings.toolsTargetDir") }}</span>
                  <code class="font-mono text-[10px] truncate select-text">{{ tool.target_dir }}</code>
                </div>
              </div>
            </div>
          </div>

          <!-- ==================== 4. 账号与服务凭据 (收拢 TMDB、网盘、WebDAV、SMB) ==================== -->
          <div v-show="activeTab === 'accounts'" class="space-y-6 text-sm font-sans">
            <!-- 模块 A：影视海报与元数据服务账号 (TMDB) -->
            <div class="space-y-3">
              <div class="text-xs font-semibold text-slate-400 dark:text-slate-500 uppercase tracking-wider px-1">
                {{ t("settingsExt.mediaMetaAccountTitle") }}
              </div>

              <div class="p-4 rounded-2xl border border-slate-200/70 dark:border-slate-700/70 bg-white/60 dark:bg-slate-800/50 backdrop-blur-xs space-y-3.5">
                <div class="flex items-center justify-between">
                  <div>
                    <div class="font-medium text-slate-800 dark:text-slate-100 flex items-center space-x-2 text-sm">
                      <span>🎬 TMDB (The Movie Database)</span>
                      <Tag v-if="fn.system.hasTmdbKey" :value="t('settingsExt.tmdbReady')" severity="success" class="text-xs rounded-full" />
                      <Tag v-else :value="t('settingsExt.tmdbUnconfigured')" severity="warn" class="text-xs rounded-full" />
                    </div>
                    <p class="text-xs text-slate-500 dark:text-slate-400 mt-1">
                      {{ t("settingsExt.tmdbDesc") }}
                    </p>
                  </div>
                  <div class="flex items-center space-x-2 shrink-0">
                    <button
                      type="button"
                      class="text-xs text-slate-500 hover:text-slate-700 dark:text-slate-400 dark:hover:text-slate-200 underline cursor-pointer"
                      @click="showTmdbHelp = !showTmdbHelp"
                    >
                      {{ showTmdbHelp ? t('settingsExt.hideGuide') : t('settingsExt.applyGuide') }}
                    </button>
                    <a
                      href="https://www.themoviedb.org/settings/api"
                      target="_blank"
                      class="text-xs text-primary hover:underline font-medium"
                    >
                      {{ t("settingsExt.applyKeyLink") }}
                    </a>
                  </div>
                </div>

                <!-- 展开的申请指引卡片 -->
                <div v-if="showTmdbHelp || !fn.system.hasTmdbKey" class="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/20 text-xs space-y-2 text-amber-950 dark:text-amber-100">
                  <div class="font-semibold text-amber-900 dark:text-amber-200">
                    {{ t("settingsExt.tmdbStepsTitle") }}
                  </div>
                  <ol class="list-decimal pl-4 space-y-1 leading-relaxed">
                    <li>{{ t("settingsExt.tmdbStep1") }}</li>
                    <li>{{ t("settingsExt.tmdbStep2Prefix") }}<strong>{{ t("settingsExt.tmdbStep2Highlight") }}</strong>{{ t("settingsExt.tmdbStep2Suffix") }}</li>
                    <li>
                      {{ t("settingsExt.tmdbStep3") }}
                      <Button
                        :label="t('settingsExt.copyEnglishDesc')"
                        size="small"
                        severity="secondary"
                        class="text-xs py-0.5 px-2 ml-1"
                        @click="copyTmdbSummary"
                      />
                    </li>
                    <li>{{ t("settingsExt.tmdbStep4") }}</li>
                  </ol>
                </div>

                <!-- TMDB 输入区域 -->
                <div class="space-y-3 pt-1 border-t border-slate-100 dark:border-slate-700/50">
                  <div>
                    <label class="block text-xs text-slate-600 dark:text-slate-300 font-medium mb-1.5">API Key (v3 auth)</label>
                    <InputText
                      v-model="tmdbKeyInput"
                      type="password"
                      class="w-full text-xs font-mono py-2 px-3 rounded-xl"
                      :placeholder="t('settingsExt.tmdbKeyPlaceholder')"
                    />
                  </div>
                  <div>
                    <label class="block text-xs text-slate-600 dark:text-slate-300 font-medium mb-1.5">{{ t("settingsExt.tmdbMirrorLabel") }}</label>
                    <InputText
                      v-model="tmdbBaseUrlInput"
                      class="w-full text-xs font-mono py-2 px-3 rounded-xl"
                      :placeholder="t('settingsExt.tmdbMirrorPlaceholder')"
                    />
                  </div>
                  <div class="flex justify-end pt-1">
                    <Button
                      :label="t('settingsExt.saveTmdbConfig')"
                      size="small"
                      class="text-xs py-1.5 px-3.5 rounded-xl"
                      :loading="isSavingTmdb"
                      @click="handleSaveTmdbConfig"
                    />
                  </div>
                </div>
              </div>
            </div>

            <!-- 模块 B：云端网盘与远程存储账号 -->
            <div class="space-y-3 pt-1">
              <div class="flex items-center justify-between px-1">
                <div class="text-xs font-semibold text-slate-400 dark:text-slate-500 uppercase tracking-wider">
                  {{ t("settingsExt.cloudAccountTitle") }}
                </div>
                <Button
                  :label="t('settingsExt.manageCloudAccounts')"
                  size="small"
                  severity="secondary"
                  outlined
                  class="text-xs py-1 px-3 rounded-xl flex items-center space-x-1"
                  @click="emit('openMountManager')"
                >
                  <template #icon>
                    <ExternalLink :size="13" class="mr-1" />
                  </template>
                </Button>
              </div>

              <!-- 已连接的外部云盘/存储列表 -->
              <div v-if="fn.mounts.mounts.length > 0" class="space-y-2.5">
                <div
                  v-for="mount in fn.mounts.mounts"
                  :key="mount.mount_id"
                  class="p-3.5 rounded-2xl bg-white/60 dark:bg-slate-800/50 border border-slate-200/70 dark:border-slate-700/70 backdrop-blur-xs flex items-center justify-between transition-all"
                >
                  <div class="flex items-center space-x-3 min-w-0 pr-3">
                    <NatureMountProtocolIcon :protocol="mount.protocol" :size="24" class="shrink-0" />
                    <div class="min-w-0">
                      <div class="flex items-center space-x-2">
                        <span class="font-medium text-slate-800 dark:text-slate-100 text-sm truncate">{{ mount.name }}</span>
                        <Tag
                          :value="mount.protocol.toUpperCase()"
                          severity="secondary"
                          class="font-mono text-xs rounded-full px-2 py-0.2"
                        />
                      </div>
                      <div class="text-xs text-slate-500 dark:text-slate-400 font-mono truncate mt-0.5">
                        {{ mount.endpoint_url || mount.root_path || mount.name }}
                      </div>
                    </div>
                  </div>

                  <div class="flex items-center space-x-2 shrink-0">
                    <Tag
                      v-if="mount.status === 'auth_expired' || mount.status === 'error'"
                      :value="t('settingsExt.authExpired')"
                      severity="warn"
                      class="text-xs rounded-full"
                    />
                    <Tag
                      v-else-if="mount.status === 'active' || mount.status === 'online'"
                      :value="t('settingsExt.connected')"
                      severity="success"
                      class="text-xs rounded-full"
                    />
                    <Tag
                      v-else
                      :value="t('settingsExt.ready')"
                      severity="secondary"
                      class="text-xs rounded-full"
                    />
                    <Button
                      size="small"
                      text
                      class="text-xs p-1 text-slate-400 hover:text-primary"
                      @click="emit('openMountManager', mount)"
                      :title="t('settingsExt.configureAccount')"
                    >
                      <Sliders :size="15" />
                    </Button>
                  </div>
                </div>
              </div>

              <!-- 尚未连接任何网盘时的友好引导卡片 -->
              <div
                v-else
                class="p-5 rounded-2xl border border-dashed border-slate-300 dark:border-slate-700 bg-white/30 dark:bg-slate-800/20 text-center space-y-2.5 backdrop-blur-xs"
              >
                <div class="w-10 h-10 rounded-2xl bg-primary/10 text-primary mx-auto flex items-center justify-center">
                  <Cloud :size="20" />
                </div>
                <div>
                  <div class="text-sm font-medium text-slate-700 dark:text-slate-200">
                    {{ t("settingsExt.noCloudTitle") }}
                  </div>
                  <div class="text-xs text-slate-400 mt-1 max-w-sm mx-auto">
                    {{ t("settingsExt.noCloudDesc") }}
                  </div>
                </div>
                <div class="pt-1">
                  <Button
                    :label="t('settingsExt.connectCloudBtn')"
                    size="small"
                    class="text-xs py-1.5 px-4 rounded-xl"
                    @click="emit('openMountManager')"
                  >
                    <template #icon>
                      <Plus :size="14" class="mr-1" />
                    </template>
                  </Button>
                </div>
              </div>
            </div>
          </div>

          <!-- ==================== 5. 外观与个性化 (纯净表现层：色彩模式 + 强调色色板) ==================== -->
          <div v-show="activeTab === 'appearance'" class="space-y-5 text-sm font-sans">
            <!-- 1. 深浅明暗色彩模式 -->
            <div>
              <label class="block font-medium text-slate-800 dark:text-slate-100 text-sm mb-2 px-1">
                {{ t("settings.themeMode") }}
              </label>
              <div class="grid grid-cols-2 gap-3">
                <div
                  @click="themeManager.setDarkMode(false)"
                  class="p-3.5 rounded-2xl border flex items-center space-x-3.5 cursor-pointer transition-all"
                  :class="[
                    !themeManager.isDarkMode
                      ? 'border-primary bg-primary-light/70 dark:bg-primary-950/40 text-primary dark:text-primary-200 font-medium ring-1 ring-primary/20 backdrop-blur-xs shadow-xs'
                      : 'border-slate-200/70 dark:border-slate-700/70 bg-white/60 dark:bg-slate-800/50 text-slate-700 dark:text-slate-300 hover:bg-white/80 dark:hover:bg-slate-800/80 backdrop-blur-xs'
                  ]"
                >
                  <div class="w-10 h-10 rounded-xl bg-amber-100 text-amber-600 flex items-center justify-center shrink-0">
                    <Sun :size="20" />
                  </div>
                  <div>
                    <div class="text-sm font-medium">{{ t("settings.lightMode") }}</div>
                    <div class="text-xs text-slate-500 dark:text-slate-400 font-normal mt-0.5">{{ t("settings.lightModeDesc") }}</div>
                  </div>
                </div>

                <div
                  @click="themeManager.setDarkMode(true)"
                  class="p-3.5 rounded-2xl border flex items-center space-x-3.5 cursor-pointer transition-all"
                  :class="[
                    themeManager.isDarkMode
                      ? 'border-primary bg-primary-light/70 dark:bg-primary-950/40 text-primary dark:text-primary-200 font-medium ring-1 ring-primary/20 backdrop-blur-xs shadow-xs'
                      : 'border-slate-200/70 dark:border-slate-700/70 bg-white/60 dark:bg-slate-800/50 text-slate-700 dark:text-slate-300 hover:bg-white/80 dark:hover:bg-slate-800/80 backdrop-blur-xs'
                  ]"
                >
                  <div class="w-10 h-10 rounded-xl bg-indigo-100 dark:bg-indigo-950/70 text-indigo-600 dark:text-indigo-400 flex items-center justify-center shrink-0">
                    <Moon :size="20" />
                  </div>
                  <div>
                    <div class="text-sm font-medium">{{ t("settings.darkMode") }}</div>
                    <div class="text-xs text-slate-500 dark:text-slate-400 font-normal mt-0.5">{{ t("settings.darkModeDesc") }}</div>
                  </div>
                </div>
              </div>
            </div>

            <!-- 2. 系统强调色预设 -->
            <div>
              <div class="flex items-center justify-between mb-2 px-1">
                <label class="block font-medium text-slate-800 dark:text-slate-100 text-sm">
                  {{ t("settingsExt.accentPresetsTitle") }}
                </label>
                <div class="flex items-center space-x-1.5 text-xs text-slate-500 dark:text-slate-400">
                  <span>{{ t("settingsExt.currentAccentLabel") }}</span>
                  <span
                    class="w-3 h-3 rounded-full inline-block"
                    :style="{ backgroundColor: themeManager.currentAccent.primary }"
                  ></span>
                  <span class="font-medium text-slate-800 dark:text-slate-200">{{ themeManager.currentAccent.name }}</span>
                </div>
              </div>

              <div class="p-4 bg-white/60 dark:bg-slate-800/50 rounded-2xl border border-slate-200/70 dark:border-slate-700/70 backdrop-blur-xs">
                <div class="grid grid-cols-6 gap-2.5">
                  <button
                    v-for="preset in themeManager.accentPresets"
                    :key="preset.key"
                    @click="themeManager.setAccentKey(preset.key)"
                    class="group flex flex-col items-center justify-center p-2 rounded-xl transition-all cursor-pointer"
                    :class="[
                      themeManager.currentAccentKey === preset.key
                        ? 'bg-white dark:bg-slate-700 shadow-xs ring-1 ring-slate-300 dark:ring-slate-600'
                        : 'hover:bg-white/60 dark:hover:bg-slate-700/50'
                    ]"
                    :title="`${preset.name} (${preset.primary})`"
                  >
                    <div
                      class="w-7 h-7 rounded-full flex items-center justify-center transition-transform group-hover:scale-110 shadow-sm relative"
                      :style="{
                        backgroundColor: preset.primary,
                        boxShadow: themeManager.currentAccentKey === preset.key
                          ? `0 0 0 2px ${themeManager.isDarkMode ? '#ffffff' : '#0f172a'}, 0 3px 8px ${preset.primary}66`
                          : '0 1px 2px rgba(0,0,0,0.1)'
                      }"
                    >
                      <Check
                        v-if="themeManager.currentAccentKey === preset.key"
                        :size="13"
                        class="text-white drop-shadow-md stroke-[2.5]"
                      />
                    </div>
                    <span
                      class="text-xs mt-1.5 truncate max-w-full text-center transition-colors"
                      :class="[
                        themeManager.currentAccentKey === preset.key
                          ? 'font-medium text-slate-900 dark:text-slate-100'
                          : 'text-slate-500 dark:text-slate-400'
                      ]"
                    >
                      {{ preset.name }}
                    </span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          <!-- ==================== 6. AI 与智能推理 ==================== -->
          <div v-show="activeTab === 'ai'">
            <NatureAiSettingsView :fn="fn" />
          </div>
      </section>

      <footer class="nature-settings-footer">
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="text-xs px-4 py-2 rounded-xl" @click="visible = false" />
        <Button size="small" class="text-xs px-5 py-2 font-normal rounded-xl flex items-center space-x-1.5" :loading="isSaving" @click="saveSettings">
          <Check :size="16" />
          <span>{{ t("settings.saveConfig") }}</span>
        </Button>
      </footer>
    </div>
  </Drawer>

  <!-- 自定义截图快捷键弹窗 -->
  <Dialog
    v-model:visible="customHotkeyDialogVisible"
    modal
    :header="t('settingsExt.customShortcutHeader', { title: editingHotkeyTarget?.title || '' })"
    :style="{ width: '380px', maxWidth: '92vw' }"
    class="select-none font-sans !rounded-2xl overflow-hidden"
  >
    <div class="space-y-3.5 py-1 text-sm font-sans">
      <p class="text-xs text-slate-500 dark:text-slate-400 leading-relaxed">
        {{ t("settingsExt.customShortcutDescPrefix") }}<span class="font-mono font-semibold text-primary">Ctrl+Shift+S</span>{{ t("settingsExt.customShortcutDescOr") }}<span class="font-mono font-semibold text-primary">Alt+S</span>{{ t("settingsExt.customShortcutDescSuffix") }}
      </p>

      <div>
        <div class="relative">
          <InputText
            v-model="customHotkeyInput"
            class="w-full text-xs font-mono py-2 px-3 rounded-xl pr-8"
            :placeholder="t('settingsExt.pressShortcutPlaceholder')"
            @keydown="handleKeyCapture"
          />
          <button
            v-if="customHotkeyInput"
            @click="customHotkeyInput = ''"
            class="absolute right-2.5 top-1/2 -translate-y-1/2 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 text-xs cursor-pointer"
            :title="t('common.clearSelect')"
          >
            ✕
          </button>
        </div>
      </div>
    </div>

    <template #footer>
      <div class="flex items-center justify-end space-x-2 pt-1">
        <Button :label="t('common.cancel')" severity="secondary" text size="small" class="text-xs px-3.5 py-1.5 rounded-xl" @click="customHotkeyDialogVisible = false" />
        <Button :label="t('common.confirm')" size="small" class="text-xs px-4 py-1.5 rounded-xl" :disabled="!customHotkeyInput.trim()" @click="applyCustomHotkey" />
      </div>
    </template>
  </Dialog>

  <!-- 存储位置安全迁移弹窗 -->
  <Dialog
    v-model:visible="migrationModalVisible"
    modal
    :header="t('settingsExt.migrationModalHeader')"
    :style="{ width: '520px' }"
    class="nature-settings-dialog"
    :closable="!isMigrating"
  >
    <div class="space-y-4 py-1">
      <p class="text-xs text-slate-600 dark:text-zinc-300 leading-relaxed">
        {{ t("settingsExt.migrationModalDesc") }}
      </p>

      <!-- 当前位置与目标位置对比 -->
      <div class="bg-slate-50 dark:bg-zinc-800/60 p-3 rounded-lg border border-slate-200 dark:border-zinc-700 space-y-2.5 text-xs">
        <div>
          <span class="text-slate-400 dark:text-zinc-400 block mb-0.5">{{ t("settingsExt.currentDirLabel") }}</span>
          <span class="font-mono text-slate-700 dark:text-zinc-200 break-all select-all">{{ props.fn.system.storageStats?.current_data_dir }}</span>
        </div>
        <div class="pt-2 border-t border-slate-200/60 dark:border-zinc-700/60">
          <span class="text-slate-400 dark:text-zinc-400 block mb-1">{{ t("settingsExt.newDirLabel") }}</span>
          <div class="flex items-center gap-2">
            <InputText v-model="migrationTargetDir" :placeholder="t('settingsExt.pickNewFolderPlaceholder')" class="flex-1 font-mono text-xs" :disabled="isMigrating" />
            <Button severity="secondary" size="small" outlined class="shrink-0" @click="pickMigrationTargetDir" :disabled="isMigrating">
              <FolderOpen :size="16" class="mr-1" />
              {{ t("settingsExt.chooseDir") }}
            </Button>
          </div>
        </div>
      </div>

      <!-- 空间预检结果卡片 -->
      <div v-if="isCheckingPreflight" class="flex items-center justify-center gap-2 py-3 text-xs text-slate-500">
        <RefreshCw :size="14" class="animate-spin text-emerald-600" />
        <span>{{ t("settingsExt.checkingDisk") }}</span>
      </div>

      <div v-else-if="preflightResult" class="p-3 rounded-lg border text-xs" :class="preflightResult.can_migrate ? 'bg-emerald-50/60 border-emerald-200 dark:bg-emerald-950/20 dark:border-emerald-800/40' : 'bg-rose-50/60 border-rose-200 dark:bg-rose-950/20 dark:border-rose-800/40'">
        <div class="flex items-center gap-2 mb-2">
          <CheckCircle2 v-if="preflightResult.can_migrate" :size="16" class="text-emerald-600 dark:text-emerald-400 shrink-0" />
          <AlertTriangle v-else :size="16" class="text-rose-600 dark:text-rose-400 shrink-0" />
          <span class="font-medium" :class="preflightResult.can_migrate ? 'text-emerald-800 dark:text-emerald-300' : 'text-rose-800 dark:text-rose-300'">
            {{ preflightResult.can_migrate ? t('settingsExt.diskReady') : t('settingsExt.cannotMigrate') }}
          </span>
        </div>
        <div class="grid grid-cols-2 gap-2 text-slate-600 dark:text-zinc-300">
          <div>{{ t("settingsExt.currentDataSize") }}<strong>{{ formatBytes(preflightResult.current_used_bytes) }}</strong></div>
          <div>{{ t("settingsExt.targetDiskFree") }}<strong>{{ formatBytes(preflightResult.target_disk_free_bytes) }}</strong></div>
          <div>{{ t("settingsExt.requiredSpace") }}<strong>{{ formatBytes(preflightResult.required_bytes) }}</strong> <span class="text-slate-400">{{ t("settingsExt.safetyMargin") }}</span></div>
        </div>
        <p v-if="preflightResult.reason" class="mt-2 text-rose-600 dark:text-rose-400 font-medium leading-relaxed">
          {{ preflightResult.reason }}
        </p>
      </div>

      <!-- 清理原目录选项 -->
      <div v-if="preflightResult?.can_migrate" class="flex items-center gap-2 pt-1">
        <input type="checkbox" id="cleanup-source-cb" v-model="cleanupSourceAfterMigration" class="rounded border-slate-300 text-emerald-600 focus:ring-emerald-500 cursor-pointer" :disabled="isMigrating" />
        <label for="cleanup-source-cb" class="text-xs text-slate-700 dark:text-zinc-300 cursor-pointer select-none">
          {{ t("settingsExt.cleanupSourceLabel") }}
        </label>
      </div>

      <!-- 迁移进度与状态 -->
      <div v-if="isMigrating" class="p-3 bg-amber-50 dark:bg-amber-950/20 border border-amber-200 dark:border-amber-800/40 rounded-lg text-xs space-y-2">
        <div class="flex items-center gap-2 text-amber-800 dark:text-amber-300 font-medium">
          <RefreshCw :size="14" class="animate-spin text-amber-600" />
          <span>{{ t("settingsExt.migratingProgressTitle") }}</span>
        </div>
        <p class="text-slate-500 dark:text-zinc-400">
          {{ t("settingsExt.migratingProgressDesc") }}
        </p>
      </div>
    </div>

    <template #footer>
      <div class="flex items-center justify-end gap-2 pt-2">
        <Button :label="t('common.cancel')" severity="secondary" outlined size="small" @click="migrationModalVisible = false" :disabled="isMigrating" />
        <Button
          :label="t('settingsExt.startSafeMigration')"
          severity="primary"
          size="small"
          :loading="isMigrating"
          :disabled="!preflightResult?.can_migrate || isMigrating"
          @click="executeMigration"
        />
      </div>
    </template>
  </Dialog>
</template>

<script setup lang="ts">
import { ref, computed, watch } from "vue";
import Drawer from "primevue/drawer";
import InputText from "primevue/inputtext";
import Button from "primevue/button";
import ToggleSwitch from "primevue/toggleswitch";
import Checkbox from "primevue/checkbox";
import SelectButton from "primevue/selectbutton";
import Tag from "primevue/tag";
import Dialog from "primevue/dialog";
import Accordion from "primevue/accordion";
import AccordionPanel from "primevue/accordionpanel";
import AccordionHeader from "primevue/accordionheader";
import AccordionContent from "primevue/accordioncontent";
import {
  ShieldCheck,
  Power,
  Sliders,
  Palette,
  Sun,
  Moon,
  Check,
  Sparkles,
  FolderOpen,
  Camera,
  Keyboard,
  Blocks,
  AlertTriangle,
  Play,
  Puzzle,
  Download,
  KeyRound,
  ExternalLink,
  Plus,
  Cloud,
  RefreshCw,
  Cpu,
  CheckCircle2,
  Wrench,
  Trash2,
  Loader2,
  Globe,
  Search,
} from "lucide-vue-next";
import { useNatureI18n } from "../i18n";
import { formatBytes } from "../../../../core/utils/format";
import type { StoragePreflightModel, AuxToolItem, QuickIndexStatusResponse } from "../../../../core/types";
import { ApiService } from "../../../../core/services/api";
import { useToast } from "primevue/usetoast";
import { useThemeManager } from "../../../theme_manager";
import NatureAiSettingsView from "./NatureAiSettingsView.vue";
import NatureMountProtocolIcon from "../icons/NatureMountProtocolIcon.vue";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const emit = defineEmits<{
  (e: "openMountManager", mount?: any): void;
}>();

const { t } = useNatureI18n();
const themeManager = useThemeManager();
const activeTab = ref<"general" | "local_search" | "shortcuts" | "plugins" | "tools" | "accounts" | "appearance" | "ai">("general");
const settingsContent = ref<HTMLElement | null>(null);
watch(activeTab, (tab) => {
  if (settingsContent.value) settingsContent.value.scrollTop = 0;
  if (tab === "ai") {
    props.fn.ai.loadAll(props.fn.devices.localDevice.endpoint);
  } else if (tab === "local_search") {
    loadQuickIndexStatus();
    props.fn.mounts.loadMounts();
  } else if (tab === "plugins" || tab === "shortcuts") {
    props.fn.plugin.fetchPlugins(props.fn.devices.localDevice.endpoint);
  } else if (tab === "tools") {
    props.fn.system.fetchAuxTools();
  }
}, { flush: "post" });
const shortcutCategory = ref<"plugins" | "system">("system");
const expandedPluginIds = ref<string[]>(["com.lanmesh.screenshot"]);

const tabOptions = computed(() => [
  { label: t("settings.tabGeneral"), value: "general", icon: Sliders },
  { label: t("settings.tabLocalSearch"), value: "local_search", icon: Search },
  { label: t("settings.tabShortcuts"), value: "shortcuts", icon: Keyboard },
  { label: t("settings.tabPlugins"), value: "plugins", icon: Blocks },
  { label: t("settings.tabTools"), value: "tools", icon: Wrench },
  { label: t("settings.tabAccounts"), value: "accounts", icon: KeyRound },
  { label: t("settings.tabAppearance"), value: "appearance", icon: Palette },
  { label: t("settings.tabAi"), value: "ai", icon: Sparkles },
] as const);

const visible = ref(false);
const isSaving = ref(false);
const toast = useToast();

const quickIndexStatus = ref<QuickIndexStatusResponse | null>(null);
const quickIndexRefreshing = ref(false);
const updatingMountIds = ref<Record<string, boolean>>({});

async function toggleMountPermission(
  mount: { mount_id: string; name: string },
  field: "allow_index_search" | "allow_mcp_read",
  val: boolean
) {
  if (updatingMountIds.value[mount.mount_id]) return;
  updatingMountIds.value = { ...updatingMountIds.value, [mount.mount_id]: true };
  try {
    const res = await props.fn.mounts.updateMount(mount.mount_id, { [field]: Boolean(val) });
    if (res.success) {
      toast.add({
        severity: "success",
        summary: t("localSpace.mountPermSaved", { name: mount.name }),
        life: 2000,
      });
    } else {
      toast.add({
        severity: "error",
        summary: t("localSpace.mountPermSaveFailed"),
        detail: res.message,
        life: 3500,
      });
    }
  } finally {
    const next = { ...updatingMountIds.value };
    delete next[mount.mount_id];
    updatingMountIds.value = next;
  }
}

const quickSystemScopes = computed(() => [
  { key: "desktop", label: t("localSpace.quickSearchScopeDesktop") },
  { key: "documents", label: t("localSpace.quickSearchScopeDocuments") },
  { key: "downloads", label: t("localSpace.quickSearchScopeDownloads") },
  { key: "pictures", label: t("localSpace.quickSearchScopePictures") },
  { key: "videos", label: t("localSpace.quickSearchScopeVideos") },
  { key: "music", label: t("localSpace.quickSearchScopeMusic") },
]);

async function loadQuickIndexStatus() {
  quickIndexStatus.value = await ApiService.getQuickIndexStatus();
}

async function saveQuickIndexConfig(nextCfg: QuickIndexStatusResponse["config"]) {
  const updated = await ApiService.updateQuickIndexConfig(nextCfg);
  if (updated) {
    quickIndexStatus.value = updated;
  }
}

async function toggleQuickIndexEnabled(val: boolean) {
  if (!quickIndexStatus.value) return;
  await saveQuickIndexConfig({ ...quickIndexStatus.value.config, enabled: Boolean(val) });
}

async function toggleQuickSystemScope(key: string) {
  if (!quickIndexStatus.value) return;
  const curr = new Set(quickIndexStatus.value.config.system_whitelist);
  if (curr.has(key)) curr.delete(key);
  else curr.add(key);
  await saveQuickIndexConfig({
    ...quickIndexStatus.value.config,
    system_whitelist: Array.from(curr),
  });
}

function isQuickDriveChecked(drv: string) {
  if (!quickIndexStatus.value) return false;
  const list = quickIndexStatus.value.config.included_drives;
  if (!list || list.length === 0) return false;
  return list.some((d) => d.toLowerCase() === drv.toLowerCase());
}

async function toggleQuickDrive(drv: string) {
  if (!quickIndexStatus.value) return;
  const currList = quickIndexStatus.value.config.included_drives || [];
  const exists = currList.some((d) => d.toLowerCase() === drv.toLowerCase());
  const nextArr = exists
    ? currList.filter((d) => d.toLowerCase() !== drv.toLowerCase())
    : [...currList, drv];
  await saveQuickIndexConfig({
    ...quickIndexStatus.value.config,
    included_drives: nextArr,
  });
}

async function pickAndAddQuickExclude() {
  if (!quickIndexStatus.value) return;
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({ directory: true, multiple: false });
    if (selected && typeof selected === "string") {
      const curr = quickIndexStatus.value.config.exclude_dirs;
      if (!curr.includes(selected)) {
        await saveQuickIndexConfig({
          ...quickIndexStatus.value.config,
          exclude_dirs: [...curr, selected],
        });
      }
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("localShareExt.pickDirFailed"), detail: e?.message, life: 3000 });
  }
}

async function removeQuickExclude(path: string) {
  if (!quickIndexStatus.value) return;
  await saveQuickIndexConfig({
    ...quickIndexStatus.value.config,
    exclude_dirs: quickIndexStatus.value.config.exclude_dirs.filter((d) => d !== path),
  });
}

async function handleRefreshQuickIndex() {
  quickIndexRefreshing.value = true;
  await ApiService.refreshQuickIndex();
  setTimeout(async () => {
    await loadQuickIndexStatus();
    quickIndexRefreshing.value = false;
  }, 1200);
}

const localNodeName = ref("");
const inboxDir = ref("");
const closeAction = ref<"tray" | "ask" | "exit">("tray");
const autostart = ref(false);
const dragSensing = ref(true);
const screenshotHotkey = ref("Ctrl+Alt+A");

async function toggleDragSensing(val: boolean) {
  dragSensing.value = val;
  await props.fn.system.setDragSensingEnabled(val, props.fn.devices.localDevice.endpoint);
}
const selectedHotkeyPreset = ref("Ctrl+Alt+A");

const pluginFilterTab = ref<"all" | "installed">("all");
const pluginFilterOptions = computed(() => [
  { label: t("settingsExt.pluginFilterAll", { count: props.fn.plugin.plugins.length }), value: "all" },
  { label: t("settingsExt.pluginFilterInstalled", { count: props.fn.plugin.installedPlugins.length }), value: "installed" },
]);
const displayedPlugins = computed(() => {
  return pluginFilterTab.value === "installed"
    ? props.fn.plugin.installedPlugins
    : props.fn.plugin.plugins;
});

const customHotkeyDialogVisible = ref(false);
const customHotkeyInput = ref("");
const isTestingScreenshot = ref(false);
const isCheckingUpdate = ref(false);
const editingHotkeyTarget = ref<
  | { kind: "plugin"; pluginId: string; hotkeyId: string; title: string }
  | { kind: "mini_window"; title: string }
  | null
>(null);

const handleCheckUpdate = async () => {
  isCheckingUpdate.value = true;
  try {
    const res = await props.fn.system.checkUpdate();
    toast.add({
      severity: "info",
      summary: t("settingsExt.toastCheckUpdate"),
      detail: `${res.message} (v${props.fn.system.appVersion || "1.0.8"})`,
      life: 2500,
    });
  } finally {
    setTimeout(() => {
      isCheckingUpdate.value = false;
    }, 400);
  }
};

const openHotkeyEditor = (pluginId: string, hotkeyId: string, title: string, currentVal?: string | null) => {
  editingHotkeyTarget.value = { kind: "plugin", pluginId, hotkeyId, title };
  customHotkeyInput.value = currentVal && currentVal !== "禁用" ? currentVal : "";
  customHotkeyDialogVisible.value = true;
};

const openMiniWindowHotkeyEditor = () => {
  editingHotkeyTarget.value = {
    kind: "mini_window",
    title: t("settingsExt.miniWindowShortcutTitle"),
  };
  customHotkeyInput.value = props.fn.system.miniWindowHotkey || "";
  customHotkeyDialogVisible.value = true;
};

const toggleMiniWindowHotkeyEnabled = async (enabled: boolean) => {
  const next = enabled ? (props.fn.system.miniWindowHotkey || "Ctrl+`") : "";
  const ok = await props.fn.system.updateMiniWindowHotkey(next, props.fn.devices.localDevice.endpoint);
  if (ok) {
    toast.add({
      severity: "success",
      summary: t("settingsExt.toastHotkeyUpdated"),
      detail: `${t("settingsExt.miniWindowShortcutTitle")}: ${next || t("settingsExt.toastCleared")}`,
      life: 2500,
    });
  } else {
    toast.add({
      severity: "error",
      summary: t("settingsExt.toastUpdateFailed"),
      detail: t("settingsExt.toastHotkeyConflictOs"),
      life: 3000,
    });
  }
};

const resetMiniWindowHotkey = async () => {
  const ok = await props.fn.system.updateMiniWindowHotkey("Ctrl+`", props.fn.devices.localDevice.endpoint);
  if (ok) {
    toast.add({
      severity: "success",
      summary: t("settingsExt.toastHotkeyUpdated"),
      detail: `${t("settingsExt.miniWindowShortcutTitle")}: Ctrl+\``,
      life: 2500,
    });
  } else {
    toast.add({
      severity: "error",
      summary: t("settingsExt.toastUpdateFailed"),
      detail: t("settingsExt.toastHotkeyConflictOs"),
      life: 3000,
    });
  }
};

const toggleHotkeyEnabled = async (pluginId: string, hotkeyId: string, enabled: boolean, currentKey?: string | null) => {
  await props.fn.plugin.updateHotkey(pluginId, hotkeyId, enabled, currentKey || null);
};

const handleInstallPlugin = async (plugin: any) => {
  const ok = await props.fn.plugin.installPlugin(plugin.id);
  if (ok) {
    toast.add({
      severity: "success",
      summary: t("settingsExt.toastPluginInstalled"),
      detail: t("settingsExt.toastPluginInstalledDetail", { name: plugin.name }),
      life: 3000,
    });
  }
};

const handleUninstallPlugin = async (plugin: any) => {
  await props.fn.plugin.uninstallPlugin(plugin.id);
  toast.add({
    severity: "info",
    summary: t("settingsExt.toastPluginUninstalled"),
    detail: t("settingsExt.toastPluginUninstalledDetail", { name: plugin.name }),
    life: 2000,
  });
};

const handleTriggerPlugin = async (pluginId: string) => {
  const success = await props.fn.plugin.triggerPlugin(pluginId);
  if (success) {
    toast.add({
      severity: "info",
      summary: t("settingsExt.toastPluginTriggered"),
      detail: t("settingsExt.toastPluginTriggeredDetail", { id: pluginId }),
      life: 2000,
    });
  } else {
    toast.add({
      severity: "warn",
      summary: t("settingsExt.toastPluginNoResp"),
      detail: t("settingsExt.toastPluginNoRespDetail", { id: pluginId }),
      life: 3000,
    });
  }
};

const handleKeyCapture = (e: KeyboardEvent) => {
  e.preventDefault();
  e.stopPropagation();

  if (["Control", "Alt", "Shift", "Meta"].includes(e.key)) {
    return;
  }

  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Win");

  let key = e.key;
  if (e.code === "Backquote" || key === "`" || key === "~" || key === "·") {
    key = "`";
  } else if (key === "Process" || key === "Unidentified") {
    if (e.code.startsWith("Key") && e.code.length === 4) {
      key = e.code.slice(3).toUpperCase();
    } else if (e.code.startsWith("Digit") && e.code.length === 6) {
      key = e.code.slice(5);
    } else if (/^F\d{1,2}$/.test(e.code)) {
      key = e.code;
    } else {
      const codeMap: Record<string, string> = {
        Space: "Space",
        Escape: "Esc",
        Tab: "Tab",
        Minus: "-",
        Equal: "=",
        BracketLeft: "[",
        BracketRight: "]",
        Backslash: "\\",
        Semicolon: ";",
        Quote: "'",
        Comma: ",",
        Period: ".",
        Slash: "/",
      };
      key = codeMap[e.code] || "";
    }
  } else if (key === " ") key = "Space";
  else if (key === "PrintScreen" || key === "Snapshot") key = "PrintScreen";
  else if (key === "Escape") key = "Esc";
  else if (key.length === 1) key = key.toUpperCase();

  if (!key) return;

  parts.push(key);
  customHotkeyInput.value = parts.join("+");
};

const applyCustomHotkey = async () => {
  if (!editingHotkeyTarget.value) return;
  const target = editingHotkeyTarget.value;
  const trimmed = customHotkeyInput.value.trim();
  const ok =
    target.kind === "mini_window"
      ? await props.fn.system.updateMiniWindowHotkey(trimmed, props.fn.devices.localDevice.endpoint)
      : await props.fn.plugin.updateHotkey(target.pluginId, target.hotkeyId, true, trimmed || null);
  if (ok) {
    customHotkeyDialogVisible.value = false;
    toast.add({
      severity: "success",
      summary: t("settingsExt.toastHotkeyUpdated"),
      detail: `${target.title}: ${trimmed || t("settingsExt.toastCleared")}`,
      life: 2500,
    });
  } else {
    toast.add({
      severity: "error",
      summary: t("settingsExt.toastUpdateFailed"),
      detail: t("settingsExt.toastHotkeyConflictOs"),
      life: 3000,
    });
  }
};

const handleTestScreenshot = async () => {
  if (isTestingScreenshot.value) return;
  isTestingScreenshot.value = true;
  try {
    const ok = await props.fn.system.triggerScreenshot(props.fn.devices.localDevice.endpoint);
    if (ok) {
      toast.add({
        severity: "success",
        summary: t("settingsExt.toastScreenshotStarted"),
        detail: t("settingsExt.toastScreenshotDetail"),
        life: 2500,
      });
    } else {
      toast.add({
        severity: "warn",
        summary: t("settingsExt.toastScreenshotNoResp"),
        detail: t("settingsExt.toastScreenshotNoRespDetail"),
        life: 3000,
      });
    }
  } catch (e: any) {
    toast.add({ severity: "error", summary: t("settingsExt.toastTestError"), detail: e.message, life: 3000 });
  } finally {
    setTimeout(() => {
      isTestingScreenshot.value = false;
    }, 800);
  }
};

async function open(tab?: "general" | "shortcuts" | "plugins" | "accounts" | "appearance" | "ai") {
  if (tab) {
    activeTab.value = tab;
  }
  localNodeName.value = props.fn.devices.localDevice.name;
  visible.value = true;
  await props.fn.system.fetchConfig(props.fn.devices.localDevice.endpoint);
  void props.fn.plugin.fetchPlugins(props.fn.devices.localDevice.endpoint);
  props.fn.system.fetchStorageStats();
  inboxDir.value = props.fn.system.inboxDir;
  closeAction.value = props.fn.system.closeAction;
  autostart.value = props.fn.system.autostart;
  dragSensing.value = props.fn.system.dragSensingEnabled;
  screenshotHotkey.value = props.fn.system.screenshotHotkey || "Ctrl+Alt+A";
  selectedHotkeyPreset.value = screenshotHotkey.value;
  props.fn.mounts.loadMounts();
  await props.fn.ai.loadAll(props.fn.devices.localDevice.endpoint);
}

// 1. 统一硬件显卡/处理器描述 (Single Source of Truth，优先读 AI 模块硬件信息)
const displayHardwareText = computed(() => {
  const hw = props.fn.ai.hardwareInfo;
  if (hw && (hw.is_dedicated_gpu || (hw.gpu_name && !hw.gpu_name.includes("CPU") && !hw.gpu_name.includes("通用")))) {
    if (hw.vram_mb >= 1024) {
      const gb = Math.round(hw.vram_mb / 1024);
      return t("settingsExt.vramGb", { gpu: hw.gpu_name, gb });
    } else if (hw.vram_mb > 0) {
      return t("settingsExt.vramMb", { gpu: hw.gpu_name, mb: hw.vram_mb });
    }
    return hw.gpu_name;
  }
  if (props.fn.system.hardwareGpu) {
    return props.fn.system.hardwareGpu;
  }
  return t("settingsExt.integratedCpuGpu");
});

// 2. 检查是否有本地充足算力 (显卡显存 >= 3GB 或包含 Apple 芯片或已有本地部署模型)
const isLocalPowerReady = computed(() => {
  const hw = props.fn.ai.hardwareInfo;
  if (hw) {
    if (hw.is_dedicated_gpu && hw.vram_mb >= 3000) return true;
    if (hw.gpu_name && hw.gpu_name.toLowerCase().includes("apple")) return true;
  }
  if (props.fn.ai.ollamaModels && props.fn.ai.ollamaModels.length > 0) return true;
  if (props.fn.system.canComputeAssist && props.fn.system.computeAssistMode === "local") return true;
  return false;
});

// 3. 检查是否有配置外部云端 AI 接口
const isCloudAiReady = computed(() => {
  if (props.fn.ai.cloudProviders && props.fn.ai.cloudProviders.length > 0) return true;
  if (props.fn.system.hasExternalAi || props.fn.system.computeAssistMode === "cloud") return true;
  return false;
});

// 4. 最终能否协同加速
const canAssist = computed(() => {
  return isLocalPowerReady.value || isCloudAiReady.value;
});

// 4.5 当前是否正在协助其他电脑计算
const isAssisting = computed(() => {
  const activeTask = props.fn.tasks?.activeTask;
  if (!activeTask || activeTask.status !== "running") return false;
  return (
    props.fn.tasks.isCollabAssistTask ||
    activeTask.task_id === "ai_dispatching" ||
    activeTask.title?.includes("正在为局域网") ||
    activeTask.title?.includes("协同计算")
  );
});

// 5. 当前协同加速模式: 'local' | 'cloud' | 'none'
const assistMode = computed(() => {
  if (isLocalPowerReady.value) return "local";
  if (isCloudAiReady.value) return "cloud";
  return "none";
});

// 6. 硬件整行悬停 Tooltip 文本
const hardwareTooltipText = computed(() => {
  const gpu = displayHardwareText.value;
  if (assistMode.value === "local") {
    return t("settingsExt.hwTooltipLocal", { gpu });
  }
  if (assistMode.value === "cloud") {
    return t("settingsExt.hwTooltipCloud", { gpu });
  }
  return t("settingsExt.hwTooltipNone", { gpu });
});

const toggleComputeWorker = async (val: boolean) => {
  try {
    const ok = await props.fn.system.setEnableCompute(val, props.fn.devices.localDevice.endpoint);
    if (ok) {
      toast.add({
        severity: val ? "success" : "info",
        summary: val ? t("settingsExt.toastCollabOn") : t("settingsExt.toastCollabOff"),
        detail: val ? t("settingsExt.toastCollabOnDetail") : t("settingsExt.toastCollabOffDetail"),
        life: 2500,
      });
    }
  } catch (e) {
    console.error("Failed to toggle compute worker:", e);
  }
};

const saveNodeName = async () => {
  if (!localNodeName.value.trim()) return;
  const ok = await props.fn.devices.renameLocalDevice(localNodeName.value.trim());
  if (ok) {
    toast.add({ severity: "success", summary: t("settingsExt.toastNameUpdated"), detail: localNodeName.value, life: 2500 });
  }
};

const pickInboxDir = async () => {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("settings.selectInboxDirTitle"),
    });
    if (selected && typeof selected === "string") {
      inboxDir.value = selected;
    }
  } catch (_) {}
};

const migrationModalVisible = ref(false);
const migrationTargetDir = ref("");
const isCheckingPreflight = ref(false);
const preflightResult = ref<StoragePreflightModel | null>(null);
const cleanupSourceAfterMigration = ref(true);
const isMigrating = ref(false);
const isRefreshingStorage = ref(false);

const refreshStorageStats = async () => {
  isRefreshingStorage.value = true;
  try {
    await props.fn.system.fetchStorageStats();
    toast.add({
      severity: "info",
      summary: t("settingsExt.toastRefreshed"),
      detail: t("settingsExt.toastStorageUpdated"),
      life: 1500,
    });
  } finally {
    setTimeout(() => {
      isRefreshingStorage.value = false;
    }, 400);
  }
};

const openDataDirInExplorer = async () => {
  const dir = props.fn.system.storageStats?.current_data_dir;
  if (dir) {
    const ok = await props.fn.system.openInExplorer(dir);
    if (!ok) {
      toast.add({
        severity: "warn",
        summary: t("settingsExt.toastOpenFailed"),
        detail: t("settingsExt.toastOpenExplorerFailed", { dir }),
        life: 3000,
      });
    }
  }
};

const openMigrationModal = () => {
  migrationTargetDir.value = "";
  preflightResult.value = null;
  cleanupSourceAfterMigration.value = true;
  isMigrating.value = false;
  migrationModalVisible.value = true;
};

const pickMigrationTargetDir = async () => {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("settings.selectDataDirTitle"),
    });
    if (selected && typeof selected === "string") {
      let dir = selected.trim();
      // 如果用户选择的是磁盘根目录 (例如 E:\ 或 E: 或 /)，或选中的文件夹不是 LanMesh，自动规范化为 LanMesh 子目录
      if (/^[a-zA-Z]:[\\/]?$/.test(dir) || dir === "/" || dir === "\\") {
        dir = dir.replace(/[\\/]+$/, "") + "\\LanMesh";
      } else {
        const parts = dir.split(/[\\/]/).filter(Boolean);
        const leaf = parts.length > 0 ? parts[parts.length - 1] : "";
        if (leaf.toLowerCase() !== "lanmesh") {
          const sep = dir.includes("/") ? "/" : "\\";
          dir = `${dir.replace(/[\\/]+$/, "")}${sep}LanMesh`;
        }
      }
      migrationTargetDir.value = dir;
      await runPreflightCheck(dir);
    }
  } catch (e) {
    console.warn("pickMigrationTargetDir error:", e);
  }
};

const runPreflightCheck = async (targetDir: string) => {
  if (!targetDir.trim()) {
    preflightResult.value = null;
    return;
  }
  isCheckingPreflight.value = true;
  try {
    const res = await props.fn.system.preflightStorage(targetDir);
    preflightResult.value = res;
    if (res?.target_dir && res.target_dir !== migrationTargetDir.value) {
      migrationTargetDir.value = res.target_dir;
    }
  } finally {
    isCheckingPreflight.value = false;
  }
};

let preflightDebounceTimer: any = null;
watch(migrationTargetDir, (newVal) => {
  if (preflightDebounceTimer) {
    clearTimeout(preflightDebounceTimer);
    preflightDebounceTimer = null;
  }
  if (!newVal || !newVal.trim()) {
    preflightResult.value = null;
    return;
  }
  preflightDebounceTimer = setTimeout(() => {
    runPreflightCheck(newVal);
  }, 400);
});

const executeMigration = async () => {
  if (!preflightResult.value?.can_migrate || !migrationTargetDir.value.trim()) return;
  isMigrating.value = true;
  const target = migrationTargetDir.value.trim();
  let migrated = false;

  try {
    const res = await props.fn.system.migrateStorage(
      target,
      cleanupSourceAfterMigration.value
    );
    if (res.success) {
      migrated = true;
    }
  } catch (e: any) {
    console.warn("[Migration] Direct wait returned with error, polling for daemon restart...", e);
  }

  // 轮询等待后台完成大批量文件复制并平滑重启（处理超大目录复制或连接重启场景）
  if (!migrated) {
    for (let i = 0; i < 20; i++) {
      await new Promise((r) => setTimeout(r, 2000));
      try {
        const stats = await props.fn.system.fetchStorageStats();
        if (
          stats &&
          stats.current_data_dir.toLowerCase().replace(/\\/g, "/") === target.toLowerCase().replace(/\\/g, "/")
        ) {
          migrated = true;
          break;
        }
      } catch (_) {}
    }
  } else {
    if (props.fn.system.storageStats) {
      props.fn.system.storageStats.current_data_dir = target;
    }
    await props.fn.system.fetchStorageStats();
  }

  if (migrated) {
    if (props.fn.system.storageStats) {
      props.fn.system.storageStats.current_data_dir = target;
    }
    toast.add({
      severity: "success",
      summary: t("settingsExt.toastMigrationSuccess"),
      detail: t("settingsExt.toastMigrationSuccessDetail"),
      life: 4000,
    });
    // 延迟 1.5 秒后再次刷新真实存储空间
    setTimeout(() => {
      props.fn.system.fetchStorageStats();
    }, 1500);
    setTimeout(() => {
      migrationModalVisible.value = false;
    }, 1500);
  } else {
    toast.add({
      severity: "error",
      summary: t("settingsExt.toastMigrationSlow"),
      detail: t("settingsExt.toastMigrationSlowDetail"),
      life: 6000,
    });
  }

  isMigrating.value = false;
};

const saveSettings = async () => {
  isSaving.value = true;
  try {
    const ok = await props.fn.system.updateConfig({
      inbox_dir: inboxDir.value,
      close_action: closeAction.value,
      autostart: autostart.value,
      drag_sensing_enabled: dragSensing.value,
    }, props.fn.devices.localDevice.endpoint);
    if (ok) {
      toast.add({ severity: "success", summary: t("settings.saveSuccess"), detail: t("settingsExt.toastConfigSavedDetail"), life: 2000 });
      visible.value = false;
    } else {
      toast.add({ severity: "error", summary: t("settings.saveFailed"), detail: t("settingsExt.toastConfigSaveFailedDetail"), life: 3000 });
    }
  } finally {
    isSaving.value = false;
  }
};

defineExpose({
  open,
});

const tmdbKeyInput = ref("");
const tmdbBaseUrlInput = ref("");
const isSavingTmdb = ref(false);
const showTmdbHelp = ref(false);

const TMDB_SUMMARY_TEMPLATE = "Personal home media library application used strictly for personal non-commercial organization, indexing, and viewing posters of family movies across local area network.";

async function copyTmdbSummary() {
  try {
    await navigator.clipboard.writeText(TMDB_SUMMARY_TEMPLATE);
    toast.add({
      severity: "success",
      summary: t("settingsExt.toastCopied"),
      detail: t("settingsExt.toastCopiedTmdbDetail"),
      life: 2500,
    });
  } catch {
    toast.add({
      severity: "warn",
      summary: t("settingsExt.toastCopyFailed"),
      detail: t("settingsExt.toastCopyManual"),
      life: 3000,
    });
  }
}

watch(visible, async (val: boolean) => {
  if (val) {
    await props.fn.system.fetchTmdbConfig();
    tmdbKeyInput.value = props.fn.system.tmdbApiKey || "";
    tmdbBaseUrlInput.value = props.fn.system.tmdbBaseUrl || "";
    props.fn.mounts.loadMounts();
  }
});

async function handleSaveTmdbConfig() {
  isSavingTmdb.value = true;
  try {
    const ok = await props.fn.system.saveTmdbConfig(
      tmdbKeyInput.value.trim(),
      tmdbBaseUrlInput.value.trim() || undefined
    );
    if (ok) {
      toast.add({
        severity: "success",
        summary: t("settings.saveSuccess"),
        detail: t("settingsExt.toastTmdbSavedDetail"),
        life: 2500,
      });
    } else {
      toast.add({
        severity: "error",
        summary: t("settings.saveFailed"),
        detail: t("settingsExt.toastTmdbSaveFailedDetail"),
        life: 3000,
      });
    }
  } finally {
    isSavingTmdb.value = false;
  }
}

const importingAuxToolId = ref<string | null>(null);

async function handleImportAuxTool(tool: AuxToolItem) {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "ZIP", extensions: ["zip"] }],
    });
    if (!selected || typeof selected !== "string") {
      return;
    }
    importingAuxToolId.value = tool.id;
    const res = await props.fn.system.importAuxTool(tool.id, selected);
    if (res.success) {
      toast.add({
        severity: "success",
        summary: t("settings.toolsImportSuccess"),
        detail: tool.name,
        life: 3000,
      });
    } else {
      toast.add({
        severity: "error",
        summary: t("settings.toolsImportFailed"),
        detail: res.message || t("settings.toolsImportFailed"),
        life: 4000,
      });
    }
  } catch (e: any) {
    toast.add({
      severity: "error",
      summary: t("settings.toolsImportFailed"),
      detail: e?.message || String(e),
      life: 4000,
    });
  } finally {
    importingAuxToolId.value = null;
  }
}

async function handleDownloadAuxTool(tool: AuxToolItem) {
  const res = await props.fn.system.downloadAuxTool(tool.id);
  if (!res.success) {
    toast.add({
      severity: "warn",
      summary: t("settingsExt.toastDownloadStartFailed"),
      detail: res.message || t("settingsExt.toastDownloadNoUrl"),
      life: 3500,
    });
  }
}

async function handleUninstallAuxTool(tool: AuxToolItem) {
  const res = await props.fn.system.uninstallAuxTool(tool.id);
  if (res.success) {
    toast.add({
      severity: "info",
      summary: t("settingsExt.toastToolCleaned"),
      detail: t("settingsExt.toastToolCleanedDetail", { name: tool.name }),
      life: 2500,
    });
  } else {
    toast.add({
      severity: "error",
      summary: t("settingsExt.toastToolCleanFailed"),
      detail: res.message || t("settingsExt.toastToolCleanFailedDetail"),
      life: 3000,
    });
  }
}
</script>
