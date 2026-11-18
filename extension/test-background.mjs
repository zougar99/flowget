// Checks the capture rules of the extension without a browser.
//
//   node test-background.mjs
//
// It loads background.js with a mocked chrome API and checks which links are
// handed over to FlowGet and which ones stay in the browser.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));

// --- a fake browser -------------------------------------------------------

const captured = [];
const cancelled = [];
const notifications = [];
const sentMessages = [];
let tabsQueryResult = [];
// The files the browser downloaded before.
let downloadsHistory = [];
let settings = {
  autoCaptureEnabled: true,
  fileTypes: ["zip", "mp4", "pdf"],
  excludedSites: ["*.microsoft.com"],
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

const listeners = {
  downloads: [],
  runtime: [],
  contextMenus: [],
  commands: [],
  webRequest: [],
  headers: []
};

// The extension stores the settings under these keys.
const STORAGE_KEYS = {
  flowget_auto_capture_enabled: "autoCaptureEnabled",
  flowget_file_types: "fileTypes",
  flowget_excluded_sites: "excludedSites",
  flowget_show_notifications: "showNotifications",
  flowget_capture_media: "captureMedia",
  flowget_menu_download: "menuDownload",
  flowget_menu_sniff: "menuSniff",
  flowget_menu_open: "menuOpen",
  flowget_video_button: "videoButton",
  flowget_ask_before_download: "askBeforeDownload",
  flowget_alt_click: "altClick",
  flowget_panel: "panel",
  flowget_notify_complete: "notifyComplete",
  flowget_panel_max_links: "panelMaxLinks",
  flowget_min_image_kb: "minImageKb",
  flowget_image_exts: "imageExts",
  flowget_prefer_websocket: "preferWebsocket",
  flowget_capture_delay_ms: "captureDelayMs",
  flowget_send_referrer: "sendReferrer",
  flowget_capture_local: "captureLocal"
};

function fakeChrome() {
  return {
    runtime: {
      id: "flowgettestid",
      lastError: null,
      sendNativeMessage: (host, message, callback) => {
        captured.push(message);
        callback({ status: "ok", action: message.action, id: 1, delivered: "app" });
      },
      onMessage: { addListener: (fn) => listeners.runtime.push(fn) },
      onInstalled: { addListener: () => {} },
      onStartup: { addListener: () => {} }
    },
    downloads: {
      onCreated: { addListener: (fn) => listeners.downloads.push(fn) },
      cancel: async (id) => { cancelled.push(id); },
      search: (query, callback) => {
        callback(downloadsHistory);
        return Promise.resolve(downloadsHistory);
      }
    },
    storage: {
      sync: {
        get: (keys, callback) => {
          const items = {};
          for (const [storageKey, name] of Object.entries(STORAGE_KEYS)) {
            items[storageKey] = settings[name];
          }
          callback(items);
        },
        set: () => Promise.resolve()
      },
      onChanged: { addListener: () => {} }
    },
    notifications: {
      create: (options) => notifications.push(options)
    },
    contextMenus: {
      onClicked: { addListener: (fn) => listeners.contextMenus.push(fn) },
      create: () => {},
      removeAll: (callback) => callback && callback()
    },
    commands: { onCommand: { addListener: (fn) => listeners.commands.push(fn) } },
    webRequest: {
      onBeforeRequest: { addListener: (fn) => listeners.webRequest.push(fn) },
      onHeadersReceived: { addListener: (fn) => listeners.headers.push(fn) }
    },
    tabs: {
      query: (queryInfo, callback) => {
        const result = tabsQueryResult;
        if (typeof callback === "function") callback(result);
        return Promise.resolve(result);
      },
      sendMessage: (tabId, message, callback) => {
        sentMessages.push({ tabId: tabId, message: message });
        if (typeof callback === "function") callback({ success: true });
        return Promise.resolve({ success: true });
      }
    },
    action: { setBadgeText: () => {}, setBadgeBackgroundColor: () => {} }
  };
}

// --- load the background script -------------------------------------------

const source = readFileSync(join(here, "chrome", "background.js"), "utf8");
const context = vm.createContext({
  chrome: fakeChrome(),
  console,
  setInterval: () => 0,
  setTimeout: (fn) => setTimeout(fn, 0),
  clearTimeout: (id) => clearTimeout(id),
  URL,
  Promise,
  RegExp
});
vm.runInContext(source, context, { filename: "background.js" });

// --- the checks ------------------------------------------------------------

const results = [];

function check(name, condition, detail = "") {
  results.push({ name, ok: !!condition, detail });
}

async function capture(item) {
  captured.length = 0;
  cancelled.length = 0;
  for (const listener of listeners.downloads) {
    await listener(item);
  }
  // The background asks the app for the settings first; the capture is the
  // message that hands a link over.
  return captured.find((message) => message.action === "download") || null;
}

const base = {
  id: 1,
  byExtensionId: "",
  referrer: "https://example.com/page",
  filename: "file"
};

// 1. a file type in the list is handed over
let message = await capture({ ...base, url: "https://site.com/file.zip" });
check("a .zip link is captured", message && message.action === "download", JSON.stringify(message));

// 2. a file type that is not in the list stays in the browser
message = await capture({ ...base, url: "https://site.com/page.html" });
check("a .html link is not captured", message === null, JSON.stringify(message));

// 3. an excluded site stays in the browser
message = await capture({ ...base, url: "https://update.microsoft.com/file.zip" });
check("an excluded site is not captured", message === null, JSON.stringify(message));

// 4. a stream playlist is captured as a media stream
message = await capture({ ...base, url: "https://site.com/video/index.m3u8" });
check(
  "a .m3u8 link is captured as media",
  message && message.action === "download" && message.isMedia === true,
  JSON.stringify(message)
);

// 5. with "capture media streams" off the playlist stays in the browser
settings = { ...settings, captureMedia: false };
message = await capture({ ...base, url: "https://site.com/video/index.m3u8" });
check("a .m3u8 link is ignored when media capture is off", message === null, JSON.stringify(message));
settings = { ...settings, captureMedia: true };

// 6. with auto capture off nothing is captured
settings = { ...settings, autoCaptureEnabled: false };
message = await capture({ ...base, url: "https://site.com/file.zip" });
check("nothing is captured when auto capture is off", message === null, JSON.stringify(message));
settings = { ...settings, autoCaptureEnabled: true };

// 7. the browser copy is only stopped after the app accepted the link
// (a link of its own: the same link is only captured once)
await capture({ ...base, id: 7, url: "https://site.com/cancel-me.zip" });
check("the browser copy is cancelled after the capture", cancelled.includes(7), JSON.stringify(cancelled));

// 8. the file name comes from the link
message = await capture({ ...base, url: "https://site.com/dir/my%20movie.mp4" });
check(
  "the file name is taken from the link",
  message && message.filename === "my movie.mp4",
  JSON.stringify(message)
);

// 8b. every capture has an id, so the same link is only added once
check(
  "the capture has an id",
  message && typeof message.capture_id === "string" && message.capture_id.length > 4,
  JSON.stringify(message)
);

// 8c. the app is asked to open the "Download file info" window when the
// user turned that on
function lastDownload() {
  return captured.filter((m) => m.action === "download").pop() || null;
}

captured.length = 0;
await capture({ ...base, url: "https://site.com/ask-off.zip" });
let askMessage = lastDownload();
check(
  "the app is asked to open the file info window when the option is on",
  askMessage && askMessage.ask === true,
  JSON.stringify(askMessage)
);

settings = { ...settings, askBeforeDownload: false };
captured.length = 0;
await capture({ ...base, url: "https://site.com/ask-on.zip" });
askMessage = lastDownload();
check(
  "the app is not asked to open the file info window when the option is off",
  askMessage && askMessage.ask === false,
  JSON.stringify(askMessage)
);
settings = { ...settings, askBeforeDownload: true };

// 9. a request of the browser is caught (the method of the original module)
async function request(details) {
  captured.length = 0;
  for (const listener of listeners.webRequest) {
    await listener(details);
  }
  return captured.find((message) => message.action === "download") || null;
}

message = await request({
  url: "https://site.com/files/archive.zip",
  type: "xmlhttprequest",
  tabId: 3,
  requestId: "1",
  referrer: "https://site.com/page"
});
check(
  "a request of the browser is handed over to the app",
  message && message.url === "https://site.com/files/archive.zip",
  JSON.stringify(message)
);

message = await request({
  url: "https://site.com/index.html",
  type: "xmlhttprequest",
  tabId: 3,
  requestId: "2"
});
check("a normal request is left to the browser", message === null, JSON.stringify(message));

message = await request({
  url: "https://site.com/page",
  type: "main_frame",
  tabId: 3,
  requestId: "3"
});
check("the page itself is left to the browser", message === null, JSON.stringify(message));

// 10. a media element of the page is reported to the app (content script)
async function sendMessage(message, sender = {}) {
  captured.length = 0;
  let answer = null;
  for (const listener of listeners.runtime) {
    answer = await new Promise((resolve) => {
      const kept = listener(message, sender, resolve);
      if (kept !== true) resolve(null);
    });
  }
  // The message is sent to the app a moment later.
  await new Promise((resolve) => setTimeout(resolve, 20));
  return captured.find((m) => m.action === "media_found") || null;
}

message = await sendMessage(
  { action: "mediaFound", url: "https://site.com/movie.mp4", kind: "video" },
  { tab: { id: 5, url: "https://site.com/watch" } }
);
check(
  "a media element of the page is reported to the app",
  message && message.url === "https://site.com/movie.mp4",
  JSON.stringify(message)
);

// 11. the same stream is not reported twice
message = await sendMessage(
  { action: "mediaFound", url: "https://site.com/movie.mp4", kind: "video" },
  { tab: { id: 5, url: "https://site.com/watch" } }
);
check("the same stream is not reported twice", message === null, JSON.stringify(message));

// 12. the answer of the browser is analysed: a video is offered to the app
// (the method of the original module)
async function response(details) {
  captured.length = 0;
  for (const listener of listeners.headers) {
    await listener(details);
  }
  await new Promise((resolve) => setTimeout(resolve, 20));
  return captured.find((m) => m.action === "media_found") || null;
}

message = await response({
  url: "https://site.com/stream/master.m3u8",
  tabId: 6,
  requestId: "9",
  responseHeaders: [{ name: "Content-Type", value: "application/vnd.apple.mpegurl" }]
});
check(
  "a video answer of the browser is offered to the app",
  message && message.url === "https://site.com/stream/master.m3u8",
  JSON.stringify(message)
);

// 13. an answer that is not media is left alone
message = await response({
  url: "https://site.com/style.css",
  tabId: 6,
  requestId: "10",
  responseHeaders: [{ name: "Content-Type", value: "text/css" }]
});
check("an answer that is not media is left alone", message === null, JSON.stringify(message));

// 14. the browser panel hands several links over at once (content script)
async function panel(links, sender = { tab: { id: 9, url: "https://panel.test/list" } }) {
  captured.length = 0;
  const before = notifications.length;
  let answer = null;
  for (const listener of listeners.runtime) {
    answer = await new Promise((resolve) => {
      const kept = listener({ action: "downloadLinks", links }, sender, resolve);
      if (kept !== true) resolve(null);
    });
  }
  await new Promise((resolve) => setTimeout(resolve, 20));
  return {
    answer,
    downloads: captured.filter((m) => m.action === "download"),
    notifications: notifications.length - before
  };
}

let batch = await panel([
  { url: "https://panel.test/a.zip", filename: "", referrer: "" },
  { url: "https://panel.test/b.pdf", filename: "", referrer: "" },
  // The same link twice in one batch is only sent once.
  { url: "https://panel.test/a.zip", filename: "", referrer: "" }
]);
check(
  "the panel hands several links over at once",
  batch.downloads.length === 2 &&
    batch.answer &&
    batch.answer.success === true &&
    batch.answer.added === 2,
  JSON.stringify({ answer: batch.answer, sent: batch.downloads.length })
);
check(
  "a link that appears twice in a batch is sent once",
  batch.downloads.filter((m) => m.url === "https://panel.test/a.zip").length === 1,
  JSON.stringify(batch.downloads.map((m) => m.url))
);
check(
  "a batch shows one notification, not one per file",
  batch.notifications === 1,
  String(batch.notifications)
);

// 15. a link of the panel carries the same capture id every time, so the app
// adds it only once even when the panel is used twice.
const firstId = batch.downloads.find((m) => m.url === "https://panel.test/a.zip").capture_id;
batch = await panel([{ url: "https://panel.test/a.zip", filename: "", referrer: "" }]);
check(
  "the panel keeps the capture id of a link",
  batch.downloads.length === 1 && batch.downloads[0].capture_id === firstId,
  JSON.stringify({ firstId, again: batch.downloads[0] && batch.downloads[0].capture_id })
);

// 16. the file name of a panel link comes from the link
check(
  "the panel takes the file name from the link",
  batch.downloads[0] && batch.downloads[0].filename === "a.zip",
  JSON.stringify(batch.downloads[0])
);

// 17. the popup reads the settings of the app (the state of the download
// manager is asked for, the settings live in the app)
captured.length = 0;
let answer = null;
for (const listener of listeners.runtime) {
  answer = await new Promise((resolve) => {
    const kept = listener({ action: "getSettings" }, {}, resolve);
    if (kept !== true) resolve(null);
  });
}
await new Promise((resolve) => setTimeout(resolve, 40));
check(
  "the popup reads the settings of the app",
  answer && answer.success === true && answer.settings,
  JSON.stringify(answer)
);

// 18. the popup toggles the capture and the app is told about it
captured.length = 0;
for (const listener of listeners.runtime) {
  await new Promise((resolve) => {
    const kept = listener(
      { action: "saveSettings", settings: { autoCaptureEnabled: false, videoButton: true, askBeforeDownload: true } },
      {},
      resolve
    );
    if (kept !== true) resolve(null);
  });
}
await new Promise((resolve) => setTimeout(resolve, 60));
const setSettings = captured.find((m) => m.action === "set_settings");
check(
  "the popup toggle is handed to the app",
  !!setSettings && setSettings.settings && setSettings.settings.autoCapture === false,
  JSON.stringify(setSettings)
);

// 19. the popup opens the download panel of the active tab
tabsQueryResult = [{ id: 42, url: "https://panel.test/list" }];
sentMessages.length = 0;
captured.length = 0;
answer = null;
for (const listener of listeners.runtime) {
  answer = await new Promise((resolve) => {
    const kept = listener({ action: "openPanel" }, {}, resolve);
    if (kept !== true) resolve(null);
  });
}
check(
  "the popup opens the download panel of the tab",
  answer && answer.success === true,
  JSON.stringify(answer)
);
check(
  "the panel toggle goes to the tab of the panel opener",
  sentMessages.length === 1 && sentMessages[0].tabId === 42 && sentMessages[0].message.action === "togglePanel",
  JSON.stringify(sentMessages)
);
tabsQueryResult = [];

// 20. the popup asks for the downloads the browser made before
downloadsHistory = [
  {
    url: "https://site.com/old-file.zip",
    filename: "old-file.zip",
    folder: "C:\\Users\\me\\Downloads",
    totalBytes: 2048,
    endTime: 1700000000000,
    mime: "application/zip"
  }
];
captured.length = 0;
let historyAnswer = null;
for (const listener of listeners.runtime) {
  historyAnswer = await new Promise((resolve) => {
    const kept = listener({ action: "browserHistory" }, {}, resolve);
    if (kept !== true) resolve(null);
  });
}
await new Promise((resolve) => setTimeout(resolve, 40));
const historyMessage = captured.find((m) => m.action === "browser_history");
check(
  "the history of the browser is handed over to the app",
  historyAnswer && historyAnswer.success === true &&
    !!historyMessage &&
    Array.isArray(historyMessage.entries) &&
    historyMessage.entries.length === 1 &&
    historyMessage.entries[0].url === "https://site.com/old-file.zip",
  JSON.stringify({ answer: historyAnswer, historyMessage })
);
downloadsHistory = [];

// 21. the new capture/panel settings are handed over to the app
settings.altClick = false;
settings.panel = true;
settings.notifyComplete = false;
settings.panelMaxLinks = 75;
settings.minImageKb = 250;
settings.imageExts = "jpg png webp";
settings.preferWebsocket = false;
settings.captureDelayMs = 900;
settings.sendReferrer = false;
settings.captureLocal = true;
captured.length = 0;
for (const listener of listeners.runtime) {
  await new Promise((resolve) => {
    const kept = listener({ action: "saveSettings", settings: { ...settings } }, {}, resolve);
    if (kept !== true) resolve(null);
  });
}
await new Promise((resolve) => setTimeout(resolve, 60));
const advanced = captured.find((m) => m.action === "set_settings");
check(
  "the advanced settings reach the app",
  !!advanced &&
    advanced.settings.altClick === false &&
    advanced.settings.panelMaxLinks === 75 &&
    advanced.settings.minImageKb === 250 &&
    advanced.settings.imageExts === "jpg png webp" &&
    advanced.settings.preferWebsocket === false &&
    advanced.settings.captureDelayMs === 900 &&
    advanced.settings.sendReferrer === false &&
    advanced.settings.captureLocal === true,
  JSON.stringify(advanced && advanced.settings)
);

// 22. the content script receives the new rules
let rulesAnswer = null;
for (const listener of listeners.runtime) {
  rulesAnswer = await new Promise((resolve) => {
    const kept = listener({ action: "getCaptureRules" }, {}, resolve);
    if (kept !== true) resolve(null);
  });
}
check(
  "the capture rules carry the new settings",
  rulesAnswer &&
    rulesAnswer.success === true &&
    rulesAnswer.rules.altClick === false &&
    rulesAnswer.rules.panel === true &&
    rulesAnswer.rules.panelMaxLinks === 75 &&
    rulesAnswer.rules.minImageKb === 250 &&
    rulesAnswer.rules.imageExts === "jpg png webp" &&
    rulesAnswer.rules.captureLocal === true,
  JSON.stringify(rulesAnswer && rulesAnswer.rules)
);

// 23. the "Settings" button opens the one settings page — in the app
captured.length = 0;
let settingsAnswer = null;
for (const listener of listeners.runtime) {
  settingsAnswer = await new Promise((resolve) => {
    const kept = listener({ action: "openSettings" }, {}, resolve);
    if (kept !== true) resolve(null);
  });
}
await new Promise((resolve) => setTimeout(resolve, 40));
check(
  "the extension opens the settings in the app",
  settingsAnswer && settingsAnswer.success === true &&
    captured.some((m) => m.action === "open_browser_settings"),
  JSON.stringify({ answer: settingsAnswer, captured })
);

// 24. the "Grab this page" button drives the app's page grabber
tabsQueryResult = [{ id: 7, url: "https://gallery.test/album" }];
captured.length = 0;
let grabAnswer = null;
for (const listener of listeners.runtime) {
  grabAnswer = await new Promise((resolve) => {
    const kept = listener({ action: "grabPage" }, {}, resolve);
    if (kept !== true) resolve(null);
  });
}
await new Promise((resolve) => setTimeout(resolve, 40));
const grabMessage = captured.find((m) => m.action === "grab_page");
check(
  "the extension sends the page to the app's grabber",
  grabAnswer && grabAnswer.success === true && !!grabMessage &&
    grabMessage.url === "https://gallery.test/album",
  JSON.stringify({ answer: grabAnswer, grabMessage })
);
tabsQueryResult = [];

// 25. the category of the app is used for captures
captured.length = 0;
await new Promise((resolve) => {
  const listener = listeners.runtime[0];
  listener({ action: "setCategory", category: "Video" }, {}, resolve);
});
for (const listener of listeners.runtime) {
  await new Promise((resolve) => {
    const kept = listener({ action: "downloadLink", url: "https://site.test/clip.mp4", filename: "clip.mp4" }, {}, resolve);
    if (kept !== true) resolve(null);
  });
}
await new Promise((resolve) => setTimeout(resolve, 50));
const categorized = captured.find((m) => m.action === "download" && m.url === "https://site.test/clip.mp4");
check(
  "the chosen category is sent with the download",
  !!categorized && categorized.category === "Video",
  JSON.stringify(categorized)
);

// 26. the popup can control a download of the app
captured.length = 0;
let actionAnswer = null;
for (const listener of listeners.runtime) {
  actionAnswer = await new Promise((resolve) => {
    const kept = listener({ action: "downloadAction", downloadAction: "pause", id: 12 }, {}, resolve);
    if (kept !== true) resolve(null);
  });
}
await new Promise((resolve) => setTimeout(resolve, 40));
check(
  "the popup pauses a download in the app",
  actionAnswer && actionAnswer.success === true &&
    captured.some((m) => m.action === "pause" && m.id === 12),
  JSON.stringify({ answer: actionAnswer, captured })
);

// --- the report ------------------------------------------------------------

let failed = 0;
for (const result of results) {
  if (result.ok) {
    console.log("  ok   " + result.name);
  } else {
    failed++;
    console.log("  FAIL " + result.name + (result.detail ? "  " + result.detail : ""));
  }
}
console.log(`\n${results.length - failed}/${results.length} checks passed`);
process.exit(failed === 0 ? 0 : 1);
