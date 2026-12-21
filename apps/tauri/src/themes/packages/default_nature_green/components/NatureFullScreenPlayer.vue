<template>
  <Transition
    enter-active-class="transition duration-350 ease-out"
    enter-from-class="opacity-0 scale-98 translate-y-6"
    enter-to-class="opacity-100 scale-100 translate-y-0"
    leave-active-class="transition duration-250 ease-in"
    leave-from-class="opacity-100 scale-100 translate-y-0"
    leave-to-class="opacity-0 scale-98 translate-y-6"
  >
    <div
      v-if="fn.audio.isFullScreenOpen && fn.audio.currentTrack"
      class="fixed inset-0 z-[60] text-slate-100 flex flex-col select-none overflow-hidden font-sans"
      style="background-color: #070b12;"
    >
      <!-- 背景多层流体弥散光斑 (Apple Music 风格沉浸动态背景) -->
      <div
        class="absolute inset-0 pointer-events-none opacity-45"
        style="background: radial-gradient(ellipse 75% 70% at 30% 15%, var(--theme-primary-30, rgba(94,145,66,0.32)), rgba(0,0,0,0)), radial-gradient(ellipse 65% 65% at 75% 85%, var(--theme-primary-20, rgba(94,145,66,0.18)), rgba(0,0,0,0));"
      ></div>
      <div
        v-if="fn.audio.currentTrack?.thumbnail_url && !coverImgError"
        class="absolute inset-0 pointer-events-none opacity-25 filter blur-[90px] scale-125 bg-center bg-cover transition-all duration-1000"
        :style="{ backgroundImage: `url(${fn.audio.currentTrack.thumbnail_url})` }"
      ></div>

      <!-- 1. 顶部栏 (返回/收起、曲目简要、歌词字号设置与详情) -->
      <header class="relative z-10 h-16 border-b border-white/[0.06] px-6 flex items-center justify-between shrink-0 bg-[#0b111e]/75 backdrop-blur-2xl">
        <!-- 左侧：收起按钮 + 歌曲名 -->
        <div class="flex items-center space-x-3.5 min-w-0">
          <button
            class="p-2 rounded-xl text-slate-300 hover:text-white hover:bg-white/10 transition-colors"
            :title="t('fullPlayer.collapseFullscreenTip')"
            @click="fn.audio.closeFullScreen"
          >
            <ChevronDown :size="24" />
          </button>

          <div class="min-w-0">
            <div class="flex items-center space-x-2">
              <span class="text-sm font-bold text-white truncate max-w-xs md:max-w-md">
                {{ displayTitle }}
              </span>
              <span
                v-if="fn.audio.currentTrackFormat"
                class="px-1.5 py-0.5 rounded text-[10px] font-mono font-bold text-primary-accent"
                style="background-color: var(--theme-primary-20); border: 1px solid var(--theme-primary-30);"
              >
                {{ fn.audio.currentTrackFormat }}
              </span>
            </div>
            <div class="text-xs text-slate-400 truncate">
              {{ displayArtist }} · {{ deviceSourceText }}
            </div>
          </div>
        </div>

        <!-- 右侧：歌词字号调节 (预置快捷按钮 + 加长 Slider 滑块最高 90px) 与详情/退出 -->
        <div class="flex items-center space-x-3 shrink-0">
          <!-- 歌词字号控制组件 (无边框轻量微晶胶囊) -->
          <div class="hidden sm:flex items-center space-x-3 px-4 py-1.5 rounded-full bg-white/[0.05] hover:bg-white/[0.08] border border-white/[0.06] backdrop-blur-md transition-colors">
            <span class="text-xs text-slate-300 flex items-center space-x-1 font-medium shrink-0">
              <Type :size="14" class="text-primary-accent" />
              <span>{{ t('fullPlayer.fontSizeLabel') }}</span>
            </span>

            <!-- 预置字号快捷按钮 (小18 / 中24 / 大34 / 特大48) -->
            <div class="flex items-center space-x-1 bg-black/40 rounded-full p-0.5">
              <button
                v-for="preset in fontSizePresets"
                :key="preset.size"
                class="px-2.5 py-0.5 text-xs rounded-full transition-all"
                :class="
                  fn.audio.lyricsFontSize === preset.size
                    ? 'bg-primary text-white font-bold shadow-xs'
                    : 'text-slate-400 hover:text-slate-200 hover:bg-white/10'
                "
                @click="applyFontSize(preset.size)"
              >
                {{ preset.label }}
              </button>
            </div>

            <!-- 滑块无级调节 (14px ~ 90px) -->
            <div class="w-32 md:w-44 px-1.5 flex items-center">
              <Slider
                v-model="fontSizeProxy"
                :min="14"
                :max="90"
                :step="1"
                class="w-full"
              />
            </div>
            <span class="text-xs font-mono text-primary-accent font-bold w-9 text-right shrink-0">
              {{ fn.audio.lyricsFontSize }}px
            </span>
          </div>

          <!-- 歌曲详情按钮 -->
          <button
            class="p-2 rounded-xl text-slate-300 hover:text-primary-accent hover:bg-white/10 transition-colors"
            :class="{ 'text-primary-accent bg-white/10': fn.audio.isDetailsOpen }"
            :title="t('fullPlayer.trackDetailsTip')"
            @click="fn.audio.openDetails(fn.audio.currentTrack)"
          >
            <Info :size="20" />
          </button>

          <!-- 关闭全屏 -->
          <button
            class="p-2 rounded-xl text-slate-300 hover:text-white hover:bg-white/10 transition-colors"
            :title="t('fullPlayer.exitFullscreenTip')"
            @click="fn.audio.closeFullScreen"
          >
            <X :size="20" />
          </button>
        </div>
      </header>

      <!-- 2. 主舞台视窗：左侧悬浮流光方卡 + 右侧自适应撑开歌词，整体始终水平居中 -->
      <main class="relative z-10 flex-1 min-h-0 flex items-center justify-center px-6 lg:px-14 overflow-hidden">
        <div class="w-fit max-w-full mx-auto flex flex-col md:flex-row items-center justify-center gap-8 lg:gap-16 h-full py-4">
          <!-- 2.1 左侧：Apple Music 现代悬浮流光方卡 + 曲目信息区 -->
          <div class="relative shrink-0 flex flex-col items-center md:items-start justify-center">
            <!-- 封面主体容器 (支持播放/暂停呼吸缩放与彩色弥散投影) -->
            <div
              class="relative w-60 h-60 sm:w-72 sm:h-72 lg:w-80 lg:h-80 cursor-pointer group"
              :title="fn.audio.isPlaying ? t('fullPlayer.clickPauseTip') : t('fullPlayer.clickPlayTip')"
              @click="fn.audio.togglePlay"
            >
              <!-- 底层彩色弥散呼吸光晕 -->
              <div
                v-if="fn.audio.currentTrack?.thumbnail_url && !coverImgError"
                class="absolute -inset-3 rounded-[36px] bg-center bg-cover filter blur-2xl pointer-events-none transition-all duration-700 ease-out"
                :class="fn.audio.isPlaying ? 'opacity-55 scale-100' : 'opacity-20 scale-88'"
                :style="{ backgroundImage: `url(${fn.audio.currentTrack.thumbnail_url})` }"
              ></div>
              <div
                v-else
                class="absolute -inset-3 rounded-[36px] filter blur-2xl pointer-events-none transition-all duration-700 ease-out"
                :class="fn.audio.isPlaying ? 'opacity-50 scale-100' : 'opacity-15 scale-88'"
                style="background: linear-gradient(135deg, var(--theme-primary, #5E9142), var(--theme-accent, #8CC462));"
              ></div>

              <!-- 圆角方卡 (Squircle) 本体 -->
              <div
                class="relative w-full h-full rounded-[28px] overflow-hidden ring-1 ring-white/15 transition-all duration-700 ease-[cubic-bezier(0.22,1,0.36,1)]"
                :class="
                  fn.audio.isPlaying
                    ? 'scale-100 shadow-[0_28px_70px_-12px_rgba(0,0,0,0.85)]'
                    : 'scale-[0.91] shadow-[0_14px_35px_-10px_rgba(0,0,0,0.65)] opacity-90'
                "
              >
                <!-- A. 有专辑封面图片 -->
                <img
                  v-if="fn.audio.currentTrack?.thumbnail_url && !coverImgError"
                  :src="fn.audio.currentTrack.thumbnail_url"
                  :alt="fn.audio.currentTrack.name"
                  class="w-full h-full object-cover object-top select-none pointer-events-none"
                  @error="coverImgError = true"
                />

                <!-- B. 无封面兜底：流体极光渐变画布 + 磨砂玻璃声波艺术卡 -->
                <div
                  v-else
                  class="w-full h-full relative overflow-hidden flex flex-col justify-between p-6 bg-gradient-to-br from-[#0f1926] via-[#10231e] to-[#090d14]"
                >
                  <!-- 极光弥散光球 -->
                  <div
                    class="absolute -top-12 -left-12 w-48 h-48 rounded-full filter blur-2xl opacity-50 pointer-events-none"
                    style="background: radial-gradient(circle, var(--theme-primary, #5E9142), transparent 70%);"
                  ></div>
                  <div
                    class="absolute -bottom-14 -right-10 w-52 h-52 rounded-full filter blur-2xl opacity-35 pointer-events-none"
                    style="background: radial-gradient(circle, var(--theme-accent, #8CC462), transparent 70%);"
                  ></div>

                  <!-- 顶部微晶标识栏 -->
                  <div class="relative z-10 flex items-center justify-between">
                    <span class="px-2.5 py-1 rounded-full text-[10px] font-mono font-bold tracking-widest uppercase bg-white/10 text-white/80 backdrop-blur-md border border-white/10">
                      {{ fn.audio.currentTrackFormat || 'AUDIO' }}
                    </span>
                    <span class="text-[11px] font-mono text-white/40">
                      {{ fn.audio.currentTrackSize }}
                    </span>
                  </div>

                  <!-- 中央磨砂玻璃声波几何核心 -->
                  <div class="relative z-10 my-auto mx-auto w-32 h-32 rounded-3xl bg-white/[0.05] backdrop-blur-xl border border-white/15 shadow-2xl flex flex-col items-center justify-center space-y-3">
                    <!-- 动态律动声波柱 -->
                    <div class="flex items-end justify-center space-x-1.5 h-10">
                      <span
                        v-for="bIdx in 5"
                        :key="bIdx"
                        class="w-1.5 rounded-full transition-all duration-300"
                        :class="fn.audio.isPlaying ? `sound-bar sound-bar-${bIdx}` : 'h-2.5 opacity-40'"
                        style="background: linear-gradient(to top, var(--theme-primary, #5E9142), var(--theme-accent, #8CC462));"
                      ></span>
                    </div>
                    <span class="text-[10px] font-mono tracking-widest text-white/50 uppercase">
                      {{ fn.audio.isPlaying ? 'NOW PLAYING' : 'PAUSED' }}
                    </span>
                  </div>

                  <!-- 底部装饰纹理 -->
                  <div class="relative z-10 flex items-center justify-between text-[10px] font-mono text-white/35">
                    <span class="truncate max-w-[140px]">{{ displayArtist }}</span>
                    <span>HI-RES STREAM</span>
                  </div>
                </div>

                <!-- 玻璃高光微反射遮罩 -->
                <div class="absolute inset-0 bg-gradient-to-tr from-transparent via-white/[0.03] to-white/[0.09] pointer-events-none"></div>

                <!-- 鼠标悬浮时的播放/暂停微晶浮标 -->
                <div class="absolute inset-0 bg-black/25 opacity-0 group-hover:opacity-100 transition-opacity duration-200 flex items-center justify-center">
                  <div class="w-14 h-14 rounded-full bg-black/55 backdrop-blur-md border border-white/20 text-white flex items-center justify-center shadow-xl transform scale-95 group-hover:scale-100 transition-transform">
                    <Pause v-if="fn.audio.isPlaying" :size="24" class="fill-current" />
                    <Play v-else :size="24" class="fill-current translate-x-0.5" />
                  </div>
                </div>
              </div>
            </div>

            <!-- 方卡正下方：歌曲标题、艺术家与音质徽标 (Apple Music 排版) -->
            <div class="mt-6 w-60 sm:w-72 lg:w-80 px-1 text-center md:text-left">
              <div class="flex items-center justify-center md:justify-start space-x-2">
                <h2
                  class="text-lg sm:text-xl font-extrabold text-white tracking-tight truncate"
                  :title="fn.audio.currentTrack.name"
                >
                  {{ displayTitle }}
                </h2>
              </div>

              <div class="mt-1 text-sm font-medium text-slate-400 truncate" :title="displaySubtitle">
                {{ displaySubtitle }}
              </div>

              <!-- 音质与来源胶囊行 -->
              <div class="mt-3 flex items-center justify-center md:justify-start flex-wrap gap-2">
                <span
                  v-if="fn.audio.currentTrackFormat"
                  class="px-2 py-0.5 rounded-md text-[10px] font-mono font-bold text-primary-accent tracking-wider"
                  style="background-color: var(--theme-primary-20); border: 1px solid var(--theme-primary-30);"
                >
                  {{ fn.audio.currentTrackFormat }}
                </span>
                <span class="px-2 py-0.5 rounded-md text-[10px] font-mono text-slate-400 bg-white/[0.05] border border-white/[0.06]">
                  {{ fn.audio.currentTrackSize }}
                </span>
                <span class="px-2 py-0.5 rounded-md text-[10px] text-slate-400 bg-white/[0.05] border border-white/[0.06] truncate max-w-[140px]">
                  {{ deviceSourceText }}
                </span>
              </div>
            </div>
          </div>

          <!-- 2.2 右侧：同步歌词视窗 (不固定死小宽度，随字号与单句长度自动撑开，左右整体居中) -->
          <div
            class="w-fit min-w-[320px] sm:min-w-[400px] max-w-[calc(100vw-3rem)] md:max-w-[calc(100vw-23rem)] lg:max-w-[calc(100vw-28rem)] h-[320px] sm:h-[420px] md:h-[520px] flex flex-col justify-center items-center overflow-hidden transition-all duration-300"
            :style="{ minWidth: dynamicLyricsMinWidth }"
          >
            <!-- A. 正在加载歌词提示 -->
            <div v-if="fn.audio.isLoadingLyrics" class="flex flex-col items-center justify-center space-y-3 py-12 text-slate-400 px-8">
              <Loader2 :size="28" class="text-primary-accent animate-spin" />
              <span class="text-sm font-medium">{{ t('fullPlayer.searchingLyrics') }}</span>
            </div>

            <!-- B. 已解析同步歌词滚动视窗 (w-max max-w-full 自动撑开不轻易换行) -->
            <div
              v-else-if="fn.audio.parsedLyrics.length > 0"
              ref="lyricsScrollContainer"
              class="w-full h-full overflow-y-auto space-y-5 px-6 sm:px-10 py-44 scroll-smooth text-center lyrics-scrollbar"
            >
              <div
                v-for="(line, idx) in fn.audio.parsedLyrics"
                :key="`${line.time}-${idx}`"
                :ref="(el) => setLyricLineRef(el, idx)"
                class="w-max max-w-full mx-auto transition-all duration-300 cursor-pointer break-words whitespace-normal leading-snug select-none px-4 py-2 rounded-2xl"
                :class="getLyricLineClass(idx)"
                :style="{
                  fontSize: `${fn.audio.lyricsFontSize}px`,
                  textShadow: idx === fn.audio.currentLyricIndex
                    ? '0 0 24px var(--theme-primary-glow)'
                    : 'none'
                }"
                :title="t('fullPlayer.seekToTip', { time: formatAudioTime(line.time) })"
                @click="fn.audio.seek(line.time)"
              >
                {{ line.text }}
              </div>
            </div>

            <!-- C. 仅有纯文本歌词 (未打时间轴) -->
            <div
              v-else-if="fn.audio.currentLyricsText"
              class="w-full h-full overflow-y-auto px-6 sm:px-10 py-10 text-center text-slate-200 leading-relaxed break-words whitespace-pre-wrap lyrics-scrollbar font-medium"
              :style="{ fontSize: `${fn.audio.lyricsFontSize}px` }"
            >
              {{ fn.audio.currentLyricsText }}
            </div>

            <!-- D. 暂无歌词空态引导 -->
            <div v-else class="flex flex-col items-center justify-center space-y-4 py-12 px-8">
              <div class="w-16 h-16 rounded-2xl bg-white/[0.04] border border-white/10 flex items-center justify-center shadow-inner">
                <Sparkles :size="26" class="text-slate-400" />
              </div>
              <p class="text-sm font-medium text-slate-400">{{ t('fullPlayer.noLyricsFound') }}</p>
              <button
                class="px-4 py-2 rounded-xl text-primary-accent text-xs font-semibold flex items-center space-x-1.5 transition-all shadow-sm active:scale-95"
                style="background-color: var(--theme-primary-20); border: 1px solid var(--theme-primary-40);"
                @click="fn.audio.loadLyricsForTrack(fn.audio.currentTrack)"
              >
                <Sparkles :size="14" />
                <span>{{ t('fullPlayer.retryLyricsOnlineBtn') }}</span>
              </button>
            </div>
          </div>
        </div>
      </main>

      <!-- 3. 底部悬浮胶囊播放条 (水平居中精致小组件) -->
      <footer class="relative z-20 pb-7 pt-2 px-4 flex items-center justify-center shrink-0 w-full pointer-events-none">
        <div class="pointer-events-auto rounded-full px-4 sm:px-5 py-2.5 bg-slate-900/90 hover:bg-slate-900/95 border border-white/10 shadow-[0_12px_45px_rgba(0,0,0,0.85)] backdrop-blur-2xl flex items-center space-x-2.5 sm:space-x-3.5 max-w-4xl transition-all">
          <!-- 微型圆角方卡封面 (同步方案A圆角方卡语言) -->
          <div
            class="w-7 h-7 sm:w-8 sm:h-8 rounded-lg bg-gradient-to-br from-slate-800 via-slate-900 to-slate-950 border border-white/15 flex items-center justify-center shrink-0 relative overflow-hidden shadow-inner cursor-pointer"
            :title="fn.audio.isPlaying ? t('fullPlayer.clickPauseTip') : t('fullPlayer.clickPlayTip')"
            @click="fn.audio.togglePlay"
          >
            <img
              v-if="fn.audio.currentTrack?.thumbnail_url && !coverImgError"
              :src="fn.audio.currentTrack.thumbnail_url"
              :alt="fn.audio.currentTrack.name"
              class="w-full h-full object-cover object-top select-none"
            />
            <div
              v-else
              class="w-full h-full flex items-center justify-center"
              style="background: linear-gradient(135deg, var(--theme-primary-30, rgba(94,145,66,0.3)), rgba(15,23,42,0.9));"
            >
              <span class="w-2 h-2 rounded-full bg-primary-accent" :class="{ 'animate-ping': fn.audio.isPlaying }"></span>
            </div>
          </div>

          <!-- 循环模式切换 -->
          <button
            class="p-1.5 rounded-full text-slate-400 hover:text-primary-accent hover:bg-white/10 transition-colors"
            :title="loopModeTooltip"
            @click="fn.audio.cycleLoopMode"
          >
            <Repeat1 v-if="fn.audio.loopMode === 'single'" :size="15" class="text-primary-accent" />
            <Shuffle v-else-if="fn.audio.loopMode === 'random'" :size="15" class="text-primary-accent" />
            <Repeat v-else :size="15" />
          </button>

          <!-- 上一首 -->
          <button
            class="p-1.5 rounded-full text-slate-300 hover:text-white hover:bg-white/10 transition-all active:scale-95"
            :title="t('fullPlayer.prevTrackTip')"
            @click="fn.audio.prev"
          >
            <SkipBack :size="17" />
          </button>

          <!-- 播放 / 暂停主题色主按钮 -->
          <button
            class="w-8 h-8 sm:w-9 sm:h-9 rounded-full bg-primary hover:bg-primary-accent text-white flex items-center justify-center shadow-primary-md transition-all active:scale-95 shrink-0"
            :title="fn.audio.isPlaying ? t('fullPlayer.pauseTip') : t('fullPlayer.playTip')"
            @click="fn.audio.togglePlay"
          >
            <Pause v-if="fn.audio.isPlaying" :size="16" class="fill-current" />
            <Play v-else :size="16" class="fill-current translate-x-0.5" />
          </button>

          <!-- 下一首 -->
          <button
            class="p-1.5 rounded-full text-slate-300 hover:text-white hover:bg-white/10 transition-all active:scale-95"
            :title="t('fullPlayer.nextTrackTip')"
            @click="fn.audio.next"
          >
            <SkipForward :size="17" />
          </button>

          <!-- 分割微线 -->
          <div class="w-px h-3.5 bg-white/15 shrink-0"></div>

          <!-- 融合进度条 (当前时间 + 交互式滑动条 + 总时长) -->
          <div class="flex items-center space-x-2">
            <span class="text-[11px] font-mono font-medium text-slate-400 w-8 text-right select-none">
              {{ formatAudioTime(fn.audio.currentTime) }}
            </span>

            <div
              class="w-28 sm:w-48 md:w-64 lg:w-80 h-3 flex items-center cursor-pointer group"
              @click="handleProgressClick"
            >
              <div class="w-full h-1.5 bg-white/15 rounded-full overflow-hidden group-hover:h-2 transition-all relative">
                <div
                  class="h-full bg-gradient-to-r from-primary to-primary-accent rounded-full relative transition-[width] duration-100 ease-linear"
                  :style="{ width: `${fn.audio.progressPercent}%` }"
                >
                  <!-- 拖动小指示球 -->
                  <div class="absolute right-0 top-1/2 -translate-y-1/2 w-3 h-3 rounded-full bg-white shadow-md opacity-0 group-hover:opacity-100 transition-opacity"></div>
                </div>
              </div>
            </div>

            <span class="text-[11px] font-mono font-medium text-slate-400 w-8 text-left select-none">
              {{ formatAudioTime(fn.audio.duration) }}
            </span>
          </div>

          <!-- 分割微线 -->
          <div class="w-px h-3.5 bg-white/15 shrink-0"></div>

          <!-- 喜欢/收藏爱心开关 -->
          <button
            class="p-1.5 rounded-full transition-all active:scale-90 cursor-pointer"
            :class="
              isCurrentFavorited
                ? 'text-rose-400 hover:bg-rose-500/15'
                : 'text-slate-400 hover:text-rose-400 hover:bg-white/10'
            "
            :title="isCurrentFavorited ? t('fullPlayer.unfavoriteTip') : t('fullPlayer.favoriteTip')"
            @click="handleToggleFavorite"
          >
            <Heart :size="16" :class="isCurrentFavorited ? 'fill-current' : ''" />
          </button>

          <!-- 音量悬浮调节 Popover 开关 -->
          <button
            class="p-1.5 rounded-full text-slate-400 hover:text-primary-accent hover:bg-white/10 transition-colors"
            :title="t('fullPlayer.volumeControlTip')"
            @click="toggleVolumePopover"
          >
            <VolumeX v-if="fn.audio.isMuted || fn.audio.volume === 0" :size="16" class="text-rose-400" />
            <Volume1 v-else-if="fn.audio.volume < 0.5" :size="16" />
            <Volume2 v-else :size="16" />
          </button>

          <!-- 播放队列抽屉开关 -->
          <button
            class="relative p-1.5 rounded-full text-slate-400 hover:text-primary-accent hover:bg-white/10 transition-colors"
            :class="{ 'text-primary-accent bg-white/10': fn.audio.isExpanded }"
            :title="t('fullPlayer.playQueueTip')"
            @click="fn.audio.toggleExpanded"
          >
            <ListMusic :size="16" />
            <span
              v-if="fn.audio.playlist.length > 0"
              class="absolute -top-1 -right-1 px-1 min-w-[14px] h-[14px] rounded-full text-[9px] font-mono font-bold bg-primary text-white flex items-center justify-center shadow-xs"
            >
              {{ fn.audio.playlist.length }}
            </span>
          </button>
        </div>
      </footer>

      <!-- 音量纵向调节 Popover (深色质感弹窗) -->
      <Popover ref="volumePopover">
        <div class="flex flex-col items-center py-2 px-1 select-none w-14 bg-slate-900 text-slate-200 rounded-xl">
          <span class="text-xs font-mono font-bold text-primary-accent mb-3">
            {{ volumePercent }}%
          </span>
          <div class="h-28 flex items-center justify-center my-1">
            <Slider
              v-model="volumePercent"
              orientation="vertical"
              :min="0"
              :max="100"
              :step="1"
              class="h-28"
            />
          </div>
          <button
            class="mt-3 p-1.5 rounded-lg text-slate-400 hover:text-white hover:bg-slate-800 transition-colors"
            :title="fn.audio.isMuted ? t('fullPlayer.unmuteTip') : t('fullPlayer.quickMuteTip')"
            @click="fn.audio.toggleMute"
          >
            <VolumeX v-if="fn.audio.isMuted || fn.audio.volume === 0" :size="15" class="text-rose-400" />
            <Volume2 v-else :size="15" />
          </button>
        </div>
      </Popover>
    </div>
  </Transition>
