# FlowGet

A download manager for Windows (Rust + egui) with a browser extension that hands
links over to the app. Hosted as a private repository.

## Updates

The app checks for a new version when it opens (Preferences → General → Updates).
The endpoint is the GitHub *latest release* of this repository. Because the repo
is private, put a personal access token (with `repo` read access) in
**Preferences → General → Updates → Access token**; it is stored locally and
only sent to that endpoint. When a newer release is published, a banner appears
at the top of the window with a **Download update** button. You can also press
**Check now** at any time.

- **Parallel segmented downloads** with resume, speed and time-left, duplicate detection, and scheduler/speed limits. A resume compares the length and the validators (ETag / Last-Modified) of the remote file, so a file that changed on the server starts again instead of being joined with old pieces.
- **Browser integration** — Chrome / Edge (Manifest V3) and Firefox (Manifest V2)
  capture links through the native messaging host (`com.flowget.host` →
  `127.0.0.1:1003`). The old WebSocket door is off by default (`--ws` turns it
  back on): the companion of v2 does not need it and an open loopback port is an
  attack surface. Supports Alt+click takeover, YouTube MP4/audio flow, media
  sniffing/HLS, and a page panel including **Download all images** and **Import Browser Downloads**.
- **HLS streams** — a captured `.m3u8` playlist is downloaded segment by segment and joined into one `.ts` file. The initialization segment of an fMP4 stream (`EXT-X-MAP`) is joined first, and an **AES-128** stream (the usual `EXT-X-KEY`) is decrypted with its key before the join, IV of the tag or media sequence. `SAMPLE-AES` and byte-range playlists are refused with a clear message instead of being saved as a file no player opens. Pause and cancel work on a stream too.
- **Mirrors and resilience** — downloads can store mirror URLs and the engine falls back across main/mirror URLs on failure. Direct `http://`/`https://` URLs (including direct IP URLs) are supported; proxy can be configured in preferences.
- **Remote/control interfaces** — local HTTP API on `127.0.0.1:1004` (JSON, one
  token per installation) and CLI commands for script/VPS/RDP workflows.
