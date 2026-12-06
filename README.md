<p align="center">
  <img src="assets/flowget-256.png" width="132" alt="FlowGet logo">
</p>

<h1 align="center">FlowGet</h1>

<p align="center">
  <b>A download manager for Windows, built in Rust — with the working style of IDM.</b><br>
  Segmented and resumable downloads, a browser companion that captures links, an IDM-style
  toolbar and transfer window, HLS with AES-128, and a small local API for scripts.
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4">
  <img alt="Rust" src="https://img.shields.io/badge/rust-edition%202021-B7410E">
  <img alt="Version" src="https://img.shields.io/badge/version-0.8.0-4F46E5">
  <img alt="Tests" src="https://img.shields.io/badge/tests-115%20passing-0A7B54">
  <img alt="Clippy" src="https://img.shields.io/badge/clippy-0%20warnings-0A7B54">
  <img alt="Repository" src="https://img.shields.io/badge/repository-private-6B7280">
</p>

<p align="center">
  <img src="assets/social-preview.png" width="840" alt="FlowGet">
</p>

---

## Why FlowGet

Most browsers can fetch a file, but they do not resume a broken transfer, they do not cut a
file into pieces, and they forget everything when the tab closes. FlowGet is a desktop
download manager that does: it keeps the list, splits big files, survives a pause, a crash or
a reboot, and it lets the browser hand links over to one place — **the way Internet Download
Manager works**, built from scratch in Rust with `egui`.

The window is a native, custom-painted UI (no Electron): 216 px sidebar, 56 px icon toolbar, a
transfer window with the map of the pieces, and hover actions on every row.

## What it does

### Downloads

- **Segmented transfers** — a big file is cut into more pieces than there are connections
  (2× connections, 1 MiB minimum, 64 maximum) and the workers pull them from a queue, so a
  slow piece never leaves a connection idle.
- **Resume that is safe** — a resume compares the length, the `ETag` and the `Last-Modified`
  of the remote file (and checks `Content-Range` while a piece lands). A file that changed on
  the server, or a server that stopped honouring `Range`, starts again instead of joining old
  bytes with new ones.
- **Retries with a watchdog** — a stalled connection is retried with backoff, `Retry-After` is
  honoured, and a retry counter is never incremented twice for one failure.
- **Mirrors** — a download can hold mirror URLs; the engine falls back across them.
- **Speed control** — a total or per-file limit, a free/busy schedule, and a limit per download.
- **Queues, categories, priority and a scheduler** — start the queue, stop it, move a download
  up, or start it at a given time. "Stop after N bytes" cuts a file.
- **Per-download login and proxy** — a `user:password` (Basic header) and a `host:port` proxy
  can travel with one download, next to the cookies and the referrer captured by the browser.
- **Checksums that cost nothing** — the SHA-256 of a finished file is taken *while* the
  pieces are joined, so a file always carries a fingerprint and the check adds no second read
  (aria2 needs `--checksum` and reads the whole file again). A `Digest: sha-256=…` announced
  by the server (RFC 3230) is verified against it, a checksum can be typed per file or sent
  with a capture, and the date of the site can be written on the file (`--remote-time`).
  See [`docs/ARIA2-IDEAS.md`](docs/ARIA2-IDEAS.md).
- **Checksums and archives** — SHA-256 of a finished file, and optional auto-extract of a zip.

### The IDM-style window

- **Icon toolbar** — start, pause, remove, preferences, browser, scheduler, page grabber,
  media sniffer, **Start Queue / Stop Queue** — 32×32 icons drawn with shapes and a tooltip.
- **Transfer window** — status, size, speed and time left, a large progress bar, the map of
  the pieces and the table of the connections (`N.` / `Downloaded` / `Info`), with
  Pause/Resume, Open folder, Remove and Open file. It opens when a download starts.
- **File Info while the bytes arrive** — a download starts while its "Download File Info"
  window is open (the IDM behaviour), with *Start Download* / *Download Later* / *Cancel*.
- **Rows with hover actions** — play/pause, remove (with confirmation) and open folder appear
  on the row under the mouse.
