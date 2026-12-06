// Tests for the shared core. Run with: node --test tests/
import { readFileSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";

const source = readFileSync(new URL("../shared/core.js", import.meta.url), "utf8");
(0, eval)(source);
const FG = globalThis.FG;

function fakeStorage() {
  const data = {};
  return {
    data,
    async get(keys) {
      const list = Array.isArray(keys) ? keys : [keys];
      const out = {};
      for (const key of list) if (key in data) out[key] = JSON.parse(JSON.stringify(data[key]));
      return out;
    },
    async set(key, value) {
      data[key] = JSON.parse(JSON.stringify(value));
    }
  };
}

function makeRuntime(sendImpl) {
  const storage = fakeStorage();
  const calls = [];
  const rt = FG.createRuntime({
    storage,
    now: () => 1_000_000,
    notify: () => {},
    send: async (payload) => {
      calls.push(payload);
      return sendImpl ? sendImpl(payload, calls.length) : { status: "ok" };
    }
  });
  return { rt, storage, calls };
}

test("classifies files and streams", () => {
  assert.equal(FG.fileExtension("https://a.test/x/Film.MKV?token=1"), "mkv");
  assert.equal(FG.fileExtension("https://a.test/download.php?id=3"), "");
  // Chrome gives the whole path of a download: only the name travels.
  assert.equal(FG.baseName("C:\\Users\\a\\Downloads\\film.mkv"), "film.mkv");
  assert.equal(FG.baseName("/home/a/Downloads/film.mkv"), "film.mkv");
  assert.equal(FG.baseName("film.mkv"), "film.mkv");
  assert.equal(FG.baseName(""), "");
  assert.equal(FG.isStreamUrl("https://a.test/v/index.m3u8?x=1"), true);
  assert.equal(FG.isStreamUrl("https://a.test/v/manifest.mpd"), true);
  assert.equal(FG.isStreamUrl("https://a.test/v/film.mp4"), false);
  assert.equal(FG.isMediaMime("video/mp4"), true);
  assert.equal(FG.isMediaMime("text/html"), false);
  assert.equal(FG.siteMatches("*.example.com", "cdn.example.com"), true);
  assert.equal(FG.siteMatches("example.com", "cdn.example.com"), true);
  assert.equal(FG.siteMatches("example.com", "notexample.com"), false);
});

test("shouldCapture follows the app settings", () => {
  const settings = FG.normalizeSettings({ fileTypes: "zip mp4 exe", autoCapture: true, media: true });
  assert.deepEqual(FG.shouldCapture({ url: "https://a.test/x.zip" }, settings).capture, true);
  assert.equal(FG.shouldCapture({ url: "https://a.test/page.html" }, settings).reason, "no-extension");
  assert.equal(FG.shouldCapture({ url: "https://a.test/page.php", filename: "setup.EXE" }, settings).capture, true);
  assert.equal(FG.shouldCapture({ url: "https://a.test/v.m3u8" }, settings).stream, "hls");
  assert.equal(FG.shouldCapture({ url: "https://a.test/v.m3u8" }, FG.normalizeSettings({ media: false })).capture, false);
  assert.equal(FG.shouldCapture({ url: "https://microsoft.com/x.zip" }, FG.normalizeSettings({ excludedSites: "*.microsoft.com" })).reason, "excluded-site");
  assert.equal(FG.shouldCapture({ url: "http://127.0.0.1/x.zip" }, settings).reason, "local");
  assert.equal(FG.shouldCapture({ url: "https://a.test/x.zip", byExtensionId: "self" }, settings).reason, "own");
  assert.equal(FG.shouldCapture({ url: "https://a.test/x.zip" }, FG.normalizeSettings({ autoCapture: false })).reason, "auto-off");
  // A forced capture ignores the type and auto-capture rules.
  assert.equal(FG.shouldCapture({ url: "https://a.test/x.bin" }, FG.normalizeSettings({ autoCapture: false }), { force: true }).capture, true);
});

test("normalizeSettings accepts the app JSON and the old keys", () => {
  const fromApp = FG.normalizeSettings({ autoCapture: true, fileTypes: "zip pdf", excludedSites: "*.a.test\n*.b.test", captureDelayMs: 900 });
  assert.deepEqual(fromApp.fileTypes, ["zip", "pdf"]);
  assert.deepEqual(fromApp.excludedSites, ["*.a.test", "*.b.test"]);
  assert.equal(fromApp.captureDelayMs, 900);
  const fromOld = FG.normalizeSettings({ auto_capture: true, file_types: "mp4", capture_media: true });
  assert.deepEqual(fromOld.fileTypes, ["mp4"]);
  assert.equal(fromOld.media, true);
});

test("buildCapture produces the v2 payload", () => {
  const capture = FG.buildCapture({
    url: "https://cdn.test/v.m3u8?t=1",
    filename: "v.ts",
    referrer: "https://site.test/watch",
    cookies: "a=1",
    contentType: "application/x-mpegurl",
    isMedia: true,
    stream: { kind: "hls", manifestUrl: "https://cdn.test/v.m3u8?t=1" },
    salt: 7
  });
  assert.equal(capture.v, 2);
  assert.equal(capture.action, "download");
  assert.match(capture.capture_id, /^[0-9a-f]{8}-[0-9a-f]{8}$/);
  assert.equal(capture.stream.kind, "hls");
  assert.equal(capture.cookies, "a=1");
  assert.equal(capture.is_media, true);
  const pair = FG.buildCapture({ url: "https://y.test/v", pair: { videoUrl: "https://y.test/v", audioUrl: "https://y.test/a" } });
  assert.equal(pair.pair.audio_url, "https://y.test/a");
});

test("the queue is durable and delivered once", async () => {
  const { rt, calls } = makeRuntime();
  await rt.init();
  const capture = FG.buildCapture({ url: "https://a.test/x.zip", salt: 1 });
  const first = await rt.enqueue(capture);
  assert.equal(first.queued, true);
  const again = await rt.enqueue(capture);
  assert.equal(again.queued, false);
  assert.equal(again.reason, "in-queue");
  await new Promise((r) => setTimeout(r, 10));
  const result = await rt.flush();
  assert.equal(result.remaining, 0);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].capture_id, capture.capture_id);
  // A captured link is not captured again in the next minutes.
  const third = await rt.enqueue(FG.buildCapture({ url: "https://a.test/x.zip", salt: 2 }));
  assert.equal(third.queued, false);
  assert.equal(third.reason, "taken");
});

