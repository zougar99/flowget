# FlowGet browser integration

L'extension hiya capture les liens li katclicki f chi browser (Chrome / Edge / Firefox)
w kats3thom l'application **FlowGet** (desktop Rust) — b nafs la methoud dyal
l'browser integration module: **l'extension ma kathezz mch l'had chi, ghir katjbed
les liens w kat3awed l'app**.

## How it works

```
Chrome / Edge / Firefox
        │
        │  1. the user clicks a link -> the content script hands it over
        │     (this also wakes the service worker when it sleeps)
        │  2. every request of the browser is watched (webRequest)
        │  3. the media elements of the page are watched (content script)
        ▼
   background.js
        │
        │  ws://127.0.0.1:1002         ← the app, like FlowGet on 1001
        │  (fallback) native messaging   ← com.flowget.host
        ▼
   flowget.exe             ← the running desktop app adds the download and starts it
```

- **The WebSocket comes first.** The app listens on `127.0.0.1:1002` (the
  original browser integration module uses `1001`, that port belongs to FlowGet itself when it is
  installed). The extension asks for the sub protocol `flowget.v1` and keeps
  the connection open, so the app can **push** the state of the downloads to
  the browser (the icon shows how many downloads are running).
- **The native messaging is the fallback.** Chrome only lets an extension reach
  the local network when the user allows it (the *Local Network Access*
  permission, new in Chrome 142 and extended to WebSockets in Chrome 147). The
  native messaging host is started as a normal program and always reaches the
  app — so the extension tries the WebSocket (faster) and falls back to it.
- **Every request of the browser is watched** (`webRequest.onBeforeRequest`).
  A request whose file type is on the list (or a stream playlist) is handed
  over to the app; the copy of the browser is stopped afterwards
  (`chrome.downloads.cancel`).
- **The click on a link is caught by the content script.** It stops the
  browser and hands the link over — this also wakes the service worker up when
  it sleeps (a sleeping worker misses the download events).
- **The media elements of the page** (`<video>`, `<audio>`) are reported by the
  content script and the **answers of the browser** are read
  (`webRequest.onHeadersReceived`): a video, an audio or a stream playlist is
  offered to the app, which lists it in *Media sniffer*. *Sniff media* points
  at the real stream and not at the page.
- **Every capture has an id.** The browser can report the same link twice
  (once as a request and once as a download): the app adds such a link only
  once.
- **The app owns the download list.** The extension never writes a file.

### The ports

| Port | What |
| --- | --- |
| 1002 | the WebSocket of the app (the extension connects to it directly) |
| 1003 | the command channel of the native messaging host |

Both are on `127.0.0.1` only. The files the two sides share (the port file,
the lock, the log and the inbox) live next to the program
(`%LOCALAPPDATA%\FlowGet`): the browser starts the native messaging host in a
sandbox where the files of the user are not visible, so nothing may depend on
the environment.

### The native messaging fallback

```
Chrome / Edge / Firefox
        │  chrome.runtime.sendNativeMessage("com.flowget.host", {...})
        ▼
flowget-host.exe        ← the browser starts this for every message
        │  4-byte LE length + UTF-8 JSON over stdin/stdout
        ▼
127.0.0.1:1003         ← the fixed local port of the app
        ▼
flowget.exe             ← the running desktop app adds the download and starts it
```

- `flowget-host.exe` is a **separate binary** on purpose: the browser starts the
  program named in the host manifest **without any argument**, so the host
  cannot be the GUI application.
- The desktop app listens on the **fixed** port `1003` of the loopback
  interface, like the browser integration module does on `1001`. No file has to be
  read: the browser starts the host in a sandbox where the files of the user
  are not visible.
