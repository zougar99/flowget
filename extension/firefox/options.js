// FlowGet Chrome Extension Options Page
// Handles all settings for FlowGet-style automatic download capture

const STORAGE_KEYS = {
  autoCaptureEnabled: 'flowget_auto_capture_enabled',
  fileTypes: 'flowget_file_types',
  excludedSites: 'flowget_excluded_sites',
  showNotifications: 'flowget_show_notifications',
  captureMedia: 'flowget_capture_media',
  menuDownload: 'flowget_menu_download',
  menuSniff: 'flowget_menu_sniff',
  menuOpen: 'flowget_menu_open',
  videoButton: 'flowget_video_button',
  askBeforeDownload: 'flowget_ask_before_download',
  altClick: 'flowget_alt_click',
  panel: 'flowget_panel',
  notifyComplete: 'flowget_notify_complete',
  panelMaxLinks: 'flowget_panel_max_links',
  minImageKb: 'flowget_min_image_kb',
  imageExts: 'flowget_image_exts',
  preferWebsocket: 'flowget_prefer_websocket',
  captureDelayMs: 'flowget_capture_delay_ms',
  sendReferrer: 'flowget_send_referrer',
  captureLocal: 'flowget_capture_local'
};

const FlowGet_DEFAULTS = {
  autoCaptureEnabled: true,
  fileTypes: (
    "3gp avi flv mkv mov mp4 m4v mpeg mpg mpe wmv webm ogv ts mts m2ts vob asf rm rmvb " +
    "mp3 m4a aac ogg oga wav flac wma ape opus zip rar 7z tar gz gzip bz2 xz iso cab " +
    "arj lzh ace sit sitx sea z zst exe msi msu apk app dmg pkg pdf doc docx ppt pptx " +
    "xls xlsx odt ods img vhd vmdk bin dat torrent magnet"
  ).split(/\s+/),
  excludedSites: [
    "*.update.microsoft.com",
    "*.download.windowsupdate.com",
    "*.windowsupdate.com",
    "*.microsoft.com",
    "*.voice2page.com"
  ],
  showNotifications: true,
  captureMedia: true,
  menuDownload: true,
  menuSniff: true,
  menuOpen: true,
  videoButton: true,
  askBeforeDownload: true,
  altClick: true,
  panel: true,
  notifyComplete: true,
  panelMaxLinks: 50,
  minImageKb: 100,
  imageExts: 'jpg jpeg png gif webp bmp svg avif tif tiff ico',
  preferWebsocket: true,
  captureDelayMs: 700,
  sendReferrer: true,
  captureLocal: false
};

function loadSettings() {
  return new Promise((resolve) => {
    chrome.storage.sync.get(Object.values(STORAGE_KEYS), (items) => {
      const settings = {};
      for (const [key, storageKey] of Object.entries(STORAGE_KEYS)) {
        const value = items[storageKey];
        settings[key] = value ?? FlowGet_DEFAULTS[key];
      }
      resolve(settings);
    });
  });
}

/// The settings live in the desktop app. They are read from there and every
/// change is written back to it.
function loadSettingsFromApp() {
  return new Promise((resolve) => {
    chrome.runtime.sendMessage({ action: "getSettings" }, (response) => {
      if (chrome.runtime.lastError || !response || !response.success) {
        resolve({ settings: null, running: false });
        return;
      }
      resolve({ settings: response.settings, running: !!response.running });
    });
  });
}

function saveSettingsToApp(settings) {
  return new Promise((resolve) => {
    chrome.runtime.sendMessage({ action: "saveSettings", settings }, (response) => {
      if (chrome.runtime.lastError) {
        resolve({ success: false, error: "The extension lost the connection." });
        return;
      }
      resolve(response || { success: false, error: "No answer." });
    });
  });
}

function saveSettings(settings) {
  const items = {};
  for (const [key, storageKey] of Object.entries(STORAGE_KEYS)) {
    if (key === 'fileTypes' || key === 'excludedSites') {
      items[storageKey] = Array.isArray(settings[key]) ? settings[key] : settings[key].split(/\s+/).filter(Boolean);
    } else {
      items[storageKey] = settings[key];
    }
  }
  return new Promise((resolve) => {
    chrome.storage.sync.set(items, () => {
      // The app owns the settings: they are written there too.
      saveSettingsToApp(settings).then((result) => {
        if (!result.success && result.error) {
          showAppNotice(result.error);
        }
        resolve(result);
      });
    });
  });
}

/// A short line under the title that tells the user where the settings live.
function showAppNotice(text, isError) {
  const notice = document.getElementById('appNotice');
  if (!notice) return;
  notice.textContent = text;
  notice.style.color = isError ? '#c03a2e' : '#6b7788';
  notice.style.display = text ? 'block' : 'none';
}