- **Details panel, dashboard and activity centre** — speed graph, daily figures, the recent
  events, and a status bar with the theme switch at its right.
- **Light and dark themes**, drawn with one set of tokens; **Segoe UI** is loaded from Windows
  at startup, so the letters are the ones of Explorer and Settings.

### Browser capture

- A **native messaging host** (`com.flowget.host` → `127.0.0.1:1003`) lets Chrome/Edge
  (Manifest V3) and Firefox (Manifest V2) hand a link to the app, with its cookies, referrer,
  user agent and the size the browser already knew.
- **Alt+click takeover**, a **media sniffer** (HLS/MP4/audio), a **page grabber** (files,
  images, links in selected text), **Download all images**, and **Import browser downloads**.
- **Nothing downloads without your yes.** A captured link arrives as a row that says
  *Waiting for approval*: no byte is fetched until you press **Download** on it, in the app or
  in the extension. The browser's own copy is only paused meanwhile, so **Reject** gives the
  file straight back to the browser — a link you did not approve can never disappear.
  `flowget approve <id>` / `flowget reject <id>` (or `... all`) do the same from a terminal,
  and Options has a single switch for the people who do want captures to start on their own.
- Works while the app is in the tray: closing the window hides it, and the bridge keeps
  answering. A capture that arrives while the app is closed is written ahead to an inbox and
  picked up on the next start — no link is lost between the ack and the save.
