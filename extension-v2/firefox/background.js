/* FlowGet integration — the background logic shared by Chrome/Edge (MV3
 * service worker) and Firefox (MV2 background page).
 *
 * The rule of this file: never let the browser keep a copy of a download the
 * app accepted, and never lose a capture when the app is closed.
 */
"use strict";

/* global FG, chrome */

var runtime = null;
var lastError = "";
var connected = false;

function api() {
  // Firefox exposes `browser.*` with promises; Chrome exposes `chrome.*` with
  // callbacks. Both have `chrome.*`, so everything is written with callbacks.
  return typeof browser !== "undefined" && browser.runtime ? browser : chrome;
}

function isFirefox() {
  return typeof browser !== "undefined" && !!browser.runtime;
}

/* ------------------------------------------------------------------ storage */

function makeStorage() {
  var area = (chrome.storage && chrome.storage.session) || chrome.storage.local;
  return {
    get: function (keys) {
      return new Promise(function (resolve) {
        area.get(keys, function (data) { resolve(data || {}); });
      });
    },
    set: function (key, value) {
      return new Promise(function (resolve) {
        var patch = {};
        patch[key] = value;
        area.set(patch, function () { resolve(true); });
      });
    }
  };
}

/* --------------------------------------------------------------- transport */

function sendNative(message) {
  return new Promise(function (resolve, reject) {
    var timer = setTimeout(function () {
      reject(new Error("the native host did not answer"));
    }, 8000);

    function done(response) {
      clearTimeout(timer);
      var error = chrome.runtime.lastError;
      if (error) {
        reject(new Error(error.message || String(error)));
        return;
      }
      resolve(response || null);
    }

    try {
      chrome.runtime.sendNativeMessage(FG.HOST, message, done);
    } catch (err) {
      clearTimeout(timer);
      reject(err);
    }
  });
}

/* ------------------------------------------------------------- the runtime */

function runtimeNow() {
  if (runtime) return runtime;
  runtime = FG.createRuntime({
    storage: makeStorage(),
    send: async function (payload) {
      var response = await sendNative(payload);
      connected = !!(response && response.status);
      if (response && response.message && response.status === "error") {
        lastError = response.message;
      }
      return response;
    },
    now: function () { return Date.now(); },
    notify: function (text) {
      try {
        chrome.notifications.create({
          type: "basic",
          iconUrl: "icons/icon48.png",
          title: "FlowGet",
          message: String(text)
        });
      } catch (_) { /* notifications are optional */ }
    }
  });
  return runtime;
}

async function refreshSettings() {
  var rt = runtimeNow();
  await rt.init();
  try {
    var answer = await sendNative({ action: "get_settings" });
    if (answer && answer.settings) {
      await rt.setSettings(answer.settings);
    }
  } catch (_) {
    // The app is closed: the cached settings stay in use.
  }
  return rt.settings;
}

/* ------------------------------------------------------------- the takeover */

/**
 * The downloads this extension is taking over, by Chrome's id.
 *
 * `onDeterminingFilename` fires right after `onCreated`, while the target
 * determiner waits for the callback. Chrome cannot open its Save As dialog
 * until that callback answers, so an item that is being taken over holds it
 * (and never calls it): the dialog never opens and the item is cancelled
 * under it. The map is pruned by the alarm below, so a service worker that
 * was killed mid-takeover does not hold an id for ever.
 */
var takingOver = {};

function holdFilename(item, suggest) {
  if (!item || takingOver[item.id] === undefined) return false;
  takingOver[item.id] = Date.now();
  // No `suggest()`: the callback stays pending, the dialog stays closed.
  return true;
}

if (chrome.downloads.onDeterminingFilename) {
  chrome.downloads.onDeterminingFilename.addListener(function (item, suggest) {
    holdFilename(item, suggest);
  });
}

/// The hold on the filename dialog is short-lived, but the copy itself is
/// still watched by `waitForDecision`: forgetting the hold after ten seconds
/// (a worker that was killed) must never cancel the browser's file, only let
/// Chrome name it if it ever needs to.
function pruneTakeovers() {
  var now = Date.now();
  for (var id in takingOver) {
    if (now - takingOver[id] > 10000) delete takingOver[id];
  }
}