</template>

<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted, onUnmounted } from "vue";
import Popover from "primevue/popover";
import Slider from "primevue/slider";
import {
  Play,
  Pause,
  SkipBack,
  SkipForward,
  Repeat,
  Repeat1,
  Shuffle,
  Volume2,
  Volume1,
  VolumeX,
  ChevronDown,
  ListMusic,
  Info,
  Sparkles,
  X,
  Loader2,
  Type,
  Heart,
} from "lucide-vue-next";
import type { AppFunctionContext } from "../../../../core/context/app_function_context";
import { formatAudioTime } from "../../../../core/stores/audio";
import { useNatureI18n } from "../i18n";

const { t } = useNatureI18n();

const props = defineProps<{
  fn: AppFunctionContext;
}>();

const coverImgError = ref(false);

const isCurrentFavorited = computed(() => {
  const audioStore = props.fn.audio as any;
  if (typeof audioStore.isTrackFavorited === "function") {
    return audioStore.isTrackFavorited(props.fn.audio.currentTrack, props.fn.audio.targetDevice);
  }
  return false;
});

function handleToggleFavorite() {
  const audioStore = props.fn.audio as any;
  if (typeof audioStore.toggleFavorite === "function") {
    audioStore.toggleFavorite(props.fn.audio.currentTrack, props.fn.audio.targetDevice);
  }
}
watch(
  () => props.fn.audio.currentTrack?.thumbnail_url,
  () => {
    coverImgError.value = false;
  }
);

