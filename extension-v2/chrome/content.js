/* FlowGet integration — content script: the "Download this video" button, the
 * Alt+click takeover and the helpers the popup asks for.
 *
 * It never decides alone: everything is handed to the background script, which
 * talks to the app.
 */
"use strict";

/* global chrome */

var FG_BUTTON_ID = "flowget-media-button";
var lastHoveredLink = null;
var mediaSeen = new Map(); // url -> { url, kind, title, at }

/* ------------------------------------------------------------ link helpers */

document.addEventListener(
  "mouseover",
  function (event) {
    var anchor = event.target && event.target.closest ? event.target.closest("a[href]") : null;
    if (anchor) lastHoveredLink = anchor.href;
  },
  true
);

document.addEventListener(
  "click",
  function (event) {
    if (!event.altKey) return;
    var anchor = event.target && event.target.closest ? event.target.closest("a[href]") : null;
    if (!anchor || !anchor.href) return;
    if (!/^https?:/i.test(anchor.href)) return;
    event.preventDefault();
    event.stopPropagation();
    chrome.runtime.sendMessage(
      { action: "capture", url: anchor.href, filename: nameOf(anchor.href) },
      function () {}
    );
  },
  true
);

function nameOf(url) {
  try {
    var name = decodeURIComponent(new URL(url).pathname.split("/").pop() || "");
    return name || "";
  } catch (_) {
    return "";
  }
}

function send(message) {
  return new Promise(function (resolve) {
    try {
      chrome.runtime.sendMessage(message, function (answer) {
        resolve(answer || null);
      });
    } catch (_) {
      resolve(null);
    }
  });
}

/* ------------------------------------------------------------- the button */

function isVideo(element) {
  return element && element.tagName === "VIDEO";
}

function attachButton(video) {
  if (video.dataset.flowget === "1") return;
  video.dataset.flowget = "1";

  var host = document.createElement("div");
  host.id = FG_BUTTON_ID + "-" + Math.random().toString(36).slice(2, 8);
  host.style.cssText = "position:absolute;z-index:2147483647;pointer-events:none;";
  var shadow = host.attachShadow({ mode: "open" });
  var button = document.createElement("button");
  button.type = "button";
  button.title = "Download this video with FlowGet";
  button.style.cssText = [
    "all:unset",
    "cursor:pointer",
    "pointer-events:auto",
    "display:flex",
    "align-items:center",
    "gap:6px",
    "padding:7px 11px",
    "border-radius:8px",
    "background:rgba(18,22,28,.86)",
    "color:#fff",
    "font:600 12px/1 system-ui,Segoe UI,sans-serif",
    "box-shadow:0 6px 18px rgba(0,0,0,.35)",
    "border:1px solid rgba(255,255,255,.16)",
    "transition:transform .12s ease, background .12s ease"
  ].join(";");
  button.innerHTML =
    '<span style="display:inline-block;width:10px;height:10px;border-radius:3px;background:#3aa76d"></span>' +
    "Download this video";
  button.addEventListener("mouseenter", function () { button.style.background = "rgba(30,36,44,.94)"; });
  button.addEventListener("mouseleave", function () { button.style.background = "rgba(18,22,28,.86)"; });
  button.addEventListener("click", function (event) {
    event.preventDefault();
    event.stopPropagation();
    captureVideo(video);
  });

  shadow.appendChild(button);
  document.documentElement.appendChild(host);

  function place() {
    var rect = video.getBoundingClientRect();
    var visible = rect.width > 120 && rect.height > 80 && rect.bottom > 0 && rect.top < window.innerHeight;
    host.style.display = visible ? "block" : "none";
    host.style.left = rect.left + window.scrollX + 12 + "px";
    host.style.top = rect.top + window.scrollY + 12 + "px";
  }
  video.addEventListener("mouseenter", place);
  video.addEventListener("mouseleave", function () { host.style.display = "none"; });
  window.addEventListener("scroll", place, { passive: true });
}

function captureVideo(video) {
  var sources = [];
  if (video.currentSrc) sources.push(video.currentSrc);
  if (video.src) sources.push(video.src);
  Array.prototype.forEach.call(video.querySelectorAll("source"), function (source) {
    if (source.src) sources.push(source.src);
  });
  var url = sources.find(function (value) { return /^https?:/i.test(value); });
  if (!url) {
    var stream = bestStreamForPage();
    if (stream) url = stream.url;
  }
  if (!url) {
    chrome.runtime.sendMessage({ action: "captureMedia" }, function () {});
    return;
  }
  chrome.runtime.sendMessage(
    {
      action: "capture",
      url: url,
      filename: nameOf(url) || (document.title ? document.title.slice(0, 80) + ".mp4" : "")
    },
    function () {}
  );
}