/**
 * A download the browser started.
 *
 * The old rule was "never let the browser keep a copy of a download the app
 * accepted": it was paused and cancelled before the app was even asked, so a
 * download the user never approved was already gone from the browser. The
 * rule now is the opposite one: the browser's copy is paused and its Save As
 * dialog is held, the app is asked, and the copy is cancelled only when the
 * app answers that it fetches the file itself (`waitForDecision` below). A
 * capture that waits for the user leaves the browser's copy paused, so that a
 * "reject" in the app simply resumes it: the user never loses a file.
 *
 * Pausing synchronously (before any `await`) is still right: Chrome runs
 * target determination right after the item is created, and holding the
 * `onDeterminingFilename` callback (see `holdFilename`) keeps it from opening
 * its own Save As dialog while the app decides.
 */
function onDownloadCreated(item) {
  if (!item || !item.url) return;
  if (item.byExtensionId === chrome.runtime.id) return;
  var rt = runtimeNow();
  var decision = rt.shouldCapture(item);
  if (!decision.capture) return;

  // 1. Hold the browser's copy, do not cancel it yet. The old code paused and
  //    cancelled here, before the app was even asked: a capture was a theft,
  //    and a download the user had not approved was already erased from the
  //    browser. Now the copy is paused (it keeps its bytes and its progress),
  //    and it is cancelled only when the app answers that it started the file
  //    itself. A row waiting for approval leaves the browser's copy paused, so
  //    "reject" in the app still gives the user their file.
  takingOver[item.id] = Date.now();
  try { chrome.downloads.pause(item.id, function () { void chrome.runtime.lastError; }); } catch (_) {}

  // 2. hand the link to the app, with everything the session has.
  var capture = FG.buildCapture({
    url: item.finalUrl || item.url,
    // Chrome gives the whole path of the download: only the name travels.
    filename: FG.baseName(item.filename) || "",
    referrer: item.referrer || "",
    pageUrl: item.referrer || "",
    contentType: item.mime || "",
    contentLength: item.fileSize || item.totalBytes || 0,
    isMedia: decision.isMedia,
    stream: decision.stream ? { kind: decision.stream, manifestUrl: item.finalUrl || item.url } : null,
    via: "downloads",
    userAgent: navigator.userAgent,
    captureId: FG.makeCaptureId(item.url, item.id)
  });
  rt.enqueue(capture).then(function () {
    if (rt.settings.notifyComplete) notifyCaptured(capture);
  }).catch(function () {});

  // The app's answer decides what happens to the browser's copy. It arrives
  // as a status row (the same answer the queue already reads), so this is a
  // small watcher with a deadline: if the app is not there, the copy resumes
  // and the user keeps their download.
  waitForDecision(capture, item.id);
}

/** How long a paused browser copy waits for the app before it is resumed. */
const DECISION_WAIT_MS = 20000;

/** How often the row of the capture is read while a copy is held. */
const DECISION_POLL_MS = 2000;

/**
 * How long a copy is held for a capture the app has seen but has not answered
 * on. The user may leave the decision for hours: the browser's copy is the only
 * thing that keeps the download, so the hold is long by design.
 */
const DECISION_PENDING_LIMIT_MS = DECISION_WAIT_MS * 15;

/**
 * Watches the app's answer for one paused browser download.
 *
 * The answer is `FG.copyDecision(row)`:
 *   "wait"    the app is asking the user: the copy stays paused.
 *   "take"    the app owns the bytes: the copy is cancelled and erased.
 *   "release" the app said no: the copy is resumed, so the user keeps the file.
 *
 * Two deadlines keep this from holding a file for ever:
 *   - the app never answered at all (closed, or the host is gone): the copy is
 *     resumed after `DECISION_WAIT_MS`, so a download is never lost to a
 *     bridge that is not there;
 *   - the app saw the capture and still says "waiting" after
 *     `DECISION_PENDING_LIMIT_MS`: the app is not going to take it, so the
 *     browser gets the file back instead of holding it with no explanation.
 */
