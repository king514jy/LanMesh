<template>
  <Dialog
    v-model:visible="visible"
    modal
    :header="isReauthMode ? t('mountModal.reauthHeader') : t('mountModal.manageHeader')"
    :style="{ width: '700px' }"
    class="select-none"
    @hide="handleDialogHide"
  >
    <div class="space-y-4 py-2 text-sm">
      <!-- 重新授权模式提示横幅 -->
      <div v-if="isReauthMode" class="p-3 bg-amber-500/10 border border-amber-500/20 rounded-xl flex items-center justify-between text-amber-700 dark:text-amber-400">
        <div class="flex items-center space-x-2">
          <AlertTriangle :size="16" class="shrink-0 text-amber-500" />
          <span class="text-xs">{{ t('mountModal.reauthBanner') }}</span>
        </div>
        <Button size="small" text severity="secondary" @click="cancelReauth" class="text-xs! py-1! px-2!">
          {{ t('mountModal.backToList') }}
        </Button>
      </div>

      <!-- 顶部：快捷添加各类型存储按钮栏（靠右排布，非重新授权模式下有效） -->
      <div v-if="!isReauthMode" class="flex items-center justify-between gap-2 flex-wrap">
        <span class="text-slate-600 dark:text-slate-300 font-medium shrink-0">
          {{ isEditMode ? t("mountModal.editFormTitle") : (showAddForm ? t("mountModal.addFormTitle") : t("mountModal.connectedListTitle")) }}
        </span>

        <div class="flex items-center space-x-1.5 shrink-0 ml-auto">
          <Button
            v-if="showAddForm || isEditMode"
            size="small"
            severity="secondary"
            outlined
            class="text-xs! px-2.5! py-1! rounded-lg flex items-center space-x-1"
            @click="cancelEditOrAdd"
          >
            <span>{{ t('mountModal.backToList') }}</span>
          </Button>

          <template v-else>
            <Button
              size="small"
              class="text-xs! px-2.5! py-1! flex items-center space-x-1 rounded-lg"
              @click="quickAddMount('webdav')"
            >
              <Plus :size="13" />
              <span>WebDAV</span>
            </Button>
            <Button
              size="small"
              class="text-xs! px-2.5! py-1! flex items-center space-x-1 rounded-lg"
              @click="quickAddMount('smb')"
            >
              <Plus :size="13" />
              <span>SMB</span>
            </Button>
            <Button
              size="small"
              class="text-xs! px-2.5! py-1! flex items-center space-x-1 rounded-lg"
              @click="quickAddMount('baidu')"
            >
              <Plus :size="13" />
              <span>{{ t('mountModal.baiduPan') }}</span>
            </Button>
            <Button
              size="small"
              class="text-xs! px-2.5! py-1! flex items-center space-x-1 rounded-lg"
              @click="quickAddMount('aliyun')"
            >
              <Plus :size="13" />
              <span>{{ t('mountModal.aliyunDrive') }}</span>
            </Button>
            <Button
              size="small"
              outlined
              severity="secondary"
              class="text-xs! px-2.5! py-1! flex items-center space-x-1 rounded-lg opacity-85 hover:opacity-100"
              @click="quickAddMount('quark')"
            >
              <Plus :size="13" />
              <span>{{ t('mountModal.quarkPan') }}</span>
              <span class="text-[10px] px-1 py-0.2 rounded bg-amber-500/15 text-amber-600 dark:text-amber-400 font-medium">{{ t('mountModal.plannedBadge') }}</span>
            </Button>
          </template>
        </div>
      </div>

      <!-- 表单：添加新挂载点 或 编辑已有挂载点 或 重新授权百度网盘 -->
      <div
        v-if="showAddForm || isEditMode || isReauthMode"
        class="space-y-4 pt-1"
      >
        <div v-if="!isReauthMode" class="font-semibold text-slate-800 dark:text-slate-100 flex items-center space-x-2 text-base">
          <HardDrive :size="17" class="text-primary" />
          <span>{{ isEditMode ? t('mountModal.editConfigTitle') : t('mountModal.addConfigTitle') }}</span>
        </div>

        <div class="grid grid-cols-2 gap-3.5">
          <div>
            <label class="block text-sm font-medium text-slate-700 dark:text-slate-200 mb-1.5">{{ t('mountModal.mountNameLabel') }}</label>
            <InputText
              v-model="form.name"
              :placeholder="form.protocol === 'baidu' ? t('mountModal.baiduNamePlaceholder') : form.protocol === 'aliyun' ? t('mountModal.aliyunNamePlaceholder') : t('mountModal.nasNamePlaceholder')"
              class="w-full text-sm py-2 px-3.5"
              :disabled="isReauthMode"
            />
          </div>

          <div>
            <label class="block text-sm font-medium text-slate-700 dark:text-slate-200 mb-1.5">{{ t('mountModal.protocolLabel') }}</label>
            <Select
              v-model="form.protocol"
              :options="protocolOptions"
              optionLabel="label"
              optionValue="value"
              class="w-full text-sm"
              :disabled="isReauthMode || isEditMode"
              @change="onProtocolChange"
            />
          </div>
        </div>

        <!-- ================= 百度网盘协议专属交互区域 ================= -->
        <div v-if="form.protocol === 'baidu'" class="space-y-4 p-4 rounded-2xl bg-slate-50 dark:bg-slate-800/60 border border-slate-200 dark:border-slate-700">
          
          <!-- 第一步：醒目的引导说明与应用创建指导 -->
          <div class="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/25 space-y-2.5 text-amber-950 dark:text-amber-100">
            <div class="flex items-center justify-between">
              <div class="flex items-center space-x-2">
                <span class="w-5 h-5 rounded-full bg-amber-500 text-white font-bold text-xs flex items-center justify-center shrink-0">1</span>
                <span class="font-bold text-[13px] text-amber-900 dark:text-amber-200">
                  {{ t('mountModal.baiduStep1Title') }}
                </span>
              </div>
              <div class="flex items-center space-x-2 shrink-0">
                <button
                  type="button"
                  class="text-xs text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200 underline cursor-pointer"
                  @click="showBaiduHelp = !showBaiduHelp"
                >
                  {{ showBaiduHelp ? t('mountModal.hideSteps') : t('mountModal.detailSteps') }}
                </button>
                <button
                  type="button"
                  class="text-xs font-semibold px-2.5 py-1 rounded-lg bg-primary text-white hover:bg-primary/90 flex items-center space-x-1 cursor-pointer shadow-xs"
                  @click="openBaiduUnionPortal"
                >
                  <span>{{ t('mountModal.openPlatform') }}</span>
                  <ExternalLink :size="12" />
                </button>
              </div>
            </div>

            <!-- 指引展开详情（默认展开） -->
            <div v-if="showBaiduHelp" class="space-y-2 text-[12px] text-slate-700 dark:text-slate-300 pt-1 border-t border-amber-500/20">
              <p>{{ t('mountModal.baiduStep1Line1Prefix') }}<b>{{ t('mountModal.baiduStep1Line1Bold') }}</b>{{ t('mountModal.baiduStep1Line1Suffix') }}</p>
              <p>{{ t('mountModal.baiduStep1Line2Prefix') }}<b>{{ t('mountModal.baiduStep1Line2Bold1') }}</b>{{ t('mountModal.baiduStep1Line2Mid1') }}<b>{{ t('mountModal.baiduStep1Line2Bold2') }}</b>{{ t('mountModal.baiduStep1Line2Mid2') }}<b>{{ t('mountModal.baiduStep1Line2Bold3') }}</b>{{ t('mountModal.baiduStep1Line2Mid3') }}<code>LanMesh网盘助手</code>；</p>
              <div class="space-y-1 min-w-0">
                <span>{{ t('mountModal.baiduStep1Line3') }}</span>
                <div class="flex items-center space-x-2 bg-white dark:bg-slate-900 px-2.5 py-1.5 rounded-lg border border-slate-200 dark:border-slate-700 min-w-0 w-full overflow-hidden">
                  <span class="text-slate-500 dark:text-slate-400 truncate min-w-0 flex-1 select-all text-[11px]" :title="BAIDU_SUMMARY_TEMPLATE">
                    {{ BAIDU_SUMMARY_TEMPLATE }}
                  </span>
                  <Button
                    :label="t('mountModal.copyDescBtn')"
                    icon="pi pi-copy"
                    size="small"
                    outlined
                    severity="secondary"
                    class="!text-[11px] !py-0.5 !px-2 shrink-0"
                    @click="copyBaiduSummary"
                  />
                </div>
              </div>
              <p>{{ t('mountModal.baiduStep1Line4Prefix') }}<b>{{ t('mountModal.baiduStep1Line4Bold1') }}</b>{{ t('mountModal.baiduStep1Line4Mid1') }}<b>{{ t('mountModal.baiduStep1Line4Bold2') }}</b>{{ t('mountModal.baiduStep1Line4Mid2') }}<b>{{ t('mountModal.baiduStep1Line4Bold3') }}</b>{{ t('mountModal.baiduStep1Line4Suffix') }}</p>
            </div>
          </div>

          <!-- 第二步：填入 Key -->
          <div class="space-y-2 p-3 rounded-xl bg-white/70 dark:bg-slate-900/60 border border-slate-200 dark:border-slate-700">
            <div class="flex items-center justify-between">
              <div class="flex items-center space-x-2">
                <span class="w-5 h-5 rounded-full bg-primary text-white font-bold text-xs flex items-center justify-center shrink-0">2</span>
                <span class="font-semibold text-xs text-slate-800 dark:text-slate-100">
                  {{ t('mountModal.baiduStep2Title') }}
                </span>
              </div>
              <span v-if="customClientId.trim()" class="text-[11px] px-2 py-0.5 rounded-full bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 font-semibold border border-emerald-500/20">
                {{ t('mountModal.customCredFilled') }}
              </span>
              <span v-else class="text-[11px] text-slate-400">
                {{ t('mountModal.defaultCredHint') }}
              </span>
            </div>

            <div class="grid grid-cols-2 gap-3 pt-1">
              <div>
                <label class="block text-xs font-medium text-slate-600 dark:text-slate-400 mb-1">
                  AppKey (Client ID) <span class="text-rose-500">*</span>
                </label>
                <InputText
                  v-model="customClientId"
                  :placeholder="t('mountModal.baiduAppKeyPlaceholder')"
                  class="w-full text-xs font-mono py-1.5 px-3"
                  @change="handleCustomCredentialChange"
                />
              </div>
              <div>
                <label class="block text-xs font-medium text-slate-600 dark:text-slate-400 mb-1">
                  SecretKey (Client Secret) <span class="text-rose-500">*</span>
                </label>
                <InputText
                  type="password"
                  v-model="customClientSecret"
                  :placeholder="t('mountModal.secretKeyPlaceholder')"
                  class="w-full text-xs font-mono py-1.5 px-3"
                  @change="handleCustomCredentialChange"
                />
              </div>
            </div>
          </div>

          <!-- 第三步：授权登录 -->
          <div class="space-y-3 p-3.5 rounded-xl bg-white/70 dark:bg-slate-900/60 border border-slate-200 dark:border-slate-700">
            <div class="flex items-center justify-between">
              <div class="flex items-center space-x-2">
                <span class="w-5 h-5 rounded-full bg-primary text-white font-bold text-xs flex items-center justify-center shrink-0">3</span>
                <span class="font-semibold text-xs text-slate-800 dark:text-slate-100">
                  {{ t('mountModal.baiduStep3Title') }}
                </span>
              </div>
              <span v-if="baiduAuthResult" class="inline-flex items-center space-x-1 text-xs text-emerald-600 dark:text-emerald-400 font-medium bg-emerald-500/10 px-2 py-0.5 rounded-full">
                <CheckCircle2 :size="13" />
                <span>{{ t('mountModal.authorizedPrefix') }}{{ baiduUserName || t('mountModal.baiduAccountFallback') }}</span>
              </span>
            </div>

            <!-- 双模切换卡片：扫码登录 VS 网页登录 -->
            <div class="grid grid-cols-2 gap-3">
              <div
                @click="switchBaiduMode('device_code')"
                class="p-2.5 rounded-xl border cursor-pointer transition-all flex items-center space-x-2.5 select-none"
                :class="[
                  baiduAuthMode === 'device_code'
                    ? 'border-primary bg-primary/10 text-primary font-medium shadow-sm'
                    : 'border-black/[0.05] dark:border-white/[0.08] hover:border-primary/40 bg-white/50 dark:bg-slate-900/40 text-slate-700 dark:text-slate-300'
                ]"
              >
                <div class="w-7 h-7 rounded-lg flex items-center justify-center shrink-0" :class="baiduAuthMode === 'device_code' ? 'bg-primary text-white' : 'bg-slate-100 dark:bg-slate-700 text-slate-500'">
                  <QrCode :size="16" />
                </div>
                <div class="min-w-0">
                  <div class="text-xs font-semibold">{{ t('mountModal.qrLoginTitle') }}</div>
                  <div class="text-[11px] text-slate-400 dark:text-slate-500 truncate">{{ t('mountModal.baiduQrLoginSub') }}</div>
                </div>
              </div>

              <div
                @click="switchBaiduMode('web_oauth')"
                class="p-2.5 rounded-xl border cursor-pointer transition-all flex items-center space-x-2.5 select-none"
                :class="[
                  baiduAuthMode === 'web_oauth'
                    ? 'border-primary bg-primary/10 text-primary font-medium shadow-sm'
                    : 'border-black/[0.05] dark:border-white/[0.08] hover:border-primary/40 bg-white/50 dark:bg-slate-900/40 text-slate-700 dark:text-slate-300'
                ]"
              >
                <div class="w-7 h-7 rounded-lg flex items-center justify-center shrink-0" :class="baiduAuthMode === 'web_oauth' ? 'bg-primary text-white' : 'bg-slate-100 dark:bg-slate-700 text-slate-500'">
                  <Globe :size="16" />
                </div>
                <div class="min-w-0">
                  <div class="text-xs font-semibold">{{ t('mountModal.webLoginTitle') }}</div>
                  <div class="text-[11px] text-slate-400 dark:text-slate-500 truncate">{{ t('mountModal.webLoginSub') }}</div>
                </div>
              </div>
            </div>

            <!-- 模式一：手机扫码登录展示区 -->
            <div v-if="baiduAuthMode === 'device_code'" class="flex flex-col items-center justify-center p-3.5 bg-slate-50/70 dark:bg-slate-800/50 rounded-xl border border-slate-200 dark:border-slate-750 space-y-3">
              <div v-if="!baiduAuthData" class="py-4 flex flex-col items-center space-y-2">
                <Button
                  size="small"
                  class="text-xs! px-4! py-2! flex items-center space-x-2 rounded-xl font-medium"
                  :loading="isBaiduAuthStarting"
                  @click="startBaiduDeviceAuth"
                >
                  <QrCode :size="15" />
                  <span>{{ t('mountModal.genQrBtn') }}</span>
                </Button>
                <span class="text-[11px] text-slate-400">{{ t('mountModal.baiduQrGenHint') }}</span>
              </div>

              <div v-else class="flex flex-col items-center space-y-2">
                <div class="relative w-40 h-40 p-2 bg-white rounded-xl border border-slate-200 shadow-sm flex items-center justify-center">
                  <img
                    v-if="baiduAuthData.qrcode_url"
                    :src="baiduAuthData.qrcode_url"
                    :alt="t('mountModal.baiduQrAlt')"
                    class="w-full h-full object-contain"
                  />
                  <div v-if="baiduAuthStatus === 'expired'" class="absolute inset-0 bg-white/90 backdrop-blur-xs flex flex-col items-center justify-center space-y-1.5 p-2 rounded-xl">
                    <span class="text-xs text-rose-500 font-medium">{{ t('mountModal.qrExpired') }}</span>
                    <Button size="small" class="text-xs! px-3! py-1! rounded-lg" @click="startBaiduDeviceAuth">
                      {{ t('mountModal.clickRefresh') }}
                    </Button>
                  </div>
                  <div v-if="baiduAuthStatus === 'success'" class="absolute inset-0 bg-white/95 backdrop-blur-xs flex flex-col items-center justify-center space-y-1 p-2 rounded-xl text-emerald-600">
                    <CheckCircle2 :size="30" />
                    <span class="text-xs font-semibold">{{ t('mountModal.authSuccess') }}</span>
                  </div>
                </div>

                <div class="text-center space-y-0.5">
                  <p class="text-xs text-slate-600 dark:text-slate-300 font-medium">
                    {{ t('mountModal.pleaseUsePrefix') }}<span class="text-primary font-semibold">{{ t('mountModal.baiduApp1') }}</span>{{ t('mountModal.orWord') }}<span class="text-primary font-semibold">{{ t('mountModal.baiduApp2') }}</span>{{ t('mountModal.scanSuffix') }}
                  </p>
                  <p class="text-[11px] text-slate-400">
                    {{ baiduAuthStatus === 'pending' ? t('mountModal.qrStatusPending') : baiduAuthStatus === 'success' ? t('mountModal.qrStatusSuccess') : t('mountModal.qrStatusWaitRefresh') }}
                  </p>
                </div>
              </div>
            </div>

            <!-- 模式二：网站授权登录展示区 -->
            <div v-if="baiduAuthMode === 'web_oauth'" class="p-3.5 bg-slate-50/70 dark:bg-slate-800/50 rounded-xl border border-slate-200 dark:border-slate-750 space-y-3">
              <div class="text-xs text-slate-600 dark:text-slate-300 space-y-1">
                <p class="font-medium">{{ t('mountModal.webAuthGuideTitle') }}</p>
                <p class="text-slate-400">{{ t('mountModal.baiduWebStep1') }}</p>
                <p class="text-slate-400">{{ t('mountModal.baiduWebStep2') }}</p>
              </div>

              <div class="flex items-center space-x-2">
                <Button
                  size="small"
                  outlined
                  class="text-xs! px-3.5! py-1.5! flex items-center space-x-1.5 rounded-xl shrink-0"
                  :loading="isBaiduAuthStarting"
                  @click="openBaiduWebAuthorize"
                >
                  <ExternalLink :size="13" />
                  <span>{{ t('mountModal.openBaiduWebAuth') }}</span>
                </Button>
                <span class="text-[11px] text-slate-400 truncate">{{ t('mountModal.browserCheckHint') }}</span>
              </div>

              <div class="space-y-1.5 pt-1">
                <label class="block text-xs font-medium text-slate-700 dark:text-slate-300">{{ t('mountModal.pasteCodeLabel') }}</label>
                <div class="flex items-center space-x-2">
                  <InputText
                    v-model="baiduWebCode"
                    :placeholder="t('mountModal.pasteCodePlaceholder')"
                    class="flex-1 text-xs font-mono py-1.5 px-3"
                  />
                  <Button
                    size="small"
                    class="text-xs! px-4! py-1.5! rounded-xl shrink-0 font-medium"
                    :disabled="!baiduWebCode.trim()"
                    :loading="isSubmittingWebCode"
                    @click="submitBaiduCode"
                  >
                    {{ t('mountModal.confirmAuthBtn') }}
                  </Button>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- ================= 阿里云盘 (AliyunDrive Open) 协议专属交互区域 ================= -->
        <div v-else-if="form.protocol === 'aliyun'" class="space-y-4 p-4 rounded-2xl bg-slate-50 dark:bg-slate-800/60 border border-slate-200 dark:border-slate-700">
          
          <!-- 原生直连扫码引导说明 -->
          <div class="p-3.5 rounded-xl bg-indigo-500/10 border border-indigo-500/25 space-y-2 text-indigo-950 dark:text-indigo-100">
            <div class="flex items-center justify-between">
              <div class="flex items-center space-x-2">
                <span class="w-5 h-5 rounded-full bg-indigo-600 text-white font-bold text-xs flex items-center justify-center shrink-0">
                  <QrCode :size="12" />
                </span>
                <span class="font-bold text-[13px] text-indigo-900 dark:text-indigo-200">
                  {{ t('mountModal.aliyunDirectTitle') }}
                </span>
              </div>
              <button
                type="button"
                class="text-xs text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200 underline cursor-pointer"
                @click="showAliyunHelp = !showAliyunHelp"
              >
                {{ showAliyunHelp ? t('mountModal.hideAdvanced') : t('mountModal.advancedCredOpt') }}
              </button>
            </div>
            <p class="text-[12px] text-slate-600 dark:text-slate-300">
              {{ t('mountModal.aliyunDirectDescPrefix') }}<span class="font-semibold text-indigo-600 dark:text-indigo-400">{{ t('mountModal.aliyunAppName') }}</span>{{ t('mountModal.aliyunDirectDescSuffix') }}
            </p>

            <!-- 高级自建应用凭据配置（默认折叠） -->
            <div v-if="showAliyunHelp" class="space-y-2 pt-2 border-t border-indigo-500/20">
              <div class="text-[11px] text-slate-500 dark:text-slate-400">
                {{ t('mountModal.aliyunEnterpriseHint') }}
              </div>
              <div class="grid grid-cols-2 gap-3 pt-1">
                <div>
                  <label class="block text-xs font-medium text-slate-600 dark:text-slate-400 mb-1">
                    AppKey (Client ID)
                  </label>
                  <InputText
                    v-model="aliyunClientId"
                    :placeholder="t('mountModal.optionalDirectPlaceholder')"
                    class="w-full text-xs font-mono py-1.5 px-3"
                    @change="handleAliyunCredentialChange"
                  />
                </div>
                <div>
                  <label class="block text-xs font-medium text-slate-600 dark:text-slate-400 mb-1">
                    AppSecret (Client Secret)
                  </label>
                  <InputText
                    type="password"
                    v-model="aliyunClientSecret"
                    :placeholder="t('mountModal.optionalDirectPlaceholder')"
                    class="w-full text-xs font-mono py-1.5 px-3"
                    @change="handleAliyunCredentialChange"
                  />
                </div>
              </div>
            </div>
          </div>

          <!-- 账号扫码授权区域 -->
          <div class="space-y-3 p-3.5 rounded-xl bg-white/70 dark:bg-slate-900/60 border border-slate-200 dark:border-slate-700">
            <div class="flex items-center justify-between">
              <div class="flex items-center space-x-2">
                <span class="w-5 h-5 rounded-full bg-indigo-600 text-white font-bold text-xs flex items-center justify-center shrink-0">1</span>
                <span class="font-semibold text-xs text-slate-800 dark:text-slate-100">
                  {{ t('mountModal.aliyunScanTitle') }}
                </span>
              </div>
              <span v-if="aliyunAuthResult" class="inline-flex items-center space-x-1 text-xs text-emerald-600 dark:text-emerald-400 font-medium bg-emerald-500/10 px-2 py-0.5 rounded-full">
                <CheckCircle2 :size="13" />
                <span>{{ t('mountModal.authorizedPrefix') }}{{ aliyunUserName || t('mountModal.aliyunAccountFallback') }}</span>
              </span>
            </div>

            <!-- 双模切换卡片：扫码登录 VS 网页登录 -->
            <div class="grid grid-cols-2 gap-3">
              <div
                @click="switchAliyunMode('qrcode')"
                class="p-2.5 rounded-xl border cursor-pointer transition-all flex items-center space-x-2.5 select-none"
                :class="[
                  aliyunAuthMode === 'qrcode'
                    ? 'border-indigo-500 bg-indigo-500/10 text-indigo-700 dark:text-indigo-300 font-medium shadow-sm'
                    : 'border-black/[0.05] dark:border-white/[0.08] hover:border-indigo-500/40 bg-white/50 dark:bg-slate-900/40 text-slate-700 dark:text-slate-300'
                ]"
              >
                <div class="w-7 h-7 rounded-lg flex items-center justify-center shrink-0" :class="aliyunAuthMode === 'qrcode' ? 'bg-indigo-600 text-white' : 'bg-slate-100 dark:bg-slate-700 text-slate-500'">
                  <QrCode :size="16" />
                </div>
                <div class="min-w-0">
                  <div class="text-xs font-semibold">{{ t('mountModal.qrLoginTitle') }}</div>
                  <div class="text-[11px] text-slate-400 dark:text-slate-500 truncate">{{ t('mountModal.aliyunQrLoginSub') }}</div>
                </div>
              </div>

              <div
                @click="switchAliyunMode('web_oauth')"
                class="p-2.5 rounded-xl border cursor-pointer transition-all flex items-center space-x-2.5 select-none"
                :class="[
                  aliyunAuthMode === 'web_oauth'
                    ? 'border-indigo-500 bg-indigo-500/10 text-indigo-700 dark:text-indigo-300 font-medium shadow-sm'
                    : 'border-black/[0.05] dark:border-white/[0.08] hover:border-indigo-500/40 bg-white/50 dark:bg-slate-900/40 text-slate-700 dark:text-slate-300'
                ]"
              >
                <div class="w-7 h-7 rounded-lg flex items-center justify-center shrink-0" :class="aliyunAuthMode === 'web_oauth' ? 'bg-indigo-600 text-white' : 'bg-slate-100 dark:bg-slate-700 text-slate-500'">
                  <Globe :size="16" />
                </div>
                <div class="min-w-0">
                  <div class="text-xs font-semibold">{{ t('mountModal.webLoginTitle') }}</div>
                  <div class="text-[11px] text-slate-400 dark:text-slate-500 truncate">{{ t('mountModal.webLoginSub') }}</div>
                </div>
              </div>
            </div>

            <!-- 模式一：手机扫码登录展示区 -->
            <div v-if="aliyunAuthMode === 'qrcode'" class="flex flex-col items-center justify-center p-3.5 bg-slate-50/70 dark:bg-slate-800/50 rounded-xl border border-slate-200 dark:border-slate-750 space-y-3">
              <div v-if="!aliyunAuthData" class="py-4 flex flex-col items-center space-y-2">
                <Button
                  size="small"
                  class="text-xs! px-4! py-2! flex items-center space-x-2 rounded-xl font-medium bg-indigo-600! hover:bg-indigo-500!"
                  :loading="isAliyunAuthStarting"
                  @click="startAliyunAuthProcess"
                >
                  <QrCode :size="15" />
                  <span>{{ t('mountModal.genQrBtn') }}</span>
                </Button>
                <span class="text-[11px] text-slate-400">{{ t('mountModal.aliyunQrGenHint') }}</span>
              </div>

              <div v-else class="flex flex-col items-center space-y-2">
                <div class="relative w-40 h-40 p-2 bg-white rounded-xl border border-slate-200 shadow-sm flex items-center justify-center">
                  <img
                    v-if="aliyunAuthData.qr_code_url"
                    :src="aliyunAuthData.qr_code_url"
                    :alt="t('mountModal.aliyunQrAlt')"
                    class="w-full h-full object-contain"
                  />
                  <div v-if="aliyunAuthStatus === 'expired'" class="absolute inset-0 bg-white/90 backdrop-blur-xs flex flex-col items-center justify-center space-y-1.5 p-2 rounded-xl">
                    <span class="text-xs text-rose-500 font-medium">{{ t('mountModal.qrExpired') }}</span>
                    <Button size="small" class="text-xs! px-3! py-1! rounded-lg" @click="startAliyunAuthProcess">
                      {{ t('mountModal.clickRefresh') }}
                    </Button>
                  </div>
                  <div v-if="aliyunAuthStatus === 'success'" class="absolute inset-0 bg-white/95 backdrop-blur-xs flex flex-col items-center justify-center space-y-1 p-2 rounded-xl text-emerald-600">
                    <CheckCircle2 :size="30" />
                    <span class="text-xs font-semibold">{{ t('mountModal.authSuccess') }}</span>
                  </div>
                </div>

                <div class="text-center space-y-0.5">
                  <p class="text-xs text-slate-600 dark:text-slate-300 font-medium">
                    {{ t('mountModal.pleaseUsePrefix') }}<span class="text-indigo-600 dark:text-indigo-400 font-semibold">{{ t('mountModal.aliyunAppName') }}</span>{{ t('mountModal.scanSuffix') }}
                  </p>
                  <p class="text-[11px] text-slate-400">
                    {{ aliyunAuthStatus === 'pending' ? t('mountModal.qrStatusPending') : aliyunAuthStatus === 'scanned' ? t('mountModal.aliyunQrStatusScanned') : aliyunAuthStatus === 'success' ? t('mountModal.qrStatusSuccess') : t('mountModal.qrStatusWaitRefresh') }}
                  </p>
                </div>
              </div>
            </div>

            <!-- 模式二：网站授权登录展示区 -->
            <div v-if="aliyunAuthMode === 'web_oauth'" class="p-3.5 bg-slate-50/70 dark:bg-slate-800/50 rounded-xl border border-slate-200 dark:border-slate-750 space-y-3">
              <div class="text-xs text-slate-600 dark:text-slate-300 space-y-1">
                <p class="font-medium">{{ t('mountModal.webAuthGuideTitle') }}</p>
                <p class="text-slate-400">{{ t('mountModal.aliyunWebStep1') }}</p>
                <p class="text-slate-400">{{ t('mountModal.aliyunWebStep2Prefix') }}<code>code</code>{{ t('mountModal.aliyunWebStep2Suffix') }}</p>
              </div>

              <div class="flex items-center space-x-2">
                <Button
                  size="small"
                  outlined
                  class="text-xs! px-3.5! py-1.5! flex items-center space-x-1.5 rounded-xl shrink-0"
                  :loading="isAliyunAuthStarting"
                  @click="openAliyunWebAuthorize"
                >
                  <ExternalLink :size="13" />
                  <span>{{ t('mountModal.openAliyunWebAuth') }}</span>
                </Button>
                <span class="text-[11px] text-slate-400 truncate">{{ t('mountModal.browserCheckHint') }}</span>
              </div>

              <div class="space-y-1.5 pt-1">
                <label class="block text-xs font-medium text-slate-700 dark:text-slate-300">{{ t('mountModal.pasteCodeLabel') }}</label>
                <div class="flex items-center space-x-2">
                  <InputText
                    v-model="aliyunWebCode"
                    :placeholder="t('mountModal.aliyunCodePlaceholder')"
                    class="flex-1 text-xs font-mono py-1.5 px-3"
                  />
                  <Button
                    size="small"
                    class="text-xs! px-4! py-1.5! rounded-xl shrink-0 font-medium bg-indigo-600! hover:bg-indigo-500!"
                    :disabled="!aliyunWebCode.trim()"
                    :loading="isSubmittingAliyunCode"
                    @click="submitAliyunCode"
                  >
                    {{ t('mountModal.confirmAuthBtn') }}
                  </Button>
                </div>
              </div>
            </div>
          </div>
        </div>
        <template v-else>
          <div>
            <label class="block text-sm font-medium text-slate-700 dark:text-slate-200 mb-1.5">
              {{ form.protocol === 'smb' ? t('mountModal.smbServerLabel') : t('mountModal.webdavServerLabel') }}
            </label>
            <InputText
              v-model="form.endpoint_url"
              :placeholder="form.protocol === 'smb' ? t('mountModal.smbServerPlaceholder') : t('mountModal.webdavServerPlaceholder')"
              class="w-full text-sm font-mono py-2 px-3.5"
            />
          </div>

          <!-- 挂载根路径选择器：支持手动输入与 PrimeVue TreeSelect 目录懒加载 -->
          <div>
            <div class="flex items-center justify-between mb-1.5">
              <label class="block text-sm font-medium text-slate-700 dark:text-slate-200">
                {{ form.protocol === 'smb' ? t('mountModal.smbPathLabel') : t('mountModal.webdavPathLabel') }}
              </label>
              <button
                type="button"
                @click="toggleTreePicker"
                class="text-xs text-primary hover:underline flex items-center space-x-1 cursor-pointer"
              >
                <FolderTree :size="13" />
                <span>{{ showTreePicker ? t('mountModal.switchManualInput') : t('mountModal.pickFromTree') }}</span>
              </button>
            </div>

            <!-- TreeSelect 模式 -->
            <div v-if="showTreePicker" class="space-y-1.5">
              <TreeSelect
                v-model="selectedTreeKey"
                :options="treeNodes"
                :loading="isTreeLoading"
                :placeholder="t('mountModal.pickRemoteDirPlaceholder')"
                selectionMode="single"
                class="w-full text-sm"
                @node-expand="onNodeExpand"
                @change="onTreeSelectChange"
              />
              <div class="text-xs text-slate-500 dark:text-slate-400 flex items-center justify-between px-1">
                <span>{{ t('mountModal.selectedPathPrefix') }}<code class="text-primary font-mono font-semibold">{{ form.root_path || '/' }}</code></span>
                <button
                  type="button"
                  @click="loadInitialTree"
                  class="text-primary hover:underline flex items-center space-x-1 cursor-pointer"
                >
                  <RefreshCw :size="11" />
                  <span>{{ t('mountModal.reprobeDir') }}</span>
                </button>
              </div>
            </div>

            <!-- 手动输入模式 -->
            <div v-else>
              <InputText
                v-model="form.root_path"
                :placeholder="form.protocol === 'smb' ? t('mountModal.smbPathPlaceholder') : t('mountModal.webdavPathPlaceholder')"
                class="w-full text-sm font-mono py-2 px-3.5"
              />
            </div>
          </div>

          <div class="grid grid-cols-2 gap-3.5">
            <div>
              <label class="block text-sm font-medium text-slate-700 dark:text-slate-200 mb-1.5">{{ t('mountModal.usernameOptLabel') }}</label>
              <InputText
                v-model="form.username"
                :placeholder="t('mountModal.usernamePlaceholder')"
                class="w-full text-sm py-2 px-3.5"
              />
            </div>

            <div>
              <label class="block text-sm font-medium text-slate-700 dark:text-slate-200 mb-1.5">{{ t('mountModal.passwordOptLabel') }}</label>
              <InputText
                type="password"
                v-model="form.password"
                :placeholder="isEditMode ? t('mountModal.passwordEditPlaceholder') : t('mountModal.passwordPlaceholder')"
                class="w-full text-sm py-2 px-3.5"
              />
            </div>
          </div>
        </template>

        <!-- 物理网卡与防 VPN 劫持提示 -->
        <div class="pt-1 flex items-center justify-between text-xs text-slate-500 dark:text-slate-400">
          <div class="flex items-center space-x-1.5">
            <ShieldCheck :size="15" class="text-emerald-500 shrink-0" />
            <span>{{ t('mountModal.bindPhysicalNicTip') }}</span>
          </div>

          <label class="flex items-center space-x-1.5 cursor-pointer select-none">
            <input type="checkbox" v-model="form.is_readonly" class="accent-primary w-4 h-4" />
            <span class="text-slate-700 dark:text-slate-300 font-medium">{{ t('mountModal.readonlyMount') }}</span>
          </label>
        </div>

        <!-- 索引搜索与 MCP 读取权限设置 -->
        <div v-if="!isReauthMode" class="p-3 rounded-xl bg-slate-50/80 dark:bg-slate-800/50 border border-slate-200/80 dark:border-slate-700/80 grid grid-cols-1 sm:grid-cols-2 gap-3">
          <label class="flex items-start space-x-2.5 cursor-pointer select-none">
            <input type="checkbox" v-model="form.allow_index_search" class="accent-primary w-4 h-4 mt-0.5 shrink-0" />
            <span class="min-w-0">
              <span class="block text-xs font-semibold text-slate-700 dark:text-slate-200">{{ t('mountModal.allowIndexSearchLabel') }}</span>
              <span class="block text-[11px] text-slate-400 leading-snug mt-0.5">{{ t('mountModal.allowIndexSearchHint') }}</span>
            </span>
          </label>
          <label class="flex items-start space-x-2.5 cursor-pointer select-none">
            <input type="checkbox" v-model="form.allow_mcp_read" class="accent-primary w-4 h-4 mt-0.5 shrink-0" />
            <span class="min-w-0">
              <span class="block text-xs font-semibold text-slate-700 dark:text-slate-200">{{ t('mountModal.allowMcpReadLabel') }}</span>
              <span class="block text-[11px] text-slate-400 leading-snug mt-0.5">{{ t('mountModal.allowMcpReadHint') }}</span>
            </span>
          </label>
        </div>

        <div class="pt-2 flex justify-end space-x-2.5">
          <Button
            size="small"
            severity="secondary"
            class="text-sm! px-4! py-2! rounded-xl"
            @click="isReauthMode ? cancelReauth() : cancelEditOrAdd()"
          >
            {{ t('common.cancel') }}
          </Button>
          <Button
            size="small"
            class="text-sm! px-5! py-2! flex items-center space-x-1.5 rounded-xl font-medium"
            :loading="isSubmitting"
            @click="handleAddOrUpdateMount"
          >
            <span>{{ isEditMode ? t('mountModal.submitEdit') : (isReauthMode ? t('mountModal.submitReauth') : t('mountModal.submitAdd')) }}</span>
          </Button>
        </div>
      </div>

      <!-- 挂载点清单（非添加/非重登模式） -->
      <div v-else class="max-h-80 overflow-y-auto space-y-2.5 pr-1">
        <div
          v-if="fn.mounts.mounts.length === 0"
          class="text-center py-10 text-slate-400 border border-dashed border-slate-200 dark:border-slate-700 rounded-2xl"
        >
          {{ t('mountModal.emptyMounts') }}
        </div>

        <div
          v-for="mount in fn.mounts.mounts"
          :key="mount.mount_id"
          class="p-3.5 rounded-2xl border border-slate-200/90 dark:border-slate-700/90 bg-slate-50/50 dark:bg-slate-800/40 flex flex-col space-y-2.5"
        >
          <div class="flex items-center justify-between">
            <div class="flex items-center space-x-2.5 truncate">
              <NatureMountProtocolIcon :protocol="mount.protocol" :size="20" class="shrink-0" />
              <span class="font-medium text-slate-800 dark:text-slate-100 text-sm truncate">
                {{ mount.name }}
              </span>
              <span class="px-2 py-0.5 rounded-md text-xs uppercase font-mono font-bold bg-primary/10 text-primary">
                {{ mount.protocol }}
              </span>
              
              <!-- 状态徽标：在线 / 异常 / 授权失效 -->
              <span
                v-if="mount.status === 'auth_expired'"
                class="inline-flex items-center space-x-1 text-xs px-2 py-0.5 rounded-full bg-amber-500/10 text-amber-600 dark:text-amber-400 font-medium"
                :title="t('mountModal.credExpiredTip')"
              >
                <span class="w-1.5 h-1.5 rounded-full bg-amber-500"></span>
                <span>{{ t('mountModal.authExpiredTag') }}</span>
              </span>
              <span
                v-else
                class="inline-flex items-center space-x-1 text-xs px-2 py-0.5 rounded-full"
                :class="mount.status === 'active' ? 'bg-emerald-500/10 text-emerald-600' : 'bg-rose-500/10 text-rose-600'"
              >
                <span class="w-1.5 h-1.5 rounded-full" :class="mount.status === 'active' ? 'bg-emerald-500' : 'bg-rose-500'"></span>
                <span>{{ mount.status === 'active' ? t('mountModal.statusOnline') : t('mountModal.statusError') }}</span>
              </span>
            </div>

            <div class="flex items-center space-x-1.5">
              <!-- 针对授权失效或网盘类（百度/阿里）挂载点，显式展示重新授权按钮 -->
              <Button
                v-if="mount.status === 'auth_expired' || mount.protocol === 'baidu' || mount.protocol === 'aliyun'"
                size="small"
                outlined
                severity="warn"
                class="text-xs! px-2.5! py-1! rounded-lg flex items-center space-x-1"
                :title="t('mountModal.reauthTip')"
                @click="openReauthModal(mount)"
              >
                <KeyRound :size="13" />
                <span>{{ t('mountModal.reauthBtn') }}</span>
              </Button>

              <Button
                text
                size="small"
                class="!p-1.5 text-slate-400 hover:text-primary rounded-lg"
                :title="t('mountModal.retestTip')"
                @click="testMountConnection(mount.mount_id)"
              >
                <RefreshCw :size="15" />
              </Button>
              <Button
                text
                size="small"
                class="!p-1.5 text-slate-400 hover:text-primary rounded-lg"
                :title="t('mountModal.rescanAllTip')"
                @click="crawlMountIndex(mount.mount_id)"
              >
                <FolderSync :size="15" />
              </Button>
              <Button
                text
                rounded
                severity="danger"
                size="small"
                class="!p-1.5 text-slate-400 hover:text-rose-600 rounded-lg"
                :title="t('mountModal.unmountTip')"
                @click="handleRemoveMount(mount.mount_id)"
              >
                <Trash2 :size="15" />
              </Button>
            </div>
          </div>

          <div class="flex items-center justify-between text-xs text-slate-400 pt-2 border-t border-slate-200/50 dark:border-slate-700/50 gap-2">
            <div class="flex items-center gap-1.5 min-w-0 flex-1">
              <span class="font-mono truncate max-w-[260px]" :title="`${mount.endpoint_url}${mount.root_path}`">
                {{ mount.endpoint_url }}{{ mount.root_path }}
              </span>
              <span
                v-if="mount.allow_index_search !== false"
                class="px-1.5 py-0.5 rounded bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 text-[10px] font-medium shrink-0"
              >
                {{ t('mountModal.badgeIndexSearch') }}
              </span>
              <span
                v-if="mount.allow_mcp_read"
                class="px-1.5 py-0.5 rounded bg-sky-500/10 text-sky-600 dark:text-sky-400 text-[10px] font-medium shrink-0"
              >
                {{ t('mountModal.badgeMcpRead') }}
              </span>
            </div>

            <Button
              text
              size="small"
              class="p-0 text-primary font-medium flex items-center space-x-1 text-xs hover:underline cursor-pointer"
              :title="t('mountModal.editConfigTip')"
              @click="openEditModal(mount)"
            >
              <Pencil :size="13" />
              <span>{{ t('mountModal.editConfigBtn') }}</span>
            </Button>
          </div>
        </div>
      </div>
    </div>

    <template #footer>
      <Button
        :label="t('common.close')"
        severity="secondary"
        size="small"
        class="text-sm! px-4! py-2! rounded-xl"
        @click="visible = false"
      />
    </template>
  </Dialog>
