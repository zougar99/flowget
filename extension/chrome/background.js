// FlowGet browser extension — background service worker (MV3) / background
// script (MV2).
//
// The method is the one of the browser integration module: the extension
// does not download anything itself, it catches the links and hands them over
// to the desktop app.
//
//   * every request of the browser is watched (webRequest),
//   * the links the user clicks are reported by the content script (this also
//     wakes the service worker up when it sleeps),
//   * the media elements of the page are reported by the content script,
//   * the app is reached over a local WebSocket (like FlowGet on 127.0.0.1) and
//     over native messaging as a fallback.

const HOST = "com.flowget.host";
const APP_PORT = 1002;

// The settings live in the desktop app. The extension asks the app for them
// and keeps a copy, so it also works while the app is closed.
const STORAGE_KEYS = {
  autoCaptureEnabled: "flowget_auto_capture_enabled",
  fileTypes: "flowget_file_types",
  excludedSites: "flowget_excluded_sites",
  showNotifications: "flowget_show_notifications",
  captureMedia: "flowget_capture_media",
  menuDownload: "flowget_menu_download",
  menuSniff: "flowget_menu_sniff",
  menuOpen: "flowget_menu_open",
  videoButton: "flowget_video_button",
  askBeforeDownload: "flowget_ask_before_download",
  altClick: "flowget_alt_click",
  panel: "flowget_panel",
  notifyComplete: "flowget_notify_complete",
  panelMaxLinks: "flowget_panel_max_links",
  minImageKb: "flowget_min_image_kb",
  imageExts: "flowget_image_exts",
  preferWebsocket: "flowget_prefer_websocket",
  captureDelayMs: "flowget_capture_delay_ms",
  sendReferrer: "flowget_send_referrer",
  captureLocal: "flowget_capture_local"
};

// Default file types to auto-capture. The app owns the settings; this list is
// only the fallback for when the app is not running.
const DEFAULT_FILE_TYPES = (
  "3gp avi flv mkv mov mp4 m4v mpeg mpg mpe wmv webm ogv ts mts m2ts vob asf rm rmvb " +
  "mp3 m4a aac ogg oga wav flac wma ape opus zip rar 7z tar gz gzip bz2 xz iso cab " +
  "arj lzh ace sit sitx sea z zst exe msi msu apk app dmg pkg pdf doc docx ppt pptx " +
  "xls xlsx odt ods img vhd vmdk bin dat torrent magnet"
).split(/\s+/);

// Default excluded sites (matching FlowGet)
const DEFAULT_EXCLUDED_SITES = [
  "*.update.microsoft.com",
  "*.download.windowsupdate.com",
  "*.windowsupdate.com",
  "*.microsoft.com",
  "*.voice2page.com"
];

const DEFAULT_SETTINGS = {
  autoCaptureEnabled: true,
  fileTypes: DEFAULT_FILE_TYPES,
  excludedSites: DEFAULT_EXCLUDED_SITES,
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
  imageExts: "jpg jpeg png gif webp bmp svg avif tif tiff ico",
  preferWebsocket: true,
  captureDelayMs: 700,
  sendReferrer: true,
  captureLocal: false
};

// Image extensions used by "Download all images" (kept in sync with the app).
const DEFAULT_IMAGE_EXTS = "jpg jpeg png gif webp bmp svg avif tif tiff ico";

// The links the app already took over: the browser must not download them a
// second time.
const taken = new Map();

// The id of a capture. The browser can report the same link twice (once as
// a request and once as a download), so the id is kept for a while: the app
// adds such a link only once.
const captureIds = new Map();
const CAPTURE_ID_LIFE = 30000;

function captureIdFor(url) {
  const known = captureIds.get(url);
  if (known && Date.now() - known.at < CAPTURE_ID_LIFE) {
    return known.id;
  }
  const id =
    Date.now().toString(36) + "-" + Math.random().toString(36).slice(2, 10);
  captureIds.set(url, { id: id, at: Date.now() });
  if (captureIds.size > 500) {
    const oldest = captureIds.keys().next();
    if (!oldest.done) captureIds.delete(oldest.value);
  }
  return id;
}

// --- the app connection ----------------------------------------------------
//
// A local WebSocket is tried first (the app listens on 127.0.0.1:1002, the
// same way the original listens on 1001). Native messaging is the fallback,
// so the extension also works when the WebSocket port is taken.

let socket = null;
let socketReady = false;

/// One attempt to open the connection to the app.
function openSocket() {
  return new Promise((resolve) => {
    let settled = false;
    const done = (ok) => {
      if (!settled) {
        settled = true;
        resolve(ok);
      }
    };
    try {
      const ws = new WebSocket(`ws://127.0.0.1:${APP_PORT}/`, "flowget.v1");
      // Chrome only lets the extension reach the local network when it is
      // allowed to: the native messaging host is the way that always works.
      const wait = Math.max(100, Math.min(5000, Number(settingsCache && settingsCache.captureDelayMs) || 700));
      const timer = setTimeout(() => {
        try {
          ws.close();
        } catch (e) {}
        done(false);
      }, wait);
      ws.onopen = () => {
        clearTimeout(timer);
        socket = ws;
        socketReady = true;
        done(true);
      };
      ws.onerror = () => {
        clearTimeout(timer);
        done(false);
      };
      ws.onclose = () => {
        socket = null;
        socketReady = false;
      };
      ws.onmessage = (event) => {
        let message = null;
        try {
          message = JSON.parse(event.data);
        } catch (e) {
          return;
        }
        handleAppMessage(message);
      };
    } catch (e) {
      done(false);
    }
  });
}