test("a failed delivery is retried with backoff, then dropped", async () => {
  let attempts = 0;
  const { rt } = makeRuntime(() => {
    attempts++;
    return { status: "error", message: "app did not answer" };
  });
  await rt.init();
  await rt.enqueue(FG.buildCapture({ url: "https://a.test/y.zip" }));
  await new Promise((r) => setTimeout(r, 10));
  for (let i = 0; i < 12; i++) {
    await rt.flush();
    if (rt.queueSize === 0) break;
    await new Promise((r) => setTimeout(r, 1));
  }
  assert.ok(attempts > 0, "the transport was tried");
  assert.ok(attempts <= 8, `at most 8 attempts, got ${attempts}`);
});

test("a permanent rejection is not retried", async () => {
  const { rt, calls } = makeRuntime(() => ({ status: "error", rejected: true, message: "bad url" }));
  await rt.init();
  await rt.enqueue(FG.buildCapture({ url: "https://a.test/z.zip" }));
  await new Promise((r) => setTimeout(r, 10));
  await rt.flush();
  assert.equal(rt.queueSize, 0);
  assert.equal(calls.length, 1);
});

test("the queue survives a restart of the runtime", async () => {
  const storage = fakeStorage();
  const send = async () => ({ status: "error", message: "closed" });
  const first = FG.createRuntime({ storage, send, now: () => 1000 });
  await first.init();
  await first.enqueue(FG.buildCapture({ url: "https://a.test/keep.zip", salt: 9 }));
  await new Promise((r) => setTimeout(r, 10));

  const second = FG.createRuntime({ storage, send, now: () => 1000 });
  await second.init();
  assert.equal(second.queueSize, 1);
  await second.flush();
  assert.equal(second.queueSize, 1, "still waiting for the app");
});

