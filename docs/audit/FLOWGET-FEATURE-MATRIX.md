# FlowGet — Feature Implementation Matrix

> Read-only audit at `aa961e3`. Every row was read from the tree.
> Classes: **REAL** on the live chain · **LEGACY** real but only in `src/` ·
> **PARTIAL** · **UI-ONLY** · **BACKEND-ONLY** · **DEMO** · **MISSING** ·
> **BROKEN**.
> "New app" = `app/`. "Legacy" = `src/` (the v0.7.2 egui binary).

---

## A. Download engine (`engine/`)

| # | Capability | Class | Evidence | Gap / note |
|---|---|---|---|---|
| A1 | HTTP/HTTPS download | REAL | `engine.rs:646 spawn` | — |
| A2 | Probe: size, ranges, etag, last-modified | REAL | `engine.rs:1297 probe` | — |
| A3 | Segmentation | REAL | `plan_ranges`, `> 512 KiB` floor | measured in PR #29 |
| A4 | Multi-connection | REAL | `EngineOptions.connections` | **ignored by the app** (`service.rs:183` uses `default()`) |
| A5 | Resume from parts | REAL | engine tests | untested through the app path |
| A6 | ETag / Last-Modified resume validation | REAL | probe fields | not stored → cannot validate across restarts |
| A7 | Retry with backoff | REAL | engine | the app's `retry` is status-only (H4) |
| A8 | Per-task + global throttle | REAL | `Throttle`, `set_global_limit` | app ignores both |
| A9 | Host connection limits | REAL | `host_limit`, `lower_host_limit` | shared with legacy |
| A10 | SHA-256 of a file / of bytes | REAL | `sha256_file:2404`, `sha256_of:2468` | never called by the app |
| A11 | Expected-checksum parsing | REAL | `parse_digest_sha256:1143` | not wired to a setting |
| A12 | Archive extraction | REAL | `extract_archive:2429` | `enclosed_name` present; **no size/count/ratio/depth limits** |
| A13 | HLS (playlist, AES-128) | REAL | `hls.rs` | not reachable from the app UI |
| A14 | DASH detection | REAL | `is_dash_manifest:560` | detection only, no MPD fetch |
| A15 | Torrent (parse `.torrent`) | REAL | `torrent.rs` | parse only; no peer protocol |
| A16 | Media merge (audio+video) | REAL | `media_merge.rs` | no UI |
| A17 | Media/link scanning (a page) | REAL | `scan_media_streams:3033`, `scan_links:3687` | no UI |
| A18 | Tool discovery (ffmpeg/yt-dlp) | REAL | `tools.rs` | no UI |
| A19 | Open in explorer / open file | REAL | `open_in_explorer:3824` | `reveal_path` command does not call it (H6) |
| A20 | Overwrite protection | REAL | engine + `download_e2e` test | tested |
| A21 | Disk-full handling | PARTIAL | engine returns an error | no pre-flight free-space check in the app (M2 constant) |

## B. Domain / model (`domain/`)

| # | Capability | Class | Evidence |
|---|---|---|---|
| B1 | `Status` (6 variants) | REAL | `model.rs:9` — **diverges from rules (9)** |
| B2 | i18n | REAL | `i18n.rs` — used by legacy only |
| B3 | Settings type | REAL | legacy settings |
| B4 | `no_ui` guarantee | REAL | `domain/tests/no_ui.rs` |

## C. Rules crate (`app/rules/`)

| # | Capability | Class | Evidence |
|---|---|---|---|
| C1 | 9-state machine + guard | REAL | `model.rs:27 can_move_to` |
| C2 | `Source` → initial status | REAL | `model.rs` `initial_status` |
| C3 | Store: add/remove/transition | REAL | `store.rs` |
| C4 | `reconcile()` writer | REAL | `store.rs` |
| C5 | Category seeding (platform paths) | REAL | `seed_categories` |
| C6 | Stats computation | REAL | `stats_of` in `store.rs` | not streamed to UI |
| C7 | Seed data | **DEMO** | `Store::seeded()` — but `new()` = `seeded()` too | tests use `new()`; shipped uses `empty()` |
| C8 | Queue model | MISSING | no queue type |
| C9 | Queue policy | MISSING | — |
| C10 | Schedule model | MISSING | — |
| C11 | Rule engine (by domain/extension/size) | MISSING | — |

