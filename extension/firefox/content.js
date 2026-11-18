// FlowGet browser extension — content script.
//
// It runs on every page and does these things:
//   * it tells the background which link was clicked, so the app can take it
//     over (the background service worker sleeps when the browser is idle —
//     a message from the page always wakes it up);
//   * it reports the media elements of the page (<video>, <audio>), so the
//     app can be pointed at the real stream;
//   * it draws the panel of FlowGet in the corner of the page: the files of
//     the page that can be downloaded, and the links the user selects with
//     the mouse (the method of the browser integration module);
//   * it puts the "Download this video" button over the video of the page
//     (the MP4 / audio menu of FlowGet), so a video is one click away.

let lastHoveredLink = null;
let captureRules = {
  enabled: false,
  fileTypes: [],
  excludedSites: [],
  running: false,
  videoButton: true,
  askBeforeDownload: true,
  altClick: true,
  panel: true,
  panelMaxLinks: 50,
  minImageKb: 100,
  imageExts: "jpg jpeg png gif webp bmp svg avif tif tiff ico",
  captureLocal: false
};
let rulesLoadedAt = 0;

// --- the rules of the app --------------------------------------------------

function refreshRules() {
  return new Promise((resolve) => {
    chrome.runtime.sendMessage({ action: "getCaptureRules" }, (response) => {
      if (chrome.runtime.lastError || !response || !response.success) {
        resolve(captureRules);
        return;
      }
      captureRules = response.rules || captureRules;
      rulesLoadedAt = Date.now();
      resolve(captureRules);
    });
  });
}

function extensionOf(url) {
  try {
    const path = new URL(url, location.href).pathname;
    const name = path.split("/").pop() || "";
    const parts = name.split(".");
    if (parts.length < 2) return "";
    return parts.pop().toLowerCase();
  } catch (e) {
    return "";
  }
}

function filenameOf(url) {
  try {
    const path = new URL(url, location.href).pathname;
    return decodeURIComponent(path.split("/").pop() || "");
  } catch (e) {
    return "";
  }
}

function isExcluded(url) {
  try {
    const host = new URL(url, location.href).hostname;
    for (const pattern of captureRules.excludedSites) {
      const regex = new RegExp(
        "^" + pattern.replace(/\./g, "\\.").replace(/\*/g, ".*") + "$",
        "i"
      );
      if (regex.test(host)) return true;
    }
  } catch (e) {
    /* an address we do not understand: let the browser have it */
  }
  return false;
}

function isLocalAddress(url) {
  try {
    const host = new URL(url, location.href).hostname.toLowerCase();
    if (
      host === "localhost" ||
      host === "127.0.0.1" ||
      host === "::1" ||
      host.endsWith(".local") ||
      host.endsWith(".localhost")
    ) return true;
    const p = host.split(".").map((n) => Number(n));
    if (p.length === 4 && p.every((n) => Number.isInteger(n))) {
      if (p[0] === 10 || p[0] === 127 || p[0] === 0) return true;
      if (p[0] === 192 && p[1] === 168) return true;
      if (p[0] === 172 && p[1] >= 16 && p[1] <= 31) return true;
      if (p[0] === 169 && p[1] === 254) return true;
    }
  } catch (e) { /* not a URL */ }
  return false;
}

function isCapturable(url) {
  if (!captureRules.enabled) return false;
  if (!url || url.startsWith("blob:") || url.startsWith("data:")) return false;
  if (captureRules.captureLocal !== true && isLocalAddress(url)) return false;
  const extension = extensionOf(url);
  if (!extension) return false;
  if (!captureRules.fileTypes.includes(extension)) return false;
  if (isExcluded(url)) return false;
  return true;
}

// --- the small messages of the page ----------------------------------------
//
// A toast says what happened. The user must never be left with nothing: a
// click that the app does not take over always falls back to the browser.

const TOAST_CSS = `
:host { all: initial; }
.toast {
  position: fixed; left: 50%; bottom: 22px; transform: translate(-50%, 12px);
  z-index: 2147483647; max-width: min(460px, 86vw); padding: 10px 14px;
  border-radius: 10px; background: #151b26; color: #e8edf6;
  font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
  font-size: 12.5px; font-weight: 600; line-height: 1.4; text-align: center;
  border: 1px solid #2a3446; box-shadow: 0 12px 30px rgba(0, 0, 0, 0.4);
  opacity: 0; pointer-events: none; direction: ltr;
  transition: opacity 0.18s ease, transform 0.18s ease;
}
.toast.show { opacity: 1; transform: translate(-50%, 0); }
.toast.ok { border-color: #2c8b5a; }
.toast.warn { border-color: #c07a2e; }
`;

let toast = null;

function buildToast() {
  if (toast) return toast;
  if (window.top !== window) return null;
  if (!document.documentElement) return null;

  const host = document.createElement("div");
  host.id = "flowget-toast-host";
  const root = host.attachShadow({ mode: "open" });
  const style = document.createElement("style");
  style.textContent = TOAST_CSS;
  root.appendChild(style);
  const box = document.createElement("div");
  box.className = "toast";
  root.appendChild(box);
  document.documentElement.appendChild(host);
  toast = { host, root, box, timer: null };
  return toast;
}

function showToast(text, kind) {
  const built = buildToast();
  if (!built) return;
  built.box.textContent = text;
  built.box.className = "toast show" + (kind ? " " + kind : "");
  clearTimeout(built.timer);
  built.timer = setTimeout(() => {
    built.box.className = "toast" + (kind ? " " + kind : "");
  }, 3200);
}

/// Hands a link back to the browser when the app does not take it over.
function fallbackDownload(url, filename) {
  try {
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = filename || filenameOf(url) || "";
    anchor.rel = "noopener";
    anchor.style.display = "none";
    document.documentElement.appendChild(anchor);
    anchor.click();
    setTimeout(() => {
      try {
        anchor.remove();
      } catch (e) {
        /* the page removed it already */
      }
    }, 1000);
  } catch (e) {
    /* the browser will do nothing, but the page is still alive */
  }
}