- **Portable and transfer** — `--portable` keeps runtime data beside the executable; import/export download list (JSON) and browser history import are supported.
- **UX** — Windows toast notifications on completion (optional), image thumbnails in the download list (optional), categories/queue/scheduler/page grabber/media sniffer, and app-owned settings synced with the extension.
- **Browser settings** — capture rules, context menu, Alt+click takeover, page panel size, completion notifications, referrer sending, local-link capture, and "Download all images" size/extensions. They live **only in the app** (*Browser* button); the companion reads them from there.
- **One tool with the app** — the extension popup has a quick-add box, a live download list with progress + pause/resume/remove/folder controls, "Grab all links" (opens the app's page grabber), "Download links in selected text", a checkable list of the page's links, a media sniffer, and a picker for the app's own categories. Settings and captures always go to the single app list.
- **Always available** — the app can start with Windows and stay in the tray (closing the window only hides it; the tray menu's Quit really exits). The browser bridge, the IPC and the API keep running (the WebSocket only with `--ws`), so links are captured even when no window is open.
- **Languages** — the window can be switched between English, Français, Darija and العربية in *Preferences → General → Language*: the menus, the sidebar, the table headers, the status bar, the toolbar tooltips, the main dialogs (Add, File Info, Preferences, Browser, Scheduler, Grabber, Sniffer, About) and their buttons are translated. The long messages of the engine stay in English (they are also the sentences the logs keep). Arabic script is right-to-left; the layout of egui is left-to-right and it does not join the Arabic letters yet, so Darija in Latin characters is the comfortable choice for Arabic speakers today.
- **Streams** — the separate video + audio tracks of a stream can be joined into one MP4 with ffmpeg (*Preferences → Downloads → Streams*); stream copy is tried first, then a re-encode.
- **Torrent links** — `magnet:` and `.torrent` links are handed to a real torrent client (configurable external handler in *Preferences → Network*) instead of failing in the HTTP engine.

## The mark

One drawing, used everywhere: the window of the app, the icon of the tray, the
icons of the extension and the icon of the program file. It is drawn by the
program itself (`src/logo.rs`), so it stays sharp at every size.

```powershell
cargo run --release --bin make-icons
```

writes:

- `extension-v2/chrome/icons/icon{16,32,48,64,128}.png` and the same for Firefox
- `assets/flowget-{16,24,32,48,64,256}.png` and `assets/flowget.ico`
- the icon inside `flowget.exe` (the taskbar and the Explorer show it)

## Install like any other application (setup.exe)

Build the single self-contained installer:

```powershell
powershell -ExecutionPolicy Bypass -File build-setup.ps1
```

That produces **`FlowGet-Setup.exe`** (~10 MB) with the app, the browser bridge
and the extension inside. Double-click it and follow the wizard:
**Welcome → folder → options → Install → Finish**. It registers the browser
host, adds Start-menu/Desktop shortcuts, lists FlowGet in *Add or Remove
Programs*, and saves the GitHub token so updates work. To remove the app, run
`FlowGet-Setup.exe --uninstall` (or use *Add or Remove Programs*). For scripted
installs: `FlowGet-Setup.exe --silent --dir "C:\Path"`.

## Install on this PC with PowerShell (one command)

```powershell
powershell -ExecutionPolicy Bypass -File install.ps1
```

The installer builds the app, copies `flowget.exe` + `flowget-host.exe` to
`%LOCALAPPDATA%\FlowGet`, registers the browser host for Chrome/Edge/Firefox,
creates Start-menu and Desktop shortcuts, writes the installed version, and
saves your GitHub token (from `gh auth login`) so **updates work automatically**
even though this is a private repo. Your download list in `%APPDATA%\FlowGet`
is never touched. Use `-Uninstall` to remove everything except your list.

## Update cycle

When you publish a new version, every installed app shows a banner:
*A new version is available* with a **Download update** button.

1. Publish (one command — bumps the version everywhere, builds, packages,
   commits, tags and creates the GitHub release with the zip attached):
   ```powershell
   powershell -ExecutionPolicy Bypass -File release.ps1 -Version 0.4.0
   ```
2. On each PC, when the banner appears:
   ```powershell
   powershell -ExecutionPolicy Bypass -File update.ps1
   ```
   It downloads the new zip, replaces the binaries, re-registers the bridge and
   keeps your list and settings.

The check endpoint and token can be changed in *Preferences → General → Updates*.
The token is read from the preference, then `%APPDATA%\FlowGet\update-token.txt`,
then `FLOWGET_UPDATE_TOKEN`.

## Build

```powershell
cargo build --release
```

Two binaries are produced:

| Binary | Role |
| --- | --- |
| `flowget.exe` | the desktop application (the window, the download list) |
| `flowget-host.exe` | the native messaging host the browser starts |

They have to stay in the same folder: the host finds the app next to itself.

## Install (app + browser bridge)

```powershell
powershell -ExecutionPolicy Bypass -File install.ps1
```

The script builds the release binaries, copies them to
`%LOCALAPPDATA%\FlowGet`, writes the native messaging manifests with the real
paths and registers the host for Chrome, Edge and Firefox.

Then load the extension:

- **Chrome / Edge**: build the extension first
  (`powershell -ExecutionPolicy Bypass -File extension-v2\build.ps1`), then
  `chrome://extensions` → *Developer mode* → *Load unpacked* →
  `extension-v2\chrome`.
  The id must be `lipnnafdccpiiccngcfnmcadeapcolah` — it is pinned by the
  `key` field of the manifest, so it never changes.
- **Firefox**: `powershell -ExecutionPolicy Bypass -File extension-v2\install-v2.ps1 -Browser firefox`
  installs and enables the companion with no click (a policy file). The manual
  way stays `about:debugging` → *This Firefox* → *Load Temporary Add-on* →
  `extension-v2\firefox\manifest.json`.

Details and troubleshooting: [`extension-v2/README.md`](extension-v2/README.md).

## Test the bridge without a browser

```powershell
powershell -File test-bridge.ps1 -Action ping
powershell -File test-bridge.ps1 -Action download -Url "https://example.com/file.zip"
```

The script speaks the real native messaging protocol (4-byte little-endian
length prefix + UTF-8 JSON).

## How the browser talks to the app

```
Chrome / Edge / Firefox
        │  chrome.runtime.sendNativeMessage("com.flowget.host", {...})
        ▼
flowget-host.exe        ← the browser starts this for every message
        │  4-byte LE length + UTF-8 JSON over stdin/stdout
        ▼
127.0.0.1:1003         ← the fixed local port of the app
        ▼
flowget.exe             ← the running app adds the download and starts it
```

The extension also talks to the app **directly over a WebSocket**
(`ws://127.0.0.1:1002`) only when the app is started with `--ws` (kept for the
old tooling and the tests; the v2 companion does not use it), and otherwise
falls back to the native messaging host (`127.0.0.1:1003`), which always
works: Chrome only lets an extension reach the local network when the user
allows it (the *Local Network Access* permission, new in Chrome 142).

Both ports are on `127.0.0.1` only. The files the two sides share (the port
file, the lock, the log and the inbox) live **next to the program**
(`%LOCALAPPDATA%\FlowGet`): the browser starts the native messaging host in a
sandbox where the files of the user are not visible, so nothing may depend on
the environment.

**Trust model.** The HTTP API is the only door a web page can reach, so it asks
for `X-FlowGet-Token`. The native-messaging port (`1003`) is local and does not
ask: the browser starts the host in a sandbox where it cannot read the token
file, and a capture would be lost if it were refused. It is reachable by a
program of the user, which can already write the download folder by itself.
The WebSocket is off unless `--ws` is given.

- The app is the **only** writer of `%APPDATA%\FlowGet\state.json`: it owns the
  ids, the order and the status of every download.
- If the app is closed, the host leaves the link in `%LOCALAPPDATA%\FlowGet\inbox\`
  and starts the app, which picks it up.
- Only one instance of the app runs; a second copy hands its request over and
  quits. The lock is claimed **before** the ports are opened, and the ports
  are opened without `SO_REUSEADDR` — on Windows a socket with that option
  may take a port that is already in use, which would leave the browser
  without a way to reach the app.

## CLI and local HTTP API

The app exposes control surfaces for local scripts and remote desktop/VPS-style workflows (loopback only):

- **CLI** (sends commands to a running instance over IPC):
  ```powershell
  flowget status
  flowget list
  flowget add "https://example.com/file.zip" --name file.zip --folder "C:\Downloads" --mirror "https://mirror.example/file.zip"
  flowget pause <id>
  flowget resume <id>
  flowget remove <id>
  flowget open <id>
  ```
- **HTTP API** (`http://127.0.0.1:1004`, JSON): `GET /status`, `GET /list`, `GET /help`; mutating endpoints require `POST` (`/add`, `/pause`, `/resume`, `/remove`, `/open`). **Every request except `/` and `/help` must carry `X-FlowGet-Token`** — read it with `flowget token` (it is also in `bridge.token` next to the program). A web page that finds the port cannot guess it, so it cannot add a download or read the list. Example:
  ```powershell
  $token = flowget token
  Invoke-RestMethod -Method Post -Uri http://127.0.0.1:1004/add `
    -Headers @{ "X-FlowGet-Token" = $token } `
    -ContentType application/json `
    -Body '{"url":"https://example.com/file.zip","mirrors":["https://mirror.example/file.zip"]}'
  ```
- **Portable mode**: run `flowget.exe --portable` to store runtime/app data beside the executable instead of `%LOCALAPPDATA%\FlowGet`. Use `--api-port <port>` if `1004` is already taken (e.g. on a shared VPS). Build a ready-to-ship portable zip with:
  ```powershell
  powershell -ExecutionPolicy Bypass -File package.ps1
  ```
  (binaries + extension + usage note, zipped as `target\package\flowget-portable-<version>.zip`).

## Files

| Path | What it is |
| --- | --- |
| `src/main.rs` | startup, args (`--portable`), single-instance guard, IPC/API/WS wiring |
| `src/app.rs` | egui UI/state, command handling, download flow, transfer/import-export, prefs |
| `src/engine.rs` | download engine (segments, resume, HLS/media, mirror fallback) |
| `src/model.rs` | download/prefs model, paths, portable mode, state |
| `src/api.rs` | local HTTP API server (`127.0.0.1:1004`) |
| `src/cli.rs` | CLI command parsing and IPC client |
| `src/ipc.rs` | local command channel between host/CLI/API and app |
| `src/ws.rs` | optional WebSocket server for the extension (`127.0.0.1:1002`, only with `--ws`) |
| `src/inbox.rs` | queue for links arriving while app is closed |
| `src/hls.rs` | `.m3u8` playlist parsing |
| `src/native_host.rs` | native messaging protocol |
| `src/bin/flowget-host.rs` | native messaging host binary |
| `src/i18n.rs` | translations (EN/FR/Darija/AR) and RTL text direction |
| `src/media_merge.rs` | joining DASH video + audio with ffmpeg |
| `src/torrent.rs` | magnet/.torrent recognition and external handoff |
| `src/transfer.rs` | list export/import and browser history mapping |
| `src/toast.rs` | Windows toast notifications |
| `src/thumbs.rs` | image thumbnail cache/render helpers |
| `src/logo.rs` | programmatic app/extension branding assets |
| `extension-v2/` | Chrome/Edge (MV3) and Firefox (MV2) integration, one shared core |
| `install.ps1` | installs the app and registers the browser bridge |
| `package.ps1` | builds a portable release zip (binaries + extension + notes) |
| `test-bridge.ps1` | sends a real native message to the host |
| `test-websocket.mjs` | talks to the app over WebSocket |
| `extension-v2/tests/core.test.mjs` | unit tests of the capture core (`node --test`) |
| `RELEASE-CHECKLIST.md` | manual validation and release/roadmap checklist |

## Known limits

These are the things the app does **not** do today, written down so nothing
promises more than the code delivers:

- **DASH manifests** (`.mpd`) are refused with a clear sentence — the manifest
  is XML, not the video, and saving it would be a broken file that looks
  complete. The Page Grabber and the Media Sniffer list a manifest (a page links
  it) but they mark it in amber, do not select it, and leave it out of a batch.
  The workaround: play the video in the browser and capture the stream (HLS), or
  download the separate tracks and join them in *Preferences → Downloads →
  Streams* (ffmpeg).
- **Arabic script** is translated but egui draws left-to-right and does not join
  the Arabic letters, so the Arabic locale is readable but not beautiful; Darija
  in Latin characters is the comfortable choice.
- **Chrome/Edge installation** is one click, not zero: Google does not allow an
  extension to install itself outside the Web Store or an enterprise policy.
  Firefox is fully automatic (`extension-v2/install-v2.ps1 -Browser firefox`).
- **The engine's sentences** (the errors of a download) stay in English: the
  window, its menus and its dialogs are translated, the log lines are not.
- **A DASH/HLS stream with separate audio** is not merged automatically; the
  Streams tool joins two files the user already has.

## Other notes

- `RELEASE-CHECKLIST.md` — user-side validation steps, packaging checks, and prioritized roadmap.
- `ANALYSIS.md` — what the app does today and what could come next.
- `MECHANICS.md` — the numbers and rules read out of the real Internet Download Manager, and how this app mirrors them.
- `.github/workflows/ci.yml` (repo root) — CI for app build/tests and extension checks.