</template>

<script setup lang="ts">
import { ref, reactive, computed, onUnmounted } from "vue";
import Dialog from "primevue/dialog";
import Button from "primevue/button";
import TreeSelect from "primevue/treeselect";
import Select from "primevue/select";
import InputText from "primevue/inputtext";
import {
  HardDrive,
  Plus,
  Trash2,
  ExternalLink,
  RefreshCw,
  ShieldCheck,
  FolderTree,
  QrCode,
  Globe,
  KeyRound,
  CheckCircle2,
  AlertTriangle,
  Pencil,
  FolderSync,
} from "lucide-vue-next";
import { useToast } from "primevue/usetoast";
import { useNatureI18n } from "../i18n";
import NatureMountProtocolIcon from "../icons/NatureMountProtocolIcon.vue";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import type {
  StorageMountDto,
  CreateMountRequest,
  BaiduAuthStartResponse,
  BaiduAuthStatusResponse,
  AliyunAuthStartResponse,
  AliyunAuthStatusResponse,
} from "../../../../core/types";

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const visible = ref(false);
const showAddForm = ref(false);
const isEditMode = ref(false);
const editTargetMountId = ref("");
const isSubmitting = ref(false);
const toast = useToast();
const { t } = useNatureI18n();

const protocolOptions = computed(() => [
  { label: "WebDAV", value: "webdav" },
  { label: t("mountModal.baiduOptionLabel"), value: "baidu" },
  { label: t("mountModal.aliyunOptionLabel"), value: "aliyun" },
  { label: "SMB / Samba", value: "smb" },
]);