function createCheckbox(settingKey, elementId) {
  const checkbox = document.getElementById(elementId);
  if (!checkbox) return;

  const updateVisual = (checked) => {
    checkbox.checked = checked;
    // Also update any associated label
    const label = document.querySelector(`label[for="${elementId}"]`);
    if (label) label.classList.toggle('active', checked);
  };

  checkbox.addEventListener('change', async () => {
    const settings = await loadSettings();
    settings[settingKey] = checkbox.checked;
    await saveSettings(settings);
    updateVisual(checkbox.checked);
  });

  return { element: checkbox, updateVisual };
}

function createTextarea(settingKey, elementId, splitChar = /\s+/) {
  const textarea = document.getElementById(elementId);
  if (!textarea) return;

  const updateVisual = (value) => {
    if (Array.isArray(value)) {
      textarea.value = value.join('\n');
    } else {
      textarea.value = value;
    }
  };

  textarea.addEventListener('blur', async () => {
    const settings = await loadSettings();
    settings[settingKey] = textarea.value
      .split(settingKey === 'fileTypes' ? /\s+/ : '\n')
      .map(s => s.trim())
      .filter(Boolean);
    await saveSettings(settings);
    updateVisual(settings[settingKey]);
  });

  return { element: textarea, updateVisual };
}

function createNumber(settingKey, elementId) {
  const input = document.getElementById(elementId);
  if (!input) return;
  input.addEventListener('change', async () => {
    const settings = await loadSettings();
    const value = Number(input.value);
    settings[settingKey] = Number.isFinite(value) ? value : FlowGet_DEFAULTS[settingKey];
    input.value = settings[settingKey];
    await saveSettings(settings);
  });
  return {
    element: input,
    updateVisual: (value) => { input.value = value ?? FlowGet_DEFAULTS[settingKey]; }
  };
}

function createText(settingKey, elementId) {
  const input = document.getElementById(elementId);
  if (!input) return;
  input.addEventListener('change', async () => {
    const settings = await loadSettings();
    settings[settingKey] = input.value;
    await saveSettings(settings);
  });
  return {
    element: input,
    updateVisual: (value) => { input.value = value ?? FlowGet_DEFAULTS[settingKey]; }
  };
}