/// Opens the connection to the app. It is tried twice: the app may still be
/// starting up.
async function connectSocket() {
  if (socketReady) return true;
  if (await openSocket()) return true;
  await new Promise((resolve) => setTimeout(resolve, 350));
  return await openSocket();
}

/// Sends a command to the app and waits for the answer.
let nextId = 1;
const pending = new Map();

function sendOverSocket(message) {
  return new Promise((resolve, reject) => {
    if (!socket || socket.readyState !== WebSocket.OPEN) {
      reject(new Error("the app is not connected"));
      return;
    }
    const id = nextId++;
    pending.set(id, { resolve, reject });
    socket.send(JSON.stringify({ id, ...message }));
    setTimeout(() => {
      if (pending.has(id)) {
        pending.delete(id);
        reject(new Error("the app did not answer"));
      }
    }, 15000);
  });
}

/// Native messaging: the browser starts the host for every message.
///
/// The answer must always come: when the host is slow or broken, the call
/// ends after a few seconds and the page is told, so the user is never left
/// waiting for something that will not happen.
function sendNative(message) {
  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (fn, value) => {
      if (settled) return;
      settled = true;
      fn(value);
    };
    const timer = setTimeout(
      () => finish(reject, new Error("the app did not answer in time")),
      12000
    );
    try {
      chrome.runtime.sendNativeMessage(HOST, message, (response) => {
        clearTimeout(timer);
        if (chrome.runtime.lastError) {
          finish(reject, new Error(chrome.runtime.lastError.message));
        } else if (!response) {
          finish(reject, new Error("FlowGet did not answer."));
        } else {
          finish(resolve, response);
        }
      });
    } catch (e) {
      clearTimeout(timer);
      finish(reject, e);
    }
  });
}

/// The way to the app: the WebSocket when it is there, native messaging
/// otherwise.
async function sendToFlowGet(message) {
  let settings = null;
  try {
    settings = settingsCache || (await loadSettings());
  } catch (e) {
    settings = null;
  }
  const preferSocket = !settings || settings.preferWebsocket !== false;
  if (preferSocket) {
    const connected = await connectSocket();
    if (connected) {
      try {
        return await sendOverSocket(message);
      } catch (error) {
        // The socket died: fall back to the host process.
        socket = null;
        socketReady = false;
      }
    }
  }
  try {
    return await sendNative(message);
  } catch (error) {
    // The app may still be starting up: it is tried one more time.
    await new Promise((resolve) => setTimeout(resolve, 500));
    if (await connectSocket()) {
      try {
        return await sendOverSocket(message);
      } catch (second) {
        /* the app is really not there */
      }
    }
    throw error;
  }
}

// --- helpers ---------------------------------------------------------------

function storageGet(keys) {
  return new Promise((resolve) => {
    try {
      chrome.storage.sync.get(keys, (items) => {
        if (chrome.runtime.lastError) {
          resolve({});
          return;
        }
        resolve(items || {});
      });
    } catch (e) {
      resolve({});
    }
  });
}

function extractFilename(url, referrer) {
  try {
    const urlObj = new URL(url, referrer || "https://example.com");
    const pathname = urlObj.pathname;
    const filename = pathname.split("/").pop() || "";
    return decodeURIComponent(filename);
  } catch (e) {
    return "";
  }
}

function getExtension(url) {
  try {
    const urlObj = new URL(url);
    const filename = urlObj.pathname.split("/").pop() || "";
    const parts = filename.split(".");
    if (parts.length < 2) return "";
    return parts.pop().toLowerCase().split("?")[0].split("#")[0];
  } catch (e) {
    return "";
  }
}

// The category the user picked in the popup (not a setting of the app).
let selectedCategory = "";

async function getSelectedCategory() {
  if (selectedCategory) return selectedCategory;
  try {
    const items = await chrome.storage.sync.get("flowget_selected_category");
    selectedCategory = items.flowget_selected_category || "";
  } catch (e) { /* not important */ }
  return selectedCategory;
}

async function setSelectedCategory(name) {
  selectedCategory = name || "";
  try {
    await chrome.storage.sync.set({ flowget_selected_category: selectedCategory });
  } catch (e) { /* not important */ }
}

/// The referrer is optional: the user can turn it off in the settings.
function applyReferrer(ref) {
  const s = settingsCache;
  if (s && s.sendReferrer === false) return "";
  return ref || "";
}

