/* FlowGet integration — shared core.
 *
 * No `chrome.*`, no DOM: every browser API arrives through an adapter, so this
 * file runs unchanged in a MV3 service worker, in a MV2 background page and in
 * Node tests.
 *
 *   const rt = FG.createRuntime({ storage, send, now, notify });
 *   await rt.init();
 *   rt.enqueue({ url, filename, ... });
 */
(function (root) {
  "use strict";

  var HOST = "com.flowget.host";
  var PROTOCOL = 2;
  var TAKEN_TTL_MS = 10 * 60 * 1000;
  var MAX_ATTEMPTS = 8;
  var BACKOFF_MS = [2000, 5000, 15000, 60000, 300000, 600000, 600000];

  // The default list is the same one the app keeps (it reads it from the app
  // when it answers; this copy is only used before the first contact).
  var DEFAULT_FILE_TYPES = (
    "3gp 7z aac ace aif apk arj asf avi bin bz2 cab doc docx exe flac flv gz " +
    "gzip img iso lzh m4a m4v mkv mov mp3 mp4 mpa mpe mpeg mpg msi msu ogg ogv " +
    "opus pdf pkg pps ppt pptx rar rm rmvb sea sit sitx tar vhd vmdk vob wav " +
    "webm webp wma wmv xls xlsx xz z zip zst"
  ).split(" ");

  var DEFAULT_EXCLUDED = [
    "*.update.microsoft.com",
    "*.download.windowsupdate.com",
    "*.windowsupdate.com",
    "*.microsoft.com"
  ];

  // --- small helpers -------------------------------------------------------

  function hash32(text) {
    var h = 0x811c9dc5;
    for (var i = 0; i < text.length; i++) {
      h ^= text.charCodeAt(i);
      h = Math.imul(h, 0x01000193) >>> 0;
    }
    return h >>> 0;
  }

  function hex(value, size) {
    var text = (value >>> 0).toString(16);
    while (text.length < (size || 8)) text = "0" + text;
    return text;
  }

  function makeCaptureId(url, salt) {
    return hex(hash32(String(url || ""))) + "-" + hex(hash32(String(salt == null ? Date.now() : salt)));
  }

  function pick(object, names, fallback) {
    if (!object) return fallback;
    for (var i = 0; i < names.length; i++) {
      var value = object[names[i]];
      if (value !== undefined && value !== null) return value;
    }
    return fallback;
  }

  function pathOf(url) {
    try {
      return new URL(url).pathname.toLowerCase();
    } catch (_) {
      return String(url || "").split(/[?#]/)[0].toLowerCase();
    }
  }

  function hostOf(url) {
    try {
      return new URL(url).hostname.toLowerCase();
    } catch (_) {
      var match = String(url || "").match(/^[a-z]+:\/\/([^/:?#]+)/i);
      return match ? match[1].toLowerCase() : "";
    }
  }

  // A URL that ends with one of these is a *page* that serves a file, not the
  // file itself: `download.php?id=3` hands out a zip whose name only the
  // browser knows (Content-Disposition). The resolved name must decide.
  var PAGE_EXT = ["php", "asp", "aspx", "jsp", "cgi", "pl", "html", "htm", "shtml", "do", "action"];

  function fileExtension(url) {
    var path = pathOf(url);
    var name = path.split("/").pop() || "";
    var dot = name.lastIndexOf(".");
    if (dot <= 0 || dot === name.length - 1) return "";
    var ext = name.slice(dot + 1);
    if (!/^[a-z0-9]{1,8}$/.test(ext)) return "";
    if (PAGE_EXT.indexOf(ext) >= 0) return "";
    return ext;
  }

  function isStreamUrl(url) {
    var path = pathOf(url);
    return path.endsWith(".m3u8") || path.endsWith(".m3u") || path.endsWith(".mpd");
  }

  function isMediaMime(mime) {
    var value = String(mime || "").toLowerCase();
    return (
      value.indexOf("video/") === 0 ||
      value.indexOf("audio/") === 0 ||
      value.indexOf("mpegurl") >= 0 ||
      value.indexOf("dash+xml") >= 0 ||
      value === "application/mp4" ||
      value === "application/x-mpegurl"
    );
  }

  /** `*.example.com` / `example.com` against a hostname. */
  function siteMatches(pattern, hostname) {
    var p = String(pattern || "").trim().toLowerCase();
    if (!p) return false;
    if (p.indexOf("*.") === 0) {
      var rest = p.slice(2);
      return hostname === rest || hostname.endsWith("." + rest);
    }
    return hostname === p || hostname.endsWith("." + p);
  }

  function isPrivateHost(hostname) {
    if (!hostname) return false;
    if (hostname === "localhost" || hostname === "127.0.0.1" || hostname === "::1") return true;
    if (/^10\./.test(hostname)) return true;
    if (/^192\.168\./.test(hostname)) return true;
    if (/^172\.(1[6-9]|2\d|3[01])\./.test(hostname)) return true;
    return false;
  }

  /** The last part of a path, whatever the separator (`\` or `/`). */
  function baseName(path) {
    var text = String(path || "").trim();
    if (!text) return "";
    var cut = Math.max(text.lastIndexOf("/"), text.lastIndexOf("\\"));
    var name = cut >= 0 ? text.slice(cut + 1) : text;
    return name.replace(/[<>:"|?*]/g, "_").trim();
  }

  // --- settings ------------------------------------------------------------

  function normalizeSettings(raw) {
    raw = raw || {};
    var fileTypes = pick(raw, ["fileTypes", "file_types"], DEFAULT_FILE_TYPES);
    var excluded = pick(raw, ["excludedSites", "excluded_sites"], DEFAULT_EXCLUDED);
    return {
      autoCapture: !!pick(raw, ["autoCapture", "auto_capture"], true),
      media: !!pick(raw, ["media", "captureMedia"], true),
      fileTypes: typeof fileTypes === "string" ? fileTypes.split(/\s+/).filter(Boolean) : fileTypes.slice(),
      excludedSites: typeof excluded === "string" ? excluded.split(/[\s\n,]+/).filter(Boolean) : excluded.slice(),
      askBeforeDownload: !!pick(raw, ["askBeforeDownload", "ask_before_download"], true),
      altClick: !!pick(raw, ["altClick", "alt_click"], true),
      videoButton: !!pick(raw, ["videoButton", "video_button"], true),
      notifyComplete: !!pick(raw, ["notifyComplete", "notify_complete"], true),
      captureDelayMs: Number(pick(raw, ["captureDelayMs", "capture_delay_ms"], 700)) || 700,
      sendReferrer: !!pick(raw, ["sendReferrer", "send_referrer"], true),
      captureLocal: !!pick(raw, ["captureLocal", "capture_local"], false),
      menuDownload: !!pick(raw, ["menuDownload", "menu_download"], true),
      menuSniff: !!pick(raw, ["menuSniff", "menu_sniff"], true),
      menuOpen: !!pick(raw, ["menuOpen", "menu_open"], true),
      // The page panel and "download all images" are driven by these three:
      // they were offered in Preferences and went nowhere before.
      panelMaxLinks: Math.max(10, Math.min(500, Number(pick(raw, ["panelMaxLinks", "panel_max_links"], 60)) || 60)),
      minImageKb: Math.max(0, Number(pick(raw, ["minImageKb", "min_image_kb"], 20)) || 0),
      imageExts: String(pick(raw, ["imageExts", "image_exts"], "jpg jpeg png gif webp bmp avif svg") || "")
        .split(/[\s,]+/)
        .filter(Boolean)
        .map(function (value) { return value.toLowerCase().replace(/^\./, ""); }),
      preferWebsocket: !!pick(raw, ["preferWebsocket", "prefer_websocket"], false),
      blocklist: blockedSites(raw)
    };
  }

  /** The excluded sites of the settings, as a function of a host name. */
  function blockedSites(raw) {
    var list = pick(raw, ["excludedSites", "excluded_sites"], DEFAULT_EXCLUDED);
    if (typeof list === "string") list = list.split(/[\s\n,]+/);
    var patterns = (list || []).filter(Boolean).map(function (value) {
      return String(value).trim().toLowerCase();
    });
    return function (hostName) {
      var host = String(hostName || "").toLowerCase();
      return patterns.some(function (pattern) {
        if (!pattern) return false;
        var re = new RegExp("^" + pattern.replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*") + "$");
        return re.test(host);
      });
    };
  }

  /**
   * The images of a page that are worth taking: the ones a reader can see, of
   * an extension the user kept, at least `minImageKb` large. A tracker pixel is
   * not a download.
   */
  function pickImages(images, settings) {
    var s = settings || normalizeSettings(null);
    var minBytes = s.minImageKb * 1024;
    var seen = {};
    var picked = [];
    (images || []).forEach(function (image) {
      var url = String((image && image.url) || "");
      if (!url || seen[url]) return;
      seen[url] = true;
      var name = String(image.name || "");
      var ext = (name.split(".").pop() || "").toLowerCase();
      if (s.imageExts.length && s.imageExts.indexOf(ext) < 0) return;
      if (Number(image.width || 0) > 0 && Number(image.width) < 100) return;
      if (minBytes > 0 && Number(image.bytes || 0) > 0 && Number(image.bytes) < minBytes) return;
      picked.push({ url: url, name: name || "image." + ext, bytes: Number(image.bytes || 0) });
    });
    return picked;
  }

  /**
   * The decision for one download the browser started (or one request the
   * content script saw). `item` accepts the shape of `chrome.downloads` and the
   * shape of a capture candidate.
   */
  function shouldCapture(item, settings, options) {
    var s = settings || normalizeSettings(null);
    var opts = options || {};
    var url = String((item && item.url) || "");
    if (!url) return { capture: false, reason: "no-url" };
    if (!/^https?:/i.test(url)) return { capture: false, reason: "scheme" };
    if (item && item.byExtensionId) return { capture: false, reason: "own" };
    var hostName = hostOf(url);
    if (!opts.force && !s.captureLocal && isPrivateHost(hostName)) {
      return { capture: false, reason: "local" };
    }
    for (var i = 0; i < s.excludedSites.length; i++) {
      if (siteMatches(s.excludedSites[i], hostName)) return { capture: false, reason: "excluded-site" };
    }
    var stream = isStreamUrl(url);
    var mime = String((item && (item.mime || item.contentType || item.content_type)) || "");
    var media = stream || isMediaMime(mime);
    if (media) {
      if (!s.media && !opts.force) return { capture: false, reason: "media-off" };
      if (stream) return { capture: true, isMedia: true, stream: stream ? (pathOf(url).endsWith(".mpd") ? "dash" : "hls") : null };
    }
    if (!s.autoCapture && !opts.force) return { capture: false, reason: "auto-off" };
    // The browser's own resolved name (Content-Disposition) wins over the URL.
    var name = String((item && (item.filename || item.name)) || "");
    var ext = fileExtension(name) || fileExtension(url);
    if (!ext) return { capture: false, reason: "no-extension" };
    if (s.fileTypes.indexOf(ext) < 0) return { capture: false, reason: "type-off" };
    return { capture: true, isMedia: media, stream: null };
  }

  // --- capture payload (protocol v2) ---------------------------------------

  /**
   * What happens to the browser's paused copy of a capture, given the row the
   * app reported (`null` when the app has no such row).
   *
   * Three answers only:
   *   "wait"    the app is asking the user: leave the browser's copy paused.
   *   "take"    the app owns the bytes now: the browser's copy can be cancelled.
   *   "release" the app said no, or never took it: resume the browser's copy,
   *             because a download the user asked for must never be lost.
   *
   * This is the rule that the old code got wrong: a paused copy was cancelled
   * before the app was asked, so a link the user never approved disappeared.
   */
  function copyDecision(row) {
    if (!row) return "wait";
    var status = String(row.status || "").toLowerCase();
    if (status.indexOf("approval") >= 0 || row.pending === true) return "wait";
    if (
      status === "downloading" ||
      status === "complete" ||
      status === "queued" ||
      status === "paused" ||
      status === "error"
    ) {
      return "take";
    }
    return "release";
  }

  function buildCapture(fields) {
    var f = fields || {};
    var capture = {
      v: PROTOCOL,
      action: "download",
      capture_id: f.captureId || makeCaptureId(f.url, f.salt),
      url: String(f.url || ""),
      filename: String(f.filename || ""),
      referrer: String(f.referrer || ""),
      page_url: String(f.pageUrl || ""),
      cookies: String(f.cookies || ""),
      user_agent: String(f.userAgent || ""),
      content_type: String(f.contentType || ""),
      content_length: Number(f.contentLength) > 0 ? Number(f.contentLength) : 0,
      is_media: !!(f.isMedia || f.stream),
      via: String(f.via || "")
    };
    if (f.stream) {
      capture.stream = {
        kind: String(f.stream.kind || "hls"),
        manifest_url: String(f.stream.manifestUrl || f.stream.manifest_url || f.url)
      };
    }
    if (f.pair && f.pair.videoUrl) {
      capture.pair = {
        video_url: String(f.pair.videoUrl),
        audio_url: String(f.pair.audioUrl || ""),
        name: String(f.pair.name || "")
      };
    }
    if (f.pageTitle) capture.page_title = String(f.pageTitle);
    if (f.category) capture.category = String(f.category);
    return capture;
  }

  // --- runtime (queue + dedupe + transport) --------------------------------

  function createRuntime(adapters) {
    var storage = adapters.storage;
    var send = adapters.send;
    var now = adapters.now || function () { return Date.now(); };
    var notify = adapters.notify || function () {};

    var KEY_QUEUE = "fg.queue";
    var KEY_TAKEN = "fg.taken";
    var KEY_SETTINGS = "fg.settings";

    var queue = [];
    var taken = {};
    var settings = normalizeSettings(null);
    var flushing = false;
    var ready = false;

    async function load() {
      var data = (await storage.get([KEY_QUEUE, KEY_TAKEN, KEY_SETTINGS])) || {};
      queue = Array.isArray(data[KEY_QUEUE]) ? data[KEY_QUEUE] : [];
      taken = data[KEY_TAKEN] && typeof data[KEY_TAKEN] === "object" ? data[KEY_TAKEN] : {};
      if (data[KEY_SETTINGS]) settings = normalizeSettings(data[KEY_SETTINGS]);
      ready = true;
    }

    async function saveQueue() {
      await storage.set(KEY_QUEUE, queue);
    }

    async function saveTaken() {
      var limit = now();
      var cleaned = {};
      Object.keys(taken).forEach(function (key) {
        if (taken[key] > limit) cleaned[key] = taken[key];
      });
      taken = cleaned;
      await storage.set(KEY_TAKEN, taken);
    }

    function takenKey(url) {
      return String(url || "").split("#")[0];
    }

    function isTaken(url) {
      var key = takenKey(url);
      var until = taken[key];
      return typeof until === "number" && until > now();
    }

    function markTaken(url, ttl) {
      taken[takenKey(url)] = now() + (ttl || TAKEN_TTL_MS);
      return saveTaken();
    }

    /**
     * Adds a capture to the durable queue. It is written before the transport
     * is tried, so a service-worker restart never loses it.
     */
    async function enqueue(capture) {
      if (!capture || !capture.url) return { queued: false, reason: "no-url" };
      if (!capture.capture_id) capture.capture_id = makeCaptureId(capture.url);
      if (isTaken(capture.url)) return { queued: false, reason: "taken", capture_id: capture.capture_id };
      var existing = queue.find(function (entry) { return entry.capture_id === capture.capture_id; });
      if (existing) return { queued: false, reason: "in-queue", capture_id: capture.capture_id };
      queue.push({
        capture_id: capture.capture_id,
        payload: capture,
        attempts: 0,
        next_at: 0,
        created: now()
      });
      await saveQueue();
      setTimeout(function () { flush().catch(function () {}); }, 0);
      return { queued: true, capture_id: capture.capture_id };
    }

    function backoffFor(attempts) {
      var index = Math.min(attempts, BACKOFF_MS.length - 1);
      return BACKOFF_MS[index];
    }

    async function flush() {
      if (!ready) await load();
      if (flushing) return { busy: true };
      flushing = true;
      var delivered = 0;
      var failed = 0;
      try {
        for (var i = 0; i < queue.length; i++) {
          var entry = queue[i];
          if (entry.next_at && entry.next_at > now()) continue;
          var response = null;
          var error = null;
          try {
            response = await send(entry.payload);
          } catch (err) {
            error = err;
          }
          var status = response && response.status;
          if (!error && (status === "ok" || status === "queued")) {
            queue.splice(i, 1);
            i--;
            delivered++;
            await markTaken(entry.payload.url);
          } else if (!error && response && response.rejected) {
            // The app refused the link for good: retrying changes nothing.
            queue.splice(i, 1);
            i--;
            notify("FlowGet refused a link: " + (response.message || "rejected"));
          } else {
            entry.attempts = (entry.attempts || 0) + 1;
            entry.last_error = error ? String(error.message || error) : String((response && response.message) || "no answer");
            if (entry.attempts >= MAX_ATTEMPTS) {
              queue.splice(i, 1);
              i--;
              notify("FlowGet did not take " + (entry.payload.filename || entry.payload.url));
            } else {
              entry.next_at = now() + backoffFor(entry.attempts);
              failed++;
            }
          }
        }
        await saveQueue();
      } finally {
        flushing = false;
      }
      return { delivered: delivered, failed: failed, remaining: queue.length };
    }

    async function setSettings(raw) {
      settings = normalizeSettings(raw);
      await storage.set(KEY_SETTINGS, settings);
      return settings;
    }

    return {
      get settings() { return settings; },
      get queueSize() { return queue.length; },
      get ready() { return ready; },
      HOST: HOST,
      init: load,
      setSettings: setSettings,
      shouldCapture: function (item, options) { return shouldCapture(item, settings, options); },
      enqueue: enqueue,
      flush: flush,
      isTaken: isTaken,
      markTaken: markTaken,
      debug: function () { return { queue: queue.slice(), taken: Object.assign({}, taken) }; }
    };
  }

  root.FG = {
    HOST: HOST,
    PROTOCOL: PROTOCOL,
    DEFAULT_FILE_TYPES: DEFAULT_FILE_TYPES,
    DEFAULT_EXCLUDED: DEFAULT_EXCLUDED,
    hash32: hash32,
    makeCaptureId: makeCaptureId,
    baseName: baseName,
    fileExtension: fileExtension,
    isStreamUrl: isStreamUrl,
    isMediaMime: isMediaMime,
    isPrivateHost: isPrivateHost,
    siteMatches: siteMatches,
    normalizeSettings: normalizeSettings,
    blockedSites: blockedSites,
    pickImages: pickImages,
    copyDecision: copyDecision,
    shouldCapture: shouldCapture,
    buildCapture: buildCapture,
    createRuntime: createRuntime
  };
})(typeof globalThis !== "undefined" ? globalThis : this);