/// Sends links to the background and waits for its answer.
function sendLinks(links) {
  return new Promise((resolve) => {
    if (!links || !links.length) {
      resolve({ success: false, added: 0, failed: 0 });
      return;
    }

    let settled = false;
    const finish = (result) => {
      if (settled) return;
      settled = true;
      resolve(result);
    };
    const timer = setTimeout(
      () => finish({ success: false, added: 0, failed: links.length, timeout: true }),
      8000
    );

    try {
      chrome.runtime.sendMessage(
        {
          action: "downloadLinks",
          links: links.map((link) => ({
            url: link.url,
            filename: link.filename || "",
            referrer: link.referrer || location.href,
            isMedia: !!link.isMedia
          }))
        },
        (response) => {
          clearTimeout(timer);
          if (chrome.runtime.lastError) {
            finish({
              success: false,
              added: 0,
              failed: links.length,
              error: chrome.runtime.lastError.message
            });
            return;
          }
          if (response && response.success) {
            finish({
              success: true,
              added: response.added || links.length,
              failed: response.failed || 0
            });
          } else {
            finish({
              success: false,
              added: 0,
              failed: links.length,
              error: (response && response.error) || "not accepted"
            });
          }
        }
      );
    } catch (e) {
      clearTimeout(timer);
      finish({ success: false, added: 0, failed: links.length, error: String(e) });
    }
  });
}

// --- the click on a link ----------------------------------------------------

document.addEventListener(
  "click",
  (event) => {
    const link = event.target && event.target.closest
      ? event.target.closest("a[href]")
      : null;
    if (!link) return;
    const url = link.href;
    if (!url || url.startsWith("blob:") || url.startsWith("data:")) return;
    if (!isCapturable(url)) return;

    // The app is not running: the browser downloads it, as it always did.
    // A click is never swallowed.
    if (!captureRules.running) return;

    // Alt + click: the user asks for this file, the way FlowGet does it. The
    // app takes it over when it is running. The user can turn this off.
    if (captureRules.altClick === false) return;
    if (!event.altKey) return;

    // The app takes the file over: the browser must not download it again.
    event.preventDefault();
    event.stopPropagation();
    const filename = link.getAttribute("download") || filenameOf(url);
    sendLinks([{ url: url, filename: filename }]).then((result) => {
      if (result.success) {
        showToast(
          captureRules.askBeforeDownload
            ? "Opening the file info window in FlowGet"
            : "Sent to FlowGet",
          "ok"
        );
        return;
      }
      showToast("FlowGet is not running - downloading in the browser", "warn");
      fallbackDownload(url, filename);
    });
  },
  true
);

// --- the media elements of the page ----------------------------------------

const reported = new Set();

/// The media of the page, in the order they were found.
const mediaList = [];

function reportMedia(element) {
  const kind = element.tagName === "AUDIO" ? "audio" : "video";
  let url = element.currentSrc || element.src || "";
  if (!url) {
    const source = element.querySelector("source[src]");
    if (source) url = source.src;
  }
  if (!url || url.startsWith("blob:") || url.startsWith("data:")) return;
  if (reported.has(url)) return;
  reported.add(url);
  mediaList.push({ url: url, kind: kind, title: element.title || "" });
  try {
    chrome.runtime.sendMessage(
      { action: "mediaFound", url: url, kind: kind },
      () => void chrome.runtime.lastError
    );
  } catch (e) {
    /* the extension was reloaded */
  }
  refreshPanel();
}

function scanMedia() {
  try {
    document
      .querySelectorAll("video,audio,object,embed")
      .forEach(reportMedia);
  } catch (e) {
    /* the page is not ready */
  }
}

// The page changes all the time: watch for new elements.
try {
  const observer = new MutationObserver(() => {
    scanMedia();
    scheduleVideoButton();
  });
  observer.observe(document.documentElement, { childList: true, subtree: true });
} catch (e) {
  /* a page without a document element yet */
}
document.addEventListener("play", () => {
  scanMedia();
  scheduleVideoButton();
}, true);
document.addEventListener("loadedmetadata", scheduleVideoButton, true);
window.addEventListener("load", () => {
  scanMedia();
  scheduleVideoButton();
});
window.addEventListener("resize", scheduleVideoButton);
window.addEventListener("scroll", scheduleVideoButton, true);
scanMedia();

// --- the link under the mouse ----------------------------------------------

function getLinkUnderCursor(x, y) {
  const element = document.elementFromPoint(x, y);
  if (!element) return null;

  let link = element.closest("a[href]");
  if (link && link.href) {
    return link.href;
  }

  if (element.tagName === "VIDEO" || element.tagName === "AUDIO") {
    return element.currentSrc || element.src;
  }

  if (element.tagName === "SOURCE") {
    return element.src;
  }

  if (element.tagName === "IMG") {
    return element.currentSrc || element.src;
  }

  return null;
}

document.addEventListener("mousemove", (e) => {
  const link = getLinkUnderCursor(e.clientX, e.clientY);
  lastHoveredLink = link;
  showHoverButton(link, e.clientX, e.clientY);
});

// --- the small button of the link -----------------------------------------
//
// The method of FlowGet: a little button appears next to the link the mouse is
// on, and one click sends the file to the app. The mark is the one of
// FlowGet (the blue square with the white arrow), not the one of another
// program.

const HOVER_CSS = `
:host { all: initial; }
.chip {
  position: fixed;
  z-index: 2147483647;
  width: 24px;
  height: 24px;
  border-radius: 6px;
  border: 1px solid rgba(255, 255, 255, 0.22);
  background: linear-gradient(135deg, #4f46e5 0%, #3a30c9 100%);
  box-shadow: 0 4px 12px rgba(20, 18, 70, 0.42);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  opacity: 0;
  transform: scale(0.8);
  transition: opacity 0.12s ease, transform 0.12s ease;
  pointer-events: none;
}
.chip.show { opacity: 1; transform: scale(1); pointer-events: auto; }
.chip:hover { background: linear-gradient(135deg, #5b52f0 0%, #4338ca 100%); }
.chip svg { width: 15px; height: 15px; fill: none; stroke: #ffffff; stroke-width: 2.2;
  stroke-linecap: round; stroke-linejoin: round; }
`;

let hoverButton = null;