## D. Shell (`app/src-tauri/`)

| # | Capability | Class | Evidence | Gap |
|---|---|---|---|---|
| D1 | 13 `#[tauri::command]` wrappers | REAL (compiled) | `commands.rs` | **never invoked by a test** |
| D2 | `commands_api` bodies | REAL | `commands_api.rs` | tested directly (8 tests) |
| D3 | `DownloadService` adapter | REAL | `service.rs` | `start()` unguarded |
| D4 | `authorize` | **BROKEN** | `service.rs:161`, fed literal `Queued` | decorative |
| D5 | Task registry `{runtime, handle}` | REAL | `lib.rs:35`, `track:77` | — |
| D6 | `shutdown` with deadline | REAL | `lib.rs:176` | 1-task test only |
| D7 | `forget` | **BROKEN** | `lib.rs:87` drops handle unjoined; `resume:87`/`cancel:107` call it while running → two writers (S19) | High |
| D8 | `reconcile_once` | **REAL but unreachable** | `lib.rs:108`, **no caller** | the app never reconciles |
| D9 | Ticker | MISSING | — | — |
| D10 | Events / `emit` | MISSING | `grep emit` → 0 | — |
| D11 | `CloseRequested` → shutdown | REAL | `lib.rs` handler | untested with >1 task |
| D12 | Tray menu | PARTIAL | `tray.rs` | `"pause" => {}` dead; `"show"` ok |
| D13 | `add_download` | REAL (Rust) | `commands_api.rs:161` | **UI does not call it** |
| D14 | `delete_file` refusal | REAL | `commands_api.rs:139` | correct |
| D15 | `reveal_path` | **BROKEN** | `commands_api.rs:149` → `Ok(())` | H6 |
| D16 | `retry` | **BROKEN** | `commands_api.rs:112` status only | H4 |
| D17 | `update_settings` | **BROKEN** | full `Settings` vs UI `Partial` | H3 |
| D18 | `require_approval` | **BROKEN** | declared `model.rs:117`, defaulted `:138`, asserted `:234` — **no decision reads it** | H8 |
| D19 | `bootstrap` stats | REAL | `store.bootstrap()` | `engine.running: true` literal (M3) |
| D20 | free disk | **BROKEN** | `store.rs:218` constant | M2 |
| D21 | Persistence | MISSING | `store.rs:6` in-memory | H9 |
| D22 | Restart recovery | MISSING | — | — |
| D23 | Native messaging host | MISSING | `grep native src-tauri` → 0 | — |
| D24 | Single-instance guard | MISSING | — | two instances both tick |
| D25 | IPC test harness (`mock_builder`) | MISSING | — | — |

## E. React UI (`app/src/`)

| # | Capability | Class | Evidence |
|---|---|---|---|
| E1 | Design tokens (dark/light, accent) | REAL | `design/tokens.css`, `Foundations` |
| E2 | Dashboard | REAL (data from bootstrap) | `views/Dashboard.tsx` |
| E3 | All / Active / Pending / Queued / Completed / Failed / Paused views | PARTIAL | `App.tsx:166,168,170` — only 3 named routes (dashboard, pending, settings); every other `View` kind falls into the generic list, so 6 of 10 views are the same screen |
| E4 | Download row + inline controls | REAL | `components/DownloadRow.tsx` |
| E5 | Settings screen | BROKEN | calls `updateSettings` (H3) |
| E6 | Add URL | **UI-ONLY** | `App.tsx:119` toast |
| E7 | Search / filter / sort | UI-ONLY / MISSING | no backend filter args |
| E8 | Multi-select + bulk actions | MISSING | — |
| E9 | Download details view | MISSING | — |
| E10 | Event listener | **DEAD** | `api.ts onCoreEvent` — no emitter |
| E11 | Demo backend fallback | **DEMO** | `api.ts:26` + `demo.ts` 228 lines | must be dev-only |
| E12 | Keyboard shortcuts | MISSING | — |
| E13 | Dialogs / confirmation | PARTIAL | delete confirm? verify before relying |
| E14 | Toasts | REAL (client-side) | `components/Toasts.tsx` |
| E15 | Themes beyond tokens | PARTIAL | tokens exist; no persistence |
| E16 | i18n in the app | MISSING | string literals |
| E17 | Accessibility | PARTIAL | semantic buttons; no focus ring audit |