/// Local and private addresses are not captured unless the user asks for it.
function isLocalUrl(url) {
  try {
    const hostname = new URL(url).hostname.toLowerCase();
    if (
      hostname === "localhost" ||
      hostname === "127.0.0.1" ||
      hostname === "::1" ||
      hostname.endsWith(".localhost") ||
      hostname.endsWith(".local") ||
      hostname.endsWith(".internal")
    ) {
      return true;
    }
    const parts = hostname.split(".").map((p) => Number(p));
    if (parts.length === 4 && parts.every((n) => Number.isInteger(n))) {
      if (parts[0] === 10 || parts[0] === 127 || parts[0] === 0) return true;
      if (parts[0] === 192 && parts[1] === 168) return true;
      if (parts[0] === 172 && parts[1] >= 16 && parts[1] <= 31) return true;
      if (parts[0] === 169 && parts[1] === 254) return true;
    }
  } catch (e) {
    /* not a URL with a host */
  }
  return false;
}

function isExcluded(url, settings) {
  try {
    const hostname = new URL(url).hostname;
    for (const pattern of settings.excludedSites) {
      const regex = new RegExp(
        "^" + pattern.replace(/\./g, "\\.").replace(/\*/g, ".*") + "$",
        "i"
      );
      if (regex.test(hostname)) return true;
    }
  } catch (e) {
    // Invalid URL, allow
  }
  return false;
}

function showNotification(title, message) {
  try {
    chrome.notifications.create({
      type: "basic",
      title: title,
      message: message,
      iconUrl: "icons/icon48.png"
    });
  } catch (e) {
    console.warn("FlowGet: could not show the notification", e);
  }
}

function setBadge(text, color) {
  try {
    // Chrome has `chrome.action`, Firefox (manifest v2) has `chrome.browserAction`.
    const action = chrome.action || chrome.browserAction;
    if (!action) return;
    action.setBadgeText({ text: text });
    if (color) action.setBadgeBackgroundColor({ color: color });
  } catch (e) {
    /* the action API is not available everywhere */
  }
}

/// A short note for the log of the app (%APPDATA%\FlowGet\browser.log). It
/// shows what the browser really sends, which is the only way to know why a
/// link was not captured.
function note(text) {
  try {
    sendNative({ action: "diag-" + String(text).slice(0, 60).replace(/\s+/g, "-") });
  } catch (e) {
    /* the app is not running */
  }
}

// --- settings --------------------------------------------------------------

let settingsCache = null;

// Whether the app answered the last time it was asked. The content script
// needs to know: a click is only taken over when the app is really there,
// otherwise the browser downloads the file as it always did.
let appRunning = false;

function splitList(value, fallback) {
  if (typeof value === "string") {
    const parts = value.split(/\s+/).map((s) => s.trim()).filter(Boolean);
    if (parts.length) return parts;
  }
  if (Array.isArray(value)) return value;
  return fallback;
}

function splitLines(value, fallback) {
  if (typeof value === "string") {
    const parts = value.split("\n").map((s) => s.trim()).filter(Boolean);
    if (parts.length) return parts;
  }
  if (Array.isArray(value)) return value;
  return fallback;
}

/// Turns the settings of the app into the shape the extension uses.
function settingsFromApp(appSettings, fallback) {
  return {
    autoCaptureEnabled: appSettings.autoCapture ?? fallback.autoCaptureEnabled,
    showNotifications: appSettings.notifications ?? fallback.showNotifications,
    captureMedia: appSettings.media ?? fallback.captureMedia,
    fileTypes: splitList(appSettings.fileTypes, fallback.fileTypes),
    excludedSites: splitLines(appSettings.excludedSites, fallback.excludedSites),
    menuDownload: appSettings.menuDownload ?? fallback.menuDownload,
    menuSniff: appSettings.menuSniff ?? fallback.menuSniff,
    menuOpen: appSettings.menuOpen ?? fallback.menuOpen,
    videoButton: appSettings.videoButton ?? fallback.videoButton,
    askBeforeDownload:
      appSettings.askBeforeDownload ?? fallback.askBeforeDownload,
    altClick: appSettings.altClick ?? fallback.altClick,
    panel: appSettings.panel ?? fallback.panel,
    notifyComplete: appSettings.notifyComplete ?? fallback.notifyComplete,
    panelMaxLinks: appSettings.panelMaxLinks ?? fallback.panelMaxLinks,
    minImageKb: appSettings.minImageKb ?? fallback.minImageKb,
    imageExts: appSettings.imageExts || fallback.imageExts || DEFAULT_IMAGE_EXTS,
    preferWebsocket: appSettings.preferWebsocket ?? fallback.preferWebsocket,
    captureDelayMs: appSettings.captureDelayMs ?? fallback.captureDelayMs,
    sendReferrer: appSettings.sendReferrer ?? fallback.sendReferrer,
    captureLocal: appSettings.captureLocal ?? fallback.captureLocal
  };
}

async function readLocalSettings() {
  const items = await storageGet(Object.values(STORAGE_KEYS));
  const settings = { ...DEFAULT_SETTINGS };
  const NUMBER_KEYS = ["panelMaxLinks", "minImageKb", "captureDelayMs"];
  const TEXT_KEYS = ["imageExts"];
  for (const [name, key] of Object.entries(STORAGE_KEYS)) {
    const value = items[key];
    if (value === undefined) continue;
    if (name === "fileTypes" || name === "excludedSites") {
      settings[name] = Array.isArray(value)
        ? value
        : String(value).split(/\s+/).filter(Boolean);
    } else if (NUMBER_KEYS.includes(name)) {
      const number = Number(value);
      settings[name] = Number.isFinite(number) ? number : DEFAULT_SETTINGS[name];
    } else if (TEXT_KEYS.includes(name)) {
      settings[name] = String(value);
    } else {
      settings[name] = !!value;
    }
  }
  return settings;
}

