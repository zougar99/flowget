// FlowGet popup — the extension is one tool with the desktop app.

const HOST = "com.flowget.host";

function sendNative(message) {
  return new Promise((resolve, reject) => {
    try {
      chrome.runtime.sendNativeMessage(HOST, message, (response) => {
        if (chrome.runtime.lastError) reject(new Error(chrome.runtime.lastError.message));
        else resolve(response);
      });
    } catch (e) { reject(e); }
  });
}

function toBackground(message) {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendMessage(message, (response) => resolve(response));
    } catch (e) { resolve({ success: false, error: String(e) }); }
  });
}

function el(id) { return document.getElementById(id); }

async function checkConnection() {
  const status = el("status");
  try {
    const response = await sendNative({ action: "ping" });
    if (response && response.running) {
      status.textContent = "✓ Connected — FlowGet is running";
      status.className = "status connected";
    } else {
      status.textContent = "✓ Bridge ok — start FlowGet to download";
      status.className = "status disconnected";
    }
  } catch (error) {
    status.textContent = "✗ " + ((error && error.message) || "host not found");
    status.className = "status disconnected";
    status.title = "Run app\\install.ps1 once, then reload the extension.";
  }
}

// Settings are loaded from the app and saved back to it: one source of truth.
async function loadAutoCapture() {
  const result = await toBackground({ action: "getSettings" });
  const enabled = !result || result.running !== false || !!(result.settings && result.settings.autoCaptureEnabled);
  const value = result && result.settings ? result.settings.autoCaptureEnabled !== false : enabled;
  const toggle = el("autoCaptureToggle");
  if (toggle) {
    toggle.checked = value;
    toggle.classList.toggle("active", value);
  }
}

async function toggleAutoCapture(enabled) {
  const current = await toBackground({ action: "getSettings" });
  const settings = Object.assign({}, (current && current.settings) || {}, { autoCaptureEnabled: enabled });
  await toBackground({ action: "saveSettings", settings: settings });
  const toggle = el("autoCaptureToggle");
  if (toggle) toggle.classList.toggle("active", enabled);
}

async function loadCategories() {
  const result = await toBackground({ action: "getCategories" });
  const select = el("category");
  if (!select) return;
  const selected = await toBackground({ action: "getCategory" });
  const current = selected && selected.category ? selected.category : "";
  select.innerHTML = '<option value="">Automatic (by file type)</option>';
  for (const name of (result && result.categories) || []) {
    const option = document.createElement("option");
    option.value = name;
    option.textContent = name;
    if (name === current) option.selected = true;
    select.appendChild(option);
  }
}

function humanBytes(bytes) {
  const n = Number(bytes) || 0;
  if (n < 1024) return n + " B";
  if (n < 1024 * 1024) return (n / 1024).toFixed(1) + " KB";
  if (n < 1024 * 1024 * 1024) return (n / 1024 / 1024).toFixed(1) + " MB";
  return (n / 1024 / 1024 / 1024).toFixed(2) + " GB";
}

async function loadDownloads() {
  const box = el("downloads");
  if (!box) return;
  const result = await toBackground({ action: "getDownloads" });
  const items = (result && result.downloads) || [];
  const active = items.filter((d) => d.status === "Downloading" || d.status === "Queued" || d.status === "Paused");
  if (!active.length) {
    box.className = "empty";
    box.textContent = "No active downloads.";
    return;
  }
  box.className = "";
  box.innerHTML = "";
  for (const d of active.slice(0, 6)) {
    const div = document.createElement("div");
    div.className = "dl";
    const size = Number(d.size) || 0;
    const done = Number(d.downloaded) || 0;
    const pct = size > 0 ? Math.min(100, Math.round((done / size) * 100)) : 0;
    const speed = (Number(d.speed) || 0) > 0 ? " · " + humanBytes(d.speed) + "/s" : "";
    div.innerHTML =
      '<div class="dl-name" title="' + (d.filename || "") + '">' + (d.filename || "download") + '</div>' +
      '<div class="dl-meta">' + (d.status || "") + " · " + pct + "%" + speed + '</div>' +
      '<div class="bar"><span style="width:' + pct + '%"></span></div>' +
      '<div class="dl-actions" data-id="' + d.id + '">' +
        (d.status === "Downloading" || d.status === "Queued"
          ? '<button data-do="pause">Pause</button>' : '') +
        (d.status === "Paused"
          ? '<button data-do="resume">Resume</button>' : '') +
        '<button data-do="open">Folder</button>' +
        '<button data-do="remove">Remove</button>' +
      '</div>';
    box.appendChild(div);
  }
  box.querySelectorAll(".dl-actions button").forEach((btn) => {
    btn.addEventListener("click", async (event) => {
      event.stopPropagation();
      const id = btn.parentElement.getAttribute("data-id");
      await toBackground({ action: "downloadAction", downloadAction: btn.getAttribute("data-do"), id: id });
      loadDownloads();
    });
  });
}