const volumePopover = ref();
function toggleVolumePopover(event: Event) {
  volumePopover.value?.toggle(event);
}

const volumePercent = computed({
  get: () => Math.round((props.fn.audio.volume || 0) * 100),
  set: (val: number) => {
    props.fn.audio.setVolume(val / 100);
  },
});

// 字号预设 (适当加大：小18 / 中24 / 大34 / 特大48，滑块最高支持 90)
const fontSizePresets = computed(() => [
  { label: t("fullPlayer.sizeSmall"), size: 18 },
  { label: t("fullPlayer.sizeMedium"), size: 24 },
  { label: t("fullPlayer.sizeLarge"), size: 34 },
  { label: t("fullPlayer.sizeXLarge"), size: 48 },
]);

function applyFontSize(val: number) {
  const clamped = Math.min(Math.max(Math.round(val), 14), 90);
  props.fn.audio.setLyricsFontSize(clamped);
  // 兼容热更新期间旧 Store 闭包上限未刷新的情况，确保响应式状态直接同步至 14~90
  if (props.fn.audio.lyricsFontSize !== clamped) {
    props.fn.audio.lyricsFontSize = clamped;
  }
}

const fontSizeProxy = computed({
  get: () => props.fn.audio.lyricsFontSize,
  set: (val: number) => {
    applyFontSize(val);
  },
});