const form = reactive<CreateMountRequest>({
  name: "",
  protocol: "webdav",
  endpoint_url: "",
  root_path: "/",
  auth_type: "basic",
  username: "",
  password: "",
  is_readonly: false,
  bind_interface: "auto",
  extra_json: "",
  allow_index_search: true,
  allow_mcp_read: true,
});

// TreeSelect 目录树状态
const showTreePicker = ref(false);
const isTreeLoading = ref(false);
const treeNodes = ref<any[]>([]);
const selectedTreeKey = ref<any>(null);

// 百度网盘授权状态
const baiduAuthMode = ref<"device_code" | "web_oauth">("device_code");
const isBaiduAuthStarting = ref(false);
const isSubmittingWebCode = ref(false);
const baiduAuthData = ref<BaiduAuthStartResponse | null>(null);
const baiduAuthStatus = ref<string>("idle"); // "idle" | "pending" | "success" | "expired" | "error"
const baiduAuthResult = ref<BaiduAuthStatusResponse | null>(null);
const baiduUserName = ref<string>("");
const baiduWebCode = ref<string>("");
const showBaiduHelp = ref(true);
const customClientId = ref<string>("");
const customClientSecret = ref<string>("");
let pollTimer: any = null;

const BAIDU_UNION_URL = "https://pan.baidu.com/union/";
const BAIDU_SUMMARY_TEMPLATE = computed(() => t("mountModal.baiduAppDescTemplate"));