function waitForDecision(capture, downloadId) {
  var started = Date.now();
  var seen = false;
  var timer = setInterval(function () {
    // A copy that no longer exists (the user erased it, or it expired) needs
    // no decision: stop watching instead of resuming an id that is dead.
    chrome.downloads.search({ id: downloadId }, function (items) {
      void chrome.runtime.lastError;
      if (!items || !items.length) {
        clearInterval(timer);
        delete takingOver[downloadId];
        return;
      }
      appStatus().then(function (state) {
        if (!state.running) return;
        return sendNative({ action: "list" }).then(function (answer) {
          var rows = (answer && answer.downloads) || [];
          var row = null;
          for (var i = 0; i < rows.length; i++) {
            if (capture.captureId && rows[i].source_id === capture.captureId) { row = rows[i]; break; }
          }
          if (!row) return;
          seen = true;
          // The rule itself lives in core.js, where the tests can reach it:
          // one function, three answers, no fourth way for a file to vanish.
          var decision = FG.copyDecision(row);
          if (decision === "take") {
            // The app took this file: it is in the queue, or it was fetched,
            // or it failed while trying. In every one of those cases the
            // browser's paused copy is no longer the user's file, and keeping
            // it would download the same thing twice. (A "paused" row here is
            // a row the user stopped in the app: resuming the browser copy
            // would be a download they did not ask for.)
            try { chrome.downloads.cancel(downloadId, function () { void chrome.runtime.lastError; }); } catch (_) {}
            setTimeout(function () {
              try { chrome.downloads.erase({ id: downloadId }); } catch (_) {}
            }, 0);
            clearInterval(timer);
            delete takingOver[downloadId];
          } else if (decision === "release") {
            // Rejected or removed: no byte was ever written.
            resumeBrowserCopy(downloadId);
            clearInterval(timer);
          } else if (Date.now() - started > DECISION_PENDING_LIMIT_MS) {
            // Still asking the user: the copy stays paused, and the watcher
            // keeps waiting. A long wait is not a failure: the user may
            // approve the file an hour later, and the browser's copy is the
            // only thing that keeps the download from being lost. Fifteen
            // minutes with no answer means the app is not going to take it:
            // hand the file back to the browser rather than hold it for ever
            // with no window on screen to explain why.
            //
            // The waiting row goes with it. Leaving it would download the
            // same file twice the day the user pressed "Download" on a row
            // whose bytes the browser already fetched.
            sendNative({ action: "reject", id: row.id }).catch(function () {});
            resumeBrowserCopy(downloadId);
            clearInterval(timer);
          }
        }).catch(function () {});
      }).catch(function () {});
    });
    // The app was never reached at all (it is closed, or the host is gone):
    // after the deadline the browser gets its file back.
    if (!seen && Date.now() - started > DECISION_WAIT_MS) {
      clearInterval(timer);
      resumeBrowserCopy(downloadId);
    }
  }, DECISION_POLL_MS);
}

/**
 * Gives the paused browser copy back to the user.
 *
 * `resume` alone is not enough: the copy was paused before the app was asked,
 * so its progress is real; resuming continues it. The hold on the Save As
 * dialog is dropped too, so a later cancel cannot leave a dialog behind.
 */
function resumeBrowserCopy(downloadId) {
  try {
    chrome.downloads.resume(downloadId, function () { void chrome.runtime.lastError; });
  } catch (_) {}
  delete takingOver[downloadId];
}

function notifyCaptured(capture) {
  var name = capture.filename || capture.url;
  showBadge("ok");
  try {
    chrome.notifications.create({
      type: "basic",
      iconUrl: "icons/icon48.png",
      title: "FlowGet",
      message: "Captured: " + name
    });
  } catch (_) {}
}