function buildHoverButton() {
  if (hoverButton) return hoverButton;
  if (window.top !== window) return null;
  if (!document.documentElement) return null;
  const host = document.createElement("div");
  host.id = "flowget-hover-host";
  const root = host.attachShadow({ mode: "open" });
  const style = document.createElement("style");
  style.textContent = HOVER_CSS;
  root.appendChild(style);
  const chip = document.createElement("button");
  chip.className = "chip";
  chip.title = "Download this file with FlowGet";
  chip.innerHTML =
    '<svg viewBox="0 0 24 24"><path d="M12 4v11"/>' +
    '<path d="M7.5 11.5 12 16l4.5-4.5"/><path d="M5 19h14"/></svg>';
  root.appendChild(chip);
  document.documentElement.appendChild(host);
  hoverButton = { host: host, root: root, chip: chip };
  return hoverButton;
}

/// Shows the small button next to the link the mouse is on.
///
/// The link is the address of the link (the mouse is on it), the place of
/// the button is taken from the element that is under the mouse.
function showHoverButton(url, x, y) {
  const built = buildHoverButton();
  if (!built) return;
  if (!url || !isCapturable(url)) {
    built.chip.classList.remove("show");
    return;
  }
  // The button is put at the right of the link, a little above it.
  let left = x + 14;
  let top = y - 12;
  try {
    const element = document.elementFromPoint(x, y);
    const link = element ? element.closest("a[href]") : null;
    const rect = link ? link.getBoundingClientRect() : null;
    if (rect && rect.width > 0) {
      left = Math.min(rect.right + 4, window.innerWidth - 30);
      top = rect.top + Math.min(10, rect.height / 2);
    }
  } catch (e) {
    /* the page is not ready */
  }
  built.chip.style.left = Math.max(4, left) + "px";
  built.chip.style.top = Math.max(4, top) + "px";
  built.chip.classList.add("show");
  built.chip.onclick = (event) => {
    event.preventDefault();
    event.stopPropagation();
    const filename = filenameOf(url);
    built.chip.classList.remove("show");
    sendLinks([{ url: url, filename: filename }]).then((result) => {
      if (result.success) {
        showToast(
          captureRules.askBeforeDownload
            ? "Opening the file info window in FlowGet"
            : "Sent to FlowGet",
          "ok"
        );
      } else {
        showToast("FlowGet did not take this file", "warn");
      }
    });
  };
}

// --- the panel of FlowGet --------------------------------------------------
//
// A small button in the corner of the page. It opens a list of the files of
// the page that FlowGet can take over. It lives in a shadow root, so the
// style of the page cannot break it (and it cannot break the page).

const PANEL_CSS = `
:host { all: initial; }
.root {
  position: fixed;
  right: 18px;
  bottom: 18px;
  z-index: 2147483647;
  font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
  color: #e8edf6;
  direction: ltr;
}
.launcher {
  width: 46px;
  height: 46px;
  border-radius: 23px;
  border: none;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  background: linear-gradient(135deg, #2f7fe0 0%, #1f5fb0 100%);
  box-shadow: 0 6px 18px rgba(15, 40, 80, 0.35);
  transition: transform 0.15s ease, box-shadow 0.15s ease;
}
.launcher:hover { transform: translateY(-2px); box-shadow: 0 10px 22px rgba(15, 40, 80, 0.42); }
.launcher svg { width: 22px; height: 22px; fill: none; stroke: #ffffff; stroke-width: 2.2;
  stroke-linecap: round; stroke-linejoin: round; }
.launcher .badge {
  position: absolute; top: -4px; right: -4px; min-width: 20px; height: 20px;
  border-radius: 10px; background: #ff7a45; color: #fff; font-size: 11px;
  font-weight: 700; line-height: 20px; text-align: center; padding: 0 5px;
  box-shadow: 0 2px 6px rgba(0,0,0,0.3);
}
.panel {
  position: absolute; right: 0; bottom: 58px; width: 300px;
  background: #151b26; border: 1px solid #2a3446; border-radius: 14px;
  box-shadow: 0 18px 44px rgba(0,0,0,0.45); overflow: hidden;
  display: none;
}
.panel.open { display: block; }
.head {
  padding: 12px 14px 10px; border-bottom: 1px solid #262f40;
  display: flex; align-items: center; gap: 8px;
}
.head .dot { width: 8px; height: 8px; border-radius: 4px; background: #4c9aff; }
.head .title { font-size: 13px; font-weight: 700; letter-spacing: 0.2px; }
.head .sub { font-size: 11px; color: #8b97a8; margin-left: auto; }
.list { max-height: 250px; overflow-y: auto; }
.item {
  display: flex; align-items: center; gap: 9px; padding: 8px 12px;
  border-bottom: 1px solid #212a38; font-size: 12px;
}
.item:last-child { border-bottom: none; }
.item .kind {
  flex: none; font-size: 9.5px; font-weight: 700; letter-spacing: 0.4px;
  padding: 2px 5px; border-radius: 4px; background: #22304a; color: #7fb2ff;
}
.item .kind.video { background: #1d3a33; color: #5fd3ac; }
.item .kind.audio { background: #3a2a1d; color: #ffb26b; }
.item .name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.item .get {
  flex: none; border: none; cursor: pointer; border-radius: 6px;
  background: #2f7fe0; color: #fff; font-size: 11px; font-weight: 600;
  padding: 4px 9px;
}
.item .get:hover { background: #3f8cf0; }
.item .get:disabled { background: #2b3444; color: #6d7787; cursor: default; }
.empty { padding: 18px 14px; text-align: center; color: #7d8899; font-size: 11.5px; }
.foot { padding: 10px 12px; border-top: 1px solid #262f40; }
.all {
  width: 100%; border: none; cursor: pointer; border-radius: 9px; padding: 9px 0;
  background: linear-gradient(135deg, #2f7fe0 0%, #1f5fb0 100%); color: #fff;
  font-size: 12.5px; font-weight: 700;
}
.all:disabled { background: #2b3444; color: #6d7787; cursor: default; }
.all:hover:not(:disabled) { filter: brightness(1.12); }
.images {
  width: 100%; border: none; cursor: pointer; border-radius: 9px; padding: 8px 0;
  margin-top: 7px; background: #2b3444; color: #cfd8e6;
  font-size: 12px; font-weight: 600;
}
.images:disabled { background: #232b38; color: #6d7787; cursor: default; }
.images:hover:not(:disabled) { background: #354053; color: #fff; }
`;

let panel = null;
let panelOpen = false;