async function openBaiduUnionPortal() {
  try {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(BAIDU_UNION_URL);
  } catch (_) {
    window.open(BAIDU_UNION_URL, "_blank");
  }
}

async function copyBaiduSummary() {
  try {
    await navigator.clipboard.writeText(BAIDU_SUMMARY_TEMPLATE.value);
    toast.add({
      severity: "success",
      summary: t("mountModal.toastCopied"),
      detail: t("mountModal.toastCopiedDesc"),
      life: 2500,
    });
  } catch {
    toast.add({
      severity: "warn",
      summary: t("mountModal.toastCopyFailed"),
      detail: t("mountModal.toastCopyManual"),
      life: 3000,
    });
  }
}

function handleCustomCredentialChange() {
  // 如果已生成过旧凭证的二维码或授权会话，清空以防用户用混
  if (baiduAuthData.value) {
    stopBaiduPolling();
    baiduAuthData.value = null;
    baiduAuthStatus.value = "idle";
    baiduWebCode.value = "";
  }
}

// 重新授权模式状态
const isReauthMode = ref(false);
const reauthTargetMount = ref<StorageMountDto | null>(null);

function onProtocolChange() {
  stopBaiduPolling();
  stopAliyunPolling();
  baiduAuthData.value = null;
  baiduAuthResult.value = null;
  baiduAuthStatus.value = "idle";
  aliyunAuthData.value = null;
  aliyunAuthResult.value = null;
  aliyunAuthStatus.value = "idle";
  if (!isEditMode.value) {
    form.allow_index_search = true;
    form.allow_mcp_read = form.protocol === "webdav";
  }
  if (form.protocol === "baidu") {
    form.endpoint_url = "https://pan.baidu.com";
    form.root_path = "/";
    form.auth_type = "oauth2";
    if (!form.name || form.name.includes("NAS") || form.name.includes("阿里") || form.name === t("mountModal.defaultAliyunName")) {
      form.name = t("mountModal.defaultBaiduName");
    }
  } else if (form.protocol === "aliyun") {
    form.endpoint_url = "https://openapi.alipan.com";
    form.root_path = "/";
    form.auth_type = "oauth2";
    if (!form.name || form.name.includes("NAS") || form.name.includes("百度") || form.name === t("mountModal.defaultBaiduName")) {
      form.name = t("mountModal.defaultAliyunName");
    }
  } else if (form.endpoint_url === "https://pan.baidu.com" || form.endpoint_url === "https://openapi.alipan.com") {
    form.endpoint_url = "";
    form.auth_type = "basic";
  }
}