// 歌词容器最小宽度跟随字号动态撑开，而实际宽度为 w-fit，可根据歌词单行长度自由扩展直至视口上限
const dynamicLyricsMinWidth = computed(() => {
  const size = props.fn.audio.lyricsFontSize || 24;
  const minW = Math.min(820, Math.max(360, size * 14));
  return `${minW}px`;
});

// 提取纯净歌曲名
const displayTitle = computed(() => {
  const track = props.fn.audio.currentTrack;
  if (!track) return t("fullPlayer.unknownTrack");
  if (track.music_meta?.title) return track.music_meta.title;
  const stem = track.name.replace(/\.[^/.]+$/, "");
  const cleaned = stem.replace(/^(\d+[\.\s\-_]+)/, "");
  if (cleaned.includes(" - ")) {
    return cleaned.split(" - ")[1]?.trim() || cleaned;
  }
  return cleaned;
});

// 提取艺术家
const displayArtist = computed(() => {
  const track = props.fn.audio.currentTrack;
  if (!track) return t("fullPlayer.unknownArtist");
  if (track.music_meta?.artist) return track.music_meta.artist;
  const stem = track.name.replace(/\.[^/.]+$/, "");
  const cleaned = stem.replace(/^(\d+[\.\s\-_]+)/, "");
  if (cleaned.includes(" - ")) {
    return cleaned.split(" - ")[0]?.trim() || t("fullPlayer.unknownArtist");
  }
  return t("fullPlayer.unknownArtist");
});