function showBadge(kind) {
  if (!chrome.action && !chrome.browserAction) return;
  var target = chrome.action || chrome.browserAction;
  var text = kind === "ok" ? "\u2713" : "!";
  var color = kind === "ok" ? "#2c8b5a" : "#c03a2e";
  try {
    target.setBadgeBackgroundColor({ color: color });
    target.setBadgeText({ text: text });
    setTimeout(function () { target.setBadgeText({ text: "" }); }, 3000);
  } catch (_) {}
}

/* --------------------------------------------------------------- menus */

function buildMenus() {
  var rt = runtimeNow();
  var s = rt.settings;
  try { chrome.contextMenus.removeAll(); } catch (_) {}
  if (s.menuDownload) {
    chrome.contextMenus.create({ id: "fg-link", title: "Download link with FlowGet", contexts: ["link"] });
  }
  if (s.media) {
    chrome.contextMenus.create({ id: "fg-media", title: "Download this video with FlowGet", contexts: ["video", "audio", "page"] });
  }
  chrome.contextMenus.create({ id: "fg-open", title: "Open FlowGet", contexts: ["page"] });
}

function onMenuClicked(info, tab) {
  if (info.menuItemId === "fg-link" && info.linkUrl) {
    captureUrl(info.linkUrl, tab, { force: true, via: "menu" });
    return;
  }
  if (info.menuItemId === "fg-media" && tab && tab.id != null) {
    captureMediaOfTab(tab.id);
    return;
  }
  if (info.menuItemId === "fg-open") {
    openApp();
  }
}

/* -------------------------------------------------------------- the sniffer */

/**
 * The media a tab has requested, by tab id (Prism's sniffer, without the
 * TypeScript: `webRequest.onHeadersReceived` sees the manifest of a stream and
 * its content type, which the page hides).
 *
 * It is what makes "Download this video" work on the sites where the player
 * keeps its `.m3u8` in a blob: the content script only sees `<video src>`, the
 * background sees the request.
 */
var sniffed = {};
var requestHeaders = {};
/// The newest request id for an address (the download API gives no headers).
var requestUrls = {};

function sniffTab(tabId) {
  if (!sniffed[tabId]) sniffed[tabId] = [];
  return sniffed[tabId];
}

function rememberRequest(id, url, headers) {
  var referer = "";
  var origin = "";
  var cookie = "";
  for (var i = 0; i < (headers || []).length; i++) {
    var name = String(headers[i].name || "").toLowerCase();
    if (name === "referer") referer = headers[i].value || "";
    if (name === "origin") origin = headers[i].value || "";
    if (name === "cookie") cookie = headers[i].value || "";
  }
  requestHeaders[id] = { referer: referer, origin: origin, cookie: cookie, at: Date.now() };
  requestUrls[url] = id;
  // The map is small: a request older than a minute cannot be the one a
  // download is being made from.
  if (Object.keys(requestHeaders).length > 300) {
    var cutoff = Date.now() - 60000;
    for (var key in requestHeaders) {
      if (requestHeaders[key].at < cutoff) delete requestHeaders[key];
    }
    for (var address in requestUrls) {
      if (!requestHeaders[requestUrls[address]]) delete requestUrls[address];
    }
  }
}

function sniffHeaders(details) {
  if (!details || details.tabId < 0) return;
  if (details.statusCode < 200 || details.statusCode >= 300) return;
  var type = "";
  var length = 0;
  for (var i = 0; i < (details.responseHeaders || []).length; i++) {
    var name = String(details.responseHeaders[i].name || "").toLowerCase();
    if (name === "content-type") type = String(details.responseHeaders[i].value || "").toLowerCase();
    if (name === "content-length") length = Number(details.responseHeaders[i].value) || 0;
  }
  var url = details.url || "";
  var stream = /\.m3u8(\?|$)/i.test(url) ? "hls" : /\.mpd(\?|$)/i.test(url) ? "dash" : "";
  var mediaType = type.indexOf("video/") === 0 || type.indexOf("audio/") === 0;
  // A segment is not worth a row: only a file or a manifest is.
  var segment = /\.(ts|m4s|aac|mp4)(\?|$)/i.test(url) && !mediaType;
  if (!stream && !mediaType) return;
  if (segment) return;
  var list = sniffTab(details.tabId);
  for (var j = 0; j < list.length; j++) {
    if (list[j].url === url) return;
  }
  list.push({
    url: url,
    kind: stream || (mediaType ? "file" : "media"),
    mime: type.split(";")[0],
    size: length,
    documentUrl: details.documentUrl || details.initiator || "",
    at: Date.now()
  });
  if (list.length > 40) list.shift();
}

