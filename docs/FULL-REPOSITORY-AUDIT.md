# FlowGet — Post-B2 Full Repository Audit

> **Read-only.** No production file was changed to produce this document.
> Base: `299c547` (PR #26 merged). Date: 2026-12-06.
> Every finding was read from the tree. Nothing here is recalled.
>
> **Classification legend**
> - **CONFIRMED-BY-CODE** — visible in the source at the line given.
> - **CONFIRMED-BY-TEST** — an automated test proves it.
> - **CONFIRMED-BY-RUNTIME** — observed on a real run (stated where).
> - **RISK** — plausible, needs a runtime test before it is called a bug.

---

## 0. Verdict first

**B2 is real, and it is narrower than its title.**

The merged test calls `DownloadService::download_blocking()` **directly**. It
does not pass through `commands::start_items`, the Tauri `invoke` bridge, or
React. What it proves is real and valuable:

| Proven | Evidence |
|---|---|
| The engine downloads over a real socket | `download_e2e.rs`, 4 tests, Windows CI |
| A file is created, with the exact bytes | byte equality against a 64 KiB payload |
| Size and SHA-256 match | both against the payload and the engine's own hash |
| An unapproved row writes nothing | refused before a thread exists |
| A failed download reports Failed and leaves no file | dead port test |
| An existing file is not overwritten | `payload (1).bin` |

What it does **not** prove:

| Not proven | Why |
|---|---|
| React → Tauri → command → store → adapter → engine | the test bypasses the command layer entirely |
| The UI ever learns that a download finished | no event bridge exists (§3.1) |
| Pause / Resume / Cancel from the app | tested at the service only, not through commands |
| A restart keeps anything | the store is in memory (§3.6) |
| Multi-segment Range is actually correct | **the test server ignores the end of the range** (§2) |

**This audit confirms every one of your eight findings, and finds four more.**

---

## 1. What B2 actually changed, measured

```
git diff --stat 8b26489..299c547 -- engine/ domain/     → (empty)
git diff 299c547~1..299c547 -- extension-v2/            → (empty)
```

The engine is untouched. The extension is untouched. The change is 4 files:
`service.rs` (new, 322), `commands.rs`, `lib.rs`, `rules/{model,store}.rs`.

**That is the right shape for a first slice and the wrong shape to call done.**

---

## 2. The test server does not honour the end of a Range

`app/src-tauri/tests/download_e2e.rs`, `serve()`:

```rust
let start: usize = spec.trim_start_matches("bytes=").split('-').next()...;
let slice = &body[start.min(body.len())..];          // ← to the END of the body
headers.push(Header::from_bytes(&b"Content-Range"[..],
    format!("bytes {start}-{}/{total}", total - 1)...));  // ← claims total-1
```

For a request `Range: bytes=16384-32767` the server returns **49152 bytes** and
labels them `16384-65535`. The engine asked for a segment and got the rest of
the file.

**Severity: High. Classification: CONFIRMED-BY-CODE.**
**Why it matters:** the "segmented download" in the passing test may be a single
contiguous read that happens to produce the right file. The test proves the
file's bytes, not the segmentation. A server that over-delivers also masks an
engine bug where segment boundaries are trusted.

**Required fix:** parse both ends, return `body[start..=end]`, set
`Content-Range: bytes {start}-{end}/{total}`, and **assert the number of Range
requests is > 1** for a download above the segmentation threshold.
**Regression test:** `segmented_download_issues_more_than_one_range`.

---

## 3. Confirmed defects

Every row: severity, the file and line, what the code does, and the test that
must exist afterwards.

### 3.1 — No progress reaches the UI · **Critical**

| | |
|---|---|
| Where | `app/src-tauri/src/lib.rs` (no `emit`), `app/src/lib/api.ts:34` (`listen("core")`) |
| Behaviour | `grep -rn "emit(" app/src-tauri/src/` → **zero hits**. `rt.snapshot()` is called in exactly one place: the blocking loop inside `service.rs:208`, which only tests use. |
| Reproduction | Start a download from the desktop build. The row stays `Starting` forever. |
| Expected | `download_progress` events while running, a terminal event after. |
| Actual | The window never receives one event; a finished download still reads `Starting`. |
| Fix | A poller (`Task::spawn` in the Tauri runtime) reading every task's snapshot at ~250 ms, writing the row, and emitting a typed event. |
| Test | `progress_events_arrive_and_the_row_finishes` |

### 3.2 — The `JoinHandle` is discarded · **Critical**

| | |
|---|---|
| Where | `commands.rs:62` and `:103`: `Ok((runtime, _handle)) => app.track(id, runtime)` |
| Behaviour | The thread handle is dropped. Nothing can wait for a task, join it, or know it is done except by polling the runtime. |
| Expected | The registry holds both; shutdown joins them with a timeout. |
| Fix | `struct Task { runtime: Arc<TaskRuntime>, handle: JoinHandle<()> }` in the registry. |
| Test | `closing_the_window_stops_and_joins_every_task` |

### 3.3 — `authorize()` is given a constant, not the row's status · **High**

| | |
|---|---|
| Where | `commands.rs:59` and `:100`: `DownloadService::authorize(flowget_domain::model::Status::Queued)?` |
| Behaviour | The gate is handed a **literal**. It cannot refuse anything, because it is always told `Queued`. The real check is the separate loop above it, which is not atomic with the spawn. |
| Expected | The decision reads the row's actual status, inside the store's lock, and the spawn happens under that decision. |
| Fix | `store.begin_download(id) -> Result<Authorized, String>`: one lock, validates, moves to `Starting`, returns the row. The service then takes an `Authorized` token, not a status. |
| Test | `a_pending_row_cannot_reach_the_engine_even_with_a_direct_call` |

### 3.4 — `DownloadService::start()` does not enforce the gate itself · **High**

| | |
|---|---|
| Where | `service.rs`, `start()`: `Ok(spawn(task, EngineOptions::default()))` with no check |
| Behaviour | The service is safe only because its callers check first. A future command, the tray, the scheduler or the native host can call `start()` and skip the gate. |
| Expected | The engine door refuses an unauthorized request no matter who knocks. |
| Fix | `start()` takes an `Authorized` token produced only by `begin_download`. Make it the only public way in. |
| Test | a compile-time guarantee plus `the_service_cannot_be_started_without_a_token` |

### 3.5 — Settings are sent as a partial and deserialized as a whole · **High**

| | |
|---|---|
| Where | `app/src/views/Settings.tsx:67` → `api.updateSettings(p)` where `p: Partial<Settings>`; `commands.rs:149` takes `patch: Settings`; `store.rs` `g.settings = patch` |
| Behaviour | Changing the accent sends `{accent:"violet"}`. Serde needs every non-`Option` field, so the command **fails**. The demo backend merges a partial, so the UI test passes and the desktop build does not. |
| Reproduction | Desktop build → Settings → change accent. The toast reports a deserialization error. |
| Expected | Any subset of fields can be sent and is merged. |
| Fix | `SettingsPatch` with every field `Option<T>`, `Store::update_settings(patch)` merging under the lock, validation (`max_connections <= 32`, speed limit bounds). |
| Tests | one per setting, plus `a_partial_patch_keeps_the_other_fields` |

This is **the defect that best proves the audit's own point**: a green UI suite
on a demo backend hid a command that cannot succeed.

### 3.6 — `retry_items` does not retry · **High**

| | |
|---|---|
| Where | `commands.rs:123`: `app.store.transition(&ids, Status::Queued)` |
| Behaviour | The row goes to Queued. No thread is started. The user pressed Retry and nothing is fetched. |
| Expected | Queued, then the same path `start_items` uses. |
| Fix | Retry = flush the engine's sidecar (`.flowget.json`) + start. |
| Test | `retry_after_a_failure_downloads_the_file` |

### 3.7 — `approve_items` does not start · **High** (product decision)

| | |
|---|---|
| Where | `commands.rs:128`: transition to `Queued` and stop |
| Behaviour | Approving moves the row to Queued. The user must then press Start. That is a defensible **design** — but the UI gives no sign it is a two-step, so it reads as broken. |
| Expected | Either approve-and-start, or the row visibly says "queued — start it". |
| Fix | **Ask the user which.** If approve-and-start, the command calls the same start path after the transition. Whatever is chosen, the screen must say it. |
| Test | `approve_starts_or_says_it_queued` |

### 3.8 — `reveal_path` returns success and opens nothing · **High**

| | |
|---|---|
| Where | `commands.rs:154`: `let _ = path; Ok(())` |
| Behaviour | A button that says Open Folder does nothing and reports success. A fake success is worse than an error. |
| Fix | `tauri_plugin_opener::open_path(parent)` and propagate the error. Refuse a path outside the configured save roots. |
| Test | `reveal_refuses_a_path_outside_the_saves` |

### 3.9 — No Add URL / capture command exists · **High**

| | |
|---|---|
| Where | 12 commands, none is `add_download`; `App.tsx:119` toasts *"Add URL is the next dialog (phase 5)."* |
| Behaviour | The product's primary input does not exist in the desktop app. The browser extension still talks to the **old** binary's native host. |
| Fix | `add_download(url, dir?, name?)` → `store.add_capture` → `PendingApproval` (subject to §3.11). |
| Test | `an_added_url_lands_in_pending_approval` |

### 3.10 — `require_approval` has no effect · **High** (security)

| | |
|---|---|
| Where | `grep -rn require_approval app/rules/src app/src-tauri/src` → only `model.rs` and a test. `Source::initial_status()` decides by source alone. |
| Behaviour | The setting is stored, shown, and ignored. A user who turns approval **off** still gets PendingApproval; a future trusted-source policy has nothing to read. |
| Expected | The policy is consulted at capture time, and turning it off is itself an explicit, visible, auditable action. |
| Fix | `Store::add_capture` asks `settings.require_approval` **and** the source policy; default stays `true`. |
| Test | `turning_approval_off_is_honoured_and_recorded` |

### 3.11 — The store is still in memory · **High**

| | |
|---|---|
| Where | `store.rs:18`: `Mutex::new(Inner { downloads: Vec::new(), … })` |
| Behaviour | Every row is lost on quit, including any `PendingApproval`. "Approval survives restart" cannot be true. |
| Fix | SQLite (schema v1) + a migration reader for `state.json`; `Store::open(path)`. |
| Test | `statuses_survive_a_restart` |

### 3.12 — Partial failure in `start_items` · **Medium**

| | |
|---|---|
| Where | `commands.rs:51-66`: the transition validates the batch, then the spawn loop can fail on item 3 of 5 |
| Behaviour | Items 1–2 are `Starting` and running; item 3's row stays `Starting` with no thread. |
| Fix | Validate every row's destination and URL **before** the transition; the spawn loop then cannot fail for a reason that was knowable. |
| Test | `a_batch_with_one_bad_destination_changes_nothing` |

### 3.13 — Fake statistics and engine status · **Medium**

| | |
|---|---|
| Where | `store.rs:159` `free_disk: 118 * 1024 * MB`; `store.rs:62` `running: true, connections: 8` |
| Behaviour | The UI shows 118 GB free on every machine and an engine that is always running. |
| Fix | `fs2`/platform free-space call; `running` from the task registry's non-empty state; `connections` summed from live snapshots. |
| Test | `free_space_is_read_from_the_disk` |

### 3.14 — `EngineOptions` ignores the user's settings · **Medium**

| | |
|---|---|
| Where | `service.rs` `start()`: `EngineOptions::default()` (8 connections, no limit) |
| Behaviour | `maxConnections` and `globalSpeedLimit` are shown in Settings and never reach the engine. `engine::set_global_limit` exists and is never called. |
| Fix | Build `EngineOptions` from `Settings`; call `set_global_limit` on change. |
| Test | `the_settings_reach_the_engine_request` |

### 3.15 — Cross-platform category paths · **Medium**

| | |
|---|---|
| Where | `store.rs` `seed_categories`: `format!("{dir}\\\\Video")` |
| Behaviour | On Linux/macOS a category folder is literally `…\Video` — one file name with a backslash, not a directory. |
| Fix | `Path::new(&dir).join("Video")`. |
| Test | `category_folders_use_the_platform_separator` |

### 3.16 — `free_name` race · **Low–Medium**

| | |
|---|---|
| Where | `service.rs` `free_name`: `exists()` then the engine creates the file |
| Behaviour | Two concurrent downloads of the same name can both see "free" and one overwrites the other. |
| Fix | Create the file with `OpenOptions::new().create_new(true)` and hand the engine that exact path (the engine writes `folder/filename`), or retry on collision. |
| Test | `two_concurrent_same_name_downloads_do_not_collide` |
| Status | **RISK** until the runtime test exists; the window is real but narrow. |

### 3.17 — `state.error` is never rendered · **Low**

| | |
|---|---|
| Where | `store.ts:74` sets it; `grep "state.error" app/src/App.tsx` → nothing |
| Behaviour | A failed boot shows an empty window with no explanation. |
| Fix | A boot-error screen with the message and a Retry. |
| Test | `a_failed_boot_shows_the_reason` |

### 3.18 — Tray "Pause all" is an empty arm · **Medium**

| | |
|---|---|
| Where | `tray.rs:27`: `"pause" => {}` |
| Behaviour | The menu item exists and does nothing. |
| Fix | Call `pause_all` on the task registry (needs §3.2 to exist). |
| Test | `tray_pause_all_stops_every_task` |

### 3.19 — No shutdown path · **High**

| | |
|---|---|
| Where | `lib.rs` `builder()` has no `on_window_event` / `RunEvent::Exit` |
| Behaviour | Closing the window drops the registry; threads keep writing into folders nobody watches; `.flowget.json` sidecars may be half-written. |
| Fix | Close handler: cancel all, join with a timeout, then exit. |
| Test | `closing_the_window_leaves_no_thread_running` |

### 3.20 — URL policy is scheme-only · **Medium** (security)

| | |
|---|---|
| Where | `service.rs` `prepare()`: `matches!(scheme, "http" \| "https" \| "ftp")` |
| Behaviour | No private-network refusal, no redirect policy, no size cap, no `file://`. A captured URL can point at `http://127.0.0.1:8080/admin`. |
| Fix | Refuse loopback/link-local/RFC1918 unless the user typed the address; cap redirects; log every refusal. |
| Test | `a_private_address_from_a_capture_is_refused` |

---

## 4. What is genuinely good (and must not be lost)

| Thing | Evidence |
|---|---|
| The engine | 6 851 lines, 65 tests, untouched by B2 |
| The transition guard | validate-then-mutate, named refusals, 12 tests |
| `Store::empty()` | the shipped default is empty; the seed is now a fixture asked for by name |
| `Settings.save_dir` | resolved from the environment, not a literal `C:\Users\you` |
| `safe_name` | path traversal refused, with tests |
| The e2e harness | real socket, real disk, real hash — it just needs to be pointed at the commands |
| The B2 CI step | four `test … ok` lines are grepped, so a green step cannot mean "nothing ran" |

---

## 5. Test strategy for the real path

The single test missing from the repository:

```
React api.ts → invoke("add_download") → store.add_capture → PendingApproval
            → invoke("approve_items") → Queued
            → invoke("start_items")  → gate → service → engine::spawn
            → poller → store row = Completed → emit("core", …) → store.ts state
```

Named `react_to_disk_to_react.rs`, and it must run against a **real** Tauri
command surface. The clean way to get one without a webview is to extract the
command bodies into a `commands` module that takes `&App` (not `State<'_>`) —
which the tests can construct — and keep the `#[tauri::command]` wrappers thin.

Details and the full matrix: `docs/INTEGRATION-TEST-PLAN.md`.

---

## 6. Prioritised repair plan

Dependencies in brackets. Each item is a PR, each PR ships its tests.

### P0 — make the app's own path true

| # | Item | Depends on |
|---|---|---|
| 1 | Command seam: `&App` bodies + thin `#[tauri::command]` wrappers | — |
| 2 | `react_to_disk_to_react` covering Approve → Start → bytes → Completed | 1 |
| 3 | Task registry holding runtime **and** handle; shutdown joins | 1 |
| 4 | Poller + typed events (`download_progress`, `download_completed`, `download_failed`) | 3 |
| 5 | `begin_download` atomic gate + `Authorized` token; `start()` cannot be called without one | 3 |
| 6 | Test server honours both range ends; assert >1 range request | — |
| 7 | Settings: `SettingsPatch` + merge + validation | 1 |

### P1 — the app behaves like a product

| # | Item |
|---|---|
| 8 | `approve` semantics decided and shown in the UI (*needs your call*) |
| 9 | `retry` actually restarts |
| 10 | `reveal_path` really opens; refuses outside the save roots |
| 11 | `add_download` command + Add URL dialog + capture path |
| 12 | `require_approval` consulted at capture |
| 13 | `EngineOptions` from settings; `set_global_limit` |
| 14 | Real free space; real engine status |
| 15 | Boot-error screen |
| 16 | Cross-platform category paths |

### P2 — durability

| # | Item |
|---|---|
| 17 | SQLite + migrations (`docs/database/SCHEMA.md`) |
| 18 | `state.json` migration reader with backup + rollback |
| 19 | Restart recovery: PendingApproval restored **not started** |

### P3 — integrations

| # | Item |
|---|---|
| 20 | Native-messaging listener in the shell (same host name, same extension id) |
| 21 | Watch folder / scheduler / CLI / API through the same gate |
| 22 | Feature parity: HLS, DASH, queues, categories, history |

### P4 — production

| # | Item |
|---|---|
| 23 | Security audit of redirects, SSRF, credentials, archive limits |
| 24 | Windows + Linux packaging, signing decision, updater |
| 25 | Crash recovery, logging, diagnostics screen |

---

## 7. What this audit could not verify

- No runtime on Windows or Linux from here: no `cargo`, no webview. Every
  "CONFIRMED" above is by code or by the CI run named, never by my hand on a
  desktop.
- The extension was read, not exercised.
- The installer was built, not installed.
- Prism was not re-examined for this document.

---

## 8. One open question, answered

You asked what I meant by "Arena does not give me a method". I meant: the
session history sometimes asked for a *result* ("make it professional") and I
answered with a method, and sometimes the reverse. **It was a remark about my own
reports, not about your instructions.** Nothing is blocked on it, and this audit
is the method — a finding, a file, a line, a test, in that order.