// 艺术家 + 专辑副标题
const displaySubtitle = computed(() => {
  const album = props.fn.audio.currentTrack?.music_meta?.album;
  if (album) {
    return `${displayArtist.value} — ${album}`;
  }
  return displayArtist.value;
});

// 根据与当前高亮行的距离，赋予景深层次感
function getLyricLineClass(idx: number): string {
  const current = props.fn.audio.currentLyricIndex;
  if (idx === current) {
    return "text-primary-accent font-extrabold scale-[1.03] bg-white/[0.03]";
  }
  const dist = current < 0 ? 1 : Math.abs(idx - current);
  if (dist === 1) {
    return "text-slate-200/85 font-semibold hover:text-white";
  }
  if (dist === 2) {
    return "text-slate-300/60 font-medium hover:text-slate-100";
  }
  return "text-slate-400/40 font-medium hover:text-slate-200";
}

// 循环模式提示
const loopModeTooltip = computed(() => {
  switch (props.fn.audio.loopMode) {
    case "single":
      return t("fullPlayer.loopSingleTip");
    case "random":
      return t("fullPlayer.loopRandomTip");
    default:
      return t("fullPlayer.loopListTip");
  }
});

// 节点来源信息
const deviceSourceText = computed(() => {
  const dev = props.fn.audio.targetDevice;
  if (!dev || dev.is_local) {
    return t("fullPlayer.localStorageSource");
  }
  return t("fullPlayer.fromNodeSource", { name: dev.name || dev.ip });
});