/// The links of the page that FlowGet can take over.
function collectLinks() {
  const links = [];
  const seen = new Set();
  let anchors = [];
  try {
    anchors = document.querySelectorAll("a[href]");
  } catch (e) {
    return links;
  }
  for (const anchor of anchors) {
    const url = anchor.href;
    if (!url || seen.has(url)) continue;
    if (!isCapturable(url)) continue;
    seen.add(url);
    const name = (anchor.textContent || "").trim().replace(/\s+/g, " ");
    links.push({
      url: url,
      kind: "file",
      title: name.length > 2 ? name.slice(0, 70) : url.split("/").pop()
    });
  }
  return links;
}

/// The pictures of the page.
///
/// The way FlowGet does it: a gallery can be downloaded as a whole. Only the
/// pictures that are big enough are taken, so the small marks of the page
/// are left out.
function collectImages() {
  const links = [];
  const seen = new Set();
  let pictures = [];
  try {
    pictures = document.querySelectorAll("img");
  } catch (e) {
    return links;
  }
  const configured = captureRules.imageExts || "jpg jpeg png gif webp bmp svg avif tif tiff ico";
  const imageExts = new Set(String(configured).toLowerCase().split(/[^a-z0-9]+/).filter(Boolean));
  const minKb = Number(captureRules.minImageKb) || 0;
  for (const picture of pictures) {
    const url = picture.currentSrc || picture.src || "";
    if (!url || url.startsWith("data:") || url.startsWith("blob:")) continue;
    if (seen.has(url)) continue;
    // A very small picture is a mark of the page, not a file to download.
    const width = picture.naturalWidth || picture.width || 0;
    const height = picture.naturalHeight || picture.height || 0;
    if (width && height && (width < 120 || height < 120)) continue;
    // The user can raise the smallest image that is collected. The byte size
    // is not known before the download, so it is estimated from the pixels.
    if (minKb > 0 && width && height && (width * height * 4) / 1024 < minKb) continue;
    // Pictures are taken by their extension, even when the extension is not
    // in the list of the files that are captured (the gallery of a page).
    const ext = extensionOf(url);
    if (!ext || !imageExts.has(ext)) continue;
    if (isExcluded(url)) continue;
    seen.add(url);
    links.push({
      url: url,
      kind: "image",
      title: (picture.alt || "").trim() || url.split("/").pop() || "image"
    });
  }
  return links;
}

/// Everything the panel shows.
function panelItems() {
  const items = mediaList
    .map((media) => ({
      url: media.url,
      kind: media.kind === "audio" ? "audio" : "video",
      isMedia: true,
      title: media.title || media.url.split("/").pop() || media.url
    }))
    .concat(collectLinks());
  const seen = new Set();
  return items.filter((item) => {
    if (seen.has(item.url)) return false;
    seen.add(item.url);
    return true;
  });
}

/// The pictures of the page, on their own.
function imageItems() {
  const seen = new Set();
  return collectImages().filter((item) => {
    if (seen.has(item.url)) return false;
    seen.add(item.url);
    return true;
  });
}

function buildPanel() {
  if (panel) return panel;
  if (window.top !== window) return null; // only in the top frame
  if (!document.documentElement) return null;

  const host = document.createElement("div");
  host.id = "flowget-panel-host";
  const root = host.attachShadow({ mode: "open" });

  const style = document.createElement("style");
  style.textContent = PANEL_CSS;
  root.appendChild(style);

  const container = document.createElement("div");
  container.className = "root";
  container.innerHTML = `
    <button class="launcher" title="FlowGet — the files of this page" aria-label="FlowGet">
      <svg viewBox="0 0 24 24"><path d="M12 4v11"/><path d="M7.5 11.5 12 16l4.5-4.5"/><path d="M5 19h14"/></svg>
      <span class="badge" hidden>0</span>
    </button>
    <div class="panel">
      <div class="head">
        <span class="dot"></span>
        <span class="title">FlowGet</span>
        <span class="sub"></span>
      </div>
      <div class="list"></div>
      <div class="foot">
        <button class="all" disabled>Download all</button>
        <button class="images" disabled>Download all images</button>
      </div>
    </div>`;
  root.appendChild(container);

  const launcher = container.querySelector(".launcher");
  const badge = container.querySelector(".badge");
  const box = container.querySelector(".panel");
  const list = container.querySelector(".list");
  const all = container.querySelector(".all");
  const images = container.querySelector(".images");
  const sub = container.querySelector(".sub");

  launcher.addEventListener("click", (event) => {
    event.stopPropagation();
    panelOpen = !panelOpen;
    box.classList.toggle("open", panelOpen);
    if (panelOpen) refreshPanel();
  });
  document.addEventListener("click", (event) => {
    if (!panelOpen) return;
    if (event.composedPath && event.composedPath().includes(host)) return;
    panelOpen = false;
    box.classList.remove("open");
  }, true);

  all.addEventListener("click", async (event) => {
    event.stopPropagation();
    const items = panelItems();
    if (!items.length) return;
    all.disabled = true;
    const result = await sendLinks(items);
    all.disabled = false;
    if (result.success) {
      flash(all, "Sent " + result.added + " to FlowGet");
      showToast(
        "Sent " + result.added + (result.added === 1 ? " file" : " files") + " to FlowGet",
        "ok"
      );
    } else {
      showToast("FlowGet did not take these files", "warn");
      refreshPanel();
    }
  });

  images.addEventListener("click", async (event) => {
    event.stopPropagation();
    const items = imageItems();
    if (!items.length) {
      showToast("This page has no picture to download", "warn");
      return;
    }
    images.disabled = true;
    const result = await sendLinks(items);
    images.disabled = false;
    if (result.success) {
      flash(images, "Sent " + result.added + " to FlowGet");
      showToast(
        "Sent " + result.added + (result.added === 1 ? " picture" : " pictures") + " to FlowGet",
        "ok"
      );
    } else {
      showToast("FlowGet did not take these pictures", "warn");
      refreshPanel();
    }
  });

  document.documentElement.appendChild(host);
  panel = { host, root, container, launcher, badge, box, list, all, images, sub };
  return panel;
}

function flash(button, text) {
  const old = button.textContent;
  button.textContent = text;
  button.disabled = false;
  setTimeout(() => {
    button.textContent = old;
    refreshPanel();
  }, 1600);
}