test("the settings the app offers all reach the extension", () => {
  // These four were shown in Preferences and dropped here: the extension only
  // read the names it knew, so changing them in the app did nothing.
  const s = FG.normalizeSettings({
    panelMaxLinks: 120,
    minImageKb: 40,
    imageExts: "png jpg",
    preferWebsocket: true,
    menuOpen: true
  });
  assert.equal(s.panelMaxLinks, 120);
  assert.equal(s.minImageKb, 40);
  assert.deepEqual(s.imageExts, ["png", "jpg"]);
  assert.equal(s.preferWebsocket, true);
  assert.equal(s.menuOpen, true);
  // Nonsense is clamped, never trusted: a page cannot ask for 10 000 links.
  assert.equal(FG.normalizeSettings({ panelMaxLinks: 100000 }).panelMaxLinks, 500);
  assert.equal(FG.normalizeSettings({ panelMaxLinks: -5 }).panelMaxLinks, 10);
});

test("the excluded sites are patterns, and they match the host", () => {
  const blocked = FG.blockedSites({ excludedSites: "*.bank.com\nexample.org\nlocalhost:3000" });
  assert.equal(blocked("api.bank.com"), true);
  assert.equal(blocked("bank.com"), false);
  assert.equal(blocked("example.org"), true);
  assert.equal(blocked("example.org.uk"), false, "a pattern is the whole host");
  assert.equal(blocked("shop.com"), false);
});

test("all images keeps the visible ones the user asked for", () => {
  const images = [
    { url: "https://a/1.jpg", name: "1.jpg", width: 800, bytes: 400000 },
    { url: "https://a/2.png", name: "2.png", width: 40, bytes: 400000 },
    { url: "https://a/3.gif", name: "3.gif", width: 800, bytes: 900 },
    { url: "https://a/4.txt", name: "4.txt", width: 800, bytes: 400000 },
    { url: "https://a/1.jpg", name: "1.jpg", width: 800, bytes: 400000 }
  ];
  const picked = FG.pickImages(images, FG.normalizeSettings({ minImageKb: 10, imageExts: "jpg png" }));
  assert.deepEqual(picked.map((i) => i.name), ["1.jpg"], "the pixel, the gif, the text file and the repeat go");
});

test("the browser copy is released, never stolen", () => {
  // The rule the old extension broke: a paused copy was cancelled before the
  // app was asked. Now the answer comes from the app's row.
  const { copyDecision } = FG;
  assert.equal(copyDecision(null), "wait", "no row yet is not a yes");
  assert.equal(copyDecision({ status: "Waiting for approval", pending: true }), "wait");
  assert.equal(copyDecision({ status: "PendingApproval", pending: true }), "wait");
  assert.equal(copyDecision({ status: "Downloading" }), "take");
  assert.equal(copyDecision({ status: "Complete" }), "take");
  assert.equal(copyDecision({ status: "Queued" }), "take");
  assert.equal(copyDecision({ status: "Paused" }), "take");
  assert.equal(copyDecision({ status: "Error" }), "take");
  // A rejected row is removed from the app, so the row arrives as null above;
  // anything the app does not call a real state is released to the user.
  assert.equal(copyDecision({ status: "" }), "release");
  assert.equal(copyDecision({ status: "Removed" }), "release");
});

test("a capture that waits is never a captured file in the notice", () => {
  // `buildCapture` itself must not say the file was taken: the flag that the
  // app returns decides, and it is `pending` until the user says yes.
  const capture = FG.buildCapture({ url: "https://a.test/f.zip", filename: "f.zip" });
  assert.equal(capture.action, "download");
  assert.equal(capture.pending, undefined, "the capture is a question, not a claim");
  assert.ok(capture.capture_id);
});
