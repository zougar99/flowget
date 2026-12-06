/* FlowGet integration — the popup: app state, the media of the tab, and a
 * quick way to hand a link over. */
"use strict";

var dot = document.getElementById("dot");
var stateText = document.getElementById("state");
var note = document.getElementById("note");
var urlBox = document.getElementById("url");
var mediaList = document.getElementById("media");
var downloadList = document.getElementById("list");

function send(message) {
  return new Promise(function (resolve) {
    chrome.runtime.sendMessage(message, function (answer) {
      resolve(answer || null);
    });
  });
}

function setConnected(running, error) {
  dot.className = "dot" + (running ? " on" : error ? " err" : "");
  stateText.textContent = running ? "app running" : error ? "app not found" : "app closed";
  stateText.title = error || "";
}

function say(text) {
  note.textContent = text || "";
  if (text) setTimeout(function () { if (note.textContent === text) note.textContent = ""; }, 4000);
}

function renderMedia(items) {
  mediaList.innerHTML = "";
  if (!items || !items.length) {
    mediaList.innerHTML = '<li class="empty">No video found.</li>';
    return;
  }
  items.slice(0, 8).forEach(function (item) {
    var li = document.createElement("li");
    var name = document.createElement("span");
    name.className = "name";
    name.textContent = item.filename || item.url.split("/").pop() || item.url;
    name.title = item.url;
    var kind = document.createElement("span");
    kind.className = "kind " + (
      /hls|dash|stream/i.test(String(item.kind || "")) ? "run" : ""
    );
    kind.textContent = String(item.kind || "file").toUpperCase();
    var button = document.createElement("button");
    button.textContent = "Get";
    button.addEventListener("click", async function () {
      button.disabled = true;
      var answer = await send({ action: "capture", url: item.url, filename: item.filename || "" });
      say(answer && answer.ok ? "Sent to FlowGet." : (answer && answer.message) || "Could not send.");
      button.disabled = false;
      refreshList();
    });
    li.append(name, kind, button);
    mediaList.appendChild(li);
  });
}

function renderDownloads(rows) {
  downloadList.innerHTML = "";
  if (!rows || !rows.length) {
    downloadList.innerHTML = '<li class="empty">Nothing in the list.</li>';
    return;
  }
  rows.slice(0, 5).forEach(function (row) {
    var li = document.createElement("li");
    var name = document.createElement("span");
    name.className = "name";
    name.textContent = row.filename || row.url;
    name.title = row.url;
    var percent = row.size > 0 ? Math.round((row.downloaded / row.size) * 100) + "%" : "";
    var pending = row.pending === true ||
      /approval|atente|انتظار/i.test(String(row.status || ""));
    var kind = document.createElement("span");
    // Prism's status tokens in the popup too: the same green, amber, red and
    // blue as the row of the app.
    var status = String(row.status || "");
    kind.className = "kind " + (
      /complet|done|finish/i.test(status) ? "done" :
      /error|fail|refus/i.test(status) ? "wait" :
      /run|download/i.test(status) ? "run" : ""
    );
    kind.textContent = (status || "") + (percent ? " · " + percent : "");
    li.append(name, kind);
    // A capture that waits for the user has its answer here too: clicking
    // Download is the same yes as the button in the app, and Reject gives the
    // file back to the browser without downloading anything.
    if (pending) {
      var yes = document.createElement("button");
      yes.textContent = "Download";
      yes.addEventListener("click", function () {
        send({ action: "approve", id: row.id }).then(refreshList);
      });
      var no = document.createElement("button");
      no.textContent = "Reject";
      no.addEventListener("click", function () {
        send({ action: "reject", id: row.id }).then(refreshList);
      });
      li.append(yes, no);
    }
    // A running row carries its bar: the number is not the only thing the eye
    // can read at a glance.
    if (row.size > 0 && row.downloaded > 0 && row.downloaded < row.size) {
      var bar = document.createElement("div");
      bar.className = "bar";
      var fill = document.createElement("i");
      fill.style.width = Math.max(2, Math.min(100, (row.downloaded / row.size) * 100)) + "%";
      bar.appendChild(fill);
      li.appendChild(bar);
      li.style.flexWrap = "wrap";
      bar.style.flexBasis = "100%";
    }
    downloadList.appendChild(li);
  });
}

async function refreshList() {
  var status = await send({ action: "status" });
  setConnected(!!(status && status.running), status && status.error);
  if (!status || !status.running) return;
  var answer = await send({ action: "list" });
  if (answer && Array.isArray(answer.downloads)) renderDownloads(answer.downloads);
}

async function scanTab() {
  var tabs = await new Promise(function (resolve) {
    chrome.tabs.query({ active: true, currentWindow: true }, resolve);
  });
  var tab = tabs && tabs[0];
  if (!tab) return;
  try {
    var answer = await chrome.tabs.sendMessage(tab.id, { action: "getMedia" });
    renderMedia(answer && answer.items);
  } catch (_) {
    renderMedia([]);
  }
}

document.getElementById("add").addEventListener("click", async function () {
  var url = urlBox.value.trim();
  if (!url) return;
  urlBox.value = "";
  var tabs = await new Promise(function (resolve) {
    chrome.tabs.query({ active: true, currentWindow: true }, resolve);
  });
  var answer = await send({ action: "capture", url: url, filename: "" });
  say(answer && answer.ok ? "Sent to FlowGet." : (answer && answer.message) || "Could not send.");
  refreshList();
});

urlBox.addEventListener("keydown", function (event) {
  if (event.key === "Enter") document.getElementById("add").click();
});

document.getElementById("scan").addEventListener("click", scanTab);
document.getElementById("images").addEventListener("click", async function () {
  say("Sending the images of the page…");
  var answer = await send({ action: "captureImages" });
  say((answer && answer.message) || "Could not send the images.");
  refreshList();
});
document.getElementById("open").addEventListener("click", function () {
  send({ action: "openApp" });
});
document.getElementById("settings").addEventListener("click", function () {
  chrome.runtime.openOptionsPage();
});

send({ action: "getSettings" }).then(function (answer) {
  if (!answer || !answer.settings) return;
  var types = answer.settings.fileTypes;
  if (Array.isArray(types) && types.length) {
    urlBox.placeholder = "Paste a link (" + types.length + " types captured)";
  }
});

refreshList();
scanTab();
