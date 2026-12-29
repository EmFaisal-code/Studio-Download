// Studio Download - Frontend Controller (Developer / IDE Edition)

let currentVideoData = null;
let selectedVideoFormat = null;
let selectedAudioFormat = null;
let activeMode = 'video'; // 'video' or 'audio'
let ws = null;
let activeTasksMap = {};

const DEFAULT_VIDEO_FALLBACK_THUMB = '/static/thumb-placeholder.svg';

// DOM Elements
const videoUrlInput = document.getElementById('videoUrlInput');
const pasteBtn = document.getElementById('pasteBtn');
const analyzeBtn = document.getElementById('analyzeBtn');
const analyzeSpinner = document.getElementById('analyzeSpinner');
const analysisCard = document.getElementById('analysisCard');

const videoThumb = document.getElementById('videoThumb');
const videoDuration = document.getElementById('videoDuration');
const videoTitle = document.getElementById('videoTitle');
const channelName = document.getElementById('channelName');
const viewsCount = document.getElementById('viewsCount');

const tabVideo = document.getElementById('tabVideo');
const tabAudio = document.getElementById('tabAudio');
const videoFormatsContainer = document.getElementById('videoFormatsContainer');
const audioFormatsContainer = document.getElementById('audioFormatsContainer');
const resolutionGrid = document.getElementById('resolutionGrid');
const audioGrid = document.getElementById('audioGrid');
const videoContainerSelect = document.getElementById('videoContainerSelect');
const videoCodecSelect = document.getElementById('videoCodecSelect');

const startDownloadBtn = document.getElementById('startDownloadBtn');
const tasksSection = document.getElementById('tasksSection');
const tasksList = document.getElementById('tasksList');
const historyList = document.getElementById('historyList');
const emptyHistoryMsg = document.getElementById('emptyHistoryMsg');
const clearHistoryBtn = document.getElementById('clearHistoryBtn');
const openFolderBtn = document.getElementById('openFolderBtn');

const settingsBtn = document.getElementById('settingsBtn');
const settingsModal = document.getElementById('settingsModal');
const closeSettingsBtn = document.getElementById('closeSettingsBtn');
const cancelSettingsBtn = document.getElementById('cancelSettingsBtn');
const saveSettingsBtn = document.getElementById('saveSettingsBtn');
const downloadDirInput = document.getElementById('downloadDirInput');
const defaultFormatSelect = document.getElementById('defaultFormatSelect');
const openSettingsDirBtn = document.getElementById('openSettingsDirBtn');

const cookieSourceSelect = document.getElementById('cookieSourceSelect');
const cookieBrowserSelect = document.getElementById('cookieBrowserSelect');
const browserSelectRow = document.getElementById('browserSelectRow');
const cookieStatusTag = document.getElementById('cookieStatusTag');
const cookiePasteInput = document.getElementById('cookiePasteInput');
const saveCookiePasteBtn = document.getElementById('saveCookiePasteBtn');
const deleteCookieBtn = document.getElementById('deleteCookieBtn');
const themeSelect = document.getElementById('themeSelect');

const historySortBtn = document.getElementById('historySortBtn');
const historySortLabel = document.getElementById('historySortLabel');
const historyOrderBtn = document.getElementById('historyOrderBtn');
const historyOrderIcon = document.getElementById('historyOrderIcon');
const historySortDropdown = document.getElementById('historySortDropdown');
const maxConcurrentSelect = document.getElementById('maxConcurrentSelect');
const speedLimitSelect = document.getElementById('speedLimitSelect');

// Confirmation Modal Elements
const confirmModal = document.getElementById('confirmModal');
const confirmModalCloseBtn = document.getElementById('confirmModalCloseBtn');
const confirmCancelBtn = document.getElementById('confirmCancelBtn');
const confirmActionBtn = document.getElementById('confirmActionBtn');
const confirmModalTitle = document.getElementById('confirmModalTitle');
const confirmMainPrompt = document.getElementById('confirmMainPrompt');
const confirmSubPrompt = document.getElementById('confirmSubPrompt');
const confirmItemPreview = document.getElementById('confirmItemPreview');
const confirmItemThumb = document.getElementById('confirmItemThumb');
const confirmItemTitle = document.getElementById('confirmItemTitle');
const confirmItemMeta = document.getElementById('confirmItemMeta');
const confirmItemPath = document.getElementById('confirmItemPath');
const confirmOptionBox = document.getElementById('confirmOptionBox');
const confirmDeleteFileCheckbox = document.getElementById('confirmDeleteFileCheckbox');
const confirmOptTitle = document.getElementById('confirmOptTitle');
const confirmOptSub = document.getElementById('confirmOptSub');
const confirmFileMissingNotice = document.getElementById('confirmFileMissingNotice');
const confirmActionBtnDev = document.getElementById('confirmActionBtnDev');
const confirmActionBtnNormal = document.getElementById('confirmActionBtnNormal');
let confirmModalResolver = null;

let currentHistoryData = [];
let currentSortCriteria = localStorage.getItem('studio_history_sort') || 'date_added';
let currentSortOrder = localStorage.getItem('studio_history_order') || 'desc';

const sortLabels = {
  date_added: 'Date Added',
  date_updated: 'Date Updated',
  title: 'Title',
  duration: 'Duration',
  filesize: 'File Size',
  bitrate: 'Bitrate'
};

// Immediate theme application from localStorage to prevent flash
let initialSavedTheme = localStorage.getItem('studio_download_theme');
if (!initialSavedTheme || initialSavedTheme === 'cyber-yellow') {
  initialSavedTheme = 'modern-yellow';
} else if (initialSavedTheme === 'zinc') {
  initialSavedTheme = 'developer-zinc';
}
document.documentElement.setAttribute('data-theme', initialSavedTheme);
document.body && document.body.setAttribute('data-theme', initialSavedTheme);

// --- Initialization ---
document.addEventListener('DOMContentLoaded', () => {
  initWebSocket();
  loadHistory();
  loadSettings();
  setupEventListeners();
  loadExtensionInfo();
  setTimeout(() => checkForUpdates(false), 1200);

  // Check URL query parameters for stream auto-fill from extension
  try {
    const params = new URLSearchParams(window.location.search);
    const qUrl = params.get('url');
    const qTitle = params.get('title');
    const qRef = params.get('referer');
    const qCookie = params.get('cookie');
    const qUA = params.get('ua');

    if (qUrl) {
      window._streamTitle = qTitle || '';
      window._streamCookie = qCookie || '';
      window._streamUA = qUA || '';

      videoUrlInput.value = qUrl;
      videoUrlInput.dispatchEvent(new Event('input'));
      if (qRef) {
        const refInput = document.getElementById('streamRefererInput');
        const refGroup = document.getElementById('refererInputGroup');
        const toggleBtn = document.getElementById('toggleRefererBtn');
        if (refInput) refInput.value = qRef;
        if (refGroup) refGroup.style.display = 'block';
        if (toggleBtn) {
          const sp = toggleBtn.querySelector('span');
          if (sp) sp.textContent = '⚙ Header / Referer (Aktif) ▴';
        }
      }
      // Auto-analyze stream after UI renders
      setTimeout(() => {
        analyzeVideo();
      }, 350);
    }
  } catch (e) {
    console.warn('Error parsing query params:', e);
  }
});

// --- Event Listeners ---
function setupEventListeners() {
  // Language Switcher Toggle (Header)
  const langToggleBtn = document.getElementById('langToggleBtn');
  if (langToggleBtn) {
    langToggleBtn.addEventListener('click', () => {
      if (window.i18n) {
        const nextLang = window.i18n.getLanguage() === 'id' ? 'en' : 'id';
        window.i18n.setLanguage(nextLang);
        showToast(nextLang === 'id' ? '🇮🇩 Bahasa diubah ke Bahasa Indonesia' : '🇺🇸 Language switched to English', 'info');
      }
    });
  }

  // Language Dropdown in Settings Modal
  const languageSelect = document.getElementById('languageSelect');
  if (languageSelect) {
    languageSelect.addEventListener('change', (e) => {
      if (window.i18n) {
        window.i18n.setLanguage(e.target.value);
        showToast(e.target.value === 'id' ? '🇮🇩 Bahasa diubah ke Bahasa Indonesia' : '🇺🇸 Language switched to English', 'info');
      }
    });
  }

  // Custom Event for Dynamic UI Re-translation
  window.addEventListener('studio_language_changed', () => {
    updateDynamicTranslations();
  });

  // Paste from clipboard
  pasteBtn.addEventListener('click', async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (text) {
        window._streamTitle = '';
        window._streamCookie = '';
        window._streamUA = '';
        window._lastRemoteStreamUrl = '';
        videoUrlInput.value = text.trim();
        showToast(window.i18n ? window.i18n.t('toast_stream_received', 'Tautan berhasil disalin dari clipboard.') : 'Tautan berhasil disalin dari clipboard.', 'success');
        analyzeVideo();
      }
    } catch (err) {
      showToast(window.i18n ? window.i18n.t('toast_clipboard_empty', 'Gagal membaca clipboard. Tempel manual dengan Ctrl+V.') : 'Gagal membaca clipboard. Tempel manual dengan Ctrl+V.', 'error');
    }
  });

  // Enter key in input
  videoUrlInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      analyzeVideo();
    }
  });

  // Dynamic stream & platform badge detection
  videoUrlInput.addEventListener('input', () => {
    const rawVal = videoUrlInput.value.trim();
    if (window._lastRemoteStreamUrl && rawVal !== window._lastRemoteStreamUrl) {
      window._streamTitle = '';
      window._streamCookie = '';
      window._streamUA = '';
      window._lastRemoteStreamUrl = '';
    }
    const val = rawVal.toLowerCase();
    const urlTypeBadge = document.getElementById('urlTypeText');
    const urlTypeIcon = document.getElementById('urlTypeIcon');
    if (!urlTypeBadge) return;
    if (!val) {
      urlTypeBadge.textContent = 'YouTube, TikTok & Web Stream Ready';
      urlTypeIcon.textContent = '▶';
    } else if (val.includes('youtube.com') || val.includes('youtu.be')) {
      urlTypeBadge.textContent = 'YouTube Platform Detected';
      urlTypeIcon.textContent = '🔴';
    } else if (val.includes('tiktok.com') || val.includes('vt.tiktok.com')) {
      urlTypeBadge.textContent = 'TikTok VT Detected (No Watermark)';
      urlTypeIcon.textContent = '🎵';
    } else if (val.includes('.m3u8') || val.includes('/hls/')) {
      urlTypeBadge.textContent = 'HLS M3U8 Stream Detected';
      urlTypeIcon.textContent = '⚡';
    } else if (val.includes('.mpd')) {
      urlTypeBadge.textContent = 'DASH MPD Stream Detected';
      urlTypeIcon.textContent = '⚡';
    } else {
      urlTypeBadge.textContent = 'Web Media / Generic Stream';
      urlTypeIcon.textContent = '🌐';
    }
  });

  // Toggle Referer / Custom Header input
  const toggleRefererBtn = document.getElementById('toggleRefererBtn');
  const refererInputGroup = document.getElementById('refererInputGroup');
  if (toggleRefererBtn && refererInputGroup) {
    toggleRefererBtn.addEventListener('click', () => {
      const isHidden = refererInputGroup.style.display === 'none';
      refererInputGroup.style.display = isHidden ? 'block' : 'none';
      toggleRefererBtn.querySelector('span').textContent = isHidden ? '⚙ Header / Referer (Aktif) ▴' : '⚙ Header / Referer (Opsional) ▾';
    });
  }

  // Analyze button
  analyzeBtn.addEventListener('click', analyzeVideo);

  // Mode Tabs
  tabVideo.addEventListener('click', () => setMode('video'));
  tabAudio.addEventListener('click', () => setMode('audio'));

  // Start Download
  startDownloadBtn.addEventListener('click', handleStartDownload);
  initClipSlicerWeb();

  // Tasks Actions
  const clearTasksBtn = document.getElementById('clearTasksBtn');
  if (clearTasksBtn) {
    clearTasksBtn.addEventListener('click', clearTasks);
  }

  // History Actions
  clearHistoryBtn.addEventListener('click', handleClearHistory);
  openFolderBtn.addEventListener('click', () => openFolder());

  // History Sort Dropdown
  if (historySortBtn && historySortDropdown) {
    historySortBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      const isVisible = historySortDropdown.style.display === 'flex';
      historySortDropdown.style.display = isVisible ? 'none' : 'flex';
      historySortBtn.classList.toggle('active', !isVisible);
      historySortBtn.setAttribute('aria-expanded', !isVisible);
    });

    document.addEventListener('click', (e) => {
      if (!e.target.closest('#historySortContainer')) {
        historySortDropdown.style.display = 'none';
        historySortBtn.classList.remove('active');
        historySortBtn.setAttribute('aria-expanded', 'false');
      }
    });

    const sortOptions = historySortDropdown.querySelectorAll('.sort-item');
    sortOptions.forEach(opt => {
      opt.addEventListener('click', (e) => {
        e.stopPropagation();
        const criteria = opt.getAttribute('data-sort');
        if (criteria) {
          setHistorySortCriteria(criteria);
        }
        historySortDropdown.style.display = 'none';
        historySortBtn.classList.remove('active');
        historySortBtn.setAttribute('aria-expanded', 'false');
      });
    });
  }

  // History Sort Order Toggle
  if (historyOrderBtn) {
    historyOrderBtn.addEventListener('click', () => {
      toggleHistoryOrder();
    });
  }

  // Settings Modal
  settingsBtn.addEventListener('click', () => openSettings('downloads'));
  closeSettingsBtn.addEventListener('click', closeSettings);
  cancelSettingsBtn.addEventListener('click', closeSettings);
  saveSettingsBtn.addEventListener('click', handleSaveSettings);
  openSettingsDirBtn.addEventListener('click', () => openFolder(downloadDirInput.value));

  // Settings Tab Navigation
  document.querySelectorAll('.settings-nav-tab').forEach(tab => {
    tab.addEventListener('click', () => {
      const target = tab.getAttribute('data-tab');
      if (target) {
        switchSettingsTab(target);
      }
    });
  });

  // Cookie Settings
  if (cookieSourceSelect) {
    cookieSourceSelect.addEventListener('change', () => {
      if (browserSelectRow) {
        browserSelectRow.style.display = (cookieSourceSelect.value === 'browser') ? 'block' : 'none';
      }
    });
  }
  if (saveCookiePasteBtn) {
    saveCookiePasteBtn.addEventListener('click', handleSaveCookiePaste);
  }
  if (deleteCookieBtn) {
    deleteCookieBtn.addEventListener('click', handleDeleteCookies);
  }

  // Theme Switcher (Live Preview)
  if (themeSelect) {
    themeSelect.addEventListener('change', () => {
      applyTheme(themeSelect.value, true);
    });
  }

  // Confirmation Modal Listeners
  if (confirmModalCloseBtn) {
    confirmModalCloseBtn.addEventListener('click', () => closeConfirmModal(false));
  }
  if (confirmCancelBtn) {
    confirmCancelBtn.addEventListener('click', () => closeConfirmModal(false));
  }
  if (confirmActionBtn) {
    confirmActionBtn.addEventListener('click', () => closeConfirmModal(true));
  }
  if (confirmModal) {
    confirmModal.addEventListener('click', (e) => {
      if (e.target === confirmModal) closeConfirmModal(false);
    });
  }

  // Minimum Free Disk Capacity quick presets
  document.querySelectorAll('.disk-preset-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      const inp = document.getElementById('minFreeDiskInput');
      if (inp) {
        inp.value = btn.dataset.mb || '300';
        highlightDiskPresetButtons(inp.value);
      }
    });
  });
  const minFreeDiskInputEl = document.getElementById('minFreeDiskInput');
  if (minFreeDiskInputEl) {
    minFreeDiskInputEl.addEventListener('input', () => {
      highlightDiskPresetButtons(minFreeDiskInputEl.value);
    });
  }

  // Extension Settings Actions
  const openExtensionFolderBtn = document.getElementById('openExtensionFolderBtn');
  if (openExtensionFolderBtn) {
    openExtensionFolderBtn.addEventListener('click', handleOpenExtensionFolder);
  }
  const copyExtensionPathBtn = document.getElementById('copyExtensionPathBtn');
  if (copyExtensionPathBtn) {
    copyExtensionPathBtn.addEventListener('click', handleCopyExtensionPath);
  }
  const openBrowserExtensionsPageBtn = document.getElementById('openBrowserExtensionsPageBtn');
  if (openBrowserExtensionsPageBtn) {
    openBrowserExtensionsPageBtn.addEventListener('click', handleCopyBrowserExtUrl);
  }

  // Update Check & GitHub Installer Listeners
  const checkUpdateBtn = document.getElementById('checkUpdateBtn');
  if (checkUpdateBtn) {
    checkUpdateBtn.addEventListener('click', (e) => {
      e.preventDefault();
      checkForUpdates(true);
    });
  }
  const bannerInstallUpdateBtn = document.getElementById('bannerInstallUpdateBtn');
  if (bannerInstallUpdateBtn) {
    bannerInstallUpdateBtn.addEventListener('click', (e) => {
      e.preventDefault();
      if (window._latestUpdateInfo) {
        displayUpdateModal(window._latestUpdateInfo);
      } else {
        checkForUpdates(true);
      }
    });
  }
  const installUpdateBtn = document.getElementById('installUpdateBtn');
  if (installUpdateBtn) {
    installUpdateBtn.addEventListener('click', handleInstallUpdate);
  }
  const closeUpdateModalBtn = document.getElementById('closeUpdateModalBtn');
  if (closeUpdateModalBtn) {
    closeUpdateModalBtn.addEventListener('click', closeUpdateModal);
  }
  const dismissUpdateBtn = document.getElementById('dismissUpdateBtn');
  if (dismissUpdateBtn) {
    dismissUpdateBtn.addEventListener('click', closeUpdateModal);
  }
  const updateModal = document.getElementById('updateModal');
  if (updateModal) {
    updateModal.addEventListener('click', (e) => {
      if (e.target === updateModal) closeUpdateModal();
    });
  }
  const closeAnnouncementBtn = document.getElementById('closeAnnouncementBtn');
  if (closeAnnouncementBtn) {
    closeAnnouncementBtn.addEventListener('click', closeAnnouncementBanner);
  }

  // Global ESC key listener for modals
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      if (confirmModal && confirmModal.style.display === 'flex') {
        closeConfirmModal(false);
      } else if (settingsModal && settingsModal.style.display === 'flex') {
        closeSettings();
      } else if (updateModal && updateModal.style.display === 'flex') {
        closeUpdateModal();
      }
    }
  });
}