/// Fills the list of the panel.
function refreshPanel() {
  const built = buildPanel();
  if (!built) return;
  const maxLinks = Number(captureRules.panelMaxLinks) || 50;
  const items = panelItems().slice(0, maxLinks);
  const { badge, list, all, sub } = built;
  // The panel can be turned off in the settings; its launcher is hidden too.
  built.launcher.style.display = captureRules.panel === false ? "none" : "";

  if (items.length) {
    badge.hidden = false;
    badge.textContent = String(items.length);
  } else {
    badge.hidden = true;
  }

  sub.textContent = items.length
    ? items.length + (items.length === 1 ? " file" : " files")
    : "nothing here";

  list.textContent = "";
  if (!items.length) {
    const empty = document.createElement("div");
    empty.className = "empty";
    empty.textContent = "No file of this page can be captured.";
    list.appendChild(empty);
  } else {
    for (const item of items) {
      const row = document.createElement("div");
      row.className = "item";

      const kind = document.createElement("span");
      kind.className = "kind " + item.kind;
      kind.textContent = item.kind.toUpperCase();

      const name = document.createElement("span");
      name.className = "name";
      name.textContent = item.title;
      name.title = item.url;

      const get = document.createElement("button");
      get.className = "get";
      get.textContent = "Get";
      get.addEventListener("click", async (event) => {
        event.stopPropagation();
        get.disabled = true;
        const result = await sendLinks([item]);
        if (result.success) {
          get.textContent = "Sent";
          showToast("Sent to FlowGet", "ok");
        } else {
          get.disabled = false;
          get.textContent = "Get";
          showToast("FlowGet did not take this file", "warn");
        }
      });

      row.appendChild(kind);
      row.appendChild(name);
      row.appendChild(get);
      list.appendChild(row);
    }
  }

  all.disabled = items.length === 0;
  all.textContent = items.length
    ? "Download all with FlowGet (" + items.length + ")"
    : "Download all";

  // The pictures of the page have their own button.
  const pictures = imageItems();
  const imagesButton = built.images;
  if (imagesButton) {
    imagesButton.disabled = pictures.length === 0;
    imagesButton.textContent = pictures.length
      ? "Download all images (" + pictures.length + ")"
      : "Download all images";
  }
}

// --- the selected links -----------------------------------------------------
//
// When the user selects several links with the mouse, a small button
// appears next to the selection: one click sends them all to the app.

const SELECT_CSS = `
:host { all: initial; }
.bubble {
  position: absolute; z-index: 2147483647; display: none;
  font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
  background: linear-gradient(135deg, #2f7fe0 0%, #1f5fb0 100%); color: #fff;
  border: none; border-radius: 8px; padding: 5px 10px; cursor: pointer;
  font-size: 12px; font-weight: 700; white-space: nowrap;
  box-shadow: 0 6px 18px rgba(15, 40, 80, 0.4);
}
.bubble:hover { filter: brightness(1.12); }
.bubble::after {
  content: ""; position: absolute; left: 14px; bottom: -5px;
  border-left: 5px solid transparent; border-right: 5px solid transparent;
  border-top: 5px solid #1f5fb0;
}
`;

let bubble = null;
let bubbleLinks = [];

function buildBubble() {
  if (bubble) return bubble;
  if (window.top !== window) return null;
  if (!document.documentElement) return null;

  const host = document.createElement("div");
  host.id = "flowget-selection-host";
  const root = host.attachShadow({ mode: "open" });
  const style = document.createElement("style");
  style.textContent = SELECT_CSS;
  root.appendChild(style);
  const button = document.createElement("button");
  button.className = "bubble";
  root.appendChild(button);
  document.documentElement.appendChild(host);
  bubble = { host, root, button };

  button.addEventListener("mousedown", (event) => {
    // The click must not clear the selection before the links are sent.
    event.preventDefault();
    event.stopPropagation();
  });
  button.addEventListener("click", async (event) => {
    event.preventDefault();
    event.stopPropagation();
    const links = bubbleLinks;
    hideBubble();
    if (window.getSelection) window.getSelection().removeAllRanges();
    const result = await sendLinks(links);
    if (result.success) {
      showToast(
        captureRules.askBeforeDownload
          ? "Opening the file info window in FlowGet"
          : "Sent " +
            result.added +
            (result.added === 1 ? " file" : " files") +
            " to FlowGet",
        "ok"
      );
    } else {
      showToast("FlowGet did not take these files", "warn");
    }
  });

  return bubble;
}

/// The links that are inside the selection of the mouse.
function selectedLinks() {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return [];
  const links = [];
  const seen = new Set();

  const add = (url) => {
    if (!url || seen.has(url)) return;
    if (!isCapturable(url)) return;
    seen.add(url);
    links.push({ url: url, filename: "" });
  };

  for (let i = 0; i < selection.rangeCount; i++) {
    const range = selection.getRangeAt(i);
    const anchor =
      range.startContainer.parentElement &&
      range.startContainer.parentElement.closest
        ? range.startContainer.parentElement.closest("a[href]")
        : null;
    if (anchor) add(anchor.href);

    const container =
      range.commonAncestorContainer.nodeType === 1
        ? range.commonAncestorContainer
        : range.commonAncestorContainer.parentElement;
    if (container && container.querySelectorAll) {
      for (const item of container.querySelectorAll("a[href]")) {
        try {
          if (range.intersectsNode(item)) add(item.href);
        } catch (e) {
          /* the node is not in the range */
        }
      }
    }
  }
  return links;
}

function hideBubble() {
  if (bubble) bubble.button.style.display = "none";
  bubbleLinks = [];
}

function updateBubble() {
  const links = selectedLinks();
  if (!links.length) {
    hideBubble();
    return;
  }
  const built = buildBubble();
  if (!built) return;

  const selection = window.getSelection();
  let x = 0;
  let y = 0;
  try {
    const rect = selection.getRangeAt(0).getBoundingClientRect();
    x = rect.left + rect.width / 2;
    y = rect.top;
  } catch (e) {
    hideBubble();
    return;
  }

  bubbleLinks = links;
  built.button.textContent =
    "⬇ Download " + links.length + (links.length === 1 ? " file" : " files") + " with FlowGet";
  built.button.style.display = "block";
  built.button.style.left = Math.max(8, Math.round(x)) + "px";
  built.button.style.top = Math.max(8, Math.round(y) - 40) + "px";
}

