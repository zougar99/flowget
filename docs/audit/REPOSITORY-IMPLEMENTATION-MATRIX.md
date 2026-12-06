# FlowGet — Repository Implementation Matrix

> **Read-only audit.** No source file was changed to produce this document.
> Every line number and every count below was read from the checkout, not recalled.
> Commit: `1e725d6` (main). Date: 2026-12-06.
>
> Classification: **REAL** = implemented and on the live call chain · **PARTIAL** =
> implemented but not connected, or connected but missing pieces · **DEMO** = simulated ·
> **MISSING** = absent · **BROKEN** = present with a defect that makes it wrong.

---

## 0. The one sentence that explains everything

The repository contains **two applications**:

| | Old app | New app |
|---|---|---|
| Window | `src/app.rs` — egui, **15 791 lines** | `app/` — React + Tauri 2, **1 804 lines** |
| Engine | `engine/` — 6 851 lines, **connected** | **not connected at all** |
| Persistence | `%APPDATA%\FlowGet\state.json` | in-memory `Vec<Download>` seeded with demo rows |
| Release | v0.7.2 (`FlowGet-Setup.exe`) | v0.8.0 (`FlowGet_0.8.0_x64-setup.exe`) |

The new app is a **beautiful, tested, correctly-authorized demo**. The old app is a
**real download manager with an egui window**. Nothing joins them. That is the gap
this project has to close, and every finding below is a facet of it.

---

## 1. Measured inventory

| Area | Lines | Tests | Verdict |
|---|---|---|---|
| `engine/` (transfers, HLS, DASH, torrent, FFmpeg, archives) | 6 851 | 65 | **REAL** |
| `domain/` (model, settings, i18n) | 2 976 | 34 | **REAL** |
| `src/` (egui app, native host, CLI, API, setup) | 21 089 | 86 | **REAL** (old app) |
| `extension-v2/` (Chrome + Firefox) | 5 133 | — | **REAL** |
| `app/rules/` (states, transition guard, store) | 968 | 12 | **REAL**, but its store is in-memory + seeded |
| `app/src-tauri/` (shell, 12 commands) | 4 files | — | **PARTIAL** — commands exist, none touch the engine |
| `app/src/` (React UI) | 1 804 | 15 | **REAL UI** on **DEMO data** |
| SQLite | 0 lines | 0 | **MISSING** |

---

## 2. The call chain, end to end, for the operation that matters

**"Start this download"** — traced through both apps.

### 2.1 New app (what ships in v0.8.0)

```
DownloadRow.tsx  onStart
  → App.tsx  attempt(api.start([id]))
    → lib/api.ts  call("start_items")
      → inTauri?  __TAURI_INTERNALS__ present
          YES → core.invoke("start_items") → commands.rs start_items
                  → store.transition(ids, Status::Starting)
                  → ** and then nothing. No engine. No file. **
          NO  → DemoBackend.invoke("start_items") → sets a status, starts a
                setInterval that invents a speed with Math.random()
```

`app/src-tauri/src/commands.rs:22-24`:

```rust
pub async fn start_items(app: State<'_, App>, ids: Vec<String>) -> R {
    app.store.transition(&ids, Status::Starting)
}
```

**Verdict: DEMO in both branches.** In the desktop build the status moves to
`starting` and stays there forever, because no code ever moves it to
`downloading`, writes a byte, or emits a progress event. In the browser preview a
timer fabricates a plausible speed and a progress bar. The grep for
`flowget_engine` / `flowget-engine` inside `app/` returns **one hit**, and it is a
string literal: `host: "flowget-engine"` in `store.rs:34`.

### 2.2 Old app (what ships in v0.7.2)

```
src/app.rs:2268
  let (rt, handle) = engine::spawn(task, options);
```

The real path: `engine::spawn` → `transfer.rs` segmented HTTP with ranges →
`TaskRuntime::snapshot()` → `LiveProgress` → painted in egui. **REAL.**

---

## 3. Feature matrix

### 3.1 Download

| Feature | Old app | New app | Verdict |
|---|---|---|---|
| Segmented HTTP with ranges | `engine/src/transfer.rs` | — | **REAL** (old) / **MISSING** (new) |
| Dynamic segmentation | `engine.rs:81 connections_for` | — | **REAL** (old) |
| Pause / resume | `TaskRuntime::request_pause` | status only | **REAL** (old) / **DEMO** (new) |
| Cancel | `request_cancel` | status only | **REAL** (old) / **DEMO** (new) |
| Retry / backoff | `engine.rs` retry paths | status only | **REAL** (old) / **DEMO** (new) |
| Resume validation (ETag, Last-Modified, If-Range) | `parse_http_date`, `parse_digest_sha256` | — | **REAL** (old) / **MISSING** (new) |
| HTTP 416 handling | engine | — | **REAL** (old) |
| Checksum verify (SHA-256) | `sha256_file`, `normalize_checksum` | — | **REAL** (old) / **MISSING** (new) |
| HLS + AES-128 | `engine/src/hls.rs` (298) | — | **REAL** (old) |
| DASH | `is_dash_manifest`, `dash-mpd` | — | **REAL** (old) |
| Torrent | `engine/src/torrent.rs` (122) | — | **PARTIAL** (external client stance) |
| FFmpeg merge | `media_merge.rs`, `tools.rs` | — | **REAL** (old) |
| yt-dlp | `tools.rs` | — | **REAL** (old) |
| Rate limit (global + per-task) | `Throttle`, `set_global_limit` | — | **REAL** (old) |
| Host connection limits | `host_limit`, `lower_host_limit` | — | **REAL** (old) |
| Progress events to UI | egui repaint | `kind:"updated"` from DemoBackend | **REAL** (old) / **DEMO** (new) |

