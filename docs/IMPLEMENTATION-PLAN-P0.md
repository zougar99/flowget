# Implementation Plan — from the deep audit to a usable build

> Derived from `docs/DEEP-AUDIT-2026.md` at `d74ffb2`.
> **No code is written until this plan is approved.**

---

## The dependency graph

```
                        ┌─────────────────────────┐
                        │ 0. test seam            │  commands take &App
                        │    (S, 1 file)          │
                        └────────────┬────────────┘
             ┌───────────────────────┼───────────────────────┐
             ▼                       ▼                       ▼
   ┌──────────────────┐   ┌──────────────────┐   ┌──────────────────┐
   │ 1. app_path test │   │ 2. registry +    │   │ 3. honest test   │
   │    (M)           │   │    handles (M)   │   │    server (S)    │
   └────────┬─────────┘   └────────┬─────────┘   └────────┬─────────┘
            │                      ▼                      │
            │            ┌──────────────────┐             │
            │            │ 4. poller +      │             │
            │            │    events (M)    │             │
            │            └────────┬─────────┘             │
            │                      ▼                      │
            │            ┌──────────────────┐             │
            └───────────►│ 5. Authorized    │◄────────────┘
                         │    token (S)     │
                         └────────┬─────────┘
                    ┌─────────────┼─────────────┐
                    ▼             ▼             ▼
          ┌──────────────┐ ┌────────────┐ ┌──────────────┐
          │ 6. settings  │ │ 7. add +   │ │ 8. retry /   │
          │    patch (S) │ │ capture (M)│ │ reveal (S)   │
          └──────┬───────┘ └─────┬──────┘ └──────────────┘
                 │               ▼
                 │        ┌──────────────┐
                 │        │ 9. require_  │
                 │        │  approval(S) │
                 │        └──────┬───────┘
                 ▼               ▼
          ┌──────────────────────────────┐
          │ 10. SQLite + migration (L)   │
          └──────────────┬───────────────┘
                         ▼
          ┌──────────────────────────────┐
          │ 11. restart recovery (M)     │
          └──────────────┬───────────────┘
                         ▼
          ┌──────────────────────────────┐
          │ 12. native listener (M)      │
          └──────────────────────────────┘
```

**Read it as:** nothing can be proven until 0, nothing can be trusted until 1,
nothing can be seen until 4, nothing can be safe until 5, nothing survives a
restart until 10.

---

## Step 0 — the test seam (small)

**Why first:** every claim after this one is unprovable without it. A
`#[tauri::command]` needs a `Webview` to run, so today no test can call one.

**Change**
```rust
// commands.rs — thin
#[tauri::command]
pub async fn start_items(app: State<'_, App>, ids: Vec<String>) -> Result<(), String> {
    commands_api::start(&app, &ids).await
}
```
`commands_api` takes `&App`. The `State` wrapper is three lines.

**Acceptance:** `commands_api::start(&app, ids)` is callable from an integration
test with no webview; the handler table still compiles.
**Test:** `the_command_table_is_unchanged` (count the registered handlers).

## Step 1 — `app_path.rs` (medium)

The test the whole ranking hangs on.

**Change:** a `Harness { app, server, dir, events }` and five tests:
1. add → PendingApproval, no bytes
2. approve → start → bytes equal → Completed
3. start on a pending row → refusal naming the rule, **no file**
4. reject → start refused, no file
5. progress events arrive in order, then a terminal one

**Acceptance:** all five green on Windows **and** Linux.
**Fails today:** yes, at (1) — there is no `add` command.

## Step 2 — registry with handles (medium)

**Change:** `Task { runtime: Arc<TaskRuntime>, handle: JoinHandle<()> }`;
`App::shutdown()` cancels all and joins with a 5 s timeout; `lib.rs` calls it
from `RunEvent::Exit` and `on_window_event(CloseRequested)`.

**Acceptance:** a window close leaves no live thread; no `.flowget-part` files.
**Test:** `closing_the_window_stops_and_joins_every_task`.

## Step 3 — honest test server (small)

**Change:** parse `bytes=start-end`; return exactly `[start..=end]`; set
`Content-Range: bytes {start}-{end}/{total}`; `416` past the end with
`bytes */{total}`; count requests by range; a `slow` mode for pause tests.

**Acceptance:** an over-delivering server is impossible; a test asserts the
range count is `> 1` for a 64 KiB segmented download.
**Test:** `segmented_download_issues_more_than_one_range`.

## Step 4 — poller and events (medium)

**Change:** a Tokio task every 250 ms: for each tracked task, read
`runtime.snapshot()`, write the row, emit
`core: {kind:"download_progress", id, downloaded, total, speed, status}`; on a
terminal status emit once and forget the task.