function switchBaiduMode(mode: "device_code" | "web_oauth") {
  baiduAuthMode.value = mode;
  stopBaiduPolling();
  if (mode === "device_code" && !baiduAuthData.value) {
    startBaiduDeviceAuth();
  }
}

// 启动扫码授权流程
async function startBaiduDeviceAuth() {
  stopBaiduPolling();
  isBaiduAuthStarting.value = true;
  baiduAuthStatus.value = "pending";
  try {
    const res = await props.fn.mounts.startBaiduAuth({
      mode: "device_code",
      client_id: customClientId.value.trim() || undefined,
      client_secret: customClientSecret.value.trim() || undefined,
    });

    if (res.success && res.data) {
      baiduAuthData.value = res.data;
      startBaiduPolling(res.data.session_id, res.data.interval || 3);
    } else {
      baiduAuthStatus.value = "error";
      toast.add({
        severity: "error",
        summary: t("mountModal.toastQrFailed"),
        detail: res.message || t("mountModal.toastBaiduQrFailedDetail"),
        life: 4000,
      });
    }
  } finally {
    isBaiduAuthStarting.value = false;
  }
}

// 轮询检查扫码授权状态
function startBaiduPolling(sessionId: string, intervalSeconds: number) {
  stopBaiduPolling();
  pollTimer = setInterval(async () => {
    const res = await props.fn.mounts.checkBaiduAuthStatus(sessionId);
    if (res.success && res.data) {
      baiduAuthStatus.value = res.data.status;
      if (res.data.status === "success" && res.data.tokens) {
        stopBaiduPolling();
        baiduAuthResult.value = res.data;
        applyBaiduAuthSuccess(res.data);
      } else if (res.data.status === "expired") {
        stopBaiduPolling();
      }
    }
  }, Math.max(intervalSeconds * 1000, 2000));
}