async function writeLocalSettings(settings) {
  const items = {};
  for (const [name, key] of Object.entries(STORAGE_KEYS)) {
    items[key] = settings[name];
  }
  try {
    await chrome.storage.sync.set(items);
  } catch (e) {
    /* the copy is only a fallback */
  }
}

/// Asks the app for the settings and keeps the local copy in step.
async function refreshSettings() {
  const local = await readLocalSettings();
  try {
    const response = await sendToFlowGet({ action: "get_settings" });
    if (response && response.status === "ok" && response.settings) {
      appRunning = response.running !== false;
      settingsCache = settingsFromApp(response.settings, local);
      await writeLocalSettings(settingsCache);
      return { settings: settingsCache, running: appRunning };
    }
  } catch (e) {
    // The app is not running: the local copy is used.
    appRunning = false;
  }
  settingsCache = local;
  return { settings: local, running: appRunning };
}

async function loadSettings() {
  if (!settingsCache) {
    settingsCache = await readLocalSettings();
  }
  return settingsCache;
}

// --- interception ----------------------------------------------------------

// Stream playlists: they are not files, so they are always captured when the
// "capture media streams" setting is on, even when the type is not in the
// list of file types.
const STREAM_EXTENSIONS = ["m3u8", "mpd", "m3u"];

function isStreamUrl(url) {
  return STREAM_EXTENSIONS.includes(getExtension(url));
}

function alreadyTaken(url) {
  const at = taken.get(url);
  if (!at) return false;
  if (Date.now() - at > 300000) {
    taken.delete(url);
    return false;
  }
  return true;
}

function markTaken(url) {
  taken.set(url, Date.now());
}

/// The rules the content script needs to know.
function captureRules(settings) {
  return {
    enabled: !!settings.autoCaptureEnabled,
    fileTypes: settings.fileTypes,
    excludedSites: settings.excludedSites,
    // A link is only taken over when the app is there to take it: otherwise
    // the click falls through to the browser and the file is never lost.
    running: appRunning,
    videoButton: settings.videoButton !== false,
    askBeforeDownload: settings.askBeforeDownload === true,
    altClick: settings.altClick !== false,
    panel: settings.panel !== false,
    panelMaxLinks: settings.panelMaxLinks ?? 50,
    minImageKb: settings.minImageKb ?? 100,
    imageExts: settings.imageExts || DEFAULT_IMAGE_EXTS,
    captureLocal: settings.captureLocal === true
  };
}

/// Decides what to do with a request of the browser.
async function classify(details) {
  const url = details.url || "";
  if (!url || url.startsWith("blob:") || url.startsWith("data:")) return null;
  if (url.startsWith("chrome-extension://")) return null;
  // The page itself is the browser's business.
  if (details.type === "main_frame") return null;

  const settings = await loadSettings();
  if (!settings.autoCaptureEnabled) return null;
  if (!settings.captureLocal && isLocalUrl(url)) return null;

  const extension = getExtension(url);
  if (!extension) return null;
  const stream = settings.captureMedia && isStreamUrl(url);
  if (!stream && !settings.fileTypes.includes(extension)) return null;
  if (isExcluded(url, settings)) return null;

  return {
    url: url,
    filename: extractFilename(url, details.referrer || details.documentUrl),
    isMedia: stream,
    referrer: applyReferrer(details.referrer || details.documentUrl)
  };
}

/// The answers of the browser are watched too: a page that loads a video or a
/// stream playlist is reported to the app, which lists it in the media
/// sniffer. (The original browser integration module reads the type of the answer as well.)
function watchResponses() {
  if (!chrome.webRequest || !chrome.webRequest.onHeadersReceived) return;
  chrome.webRequest.onHeadersReceived.addListener(
    (details) => {
      if (details.tabId < 0) return;
      const headers = details.responseHeaders || [];
      let type = "";
      for (const header of headers) {
        if (String(header.name).toLowerCase() === "content-type") {
          type = String(header.value || "").toLowerCase();
          break;
        }
      }
      if (!isMediaType(type)) return;
      const url = details.url || "";
      if (!url || alreadyTaken(url)) return;
      if (!isNewMedia(url)) return;
      // The stream is offered to the app, not downloaded behind the back of
      // the user.
      sendToFlowGet({
        action: "media_found",
        url: url,
        content_type: type,
        referrer: applyReferrer(details.documentUrl)
      }).catch(() => {});
    },
    { urls: ["*://*/*"] },
    ["responseHeaders"]
  );
}

function isMediaType(type) {
  return (
    type.startsWith("video/") ||
    type.startsWith("audio/") ||
    type.includes("mpegurl") ||
    type.includes("dash+xml") ||
    type === "application/mp4" ||
    type === "application/x-mpegurl"
  );
}

