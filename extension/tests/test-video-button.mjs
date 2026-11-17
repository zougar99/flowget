// The check of the "Download this video" button.
//
// The page is opened in a real browser, `content.js` is run in it exactly as
// the browser runs a content script (the `chrome.runtime` bridge is mocked),
// and then the button and its format list are looked at.
//
//   node tests/test-video-button.mjs <url>
//
// It prints one line per check and a last line with the number of checks that
// passed.

const url = process.argv[2] || "http://127.0.0.1:8765/tests/youtube-mock.html";

const checks = [];
function check(name, ok, detail) {
  checks.push({ name, ok: !!ok, detail: detail === undefined ? "" : String(detail) });
}

// The mock of the bridge between the page and the background script.
const BRIDGE = `
  window.__flowget = { messages: [], rules: { enabled: true, fileTypes: [], excludedSites: [], running: true, videoButton: true } };
  window.chrome = {
    runtime: {
      lastError: null,
      sendMessage: (message, callback) => {
        window.__flowget.messages.push(message);
        if (message && message.action === "getCaptureRules") {
          callback({ success: true, rules: window.__flowget.rules });
          return;
        }
        if (message && message.action === "downloadLinks") {
          callback({ success: true, added: (message.links || []).length, failed: 0 });
          return;
        }
        callback({ success: true });
      },
      onMessage: { addListener: (fn) => { window.__flowget.onMessage = fn; } }
    },
    storage: { sync: { get: () => {}, set: () => {} } },
    downloads: { onCreated: { addListener: () => {} } },
    webRequest: { onBeforeRequest: { addListener: () => {} } }
  };
`;

async function run() {
  const { chromium } = await import("playwright");

  const browser = await chromium.launch({ headless: true });
  const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });

  const consoleErrors = [];
  page.on("pageerror", (error) => consoleErrors.push(String(error)));
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });

  await page.addInitScript(BRIDGE);
  await page.goto(url, { waitUntil: "domcontentloaded" });

  // The content script of the browser, run in the page.
  await page.addScriptTag({ url: "/chrome/content.js" });

  // The button is placed over the video.
  await page.waitForSelector("#flowget-video-host", { timeout: 5000 }).catch(() => {});
  const host = await page.$("#flowget-video-host");
  check("the video button is placed on the page", !!host);

  if (host) {
    const wrap = await page.evaluate(() => {
      const root = document.getElementById("flowget-video-host").shadowRoot;
      const box = root.querySelector(".wrap");
      return {
        shown: !!box && box.classList.contains("show"),
        label: root.querySelector(".btn span")?.textContent || "",
        top: box ? parseFloat(getComputedStyle(box).top) : -1,
        left: box ? parseFloat(getComputedStyle(box).left) : -1
      };
    });
    check("the button is shown", wrap.shown, "label=" + wrap.label);
    check(
      "the button sits on the top left of the video",
      wrap.top >= 0 && wrap.left >= 0 && wrap.top < 120 && wrap.left < 120,
      "top=" + wrap.top + " left=" + wrap.left
    );
  }

  // The list of the formats.
  await page.evaluate(() => {
    const root = document.getElementById("flowget-video-host").shadowRoot;
    root.querySelector(".btn").click();
  });
  await page
    .waitForFunction(
      () => {
        const root = document.getElementById("flowget-video-host").shadowRoot;
        return root.querySelectorAll(".list .item").length > 0;
      },
      { timeout: 8000 }
    )
    .catch(() => {});

  const rows = await page.evaluate(() => {
    const root = document.getElementById("flowget-video-host").shadowRoot;
    return Array.from(root.querySelectorAll(".list .item")).map((item) => ({
      kind: item.querySelector(".kind")?.textContent || "",
      name: item.querySelector(".name")?.textContent || "",
      size: item.querySelector(".size")?.textContent || ""
    }));
  });

  check("the formats of the video are listed", rows.length > 0, rows.length + " rows");
  check(
    "the progressive MP4 is offered (720p)",
    rows.some((r) => /720p/.test(r.name) && /MP4/.test(r.name)),
    JSON.stringify(rows.map((r) => r.name))
  );
  check(
    "the audio of the video is offered (M4A)",
    rows.some((r) => r.kind === "AUDIO" && /M4A/.test(r.name)),
    JSON.stringify(rows.filter((r) => r.kind === "AUDIO").map((r) => r.name))
  );
  check(
    "the audio of the video is offered (WEBM / opus)",
    rows.some((r) => r.kind === "AUDIO" && /WEBA/.test(r.name)),
    JSON.stringify(rows.filter((r) => r.kind === "AUDIO").map((r) => r.name))
  );
  check(
    "the video without sound is marked as such",
    rows.some((r) => /video only/i.test(r.name)),
    JSON.stringify(rows.filter((r) => /video only/i.test(r.name)).map((r) => r.name))
  );
  check(
    "the format that has no link is left out",
    !rows.some((r) => /DEADBEEF/.test(r.name)),
    "the signatureCipher format must not be listed"
  );
  check(
    "the size of the format is shown",
    rows.some((r) => /\d/.test(r.size)),
    JSON.stringify(rows.map((r) => r.size))
  );

  // "Get" hands the file over to the app.
  const sent = await page.evaluate(async () => {
    const root = document.getElementById("flowget-video-host").shadowRoot;
    const get = root.querySelector(".list .item .get");
    if (!get) return null;
    get.click();
    await new Promise((resolve) => setTimeout(resolve, 500));
    const call = window.__flowget.messages.find((m) => m.action === "downloadLinks");
    return call ? { count: (call.links || []).length, link: (call.links || [])[0] } : null;
  });

  check("the file is handed over to the app", !!sent, sent ? sent.count + " links" : "no message");
  if (sent && sent.link) {
    check(
      "the file name of the format is kept",
      /\.mp4$|\.m4a$|\.weba$|\.webm$/.test(sent.link.filename || ""),
      sent.link.filename
    );
    check(
      "the link of the format is kept",
      /googlevideo\.com/.test(sent.link.url || ""),
      sent.link.url
    );
  }

  check("the page has no error", consoleErrors.length === 0, consoleErrors.join(" | "));

  await browser.close();

  let passed = 0;
  for (const item of checks) {
    if (item.ok) passed += 1;
    console.log(
      (item.ok ? "  ok   " : "  FAIL ") + item.name + (item.detail ? "  (" + item.detail + ")" : "")
    );
  }
  console.log("\n" + passed + "/" + checks.length + " checks passed");
  process.exit(passed === checks.length ? 0 : 1);
}

run().catch((error) => {
  console.error("ERROR:", error && error.message ? error.message : error);
  process.exit(1);
});
