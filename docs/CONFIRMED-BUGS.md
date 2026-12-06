# Confirmed Bugs

> Base `299c547`. Every row was read from the tree at the line given.
> **CONFIRMED-BY-CODE** = visible in the source. **CONFIRMED-BY-TEST** = a test
> proves it. **CONFIRMED-BY-RUNTIME** = observed on a run. **RISK** = plausible,
> needs a runtime test before it is called a bug.
>
> Nothing here is an untested assumption presented as a bug: the RISK section is
> separate on purpose.

---

## Critical

### C1 — No progress reaches the UI
- **File** `app/src-tauri/src/lib.rs` (no `emit`), `app/src/lib/api.ts:34`
- **Code** `grep -rn "emit(" app/src-tauri/src/` → 0 hits
- **Reproduce** Start a download in the desktop build; the row stays `Starting`
- **Expected** progress events, then a terminal event
- **Actual** zero events; a finished file still reads `Starting`
- **Fix** a poller + typed events
- **Test** `progress_events_arrive_and_the_row_finishes`
- **Class** CONFIRMED-BY-CODE

### C2 — The `JoinHandle` is discarded
- **File** `app/src-tauri/src/commands.rs:62`, `:103`
- **Code** `Ok((runtime, _handle)) => app.track(id, runtime)`
- **Reproduce** Start a download, close the window
- **Expected** the registry can join the thread
- **Actual** nothing holds the handle; shutdown cannot wait
- **Fix** `Task { runtime, handle }`
- **Test** `closing_the_window_stops_and_joins_every_task`
- **Class** CONFIRMED-BY-CODE

## High

### H1 — The gate is handed a constant
- **File** `commands.rs:59`, `:100` · `prepare`/`start` in `service.rs`
- **Code** `DownloadService::authorize(Status::Queued)?` — a literal
- **Reproduce** any call; the gate cannot refuse because it is always told `Queued`
- **Fix** `begin_download(id)` returns an `Authorized` token; `start()` requires it
- **Test** `a_pending_row_cannot_reach_the_engine_even_with_a_direct_call`
- **Class** CONFIRMED-BY-CODE

### H2 — The service does not enforce the gate itself
- **File** `service.rs`, `start()`
- **Code** `Ok(spawn(task, EngineOptions::default()))` with no check
- **Fix** the token from H1 is the only way in
- **Test** `the_service_cannot_be_started_without_a_token`
- **Class** CONFIRMED-BY-CODE

### H3 — A partial settings patch cannot deserialize
- **File** `views/Settings.tsx:67` → `api.ts:52` → `commands.rs:149`
- **Code** the UI sends `Partial<Settings>`; the command takes `Settings`; `store.rs` assigns the whole struct
- **Reproduce** desktop → Settings → change the accent → the toast shows a serde error
- **Why the tests missed it** `DemoBackend` merges a partial; only the Rust path fails
- **Fix** `SettingsPatch` + merge + validation
- **Tests** one per setting; `a_partial_patch_keeps_the_other_fields`
- **Class** CONFIRMED-BY-CODE

### H4 — `retry` does not retry
- **File** `commands.rs:123`
- **Code** `app.store.transition(&ids, Status::Queued)`
- **Reproduce** a failed row → Retry → stays Queued, nothing downloads
- **Fix** clear the sidecar, take the start path
- **Test** `retry_after_a_failure_downloads_the_file`
- **Class** CONFIRMED-BY-CODE

### H5 — `approve` does not start
- **File** `commands.rs:128`
- **Code** transition to `Queued`, then stop
- **Reproduce** approve a pending row → it is Queued, not downloading
- **Note** this may be a **design choice**; the defect is that the UI does not say so
- **Fix** your call (approve-and-start, or say "queued — start it")
- **Test** `approve_starts_or_says_it_queued`
- **Class** CONFIRMED-BY-CODE · needs a product decision

### H6 — `reveal_path` is a fake success
- **File** `commands.rs:154`
- **Code** `let _ = path; Ok(())`
- **Reproduce** Open Folder does nothing, reports success
- **Fix** the opener plugin + propagation, restricted to the save roots
- **Test** `reveal_refuses_a_path_outside_the_saves`
- **Class** CONFIRMED-BY-CODE

### H7 — No Add URL / capture command
- **File** `commands.rs` (12 commands, none adds), `App.tsx:119`
- **Code** a toast: *"Add URL is the next dialog (phase 5)."*
- **Fix** `add_download` → `add_capture` → `PendingApproval`
- **Test** `an_added_url_lands_in_pending_approval`
- **Class** CONFIRMED-BY-CODE

### H8 — `require_approval` is inert
- **File** `app/rules/src/model.rs`, `store.rs`
- **Code** `grep -rn require_approval` → only the struct field, the default, and a test; `Source::initial_status()` decides alone
- **Fix** consult the setting at capture; keep `true` as the default
- **Test** `turning_approval_off_is_honoured_and_recorded`
- **Class** CONFIRMED-BY-CODE · **security**

### H9 — The store is in memory
- **File** `store.rs:18`
- **Code** `Mutex::new(Inner { downloads: Vec::new(), … })`
- **Fix** SQLite + migration
- **Test** `statuses_survive_a_restart`
- **Class** CONFIRMED-BY-CODE

### H10 — No shutdown path
- **File** `lib.rs` `builder()`
- **Code** no `on_window_event`, no `RunEvent::Exit`
- **Fix** cancel all, join with a timeout
- **Test** `closing_the_window_leaves_no_thread_running`
- **Class** CONFIRMED-BY-CODE

## Medium

| # | Bug | File | Class |
|---|---|---|---|
| M1 | Partial failure in `start_items`: rows 1–2 run, row 3 stays `Starting` | `commands.rs:51-66` | CODE |
| M2 | `free_disk` is the constant 118 GB | `store.rs:159` | CODE |
| M3 | `engine.running` is the literal `true` | `store.rs:62` | CODE |
| M4 | `EngineOptions::default()` ignores settings; `set_global_limit` never called | `service.rs` | CODE |
| M5 | Category folders use `\\` on every platform | `store.rs` `seed_categories` | CODE |
| M6 | Tray "Pause all" is `{}` | `tray.rs:27` | CODE |
| M7 | URL policy is scheme-only: no SSRF/loopback/redirect rule | `service.rs` `prepare` | CODE · security |
| M8 | The test server ignores the end of a Range | `download_e2e.rs` `serve` | CODE · **test validity** |

## Low

| # | Bug | File | Class |
|---|---|---|---|
| L1 | `state.error` is stored and never rendered | `store.ts:74` | CODE |
| L2 | `free_name` has a TOCTOU window | `service.rs` | **RISK** |
| L3 | Windows reserved names (`CON`, `NUL`, `PRN`…) not refused | `service.rs` `safe_name` | CODE |
| L4 | `Outcome::from_progress` checks existence, not size/hash | `service.rs` | CODE |

## RISK — needs a runtime test before it is called a bug

| # | Risk | What would prove it |
|---|---|---|
| R1 | Two concurrent downloads of the same name can collide | fire 50 same-name downloads at one folder |
| R2 | A very large download exhausts the disk mid-write | a download sized to fill a small tmpfs |
| R3 | Pause during the final join loses the part files | pause within ~50 ms of completion, then resume |
| R4 | The extension's duplicate-capture guard is time-based | replay the same capture 10× in a second |
| R5 | WebView2 missing on a stripped Windows build | install on a fresh image with no Edge |