function stopBaiduPolling() {
  if (pollTimer) {
    clearInterval(pollTimer);
    pollTimer = null;
  }
}

// 网页授权流程：打开系统默认浏览器
async function openBaiduWebAuthorize() {
  isBaiduAuthStarting.value = true;
  try {
    const res = await props.fn.mounts.startBaiduAuth({
      mode: "web_oauth",
      client_id: customClientId.value.trim() || undefined,
      client_secret: customClientSecret.value.trim() || undefined,
    });

    if (res.success && res.data?.authorize_url) {
      baiduAuthData.value = res.data;
      try {
        const { openUrl } = await import("@tauri-apps/plugin-opener");
        await openUrl(res.data.authorize_url);
      } catch (_) {
        window.open(res.data.authorize_url, "_blank");
      }
      toast.add({
        severity: "info",
        summary: t("mountModal.toastWebAuthOpened"),
        detail: t("mountModal.toastWebAuthDetail"),
        life: 4000,
      });
    } else {
      toast.add({
        severity: "error",
        summary: t("mountModal.toastWebAuthFailed"),
        detail: res.message || t("mountModal.toastWebAuthFailedDetail"),
        life: 4000,
      });
    }
  } finally {
    isBaiduAuthStarting.value = false;
  }
}

// 提交网页授权 Code 换取 Token
async function submitBaiduCode() {
  if (!baiduWebCode.value.trim() || !baiduAuthData.value) {
    toast.add({ severity: "warn", summary: t("mountModal.toastEnterCode"), life: 2500 });
    return;
  }

  isSubmittingWebCode.value = true;
  try {
    const res = await props.fn.mounts.submitBaiduAuthCode({
      session_id: baiduAuthData.value.session_id,
      code: baiduWebCode.value.trim(),
      client_id: customClientId.value.trim() || undefined,
      client_secret: customClientSecret.value.trim() || undefined,
    });

    if (res.success && res.data?.status === "success" && res.data.tokens) {
      baiduAuthResult.value = res.data;
      applyBaiduAuthSuccess(res.data);
    } else {
      toast.add({
        severity: "error",
        summary: t("mountModal.toastCodeFailed"),
        detail: res.message || t("mountModal.toastCodeFailedDetail"),
        life: 4000,
      });
    }
  } finally {
    isSubmittingWebCode.value = false;
  }
}

// 授权成功后的信息收拢
function applyBaiduAuthSuccess(data: BaiduAuthStatusResponse) {
  toast.add({
    severity: "success",
    summary: t("mountModal.toastBaiduAuthSuccess"),
    detail: t("mountModal.toastWelcomeUser", { name: data.user_info?.netdisk_name || data.user_info?.baidu_name || t("mountModal.userFallback") }),
    life: 3000,
  });

  const userName = data.user_info?.netdisk_name || data.user_info?.baidu_name || t("mountModal.baiduUserFallback");
  baiduUserName.value = userName;
  form.username = userName;
  if (!form.name || form.name === t("mountModal.defaultBaiduName") || form.name === "我的百度网盘") {
    form.name = t("mountModal.baiduNamedPrefix", { name: userName });
  }

  const extra = {
    client_id: customClientId.value.trim() || undefined,
    client_secret: customClientSecret.value.trim() || undefined,
    access_token: data.tokens?.access_token,
    refresh_token: data.tokens?.refresh_token,
    expires_at: Date.now() + (data.tokens?.expires_in || 2592000) * 1000,
    uk: data.user_info?.uk,
    baidu_name: data.user_info?.baidu_name,
    avatar_url: data.user_info?.avatar_url,
  };

  form.extra_json = JSON.stringify(extra);
}

// 阿里云盘授权状态
const aliyunAuthMode = ref<"qrcode" | "web_oauth">("qrcode");
const isAliyunAuthStarting = ref(false);
const isSubmittingAliyunCode = ref(false);
const aliyunAuthData = ref<AliyunAuthStartResponse | null>(null);
const aliyunAuthStatus = ref<string>("idle"); // "idle" | "pending" | "scanned" | "success" | "expired" | "error"
const aliyunAuthResult = ref<AliyunAuthStatusResponse | null>(null);
const aliyunUserName = ref<string>("");
const aliyunWebCode = ref<string>("");
const showAliyunHelp = ref(false);
const aliyunClientId = ref<string>("");
const aliyunClientSecret = ref<string>("");
let aliyunPollTimer: any = null;

function handleAliyunCredentialChange() {
  if (aliyunAuthData.value) {
    stopAliyunPolling();
    aliyunAuthData.value = null;
    aliyunAuthStatus.value = "idle";
    aliyunWebCode.value = "";
  }
}

function switchAliyunMode(mode: "qrcode" | "web_oauth") {
  aliyunAuthMode.value = mode;
  stopAliyunPolling();
  if (mode === "qrcode" && !aliyunAuthData.value) {
    startAliyunAuthProcess();
  }
}

// 启动阿里云盘扫码或授权流程
async function startAliyunAuthProcess() {
  stopAliyunPolling();
  isAliyunAuthStarting.value = true;
  aliyunAuthStatus.value = "pending";
  try {
    const res = await props.fn.mounts.startAliyunAuth({
      mode: aliyunAuthMode.value,
      client_id: aliyunClientId.value.trim() || undefined,
      client_secret: aliyunClientSecret.value.trim() || undefined,
    });

    if (res.success && res.data) {
      aliyunAuthData.value = res.data;
      if (aliyunAuthMode.value === "qrcode") {
        startAliyunPolling(res.data.session_id, res.data.interval || 2);
      }
    } else {
      aliyunAuthStatus.value = "error";
      toast.add({
        severity: "error",
        summary: t("mountModal.toastQrFailed"),
        detail: res.message || t("mountModal.toastAliyunQrFailedDetail"),
        life: 5000,
      });
    }
  } finally {
    isAliyunAuthStarting.value = false;
  }
}