// --- WebSocket Setup ---
function initWebSocket() {
  const portEl = document.getElementById('enginePortText');
  if (portEl) {
    portEl.textContent = window.location.port || (window.location.protocol === 'https:' ? '443' : '80');
  }
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  const wsUrl = `${protocol}//${window.location.host}/ws/progress`;

  ws = new WebSocket(wsUrl);

  ws.onopen = () => {
    console.log('[IPC] WebSocket connected to Studio Download engine');
    const statusEl = document.getElementById('engineStatusText');
    if (statusEl) {
      statusEl.textContent = 'READY_200';
      statusEl.className = 'c-val c-val-ok';
    }
  };

  ws.onmessage = (event) => {
    try {
      const msg = JSON.parse(event.data);
      if (msg.type === 'init') {
        activeTasksMap = msg.tasks || {};
        renderTasks();
      } else if (msg.type === 'progress') {
        activeTasksMap[msg.task_id] = msg.data;
        renderTasks();

        if (msg.data.status === 'completed') {
          showToast(`Unduhan selesai: ${msg.data.title}`, 'success');
          loadHistory();
        } else if (msg.data.status === 'error') {
          showToast(`Unduhan gagal: ${msg.data.error || 'Terjadi kesalahan'}`, 'error');
          loadHistory();
        }
      } else if (msg.type === 'remote_stream') {
        videoUrlInput.value = msg.url;
        videoUrlInput.dispatchEvent(new Event('input'));
        if (msg.referer) {
          const refInput = document.getElementById('streamRefererInput');
          const refGroup = document.getElementById('refererInputGroup');
          const toggleBtn = document.getElementById('toggleRefererBtn');
          if (refInput) refInput.value = msg.referer;
          if (refGroup) refGroup.style.display = 'block';
          if (toggleBtn) {
            const sp = toggleBtn.querySelector('span');
            if (sp) sp.textContent = '⚙ Header / Referer (Aktif) ▴';
          }
        }
        window._streamTitle = msg.title || '';
        window._streamCookie = msg.cookie || '';
        window._streamUA = msg.user_agent || '';
        window._lastRemoteStreamUrl = (msg.url || '').trim();
        showToast(`Menerima stream dari browser: ${msg.title || 'Video'}`, 'info');
        analyzeVideo();
      } else if (msg.type === 'app_update' && msg.data) {
        renderAppUpdateProgress(msg.data);
      }
    } catch (e) {
      console.error('[IPC] Error parsing WS message:', e);
    }
  };

  ws.onclose = () => {
    console.warn('[IPC] WebSocket disconnected, retrying in 3s...');
    const statusEl = document.getElementById('engineStatusText');
    if (statusEl) {
      statusEl.textContent = 'RETRY_503';
      statusEl.className = 'c-val c-val-cyan';
    }
    setTimeout(initWebSocket, 3000);
  };

  ws.onerror = (err) => {
    console.error('[IPC] WebSocket error:', err);
  };
}

// --- Mode Switching ---
function setMode(mode) {
  activeMode = mode;
  if (mode === 'video') {
    tabVideo.classList.add('active');
    tabAudio.classList.remove('active');
    videoFormatsContainer.style.display = 'block';
    audioFormatsContainer.style.display = 'none';
  } else {
    tabAudio.classList.add('active');
    tabVideo.classList.remove('active');
    videoFormatsContainer.style.display = 'none';
    audioFormatsContainer.style.display = 'block';
  }
}

// --- Analyze Video URL ---
async function analyzeVideo() {
  const url = videoUrlInput.value.trim();
  if (!url) {
    showToast('Masukkan tautan video YouTube terlebih dahulu.', 'error');
    return;
  }

  // Loading state
  analyzeBtn.disabled = true;
  analyzeSpinner.style.display = 'block';
  const btnDev = analyzeBtn.querySelector('.lbl-dev');
  const btnNormal = analyzeBtn.querySelector('.lbl-normal');
  if (btnDev) btnDev.textContent = 'INGESTING...';
  if (btnNormal) btnNormal.textContent = 'Menganalisis...';

  try {
    const refererInput = document.getElementById('streamRefererInput');
    const isSameRemoteStream = Boolean(window._lastRemoteStreamUrl && url === window._lastRemoteStreamUrl);
    if (!isSameRemoteStream) {
      window._streamTitle = '';
      window._streamCookie = '';
      window._streamUA = '';
      window._lastRemoteStreamUrl = '';
    }
    const parsePayload = {
      url,
      title: isSameRemoteStream ? (window._streamTitle || undefined) : undefined,
      cookie: isSameRemoteStream ? (window._streamCookie || undefined) : undefined,
      user_agent: isSameRemoteStream ? (window._streamUA || undefined) : undefined
    };
    if (refererInput && refererInput.value.trim()) {
      parsePayload.referer = refererInput.value.trim();
    }

    const res = await fetch('/api/parse', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(parsePayload)
    });

    const data = await res.json();
    if (!res.ok) {
      if (res.status === 403 || (data.detail && data.detail.includes('BOT_CHECK_REQUIRED'))) {
        showToast('YouTube mewajibkan autentikasi (Bot Check). Buka menu CONFIG untuk menghubungkan cookies.', 'error');
        openSettings('auth');
        setTimeout(() => {
          const cg = document.getElementById('cookieSettingGroup');
          if (cg) {
            cg.scrollIntoView({ behavior: 'smooth' });
            cg.style.outline = '1px solid var(--accent-danger)';
            setTimeout(() => cg.style.outline = 'none', 3000);
          }
        }, 250);
        return;
      }
      throw new Error(data.detail || 'Gagal menganalisis link YouTube.');
    }

    currentVideoData = data;
    renderAnalysisResult(data);
    showToast('Manifest stream berhasil diekstrak!', 'success');
  } catch (err) {
    showToast(err.message, 'error');
  } finally {
    analyzeBtn.disabled = false;
    analyzeSpinner.style.display = 'none';
    if (btnDev) btnDev.textContent = 'RUN_ANALYZE()';
    if (btnNormal) btnNormal.textContent = 'Analisis Video';
  }
}

// --- Render Analysis Result ---
function renderAnalysisResult(info) {
  resetClipSlicerWeb();
  videoThumb.src = (info.thumbnail && (info.thumbnail.startsWith('http://') || info.thumbnail.startsWith('https://') || info.thumbnail.startsWith('data:'))) ? info.thumbnail : DEFAULT_VIDEO_FALLBACK_THUMB;
  videoThumb.onerror = () => { videoThumb.src = DEFAULT_VIDEO_FALLBACK_THUMB; };
  videoDuration.textContent = info.duration;
  videoTitle.textContent = info.title;
  const customTitleInput = document.getElementById('customTitleInput');
  if (customTitleInput) {
    customTitleInput.value = info.title;
  }
  channelName.textContent = info.uploader;
  viewsCount.textContent = info.views;

  // Render Video Resolutions
  resolutionGrid.innerHTML = '';
  selectedVideoFormat = null;

  if (info.resolutions && info.resolutions.length > 0) {
    info.resolutions.forEach((res, idx) => {
      const card = document.createElement('div');
      card.className = `format-card ${idx === 0 ? 'selected' : ''}`;

      card.innerHTML = `
        <div class="format-header mono">
          <span class="format-num dev-only">#0${idx + 1}</span>
          <span class="format-res">${escapeHtml(res.label)}</span>
        </div>
        <div class="format-code-body mono">
          <div class="format-row">
            <span class="c-key"><span class="lbl-dev">FPS:</span><span class="lbl-normal">Kecepatan:</span></span>
            <span class="c-val">${escapeHtml(res.fps)} fps</span>
          </div>
          <div class="format-row">
            <span class="c-key"><span class="lbl-dev">CODEC:</span><span class="lbl-normal">Format:</span></span>
            <span class="c-val">${escapeHtml(res.codec || 'VP9')}</span>
          </div>
        </div>
        <div class="format-footer mono">
          <span class="c-size">~${escapeHtml(res.filesize_formatted)}</span>
          <span class="c-tag">
            <span class="lbl-dev">[SELECT]</span>
            <span class="lbl-normal">Pilih</span>
          </span>
        </div>
      `;

      card.addEventListener('click', () => {
        document.querySelectorAll('#resolutionGrid .format-card').forEach(c => c.classList.remove('selected'));
        card.classList.add('selected');
        selectedVideoFormat = res;
      });

      if (idx === 0) selectedVideoFormat = res;
      resolutionGrid.appendChild(card);
    });
  } else {
    resolutionGrid.innerHTML = `
      <p class="mono" style="color:var(--text-muted); font-size:0.8rem;">
        <span class="lbl-dev">// Format otomatis akan diterapkan.</span>
        <span class="lbl-normal">Format terbaik akan dipilih secara otomatis.</span>
      </p>
    `;
  }

  // Render Audio Presets
  audioGrid.innerHTML = '';
  selectedAudioFormat = null;

  if (info.audio_presets && info.audio_presets.length > 0) {
    info.audio_presets.forEach((audio, idx) => {
      const card = document.createElement('div');
      card.className = `format-card ${idx === 0 ? 'selected' : ''}`;

      card.innerHTML = `
        <div class="format-header mono">
          <span class="format-num dev-only">#0${idx + 1}</span>
          <span class="format-res">${escapeHtml(audio.label)}</span>
        </div>
        <div class="format-code-body mono">
          <div class="format-row">
            <span class="c-key"><span class="lbl-dev">PROFILE:</span><span class="lbl-normal">Kualitas:</span></span>
            <span class="c-val">${escapeHtml(audio.badge)}</span>
          </div>
          <div class="format-row">
            <span class="c-key"><span class="lbl-dev">BITRATE:</span><span class="lbl-normal">Bitrate:</span></span>
            <span class="c-val">${escapeHtml(audio.quality)} kbps</span>
          </div>
        </div>
        <div class="format-footer mono">
          <span class="c-size">~${escapeHtml(audio.filesize_formatted)}</span>
          <span class="c-tag">
            <span class="lbl-dev">[AUDIO]</span>
            <span class="lbl-normal">Audio</span>
          </span>
        </div>
      `;

      card.addEventListener('click', () => {
        document.querySelectorAll('#audioGrid .format-card').forEach(c => c.classList.remove('selected'));
        card.classList.add('selected');
        selectedAudioFormat = audio;
      });

      if (idx === 0) selectedAudioFormat = audio;
      audioGrid.appendChild(card);
    });
  }

  analysisCard.style.display = 'block';
  analysisCard.scrollIntoView({ behavior: 'smooth' });
}

// --- Multi-Clip Time Range Slicer & Visual Video Trimmer ---
let clipItems = [];