let selectionTimer = null;
document.addEventListener("mouseup", () => {
  clearTimeout(selectionTimer);
  selectionTimer = setTimeout(updateBubble, 60);
});
document.addEventListener("keyup", (event) => {
  if (event.shiftKey || event.key === "Shift") return;
  clearTimeout(selectionTimer);
  selectionTimer = setTimeout(updateBubble, 60);
});

// --- the video button -------------------------------------------------------
//
// The method of FlowGet: a small button sits over the video of the page and opens
// the list of the real streams (MP4 with sound, and the audio track). The
// formats are read from the page itself: the player response of YouTube is in
// the DOM, and on every other site the <video> element names its source.

const VIDEO_CSS = `
:host { all: initial; }
.wrap {
  position: fixed; z-index: 2147483646; display: none;
  font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
  direction: ltr;
}
.wrap.show { display: block; }
.btn {
  display: inline-flex; align-items: center; gap: 6px; height: 30px;
  padding: 0 11px 0 8px; border: none; border-radius: 8px; cursor: pointer;
  background: linear-gradient(135deg, #2f7fe0 0%, #1f5fb0 100%); color: #fff;
  font-size: 12px; font-weight: 700; letter-spacing: 0.2px;
  box-shadow: 0 4px 14px rgba(15, 40, 80, 0.35);
  transition: transform 0.12s ease, filter 0.12s ease;
}
.btn:hover { transform: translateY(-1px); filter: brightness(1.08); }
.btn svg { width: 15px; height: 15px; fill: none; stroke: #fff; stroke-width: 2.2;
  stroke-linecap: round; stroke-linejoin: round; }
.panel {
  position: absolute; top: 36px; left: 0; width: 306px;
  background: #151b26; border: 1px solid #2a3446; border-radius: 12px;
  box-shadow: 0 18px 44px rgba(0, 0, 0, 0.45); overflow: hidden; display: none;
}
.panel.open { display: block; }
.head {
  display: flex; align-items: center; gap: 8px; padding: 10px 12px;
  border-bottom: 1px solid #262f40;
}
.head .dot { width: 8px; height: 8px; border-radius: 4px; background: #4c9aff; }
.head .title { font-size: 12.5px; font-weight: 700; color: #e8edf6; }
.head .close {
  margin-left: auto; border: none; background: transparent; color: #8b97a8;
  font-size: 18px; line-height: 1; cursor: pointer; padding: 0 2px;
}
.head .close:hover { color: #fff; }
.list { max-height: 268px; overflow-y: auto; }
.item {
  display: flex; align-items: center; gap: 8px; padding: 8px 12px;
  border-bottom: 1px solid #212a38; font-size: 12px;
}
.item:last-child { border-bottom: none; }
.item .kind {
  flex: none; font-size: 9.5px; font-weight: 700; letter-spacing: 0.4px;
  padding: 2px 5px; border-radius: 4px; background: #22304a; color: #7fb2ff;
}
.item .kind.audio { background: #3a2a1d; color: #ffb26b; }
.item .name {
  flex: 1; color: #dbe4f0; overflow: hidden; text-overflow: ellipsis;
  white-space: nowrap;
}
.item .size { flex: none; color: #8b97a8; font-size: 11px; }
.item .get {
  flex: none; border: none; cursor: pointer; border-radius: 6px;
  background: #2f7fe0; color: #fff; font-size: 11px; font-weight: 600;
  padding: 4px 9px;
}
.item .get:hover { background: #3f8cf0; }
.item .get:disabled { background: #2b3444; color: #6d7787; cursor: default; }
.msg {
  padding: 18px 14px; text-align: center; color: #7d8899; font-size: 11.5px;
  line-height: 1.5;
}
.msg.error { color: #ff9b8a; }
`;

let videoButton = null;
let videoToken = 0;
let videoTimer = null;
let lastPageUrl = location.href;

function containerExtension(mime) {
  const type = String(mime || "").split(";")[0].trim().toLowerCase();
  const map = {
    "video/mp4": "mp4",
    "audio/mp4": "m4a",
    "video/webm": "webm",
    "audio/webm": "weba",
    "video/3gpp": "3gp",
    "audio/mpeg": "mp3",
    "audio/aac": "aac",
    "audio/ogg": "ogg"
  };
  if (map[type]) return map[type];
  const parts = type.split("/");
  return parts.length === 2 ? parts[1].split("+")[0] : "";
}

function formatBytes(bytes) {
  const value = Number(bytes) || 0;
  if (value <= 0) return "";
  const units = ["B", "KB", "MB", "GB"];
  let size = value;
  let unit = 0;
  while (size >= 1024 && unit < units.length - 1) {
    size /= 1024;
    unit += 1;
  }
  return (size >= 100 ? Math.round(size) : size.toFixed(1)) + " " + units[unit];
}