/// Every request of the browser is watched: the ones that look like a
/// download are handed over to the app.
function watchRequests() {
  if (!chrome.webRequest || !chrome.webRequest.onBeforeRequest) return;
  chrome.webRequest.onBeforeRequest.addListener(
    async (details) => {
      if (details.tabId < 0) return; // not a page
      const candidate = await classify(details);
      if (!candidate) return;
      if (alreadyTaken(candidate.url)) return;
      await capture(candidate);
    },
    { urls: ["<all_urls>"] }
  );
}

/// A download the browser started: the app has the file, so the copy of the
/// browser is stopped.
function watchDownloads() {
  if (!chrome.downloads || !chrome.downloads.onCreated) return;
  chrome.downloads.onCreated.addListener(async (item) => {
    if (!item || item.byExtensionId === chrome.runtime.id) return;

    // The content script already handed this link over: only the copy of the
    // browser has to go.
    if (alreadyTaken(item.url)) {
      try {
        await chrome.downloads.cancel(item.id);
      } catch (e) {
        /* the download is already finished */
      }
      return;
    }

    const { settings } = await refreshSettings();
    const stream = settings.captureMedia && isStreamUrl(item.url);
    if (!stream && !shouldCaptureDownload(item.url, settings)) return;

    const filename = extractFilename(item.url, item.referrer);
    const ok = await capture(
      {
        url: item.url,
        filename: filename,
        referrer: applyReferrer(item.referrer),
        isMedia: stream
      },
      "The FlowGet app is not running — the download stayed in the browser."
    );
    if (!ok) return;
    try {
      await chrome.downloads.cancel(item.id);
    } catch (e) {
      /* the download is already finished */
    }
  });
}

function shouldCaptureDownload(url, settings) {
  if (!settings.autoCaptureEnabled) return false;
  const extension = getExtension(url);
  if (!extension) return false;
  if (!settings.fileTypes.includes(extension)) return false;
  if (isExcluded(url, settings)) return false;
  return true;
}

/// Hands a link over to the app.
///
/// `quiet` is used by the browser panel: the user picked several files at
/// once, so one summary notification is shown instead of one per file.
async function capture(candidate, noteText, quiet) {
  const settings = await loadSettings();
  try {
    const response = await sendToFlowGet({
      action: "download",
      url: candidate.url,
      filename: candidate.filename,
      referrer: applyReferrer(candidate.referrer),
      isMedia: !!candidate.isMedia,
      ask: settings.askBeforeDownload === true,
      category: await getSelectedCategory(),
      capture_id: captureIdFor(candidate.url)
    });

    if (response && response.status === "ok") {
      appRunning = true;
      markTaken(candidate.url);
      if (settings.showNotifications && !quiet) {
        showNotification(
          "FlowGet",
          (candidate.isMedia ? "Captured stream: " : "Captured: ") +
            (candidate.filename || "download")
        );
      }
      setBadge("OK", "#2C8B5A");
      return true;
    }
    if (!quiet) {
      showNotification(
        "FlowGet",
        "The link was not accepted: " +
          ((response && response.message) || "unknown error")
      );
    }
  } catch (error) {
    console.warn("FlowGet: the app did not answer", error);
    appRunning = false;
    if (settings.showNotifications && noteText) {
      showNotification("FlowGet", noteText);
    }
    setBadge("!", "#C03A2E");
  }
  return false;
}

// --- the media elements of the page ----------------------------------------
//
// The content script reports the <video> and <audio> elements it finds, so
// the app can be pointed at the real stream instead of the page.

const mediaByTab = new Map();

// The streams that were already reported to the app: the same stream is not
// sent twice (the app would show it twice as well).
const reportedMedia = new Set();
const MAX_REPORTED_MEDIA = 200;

function rememberMedia(tabId, url, kind) {
  if (tabId < 0 || !url) return;
  const list = mediaByTab.get(tabId) || [];
  if (!list.some((item) => item.url === url)) {
    list.push({ url: url, kind: kind });
    mediaByTab.set(tabId, list);
  }
}

/// True when the stream was not reported to the app yet.
function isNewMedia(url) {
  if (!url || reportedMedia.has(url)) return false;
  if (reportedMedia.size >= MAX_REPORTED_MEDIA) {
    // The list is full: the oldest entry makes room.
    const first = reportedMedia.values().next();
    if (!first.done) reportedMedia.delete(first.value);
  }
  reportedMedia.add(url);
  return true;
}

function mediaOf(tabId) {
  return mediaByTab.get(tabId) || [];
}

// --- what the app tells us -------------------------------------------------

function handleAppMessage(message) {
  if (!message || typeof message !== "object") return;
  if (message.id !== undefined && pending.has(message.id)) {
    const entry = pending.get(message.id);
    pending.delete(message.id);
    if (message.error) {
      entry.reject(new Error(message.error));
    } else {
      entry.resolve(message.result || message);
    }
    return;
  }
  // A message the app pushes: the status of the downloads.
  if (message.type === "status") {
    const active = message.active || 0;
    setBadge(active > 0 ? String(active) : "", "#1F6FD0");
    if (message.completed) {
      const s = settingsCache || DEFAULT_SETTINGS;
      if (s.notifyComplete !== false) {
        showNotification("FlowGet", "Downloaded: " + message.completed);
      }
    }
    return;
  }

  // The app asks for the files the browser downloaded before.
  if (message.type === "browser_history") {
    sendBrowserHistory();
  }
}

