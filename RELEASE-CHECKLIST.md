# FlowGet release checklist (0.6.x / extension v2.0.0)

Use this on a Windows machine with Chrome/Edge and optionally Firefox installed.
The numbers move: the count below is the one of `main` on 2026-12-05, and
`grep -rc '#\[test\]' src | awk -F: '{s+=$2} END {print s}'` gives the current one.
Automated checks in this repo: `cargo fmt --check`, `cargo clippy`, `cargo build`,
`cargo test` (170 passed), `cargo run -q --bin make-extension -- --check`,
`node --test extension-v2/tests/core.test.mjs` (13 passed). `release.yml` runs
`cargo test` before it builds, so a tag cannot ship untested code.

## 1. Build and install

- [ ] Build release binaries:
  ```powershell
  cd <the checkout>
  cargo build --release
  ```
- [ ] Install/register native host + manifests (or run portable exe):
  ```powershell
  cargo run --release --bin release -- --setup
  .\FlowGet-Setup.exe
  ```
  The setup program is the installer; `flowget-host.exe --install` does the same
  registration without copying anything (a build already in place).
- [ ] Start app: `%LOCALAPPDATA%\FlowGet\flowget.exe` (or `flowget.exe --portable` to keep runtime data beside the exe).
- [ ] Reload extension:
  - Chrome/Edge: `chrome://extensions` → Developer mode → Reload unpacked `extension-v2\chrome` (ID must remain `lipnnafdccpiiccngcfnmcadeapcolah`).
  - Firefox: `about:debugging` → This Firefox → Load Temporary Add-on `extension-v2\firefox\manifest.json`.

## 2. Bridge and capture validation

- [ ] `flowget status` (the app running) answers on the native port.
- [ ] Extension popup shows connected/running state; "Open FlowGet" focuses app.
- [ ] Normal file download is captured (per settings/file types) and appears in app.
- [ ] YouTube: MP4/audio options/icon/panel appear as expected; chosen download starts and completes visibly.
- [ ] **Alt+click** on a link takes it over when app is running (and respects capture rules).
- [ ] "Download all images" in page panel collects large page images and sends them to app.
- [ ] "Import Browser Downloads" in popup triggers browser history import flow and app shows selectable transfer/import entries.

## 3. Download engine and UX

- [ ] Segmented/resume download completes; speed/time-left/status update correctly.
- [ ] File info dialog: add mirror URLs (one per line) and confirm fallback to mirrors on main URL failure.
- [ ] Direct `http://`/`https://` URLs work (including direct IP URLs where reachable).
- [ ] Proxy setting (`Prefs.proxy`) is applied for supported transfers.
- [ ] Duplicate detection behaves as configured.
- [ ] Windows toast appears on completed download when enabled.
- [ ] Image thumbnails render in rows when enabled (and cache behaves reasonably).
- [ ] Import/export download list (JSON) works from transfer UI.
- [ ] Extension popup: quick-add; live downloads with Pause/Resume/Folder/Remove; "Grab all links" opens the app's page grabber; "Download links in selected text"; checkable page-link list; settings open in the app; category picker.
- [ ] Background: app starts with Windows (Run key) and stays in the tray; closing the window hides it, tray "Quit" exits; extension still captures downloads while the window is hidden.
- [ ] Language switch (Preferences → General): EN/FR/Darija/AR; table headers translate and Arabic/Darija text is right-to-left.
- [ ] DASH merge (Preferences → Downloads → Streams): with ffmpeg installed, join a video + audio file into one MP4; "Check ffmpeg" reports correctly.
- [ ] Torrent handoff (Preferences → Network): a `magnet:` link opens the configured torrent handler and shows a clear message instead of an HTTP error.

## 4. CLI and local HTTP API (app running)

Ports: native IPC `1003`, HTTP API `1004` (both `127.0.0.1`).

- [ ] CLI:
  ```powershell
  flowget status
  flowget list
  flowget add "https://example.com/file.zip" --name file.zip --folder "C:\Downloads" --mirror "https://mirror.example/file.zip"
  flowget pause <id>
  flowget resume <id>
  flowget open <id>
  flowget remove <id>
  ```
- [ ] HTTP API (mutating commands require POST, everything but `/help` needs `X-FlowGet-Token` from `flowget token`):
  - `GET http://127.0.0.1:1004/status`
  - `GET http://127.0.0.1:1004/list`
  - `GET http://127.0.0.1:1004/help` (no token)
  - `POST http://127.0.0.1:1004/add` with JSON body (e.g. `{"url":"...","mirrors":["..."]}`); without the token it must answer `401`
  - `POST /pause`, `/resume`, `/remove`, `/open` with `{"id":...}`

## 5. Packaging / release hygiene

- [ ] `cargo build --release` produces `flowget.exe` and `flowget-host.exe` in `target\release`.
- [ ] `flowget-host.exe --install` writes the two manifests next to the host, the three registry
      keys, the `Run` entry and the two shortcuts, and prints the extension id it registered.
- [ ] Portable package contains `flowget.exe`, `flowget-host.exe`, `extension/`, `README.txt` and
      `version.txt`; running with `--portable` keeps data beside the exe.
- [ ] `cargo run -q --bin make-extension -- --check` says `chrome/ and firefox/ match shared/`.
- [ ] `src/whats_new.rs` has a sheet for the version, and `cargo run -q --bin bump -- <version> --check`
      says what is missing.
- [ ] Update the release notes and tag.

## 6. Remaining roadmap (prioritized — completed items moved out)

- **Release/ops:** CI release pipeline (build + tag + attach zip), auto-update strategy, VPS/RDP CLI/API cookbook. (Portable zip + CI checks are done.)
- **Large-download workflows:** proxy profiles, per-mirror progress/status reporting, resilience tuning for unstable links.
- **Media/advanced capture:** automatic DASH track pairing for YouTube (manual join is done), broader site/grabber support, mirror-site manager.
- **Protocols/engines:** FTP/SFTP evaluation (torrent/magnet handoff is done — not a full P2P engine).
- **QA:** automated real-browser E2E (Chrome CDP/Playwright) where environment permits.