function parseWebTimeStr(val) {
  if (val === null || val === undefined || val === '') return 0;
  if (typeof val === 'number' && !Number.isNaN(val)) return Math.max(0, Math.floor(val));
  const s = String(val).trim().toLowerCase().replace(/['"]/g, '');
  if (!s) return 0;

  // Support natural shorthand like "1h30m15s", "2h 5m", "90m", "45s"
  if (/[hms]/.test(s)) {
    const hMatch = s.match(/(\d+(?:\.\d+)?)\s*h/);
    const mMatch = s.match(/(\d+(?:\.\d+)?)\s*m/);
    const sMatch = s.match(/(\d+(?:\.\d+)?)\s*s/);
    if (hMatch || mMatch || sMatch) {
      const h = hMatch ? parseFloat(hMatch[1]) : 0;
      const m = mMatch ? parseFloat(mMatch[1]) : 0;
      const sec = sMatch ? parseFloat(sMatch[1]) : 0;
      return Math.max(0, Math.floor(h * 3600 + m * 60 + sec));
    }
  }

  if (/^\d+(?:\.\d+)?$/.test(s)) return Math.max(0, Math.floor(parseFloat(s)));

  const parts = s.split(':').map((p) => p.trim());
  try {
    if (parts.length === 3) {
      const h = parseInt(parts[0] || '0', 10) || 0;
      const m = parseInt(parts[1] || '0', 10) || 0;
      const sec = Math.floor(parseFloat(parts[2] || '0') || 0);
      return Math.max(0, h * 3600 + m * 60 + sec);
    } else if (parts.length === 2) {
      const m = parseInt(parts[0] || '0', 10) || 0;
      const sec = Math.floor(parseFloat(parts[1] || '0') || 0);
      return Math.max(0, m * 60 + sec);
    } else if (parts.length === 1) {
      return Math.max(0, Math.floor(parseFloat(parts[0] || '0') || 0));
    }
  } catch (e) {}
  return 0;
}

function formatWebHMS(seconds) {
  const sec = Math.max(0, Math.floor(Number(seconds) || 0));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  const p = (n) => String(n).padStart(2, '0');
  return `${p(h)}:${p(m)}:${p(s)}`;
}

function shouldUseLongTimeFormat() {
  const maxSec = currentVideoData ? Number(currentVideoData.duration_seconds || 0) : 0;
  return maxSec >= 3600;
}

function formatWebDuration(seconds, forceHMS = false) {
  if (!seconds || seconds <= 0) return forceHMS ? '00:00:00' : '00:00';
  seconds = Math.floor(seconds);
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  const p = (n) => String(n).padStart(2, '0');
  if (h > 0 || forceHMS) return `${p(h)}:${p(m)}:${p(s)}`;
  return `${p(m)}:${p(s)}`;
}

function formatWebTimeLabel(seconds) {
  seconds = Math.max(0, Math.floor(seconds));
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  const p = (n) => String(n).padStart(2, '0');
  if (h > 0) return `${p(h)}.${p(m)}.${p(s)}`;
  return `${p(m)}.${p(s)}`;
}

function clampToVideoDuration(sec) {
  const maxSec = currentVideoData ? Number(currentVideoData.duration_seconds || 0) : 0;
  let v = Math.max(0, Math.floor(Number(sec) || 0));
  if (maxSec > 0 && v > maxSec) v = Math.floor(maxSec);
  return v;
}

function extractYouTubeVideoId(info) {
  if (!info) return '';
  const url = info.webpage_url || (videoUrlInput ? videoUrlInput.value.trim() : '');
  const isYt = info.source_type === 'youtube' || /(?:youtube\.com|youtu\.be)/i.test(url);
  if (!isYt) return '';
  if (info.id && /^[A-Za-z0-9_-]{11}$/.test(String(info.id))) {
    return String(info.id);
  }
  const patterns = [
    /[?&]v=([A-Za-z0-9_-]{11})/,
    /youtu\.be\/([A-Za-z0-9_-]{11})/,
    /youtube\.com\/shorts\/([A-Za-z0-9_-]{11})/,
    /youtube\.com\/live\/([A-Za-z0-9_-]{11})/,
    /youtube\.com\/embed\/([A-Za-z0-9_-]{11})/
  ];
  for (const re of patterns) {
    const m = url.match(re);
    if (m && m[1]) return m[1];
  }
  return '';
}

function initClipSlicerWeb() {
  const toggle = document.getElementById('enableClipToggle');
  const body = document.getElementById('clipBodyWrapper');
  const badge = document.getElementById('activeClipsBadge');
  const addBtn = document.getElementById('btnAddClipWeb');
  const openVisualBtn = document.getElementById('btnOpenVisualTrimmer');
  const openVisualInlineBtn = document.getElementById('btnOpenVisualTrimmerInline');

  if (!toggle) return;

  toggle.addEventListener('change', () => {
    const isChecked = toggle.checked;
    if (body) body.style.display = isChecked ? 'block' : 'none';
    if (badge) badge.style.display = isChecked ? 'inline-block' : 'none';
    renderClipItemsWeb();
  });

  if (addBtn) {
    addBtn.addEventListener('click', () => {
      let startSec = 0;
      if (clipItems.length > 0) {
        startSec = clipItems[clipItems.length - 1].end;
      }
      const maxSec = currentVideoData ? (currentVideoData.duration_seconds || 0) : 0;
      let endSec = startSec + 60;
      if (maxSec > 0) {
        endSec = Math.min(endSec, maxSec);
        if (startSec >= maxSec) {
          startSec = Math.max(0, maxSec - 60);
          endSec = maxSec;
        }
      }
      addClipItemWeb(startSec, endSec);
    });
  }

  if (openVisualBtn) {
    openVisualBtn.addEventListener('click', () => openVisualTrimmer(0));
  }
  if (openVisualInlineBtn) {
    openVisualInlineBtn.addEventListener('click', () => openVisualTrimmer(Math.max(0, clipItems.length - 1)));
  }

  initVisualTrimmerModal();
}

function resetClipSlicerWeb() {
  closeVisualTrimmer(false);
  clipItems = [];
  const toggle = document.getElementById('enableClipToggle');
  const body = document.getElementById('clipBodyWrapper');
  const badge = document.getElementById('activeClipsBadge');
  if (toggle) toggle.checked = false;
  if (body) body.style.display = 'none';
  if (badge) badge.style.display = 'none';
  renderClipItemsWeb();
}

function addClipItemWeb(startSec, endSec, label = '') {
  const s = clampToVideoDuration(startSec);
  const e = clampToVideoDuration(endSec);
  const forceHMS = shouldUseLongTimeFormat() || s >= 3600 || e >= 3600;
  clipItems.push({
    start: s,
    end: e,
    startStr: formatWebDuration(s, forceHMS),
    endStr: formatWebDuration(e, forceHMS),
    label: label || ''
  });
  renderClipItemsWeb();
}

function renderClipItemsWeb() {
  const container = document.getElementById('clipRowsList');
  const badge = document.getElementById('activeClipsBadge');
  const toggle = document.getElementById('enableClipToggle');
  const hint = document.getElementById('clipDurationHint');
  const btnDev = startDownloadBtn ? startDownloadBtn.querySelector('.lbl-dev') : null;
  const btnNormal = startDownloadBtn ? startDownloadBtn.querySelector('.lbl-normal') : null;
  const maxSec = currentVideoData ? Number(currentVideoData.duration_seconds || 0) : 0;
  const forceHMS = shouldUseLongTimeFormat();

  if (hint && maxSec > 0) {
    const totalFmt = formatWebHMS(maxSec);
    hint.textContent = `// Durasi total: ${totalFmt} — dukung format HH:MM:SS (> 1 jam) atau klik "Pilih Lewat Video" untuk potong langsung di timeline:`;
  }

  if (badge) {
    badge.textContent = `[KLIP: ${clipItems.length}]`;
  }

  if (toggle && toggle.checked && clipItems.length > 0) {
    if (clipItems.length > 1) {
      if (btnDev) btnDev.textContent = `EXECUTE_DOWNLOAD (${clipItems.length} CLIPS)`;
      if (btnNormal) btnNormal.textContent = `Unduh ${clipItems.length} Klip Sekaligus`;
    } else {
      const dur = formatWebDuration(clipItems[0].end - clipItems[0].start, forceHMS);
      if (btnDev) btnDev.textContent = `EXECUTE_DOWNLOAD (1 CLIP [${dur}])`;
      if (btnNormal) btnNormal.textContent = `Unduh 1 Klip (${dur})`;
    }
  } else {
    if (btnDev) btnDev.textContent = 'EXECUTE_DOWNLOAD()';
    if (btnNormal) btnNormal.textContent = 'Mulai Unduh Media';
  }

  if (!container) return;
  container.innerHTML = '';

  if (clipItems.length === 0) {
    const emptyHint = document.createElement('div');
    emptyHint.className = 'clip-empty-hint mono';
    emptyHint.textContent = '// Belum ada klip. Klik "+ Tambah Rentang Klip" atau "Pilih Lewat Video" untuk mulai memotong.';
    container.appendChild(emptyHint);
    return;
  }

  clipItems.forEach((clip, idx) => {
    const rowForceHMS = forceHMS || clip.start >= 3600 || clip.end >= 3600;
    clip.startStr = formatWebDuration(clip.start, rowForceHMS);
    clip.endStr = formatWebDuration(clip.end, rowForceHMS);

    const row = document.createElement('div');
    row.className = 'clip-row mono';

    const diff = clip.end - clip.start;
    const isValid = diff > 0;
    const durLabel = isValid ? `[${formatWebDuration(diff, rowForceHMS)}]` : '[! SALAH]';

    row.innerHTML = `
      <span class="clip-row-idx">KLIP #${idx + 1}</span>
      <span class="clip-field-lbl">MULAI:</span>
      <input type="text" class="clip-start-input clip-time-input mono" value="${clip.startStr}" placeholder="${rowForceHMS ? '00:00:00' : '00:00'}" title="Format HH:MM:SS, MM:SS, atau 1h30m" spellcheck="false">
      <span class="clip-arrow">→</span>
      <span class="clip-field-lbl">SELESAI:</span>
      <input type="text" class="clip-end-input clip-time-input mono" value="${clip.endStr}" placeholder="${rowForceHMS ? '00:00:00' : '00:00'}" title="Format HH:MM:SS, MM:SS, atau 1h30m" spellcheck="false">
      <span class="clip-dur-badge ${isValid ? 'valid' : 'invalid'}">${durLabel}</span>
      <input type="text" class="clip-label-input mono" value="${escapeHtml(clip.label || '')}" placeholder="// Label (opsional)...">
      <button type="button" class="btn-action-icon clip-visual-row-btn" title="Pilih rentang ini lewat video langsung">
        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <rect x="2" y="4" width="20" height="16" rx="2"></rect>
          <polygon points="10 9 15 12 10 15 10 9" fill="currentColor" stroke="none"></polygon>
        </svg>
      </button>
      <button type="button" class="btn-action-icon btn-action-delete" title="Hapus klip">
        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>
      </button>
    `;

    const sInp = row.querySelector('.clip-start-input');
    const eInp = row.querySelector('.clip-end-input');
    const lInp = row.querySelector('.clip-label-input');
    const vBtn = row.querySelector('.clip-visual-row-btn');
    const dBtn = row.querySelector('.btn-action-delete');

    const commitStart = () => {
      const parsed = clampToVideoDuration(parseWebTimeStr(sInp.value));
      clip.start = parsed;
      const useH = forceHMS || clip.start >= 3600 || clip.end >= 3600;
      clip.startStr = formatWebDuration(clip.start, useH);
      renderClipItemsWeb();
    };

    const commitEnd = () => {
      const parsed = clampToVideoDuration(parseWebTimeStr(eInp.value));
      clip.end = parsed;
      const useH = forceHMS || clip.start >= 3600 || clip.end >= 3600;
      clip.endStr = formatWebDuration(clip.end, useH);
      renderClipItemsWeb();
    };

    sInp.addEventListener('change', commitStart);
    eInp.addEventListener('change', commitEnd);
    sInp.addEventListener('keydown', (ev) => { if (ev.key === 'Enter') { ev.preventDefault(); commitStart(); } });
    eInp.addEventListener('keydown', (ev) => { if (ev.key === 'Enter') { ev.preventDefault(); commitEnd(); } });

    lInp.addEventListener('input', () => {
      clip.label = lInp.value.trim();
    });

    vBtn.addEventListener('click', () => {
      openVisualTrimmer(idx);
    });

    dBtn.addEventListener('click', () => {
      if (clipItems.length <= 1) {
        if (toggle) toggle.checked = false;
        resetClipSlicerWeb();
      } else {
        clipItems.splice(idx, 1);
        renderClipItemsWeb();
      }
    });

    container.appendChild(row);
  });
}

// --- Visual Video Trimmer Modal Engine ---
const trimmerState = {
  isOpen: false,
  mode: 'none', // 'youtube' | 'html5' | 'fallback'
  ytPlayer: null,
  ytReady: false,
  ytApiLoading: false,
  ytPendingVideoId: null,
  pollTimer: null,
  totalSec: 0,
  currentSec: 0,
  inSec: 0,
  outSec: 120,
  zoomSpan: 0, // 0 = Full video, otherwise window size in seconds (600 = 10m, 120 = 2m)
  viewStart: 0,
  previewStopAt: null,
  editingIndex: 0,
  workingClips: [],
  dragMode: null, // 'playhead' | 'in' | 'out'
  lastDragSeekTs: 0
};

function getTrimmerViewBounds() {
  const total = Math.max(1, trimmerState.totalSec || 1);
  if (!trimmerState.zoomSpan || trimmerState.zoomSpan <= 0 || trimmerState.zoomSpan >= total) {
    return { start: 0, end: total, span: total };
  }
  const span = trimmerState.zoomSpan;
  const maxStart = Math.max(0, total - span);
  const start = Math.max(0, Math.min(maxStart, trimmerState.viewStart));
  return { start, end: Math.min(total, start + span), span };
}

function centerTrimmerViewAround(anchorSec) {
  const total = Math.max(1, trimmerState.totalSec || 1);
  if (!trimmerState.zoomSpan || trimmerState.zoomSpan <= 0 || trimmerState.zoomSpan >= total) {
    trimmerState.viewStart = 0;
    return;
  }
  const half = trimmerState.zoomSpan / 2;
  trimmerState.viewStart = Math.max(0, Math.min(total - trimmerState.zoomSpan, Math.round(anchorSec - half)));
}

function ensureSecVisibleInWindow(sec) {
  const { start, end, span } = getTrimmerViewBounds();
  if (trimmerState.zoomSpan > 0 && (sec < start || sec > end)) {
    centerTrimmerViewAround(sec);
    renderTrimmerRuler();
    return true;
  }
  if (span > 0) return false;
  return false;
}

function secToViewPct(sec) {
  const { start, span } = getTrimmerViewBounds();
  return ((sec - start) / Math.max(1, span)) * 100;
}

function ensureYouTubeIframeApi(onReady) {
  if (window.YT && window.YT.Player) {
    onReady();
    return;
  }
  const prevCb = window.onYouTubeIframeAPIReady;
  window.onYouTubeIframeAPIReady = () => {
    if (typeof prevCb === 'function') prevCb();
    onReady();
  };
  if (!trimmerState.ytApiLoading) {
    trimmerState.ytApiLoading = true;
    const tag = document.createElement('script');
    tag.src = 'https://www.youtube.com/iframe_api';
    tag.async = true;
    document.head.appendChild(tag);
  }
}

function initVisualTrimmerModal() {
  const modal = document.getElementById('visualTrimmerModal');
  if (!modal || modal.dataset.bound === '1') return;
  modal.dataset.bound = '1';

  const closeBtn = document.getElementById('closeTrimmerModalBtn');
  const cancelBtn = document.getElementById('trimmerCancelBtn');
  const applyBtn = document.getElementById('trimmerApplyBtn');
  const addNextBtn = document.getElementById('trimmerAddNextClipBtn');
  const playPauseBtn = document.getElementById('trimmerPlayPauseBtn');
  const previewClipBtn = document.getElementById('trimmerPreviewClipBtn');
  const speedSelect = document.getElementById('trimmerSpeedSelect');
  const zoomBtns = modal.querySelectorAll('.trimmer-zoom-btn');
  const markInBtn = document.getElementById('trimmerMarkInBtn');
  const markOutBtn = document.getElementById('trimmerMarkOutBtn');
  const gotoInBtn = document.getElementById('trimmerGotoInBtn');
  const gotoOutBtn = document.getElementById('trimmerGotoOutBtn');
  const inInput = document.getElementById('trimmerInInput');
  const outInput = document.getElementById('trimmerOutInput');
  const labelInput = document.getElementById('trimmerClipLabelInput');
  const track = document.getElementById('trimmerTimelineTrack');
  const handleIn = document.getElementById('trimmerHandleIn');
  const handleOut = document.getElementById('trimmerHandleOut');
  const hoverTip = document.getElementById('trimmerHoverTip');

  closeBtn?.addEventListener('click', () => closeVisualTrimmer(false));
  cancelBtn?.addEventListener('click', () => closeVisualTrimmer(false));
  modal.addEventListener('click', (e) => {
    if (e.target === modal) closeVisualTrimmer(false);
  });

  applyBtn?.addEventListener('click', () => closeVisualTrimmer(true));

  addNextBtn?.addEventListener('click', () => {
    const maxSec = trimmerState.totalSec || 3600;
    const labelInput = document.getElementById('trimmerClipLabelInput');
    const draftLabel = labelInput ? labelInput.value.trim() : '';

    if (trimmerState.editingIndex >= 0) {
      saveActiveTrimmerClipToWorking();
    } else {
      if (trimmerState.outSec <= trimmerState.inSec) {
        showToast('Set titik Mulai dan Selesai yang valid sebelum menyimpan klip.', 'error');
        return;
      }
      trimmerState.workingClips.push({
        start: Math.max(0, Math.floor(trimmerState.inSec)),
        end: Math.max(0, Math.floor(trimmerState.outSec)),
        label: draftLabel
      });
    }

    const lastEnd = trimmerState.workingClips.length > 0
      ? trimmerState.workingClips[trimmerState.workingClips.length - 1].end
      : trimmerState.outSec;
    const nextStart = Math.min(lastEnd, Math.max(0, maxSec - 10));
    const nextEnd = Math.min(maxSec, nextStart + 60);
    startDraftClipInTrimmer(nextStart, nextEnd > nextStart ? nextEnd : maxSec);
    trimmerSeekTo(trimmerState.inSec);
    showToast(`Klip #${trimmerState.workingClips.length} disimpan. Tandai rentang berikutnya.`, 'success');
  });

  playPauseBtn?.addEventListener('click', () => {
    trimmerState.previewStopAt = null;
    toggleTrimmerPlayback();
  });

  previewClipBtn?.addEventListener('click', () => {
    if (trimmerState.outSec <= trimmerState.inSec) {
      showToast('Set titik Mulai dan Selesai yang valid terlebih dahulu.', 'error');
      return;
    }
    trimmerState.previewStopAt = trimmerState.outSec;
    trimmerSeekTo(trimmerState.inSec);
    playTrimmerPlayback();
  });

  zoomBtns.forEach((btn) => {
    btn.addEventListener('click', () => {
      const z = btn.dataset.zoom === 'full' ? 0 : parseInt(btn.dataset.zoom || '0', 10);
      trimmerState.zoomSpan = Number.isFinite(z) && z > 0 ? z : 0;
      const anchor = (trimmerState.inSec + trimmerState.outSec) / 2;
      centerTrimmerViewAround(anchor);
      zoomBtns.forEach((b) => b.classList.toggle('active', b === btn));
      renderTrimmerRuler();
      updateTrimmerUI();
    });
  });

  modal.querySelectorAll('.trimmer-jump-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      trimmerState.previewStopAt = null;
      const delta = parseFloat(btn.dataset.seek || '0');
      trimmerSeekTo(trimmerState.currentSec + delta);
    });
  });

  speedSelect?.addEventListener('change', () => {
    const rate = parseFloat(speedSelect.value) || 1;
    if (trimmerState.mode === 'youtube' && trimmerState.ytPlayer && trimmerState.ytReady) {
      try { trimmerState.ytPlayer.setPlaybackRate(rate); } catch (e) {}
    } else if (trimmerState.mode === 'html5') {
      const v = document.getElementById('trimmerHtmlVideo');
      if (v) v.playbackRate = rate;
    }
  });

  markInBtn?.addEventListener('click', () => {
    const now = Math.floor(trimmerState.currentSec);
    trimmerState.inSec = now;
    if (trimmerState.outSec <= trimmerState.inSec) {
      trimmerState.outSec = Math.min(trimmerState.totalSec || now + 60, now + 60);
    }
    saveActiveTrimmerClipToWorking();
    updateTrimmerUI();
  });

  markOutBtn?.addEventListener('click', () => {
    const now = Math.floor(trimmerState.currentSec);
    trimmerState.outSec = now;
    if (trimmerState.outSec <= trimmerState.inSec) {
      trimmerState.inSec = Math.max(0, now - 30);
    }
    saveActiveTrimmerClipToWorking();
    updateTrimmerUI();
  });

  gotoInBtn?.addEventListener('click', () => trimmerSeekTo(trimmerState.inSec));
  gotoOutBtn?.addEventListener('click', () => trimmerSeekTo(trimmerState.outSec));

  const commitInInput = () => {
    const parsed = Math.min(trimmerState.totalSec || 999999, parseWebTimeStr(inInput.value));
    trimmerState.inSec = parsed;
    saveActiveTrimmerClipToWorking();
    updateTrimmerUI();
    trimmerSeekTo(parsed);
  };

  const commitOutInput = () => {
    const parsed = Math.min(trimmerState.totalSec || 999999, parseWebTimeStr(outInput.value));
    trimmerState.outSec = parsed;
    saveActiveTrimmerClipToWorking();
    updateTrimmerUI();
    trimmerSeekTo(parsed);
  };

  inInput?.addEventListener('change', commitInInput);
  outInput?.addEventListener('change', commitOutInput);
  inInput?.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); commitInInput(); } });
  outInput?.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); commitOutInput(); } });

  labelInput?.addEventListener('input', () => {
    saveActiveTrimmerClipToWorking();
    renderTrimmerClipsStrip();
  });

  // Timeline scrubbing & handle dragging (zoom-aware)
  const clientXToSec = (clientX) => {
    if (!track || trimmerState.totalSec <= 0) return 0;
    const rect = track.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / Math.max(1, rect.width)));
    const { start, span } = getTrimmerViewBounds();
    return Math.max(0, Math.min(trimmerState.totalSec, Math.round(start + ratio * span)));
  };

  const onPointerMove = (e) => {
    if (!trimmerState.dragMode) return;
    const sec = clientXToSec(e.clientX);
    if (trimmerState.dragMode === 'in') {
      trimmerState.inSec = Math.min(sec, Math.max(0, trimmerState.outSec - 1));
      saveActiveTrimmerClipToWorking();
      updateTrimmerUI();
      throttledDragSeek(trimmerState.inSec);
    } else if (trimmerState.dragMode === 'out') {
      trimmerState.outSec = Math.max(sec, Math.min(trimmerState.totalSec, trimmerState.inSec + 1));
      saveActiveTrimmerClipToWorking();
      updateTrimmerUI();
      throttledDragSeek(trimmerState.outSec);
    } else if (trimmerState.dragMode === 'playhead') {
      trimmerState.currentSec = sec;
      updateTrimmerUI();
      throttledDragSeek(sec);
    }
  };

  const onPointerUp = (e) => {
    if (!trimmerState.dragMode) return;
    const sec = clientXToSec(e.clientX);
    const mode = trimmerState.dragMode;
    trimmerState.dragMode = null;
    window.removeEventListener('pointermove', onPointerMove);
    window.removeEventListener('pointerup', onPointerUp);
    if (mode === 'in') trimmerSeekTo(trimmerState.inSec);
    else if (mode === 'out') trimmerSeekTo(trimmerState.outSec);
    else trimmerSeekTo(sec);
  };

  const startDrag = (mode, e) => {
    e.preventDefault();
    e.stopPropagation();
    trimmerState.dragMode = mode;
    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('pointerup', onPointerUp);
    onPointerMove(e);
  };

  handleIn?.addEventListener('pointerdown', (e) => startDrag('in', e));
  handleOut?.addEventListener('pointerdown', (e) => startDrag('out', e));
  track?.addEventListener('pointerdown', (e) => {
    if (e.target === handleIn || e.target === handleOut || handleIn?.contains(e.target) || handleOut?.contains(e.target)) return;
    startDrag('playhead', e);
  });

  track?.addEventListener('pointermove', (e) => {
    if (!hoverTip || trimmerState.totalSec <= 0) return;
    const rect = track.getBoundingClientRect();
    const relX = Math.max(0, Math.min(rect.width, e.clientX - rect.left));
    const { start, span } = getTrimmerViewBounds();
    const sec = Math.max(0, Math.min(trimmerState.totalSec, Math.round(start + (relX / Math.max(1, rect.width)) * span)));
    hoverTip.textContent = formatWebHMS(sec);
    hoverTip.style.left = `${(relX / Math.max(1, rect.width)) * 100}%`;
    hoverTip.style.display = 'block';
  });

  track?.addEventListener('pointerleave', () => {
    if (hoverTip) hoverTip.style.display = 'none';
  });

  // Keyboard shortcuts while Visual Trimmer modal is open
  document.addEventListener('keydown', (e) => {
    if (!trimmerState.isOpen) return;
    const tag = (e.target && e.target.tagName) ? e.target.tagName.toLowerCase() : '';
    if (e.key === 'Escape') {
      e.preventDefault();
      closeVisualTrimmer(false);
      return;
    }
    if (tag === 'input' || tag === 'textarea' || tag === 'select') return;

    if (e.code === 'Space') {
      e.preventDefault();
      toggleTrimmerPlayback();
    } else if (e.key === 'i' || e.key === 'I') {
      e.preventDefault();
      markInBtn?.click();
    } else if (e.key === 'o' || e.key === 'O') {
      e.preventDefault();
      markOutBtn?.click();
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      trimmerSeekTo(trimmerState.currentSec - (e.shiftKey ? 30 : 5));
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      trimmerSeekTo(trimmerState.currentSec + (e.shiftKey ? 30 : 5));
    }
  });
}