### 3.2 Authorization (the user's hard requirement)

| Requirement | Where | Verdict |
|---|---|---|
| Capture ≠ start; browser capture → PendingApproval | `app/rules/src/model.rs` `Source::initial_status`; `store.rs:24` | **REAL** (tested) |
| PendingApproval cannot be started directly | `store.rs` `transition` guard, named error | **REAL** (tested) |
| Batch with one illegal id changes nothing | `store.rs:48` validate-then-mutate | **REAL** (tested) |
| Audit record per approval | — | **MISSING** |
| Approval persists across restart | — (store is in memory) | **MISSING** |
| Old app's equivalent | `src/app.rs` has no PendingApproval at all | **MISSING** |
| Extension does not start a download on its own | `extension-v2/shared/background.js` — it hands the item to the app | **REAL** (see SECURITY-GAP) |

**This is the one subsystem the new app got right, and it is the one the old app
never had.** The guard is real, small, and tested. It must survive into the
unified application unchanged.

### 3.3 Persistence

| Feature | Verdict |
|---|---|
| SQLite | **MISSING** — zero references to `rusqlite`/`sqlx` in any manifest |
| Versioned migrations | **MISSING** |
| New app survives restart with its data | **BROKEN** — `Store::new()` always seeds `seed_downloads()` |
| `Store::empty()` referenced by a comment | **MISSING** — `grep -rn "fn empty" app/rules/src/` returns nothing |
| Old app's `state.json` | **REAL** — `src/app.rs`, single-writer |
| Migration from `state.json` | **MISSING** |

`app/rules/src/store.rs:158-160` says *"This seed exists for the demo backend and the
preview; `Store::empty()` is what the shipped build starts with."* There is no
`Store::empty()`. The comment describes an intention that was never written.

### 3.4 Browser integration

| Feature | Verdict |
|---|---|
| Chrome extension (MV3, service worker) | **REAL** — 5 133 lines across both browsers |
| Firefox extension | **REAL** |
| Native messaging host | **REAL** — `src/native_host.rs` (511), `src/bin/flowget-host.rs` |
| Extension ↔ new app | **MISSING** — `app/src-tauri` has no native-messaging listener |
| Extension id/host name stability | **REAL** — must not change (see MIGRATION-PLAN) |

### 3.5 UI screens

The master spec lists **20 screens**. What exists:

| Screen | New app | Notes |
|---|---|---|
| Dashboard | **REAL** | demo data |
| All / Active / Queued / Completed / Failed / Paused | **REAL** | one `rowsFor` filter, demo data |
| Pending approval | **REAL** | the best screen in the app |
| Settings | **REAL** | persists through the store only |
| Sidebar | **REAL** | |
| Download details | **MISSING** | no route |
| Scheduler | **MISSING** | |
| Categories | **MISSING** | model has them, no screen |
| Browser integration | **MISSING** | |
| Video downloads | **MISSING** | engine has the scanner |
| Torrent | **MISSING** | |
| History | **PARTIAL** | reuses the completed filter |
| Connection statistics | **MISSING** | |
| Notifications | **PARTIAL** | toasts only |
| Security center | **MISSING** | |
| Logs & diagnostics | **MISSING** | |
| Foundations (design tokens) | **REAL** | `/#foundations`, not a product screen |

**10 of 20 present, 1 partial, 8 missing, 1 tool page.**

### 3.6 Commands and events

The master contract names **16 commands** and **17 events**. Implemented in
`app/src-tauri/src/commands.rs` (12) — missing `get_settings`, `get_categories`,
`get_statistics`, `open_download_file`, `shutdown`, and only `reveal_path` exists
of the two file operations. Events: the shell emits **nothing**; `api.ts` listens
on one channel `core` that no Rust code ever emits to. In the desktop build the
UI therefore never receives a progress update of any kind.

---

## 4. Test inventory (measured)

| Suite | Count | Runs where |
|---|---|---|
| `app/rules` (`cargo test`) | 12 | CI `desktop` job |
| UI (`vitest`) | 15 | CI `app` job |
| `engine/` unit + integration | 65 | CI `backend` job |
| `domain/` | 34 | CI `backend` job |
| `src/` (old app) | 86 | CI `backend` job |
| **Total** | **212** | 7/7 jobs green |

Every one of the 212 passes. **None of them crosses the boundary that matters**:
there is no test that runs a command and asserts a byte arrived on disk, because
no command can produce a byte.

---

## 5. Summary verdict

| Question | Answer |
|---|---|
| Is there a real download engine? | **Yes** — 6 851 lines, 65 tests, shipping since v0.5.0 |
| Does the new UI use it? | **No** |
| Does the new UI persist anything? | **No** — the store is a seeded `Vec` |
| Is the authorization gate real? | **Yes** — and it is the only thing in `app/` that touches a rule |
| Is there any SQLite in the repository? | **No** |
| Can a user download a file with v0.8.0? | **No** |
| Can a user download a file with v0.7.2? | **Yes** |

The rest of this audit — backend, frontend, security, testing, migration — is in
the sibling documents, and the ordered plan is in `docs/audit/IMPLEMENTATION-PLAN.md`.