function cleanTitle(response) {
  const details = response && response.videoDetails;
  const raw =
    (details && details.title ? String(details.title) : "") ||
    document.title ||
    "video";
  const title = raw
    .replace(/[\\/:*?"<>|]+/g, "_")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 90);
  return title || "video";
}

/// Cuts a JSON object out of a text, respecting strings and escapes.
function braceSlice(text, start) {
  let depth = 0;
  let inString = false;
  let escaped = false;
  for (let i = start; i < text.length; i++) {
    const ch = text[i];
    if (inString) {
      if (escaped) escaped = false;
      else if (ch === "\\") escaped = true;
      else if (ch === '"') inString = false;
      continue;
    }
    if (ch === '"') {
      inString = true;
      continue;
    }
    if (ch === "{") {
      depth += 1;
    } else if (ch === "}") {
      depth -= 1;
      if (depth === 0) return text.slice(start, i + 1);
    }
  }
  return "";
}

function parsePlayerResponse(text) {
  if (!text) return null;
  const marker = "ytInitialPlayerResponse";
  const at = text.indexOf(marker);
  if (at < 0) return null;
  const brace = text.indexOf("{", at + marker.length);
  if (brace < 0) return null;
  const json = braceSlice(text, brace);
  if (!json) return null;
  try {
    return JSON.parse(json);
  } catch (e) {
    return null;
  }
}

/// The player response YouTube leaves in the page. A content script cannot
/// read `window.ytInitialPlayerResponse` (it is isolated from the page), but
/// the text of the inline scripts is in the DOM.
function playerResponseFromDom() {
  try {
    const scripts = document.querySelectorAll("script");
    for (const script of scripts) {
      const text = script.textContent || "";
      if (!text.includes("ytInitialPlayerResponse")) continue;
      const response = parsePlayerResponse(text);
      if (response && response.streamingData) return response;
    }
  } catch (e) {
    /* the page is not ready */
  }
  return null;
}

/// The same page, read again: YouTube sometimes renders the player after the
/// first scripts.
async function fetchPlayerResponse() {
  try {
    const response = await fetch(location.href, {
      credentials: "include",
      cache: "no-store"
    });
    if (!response.ok) return null;
    const html = await response.text();
    return parsePlayerResponse(html);
  } catch (e) {
    return null;
  }
}

function videoFormats(response, title) {
  const data = response && response.streamingData;
  if (!data) return [];
  const formats = [];

  const push = (item, kind) => {
    if (!item || !item.url) return;
    const mime = String(item.mimeType || "");
    const ext = containerExtension(mime) || (kind === "audio" ? "m4a" : "mp4");
    const quality =
      kind === "audio"
        ? "audio"
        : String(item.qualityLabel || item.quality || "video");
    const safeQuality = quality.replace(/[^0-9a-zA-Z]+/g, "") || "video";
    const label =
      kind === "audio"
        ? "Audio " +
          ext.toUpperCase() +
          (item.bitrate ? " · " + Math.round(item.bitrate / 1000) + " kbps" : "")
        : quality + " · " + ext.toUpperCase() + (kind === "videoOnly" ? " · video only" : "");
    formats.push({
      url: item.url,
      kind: kind,
      label: label,
      ext: ext,
      bytes: Number(item.contentLength || 0),
      mime: mime,
      filename: title + " - " + safeQuality + "." + ext
    });
  };

  const progressive = Array.isArray(data.formats) ? data.formats : [];
  for (const item of progressive) push(item, "video");

  const adaptive = Array.isArray(data.adaptiveFormats) ? data.adaptiveFormats : [];
  for (const item of adaptive) {
    if (!item) continue;
    const mime = String(item.mimeType || "");
    if (mime.startsWith("audio/")) push(item, "audio");
  }
  for (const item of adaptive) {
    if (!item) continue;
    const mime = String(item.mimeType || "");
    if (mime.startsWith("video/")) push(item, "videoOnly");
  }

  return formats.slice(0, 30);
}

/// The sources of the <video> and <audio> elements of any other site.
function mediaElementFormats() {
  const formats = [];
  const seen = new Set();
  const title = cleanTitle(null);

  const add = (url, kind) => {
    if (!url || seen.has(url)) return;
    if (url.startsWith("blob:") || url.startsWith("data:")) return;
    seen.add(url);
    const ext = extensionOf(url) || (kind === "audio" ? "m4a" : "mp4");
    formats.push({
      url: url,
      kind: kind,
      label:
        (kind === "audio" ? "Audio" : "Video") +
        " · " +
        ext.toUpperCase(),
      ext: ext,
      bytes: 0,
      mime: "",
      filename: title + " - " + (kind === "audio" ? "audio" : "video") + "." + ext
    });
  };

  try {
    for (const element of document.querySelectorAll("video,audio")) {
      const kind = element.tagName === "AUDIO" ? "audio" : "video";
      add(element.currentSrc || element.src || "", kind);
      for (const source of element.querySelectorAll("source[src]")) {
        add(source.src, kind);
      }
    }
  } catch (e) {
    /* the page is not ready */
  }
  return formats;
}

async function directFormats() {
  let response = playerResponseFromDom();
  if (!response) response = await fetchPlayerResponse();
  if (response) {
    const formats = videoFormats(response, cleanTitle(response));
    if (formats.length) return formats;
  }
  return mediaElementFormats();
}

function isVideoPage() {
  const host = location.hostname.toLowerCase();
  const youtube =
    host === "youtube.com" ||
    host.endsWith(".youtube.com") ||
    host === "youtube-nocookie.com" ||
    host.endsWith(".youtube-nocookie.com");
  if (!youtube) return true;
  const path = location.pathname;
  return (
    path === "/watch" ||
    path.startsWith("/watch/") ||
    path.startsWith("/shorts/") ||
    path.startsWith("/live/") ||
    path.startsWith("/embed/")
  );
}

/// The largest video that is on screen. Hover previews are small, so they are
/// not chosen.
function pickVideo() {
  let best = null;
  let bestArea = 0;
  try {
    for (const video of document.querySelectorAll("video")) {
      const rect = video.getBoundingClientRect();
      if (rect.width < 200 || rect.height < 112) continue;
      if (rect.bottom < 48 || rect.top > window.innerHeight - 48) continue;
      if (rect.right < 48 || rect.left > window.innerWidth - 48) continue;
      const style = window.getComputedStyle(video);
      if (style.display === "none" || style.visibility === "hidden") continue;
      const area = rect.width * rect.height;
      if (area > bestArea) {
        bestArea = area;
        best = video;
      }
    }
  } catch (e) {
    /* the page is not ready */
  }
  return best;
}

function buildVideoButton() {
  if (videoButton) return videoButton;
  if (window.top !== window) return null;
  if (!document.documentElement) return null;

  const host = document.createElement("div");
  host.id = "flowget-video-host";
  const root = host.attachShadow({ mode: "open" });
  const style = document.createElement("style");
  style.textContent = VIDEO_CSS;
  root.appendChild(style);

  const wrap = document.createElement("div");
  wrap.className = "wrap";
  wrap.innerHTML = `
    <button class="btn" title="Download this video with FlowGet">
      <svg viewBox="0 0 24 24"><path d="M12 4v11"/><path d="M7.5 11.5 12 16l4.5-4.5"/><path d="M5 19h14"/></svg>
      <span>Video</span>
    </button>
    <div class="panel">
      <div class="head">
        <span class="dot"></span>
        <span class="title">Download this video</span>
        <button class="close" title="Close">×</button>
      </div>
      <div class="list"></div>
    </div>`;
  root.appendChild(wrap);
  document.documentElement.appendChild(host);

  const button = wrap.querySelector(".btn");
  const panelBox = wrap.querySelector(".panel");
  const list = wrap.querySelector(".list");
  const close = wrap.querySelector(".close");

  button.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    if (panelBox.classList.contains("open")) closeVideoPanel();
    else openVideoPanel();
  });
  close.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    closeVideoPanel();
  });
  document.addEventListener(
    "click",
    (event) => {
      if (!panelBox.classList.contains("open")) return;
      if (event.composedPath && event.composedPath().includes(host)) return;
      closeVideoPanel();
    },
    true
  );

  videoButton = { host, root, wrap, button, panel: panelBox, list };
  return videoButton;
}

