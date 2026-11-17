// FlowGet Chrome Extension Popup

const HOST = "com.flowget.host";
const STORAGE_KEY_AUTO_CAPTURE = "flowget_auto_capture_enabled";

function sendNativeMessage(message) {
  return new Promise((resolve, reject) => {
    try {
      chrome.runtime.sendNativeMessage(HOST, message, (response) => {
        if (chrome.runtime.lastError) {
          reject(new Error(chrome.runtime.lastError.message));
        } else {
          resolve(response);
        }
      });
    } catch (e) {
      reject(e);
    }
  });
}

async function checkConnection() {
  const statusEl = document.getElementById("status");
  try {
    const response = await sendNativeMessage({ action: "ping" });
    if (response && response.running) {
      statusEl.textContent = "✓ FlowGet app connected";
      statusEl.className = "status connected";
    } else {
      statusEl.textContent = "✓ Bridge ok — the desktop app is not running";
      statusEl.className = "status disconnected";
    }
  } catch (error) {
    const message = (error && error.message) || "FlowGet host not found";
    statusEl.textContent = "✗ " + message;
    statusEl.className = "status disconnected";
    statusEl.title =
      "Run app\\install.ps1 once, then reload the extension in the browser.";
  }
}

async function loadAutoCaptureStatus() {
  try {
    // Read directly from extension storage (not native host)
    const result = await chrome.storage.sync.get(STORAGE_KEY_AUTO_CAPTURE);
    const enabled = result[STORAGE_KEY_AUTO_CAPTURE] !== false; // default true
    const toggle = document.getElementById("autoCaptureToggle");
    if (toggle) {
      toggle.checked = enabled;
      document.getElementById("autoCaptureStatus").textContent = enabled ? "ON" : "OFF";
      document.getElementById("autoCaptureStatus").className = enabled ? "badge on" : "badge off";
    }
  } catch (error) {
    console.warn("Could not load auto-capture status:", error);
  }
}

async function toggleAutoCapture(enabled) {
  try {
    // Write directly to extension storage (read by background.js)
    await chrome.storage.sync.set({ [STORAGE_KEY_AUTO_CAPTURE]: enabled });
    loadAutoCaptureStatus();
  } catch (error) {
    console.error("Failed to toggle auto-capture:", error);
  }
}

async function openApp() {
  try {
    await sendNativeMessage({ action: "show" });
    window.close();
  } catch (error) {
    alert("Error: " + error.message);
  }
}

async function sniffMedia() {
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (!tab || !tab.url) {
      alert("No active tab");
      return;
    }
    await sendNativeMessage({
      action: "sniff_media",
      url: tab.url,
      referrer: tab.url
    });
    window.close();
  } catch (error) {
    alert("Error: " + error.message);
  }
}

async function downloadLink() {
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (!tab) return;

    const response = await chrome.tabs.sendMessage(tab.id, { action: "getLinkAtCursor" });
    if (response && response.url) {
      const filename = response.url.split("/").pop() || "";
      await sendNativeMessage({
        action: "download",
        url: response.url,
        filename: decodeURIComponent(filename),
        referrer: tab.url || ""
      });
      window.close();
    } else {
      alert("No link found under cursor. Right-click a link instead.");
    }
  } catch (error) {
    alert("Error: " + error.message);
  }
}

async function openSettings() {
  chrome.runtime.openOptionsPage();
  window.close();
}

/// Asks the app for the list of the downloads the browser made before.
async function importBrowserHistory() {
  try {
    // The app asks this background page for the history of the browser.
    const response = await chrome.runtime.sendMessage({
      action: "browserHistory"
    });
    if (response && response.success) {
      await sendNativeMessage({ action: "show" });
      window.close();
    } else {
      alert((response && response.error) || "The browser did not answer.");
    }
  } catch (error) {
    alert("Error: " + error.message);
  }
}

async function openAbout() {
  await sendNativeMessage({ action: "about" });
  window.close();
}

document.getElementById("openApp").addEventListener("click", openApp);
document.getElementById("sniffMedia").addEventListener("click", sniffMedia);
document.getElementById("downloadLink").addEventListener("click", downloadLink);
document.getElementById("browserHistory").addEventListener("click", importBrowserHistory);
document.getElementById("settings").addEventListener("click", openSettings);
document.getElementById("about").addEventListener("click", openAbout);

const autoCaptureToggle = document.getElementById("autoCaptureToggle");
if (autoCaptureToggle) {
  autoCaptureToggle.addEventListener("change", (e) => {
    toggleAutoCapture(e.target.checked);
  });
}

// Check connection on load
checkConnection();
loadAutoCaptureStatus();

// Re-check every 5 seconds
setInterval(() => {
  checkConnection();
  loadAutoCaptureStatus();
}, 5000);