function throttledDragSeek(sec) {
  const now = Date.now();
  if (now - trimmerState.lastDragSeekTs > 140) {
    trimmerState.lastDragSeekTs = now;
    trimmerSeekTo(sec);
  }
}

function openVisualTrimmer(focusIndex = 0) {
  if (!currentVideoData) {
    showToast('Analisis video terlebih dahulu sebelum membuka Visual Trimmer.', 'error');
    return;
  }

  const modal = document.getElementById('visualTrimmerModal');
  if (!modal) return;

  const knownDur = Math.floor(Number(currentVideoData.duration_seconds || 0));
  const maxClipEnd = clipItems.reduce((m, c) => Math.max(m, Number(c.end) || 0), 0);
  const totalSec = knownDur > 0 ? knownDur : Math.max(120, maxClipEnd);
  trimmerState.totalSec = totalSec;
  if (knownDur <= 0) {
    showToast('Durasi total stream belum terdeteksi — Anda tetap bisa mengisi HH:MM:SS secara manual.', 'info');
  }
  trimmerState.zoomSpan = 0;
  trimmerState.viewStart = 0;
  trimmerState.previewStopAt = null;
  modal.querySelectorAll('.trimmer-zoom-btn').forEach((b) => {
    b.classList.toggle('active', b.dataset.zoom === 'full');
  });

  // Clone existing saved clips; do NOT auto-create a dummy #1 clip when empty
  trimmerState.workingClips = clipItems.map((c) => ({
    start: clampToVideoDuration(c.start),
    end: clampToVideoDuration(c.end),
    label: c.label || ''
  }));

  trimmerState.isOpen = true;
  modal.style.display = 'flex';
  document.body.style.overflow = 'hidden';

  if (trimmerState.workingClips.length > 0) {
    const safeIdx = Math.max(0, Math.min(focusIndex, trimmerState.workingClips.length - 1));
    selectWorkingClipInTrimmer(safeIdx);
  } else {
    startDraftClipInTrimmer(0, Math.min(totalSec, 120));
  }
  renderTrimmerRuler();
  mountTrimmerPlayer();
  startTrimmerPoller();
}

function startDraftClipInTrimmer(startSec, endSec) {
  trimmerState.editingIndex = -1;
  trimmerState.inSec = Math.max(0, Math.floor(startSec));
  trimmerState.outSec = Math.max(0, Math.floor(endSec));
  trimmerState.currentSec = trimmerState.inSec;

  const pill = document.getElementById('trimmerEditingPill');
  const labelInput = document.getElementById('trimmerClipLabelInput');
  if (pill) pill.textContent = 'KLIP BARU';
  if (labelInput) labelInput.value = '';

  updateTrimmerUI();
  renderTrimmerClipsStrip();
}

function selectWorkingClipInTrimmer(idx) {
  trimmerState.editingIndex = idx;
  const clip = trimmerState.workingClips[idx];
  if (!clip) return;
  trimmerState.inSec = clip.start;
  trimmerState.outSec = clip.end;
  trimmerState.currentSec = clip.start;

  const pill = document.getElementById('trimmerEditingPill');
  const labelInput = document.getElementById('trimmerClipLabelInput');
  if (pill) pill.textContent = `KLIP #${idx + 1}`;
  if (labelInput) labelInput.value = clip.label || '';

  updateTrimmerUI();
  renderTrimmerClipsStrip();
}

function saveActiveTrimmerClipToWorking() {
  if (trimmerState.editingIndex < 0) return;
  const clip = trimmerState.workingClips[trimmerState.editingIndex];
  if (!clip) return;
  clip.start = Math.max(0, Math.floor(trimmerState.inSec));
  clip.end = Math.max(0, Math.floor(trimmerState.outSec));
  const labelInput = document.getElementById('trimmerClipLabelInput');
  if (labelInput) clip.label = labelInput.value.trim();
}

function mountTrimmerPlayer() {
  const ytHost = document.getElementById('trimmerYtHost');
  const htmlVideo = document.getElementById('trimmerHtmlVideo');
  const fallbackStage = document.getElementById('trimmerFallbackStage');
  const fallbackThumb = document.getElementById('trimmerFallbackThumb');

  if (ytHost) ytHost.style.display = 'none';
  if (htmlVideo) {
    htmlVideo.pause();
    htmlVideo.removeAttribute('src');
    htmlVideo.style.display = 'none';
  }
  if (fallbackStage) fallbackStage.style.display = 'none';

  const ytId = extractYouTubeVideoId(currentVideoData);
  const previewUrl = currentVideoData && currentVideoData.preview_url ? String(currentVideoData.preview_url) : '';

  if (ytId) {
    trimmerState.mode = 'youtube';
    if (ytHost) ytHost.style.display = 'block';
    ensureYouTubeIframeApi(() => {
      if (!trimmerState.isOpen) return;
      if (trimmerState.ytPlayer && trimmerState.ytReady) {
        try {
          trimmerState.ytPlayer.cueVideoById({ videoId: ytId, startSeconds: trimmerState.inSec });
          return;
        } catch (e) {}
      }
      if (trimmerState.ytPlayer) {
        try { trimmerState.ytPlayer.destroy(); } catch (e) {}
        trimmerState.ytPlayer = null;
      }
      const host = document.getElementById('trimmerYtHost');
      if (host) host.innerHTML = '<div id="trimmerYtPlayer"></div>';
      trimmerState.ytReady = false;
      trimmerState.ytPlayer = new window.YT.Player('trimmerYtPlayer', {
        videoId: ytId,
        playerVars: {
          autoplay: 0,
          controls: 1,
          rel: 0,
          modestbranding: 1,
          start: Math.floor(trimmerState.inSec),
          origin: window.location.origin
        },
        events: {
          onReady: (ev) => {
            trimmerState.ytReady = true;
            const dur = Math.floor(ev.target.getDuration ? ev.target.getDuration() : 0);
            if (dur > trimmerState.totalSec) {
              trimmerState.totalSec = dur;
              renderTrimmerRuler();
              updateTrimmerUI();
            }
            if (trimmerState.inSec > 0) {
              try { ev.target.seekTo(trimmerState.inSec, true); } catch (err) {}
            }
          },
          onStateChange: () => updatePlayButtonState()
        }
      });
    });
  } else if (previewUrl && (previewUrl.startsWith('http://') || previewUrl.startsWith('https://')) && !previewUrl.includes('.m3u8')) {
    trimmerState.mode = 'html5';
    if (htmlVideo) {
      htmlVideo.src = previewUrl;
      htmlVideo.style.display = 'block';
      htmlVideo.onloadedmetadata = () => {
        if (htmlVideo.duration && Number.isFinite(htmlVideo.duration)) {
          const dur = Math.floor(htmlVideo.duration);
          if (dur > trimmerState.totalSec) {
            trimmerState.totalSec = dur;
            renderTrimmerRuler();
          }
        }
        if (trimmerState.inSec > 0) htmlVideo.currentTime = trimmerState.inSec;
        updateTrimmerUI();
      };
      htmlVideo.onplay = updatePlayButtonState;
      htmlVideo.onpause = updatePlayButtonState;
      htmlVideo.onerror = () => {
        if (!trimmerState.isOpen) return;
        htmlVideo.style.display = 'none';
        trimmerState.mode = 'fallback';
        if (fallbackStage) fallbackStage.style.display = 'flex';
        if (fallbackThumb) {
          fallbackThumb.src = currentVideoData.thumbnail || DEFAULT_VIDEO_FALLBACK_THUMB;
        }
      };
    }
  } else {
    trimmerState.mode = 'fallback';
    if (fallbackStage) fallbackStage.style.display = 'flex';
    if (fallbackThumb) {
      fallbackThumb.src = currentVideoData.thumbnail || DEFAULT_VIDEO_FALLBACK_THUMB;
    }
  }
}

function playTrimmerPlayback() {
  if (trimmerState.mode === 'youtube' && trimmerState.ytPlayer && trimmerState.ytReady) {
    try { trimmerState.ytPlayer.playVideo(); } catch (e) {}
  } else if (trimmerState.mode === 'html5') {
    const v = document.getElementById('trimmerHtmlVideo');
    if (v) v.play().catch(() => {});
  }
  updatePlayButtonState();
}

function pauseTrimmerPlayback() {
  if (trimmerState.mode === 'youtube' && trimmerState.ytPlayer && trimmerState.ytReady) {
    try { trimmerState.ytPlayer.pauseVideo(); } catch (e) {}
  } else if (trimmerState.mode === 'html5') {
    const v = document.getElementById('trimmerHtmlVideo');
    if (v) v.pause();
  }
  updatePlayButtonState();
}

function toggleTrimmerPlayback() {
  if (trimmerState.mode === 'youtube' && trimmerState.ytPlayer && trimmerState.ytReady) {
    try {
      const st = trimmerState.ytPlayer.getPlayerState();
      if (st === 1) trimmerState.ytPlayer.pauseVideo();
      else trimmerState.ytPlayer.playVideo();
    } catch (e) {}
  } else if (trimmerState.mode === 'html5') {
    const v = document.getElementById('trimmerHtmlVideo');
    if (v) {
      if (v.paused) v.play().catch(() => {});
      else v.pause();
    }
  }
  updatePlayButtonState();
}