// 轮询检查阿里云盘扫码授权状态
function startAliyunPolling(sessionId: string, intervalSeconds: number) {
  stopAliyunPolling();
  aliyunPollTimer = setInterval(async () => {
    const res = await props.fn.mounts.checkAliyunAuthStatus(sessionId);
    if (res.success && res.data) {
      aliyunAuthStatus.value = res.data.status;
      if (res.data.status === "success" && res.data.tokens) {
        stopAliyunPolling();
        aliyunAuthResult.value = res.data;
        applyAliyunAuthSuccess(res.data);
      } else if (res.data.status === "expired") {
        stopAliyunPolling();
      }
    }
  }, Math.max(intervalSeconds * 1000, 2000));
}

function stopAliyunPolling() {
  if (aliyunPollTimer) {
    clearInterval(aliyunPollTimer);
    aliyunPollTimer = null;
  }
}

// 网页授权流程：打开系统默认浏览器
async function openAliyunWebAuthorize() {
  if (!aliyunClientId.value.trim() || !aliyunClientSecret.value.trim()) {
    toast.add({
      severity: "warn",
      summary: t("mountModal.toastNeedCreds"),
      detail: t("mountModal.toastAliyunNeedCredsDetail"),
      life: 4000,
    });
    return;
  }

  isAliyunAuthStarting.value = true;
  try {
    const res = await props.fn.mounts.startAliyunAuth({
      mode: "web_oauth",
      client_id: aliyunClientId.value.trim(),
      client_secret: aliyunClientSecret.value.trim(),
    });

    if (res.success && res.data?.authorize_url) {
      aliyunAuthData.value = res.data;
      try {
        const { openUrl } = await import("@tauri-apps/plugin-opener");
        await openUrl(res.data.authorize_url);
      } catch (_) {
        window.open(res.data.authorize_url, "_blank");
      }
      toast.add({
        severity: "info",
        summary: t("mountModal.toastWebAuthOpened"),
        detail: t("mountModal.toastWebAuthDetail"),
        life: 4000,
      });
    } else {
      toast.add({
        severity: "error",
        summary: t("mountModal.toastWebAuthFailed"),
        detail: res.message || t("mountModal.toastWebAuthFailedDetail"),
        life: 4000,
      });
    }
  } finally {
    isAliyunAuthStarting.value = false;
  }
}

// 提交网页授权 Code 换取 Token
async function submitAliyunCode() {
  if (!aliyunWebCode.value.trim() || !aliyunAuthData.value) {
    toast.add({ severity: "warn", summary: t("mountModal.toastEnterCode"), life: 2500 });
    return;
  }

  isSubmittingAliyunCode.value = true;
  try {
    const res = await props.fn.mounts.submitAliyunAuthCode({
      session_id: aliyunAuthData.value.session_id,
      code: aliyunWebCode.value.trim(),
      client_id: aliyunClientId.value.trim() || undefined,
      client_secret: aliyunClientSecret.value.trim() || undefined,
    });

    if (res.success && res.data?.status === "success" && res.data.tokens) {
      aliyunAuthResult.value = res.data;
      applyAliyunAuthSuccess(res.data);
    } else {
      toast.add({
        severity: "error",
        summary: t("mountModal.toastCodeFailed"),
        detail: res.message || t("mountModal.toastCodeFailedDetail"),
        life: 4000,
      });
    }
  } finally {
    isSubmittingAliyunCode.value = false;
  }
}

// 授权成功后的信息收拢
function applyAliyunAuthSuccess(data: AliyunAuthStatusResponse) {
  toast.add({
    severity: "success",
    summary: t("mountModal.toastAliyunAuthSuccess"),
    detail: t("mountModal.toastWelcomeUser", { name: data.tokens?.user_name || t("mountModal.userFallback") }),
    life: 3000,
  });

  const userName = data.tokens?.user_name || t("mountModal.aliyunUserFallback");
  aliyunUserName.value = userName;
  form.username = userName;
  if (!form.name || form.name === t("mountModal.defaultAliyunName") || form.name === "我的阿里云盘") {
    form.name = t("mountModal.aliyunNamedPrefix", { name: userName });
  }

  const extra = {
    client_id: aliyunClientId.value.trim(),
    client_secret: aliyunClientSecret.value.trim(),
    access_token: data.tokens?.access_token,
    refresh_token: data.tokens?.refresh_token,
    expires_at: Date.now() + (data.tokens?.expires_in || 7200) * 1000,
    default_drive_id: data.tokens?.default_drive_id,
    user_id: data.tokens?.user_id,
    user_name: data.tokens?.user_name,
    avatar: data.tokens?.avatar,
  };

  form.extra_json = JSON.stringify(extra);
}

// 重新授权模式
function openReauthModal(mount: StorageMountDto) {
  isReauthMode.value = true;
  reauthTargetMount.value = mount;
  form.name = mount.name;
  form.protocol = mount.protocol;
  form.endpoint_url = mount.endpoint_url;
  form.root_path = mount.root_path;
  if (mount.protocol === "baidu") {
    baiduAuthData.value = null;
    baiduAuthResult.value = null;
    baiduAuthStatus.value = "idle";
    startBaiduDeviceAuth();
  } else if (mount.protocol === "aliyun") {
    aliyunAuthData.value = null;
    aliyunAuthResult.value = null;
    aliyunAuthStatus.value = "idle";
    startAliyunAuthProcess();
  }
}

function cancelReauth() {
  stopBaiduPolling();
  stopAliyunPolling();
  isReauthMode.value = false;
  reauthTargetMount.value = null;
}

function quickAddMount(protocol: "webdav" | "smb" | "baidu" | "aliyun" | "quark") {
  if (protocol === "quark") {
    toast.add({
      severity: "info",
      summary: t("mountModal.toastQuarkTitle"),
      detail: t("mountModal.toastQuarkDetail"),
      life: 4000,
    });
    return;
  }

  isEditMode.value = false;
  editTargetMountId.value = "";
  form.protocol = protocol;
  onProtocolChange();
  showAddForm.value = true;

  if (protocol === "baidu") {
    if (!baiduAuthData.value) {
      startBaiduDeviceAuth();
    }
  } else if (protocol === "aliyun") {
    form.name = t("mountModal.defaultAliyunName");
    if (!aliyunAuthData.value) {
      startAliyunAuthProcess();
    }
  } else if (protocol === "smb") {
    form.name = t("mountModal.defaultSmbName");
  } else if (protocol === "webdav") {
    form.name = t("mountModal.defaultWebdavName");
  }
}

function handleDialogHide() {
  stopBaiduPolling();
  stopAliyunPolling();
  isEditMode.value = false;
  editTargetMountId.value = "";
  showAddForm.value = false;
  isReauthMode.value = false;
  reauthTargetMount.value = null;
}

onUnmounted(() => {
  stopBaiduPolling();
  stopAliyunPolling();
});

async function toggleTreePicker() {
  showTreePicker.value = !showTreePicker.value;
  if (showTreePicker.value && treeNodes.value.length === 0) {
    await loadInitialTree();
  }
}

async function loadInitialTree() {
  if (!form.endpoint_url.trim()) {
    toast.add({
      severity: "warn",
      summary: t("mountModal.toastNeedServerTitle"),
      detail: t("mountModal.toastNeedServerDetail"),
      life: 3000,
    });
    return;
  }
  isTreeLoading.value = true;
  try {
    const res = await props.fn.mounts.exploreRemote({
      protocol: form.protocol,
      endpoint_url: form.endpoint_url.trim(),
      path: "/",
      auth_type: form.auth_type,
      username: form.username?.trim() || undefined,
      password: form.password?.trim() || undefined,
      bind_interface: "auto",
    });

    if (res.success && res.data) {
      const dirs = res.data.directories || [];
      const children = dirs.map((dir: string) => ({
        key: `/${dir}`,
        label: dir,
        data: `/${dir}`,
        icon: "pi pi-folder",
        leaf: false,
        children: [],
      }));

      treeNodes.value = [
        {
          key: "/",
          label: t("mountModal.rootLabel"),
          data: "/",
          icon: "pi pi-folder-open",
          leaf: children.length === 0,
          children,
        },
      ];

      selectedTreeKey.value = { "/": true };
      form.root_path = "/";
    } else {
      toast.add({
        severity: "error",
        summary: t("mountModal.toastProbeFailed"),
        detail: res.message || t("mountModal.toastProbeFailedDetail"),
        life: 4000,
      });
    }
  } finally {
    isTreeLoading.value = false;
  }
}

