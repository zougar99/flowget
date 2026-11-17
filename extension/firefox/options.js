// Settings live in the app. This page only shows them and opens the app.

function send(message) {
  return new Promise((resolve) => {
    try { chrome.runtime.sendMessage(message, (response) => resolve(response)); }
    catch (e) { resolve({ success: false, error: String(e) }); }
  });
}

function showSettings(settings) {
  const box = document.getElementById("settings");
  if (!box || !settings) return;
  const rows = [
    ["Auto-capture downloads", settings.autoCaptureEnabled],
    ["Capture media streams", settings.captureMedia],
    ["Show browser notifications", settings.showNotifications],
    ["Video button on pages", settings.videoButton],
    ["Ask before downloading", settings.askBeforeDownload],
    ["Alt+click takeover", settings.altClick],
    ["Page panel", settings.panel],
    ["Notify when finished", settings.notifyComplete],
    ["Send the referrer", settings.sendReferrer],
    ["Capture local links", settings.captureLocal],
    ["Prefer WebSocket", settings.preferWebsocket],
    ["Panel links", settings.panelMaxLinks],
    ["Socket wait (ms)", settings.captureDelayMs],
    ["Smallest image (KB)", settings.minImageKb]
  ];
  box.innerHTML = "";
  for (const [label, value] of rows) {
    const row = document.createElement("div");
    row.className = "row";
    const v = value === true ? "on" : value === false ? "off" : (value === undefined || value === null ? "—" : String(value));
    row.innerHTML = '<span class="key">' + label + '</span><span class="val">' + v + '</span>';
    box.appendChild(row);
  }
}

async function init() {
  const result = await send({ action: "getSettings" });
  if (result && result.success && result.settings) {
    showSettings(result.settings);
    document.getElementById("note").textContent = result.running
      ? "The app is running — click the button to change these."
      : "The app is not running — the last values it saved are shown.";
  } else {
    document.getElementById("note").textContent = "The app is not reachable. Start FlowGet, then reload this page.";
  }
}

document.getElementById("openApp").addEventListener("click", async () => {
  const result = await send({ action: "openSettings" });
  document.getElementById("note").textContent = result && result.success
    ? "Opened in the app."
    : "Could not reach the app. Start FlowGet and try again.";
});

init();