// 歌词容器滚动与自动跟踪
const lyricsScrollContainer = ref<HTMLElement | null>(null);
const lyricLineRefs = new Map<number, HTMLElement>();

function setLyricLineRef(el: any, index: number) {
  if (el) {
    lyricLineRefs.set(index, el as HTMLElement);
  } else {
    lyricLineRefs.delete(index);
  }
}

function scrollToActiveLyric(behavior: ScrollBehavior = "smooth") {
  const idx = props.fn.audio.currentLyricIndex;
  if (idx < 0 || !lyricsScrollContainer.value) return;
  nextTick(() => {
    const activeEl = lyricLineRefs.get(idx);
    if (activeEl && lyricsScrollContainer.value) {
      activeEl.scrollIntoView({
        behavior,
        block: "center",
      });
    }
  });
}

// 监听当前歌词高亮行，平滑滚动至容器中央
watch(
  () => props.fn.audio.currentLyricIndex,
  () => {
    scrollToActiveLyric("smooth");
  }
);

// 字号变化时保持当前高亮行居中
watch(
  () => props.fn.audio.lyricsFontSize,
  () => {
    scrollToActiveLyric("auto");
  }
);

// 点击进度条跳转
function handleProgressClick(e: MouseEvent) {
  const target = e.currentTarget as HTMLElement;
  const rect = target.getBoundingClientRect();
  const clickX = e.clientX - rect.left;
  const percent = Math.max(0, Math.min(clickX / rect.width, 1));
  const targetSec = percent * (props.fn.audio.duration || 0);
  props.fn.audio.seek(targetSec);
}