**Acceptance:** row status goes `Starting → Downloading → Completed` **without
a manual refresh**; the UI shows a real speed; a failed download shows the
engine's message.
**Tests:** `progress_events_arrive_in_order`, `a_terminal_event_is_emitted_once`.

## Step 5 — `Authorized` token (small, **security**)

**Change**
```rust
pub struct Authorized(Download);              // private field
impl Store   { pub fn begin_download(&self, id: &str) -> Result<Authorized, String> }
impl DownloadService { pub fn start(&self, ok: Authorized) -> Result<Task, String> }
```
`begin_download` reads the **real** row inside one lock, applies
`Status::can_move_to(Starting)`, and returns the token. `start()` without a
token stops compiling.

**Acceptance:** the two tests in §5 of the deep audit pass; `commands.rs` no
longer mentions `Status::Queued` as an argument to a gate.
**Tests:** `a_pending_row_cannot_reach_the_engine_even_with_a_direct_call`,
`the_service_cannot_be_started_without_a_token`.

## Step 6 — settings patch (small)

**Change:** `SettingsPatch` (all fields `Option<T>`), merge under the lock,
validate (`max_connections 1..=32`, `global_speed_limit` bounds), return the
whole merged struct.

**Acceptance:** changing the accent in the desktop build succeeds and keeps
every other field; the engine receives the new `maxConnections`.
**Tests:** one per setting + `a_partial_patch_keeps_the_other_fields` +
`the_settings_reach_the_engine_request`.

## Step 7 — add, capture, require_approval (medium)

**Change:** `add_download(url, dir?, name?)` → `add_capture`; the source policy
*and* `settings.require_approval` decide the first status; the Add URL dialog in
the UI; the URL policy (scheme + private-address refusal for captures).

**Acceptance:** a typed URL lands in PendingApproval by default; turning
approval off is recorded; a loopback capture is refused.
**Tests:** `an_added_url_lands_in_pending_approval`,
`a_private_address_is_refused_for_a_capture`,
`turning_approval_off_is_honoured_and_recorded`.

## Step 8 — retry, reveal, engine options, real stats (small)

**Change:** `retry` clears the sidecar and starts; `reveal_path` opens the
parent with the opener plugin and refuses a path outside the save roots;
`EngineOptions` built from settings and `set_global_limit` on change; free
space from the platform; `engine.running` from the registry.

**Acceptance:** each has its named test; no constant remains in `bootstrap`.

## Step 9 — SQLite (large)

**Change:** schema v1 (`downloads`, `approvals`, `categories`, `settings`,
`history`), versioned migrations, `Store::open(path)`, a repository layer.
`Store::empty()` opens a file instead of a `Vec`.

**Acceptance:** `statuses_survive_a_restart`; a second open finds the same rows.
**Test:** `a_restart_keeps_every_row`.

## Step 10 — `state.json` migration (medium)

**Change:** the reader from `docs/audit/MIGRATION-PLAN.md`: one transaction,
`.migrated` marker, never touch the original, row-count and status-histogram
assertions.

**Acceptance:** a real 0.7.2 `state.json` fixture migrates with identical
counts; a corrupt file rolls back and the app starts read-only with a banner.

## Step 11 — restart recovery (medium)

**Change:** on start, restore rows; `PendingApproval` stays **not started**;
`Downloading` rows become `Paused` with valid resume metadata; the engine's
sidecars are validated.

**Acceptance:** `a_pending_row_is_not_started_after_a_restart`,
`an_interrupted_download_resumes`.

## Step 12 — native-messaging listener (medium)

**Change:** the same host name and extension id, a listener that funnels into
`add_capture` → PendingApproval, the duplicate guard promoted from time-based
to `(url, source)` idempotency.

**Acceptance:** an extension capture arrives as a pending row; a replay of the
same capture makes one row; the browser keeps its own download when the app
declines.

---

## What is deliberately last

- Prism (not now; see `docs/audit/IMPLEMENTATION-PLAN.md` §Prism)
- feature parity screens (queues, scheduler, categories, history)
- HLS/DASH UI, torrent, video downloads
- signing and the updater

## Decisions needed from you

| # | Decision | Blocks |
|---|---|---|
| D1 | Does `approve` also start the download, or leave it Queued with the UI saying so? | Step 7's UI |
| D2 | The extension asking for `cookies` + `<all_urls>`: narrow it (per-site grant) or justify it? | Step 12 |
| D3 | Signing: buy a certificate, or ship unsigned with the SmartScreen note? | release |

## Exit criterion for the whole plan

> `React → Tauri → command → store → Approval Gate → engine → disk → event → React`
> is a **passing test**, in both directions, on Windows and Linux, and every one
> of the five claims you listed is backed by a named test rather than a report.