/// Reads the download history of the browser and hands it to the app.
function sendBrowserHistory() {
  if (!chrome.downloads || !chrome.downloads.search) {
    return Promise.resolve(0);
  }
  return new Promise((resolve, reject) => {
    chrome.downloads.search(
      { startedAfter: new Date(0).getTime(), limit: 500 },
      async (items) => {
        const entries = (items || []).map((item) => ({
          url: item.url || "",
          filename: item.filename || "",
          folder: item.folder || "",
          total_bytes: item.totalBytes || 0,
          finished_at: item.endTime || 0,
          mime: item.mime || ""
        }));
        try {
          await sendToFlowGet({ action: "browser_history", entries: entries });
          resolve(entries.length);
        } catch (error) {
          reject(error);
        }
      }
    );
  });
}

// --- context menu ----------------------------------------------------------

function buildMenus() {
  if (!chrome.contextMenus) return;
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: "flowget-download",
      title: "Download with FlowGet",
      contexts: ["link", "video", "audio", "image"],
      documentUrlPatterns: ["<all_urls>"]
    });
    chrome.contextMenus.create({
      id: "flowget-sniff",
      title: "Sniff Media (Video/Audio) from this page",
      contexts: ["page"],
      documentUrlPatterns: ["<all_urls>"]
    });
    chrome.contextMenus.create({
      id: "flowget-separator",
      type: "separator",
      contexts: ["link", "video", "audio", "image", "page"]
    });
    chrome.contextMenus.create({
      id: "flowget-open",
      title: "Open FlowGet Manager",
      contexts: ["link", "video", "audio", "image", "page"]
    });
  });
}

chrome.runtime.onInstalled.addListener(() => {
  buildMenus();
  loadSettings().then(updateBadge);
});

chrome.runtime.onStartup.addListener(() => {
  buildMenus();
  loadSettings().then(updateBadge);
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const { settings } = await refreshSettings();
  try {
    switch (info.menuItemId) {
      case "flowget-download": {
        if (settings.menuDownload === false) return;
        const url = info.linkUrl || info.srcUrl || info.frameUrl || info.pageUrl;
        if (!url) return;
        const filename = extractFilename(url, tab && tab.url);
        await capture({
          url: url,
          filename: filename,
          referrer: (tab && tab.url) || ""
        });
        break;
      }

      case "flowget-sniff": {
        if (settings.menuSniff === false) return;
        if (!tab) return;
        // The stream of the page is better than the page itself.
        const found = mediaOf(tab.id)[0];
        const url = found ? found.url : tab.url;
        if (!url) return;
        await sendToFlowGet({
          action: "sniff_media",
          url: url,
          referrer: tab.url || ""
        });
        showNotification("FlowGet", "Scanning for media streams...");
        break;
      }

      case "flowget-open": {
        if (settings.menuOpen === false) return;
        await sendToFlowGet({ action: "show" });
        break;
      }
    }
  } catch (error) {
    console.error("FlowGet error:", error);
    showNotification(
      "FlowGet Error",
      error.message || "Failed to communicate with the FlowGet app. Is it running?"
    );
  }
});

