// End-to-end check of the capture path inside a real Chrome:
// it asks the FlowGet extension's service worker to start a download and
// checks that the link arrives in the desktop app.
//
//   node test-capture.mjs [url]
//
// Chrome must be started with:
//   --load-extension=<app>\extension\chrome
//   --remote-debugging-port=9222

const PORT = 9222;
const EXTENSION_ID = "lipnnafdccpiiccngcfnmcadeapcolah";
const URL_TO_CAPTURE =
  process.argv[2] ||
  "https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf";

async function listTargets() {
  const response = await fetch(`http://127.0.0.1:${PORT}/json/list`);
  return response.json();
}

async function openExtensionPage() {
  const url = `http://127.0.0.1:${PORT}/json/new?chrome-extension://${EXTENSION_ID}/popup.html`;
  try {
    await fetch(url, { method: "PUT" });
  } catch (e) {
    console.log("could not open the extension page:", e.message);
  }
}

function evaluate(wsUrl, expression) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const timer = setTimeout(() => reject(new Error("timeout")), 20000);
    ws.onopen = () => {
      ws.send(
        JSON.stringify({
          id: 1,
          method: "Runtime.evaluate",
          params: { expression, awaitPromise: true, returnByValue: true },
        })
      );
    };
    ws.onmessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.id === 1) {
        clearTimeout(timer);
        ws.close();
        resolve(message.result);
      }
    };
    ws.onerror = (event) => {
      clearTimeout(timer);
      reject(new Error("websocket error: " + (event.message || "unknown")));
    };
  });
}

(async () => {
  let targets = await listTargets();
  let worker = targets.find(
    (t) => t.type === "service_worker" && t.url.includes(EXTENSION_ID)
  );

  if (!worker) {
    console.log("the service worker is asleep, waking it up...");
    await openExtensionPage();
    await new Promise((r) => setTimeout(r, 3000));
    targets = await listTargets();
    worker = targets.find(
      (t) => t.type === "service_worker" && t.url.includes(EXTENSION_ID)
    );
  }

  if (!worker) {
    console.log("FAIL: the FlowGet service worker was not found in Chrome.");
    console.log("Is the extension loaded? Is Chrome started with --remote-debugging-port=9222?");
    process.exit(1);
  }

  console.log("service worker:", worker.url);

  const expression = `chrome.downloads.download({ url: ${JSON.stringify(
    URL_TO_CAPTURE
  )} }).then(id => "download id " + id).catch(e => "error: " + e.message)`;

  const result = await evaluate(worker.webSocketDebuggerUrl, expression);
  console.log("chrome says:", JSON.stringify(result.result));

  // The extension cancels the browser copy and sends the link to the app.
  await new Promise((r) => setTimeout(r, 4000));
  console.log("check %APPDATA%\\FlowGet\\browser.log and state.json for the capture.");
})().catch((error) => {
  console.error("FAIL:", error.message);
  process.exit(1);
});