function updatePlayButtonState() {
  const icon = document.getElementById('trimmerPlayIcon');
  const label = document.getElementById('trimmerPlayLabel');
  let playing = false;
  if (trimmerState.mode === 'youtube' && trimmerState.ytPlayer && trimmerState.ytReady) {
    try { playing = trimmerState.ytPlayer.getPlayerState() === 1; } catch (e) {}
  } else if (trimmerState.mode === 'html5') {
    const v = document.getElementById('trimmerHtmlVideo');
    playing = Boolean(v && !v.paused);
  }
  if (icon) icon.textContent = playing ? '⏸' : '▶';
  if (label) label.textContent = playing ? 'Jeda' : 'Putar';
}

function trimmerSeekTo(sec) {
  const clamped = Math.max(0, Math.min(trimmerState.totalSec || 999999, Math.floor(Number(sec) || 0)));
  trimmerState.currentSec = clamped;
  ensureSecVisibleInWindow(clamped);
  if (trimmerState.mode === 'youtube' && trimmerState.ytPlayer && trimmerState.ytReady) {
    try { trimmerState.ytPlayer.seekTo(clamped, true); } catch (e) {}
  } else if (trimmerState.mode === 'html5') {
    const v = document.getElementById('trimmerHtmlVideo');
    if (v) {
      try { v.currentTime = clamped; } catch (e) {}
    }
  }
  updateTrimmerUI();
}

function startTrimmerPoller() {
  if (trimmerState.pollTimer) clearInterval(trimmerState.pollTimer);
  trimmerState.pollTimer = setInterval(() => {
    if (!trimmerState.isOpen || trimmerState.dragMode) return;
    let cur = null;
    if (trimmerState.mode === 'youtube' && trimmerState.ytPlayer && trimmerState.ytReady) {
      try {
        const t = trimmerState.ytPlayer.getCurrentTime();
        if (typeof t === 'number' && !Number.isNaN(t)) cur = Math.floor(t);
      } catch (e) {}
    } else if (trimmerState.mode === 'html5') {
      const v = document.getElementById('trimmerHtmlVideo');
      if (v && !Number.isNaN(v.currentTime)) cur = Math.floor(v.currentTime);
    }
    if (cur !== null) {
      trimmerState.currentSec = cur;
      if (trimmerState.previewStopAt !== null && cur >= trimmerState.previewStopAt) {
        trimmerState.previewStopAt = null;
        pauseTrimmerPlayback();
      }
      updateTrimmerUI(true);
    }
  }, 220);
}

function renderTrimmerRuler() {
  const ruler = document.getElementById('trimmerRuler');
  const winLabel = document.getElementById('trimmerWindowLabel');
  const { start, end, span } = getTrimmerViewBounds();
  if (winLabel) {
    winLabel.textContent = trimmerState.zoomSpan > 0
      ? `ZOOM: ${formatWebHMS(start)} — ${formatWebHMS(end)}`
      : `TAMPILAN PENUH: ${formatWebHMS(start)} — ${formatWebHMS(end)}`;
  }
  if (!ruler) return;
  const spans = ruler.querySelectorAll('span');
  const marks = [0, 0.25, 0.5, 0.75, 1];
  spans.forEach((sp, i) => {
    sp.textContent = formatWebHMS(Math.round(start + span * (marks[i] || 0)));
  });
}

function renderTrimmerClipsStrip() {
  const strip = document.getElementById('trimmerClipsStrip');
  const ghostHost = document.getElementById('trimmerGhostClips');
  if (!strip) return;
  strip.innerHTML = '';
  if (ghostHost) ghostHost.innerHTML = '';

  const { start, end } = getTrimmerViewBounds();

  trimmerState.workingClips.forEach((c, i) => {
    // Render ghost bar on timeline for non-active clips within view window
    if (ghostHost && i !== trimmerState.editingIndex && c.end > c.start) {
      const visS = Math.max(start, Math.min(end, c.start));
      const visE = Math.max(start, Math.min(end, c.end));
      if (visE > visS) {
        const g = document.createElement('div');
        g.className = 'trimmer-ghost-bar';
        const sPct = secToViewPct(visS);
        const ePct = secToViewPct(visE);
        g.style.left = `${sPct}%`;
        g.style.width = `${Math.max(0.4, ePct - sPct)}%`;
        g.title = `KLIP #${i + 1}: ${formatWebHMS(c.start)} - ${formatWebHMS(c.end)}`;
        ghostHost.appendChild(g);
      }
    }

    const chip = document.createElement('button');
    chip.type = 'button';
    chip.className = `trimmer-clip-chip ${i === trimmerState.editingIndex ? 'active' : ''}`;
    const lbl = c.label ? ` • ${escapeHtml(c.label)}` : '';
    chip.innerHTML = `<span>#${i + 1}</span> <strong>${formatWebHMS(c.start)} → ${formatWebHMS(c.end)}</strong>${lbl}`;
    chip.addEventListener('click', () => {
      saveActiveTrimmerClipToWorking();
      selectWorkingClipInTrimmer(i);
      trimmerSeekTo(trimmerState.inSec);
    });
    strip.appendChild(chip);
  });
}

function updateTrimmerUI(lightweight = false) {
  const { start, end } = getTrimmerViewBounds();
  const curRawPct = secToViewPct(trimmerState.currentSec);
  const curClamped = Math.max(0, Math.min(100, curRawPct));

  const sel = document.getElementById('trimmerSelectionRange');
  const hIn = document.getElementById('trimmerHandleIn');
  const hOut = document.getElementById('trimmerHandleOut');
  const playhead = document.getElementById('trimmerPlayhead');
  const curTimeEl = document.getElementById('trimmerCurrentTime');
  const maxTimeEl = document.getElementById('trimmerMaxTime');
  const totalEl = document.getElementById('trimmerTotalDuration');

  if (playhead) {
    const visible = curRawPct >= -0.5 && curRawPct <= 100.5;
    playhead.style.display = visible ? 'block' : 'none';
    playhead.style.left = `${curClamped}%`;
  }
  if (curTimeEl) curTimeEl.textContent = formatWebHMS(trimmerState.currentSec);
  if (maxTimeEl) maxTimeEl.textContent = formatWebHMS(trimmerState.totalSec);
  if (totalEl) totalEl.textContent = `TOTAL ${formatWebHMS(trimmerState.totalSec)}`;

  if (lightweight) return;

  const visInSec = Math.max(start, Math.min(end, trimmerState.inSec));
  const visOutSec = Math.max(start, Math.min(end, trimmerState.outSec));
  const selLeftPct = secToViewPct(Math.min(visInSec, visOutSec));
  const selRightPct = secToViewPct(Math.max(visInSec, visOutSec));

  if (sel) {
    const visibleRange = trimmerState.outSec >= start && trimmerState.inSec <= end && selRightPct > selLeftPct;
    sel.style.display = visibleRange ? 'block' : 'none';
    sel.style.left = `${selLeftPct}%`;
    sel.style.width = `${Math.max(0.4, selRightPct - selLeftPct)}%`;
  }

  const inRawPct = secToViewPct(trimmerState.inSec);
  const outRawPct = secToViewPct(trimmerState.outSec);
  if (hIn) {
    const inVis = inRawPct >= -1 && inRawPct <= 101;
    hIn.style.display = inVis ? 'flex' : 'none';
    hIn.style.left = `${Math.max(0, Math.min(100, inRawPct))}%`;
    hIn.classList.toggle('edge-left', inRawPct < 4);
    hIn.classList.toggle('edge-right', inRawPct > 96);
  }
  if (hOut) {
    const outVis = outRawPct >= -1 && outRawPct <= 101;
    hOut.style.display = outVis ? 'flex' : 'none';
    hOut.style.left = `${Math.max(0, Math.min(100, outRawPct))}%`;
    hOut.classList.toggle('edge-left', outRawPct < 4);
    hOut.classList.toggle('edge-right', outRawPct > 96);
  }

  const inInput = document.getElementById('trimmerInInput');
  const outInput = document.getElementById('trimmerOutInput');
  const durEl = document.getElementById('trimmerClipDuration');
  if (inInput && document.activeElement !== inInput) inInput.value = formatWebHMS(trimmerState.inSec);
  if (outInput && document.activeElement !== outInput) outInput.value = formatWebHMS(trimmerState.outSec);

  const diff = trimmerState.outSec - trimmerState.inSec;
  if (durEl) {
    durEl.textContent = diff > 0 ? formatWebHMS(diff) : 'RENTANG SALAH';
    durEl.classList.toggle('invalid', diff <= 0);
  }
  renderTrimmerClipsStrip();
}

function closeVisualTrimmer(applyChanges = false) {
  const modal = document.getElementById('visualTrimmerModal');
  if (trimmerState.pollTimer) {
    clearInterval(trimmerState.pollTimer);
    trimmerState.pollTimer = null;
  }

  if (trimmerState.mode === 'youtube' && trimmerState.ytPlayer && trimmerState.ytReady) {
    try { trimmerState.ytPlayer.pauseVideo(); } catch (e) {}
  } else if (trimmerState.mode === 'html5') {
    const v = document.getElementById('trimmerHtmlVideo');
    if (v) v.pause();
  }

  if (applyChanges && trimmerState.isOpen) {
    let candidateClips = trimmerState.workingClips.map((c) => ({ ...c }));
    if (trimmerState.editingIndex >= 0) {
      saveActiveTrimmerClipToWorking();
      candidateClips = trimmerState.workingClips.map((c) => ({ ...c }));
    } else if (trimmerState.outSec > trimmerState.inSec) {
      const labelInput = document.getElementById('trimmerClipLabelInput');
      candidateClips.push({
        start: Math.max(0, Math.floor(trimmerState.inSec)),
        end: Math.max(0, Math.floor(trimmerState.outSec)),
        label: labelInput ? labelInput.value.trim() : ''
      });
    }
    const valid = candidateClips.filter((c) => c.end > c.start);
    if (valid.length === 0) {
      showToast('Rentang klip tidak valid (Waktu Selesai harus lebih besar dari Mulai).', 'error');
      return;
    }
    const forceHMS = shouldUseLongTimeFormat();
    clipItems = valid.map((c) => {
      const useH = forceHMS || c.start >= 3600 || c.end >= 3600;
      return {
        start: c.start,
        end: c.end,
        startStr: formatWebDuration(c.start, useH),
        endStr: formatWebDuration(c.end, useH),
        label: c.label || ''
      };
    });
    const toggle = document.getElementById('enableClipToggle');
    const body = document.getElementById('clipBodyWrapper');
    const badge = document.getElementById('activeClipsBadge');
    if (toggle) toggle.checked = true;
    if (body) body.style.display = 'block';
    if (badge) badge.style.display = 'inline-block';
    renderClipItemsWeb();
    showToast(`${clipItems.length} rentang klip diterapkan dari Visual Trimmer.`, 'success');
  }

  trimmerState.isOpen = false;
  if (modal) modal.style.display = 'none';
  document.body.style.overflow = '';
}

// --- Start Download ---
async function handleStartDownload() {
  if (!currentVideoData) {
    showToast('Silakan analisis video terlebih dahulu.', 'error');
    return;
  }

  const customTitleInput = document.getElementById('customTitleInput');
  const finalTitle = (customTitleInput && customTitleInput.value.trim()) || currentVideoData.title;

  const payload = {
    url: currentVideoData.webpage_url || videoUrlInput.value.trim(),
    title: finalTitle,
    thumbnail: currentVideoData.thumbnail,
    duration: currentVideoData.duration || '--',
    duration_seconds: currentVideoData.duration_seconds || 0,
    mode: activeMode
  };

  if (activeMode === 'video') {
    const codecPref = videoCodecSelect ? videoCodecSelect.value : 'compatible';
    payload.height = selectedVideoFormat ? selectedVideoFormat.height : null;
    payload.fps = selectedVideoFormat && selectedVideoFormat.fps ? Number(selectedVideoFormat.fps) : null;
    payload.format = videoContainerSelect.value || 'mkv';
    payload.codec_preference = codecPref;

    // Pick codec-specific format_id & metadata when available
    let chosenMeta = selectedVideoFormat;
    if (selectedVideoFormat && selectedVideoFormat.codecs) {
      if (codecPref === 'original' && selectedVideoFormat.codecs.original) {
        chosenMeta = selectedVideoFormat.codecs.original;
      } else if (codecPref === 'prores' && selectedVideoFormat.codecs.prores) {
        chosenMeta = selectedVideoFormat.codecs.prores;
      } else if (codecPref === 'compatible' && selectedVideoFormat.codecs.compatible) {
        chosenMeta = selectedVideoFormat.codecs.compatible;
      } else if (codecPref === 'av1') {
        const orig = selectedVideoFormat.codecs.original;
        chosenMeta = (orig && orig.codec === 'AV1') ? orig : null;
      }
    }

    payload.filesize_approx = (chosenMeta && chosenMeta.filesize_formatted) || (selectedVideoFormat ? selectedVideoFormat.filesize_formatted : '');
    payload.bitrate = selectedVideoFormat ? (selectedVideoFormat.tbr ? `${Math.round(selectedVideoFormat.tbr)} kbps` : `${selectedVideoFormat.height}p`) : '';
    if (chosenMeta && chosenMeta.format_id) {
      payload.format_id = chosenMeta.format_id;
    } else if (selectedVideoFormat && selectedVideoFormat.format_id && codecPref !== 'av1') {
      payload.format_id = selectedVideoFormat.format_id;
    }
    if (selectedVideoFormat && selectedVideoFormat.direct_url && codecPref !== 'av1') {
      payload.direct_url = selectedVideoFormat.direct_url;
    }
  } else {
    payload.format = selectedAudioFormat ? selectedAudioFormat.format : 'mp3';
    payload.audio_quality = selectedAudioFormat ? selectedAudioFormat.quality : '320';
    payload.filesize_approx = selectedAudioFormat ? selectedAudioFormat.filesize_formatted : '';
    payload.bitrate = selectedAudioFormat ? `${selectedAudioFormat.quality} kbps` : '320 kbps';
    if (selectedAudioFormat && selectedAudioFormat.direct_url) {
      payload.direct_url = selectedAudioFormat.direct_url;
    }
  }

  const refererInput = document.getElementById('streamRefererInput');
  if (refererInput && refererInput.value.trim()) {
    payload.referer = refererInput.value.trim();
  }
  const activeUrl = (videoUrlInput && videoUrlInput.value.trim()) || payload.url;
  const isSameRemote = Boolean(window._lastRemoteStreamUrl && activeUrl === window._lastRemoteStreamUrl);
  if (isSameRemote && window._streamCookie) {
    payload.cookie = window._streamCookie;
  }
  if (isSameRemote && window._streamUA) {
    payload.user_agent = window._streamUA;
  }

  const clipToggle = document.getElementById('enableClipToggle');
  if (clipToggle && clipToggle.checked && clipItems.length > 0) {
    const validClips = [];
    for (let i = 0; i < clipItems.length; i++) {
      const c = clipItems[i];
      if (c.end <= c.start) {
        showToast(`Rentang klip #${i + 1} tidak valid (Waktu mulai harus lebih kecil dari selesai).`, 'error');
        return;
      }
      const sTag = formatWebTimeLabel(c.start);
      const eTag = formatWebTimeLabel(c.end);
      const tag = c.label ? `[${c.label} ${sTag}-${eTag}]` : `[${sTag}-${eTag}]`;
      validClips.push({
        start: c.start,
        end: c.end,
        title: `${finalTitle} ${tag}`
      });
    }
    payload.clips = validClips;
  }

  startDownloadBtn.disabled = true;

  try {
    const res = await fetch('/api/download', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });

    const data = await res.json();
    if (!res.ok) {
      throw new Error(data.detail || 'Gagal memulai unduhan.');
    }

    showToast('Thread worker dimulai.', 'success');
    tasksSection.style.display = 'block';
    tasksSection.scrollIntoView({ behavior: 'smooth' });
  } catch (err) {
    showToast(err.message, 'error');
  } finally {
    startDownloadBtn.disabled = false;
  }
}