// --- messages from the popup / options page / content script ---------------

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (!message || !message.action) return false;

  if (message.action === "getStatus") {
    sendToFlowGet({ action: "status" })
      .then((response) => sendResponse({ success: true, data: response }))
      .catch((error) => sendResponse({ success: false, error: error.message }));
    return true;
  }

  if (message.action === "getSettings") {
    refreshSettings().then((result) =>
      sendResponse({
        success: true,
        settings: result.settings,
        running: result.running
      })
    );
    return true;
  }

  if (message.action === "getCaptureRules") {
    // The content script asks which links it may take over. The running
    // state is checked when it is not known yet, so a click is never lost
    // just because the worker woke up a moment ago.
    (async () => {
      let settings = await loadSettings();
      if (!appRunning) {
        const refreshed = await refreshSettings().catch(() => null);
        if (refreshed && refreshed.settings) settings = refreshed.settings;
      }
      sendResponse({ success: true, rules: captureRules(settings) });
    })();
    return true;
  }

  if (message.action === "saveSettings") {
    // The app owns the settings: they are written there and copied here.
    const settings = message.settings || {};
    chrome.storage.sync
      .set(settings)
      .then(() => {
        settingsCache = null;
        return sendToFlowGet({
          action: "set_settings",
          settings: {
            autoCapture: settings.autoCaptureEnabled,
            notifications: settings.showNotifications,
            media: settings.captureMedia,
            fileTypes: Array.isArray(settings.fileTypes)
              ? settings.fileTypes.join(" ")
              : settings.fileTypes,
            excludedSites: Array.isArray(settings.excludedSites)
              ? settings.excludedSites.join("\n")
              : settings.excludedSites,
            menuDownload: settings.menuDownload,
            menuSniff: settings.menuSniff,
            menuOpen: settings.menuOpen,
            videoButton: settings.videoButton,
            askBeforeDownload: settings.askBeforeDownload,
            altClick: settings.altClick,
            panel: settings.panel,
            notifyComplete: settings.notifyComplete,
            panelMaxLinks: Number(settings.panelMaxLinks) || 50,
            minImageKb: Number(settings.minImageKb) || 0,
            imageExts:
              typeof settings.imageExts === "string"
                ? settings.imageExts
                : Array.isArray(settings.imageExts)
                  ? settings.imageExts.join(" ")
                  : DEFAULT_IMAGE_EXTS,
            preferWebsocket: settings.preferWebsocket,
            captureDelayMs: Number(settings.captureDelayMs) || 0,
            sendReferrer: settings.sendReferrer,
            captureLocal: settings.captureLocal
          }
        });
      })
      .then((response) => {
        if (response && response.status === "ok") {
          appRunning = true;
          sendResponse({ success: true, running: response.running !== false });
        } else {
          sendResponse({
            success: false,
            error:
              (response && response.message) ||
              "The app did not accept the settings."
          });
        }
      })
      .catch(() =>
        sendResponse({
          success: false,
          error:
            "The FlowGet app is not running — the settings are kept here for later."
        })
      );
    return true;
  }

  if (message.action === "testConnection") {
    sendToFlowGet({ action: "ping" })
      .then((response) => sendResponse({ success: true, data: response }))
      .catch((error) => sendResponse({ success: false, error: error.message }));
    return true;
  }

  if (message.action === "mediaFound") {
    // The content script found a media element of the page: the app is told
    // about it, so it can offer it in the media sniffer.
    const tabId = sender && sender.tab ? sender.tab.id : -1;
    rememberMedia(tabId, message.url, message.kind);
    if (!isNewMedia(message.url)) {
      sendResponse({ success: true });
      return true;
    }
    sendToFlowGet({
      action: "media_found",
      url: message.url,
      kind: message.kind || "",
      referrer: (sender && sender.tab && sender.tab.url) || ""
    })
      .then(() => sendResponse({ success: true }))
      .catch(() => sendResponse({ success: false }));
    return true;
  }

  if (message.action === "downloadLinks") {
    // The browser panel lets the user pick several files at once. Every link
    // goes through the same capture path, so a link that was already reported
    // is added only once (the capture id does that in the app as well).
    const links = Array.isArray(message.links) ? message.links.slice(0, 50) : [];
    const pageUrl = (sender && sender.tab && sender.tab.url) || "";
    const seen = new Set();
    (async () => {
      let added = 0;
      for (const link of links) {
        if (!link || !link.url) continue;
        if (seen.has(link.url)) continue;
        seen.add(link.url);
        const ok = await capture(
          {
            url: link.url,
            filename:
              link.filename || extractFilename(link.url, link.referrer || pageUrl),
            referrer: applyReferrer(link.referrer || pageUrl),
            isMedia: !!link.isMedia
          },
          "",
          true
        );
        if (ok) added += 1;
      }
      const failed = seen.size - added;
      if (added > 0) {
        const settings = await loadSettings();
        if (settings.showNotifications) {
          showNotification(
            "FlowGet",
            added === 1
              ? "Captured: 1 file"
              : "Captured " + added + " files"
          );
        }
        setBadge(String(added), "#2C8B5A");
      }
      sendResponse({ success: added > 0, added: added, failed: failed });
    })();
    return true;
  }

  if (message.action === "openPanel") {
    // The popup asks for the download panel of the tab that is open. The
    // content script of the tab owns the panel, so the toggle goes through
    // it. This is the same panel the user opens with the launcher button.
    chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
      const tabId = tabs && tabs.length ? tabs[0].id : undefined;
      if (tabId === undefined) {
        sendResponse({ success: false, error: "no active tab" });
        return;
      }
      try {
        chrome.tabs.sendMessage(
          tabId,
          { action: "togglePanel" },
          (response) => {
            if (chrome.runtime.lastError) {
              sendResponse({
                success: false,
                error: chrome.runtime.lastError.message
              });
              return;
            }
            sendResponse({ success: true });
          }
        );
      } catch (error) {
        sendResponse({ success: false, error: String(error) });
      }
    });
    // The answer comes from the callback of the tabs API: the channel stays
    // open until sendResponse is called.
    return true;
  }

  if (message.action === "browserHistory") {
    // The app asks for the files the browser downloaded before, so the old
    // list can be brought back. The popup sends this command.
    if (!chrome.downloads || !chrome.downloads.search) {
      sendResponse({
        success: false,
        error: "This browser does not give its download history."
      });
      return true;
    }
    sendBrowserHistory().then(
      (count) => sendResponse({ success: true, count: count }),
      (error) => sendResponse({ success: false, error: error.message })
    );
    return true;
  }

  if (message.action === "openSettings") {
    sendToFlowGet({ action: "open_browser_settings" })
      .then((response) => sendResponse({ success: !!response && response.status === "ok" }))
      .catch((error) => sendResponse({ success: false, error: error.message }));
    return true;
  }

  if (message.action === "grabPage") {
    chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
      const tab = tabs && tabs[0];
      if (!tab || !tab.url || !/^https?:\/\//.test(tab.url)) {
        sendResponse({ success: false, error: "no web page is open" });
        return;
      }
      sendToFlowGet({ action: "grab_page", url: tab.url })
        .then((response) => sendResponse({ success: !!response && response.status === "ok" }))
        .catch((error) => sendResponse({ success: false, error: error.message }));
    });
    return true;
  }

  if (message.action === "getCategories") {
    sendToFlowGet({ action: "get_categories" })
      .then((response) => sendResponse({
        success: !!response && response.status === "ok",
        categories: (response && response.categories) || []
      }))
      .catch((error) => sendResponse({ success: false, categories: [], error: error.message }));
    return true;
  }

  if (message.action === "setCategory") {
    setSelectedCategory(message.category || "").then(() =>
      sendResponse({ success: true, category: selectedCategory })
    );
    return true;
  }

  if (message.action === "getCategory") {
    getSelectedCategory().then((category) => sendResponse({ success: true, category: category }));
    return true;
  }

  if (message.action === "getDownloads") {
    sendToFlowGet({ action: "list" })
      .then((response) => sendResponse({
        success: !!response,
        downloads: (response && response.downloads) || []
      }))
      .catch((error) => sendResponse({ success: false, downloads: [], error: error.message }));
    return true;
  }

  if (message.action === "downloadSelected") {
    // Every link in the text the user selected on the page.
    chrome.tabs.query({ active: true, currentWindow: true }, async (tabs) => {
      const tab = tabs && tabs[0];
      if (!tab) { sendResponse({ success: false, error: "no active tab" }); return; }
      try {
        const result = await chrome.tabs.sendMessage(tab.id, { action: "getSelectionLinks" });
        const links = (result && result.links) || [];
        if (!links.length) {
          sendResponse({ success: false, error: "select some links on the page first", added: 0 });
          return;
        }
        let added = 0;
        for (const link of links) {
          if (await capture({ url: link.url, filename: link.filename, referrer: tab.url || "" }, "", true)) added++;
        }
        sendResponse({ success: added > 0, added: added });
      } catch (error) {
        sendResponse({ success: false, error: error.message });
      }
    });
    return true;
  }

  if (message.action === "getPageLinks") {
    chrome.tabs.query({ active: true, currentWindow: true }, async (tabs) => {
      const tab = tabs && tabs[0];
      if (!tab) { sendResponse({ success: false, links: [] }); return; }
      try {
        const result = await chrome.tabs.sendMessage(tab.id, { action: "getPageLinks" });
        sendResponse({ success: true, links: (result && result.links) || [] });
      } catch (error) {
        sendResponse({ success: false, links: [], error: error.message });
      }
    });
    return true;
  }

  if (message.action === "downloadAction") {
    // The popup controls a download of the app: pause, resume, remove, open.
    const action = message.downloadAction;
    if (!["pause", "resume", "remove", "open"].includes(action)) {
      sendResponse({ success: false, error: "unknown action" });
      return true;
    }
    sendToFlowGet({ action: action, id: Number(message.id) })
      .then((response) => sendResponse({ success: !!response && response.status === "ok" }))
      .catch((error) => sendResponse({ success: false, error: error.message }));
    return true;
  }

  if (message.action === "downloadLink") {
    // The user clicked a link: the app takes it over.
    capture(
      {
        url: message.url,
        filename:
          message.filename ||
          extractFilename(message.url, message.referrer),
        referrer: applyReferrer(message.referrer),
        isMedia: false
      },
      ""
    ).then((ok) => sendResponse({ success: ok }));
    return true;
  }

  return false;
});