async function initializeUI() {
  showVersion();

  // The settings are read from the desktop app.
  const fromApp = await loadSettingsFromApp();
  const settings = fromApp.settings || (await loadSettings());
  if (fromApp.settings) {
    showAppNotice(
      'These settings are the ones of the FlowGet app (toolbar: Browser).',
      false
    );
  } else {
    showAppNotice(
      'The FlowGet app is not running — the last known settings are shown. ' +
        'Start the app to change them.',
      true
    );
  }

  // Checkboxes
  const checkboxes = {
    autoCaptureEnabled: createCheckbox('autoCaptureEnabled', 'autoCaptureEnabled'),
    showNotifications: createCheckbox('showNotifications', 'showNotifications'),
    captureMedia: createCheckbox('captureMedia', 'captureMedia'),
    menuDownload: createCheckbox('menuDownload', 'menuDownload'),
    menuSniff: createCheckbox('menuSniff', 'menuSniff'),
    menuOpen: createCheckbox('menuOpen', 'menuOpen'),
    videoButton: createCheckbox('videoButton', 'videoButton'),
    askBeforeDownload: createCheckbox('askBeforeDownload', 'askBeforeDownload'),
    altClick: createCheckbox('altClick', 'altClick'),
    panel: createCheckbox('panel', 'panel'),
    notifyComplete: createCheckbox('notifyComplete', 'notifyComplete'),
    sendReferrer: createCheckbox('sendReferrer', 'sendReferrer'),
    captureLocal: createCheckbox('captureLocal', 'captureLocal'),
    preferWebsocket: createCheckbox('preferWebsocket', 'preferWebsocket')
  };

  // Textareas
  const textareas = {
    fileTypes: createTextarea('fileTypes', 'fileTypes', /\s+/),
    excludedSites: createTextarea('excludedSites', 'excludedSites', '\n')
  };

  // Numbers and free text
  const numbers = {
    panelMaxLinks: createNumber('panelMaxLinks', 'panelMaxLinks'),
    minImageKb: createNumber('minImageKb', 'minImageKb'),
    captureDelayMs: createNumber('captureDelayMs', 'captureDelayMs')
  };
  const texts = {
    imageExts: createText('imageExts', 'imageExts')
  };

  // Set initial visual state
  for (const [key, ctrl] of Object.entries(checkboxes)) {
    if (ctrl) ctrl.updateVisual(settings[key]);
  }
  for (const [key, ctrl] of Object.entries(textareas)) {
    if (ctrl) ctrl.updateVisual(settings[key]);
  }
  for (const [key, ctrl] of Object.entries(numbers)) {
    if (ctrl) ctrl.updateVisual(settings[key]);
  }
  for (const [key, ctrl] of Object.entries(texts)) {
    if (ctrl) ctrl.updateVisual(settings[key]);
  }

  // Reset button
  document.getElementById('resetSettings').addEventListener('click', async () => {
    if (confirm('Reset all settings to the defaults?')) {
      await saveSettings(FlowGet_DEFAULTS);
      const newSettings = await loadSettings();
      for (const [key, ctrl] of Object.entries(checkboxes)) {
        if (ctrl) ctrl.updateVisual(newSettings[key]);
      }
      for (const [key, ctrl] of Object.entries(textareas)) {
        if (ctrl) ctrl.updateVisual(newSettings[key]);
      }
      for (const [key, ctrl] of Object.entries(numbers)) {
        if (ctrl) ctrl.updateVisual(newSettings[key]);
      }
      for (const [key, ctrl] of Object.entries(texts)) {
        if (ctrl) ctrl.updateVisual(newSettings[key]);
      }
    }
  });

  // Test connection button
  document.getElementById('testConnection').addEventListener('click', async () => {
    const btn = document.getElementById('testConnection');
    const resultEl = document.getElementById('testResult');
    btn.disabled = true;
    btn.textContent = 'Testing...';

    try {
      // Send message to background to test
      const response = await chrome.runtime.sendMessage({ action: 'testConnection' });
      if (response.success) {
        resultEl.textContent = '✓ Connected! App responded: ' + JSON.stringify(response.data);
        resultEl.style.color = '#2c8b5a';
      } else {
        resultEl.textContent = '✗ Failed: ' + (response.error || 'Unknown error');
        resultEl.style.color = '#c03a2e';
      }
    } catch (error) {
      resultEl.textContent = '✗ Error: ' + error.message;
      resultEl.style.color = '#c03a2e';
    } finally {
      btn.disabled = false;
      btn.textContent = 'Test';
    }
  });

  // View logs link
  document.getElementById('viewLogs').addEventListener('click', (e) => {
    e.preventDefault();
    alert(
      'Two logs are useful:\n\n' +
      '1. The browser side: chrome://extensions -> FlowGet -> "service worker" -> Inspect (the Console tab).\n' +
      '2. The app side: %APPDATA%\\FlowGet\\browser.log\n   (every command the browser sent, with the answer).\n\n' +
      'The extension shows a "!" on its icon when the desktop app cannot be reached.'
    );
  });
}

function showVersion() {
  const version = document.getElementById('version');
  if (version && chrome.runtime && chrome.runtime.getManifest) {
    version.textContent = 'v' + chrome.runtime.getManifest().version;
  }
}

// Listen for storage changes from other pages
chrome.storage.onChanged.addListener((changes, area) => {
  if (area === 'sync') {
    for (const [storageKey, change] of Object.entries(changes)) {
      const keyMap = {
        'flowget_auto_capture_enabled': 'autoCaptureEnabled',
        'flowget_show_notifications': 'showNotifications',
        'flowget_capture_media': 'captureMedia',
        'flowget_menu_download': 'menuDownload',
        'flowget_menu_sniff': 'menuSniff',
        'flowget_menu_open': 'menuOpen',
        'flowget_video_button': 'videoButton',
        'flowget_ask_before_download': 'askBeforeDownload',
        'flowget_file_types': 'fileTypes',
        'flowget_excluded_sites': 'excludedSites',
        'flowget_alt_click': 'altClick',
        'flowget_panel': 'panel',
        'flowget_notify_complete': 'notifyComplete',
        'flowget_panel_max_links': 'panelMaxLinks',
        'flowget_min_image_kb': 'minImageKb',
        'flowget_image_exts': 'imageExts',
        'flowget_prefer_websocket': 'preferWebsocket',
        'flowget_capture_delay_ms': 'captureDelayMs',
        'flowget_send_referrer': 'sendReferrer',
        'flowget_capture_local': 'captureLocal'
      };
      const setting = keyMap[storageKey];
      if (setting) {
        const checkbox = document.getElementById(setting);
        if (checkbox) checkbox.checked = change.newValue;
        const textarea = document.getElementById(setting);
        if (textarea) {
          if (Array.isArray(change.newValue)) {
            textarea.value = change.newValue.join('\n');
          }
        }
      }
    }
  }
});

initializeUI();