// --- Render Tasks ---
function renderTasks() {
  const taskIds = Object.keys(activeTasksMap);
  if (taskIds.length === 0) {
    tasksSection.style.display = 'none';
    return;
  }

  tasksSection.style.display = 'block';
  tasksList.innerHTML = '';

  taskIds.forEach(id => {
    const task = activeTasksMap[id];
    const taskEl = document.createElement('div');
    taskEl.className = 'task-item';

    const isCompleted = task.status === 'completed';
    const isError = task.status === 'error';
    const isCancelled = task.status === 'cancelled';
    const isMuxing = task.status === 'muxing';
    const isQueued = task.status === 'queued';
    const isPaused = task.status === 'paused';
    const isDownloading = task.status === 'starting' || task.status === 'downloading';
    const isRunning = isDownloading || isMuxing || isQueued;

    let statusText = `${task.progress}%`;
    let statusColor = 'var(--text-primary)';
    let progressFillBg = 'var(--accent-contrast)';

    if (isQueued) {
      statusText = '<span class="lbl-dev">QUEUED</span><span class="lbl-normal">Antrean</span>';
      statusColor = 'var(--syntax-num)';
      progressFillBg = 'var(--syntax-num)';
    } else if (isPaused) {
      statusText = '<span class="lbl-dev">PAUSED</span><span class="lbl-normal">Dijeda</span>';
      statusColor = 'var(--syntax-constant, #fbbf24)';
      progressFillBg = 'var(--syntax-constant, #fbbf24)';
    } else if (isMuxing) {
      statusText = '<span class="lbl-dev">MUXING_FFMPEG</span><span class="lbl-normal">Menggabungkan Video...</span>';
      statusColor = 'var(--syntax-keyword)';
      progressFillBg = 'var(--syntax-keyword)';
    } else if (isCompleted) {
      statusText = '<span class="lbl-dev">COMPLETED</span><span class="lbl-normal">Selesai</span>';
      statusColor = 'var(--syntax-string)';
      progressFillBg = 'var(--syntax-string)';
    } else if (isCancelled) {
      statusText = '<span class="lbl-dev">ABORTED</span><span class="lbl-normal">Dibatalkan</span>';
      statusColor = 'var(--text-muted)';
      progressFillBg = 'var(--border-strong)';
    } else if (isError) {
      statusText = '<span class="lbl-dev">ERR_FAIL</span><span class="lbl-normal">Gagal</span>';
      statusColor = 'var(--accent-danger)';
      progressFillBg = 'var(--accent-danger)';
    }

    const safeId = escapeHtml(id);
    const encFilepath = task.filepath ? encodeURIComponent(task.filepath).replace(/'/g, '%27') : '';
    let actionButtons = '';
    if (isDownloading) {
      actionButtons = `
        <button class="btn-action-small mono" style="color:var(--syntax-constant, #fbbf24); border-color: rgba(251,191,36,0.3)" onclick="pauseTask('${safeId}')">
          <span class="lbl-dev">PAUSE</span>
          <span class="lbl-normal">Jeda</span>
        </button>
        <button class="btn-action-small mono" style="color:var(--accent-danger); border-color: rgba(244,63,94,0.3)" onclick="cancelTask('${safeId}')">
          <span class="lbl-dev">ABORT</span>
          <span class="lbl-normal">Batal</span>
        </button>
      `;
    } else if (isPaused) {
      const diskRecheckBtn = task.disk_low ? `
        <button class="btn-action-small mono" style="color:var(--syntax-string, #4ade80); border-color: rgba(74,222,128,0.35)" onclick="recheckDiskTask('${safeId}')">
          <span class="lbl-dev">RECHECK_DISK</span>
          <span class="lbl-normal">Cek Ulang Disk</span>
        </button>
      ` : `
        <button class="btn-action-small mono" style="color:var(--accent-contrast, #38bdf8); border-color: rgba(56,189,248,0.3)" onclick="resumeTask('${safeId}')">
          <span class="lbl-dev">RESUME</span>
          <span class="lbl-normal">Lanjutkan</span>
        </button>
      `;
      actionButtons = `
        ${diskRecheckBtn}
        <button class="btn-action-small mono" style="color:var(--accent-danger); border-color: rgba(244,63,94,0.3)" onclick="cancelTask('${safeId}')">
          <span class="lbl-dev">ABORT</span>
          <span class="lbl-normal">Batal</span>
        </button>
      `;
    } else if (isMuxing || isQueued) {
      actionButtons = `
        <button class="btn-action-small mono" style="color:var(--accent-danger); border-color: rgba(244,63,94,0.3)" onclick="cancelTask('${safeId}')">
          <span class="lbl-dev">ABORT</span>
          <span class="lbl-normal">Batal</span>
        </button>
      `;
    } else if (isCompleted && task.filepath) {
      actionButtons = `
        <button class="btn-action-small mono" onclick="openFile('${encFilepath}')">
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2"><polygon points="5 3 19 12 5 21 5 3"></polygon></svg>
          <span class="lbl-dev">PLAY</span>
          <span class="lbl-normal">Putar</span>
        </button>
        <button class="btn-action-small mono" onclick="openFolder('${encFilepath}')">
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"></path></svg>
          <span class="lbl-dev">DIR</span>
          <span class="lbl-normal">Folder</span>
        </button>
        <button class="btn-action-icon btn-action-delete" onclick="dismissTask('${safeId}')" title="Hapus dari antrean" aria-label="Tutup">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <line x1="18" y1="6" x2="6" y2="18"></line>
            <line x1="6" y1="6" x2="18" y2="18"></line>
          </svg>
        </button>
      `;
    } else {
      actionButtons = `
        <button class="btn-action-icon btn-action-delete" onclick="dismissTask('${safeId}')" title="Hapus" aria-label="Hapus">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <line x1="18" y1="6" x2="6" y2="18"></line>
            <line x1="6" y1="6" x2="18" y2="18"></line>
          </svg>
        </button>
      `;
    }

    const safeTitle = escapeHtml(task.title || 'Media');
    const safeRes = escapeHtml(task.resolution || 'MEDIA');
    const safeFmt = escapeHtml((task.format || '').toUpperCase());
    const safeSpeed = escapeHtml(task.speed || '0 KB/s');
    const safeProg = Math.max(0, Math.min(100, Number(task.progress) || 0));
    const safeDl = escapeHtml(task.downloaded || '0 MB');
    const safeTot = escapeHtml(task.total || '0 MB');
    const rawEtaText = task.error ? task.error : (task.eta ? ((task.eta.includes('YouTube') || task.eta.includes('FFmpeg') || task.eta.includes('antrean') || task.eta.includes('Dibatalkan') || task.eta.includes('Siap') || task.eta === '--') ? task.eta : 'ETA ' + task.eta) : '');
    const safeEtaText = escapeHtml(rawEtaText);

    taskEl.innerHTML = `
      <div class="task-top mono">
        <div class="task-title-wrapper">
          <span class="pid-badge">PID_${escapeHtml(id.slice(-4).toUpperCase())}</span>
          <span class="task-badge">[${safeRes} • ${safeFmt}]</span>
          <span class="task-title" title="${safeTitle}">${safeTitle}</span>
        </div>
        <div class="task-stats mono">
          <span class="c-speed">${safeSpeed}</span>
          <span class="c-status" style="color: ${statusColor}">${statusText}</span>
        </div>
      </div>
      
      <div class="progress-bar-container">
        <div class="progress-bar-fill" style="width: ${safeProg}%; background: ${progressFillBg}"></div>
      </div>

      <div class="task-bottom mono">
        <div>
          <span>${safeDl} / ${safeTot}</span>
          <span style="margin-left: 12px; color: ${task.error ? 'var(--accent-danger)' : 'var(--text-muted)'}">
            ${safeEtaText}
          </span>
        </div>
        <div class="task-actions mono">
          ${actionButtons}
        </div>
      </div>
    `;

    tasksList.appendChild(taskEl);
  });
}

async function pauseTask(taskId) {
  try {
    const res = await fetch(`/api/tasks/${encodeURIComponent(taskId)}/pause`, { method: 'POST' });
    if (!res.ok) {
      const errData = await res.json().catch(() => ({}));
      showToast(errData.detail || 'Gagal menjeda unduhan.', 'error');
      return;
    }
    if (activeTasksMap[taskId]) {
      activeTasksMap[taskId].status = 'paused';
      renderTasks();
    }
    showToast('Unduhan dijeda.', 'info');
  } catch (err) {
    showToast('Gagal menjeda unduhan.', 'error');
  }
}

async function resumeTask(taskId) {
  try {
    const res = await fetch(`/api/tasks/${encodeURIComponent(taskId)}/resume`, { method: 'POST' });
    if (!res.ok) {
      const errData = await res.json().catch(() => ({}));
      showToast(errData.detail || 'Gagal melanjutkan unduhan.', 'error');
      return;
    }
    if (activeTasksMap[taskId]) {
      activeTasksMap[taskId].status = 'downloading';
      renderTasks();
    }
    showToast('Melanjutkan unduhan...', 'info');
  } catch (err) {
    showToast('Gagal melanjutkan unduhan.', 'error');
  }
}

async function recheckDiskTask(taskId) {
  try {
    const res = await fetch(`/api/tasks/${encodeURIComponent(taskId)}/recheck-disk`, { method: 'POST' });
    const data = await res.json().catch(() => ({}));
    if (res.ok && data.ok) {
      showToast(data.message || 'Ruang disk mencukupi. Melanjutkan konversi...', 'success');
    } else {
      showToast(data.message || data.detail || 'Ruang penyimpanan masih belum mencukupi.', 'error');
    }
  } catch (err) {
    showToast('Gagal memeriksa ruang penyimpanan.', 'error');
  }
}

async function cancelTask(taskId) {
  try {
    await fetch(`/api/tasks/${taskId}/cancel`, { method: 'POST' });
    showToast('Mengirim sinyal SIGINT / Abort...', 'info');
  } catch (err) {
    showToast('Gagal membatalkan unduhan.', 'error');
  }
}

async function dismissTask(taskId) {
  try {
    await fetch(`/api/tasks/${taskId}`, { method: 'DELETE' });
    delete activeTasksMap[taskId];
    renderTasks();
  } catch (err) {
    console.error(err);
  }
}

async function clearTasks() {
  try {
    await fetch('/api/tasks', { method: 'DELETE' });
    for (const tid in activeTasksMap) {
      if (['completed', 'error', 'cancelled'].includes(activeTasksMap[tid].status)) {
        delete activeTasksMap[tid];
      }
    }
    renderTasks();
    showToast('Thread yang selesai telah dibersihkan.', 'success');
  } catch (err) {
    console.error(err);
  }
}

// --- Download History Helpers & Sorting ---
function parseDurationSec(item) {
  if (item.duration_seconds && !isNaN(Number(item.duration_seconds))) {
    return Number(item.duration_seconds);
  }
  if (!item.duration || item.duration === '--') return 0;
  const parts = item.duration.split(':').map(Number);
  if (parts.length === 3) return (parts[0] || 0) * 3600 + (parts[1] || 0) * 60 + (parts[2] || 0);
  if (parts.length === 2) return (parts[0] || 0) * 60 + (parts[1] || 0);
  return 0;
}

function parseFilesizeBytes(item) {
  if (item.filesize_bytes && !isNaN(Number(item.filesize_bytes))) {
    return Number(item.filesize_bytes);
  }
  if (!item.total) return 0;
  const str = String(item.total).trim();
  const m = str.match(/([0-9.]+)\s*(B|KB|MB|GB|TB)/i);
  if (!m) return 0;
  const num = parseFloat(m[1]);
  const unit = m[2].toUpperCase();
  const mult = { B: 1, KB: 1024, MB: 1024 * 1024, GB: 1024 * 1024 * 1024, TB: 1024 * 1024 * 1024 * 1024 };
  return num * (mult[unit] || 1);
}

function parseBitrateNum(item) {
  const str = String(item.bitrate || item.resolution || '');
  const m = str.match(/([0-9.]+)/);
  return m ? parseFloat(m[1]) : 0;
}

function sortHistoryList(list, criteria, order) {
  const sorted = [...list];
  sorted.sort((a, b) => {
    let cmp = 0;
    if (criteria === 'date_added') {
      const timeA = a.created_at || a.id || '';
      const timeB = b.created_at || b.id || '';
      cmp = timeA.localeCompare(timeB);
    } else if (criteria === 'date_updated') {
      const timeA = a.updated_at || a.created_at || a.id || '';
      const timeB = b.updated_at || b.created_at || b.id || '';
      cmp = timeA.localeCompare(timeB);
    } else if (criteria === 'title') {
      const titleA = (a.title || '').toLowerCase();
      const titleB = (b.title || '').toLowerCase();
      cmp = titleA.localeCompare(titleB);
    } else if (criteria === 'duration') {
      cmp = parseDurationSec(a) - parseDurationSec(b);
    } else if (criteria === 'filesize') {
      cmp = parseFilesizeBytes(a) - parseFilesizeBytes(b);
    } else if (criteria === 'bitrate') {
      cmp = parseBitrateNum(a) - parseBitrateNum(b);
    }
    return order === 'asc' ? cmp : -cmp;
  });
  return sorted;
}

function updateSortDropdownUI() {
  if (historySortLabel) {
    const loc = window.i18n ? window.i18n.t('sort_' + currentSortCriteria) : null;
    historySortLabel.textContent = loc || sortLabels[currentSortCriteria] || 'Date Added';
  }
  if (historyOrderIcon) {
    historyOrderIcon.textContent = currentSortOrder === 'asc' ? '↑' : '↓';
    if (historyOrderBtn) {
      const isId = window.i18n ? window.i18n.getLanguage() === 'id' : true;
      historyOrderBtn.title = currentSortOrder === 'asc' 
        ? (isId ? 'Urutan: Menaik / A-Z / Terlama (Klik untuk Menurun)' : 'Order: Ascending / A-Z / Oldest (Click for Descending)')
        : (isId ? 'Urutan: Menurun / Z-A / Terbaru (Klik untuk Menaik)' : 'Order: Descending / Z-A / Newest (Click for Ascending)');
    }
  }
  if (historySortDropdown) {
    const items = historySortDropdown.querySelectorAll('.sort-item');
    items.forEach(el => {
      const criteria = el.getAttribute('data-sort');
      const match = criteria === currentSortCriteria;
      el.classList.toggle('active', match);
      const nameEl = el.querySelector('.sort-name');
      if (nameEl && criteria && window.i18n) {
        nameEl.textContent = window.i18n.t('sort_' + criteria);
      }
    });
  }
}

function updateDynamicTranslations() {
  updateSortDropdownUI();
  renderHistory();
  if (typeof renderTasks === 'function') {
    renderTasks();
  }
  const statusNormal = document.getElementById('engineStatusNormal');
  if (statusNormal && window.i18n) {
    statusNormal.innerHTML = `<span class="status-pulse-dot"></span>${window.i18n.t('engine_ready')}`;
  }
  const btnText = document.getElementById('startDownloadBtnText');
  if (btnText && window.i18n) {
    btnText.textContent = activeMode === 'video' ? window.i18n.t('start_download_btn') : window.i18n.t('start_download_audio_btn');
  }
}

function setHistorySortCriteria(criteria) {
  currentSortCriteria = criteria;
  localStorage.setItem('studio_history_sort', criteria);
  renderHistory();
}

function toggleHistoryOrder() {
  currentSortOrder = currentSortOrder === 'asc' ? 'desc' : 'asc';
  localStorage.setItem('studio_history_order', currentSortOrder);
  renderHistory();
}

function renderHistory() {
  updateSortDropdownUI();
  const historyCountBadge = document.getElementById('historyCountBadge');

  if (!currentHistoryData || currentHistoryData.length === 0) {
    emptyHistoryMsg.style.display = 'flex';
    historyList.innerHTML = '';
    historyList.appendChild(emptyHistoryMsg);
    if (historyCountBadge) historyCountBadge.style.display = 'none';
    return;
  }

  if (historyCountBadge) {
    historyCountBadge.textContent = `${currentHistoryData.length} File`;
    historyCountBadge.style.display = 'inline-flex';
  }

  emptyHistoryMsg.style.display = 'none';
  historyList.innerHTML = '';

  const sorted = sortHistoryList(currentHistoryData, currentSortCriteria, currentSortOrder);

  sorted.forEach((item) => {
    const el = document.createElement('div');
    el.className = 'history-item';

    const thumb = (item.thumbnail && (item.thumbnail.startsWith('http://') || item.thumbnail.startsWith('https://') || item.thumbnail.startsWith('data:')))
      ? item.thumbnail
      : DEFAULT_VIDEO_FALLBACK_THUMB;

    const dateDisplay = (currentSortCriteria === 'date_updated' && item.updated_at)
      ? `Upd: ${item.updated_at}`
      : (item.created_at || '');

    const durDisplay = item.duration && item.duration !== '--' ? ` • ${item.duration}` : '';
    const bitrateDisplay = item.bitrate ? ` • ${item.bitrate}` : '';

    const safeThumb = escapeHtml(thumb);
    const safeItemTitle = escapeHtml(item.title || 'Media');
    const safeItemUrl = item.url ? escapeHtml(item.url) : '';
    const encItemUrl = item.url ? encodeURIComponent(item.url).replace(/'/g, '%27') : '';
    const encItemFilepath = item.filepath ? encodeURIComponent(item.filepath).replace(/'/g, '%27') : '';
    const safeItemId = escapeHtml(item.id || '');
    const safeMetaTag = escapeHtml(`${item.resolution || 'MEDIA'} • ${(item.format || '').toUpperCase()}${bitrateDisplay}${durDisplay}`);

    el.innerHTML = `
      <img class="history-thumb" src="${safeThumb}" alt="" onerror="this.onerror=null;this.src='/static/thumb-placeholder.svg';">
      <div class="history-details mono">
        <div class="history-title" title="${safeItemTitle}">${safeItemTitle}</div>
        ${item.url ? `
          <div class="history-url-row" style="margin: 3px 0;">
            <a href="javascript:void(0)" onclick="redownloadFromHistory('${encItemUrl}')" style="color: #38bdf8; font-size: 11px; text-decoration: underline; word-break: break-all;" title="Klik untuk mengunduh ulang tautan ini">
              🔗 ${safeItemUrl}
            </a>
          </div>
        ` : ''}
        <div class="history-meta">
          <span class="history-meta-tag">${safeMetaTag}</span>
          <span><span class="lbl-dev">//</span><span class="lbl-normal">•</span></span>
          <span class="c-num">${escapeHtml(item.total || '')}</span>
          <span><span class="lbl-dev">//</span><span class="lbl-normal">•</span></span>
          <span>${escapeHtml(dateDisplay)}</span>
        </div>
      </div>
      <div class="history-actions mono">
        ${item.url ? `
          <button class="btn-action-small" onclick="redownloadFromHistory('${encItemUrl}')" title="Unduh ulang tautan ini">
            <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2"><polyline points="1 4 1 10 7 10"></polyline><path d="M3.51 15a9 9 0 1 0 2.13-9.36L1 10"></path></svg>
            <span class="lbl-dev">REDOWNLOAD</span>
            <span class="lbl-normal">Unduh Lagi</span>
          </button>
        ` : ''}
        ${item.filepath ? `
          <button class="btn-action-small" onclick="openFile('${encItemFilepath}')">
            <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2"><polygon points="5 3 19 12 5 21 5 3"></polygon></svg>
            <span class="lbl-dev">PLAY</span>
            <span class="lbl-normal">Putar</span>
          </button>
          <button class="btn-action-small" onclick="openFolder('${encItemFilepath}')">
            <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"></path></svg>
            <span class="lbl-dev">DIR</span>
            <span class="lbl-normal">Folder</span>
          </button>
        ` : ''}
        <button class="btn-action-icon btn-action-delete" onclick="deleteHistory('${safeItemId}')" title="Hapus dari riwayat" aria-label="Hapus">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <line x1="18" y1="6" x2="6" y2="18"></line>
            <line x1="6" y1="6" x2="18" y2="18"></line>
          </svg>
        </button>
      </div>
    `;

    historyList.appendChild(el);
  });
}

function redownloadFromHistory(encodedUrl) {
  const url = decodeURIComponent(encodedUrl);
  if (!url) return;
  window._streamTitle = '';
  window._streamCookie = '';
  window._streamUA = '';
  window._lastRemoteStreamUrl = '';
  const urlInput = document.getElementById('videoUrlInput') || document.getElementById('urlInput');
  if (urlInput) {
    urlInput.value = url;
    urlInput.dispatchEvent(new Event('input'));
    window.scrollTo({ top: 0, behavior: 'smooth' });
    if (typeof analyzeVideo === 'function') {
      analyzeVideo();
    } else if (typeof handleAnalyze === 'function') {
      handleAnalyze();
    }
  }
}

// --- Download History ---
async function loadHistory() {
  try {
    const res = await fetch('/api/history');
    const history = await res.json();
    currentHistoryData = history || [];
    renderHistory();
  } catch (err) {
    console.error('Failed to load history:', err);
  }
}

// --- Custom Studio Confirmation Dialog ---
function openConfirmModal({
  title = 'Konfirmasi Penghapusan',
  titleDev = 'confirm_action.sh',
  prompt = 'Hapus item dari riwayat unduhan?',
  subPrompt = 'Tindakan ini akan menghapus entri yang dipilih dari catatan riwayat aplikasi.',
  actionText = 'Hapus Entri',
  actionTextDev = 'CONFIRM_DELETE()',
  item = null,
  isBulk = false
}) {
  return new Promise((resolve) => {
    confirmModalResolver = resolve;

    if (confirmModalTitle) confirmModalTitle.textContent = title;
    if (confirmMainPrompt) confirmMainPrompt.textContent = prompt;
    if (confirmSubPrompt) confirmSubPrompt.textContent = subPrompt;
    if (confirmActionBtnNormal) confirmActionBtnNormal.textContent = actionText;
    if (confirmActionBtnDev) confirmActionBtnDev.textContent = actionTextDev;

    if (item) {
      // Single Item Mode
      confirmItemPreview.style.display = 'flex';
      confirmItemThumb.src = (item.thumbnail && (item.thumbnail.startsWith('http://') || item.thumbnail.startsWith('https://') || item.thumbnail.startsWith('data:')))
        ? item.thumbnail
        : DEFAULT_VIDEO_FALLBACK_THUMB;
      confirmItemThumb.onerror = () => { confirmItemThumb.src = DEFAULT_VIDEO_FALLBACK_THUMB; };
      confirmItemTitle.textContent = item.title || 'Media Video/Audio';
      
      const dur = item.duration && item.duration !== '--' ? ` • ${item.duration}` : '';
      confirmItemMeta.textContent = `${item.resolution || 'MEDIA'} • ${(item.format || '').toUpperCase()} • ${item.total || ''}${dur}`;
      confirmItemPath.textContent = item.filepath || '(Tidak ada path file tersimpan)';
      confirmItemPath.title = item.filepath || '';

      const hasFileOnDisk = Boolean(item.file_exists && item.filepath);
      if (hasFileOnDisk) {
        confirmOptionBox.style.display = 'block';
        confirmDeleteFileCheckbox.checked = true; // Checked by default so user can easily delete both
        confirmOptTitle.textContent = 'Hapus juga file fisik dari disk komputer';
        confirmOptSub.textContent = `File di "${item.filepath}" akan dihapus permanen dari penyimpanan.`;
        confirmFileMissingNotice.style.display = 'none';
      } else {
        confirmOptionBox.style.display = 'none';
        confirmDeleteFileCheckbox.checked = false;
        confirmFileMissingNotice.style.display = 'flex';
      }
    } else if (isBulk) {
      // Bulk Clear All Mode
      confirmItemPreview.style.display = 'none';
      confirmFileMissingNotice.style.display = 'none';
      confirmOptionBox.style.display = 'block';
      confirmDeleteFileCheckbox.checked = false; // Default unchecked for bulk to prevent accidental mass deletion
      confirmOptTitle.textContent = 'Hapus juga semua file fisik di folder unduhan';
      confirmOptSub.textContent = 'Semua file media dari daftar riwayat yang masih ada di disk akan ikut dihapus permanen.';
    } else {
      confirmItemPreview.style.display = 'none';
      confirmOptionBox.style.display = 'none';
      confirmFileMissingNotice.style.display = 'none';
      confirmDeleteFileCheckbox.checked = false;
    }

    confirmModal.style.display = 'flex';
  });
}

function closeConfirmModal(confirmed = false) {
  if (confirmModal) confirmModal.style.display = 'none';
  if (confirmModalResolver) {
    const deleteFile = Boolean(confirmDeleteFileCheckbox && confirmDeleteFileCheckbox.checked);
    confirmModalResolver({ confirmed, deleteFile });
    confirmModalResolver = null;
  }
}

async function deleteHistory(taskId) {
  const item = currentHistoryData.find(h => h.id === taskId);
  if (!item) return;

  const result = await openConfirmModal({
    title: 'Hapus Entri Riwayat',
    titleDev: 'delete_ledger_entry.sh',
    prompt: 'Hapus item ini dari riwayat unduhan?',
    subPrompt: 'Entri ini akan dihapus dari catatan riwayat aplikasi.',
    actionText: 'Hapus Entri',
    actionTextDev: 'CONFIRM_DELETE()',
    item: item,
    isBulk: false
  });

  if (!result || !result.confirmed) return;

  try {
    const query = result.deleteFile ? '?delete_file=true' : '';
    const res = await fetch(`/api/history/${taskId}${query}`, { method: 'DELETE' });
    const data = await res.json();
    loadHistory();
    if (data.file_deleted) {
      showToast('Entri riwayat dan file fisik di disk berhasil dihapus.', 'success');
    } else {
      showToast('Entri riwayat berhasil dihapus.', 'success');
    }
  } catch (err) {
    showToast('Gagal menghapus entri riwayat.', 'error');
  }
}

async function handleClearHistory() {
  if (!currentHistoryData || currentHistoryData.length === 0) {
    showToast('Riwayat unduhan sudah kosong.', 'info');
    return;
  }

  const result = await openConfirmModal({
    title: 'Bersihkan Semua Riwayat',
    titleDev: 'clear_all_ledger.sh',
    prompt: 'Hapus semua entri dalam ledger riwayat unduhan?',
    subPrompt: 'Pembersihan ini akan menghapus seluruh catatan riwayat unduhan di aplikasi.',
    actionText: 'Bersihkan Riwayat',
    actionTextDev: 'PURGE_ALL()',
    item: null,
    isBulk: true
  });

  if (!result || !result.confirmed) return;

  try {
    const query = result.deleteFile ? '?delete_files=true' : '';
    const res = await fetch(`/api/history${query}`, { method: 'DELETE' });
    const data = await res.json();
    loadHistory();
    if (data.deleted_files_count && data.deleted_files_count > 0) {
      showToast(`Seluruh riwayat & ${data.deleted_files_count} file fisik berhasil dibersihkan.`, 'success');
    } else {
      showToast('Seluruh entri riwayat berhasil dibersihkan.', 'success');
    }
  } catch (err) {
    showToast('Gagal membersihkan riwayat.', 'error');
  }
}

// --- File & Folder Operations ---
async function openFolder(path = null) {
  try {
    const payload = path ? { filepath: decodeURIComponent(path), directory: decodeURIComponent(path) } : {};
    const res = await fetch('/api/open-folder', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });
    if (!res.ok) {
      const data = await res.json();
      throw new Error(data.detail || 'Gagal membuka folder.');
    }
  } catch (err) {
    showToast(err.message, 'error');
  }
}

async function openFile(encodedPath) {
  try {
    const filepath = decodeURIComponent(encodedPath);
    const res = await fetch('/api/open-file', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ filepath })
    });
    if (!res.ok) {
      const data = await res.json();
      throw new Error(data.detail || 'Gagal memutar file.');
    }
  } catch (err) {
    showToast(err.message, 'error');
  }
}