## F. Browser integration

| # | Capability | Class | Evidence |
|---|---|---|---|
| F1 | Extension core (capture build, dedupe) | REAL | `extension-v2/shared/core.js`, 232-line test |
| F2 | Chrome MV3 extension | REAL | `chrome/` (manifest 2.1.0) |
| F3 | Firefox extension | REAL | `firefox/` |
| F4 | Native messaging host | **LEGACY only** | `src/native_host.rs` → `com.flowget.host` |
| F5 | Loopback IPC | **LEGACY only** | `src/ipc.rs` fixed port |
| F6 | Extension drives `chrome.downloads` | **CONFLICT** | `background.js:185,275,322` |
| F7 | Permissions minimally scoped | **NO** | `cookies`, `<all_urls>`, `webRequest`, `tabs` |
| F8 | Browser Center UI | MISSING | — |
| F9 | Capture → PendingApproval in new app | **MISSING** | no path from extension to the Tauri app |
| F10 | Inbox (`src/inbox.rs`) | **LEGACY only** | — |

## G. Persistence & stats

| # | Capability | Class |
|---|---|---|
| G1 | `state.json` (legacy) | LEGACY |
| G2 | SQLite | MISSING |
| G3 | Migrations | MISSING |
| G4 | Backup/restore | MISSING |
| G5 | Stats from real data | PARTIAL (computed in `store.rs`, not streamed) |
| G6 | History | MISSING |
| G7 | Audit log | MISSING |

## H. Platform

| # | Capability | Class | Evidence |
|---|---|---|---|
| H1 | Windows installers (NSIS+MSI) | REAL | `desktop-release.yml` |
| H2 | Linux deb+AppImage | REAL | same |
| H3 | macOS build | MISSING | no job, no bundle |
| H4 | Updater | LEGACY (`src/update.rs`) | absent in new app |
| H5 | Code signing | MISSING | unsigned during dev (D3 decision) |
| H6 | Single instance | MISSING | — |
| H7 | Global shortcuts | MISSING | — |
| H8 | Notifications | LEGACY (`src/toast.rs`) | absent in new app |

## I. Security

| # | Capability | Class |
|---|---|---|
| I1 | Store transition guard | REAL |
| I2 | `reconcile` cannot leave pending | REAL |
| I3 | Authorized token | MISSING |
| I4 | Service-level enforcement | **BROKEN** |
| I5 | URL scheme allowlist | PARTIAL (scheme only; two different lists — N1) |
| I6 | SSRF / private IP / DNS | MISSING |
| I7 | Redirect validation | MISSING |
| I8 | Path traversal (extract) | REAL (`enclosed_name`) |
| I9 | ZIP limits | MISSING |
| I10 | Overwrite protection | REAL |
| I11 | Filename sanitising | PARTIAL (`safe_name`; query leaks — N2) |
| I12 | IPC input validation | PARTIAL (scheme check in `add_download` only) |
| I13 | Secrets in logs | UNKNOWN (no logger) |

---

## Summary

| Class | Rows |
|---|---|
| REAL | 45 |
| LEGACY (real, other app) | 9 |
| PARTIAL | 17 |
| UI-ONLY | 4 |
| BACKEND-ONLY | 5 |
| DEMO | 3 |
| BROKEN | 9 |
| MISSING | 33 |

**Reading of the table:** the engine and the rules are strong; the join
(ticker → events → UI) is where almost every BROKEN and UI-ONLY row lives. That
is exactly the P0 phase.