- If the desktop app is **not running**, the host leaves the download in the
  inbox (`%LOCALAPPDATA%\FlowGet\inbox\`) and starts the app. The app picks the
  download up, assigns the id and starts it. The app stays the only writer of
  `%APPDATA%\FlowGet\state.json`, so the download list can never be corrupted
  by two processes.
- Only one desktop instance may run. A second copy hands its request
  (`show` / `sniff_media`) to the running one and quits, so the state file
  always has a single owner.
- The lock is claimed **before** the ports are opened, and the ports are
  opened without `SO_REUSEADDR`. On Windows a socket with `SO_REUSEADDR` may
  take a port that is already in use — the second copy of the app would take
  the port of the running one, and the browser would say *the desktop app is
  not running* while the window was open. `app\test-single-instance.mjs`
  checks that this cannot happen.

## Chrome and Firefox

Both browsers run the **same** `background.js` and `content.js`. Only the
manifest is different.

| | Chrome / Edge | Firefox |
| --- | --- | --- |
| manifest | V3 (service worker) | V2 (persistent background page) |
| the icon | `chrome.action` | `chrome.browserAction` (the code falls back to it) |
| the host permissions | `host_permissions` | `<all_urls>` in `permissions` |
| the way to the app | native messaging (Chrome blocks the local WebSocket unless the user allows it) | the local WebSocket (Firefox asks for a signed add-on for native messaging) |
| the content script | `content_scripts` | `content_scripts` |

The Firefox manifest also declares its own content security policy, so the
extension's own policy can never block the local WebSocket:

```
script-src 'self'; object-src 'self'; connect-src 'self' ws://127.0.0.1:* ws://localhost:*;
```

Firefox treats `127.0.0.1` as a trustworthy address (since Firefox 84), so the
WebSocket is never blocked as mixed content.

## Files

- `chrome/` — Chrome / Edge extension (Manifest V3) + host manifest
- `firefox/` — Firefox extension (Manifest V2) + host manifest
- `extension-id.ps1` — computes the Chrome / Edge extension id from the key
  that is pinned in `chrome/manifest.json`
- `register-chrome.reg`, `register-firefox.reg` — manual registry entries
  (the same ones `app/install.ps1` writes)

## Install (Chrome / Edge)

1. Install everything (build + binaries + manifests + registry):

   ```powershell
   powershell -ExecutionPolicy Bypass -File app\install.ps1
   ```

   It prints the extension id, which is always the same:
   `lipnnafdccpiiccngcfnmcadeapcolah`

2. Load the extension:

   - Open `chrome://extensions` (or `edge://extensions`)
   - Enable **Developer mode**
   - **Load unpacked** → select
     `C:\Users\werlist99\Documents\Craft Anything\flowget\app\extension\chrome`
   - The id in the corner must be `lipnnafdccpiiccngcfnmcadeapcolah`
     (it is pinned by the `key` field of the manifest, so it never changes)

3. Start the app: `%LOCALAPPDATA%\FlowGet\flowget.exe`

## Install (Firefox)

1. `powershell -ExecutionPolicy Bypass -File app\install.ps1`
2. Open `about:debugging#/runtime/this-firefox`
3. **Load Temporary Add-on…** → `app/extension/firefox/manifest.json`
   (the add-on id `flowget@flowget.app` is what the host manifest allows)
4. Start the app: `%LOCALAPPDATA%\FlowGet\flowget.exe`

## Test the bridge without a browser

```powershell
powershell -File app\test-bridge.ps1 -Action ping
powershell -File app\test-bridge.ps1 -Action download -Url "https://example.com/file.zip"
```

The script speaks the real native messaging protocol (4-byte little-endian
length prefix + UTF-8 JSON), exactly like Chrome does.

The other checks (the app must be running):

```powershell
node app\test-websocket.mjs        # the WebSocket of the extension
node app\test-browser-messages.mjs # the messages the browser sends
node app\test-single-instance.mjs  # a second copy must not take the port
node app\extension\test-background.mjs  # the rules of the capture
```

## Protocol

Request (browser → host):

```json
{
  "action": "download",
  "url": "https://site/file.zip",
  "filename": "file.zip",
  "referrer": "https://site/",
  "capture_id": "m1a2b3c4-5d6e"
}
```

Answer (host → browser):

```json
{ "status": "ok", "action": "download", "id": 1, "filename": "file.zip", "delivered": "app" }
```

`delivered` is `app` when the running instance took the download, `queue` when
it was left in the inbox because the app was closed (the app starts and picks
it up right away).

Other actions:

| Action | What it does |
| --- | --- |
| `ping` | the answer says whether the app is running |
| `status` | the number of downloads (running, waiting, in total) |
| `show` | the app comes to the front |
| `sniff_media` | the app opens the media sniffer on a page |
| `media_found` | the browser found a media stream — the app lists it in the media sniffer |
| `get_settings` / `set_settings` | the settings live in the app |
| `about` | the version of the app |

## One tool with the app

The extension is not a separate program: it drives the features of the app.
The popup is a small control panel for it:

- **Quick download** — paste a link and press *Add*; the app takes it over.
- **Active downloads** — a live list with progress bars, read from the app.
- **On this page** — *Grab all links* opens the **page grabber of the app** on
  the current page, *Find video/audio streams* opens its media sniffer, and
  *Download the link under the cursor* sends a link straight to the app.
- **File into category** — pick one of the app's own categories; captured links
  are filed there. New categories made in the app appear here too.
- **Settings** — opens the app's Browser integration page. The extension has
  no second settings UI; its options page only shows the current values and a
  button to open the app. The app is the single source of truth.

The extension reads the settings from the app and writes every change back to
it. When the app is closed, it shows the last known values.

| Setting | What it does now |
| --- | --- |
| **Enable auto-capture** | turns the interception of downloads on and off (`chrome.downloads`) |
| **Show notifications** | the notification the browser shows when a link is captured |
| **Capture media streams** | also captures `.m3u8` / `.mpd` playlists, even when they are not in the list of file types. The app downloads the segments and joins them into one `.ts` file |
| **File Types to Auto-Capture** | the extensions that are captured, separated by spaces |
| **Excluded Sites** | one pattern per line, `*` is a wildcard (e.g. `*.microsoft.com`) |
| **Download link / Sniff media on page / Open FlowGet manager** | the three entries of the right-click menu |
| **Alt+click takeover** | take a link with Alt+click when the app is running |
| **Page panel** | show the FlowGet panel of page links |
| **Notify when a file finishes** | browser notification on completion |
| **Send the referrer** | send the referrer of the page with a captured link |
| **Capture local links** | also take localhost and private addresses |
| **Prefer WebSocket** | try the local WebSocket before native messaging |
| **Panel links** | maximum number of links shown in the page panel |
| **Socket wait (ms)** | how long to wait for the app before the native fallback |
| **Download all images** | smallest image (KB) and the image extensions collected by the panel |
| **Native host name** | the identifier of the native messaging host (`com.flowget.host`) — fixed |
| **Reset to Defaults** | puts every setting back to the the defaults |
| **Test** | sends a `ping` to the app and shows the answer |

The same settings are also in the app (*Browser* button → *Capture and panel* and
*Download all images*). Either side changes them; the app is the owner.

The settings are stored under the `flowget_*` keys in the extension as well;
they are only a copy for when the app is closed.

## Troubleshooting

| Symptom (Chrome error) | Cause | Fix |
| --- | --- | --- |
| *Specified native messaging host not found* | the host is not registered | run `app\install.ps1` again, check `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.flowget.host` |
| *Access to the specified native messaging host is forbidden* | the extension id is not in `allowed_origins` (no wildcards are allowed) | reload the unpacked extension so it gets the pinned id, or run `app\update-chrome-manifest.ps1 -ExtensionId <id>` |
| *Native host has exited* | the host binary is missing or fails at once | check `%LOCALAPPDATA%\FlowGet\flowget-host.exe` exists |
| *Native messaging is not allowed for temporarily installed add-ons* (Firefox) | Firefox only allows native messaging for a signed add-on | use the WebSocket (it works out of the box in Firefox) or sign the add-on |
| the browser downloads the file anyway | the app is not running, or the file type is not in the list | start the app, check the settings page |
| nothing appears in the app | the app was closed when the link was captured | the download is queued and starts with the next launch of the app |
| the browser icon shows `!` | the app is not reachable | start `%LOCALAPPDATA%\FlowGet\flowget.exe` |

The log of the browser is next to the program:
`%LOCALAPPDATA%\FlowGet\browser.log` — it shows every command the browser sent
and whether the app accepted it.

Chrome logs the details in
`%LOCALAPPDATA%\Google\Chrome\User Data\chrome_debug.log`
(start Chrome with `--enable-logging --log-level=1` and look for
`native_messag`).