// --- Settings & YouTube Auth Cookies ---
async function loadSettings() {
  try {
    const res = await fetch('/api/settings');
    const settings = await res.json();
    if (settings.download_dir) {
      downloadDirInput.value = settings.download_dir;
    }
    if (settings.default_format) {
      defaultFormatSelect.value = settings.default_format;
    }
    if (cookieSourceSelect && settings.cookie_source) {
      cookieSourceSelect.value = settings.cookie_source;
      if (browserSelectRow) {
        browserSelectRow.style.display = (settings.cookie_source === 'browser') ? 'block' : 'none';
      }
    }
    if (cookieBrowserSelect && settings.cookie_browser) {
      cookieBrowserSelect.value = settings.cookie_browser;
    }
    if (settings.theme) {
      applyTheme(settings.theme, false);
    }
    if (maxConcurrentSelect && settings.max_concurrent_downloads !== undefined) {
      maxConcurrentSelect.value = String(settings.max_concurrent_downloads);
    }
    if (speedLimitSelect && settings.download_speed_limit !== undefined) {
      speedLimitSelect.value = String(settings.download_speed_limit);
    }
    const minFreeDiskInput = document.getElementById('minFreeDiskInput');
    if (minFreeDiskInput && settings.min_free_disk_mb !== undefined) {
      minFreeDiskInput.value = String(settings.min_free_disk_mb);
      highlightDiskPresetButtons(settings.min_free_disk_mb);
    }
    const diskFreeBadge = document.getElementById('currentDiskFreeBadge');
    if (diskFreeBadge && settings.download_dir_free_formatted) {
      diskFreeBadge.textContent = `Tersedia: ${settings.download_dir_free_formatted}`;
    }
    if (window.i18n) {
      const storedLang = localStorage.getItem('studio_download_lang');
      const activeLang = storedLang || settings.language || 'id';
      window.i18n.applyLanguage(activeLang);
      if (settings.language !== activeLang) {
        fetch('/api/settings', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ language: activeLang })
        }).catch(() => {});
      }
    }
    loadCookieStatus();
  } catch (err) {
    console.error('Failed to load settings:', err);
  }
}

function switchSettingsTab(tabName) {
  const tabs = document.querySelectorAll('.settings-nav-tab');
  const contents = document.querySelectorAll('.settings-tab-content');

  tabs.forEach(t => {
    t.classList.toggle('active', t.getAttribute('data-tab') === tabName);
  });

  const tabIdMap = {
    downloads: 'tabContentDownloads',
    auth: 'tabContentAuth',
    appearance: 'tabContentAppearance',
    extension: 'tabContentExtension'
  };

  contents.forEach(c => {
    const isTarget = c.id === tabIdMap[tabName];
    c.style.display = isTarget ? 'flex' : 'none';
  });
}

function openSettings(defaultTab = 'downloads') {
  loadSettings();
  loadCookieStatus();
  loadExtensionInfo();
  switchSettingsTab(defaultTab);
  settingsModal.style.display = 'flex';
}

function closeSettings() {
  settingsModal.style.display = 'none';
}

async function loadCookieStatus() {
  try {
    const res = await fetch('/api/cookies/status');
    if (!res.ok) return;
    const data = await res.json();
    if (cookieStatusTag) {
      if (data.has_cookie_file) {
        const sizeKb = (data.cookie_file_size / 1024).toFixed(1);
        cookieStatusTag.textContent = `[ACTIVE: cookies.txt (${sizeKb} KB)]`;
        cookieStatusTag.style.color = 'var(--syntax-string)';
        cookieStatusTag.style.borderColor = 'rgba(74, 222, 128, 0.4)';
      } else if (data.cookie_source === 'browser') {
        cookieStatusTag.textContent = `[BROWSER: ${data.cookie_browser.toUpperCase()}]`;
        cookieStatusTag.style.color = 'var(--syntax-func)';
        cookieStatusTag.style.borderColor = 'rgba(96, 165, 250, 0.4)';
      } else {
        cookieStatusTag.textContent = '[STATUS: UNLINKED / BOT DETECTABLE]';
        cookieStatusTag.style.color = 'var(--accent-danger)';
        cookieStatusTag.style.borderColor = 'rgba(244, 63, 94, 0.4)';
      }
    }
  } catch (err) {
    console.error('Failed to load cookie status:', err);
  }
}

async function handleSaveCookiePaste() {
  if (!cookiePasteInput) return;
  const content = cookiePasteInput.value.trim();
  if (!content) {
    showToast('Tempel isi cookies.txt terlebih dahulu ke dalam kolom teks.', 'error');
    return;
  }

  try {
    const res = await fetch('/api/cookies/paste', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ content })
    });

    const data = await res.json();
    if (res.ok) {
      showToast('File cookies.txt berhasil disimpan! YouTube Bot Check berhasil diatasi.', 'success');
      cookiePasteInput.value = '';
      if (cookieSourceSelect) {
        cookieSourceSelect.value = 'auto';
        if (browserSelectRow) browserSelectRow.style.display = 'none';
      }
      loadCookieStatus();
    } else {
      showToast(data.detail || 'Gagal menyimpan cookies.', 'error');
    }
  } catch (err) {
    showToast(err.message, 'error');
  }
}