if (chrome.webRequest) {
  var sniffFilter = { urls: ["<all_urls>"], types: ["media", "xmlhttprequest", "other", "object", "main_frame", "sub_frame"] };
  chrome.webRequest.onHeadersReceived.addListener(sniffHeaders, sniffFilter, ["responseHeaders"]);
  var sendSpec = ["requestHeaders"];
  if (!isFirefox() && chrome.webRequest.OnSendHeadersOptions) {
    sendSpec.push("extraHeaders");
  }
  chrome.webRequest.onSendHeaders.addListener(function (details) {
    if (details && details.tabId >= 0) rememberRequest(details.requestId, details.url, details.requestHeaders);
  }, sniffFilter, sendSpec);
}

if (chrome.tabs && chrome.tabs.onRemoved) {
  chrome.tabs.onRemoved.addListener(function (tabId) { delete sniffed[tabId]; });
}
if (chrome.tabs && chrome.tabs.onUpdated) {
  chrome.tabs.onUpdated.addListener(function (tabId, change) {
    if (change && change.status === "loading") delete sniffed[tabId];
  });
}

/* --------------------------------------------------------- capture helpers */

async function captureUrl(url, tab, options) {
  var opts = options || {};
  var rt = runtimeNow();
  if (!url || !/^https?:/i.test(url)) {
    return { ok: false, message: "not a web link" };
  }
  var decision = rt.shouldCapture({ url: url }, { force: opts.force === true });
  // What the browser sent for this request (a cookie wall, a hotlink check)
  // is what the download needs to answer: the download API exposes no
  // headers, the sniffer does.
  var seen = opts.requestId ? requestHeaders[opts.requestId] : null;
  if (!seen && requestUrls[url]) {
    // The same address: the most recent request for it (kept by the sniffer)
    // is the one the page made.
    seen = requestHeaders[requestUrls[url]];
  }
  var capture = FG.buildCapture({
    url: url,
    filename: opts.filename || (FG.fileExtension(url) ? nameFromUrl(url) : ""),
    referrer: opts.referrer || (seen && seen.referer) || (tab && tab.url) || "",
    cookies: (seen && seen.cookie) || "",
    pageUrl: (tab && tab.url) || "",
    contentType: opts.contentType || "",
    contentLength: opts.contentLength || 0,
    isMedia: !!opts.isMedia || decision.isMedia,
    stream: opts.stream || null,
    pair: opts.pair || null,
    via: opts.via || "api",
    userAgent: navigator.userAgent,
    captureId: FG.makeCaptureId(url)
  });
  var queued = await rt.enqueue(capture);
  var flushed = await rt.flush();
  var delivered = flushed.delivered > 0 || queued.reason === "taken";
  return {
    ok: delivered,
    queued: queued.queued,
    capture_id: capture.capture_id,
    duplicate: queued.reason === "taken" || queued.reason === "in-queue",
    message: delivered ? "" : "the app did not take the link"
  };
}

function nameFromUrl(url) {
  try {
    var name = decodeURIComponent(new URL(url).pathname.split("/").pop() || "");
    return name || "download.bin";
  } catch (_) {
    return "download.bin";
  }
}

