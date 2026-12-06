# FlowGet Integration v2

The browser companion of FlowGet, rebuilt so it works the way the Internet
Download Manager integration does: the browser **stops its own copy first**, then
the app downloads the file with the session the browser had (cookies, referrer,
user agent, content type).

Why a new folder instead of patching `extension/`:

- one shared core for Chrome/Edge (MV3) and Firefox (MV2) instead of two
  hand-copied trees;
- **no WebSocket** and no local port: everything goes through the native
  messaging host (`com.flowget.host`), so there is nothing to authenticate and
  nothing to block (Chrome's Local Network Access no longer applies);
- the capture queue is durable (`chrome.storage.session`), so an app restart or
  a service-worker sleep never loses a link;
- the capture id travels end to end, so the same link is added once.

## Build

From the root of the repository (the generator is a Rust binary of the app):

```powershell
cargo run --bin make-extension
cargo run --bin make-extension -- --enterprise   # adds webRequestBlocking to Chrome
cargo run --bin make-extension -- --check        # what CI runs: nothing to update
```

`shared/` is copied into `chrome/` and `firefox/`; each folder is self-contained
(a manifest cannot reach `../shared`).

## Load it

- **Chrome / Edge**: `chrome://extensions` → Developer mode → *Load unpacked* →
  `extension-v2/chrome`.
  The id stays `lipnnafdccpiiccngcfnmcadeapcolah` (the `key` in the manifest), so
  the native host registration already points at it.
- **Firefox**: `about:debugging` → *This Firefox* → *Load Temporary Add-on* →
  `extension-v2/firefox/manifest.json`.

## Install it the way IDM does

**Firefox, by policy (no click, as administrator):**

1. `cargo run --bin make-extension`
2. Zip `firefox/` with `manifest.json` at its root: `flowget-firefox.xpi`
   (the folder's contents at the top level of the zip).
3. Write `Mozilla Firefox\distribution\policies.json`:

   ```json
   {"policies": {"ExtensionSettings": {"flowget@flowget.app": {
     "installation_mode": "force_installed",
     "install_url": "file:///C:/path/to/flowget-firefox.xpi"}}}}
   ```

The next start of Firefox installs and enables the companion.

**Chrome / Edge cannot be scripted by Google's design**: an extension may only
install itself from the Web Store, from an enterprise policy with an update
URL, or with the *Load unpacked* button:

1. `cargo run --bin make-extension`
2. `chrome://extensions` → *Developer mode* → *Load unpacked* → `extension-v2/chrome`.

For an enterprise deployment, `make-extension --enterprise` adds the
`webRequestBlocking` permission the policy install needs; a `.crx` signed with a
different key gets a different id, and the native host manifest has to be
registered for that id (`flowget-host --install` writes the pinned one).

## What it does

| Behaviour | Layer |
| --- | --- |
| Takes over a download before the browser finishes it | `downloads.onCreated` → `cancel()` **before any await**, then capture |
| Classifies by the resolved filename (`Content-Disposition`) and MIME, not only the URL | `core.shouldCapture` |
| Sends cookies / referrer / user agent / content type / length | capture payload v2 |
| Never loses a capture when the app is closed | durable queue + 1-minute alarm + retries with backoff |
| Adds the same link once | `capture_id` + a 10-minute taken-window |
| Alt+click a link, right-click → *Download link with FlowGet* | `content.js`, `contextMenus` |
| Video: floating *Download this video* button, HLS/DASH manifests, YouTube formats | `content.js` + `resolveYouTube` |
| Settings come from the app (single source of truth) | `get_settings` / `set_settings` |

## Protocol (v2)

```json
{
  "v": 2,
  "action": "download",
  "capture_id": "1a2b3c4d-5e6f7a8b",
  "url": "https://cdn.test/film.mp4?token=…",
  "filename": "film.mp4",
  "referrer": "https://site.test/watch/1",
  "page_url": "https://site.test/watch/1",
  "cookies": "sid=…",
  "user_agent": "Mozilla/5.0 …",
  "content_type": "video/mp4",
  "content_length": 734003200,
  "is_media": true,
  "stream": { "kind": "hls", "manifest_url": "…/index.m3u8" },
  "pair": { "video_url": "…", "audio_url": "…" },
  "via": "downloads"
}
```

The app answers `{"status":"ok"|"queued"}` (delivered), `{"status":"error"}`
(retry) or `{"status":"error","rejected":true}` (never retry).

## Enterprise / policy install

`make-extension --enterprise` adds `webRequestBlocking`. Chrome only accepts it for
policy-installed extensions, which is also how the interception becomes truly
pre-emptive (the request is cancelled before a byte is fetched). Without it the
module still works through `downloads.onCreated`.

## Tests

```powershell
node --test tests/
```

The core has no `chrome.*` and no DOM, so the queue, the classification and the
deduplication are tested for real.