async function handleDeleteCookies() {
  try {
    const res = await fetch('/api/cookies', { method: 'DELETE' });
    if (res.ok) {
      showToast('Cookies berhasil dihapus dari sistem.', 'info');
      if (cookieSourceSelect) {
        cookieSourceSelect.value = 'none';
        if (browserSelectRow) browserSelectRow.style.display = 'none';
      }
      loadCookieStatus();
    } else {
      showToast('Gagal menghapus cookies.', 'error');
    }
  } catch (err) {
    showToast(err.message, 'error');
  }
}

async function handleSaveSettings() {
  const dir = downloadDirInput.value.trim();
  const fmt = defaultFormatSelect.value;
  const cookieSource = cookieSourceSelect ? cookieSourceSelect.value : 'auto';
  const cookieBrowser = cookieBrowserSelect ? cookieBrowserSelect.value : 'chrome';
  const theme = themeSelect ? themeSelect.value : 'zinc';
  const languageSelect = document.getElementById('languageSelect');
  const selectedLang = languageSelect ? languageSelect.value : (window.i18n ? window.i18n.getLanguage() : 'id');
  const maxConcurrent = maxConcurrentSelect ? parseInt(maxConcurrentSelect.value, 10) : 2;
  const speedLimit = speedLimitSelect ? parseInt(speedLimitSelect.value, 10) : 0;
  const minFreeDiskInput = document.getElementById('minFreeDiskInput');
  const parsedMinDisk = minFreeDiskInput ? parseInt(minFreeDiskInput.value, 10) : 300;
  const minFreeDiskMb = Number.isFinite(parsedMinDisk) && parsedMinDisk >= 0 ? Math.min(parsedMinDisk, 1048576) : 300;

  try {
    const res = await fetch('/api/settings', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        download_dir: dir,
        default_format: fmt,
        cookie_source: cookieSource,
        cookie_browser: cookieBrowser,
        theme: theme,
        language: selectedLang,
        max_concurrent_downloads: maxConcurrent,
        download_speed_limit: speedLimit,
        min_free_disk_mb: minFreeDiskMb
      })
    });

    if (res.ok) {
      applyTheme(theme, false);
      if (window.i18n) {
        window.i18n.setLanguage(selectedLang);
      }
      showToast(window.i18n ? window.i18n.t('toast_settings_saved', 'Konfigurasi engine berhasil disimpan.') : 'Konfigurasi engine berhasil disimpan.', 'success');
      closeSettings();
    } else {
      showToast('Gagal menyimpan pengaturan.', 'error');
    }
  } catch (err) {
    showToast(err.message, 'error');
  }
}

// --- Theme Controller ---
function applyTheme(themeName, showToastFeedback = false) {
  let t = themeName || 'modern-yellow';
  if (t === 'cyber-yellow') t = 'modern-yellow';
  if (t === 'zinc') t = 'developer-zinc';

  document.documentElement.setAttribute('data-theme', t);
  if (document.body) {
    document.body.setAttribute('data-theme', t);
  }
  localStorage.setItem('studio_download_theme', t);
  if (themeSelect && themeSelect.value !== t) {
    themeSelect.value = t;
  }
  if (showToastFeedback) {
    const label = (t === 'modern-yellow') ? 'Studio Modern (Kuning)' : 'Developer Dark Zinc (Terminal)';
    showToast(`Tema aktif: ${label}`, 'info');
  }
}

// --- Toast Utility ---
function showToast(message, type = 'info') {
  const container = document.getElementById('toastContainer');
  const toast = document.createElement('div');
  toast.className = `toast ${type} mono`;
  toast.textContent = message;

  container.appendChild(toast);

  setTimeout(() => {
    toast.style.opacity = '0';
    toast.style.transform = 'translateY(10px)';
    toast.style.transition = 'all 0.3s ease';
    setTimeout(() => toast.remove(), 300);
  }, 4000);
}

function highlightDiskPresetButtons(val) {
  const target = String(val ?? '');
  document.querySelectorAll('.disk-preset-btn').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.mb === target);
  });
}

// --- Extension Settings Actions ---
async function loadExtensionInfo() {
  try {
    const res = await fetch('/api/extension/info');
    if (!res.ok) return;
    const data = await res.json();
    const input = document.getElementById('extensionDirPathInput');
    const snippet = document.getElementById('extPathSnippet');
    if (input && data.path) input.value = data.path;
    if (snippet && data.path) snippet.textContent = data.path;
  } catch (e) {
    console.warn('Failed to load extension info:', e);
  }
}

async function handleOpenExtensionFolder() {
  try {
    const res = await fetch('/api/extension/open', { method: 'POST' });
    if (res.ok) {
      showToast('📂 Membuka folder ekstensi di Windows Explorer...', 'info');
    } else {
      showToast('Folder ekstensi tidak ditemukan di disk.', 'error');
    }
  } catch (e) {
    showToast('Gagal membuka folder: ' + e.message, 'error');
  }
}

function handleCopyExtensionPath() {
  const input = document.getElementById('extensionDirPathInput');
  const path = input && input.value ? input.value.trim() : '';
  if (!path) {
    showToast('Path folder ekstensi belum terdeteksi.', 'error');
    return;
  }
  if (navigator.clipboard) {
    navigator.clipboard.writeText(path).then(() => {
      showToast('📋 Path folder ekstensi disalin ke clipboard!', 'success');
    }).catch(() => {
      showToast('Gagal menyalin path ke clipboard.', 'error');
    });
  }
}

function handleCopyBrowserExtUrl() {
  if (navigator.clipboard) {
    navigator.clipboard.writeText('chrome://extensions').then(() => {
      showToast('📋 Alamat "chrome://extensions" disalin! Buka tab baru di browser dan tempel.', 'info');
    });
  }
}

function escapeHtml(str) {
  if (!str) return '';
  return String(str)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#039;');
}

// --- GitHub Releases Auto-Check & 1-Click Installer ---
let updatePollTimer = null;

async function checkForUpdates(isManual = false) {
  const modal = document.getElementById('updateModal');
  const loading = document.getElementById('updateLoadingState');
  const result = document.getElementById('updateResultState');

  if (isManual && modal && loading && result) {
    modal.style.display = 'flex';
    loading.style.display = 'block';
    result.style.display = 'none';
  }

  try {
    const res = await fetch('/api/app/check_update');
    if (!res.ok) {
      if (isManual) {
        closeUpdateModal();
        showToast('Gagal memeriksa pembaruan dari GitHub.', 'error');
      }
      return;
    }
    const data = await res.json();
    window._latestUpdateInfo = data;

    // Highlight footer button & show top banner when a newer GitHub release is available
    const updateDot = document.getElementById('updateAvailableDot');
    const checkBtnLabel = document.getElementById('checkUpdateBtnLabel');
    const banner = document.getElementById('announcementBanner');
    const textEl = document.getElementById('announcementText');
    const bannerActionBtn = document.getElementById('bannerInstallUpdateBtn');

    if (data.has_update) {
      if (updateDot) updateDot.style.display = 'inline-block';
      if (checkBtnLabel) checkBtnLabel.textContent = `Update v${data.latest_version}`;
      if (banner && textEl) {
        const dismissedVer = localStorage.getItem('dismissed_update_version');
        if (dismissedVer !== data.latest_version) {
          textEl.textContent = `Pembaruan tersedia di GitHub: Studio Download v${data.latest_version} (terpasang v${data.current_version})`;
          if (bannerActionBtn) bannerActionBtn.style.display = 'inline-flex';
          banner.style.display = 'block';
        }
      }
    } else {
      if (updateDot) updateDot.style.display = 'none';
      if (banner) banner.style.display = 'none';
    }

    if (isManual) {
      displayUpdateModal(data);
    }
  } catch (err) {
    console.warn('GitHub update check failed:', err);
    if (isManual) {
      closeUpdateModal();
      showToast('Tidak dapat terhubung ke GitHub Releases saat ini.', 'error');
    }
  }
}

function displayUpdateModal(data) {
  const modal = document.getElementById('updateModal');
  const loading = document.getElementById('updateLoadingState');
  const result = document.getElementById('updateResultState');
  if (!modal || !loading || !result) return;

  modal.style.display = 'flex';
  loading.style.display = 'none';
  result.style.display = 'block';

  const title = document.getElementById('updateStatusTitle');
  const compare = document.getElementById('updateVersionCompare');
  const assetMeta = document.getElementById('updateAssetMeta');
  const notesContainer = document.getElementById('updateNotesContainer');
  const notesContent = document.getElementById('updateNotesContent');
  const icon = document.getElementById('updateStatusIcon');
  const downloadBtn = document.getElementById('downloadUpdateBtn');
  const installBtn = document.getElementById('installUpdateBtn');
  const installBtnLabel = document.getElementById('installUpdateBtnLabel');
  const progressBox = document.getElementById('updateInstallProgressBox');

  if (progressBox) progressBox.style.display = 'none';
  if (installBtn) installBtn.disabled = false;

  const t = (k, def) => window.i18n ? window.i18n.t(k, def) : def;

  if (data.error) {
    if (icon) {
      icon.textContent = '⚠';
      icon.style.background = 'rgba(244, 63, 94, 0.15)';
      icon.style.border = '1px solid rgba(244, 63, 94, 0.35)';
    }
    if (title) title.textContent = 'Gagal Memeriksa GitHub';
    if (compare) compare.textContent = `Studio Download v${data.current_version}`;
    if (assetMeta) assetMeta.style.display = 'none';
    if (notesContainer) notesContainer.style.display = 'block';
    if (notesContent) notesContent.textContent = data.error;
    if (downloadBtn) {
      downloadBtn.href = data.release_url || 'https://github.com/EmFaisal-code/Studio-Download/releases';
      downloadBtn.style.display = 'inline-flex';
    }
    if (installBtn) installBtn.style.display = 'none';
    return;
  }

  if (data.has_update) {
    if (icon) {
      icon.textContent = '⚡';
      icon.style.background = 'rgba(251, 191, 36, 0.15)';
      icon.style.border = '1px solid rgba(251, 191, 36, 0.3)';
    }
    if (title) title.textContent = t('update_available_title', 'Pembaruan Tersedia!');
    if (compare) compare.textContent = `v${data.current_version}  →  v${data.latest_version}`;
    if (assetMeta) {
      const pubDate = data.published_at ? new Date(data.published_at).toLocaleDateString() : '';
      const metaParts = [];
      if (data.installer_name) metaParts.push(data.installer_name);
      if (data.installer_size_formatted) metaParts.push(data.installer_size_formatted);
      if (pubDate) metaParts.push(pubDate);
      if (metaParts.length > 0) {
        assetMeta.textContent = metaParts.join(' • ');
        assetMeta.style.display = 'block';
      } else {
        assetMeta.style.display = 'none';
      }
    }

    if (notesContent) {
      notesContent.textContent = data.update_message || t('update_default_notes', 'Peningkatan performa, perbaikan bug, & fitur terbaru tersedia di GitHub Releases.');
    }
    if (notesContainer) notesContainer.style.display = 'block';

    if (downloadBtn) {
      downloadBtn.href = data.release_url || data.download_url || 'https://github.com/EmFaisal-code/Studio-Download/releases';
      downloadBtn.style.display = 'inline-flex';
    }
    if (installBtn) {
      if (data.installer_url) {
        installBtn.style.display = 'inline-flex';
        if (installBtnLabel) {
          installBtnLabel.textContent = data.installer_size_formatted
            ? `Unduh & Install (${data.installer_size_formatted})`
            : t('update_install_btn', 'Unduh & Install');
        }
      } else {
        installBtn.style.display = 'none';
      }
    }
  } else {
    if (icon) {
      icon.textContent = '✓';
      icon.style.background = 'rgba(52, 211, 153, 0.15)';
      icon.style.border = '1px solid rgba(52, 211, 153, 0.3)';
    }
    if (title) title.textContent = t('update_latest_title', 'Aplikasi Sudah Versi Terbaru');
    if (compare) compare.textContent = `Studio Download v${data.current_version}`;
    if (assetMeta) assetMeta.style.display = 'none';
    if (notesContainer) {
      notesContainer.style.display = 'block';
      if (notesContent) {
        notesContent.textContent = data.update_message || t('update_latest_desc', 'Anda menggunakan versi paling mutakhir dari Studio Download di GitHub.');
      }
    }
    if (downloadBtn) {
      downloadBtn.href = data.release_url || 'https://github.com/EmFaisal-code/Studio-Download/releases';
      downloadBtn.style.display = 'inline-flex';
    }
    if (installBtn) installBtn.style.display = 'none';
  }
}

async function handleInstallUpdate() {
  const info = window._latestUpdateInfo;
  if (!info || !info.installer_url) {
    showToast('File installer Windows tidak ditemukan pada rilis GitHub ini.', 'error');
    return;
  }

  const installBtn = document.getElementById('installUpdateBtn');
  const progressBox = document.getElementById('updateInstallProgressBox');
  if (installBtn) installBtn.disabled = true;
  if (progressBox) progressBox.style.display = 'block';

  try {
    const res = await fetch('/api/app/install_update', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        installer_url: info.installer_url,
        installer_name: info.installer_name || ''
      })
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      throw new Error(data.detail || 'Gagal memulai unduhan pembaruan.');
    }
    renderAppUpdateProgress(data);

    // Lightweight fallback poll in case WebSocket reconnects during update
    if (updatePollTimer) clearInterval(updatePollTimer);
    updatePollTimer = setInterval(async () => {
      try {
        const sr = await fetch('/api/app/update_status');
        if (!sr.ok) return;
        const st = await sr.json();
        renderAppUpdateProgress(st);
        if (st.status === 'launching' || st.status === 'error' || st.status === 'idle') {
          clearInterval(updatePollTimer);
          updatePollTimer = null;
        }
      } catch (e) {}
    }, 800);
  } catch (err) {
    if (installBtn) installBtn.disabled = false;
    showToast(err.message || 'Gagal memulai instalasi pembaruan.', 'error');
  }
}

function renderAppUpdateProgress(st) {
  const progressBox = document.getElementById('updateInstallProgressBox');
  const msgEl = document.getElementById('updateProgressMsg');
  const pctEl = document.getElementById('updateProgressPct');
  const fillEl = document.getElementById('updateProgressFill');
  const sizeEl = document.getElementById('updateProgressSize');
  const spdEl = document.getElementById('updateProgressSpeed');
  const installBtn = document.getElementById('installUpdateBtn');

  if (!st || st.status === 'idle') return;
  if (progressBox) progressBox.style.display = 'block';

  const pct = Math.max(0, Math.min(100, Number(st.progress) || 0));
  if (fillEl) fillEl.style.width = `${pct}%`;
  if (pctEl) pctEl.textContent = `${pct.toFixed(1)}%`;
  if (sizeEl) sizeEl.textContent = `${st.downloaded || '0 MB'} / ${st.total || '--'}`;
  if (spdEl) spdEl.textContent = st.speed || '';

  if (st.status === 'error') {
    if (msgEl) msgEl.textContent = st.error || st.message || 'Gagal mengunduh pembaruan.';
    if (fillEl) fillEl.style.background = 'var(--accent-danger)';
    if (installBtn) installBtn.disabled = false;
    showToast(st.error || 'Gagal mengunduh pembaruan.', 'error');
  } else if (st.status === 'launching') {
    if (msgEl) msgEl.textContent = st.message || 'Membuka installer Windows...';
    if (fillEl) fillEl.style.background = 'var(--syntax-string)';
    showToast('Installer dibuka! Aplikasi akan menutup otomatis untuk melanjutkan instalasi.', 'success');
  } else {
    if (msgEl) msgEl.textContent = st.message || 'Mengunduh installer dari GitHub...';
    if (fillEl) fillEl.style.background = 'var(--accent-contrast)';
  }
}

function closeUpdateModal() {
  const modal = document.getElementById('updateModal');
  if (modal) modal.style.display = 'none';
  if (updatePollTimer) {
    clearInterval(updatePollTimer);
    updatePollTimer = null;
  }
}

function closeAnnouncementBanner() {
  const banner = document.getElementById('announcementBanner');
  if (banner) {
    banner.style.display = 'none';
    if (window._latestUpdateInfo && window._latestUpdateInfo.latest_version) {
      localStorage.setItem('dismissed_update_version', window._latestUpdateInfo.latest_version);
    }
  }
}