- DASH manifests (`.mpd`) are **listed but refused** with a clear sentence (see
  [Known limits](#known-limits)).

### Streams, HLS and torrents

- **HLS** — a `.m3u8` playlist is downloaded segment by segment and joined into one `.ts`
  file. `EXT-X-MAP` is joined first, and **AES-128** (`EXT-X-KEY`) is decrypted with its key
  (IV of the tag, or the media sequence number). `SAMPLE-AES` and byte-range playlists are
  refused with a message instead of being saved as a file no player opens.
- **Streams** — the separate video and audio tracks can be joined into one MP4 with ffmpeg
  (*Preferences → Downloads → Streams*), stream copy first, then a re-encode.
- **Torrents** — `magnet:` and `.torrent` links are handed to a real client instead of failing.

### Languages

The window switches between **English, Français, Darija and العربية** (*Preferences → General →
Language*): the menus, the sidebar, the table headers, the status bar, the toolbar tooltips,
the main dialogs and their buttons, and the whole *Browser integration* page. The translation
is still being moved out of the code: some pages (the long Preferences tabs, the Grabber, the
file-info dialog) are English in every language yet, and the coverage test in `src/i18n.rs`
guards what is already translated. The long engine messages stay in English (they are also the
log lines). Arabic is translated, but `egui` draws left-to-right and does not join the Arabic
letters yet, so **Darija in Latin characters is the comfortable choice** today.

### Scripts and remote control

- **CLI** (`flowget add/list/status/pause/resume/remove/open/token`).
- **Local HTTP API** on `127.0.0.1:1004` with one token per installation.
- **Portable mode** (`--portable`), import/export of the download list, and browser-history import.

## Screenshots

| The list, light theme | The dashboard, dark theme |
|---|---|
| <img src="assets/screenshots/list-light.png" width="480" alt="The list in the light theme"> | <img src="assets/screenshots/dashboard-dark.png" width="480" alt="The dashboard in the dark theme"> |

| Transfer window | The window in Darija |
|---|---|
| <img src="assets/screenshots/transfer.png" width="480" alt="The transfer window"> | <img src="assets/screenshots/list-darija.png" width="480" alt="The window in Darija"> |

## Install

### From a release (no toolchain)

Grab the file for your platform from **[Releases](https://github.com/zougar99/flowget/releases/latest)**:

| Platform | File | What it is |
|---|---|---|
| Windows | `FlowGet_<version>_x64-setup.exe` | the NSIS setup — recommended, installs per user |
| Windows | `FlowGet_<version>_x64_en-US.msi` | an MSI, for a managed machine |
| Windows | `FlowGet-<version>-portable.exe` | no install, no admin: download and double-click |
| Linux | `FlowGet_<version>_amd64.deb` | `sudo apt install ./FlowGet_*.deb` |
| Linux | `FlowGet_<version>_amd64.AppImage` | `chmod +x` then run |

The installers are not code-signed, so SmartScreen shows *"Windows protected your
PC"* on first run: **More info → Run anyway**. Every release also publishes a
`SHA256SUMS`; `docs/release/INSTALL.md` explains how to check a file before
running it, and what the program needs.

The files are built by CI on a tag, on Windows and Ubuntu, so what is published is
exactly what the repository says: no local build, no Rust, no trust in a stranger's zip.

### The old program, and the new one

Releases up to **v0.7.2** ship the egui program (`FlowGet-Setup.exe`,
`flowget-portable-<version>.zip`). From **v0.8.0** the release carries the desktop
app — a React front end on a Tauri 2 shell. The two are built by two workflows; the
old one moved to the `legacy-v*` tag prefix when the new one took `v*`.

### The setup program (from source)

```powershell
git clone https://github.com/zougar99/flowget.git
cd flowget
cargo run --release --bin release -- --setup
```

`release --setup` produces **`FlowGet-Setup.exe`** (~11 MB): the app, the browser bridge, the
extension and the native-host registration, in one self-contained file. The setup registers
the host for the pinned extension id and copies the app where it belongs.

The same tool writes the portable zip (`--package`) or both (`--all`), and it builds the
drawings and the two browser folders first, so a package can never carry a stale copy of
either.

### The portable way

```powershell
cargo build --release
.\target\release\flowget.exe --portable
```

`--portable` keeps the runtime data (the list, the token, the settings) beside the executable
instead of `%APPDATA%\FlowGet`.

### The browser companion

- **Firefox — fully automatic**:

  1. `cargo run --bin make-extension` builds the two folders from `extension-v2/shared/`.
  2. Zip `extension-v2/firefox` with `manifest.json` at the root, name it `flowget-firefox.xpi`.
  3. Write `policies.json` next to the browser with
     `{"policies": {"ExtensionSettings": {"flowget@flowget.app": {"installation_mode": "force_installed", "install_url": "file:///C:/path/to/flowget-firefox.xpi"}}}}`
     and put it in `Mozilla Firefox\distribution\`.

  The next start of Firefox installs and enables the companion: no click, no Developer mode,
  no script. The install folder is where a policy belongs, and a policy is a file.
- **Chrome / Edge — one click** (Google does not allow an extension to install itself outside
  the Web Store or an enterprise policy):

  ```powershell
  cargo run --bin make-extension
  ```

  Open `chrome://extensions`, turn *Developer mode* on, click *Load unpacked*, choose
  `extension-v2\chrome`. The id stays
  `lipnnafdccpiiccngcfnmcadeapcolah` (pinned by the `key` of the manifest), so the host
  manifest already points at it.

### From source

Requirements: **Rust** (stable, edition 2021) on Windows 10/11. `cargo build --release` is the
whole build; there is no build script and no downloaded asset.

```powershell
cargo build --release
cargo test
cargo clippy --all-targets
node --test extension-v2/tests/core.test.mjs
```

## How it works

```
browser (extension) --native messaging--> flowget-host.exe --> 127.0.0.1:1003 --> FlowGet
browser (extension) ---------------------native messaging------------------> inbox/
a script ------------- HTTP + token -----> 127.0.0.1:1004 --> FlowGet
a script / the app --- CLI ---------------> flowget add <url>
```

| Door | Address | Notes |
|---|---|---|
| Native messaging host | `127.0.0.1:1003` | fixed local port; the app answers the extension |
| Local HTTP API | `127.0.0.1:1004` | JSON, **token required** (`X-FlowGet-Token`) |

The app is the only writer of the download list (`state.json`, atomic saves). The engine is
split per connection (threads, no async runtime), and the UI thread owns the state: a finished
worker is reaped off the UI thread, so the window never joins a thread.

### HTTP API

```powershell
$token = .\target\release\flowget.exe token
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:1004/add `
  -Headers @{ "X-FlowGet-Token" = $token } `
  -ContentType "application/json" `
  -Body '{"url":"https://example.com/file.zip"}'
```

`GET /status`, `GET /list`, `GET /help`; mutating calls are `POST /add`, `/pause`,
`/resume`, `/remove`, `/open`. Every request except `/` and `/help` must carry the token.
`/add` also takes `checksum` (a SHA-256 in hex, in base64 or as a `sha-256=…` line) and
`remote_time` (`true` to put the date of the server on the finished file).

### CLI

```powershell
flowget add https://example.com/file.zip --name file.zip --folder "D:\Downloads"
flowget add https://example.com/file.iso --checksum sha-256=LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ= --remote-time
flowget list
flowget status
flowget token
flowget pause 3 ; flowget resume 3 ; flowget remove 3 ; flowget open 3
```

### Browser protocol in one line

The extension sends `{ "action": "download", "url": ..., "cookies": ..., "referrer": ...,
"user_agent": ..., "content_length": ... }` and the app answers `{ "status": "ok", "id": 7 }`.
An unreachable app is not lost: the host writes the whole command to `inbox/` before it asks,
and the app takes it on its next start.

## Project layout

The tree is two halves with a rule between them: **the backend never names a
window**. A build that draws nothing can carry the whole of the second half
underneath it.

### The backend (no window)

| Crate | Path | What it is |
|---|---|---|
| `flowget-domain` | `domain/` | the model (the download, the category, the settings, the statistics, the state file), the languages and the settings file. It may use `chrono`, `serde`, `serde_json` and `sha2`; `domain/tests/no_ui.rs` fails if a window or a network crate appears |
| `flowget-engine` | `engine/` | `engine` (segmented / single / HLS transfer, retries, the probes), `hls` (the `.m3u8` reader: segments, key, IV, map, byte ranges), `tools` (where yt-dlp/ffmpeg are found, their version, the install of the official build, `yt-dlp -J` for the grabber), `media_merge` (ffmpeg), `torrent` (the handoff), `transfer` (import and export of the list, the browser history). `engine/tests/no_ui.rs` is the same rule |

### The front end (what a person touches)

| Path | What it is |
|---|---|
| `src/app.rs` | the window, its pages and dialogs, the IPC and the API handlers |
| `src/logo.rs` | the mark, drawn once for every size |
| `src/design.rs` | the design layer: Prism's palette (six accents and their ink), the motion scale, the spectrum of the pieces, the glass rim, the sparkline |
| `src/sound.rs` | the thirteen chimes of Prism, embedded and played by Windows (`assets/sounds/`) |
| `src/power.rs` | sleep, shutdown and lock, the three calls of the post-action |
| `src/native_host.rs`, `src/inbox.rs` | the browser bridge (host, inbox) |
| `src/api.rs`, `src/cli.rs` | the local HTTP API and the command line |
| `extension-v2/` | the companion (shared core, `chrome/` MV3, `firefox/` MV2, tests) |
| `assets/` | the logo, the icons, the screenshots, the social card |
| `src/bin/make-icons.rs`, `src/bin/make-brand.rs` | the icons, the vector mark and the social card, drawn by the project itself |
| `src/bin/make-extension.rs` | builds `chrome/` and `firefox/` from `shared/` (`--check` for CI) |
| `src/bin/release.rs` | the portable zip and `FlowGet-Setup.exe` |
| `src/bin/bump.rs` | the version, in every place it is written |
| `src/setup.rs` | the bridge on a machine: manifests, the three registry keys, the shortcuts |
| `.github/workflows/ci.yml`, `release.yml` | the checks of a push (`backend`, `app`, `extension`, `style`, `clippy`), and the build of a tag |

## Releases

A version is one tag. `main` carries the bump, the tag carries the build:

```powershell
# 1. the number, everywhere it is written
cargo run -q --bin bump -- 0.8.0
# 2. the sheet in src/whats_new.rs (a release with no notes fails its test)
# 3. commit and push, then
git tag v0.8.0
git push origin v0.8.0
```

`.github/workflows/release.yml` then builds `flowget.exe`, `flowget-host.exe` and the
icons, packs the portable zip, builds `FlowGet-Setup.exe`, and publishes both on the
release page with the commit titles since the previous tag as the notes. It fails if the
tag and `Cargo.toml` disagree, so a release page can never show a version the program
does not have. `workflow_dispatch` builds the same two files and keeps them as artifacts
without publishing — the way to look at the installer before a tag.

`cargo run --release --bin release -- --all` builds the same two files on a Windows
machine, for someone who has the toolchain and wants to look at them before a tag.
`cargo run -q --bin bump -- 0.8.0 --check` says what a bump would change without
writing anything.

## Tests

```
cargo test --all-targets        115 tests   engine (local HTTP servers), model, HLS, IPC, UI helpers
cargo clippy --all-targets      0 warnings
node --test extension-v2/tests/core.test.mjs   8 tests   the capture core
```

The engine tests start real loopback servers: a pause that resumes, a size cap, a file
replaced on the server (new length + ETag) that must not be joined with old pieces, a proxy
that answers `flowget.invalid`, a login that gets `401` without its Basic header and `206`
with it, and an AES-128 HLS stream that is decrypted and joined byte for byte.

## Credit

FlowGet stands on two projects it learned from:

- **[Prism](https://github.com/FortoGraphy/prism-download-manager)** (MIT) — the
  design system the window follows (palette, motion, spectrum, glass), the
  eleven completion chimes in `assets/sounds/` (see
  `assets/sounds/CREDITS.md`), and the engine ideas tracked in
  [`docs/PRISM-IDEAS.md`](docs/PRISM-IDEAS.md).
- **[FLEX Download Manager](https://github.com/Osama96gi/FLEX-Download-Manager)**
  — a C++/Qt reference for the IDM workflow (file info, scheduler, queues); the
  comparison lives in the same document.

Both are used as *references*: the code here is FlowGet's own, and the MIT
licence of Prism is honoured where its files are carried (the sounds).

## Known limits

- **DASH manifests** (`.mpd`) are refused with a clear sentence — the manifest is XML, not the
  video. The Page Grabber and the Media Sniffer list one (a page links it) but mark it in
  amber, do not select it, and leave it out of a batch. The workaround: capture the playing
  stream (HLS), or join separate tracks in *Preferences → Downloads → Streams*.
- **Arabic script** is translated, but `egui` does not join Arabic letters yet; Darija in
  Latin characters is the comfortable choice.
- **Chrome/Edge installation is one click**, not zero (a Google rule); Firefox is automatic.
- **The engine's sentences** stay in English; the window and its dialogs are translated.
- **No automatic stream merge**: a stream whose audio is a separate track needs the Streams
  tool, the app does not join the two by itself.
- **Private repository**: the update check reads the latest release of this repo, which needs
  a token with `repo` read access (*Preferences → General → Updates*).

## License

Private project. © 2026 zougar99 — all rights reserved; no license is granted for
redistribution. The dependencies keep their own licenses (see `Cargo.lock`).

---

## بالعربية / Darija

**FlowGet** هو مدير تحميل لويندوز مكتوب بـ Rust، كيخدم بطريقة **IDM**: تحميل مجزأ وكيتكمل من
بعد التوقف، إضافة المتصفح كتصيفط الروابط، شريط أدوات بالعكس، **نافذة Transfer** فيها خريطة
الأجزاء وجدول الاتصالات، دعم HLS مع **فك تشفير AES-128**، API محلي مع توكن، ودريجة ف الواجهة.

للتثبيت الكامل (التطبيق + الإضافة):

نزّل `FlowGet-Setup.exe` من صفحة الـ Releases وشغّلو: كيدير كولشي (التطبيق + جسر المتصفح).
وإلا كنتي كتخدم من المصدر:

```powershell
cargo run --release --bin release -- --setup
target\release\flowget-host.exe --install
```

والإضافة ف كروم/إيدج: `chrome://extensions` → Developer mode → Load unpacked →
`extension-v2\chrome`.

الحدود المعروفة (DASH، العربية ف الواجهة، كليك Chrome) مكتوبة ف قسم
[Known limits](#known-limits).