// 键盘快捷键支持 (Esc 退出全屏, Space 暂停/播放)
function handleKeyDown(e: KeyboardEvent) {
  if (!props.fn.audio.isFullScreenOpen) return;
  if (e.key === "Escape") {
    props.fn.audio.closeFullScreen();
  } else if (e.code === "Space" && e.target === document.body) {
    e.preventDefault();
    props.fn.audio.togglePlay();
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleKeyDown);
});

onUnmounted(() => {
  window.removeEventListener("keydown", handleKeyDown);
});
</script>

<style scoped>
@keyframes sound-wave {
  0%, 100% {
    height: 10px;
  }
  50% {
    height: 36px;
  }
}

.sound-bar {
  animation: sound-wave 1.1s ease-in-out infinite;
}
.sound-bar-1 {
  animation-duration: 0.95s;
  animation-delay: 0s;
}
.sound-bar-2 {
  animation-duration: 1.25s;
  animation-delay: 0.2s;
}
.sound-bar-3 {
  animation-duration: 0.85s;
  animation-delay: 0.4s;
}
.sound-bar-4 {
  animation-duration: 1.15s;
  animation-delay: 0.15s;
}
.sound-bar-5 {
  animation-duration: 1.05s;
  animation-delay: 0.3s;
}

/* 优雅暗色滚动条 */
.lyrics-scrollbar::-webkit-scrollbar {
  width: 4px;
}

.lyrics-scrollbar::-webkit-scrollbar-thumb {
  background: rgba(255, 255, 255, 0.18);
  border-radius: 4px;
}

.lyrics-scrollbar::-webkit-scrollbar-thumb:hover {
  background: var(--theme-primary, rgba(16, 185, 129, 0.6));
}

.lyrics-scrollbar::-webkit-scrollbar-track {
  background: transparent;
}
</style>