// --- keyboard shortcut -----------------------------------------------------

chrome.commands.onCommand.addListener(async (command) => {
  if (command !== "download-link") return;
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab) return;

  chrome.tabs.sendMessage(tab.id, { action: "getLinkAtCursor" }, async (response) => {
    if (chrome.runtime.lastError) return;
    if (!response || !response.url) return;
    const filename = extractFilename(response.url, tab.url);
    await capture(
      { url: response.url, filename: filename, referrer: tab.url || "" },
      ""
    );
  });
});

// --- badge / connection state ----------------------------------------------

function updateBadge(settings) {
  if (settings && settings.autoCaptureEnabled === false) {
    setBadge("OFF", "#6B7788");
  } else {
    setBadge("", "#1F6FD0");
  }
}

async function checkNativeHost() {
  try {
    await sendToFlowGet({ action: "ping" });
    appRunning = true;
    setBadge("", "#1F6FD0");
    // The settings live in the app: they are picked up here.
    await refreshSettings();
    return true;
  } catch (error) {
    console.warn("FlowGet: native host not available", error);
    appRunning = false;
    setBadge("!", "#C03A2E");
    return false;
  }
}

// --- start -----------------------------------------------------------------

// The menus are built on every start of the worker: they would be missing
// when the worker was asleep when the browser started.
buildMenus();
note("service-worker-started");
loadSettings().then(updateBadge);
watchRequests();
watchResponses();
watchDownloads();
checkNativeHost();
setInterval(checkNativeHost, 30000);