async function captureMediaOfTab(tabId) {
  var media = [];
  try {
    var answer = await chrome.tabs.sendMessage(tabId, { action: "getMedia" });
    if (answer && Array.isArray(answer.items)) media = answer.items;
  } catch (_) { /* no content script on that page */ }
  // The requests the browser saw are the second source, and on the sites that
  // hide their manifest in a blob they are the only one.
  var seen = sniffTab(tabId);
  for (var index = 0; index < seen.length; index++) {
    var entry = seen[index];
    var known = false;
    for (var j = 0; j < media.length; j++) if (media[j].url === entry.url) known = true;
    if (known) continue;
    media.push({
      url: entry.url,
      kind: entry.kind,
      filename: "",
      stream: entry.kind === "hls" || entry.kind === "dash"
        ? { kind: entry.kind, manifestUrl: entry.url }
        : null
    });
  }

  if (!media.length) {
    var tab = await new Promise(function (resolve) { chrome.tabs.get(tabId, resolve); });
    if (tab && tab.url && /youtube\.com\/watch/i.test(tab.url)) {
      var resolved = await resolveYouTube(tab.url);
      if (resolved) {
        return captureUrl(resolved.pair.videoUrl, tab, {
          force: true, isMedia: true, via: "youtube", pair: resolved.pair, filename: resolved.name
        });
      }
    }
    showBadge("!");
    return { ok: false, message: "no video found on this page" };
  }
  var first = media[0];
  var tabInfo = await new Promise(function (resolve) { chrome.tabs.get(tabId, resolve); });
  return captureUrl(first.url, tabInfo, {
    force: true,
    isMedia: true,
    via: "panel",
    filename: first.filename || "",
    stream: first.stream || null,
    pair: first.pair || null
  });
}

/* ---------------------------------------------------------------- images  */

/**
 * "Download all images": the visible images of the tab, filtered by the two
 * settings of the app (`minImageKb`, `imageExts`), sent one by one. The count
 * of what was taken and what was skipped comes back to the popup.
 */
async function captureImagesOfTab(tabId) {
  if (!tabId) return { ok: false, message: "no tab" };
  var settings = runtimeNow().settings || {};
  var answer;
  try {
    answer = await chrome.tabs.sendMessage(tabId, { action: "getImages" });
  } catch (err) {
    return { ok: false, message: "the page cannot be read (reload it)" };
  }
  var picked = FG.pickImages((answer && answer.items) || [], settings);
  var tab = await new Promise(function (resolve) { chrome.tabs.get(tabId, resolve); });
  var added = 0;
  for (var i = 0; i < picked.length; i++) {
    var result = await captureUrl(picked[i].url, tab, {
      force: true,
      isMedia: true,
      via: "images",
      filename: picked[i].name
    });
    if (result.ok) added++;
  }
  return { ok: added > 0, added: added, total: picked.length, message: added + " of " + picked.length + " images sent" };
}

/* --------------------------------------------------------------- YouTube  */

/**
 * Reads the watch page and returns the best formats that carry a plain URL.
 * Formats that only carry `signatureCipher` need the player script to be
 * deciphered; those are reported as unsupported instead of being downloaded
 * broken.
 */