async function onNodeExpand(node: any) {
  if (node.children && node.children.length > 0) {
    return;
  }
  node.loading = true;
  try {
    const res = await props.fn.mounts.exploreRemote({
      protocol: form.protocol,
      endpoint_url: form.endpoint_url.trim(),
      path: node.data,
      auth_type: form.auth_type,
      username: form.username?.trim() || undefined,
      password: form.password?.trim() || undefined,
      bind_interface: "auto",
    });

    if (res.success && res.data) {
      const parentPath = node.data === "/" ? "" : node.data;
      const dirs = res.data.directories || [];
      node.children = dirs.map((dir: string) => ({
        key: `${parentPath}/${dir}`,
        label: dir,
        data: `${parentPath}/${dir}`,
        icon: "pi pi-folder",
        leaf: false,
        children: [],
      }));
      if (node.children.length === 0) {
        node.leaf = true;
      }
    }
  } finally {
    node.loading = false;
  }
}

function onTreeSelectChange(val: any) {
  if (!val) return;
  let selectedPath = "/";
  if (typeof val === "string") {
    selectedPath = val;
  } else if (typeof val === "object") {
    const keys = Object.keys(val);
    if (keys.length > 0) {
      selectedPath = keys[0];
    }
  }
  form.root_path = selectedPath;
}

function openEditModal(mount: StorageMountDto) {
  isEditMode.value = true;
  editTargetMountId.value = mount.mount_id;
  isReauthMode.value = false;
  reauthTargetMount.value = null;
  showAddForm.value = true;
  showTreePicker.value = false;
  treeNodes.value = [];
  selectedTreeKey.value = null;

  form.name = mount.name;
  form.protocol = mount.protocol;
  form.endpoint_url = mount.endpoint_url;
  form.root_path = mount.root_path || "/";
  form.auth_type = mount.auth_type || "basic";
  form.username = mount.username || "";
  form.password = ""; // 留空则保持原密码不变
  form.is_readonly = mount.is_readonly;
  form.bind_interface = mount.bind_interface || "auto";
  form.extra_json = mount.extra_json || "";
  form.allow_index_search = mount.allow_index_search ?? true;
  form.allow_mcp_read = mount.allow_mcp_read ?? false;
}

function cancelEditOrAdd() {
  isEditMode.value = false;
  editTargetMountId.value = "";
  showAddForm.value = false;
  showTreePicker.value = false;
}

async function open(targetMount?: StorageMountDto) {
  visible.value = true;
  showTreePicker.value = false;
  treeNodes.value = [];
  selectedTreeKey.value = null;
  await props.fn.mounts.loadMounts();

  if (targetMount) {
    openEditModal(targetMount);
  } else {
    showAddForm.value = false;
    isEditMode.value = false;
    editTargetMountId.value = "";
    isReauthMode.value = false;
    reauthTargetMount.value = null;
  }
}

async function handleAddOrUpdateMount() {
  if (!form.name.trim()) {
    toast.add({ severity: "warn", summary: t("mountModal.toastEnterMountName"), life: 2500 });
    return;
  }

  // 编辑模式：更新已有挂载配置
  if (isEditMode.value && editTargetMountId.value) {
    if (!form.endpoint_url.trim()) {
      toast.add({ severity: "warn", summary: t("mountModal.toastEnterServer"), life: 2500 });
      return;
    }
    isSubmitting.value = true;
    try {
      const res = await props.fn.mounts.updateMount(editTargetMountId.value, {
        name: form.name.trim(),
        endpoint_url: form.endpoint_url.trim(),
        root_path: form.root_path?.trim() || "/",
        auth_type: form.auth_type,
        username: form.username?.trim() || undefined,
        password: form.password?.trim() || undefined,
        is_readonly: form.is_readonly,
        allow_index_search: form.allow_index_search,
        allow_mcp_read: form.allow_mcp_read,
      });

      if (res.success && res.data) {
        toast.add({
          severity: "success",
          summary: t("mountModal.toastSaved"),
          detail: t("mountModal.toastUpdatedConfig", { name: form.name }),
          life: 3000,
        });
        isEditMode.value = false;
        editTargetMountId.value = "";
        showAddForm.value = false;
        await props.fn.mounts.loadMounts();
      } else {
        toast.add({
          severity: "error",
          summary: t("mountModal.toastEditFailed"),
          detail: res.message || t("mountModal.toastCheckConnDetail"),
          life: 5000,
        });
      }
    } finally {
      isSubmitting.value = false;
    }
    return;
  }

  // 针对百度网盘校验
  if (form.protocol === "baidu" && !form.extra_json) {
    toast.add({
      severity: "warn",
      summary: t("mountModal.toastNeedBaiduAuth"),
      detail: t("mountModal.toastNeedAuthDetail"),
      life: 3000,
    });
    return;
  }

  // 针对阿里云盘校验
  if (form.protocol === "aliyun" && !form.extra_json) {
    toast.add({
      severity: "warn",
      summary: t("mountModal.toastNeedAliyunAuth"),
      detail: t("mountModal.toastNeedAuthDetail"),
      life: 3000,
    });
    return;
  }

  isSubmitting.value = true;
  try {
    // 若处于重新授权模式
    if (isReauthMode.value && reauthTargetMount.value) {
      if (reauthTargetMount.value.protocol === "aliyun") {
        const res = await props.fn.mounts.reauthAliyunMount({
          mount_id: reauthTargetMount.value.mount_id,
          mode: aliyunAuthMode.value,
          client_id: aliyunClientId.value.trim() || undefined,
          client_secret: aliyunClientSecret.value.trim() || undefined,
        });

        if (res.success) {
          toast.add({
            severity: "success",
            summary: t("mountModal.toastReauthSuccess"),
            detail: t("mountModal.toastReauthSuccessDetail", { name: reauthTargetMount.value.name }),
            life: 3000,
          });
          isReauthMode.value = false;
          reauthTargetMount.value = null;
          await props.fn.mounts.loadMounts();
        } else {
          toast.add({
            severity: "error",
            summary: t("mountModal.toastReauthFailed"),
            detail: res.message || t("mountModal.toastReauthFailedDetail"),
            life: 4000,
          });
        }
        return;
      }

      const res = await props.fn.mounts.reauthBaiduMount({
        mount_id: reauthTargetMount.value.mount_id,
        mode: baiduAuthMode.value,
        client_id: customClientId.value.trim() || undefined,
        client_secret: customClientSecret.value.trim() || undefined,
      });

      if (res.success) {
        toast.add({
          severity: "success",
          summary: t("mountModal.toastReauthSuccess"),
          detail: t("mountModal.toastReauthSuccessDetail", { name: reauthTargetMount.value.name }),
          life: 3000,
        });
        isReauthMode.value = false;
        reauthTargetMount.value = null;
        await props.fn.mounts.loadMounts();
      } else {
        toast.add({
          severity: "error",
          summary: t("mountModal.toastReauthFailed"),
          detail: res.message || t("mountModal.toastReauthFailedDetail"),
          life: 4000,
        });
      }
      return;
    }

    // 常规新增挂载
    const res = await props.fn.mounts.addMount({
      name: form.name.trim(),
      protocol: form.protocol,
      endpoint_url: form.endpoint_url.trim(),
      root_path: form.root_path?.trim() || "/",
      auth_type: form.auth_type,
      username: form.username?.trim() || undefined,
      password: form.password?.trim() || undefined,
      is_readonly: form.is_readonly,
      bind_interface: "auto",
      extra_json: form.extra_json,
      allow_index_search: form.allow_index_search,
      allow_mcp_read: form.allow_mcp_read,
    });

    if (res.success && res.data) {
      toast.add({
        severity: "success",
        summary: t("mountModal.toastMountSuccess"),
        detail: t("mountModal.toastMountSuccessDetail", { name: form.name }),
        life: 3000,
      });
      showAddForm.value = false;
      browseMount(res.data);
    } else {
      toast.add({
        severity: "error",
        summary: t("mountModal.toastMountFailed"),
        detail: res.message || t("mountModal.toastCheckConnDetail"),
        life: 5000,
      });
    }
  } finally {
    isSubmitting.value = false;
  }
}

async function testMountConnection(mountId: string) {
  const res = await props.fn.mounts.testMount(mountId);
  if (res.success) {
    toast.add({ severity: "success", summary: t("mountModal.toastConnOk"), detail: res.message, life: 2500 });
  } else {
    toast.add({ severity: "error", summary: t("mountModal.toastConnFail"), detail: res.message, life: 4000 });
  }
  await props.fn.mounts.loadMounts();
}

async function crawlMountIndex(mountId: string) {
  const ok = await props.fn.mounts.crawlMount(mountId);
  if (ok) {
    toast.add({ severity: "info", summary: t("mountModal.toastReindexStarted"), detail: t("mountModal.toastReindexDetail"), life: 3000 });
  } else {
    toast.add({ severity: "warn", summary: t("mountModal.toastReindexFailed"), detail: t("mountModal.toastReindexFailedDetail"), life: 3000 });
  }
}

async function handleRemoveMount(mountId: string) {
  const ok = await props.fn.mounts.removeMount(mountId);
  if (ok) {
    toast.add({ severity: "info", summary: t("mountModal.toastMountRemoved"), life: 2500 });
  }
}

function browseMount(mount: StorageMountDto) {
  visible.value = false;
  if (typeof props.fn.selectMountAndBrowse === "function") {
    props.fn.selectMountAndBrowse(mount, "/");
  } else {
    props.fn.mounts.activeMount = mount;
    props.fn.explorer.browseMount(mount, "/");
  }
}

defineExpose({
  open,
  openEdit: openEditModal,
  openReauthModal,
});
</script>