/* ------------------------------------------------- network-visible streams */

function watchPerformance() {
  try {
    var entries = performance.getEntriesByType("resource") || [];
    for (var i = 0; i < entries.length; i++) {
      var url = entries[i].name;
      if (!/\.(m3u8|mpd)(\?|$)/i.test(url)) continue;
      var kind = /\.mpd(\?|$)/i.test(url) ? "dash" : "hls";
      mediaSeen.set(url, { url: url, kind: kind, title: document.title, at: Date.now() });
    }
  } catch (_) {}
}

function bestStreamForPage() {
  watchPerformance();
  var list = Array.from(mediaSeen.values()).sort(function (a, b) { return b.at - a.at; });
  return list[0] || null;
}

function collectMedia() {
  var items = [];
  watchPerformance();
  mediaSeen.forEach(function (entry) {
    items.push({ url: entry.url, kind: entry.kind, stream: { kind: entry.kind, manifestUrl: entry.url }, filename: "" });
  });
  var videos = document.querySelectorAll("video");
  Array.prototype.forEach.call(videos, function (video) {
    var src = video.currentSrc || video.src;
    if (src && /^https?:/i.test(src) && !items.some(function (i) { return i.url === src; })) {
      items.push({ url: src, kind: "file", filename: nameOf(src), stream: null });
    }
  });
  return items;
}

/* ------------------------------------------------------------------ answers */

chrome.runtime.onMessage.addListener(function (message, sender, sendResponse) {
  switch (message && message.action) {
    case "getMedia":
      sendResponse({ items: collectMedia() });
      return true;
    case "getLinkAtCursor":
      sendResponse({ url: lastHoveredLink || "" });
      return true;
    case "getImages": {
      var images = [];
      var all = document.images || [];
      for (var k = 0; k < all.length; k++) {
        var image = all[k];
        var src = image.currentSrc || image.src;
        if (!src || !/^https?:/i.test(src)) continue;
        var box = image.getBoundingClientRect();
        images.push({
          url: src,
          name: nameOf(src.split("?")[0]) || "",
          width: Math.round(image.naturalWidth || box.width || 0),
          height: Math.round(image.naturalHeight || box.height || 0),
          // Only a page that loaded the image can say its size: 0 means
          // "unknown", and `pickImages` says yes when it cannot know.
          bytes: 0
        });
      }
      sendResponse({ items: images });
      return true;
    }
    case "getPageLinks": {
      // The cap of the panel is a setting in the app (`panel_max_links`); a
      // page with a thousand links must not send all of them.
      var cap = Math.max(10, Math.min(500, Number(message.limit) || 60));
      var links = [];
      var anchors = document.querySelectorAll("a[href]");
      for (var i = 0; i < anchors.length && links.length < cap; i++) {
        var href = anchors[i].href;
        if (!/^https?:/i.test(href)) continue;
        if (!/\.(zip|rar|7z|tar|gz|iso|exe|msi|apk|pdf|docx?|xlsx?|pptx?|mp4|mkv|avi|mov|webm|mp3|m4a|flac|wav)$/i.test(href)) continue;
        links.push({ url: href, name: nameOf(href) });
      }
      sendResponse({ items: links });
      return true;
    }
    case "getSelectionLinks": {
      var text = String(window.getSelection ? window.getSelection().toString() : "");
      var found = text.match(/https?:\/\/[^\s"'<>]+/g) || [];
      sendResponse({ urls: Array.from(new Set(found)).slice(0, 100) });
      return true;
    }
    default:
      return false;
  }
});

/* -------------------------------------------------------------------- boot */

function boot() {
  Array.prototype.forEach.call(document.querySelectorAll("video"), attachButton);
  var observer = new MutationObserver(function (mutations) {
    mutations.forEach(function (mutation) {
      Array.prototype.forEach.call(mutation.addedNodes || [], function (node) {
        if (node.nodeType !== 1) return;
        if (isVideo(node)) attachButton(node);
        if (node.querySelectorAll) {
          Array.prototype.forEach.call(node.querySelectorAll("video"), attachButton);
        }
      });
    });
  });
  observer.observe(document.documentElement, { childList: true, subtree: true });

  // The first page a media stream appears on is captured early: the panel then
  // has the manifest even when the player hides it.
  setInterval(watchPerformance, 4000);
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", boot, { once: true });
} else {
  boot();
}