async function resolveYouTube(watchUrl) {
  try {
    var response = await fetch(watchUrl, { credentials: "include" });
    var html = await response.text();
    var match = html.match(/ytInitialPlayerResponse\s*=\s*(\{.+?\})\s*;\s*(?:var|<\/script>)/s);
    if (!match) return null;
    var data = JSON.parse(match[1]);
    var streaming = data.streamingData || {};
    var formats = (streaming.formats || []).filter(function (f) { return f && f.url; });
    var adaptive = (streaming.adaptiveFormats || []).filter(function (f) { return f && f.url; });
    var title = (data.videoDetails && data.videoDetails.title) || "video";
    var safe = title.replace(/[\\/:*?"<>|]+/g, "_").slice(0, 100);

    if (formats.length) {
      var best = formats.sort(function (a, b) { return (b.height || 0) - (a.height || 0); })[0];
      return { pair: { videoUrl: best.url, audioUrl: "", name: safe }, name: safe + ".mp4" };
    }
    var videos = adaptive.filter(function (f) { return String(f.mimeType || "").indexOf("video/") === 0; });
    var audios = adaptive.filter(function (f) { return String(f.mimeType || "").indexOf("audio/") === 0; });
    if (!videos.length || !audios.length) return null;
    videos.sort(function (a, b) { return (b.height || 0) - (a.height || 0); });
    audios.sort(function (a, b) { return (b.bitrate || 0) - (a.bitrate || 0); });
    return {
      pair: { videoUrl: videos[0].url, audioUrl: audios[0].url, name: safe },
      name: safe + ".mp4"
    };
  } catch (_) {
    return null;
  }
}

/* ------------------------------------------------------------------- app  */

async function openApp() {
  try {
    await sendNative({ action: "show" });
    return true;
  } catch (err) {
    chrome.tabs.create({ url: "https://github.com/zougar99/flowget" });
    return false;
  }
}

async function appStatus() {
  try {
    var answer = await sendNative({ action: "status" });
    connected = !!(answer && answer.status === "ok");
    return { running: connected, answer: answer };
  } catch (err) {
    connected = false;
    lastError = String(err.message || err);
    return { running: false, answer: null, error: lastError };
  }
}

/* -------------------------------------------------------------- lifecycle */

async function start() {
  var rt = runtimeNow();
  await rt.init();
  await refreshSettings();
  buildMenus();
  // A periodic flush keeps a capture that arrived while the app was closed.
  try {
    if (chrome.alarms) {
      chrome.alarms.create("fg-flush", { periodInMinutes: 1 });
    }
  } catch (_) {}
  rt.flush().catch(function () {});
}

chrome.runtime.onInstalled.addListener(function () { start(); });
chrome.runtime.onStartup.addListener(function () { start(); });
if (chrome.alarms) {
  chrome.alarms.onAlarm.addListener(function (alarm) {
    if (alarm && alarm.name === "fg-flush") {
      pruneTakeovers();
      runtimeNow().flush().catch(function () {});
    }
  });
}
chrome.downloads.onCreated.addListener(onDownloadCreated);
chrome.contextMenus.onClicked.addListener(onMenuClicked);

chrome.runtime.onMessage.addListener(function (message, sender, sendResponse) {
  var action = message && message.action;
  (async function () {
    var rt = runtimeNow();
    switch (action) {
      case "status":
        return appStatus();
      case "getSettings":
        return { settings: await refreshSettings() };
      case "setSettings":
        await rt.setSettings(message.settings || {});
        await sendNative({ action: "set_settings", settings: message.settings || {} }).catch(function () {});
        buildMenus();
        return { ok: true, settings: rt.settings };
      case "capture":
        return captureUrl(message.url, sender && sender.tab, { force: true, via: "api", filename: message.filename });
      case "captureMedia":
        return captureMediaOfTab(sender && sender.tab ? sender.tab.id : message.tabId);
      case "captureImages":
        return captureImagesOfTab(sender && sender.tab ? sender.tab.id : message.tabId);
      case "captureSelection": {
        var urls = Array.isArray(message.urls) ? message.urls : [];
        var added = 0;
        for (var i = 0; i < urls.length; i++) {
          var result = await captureUrl(urls[i], sender && sender.tab, { force: true, via: "selection" });
          if (result.ok) added++;
        }
        return { ok: true, added: added, total: urls.length };
      }
      case "openApp":
        return { ok: await openApp() };
      case "list": {
        try {
          return await sendNative({ action: "list" });
        } catch (err) {
          return { status: "error", downloads: [], message: String(err.message || err) };
        }
      }
      case "approve":
      case "reject": {
        // The answer of the user to a capture, from the popup. It is the same
        // native command the app's own banner and `flowget approve` send.
        try {
          return await sendNative({ action: action, id: message.id });
        } catch (err) {
          return { status: "error", message: String(err.message || err) };
        }
      }
      case "flush":
        return rt.flush();
      case "debug":
        return { queue: rt.debug(), settings: rt.settings, connected: connected, error: lastError };
      default:
        return { ok: false, message: "unknown action: " + action };
    }
  })().then(function (result) {
    sendResponse(result || { ok: true });
  }).catch(function (err) {
    sendResponse({ ok: false, message: String((err && err.message) || err) });
  });
  return true; // the answer is asynchronous
});