async function downloadSelected() {
  const result = await toBackground({ action: "downloadSelected" });
  if (result && result.success) {
    alert((result.added || 0) + " link(s) sent to FlowGet.");
    loadDownloads();
  } else alert((result && result.error) || "No links were selected.");
}

async function showPageLinks() {
  const card = el("pageLinksCard");
  const box = el("pageLinks");
  card.style.display = "block";
  box.className = "empty";
  box.textContent = "Looking for links…";
  const result = await toBackground({ action: "getPageLinks" });
  const links = (result && result.links) || [];
  box.innerHTML = "";
  if (!links.length) {
    box.textContent = "No downloadable links were found on this page.";
    return;
  }
  for (const link of links) {
    const row = document.createElement("label");
    row.className = "link-row";
    const check = document.createElement("input");
    check.type = "checkbox";
    check.checked = true;
    check.value = link.url;
    const text = document.createElement("span");
    text.textContent = link.filename || link.url;
    text.title = link.url;
    row.appendChild(check);
    row.appendChild(text);
    box.appendChild(row);
  }
}

async function downloadChecked() {
  const box = el("pageLinks");
  const urls = Array.from(box.querySelectorAll("input:checked")).map((i) => i.value);
  if (!urls.length) { alert("Check at least one link."); return; }
  const links = urls.map((url) => ({ url: url, filename: url.split("/").pop().split("?")[0] || "download" }));
  const result = await toBackground({ action: "downloadLinks", links: links });
  if (result && result.success) { loadDownloads(); }
  else alert((result && result.error) || "The links were not accepted.");
}

async function quickAdd() {
  const input = el("urlInput");
  const url = (input && input.value || "").trim();
  if (!/^https?:\/\//i.test(url)) { alert("Enter a full http:// or https:// link."); return; }
  const filename = decodeURIComponent(url.split("/").pop().split("?")[0] || "download");
  const result = await toBackground({ action: "downloadLink", url: url, filename: filename });
  if (result && result.success) { input.value = ""; loadDownloads(); }
  else alert((result && result.error) || "FlowGet did not take the link.");
}

async function openApp() {
  try { await sendNative({ action: "show" }); window.close(); }
  catch (e) { alert("Error: " + e.message); }
}
async function sniffMedia() {
  try { await sendNative({ action: "sniff_media" }); window.close(); }
  catch (e) { alert("Error: " + e.message); }
}
async function downloadCursor() {
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (!tab) return;
    const response = await chrome.tabs.sendMessage(tab.id, { action: "getLinkAtCursor" });
    if (response && response.url) {
      const filename = decodeURIComponent(response.url.split("/").pop() || "download");
      await toBackground({ action: "downloadLink", url: response.url, filename: filename, referrer: tab.url || "" });
      window.close();
    } else alert("Put the cursor on a link first, or use the box above.");
  } catch (e) { alert("Error: " + e.message); }
}
async function grabPage() {
  const result = await toBackground({ action: "grabPage" });
  if (result && result.success) window.close();
  else alert((result && result.error) || "The app did not open the grabber.");
}
async function importHistory() {
  const response = await toBackground({ action: "browserHistory" });
  if (response && response.success) { await sendNative({ action: "show" }); window.close(); }
  else alert((response && response.error) || "The browser did not answer.");
}
async function openSettings() {
  const result = await toBackground({ action: "openSettings" });
  if (result && result.success) window.close();
  else alert((result && result.error) || "Start FlowGet to change the settings.");
}
async function openAbout() {
  try { await sendNative({ action: "about" }); window.close(); }
  catch (e) { alert("Error: " + e.message); }
}

el("addUrl").addEventListener("click", quickAdd);
el("urlInput").addEventListener("keydown", (e) => { if (e.key === "Enter") quickAdd(); });
el("openApp").addEventListener("click", openApp);
el("grabPage").addEventListener("click", grabPage);
el("downloadSelected").addEventListener("click", downloadSelected);
el("showPageLinks").addEventListener("click", showPageLinks);
el("downloadChecked").addEventListener("click", downloadChecked);
el("sniffMedia").addEventListener("click", sniffMedia);
el("downloadLink").addEventListener("click", downloadCursor);
el("browserHistory").addEventListener("click", importHistory);
el("settings").addEventListener("click", openSettings);
el("about").addEventListener("click", openAbout);
el("category").addEventListener("change", (e) => toBackground({ action: "setCategory", category: e.target.value }));
const toggle = el("autoCaptureToggle");
if (toggle) toggle.addEventListener("change", (e) => toggleAutoCapture(e.target.checked));

checkConnection();
loadAutoCapture();
loadCategories();
loadDownloads();
setInterval(() => { checkConnection(); loadDownloads(); }, 3000);