function closeVideoPanel() {
  if (!videoButton) return;
  videoButton.panel.classList.remove("open");
}

function renderVideoMessage(text, isError) {
  if (!videoButton) return;
  const list = videoButton.list;
  list.textContent = "";
  const message = document.createElement("div");
  message.className = "msg" + (isError ? " error" : "");
  message.textContent = text;
  list.appendChild(message);
}

function renderVideoFormats(formats) {
  if (!videoButton) return;
  const list = videoButton.list;
  list.textContent = "";

  if (!formats.length) {
    renderVideoMessage(
      "No direct format of this video was found. The stream may be protected."
    );
    return;
  }

  for (const format of formats) {
    const row = document.createElement("div");
    row.className = "item";

    const kind = document.createElement("span");
    kind.className = "kind" + (format.kind === "audio" ? " audio" : "");
    kind.textContent = format.kind === "audio" ? "AUDIO" : "VIDEO";

    const name = document.createElement("span");
    name.className = "name";
    name.textContent = format.label;
    name.title = format.url;

    const size = document.createElement("span");
    size.className = "size";
    size.textContent = formatBytes(format.bytes);

    const get = document.createElement("button");
    get.className = "get";
    get.textContent = "Get";
    get.addEventListener("click", async (event) => {
      event.preventDefault();
      event.stopPropagation();
      get.disabled = true;
      get.textContent = "…";
      const result = await sendLinks([
        { url: format.url, filename: format.filename, isMedia: true }
      ]);
      if (result.success) {
        get.textContent = "Sent";
        showToast(
          captureRules.askBeforeDownload
            ? "Opening the file info window in FlowGet"
            : "Sent to FlowGet",
          "ok"
        );
        setTimeout(() => {
          get.disabled = false;
          get.textContent = "Get";
        }, 1600);
      } else {
        get.disabled = false;
        get.textContent = "Get";
        showToast("FlowGet is not running — start it to download this video", "warn");
      }
    });

    row.appendChild(kind);
    row.appendChild(name);
    if (size.textContent) row.appendChild(size);
    row.appendChild(get);
    list.appendChild(row);
  }
}

async function openVideoPanel() {
  const built = buildVideoButton();
  if (!built) return;
  built.panel.classList.add("open");
  const token = ++videoToken;
  renderVideoMessage("Reading the formats of this video…");
  try {
    const formats = await directFormats();
    if (token !== videoToken) return;
    renderVideoFormats(formats);
  } catch (e) {
    if (token !== videoToken) return;
    renderVideoMessage("Could not read the formats of this video.", true);
  }
}

function hideVideoButton() {
  if (!videoButton) return;
  videoButton.wrap.classList.remove("show");
  closeVideoPanel();
}

function updateVideoButton() {
  if (window.top !== window) return;
  if (!captureRules.videoButton || !isVideoPage()) {
    hideVideoButton();
    return;
  }
  const video = pickVideo();
  if (!video) {
    hideVideoButton();
    return;
  }
  const built = buildVideoButton();
  if (!built) return;
  const rect = video.getBoundingClientRect();
  built.wrap.style.left = Math.max(8, Math.round(rect.left + 12)) + "px";
  built.wrap.style.top = Math.max(8, Math.round(rect.top + 12)) + "px";
  built.wrap.classList.add("show");
}

function scheduleVideoButton() {
  clearTimeout(videoTimer);
  videoTimer = setTimeout(updateVideoButton, 120);
}

// YouTube is a single page application: the address changes without a load.
setInterval(() => {
  if (location.href === lastPageUrl) return;
  lastPageUrl = location.href;
  closeVideoPanel();
  scheduleVideoButton();
}, 1000);

// --- messages from the popup and the background -----------------------------

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (message.action === "getLinkAtCursor") {
    sendResponse({ url: lastHoveredLink });
    return true;
  }
  if (message.action === "scanMedia") {
    scanMedia();
    scheduleVideoButton();
    sendResponse({ success: true });
    return true;
  }
  if (message.action === "rulesChanged") {
    refreshRules().then((rules) => {
      refreshPanel();
      scheduleVideoButton();
      sendResponse({ success: true, rules: rules });
    });
    return true;
  }
  if (message.action === "togglePanel") {
    const built = buildPanel();
    if (built) {
      panelOpen = !panelOpen;
      built.box.classList.toggle("open", panelOpen);
      if (panelOpen) refreshPanel();
    }
    sendResponse({ success: true });
    return true;
  }

  // The user selected text on the page: take every link out of it. This is
  // the way a page full of links is grabbed in one move.
  if (message.action === "getSelectionLinks") {
    const text = String(window.getSelection() ? window.getSelection().toString() : "");
    const found = text.match(/https?:\/\/[^\s<>"']+/gi) || [];
    const links = [];
    const seen = new Set();
    for (const raw of found) {
      const url = raw.replace(/[.,;:!?)\]]+$/, "");
      if (seen.has(url) || !isCapturable(url)) continue;
      seen.add(url);
      links.push({ url: url, filename: filenameOf(url) });
    }
    sendResponse({ success: true, links: links });
    return true;
  }

  // The links of the whole page, for the popup's quick list.
  if (message.action === "getPageLinks") {
    const items = panelItems().slice(0, 200);
    sendResponse({
      success: true,
      links: items.map((item) => ({ url: item.url, filename: item.title || filenameOf(item.url) }))
    });
    return true;
  }
});

// --- start -----------------------------------------------------------------

// The first message wakes the background service worker up.
refreshRules().then(() => {
  buildPanel();
  refreshPanel();
  scheduleVideoButton();
});
setInterval(() => {
  if (Date.now() - rulesLoadedAt > 30000) {
    refreshRules().then(() => {
      refreshPanel();
      scheduleVideoButton();
    });
  }
}, 30000);
