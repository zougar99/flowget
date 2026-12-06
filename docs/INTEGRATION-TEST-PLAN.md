# Integration Test Plan

> Base `299c547`. This plan exists because of one gap: **the repository has no
> test that runs the application's own path.** B2 proved the service; the
> service is not the app.

---

## 1. The path that must be tested

```
React  api.addDownload(url)
  → invoke("add_download")
  → Store::add_capture        → PendingApproval (subject to requireApproval)
  → api.approve(ids)          → invoke("approve_items") → Queued
  → api.start(ids)            → invoke("start_items")
      → begin_download(id)    → Authorized          ← the one gate
      → DownloadService::start(Authorized)
      → engine::spawn
  → poller                    → row = Completed
  → emit("core", event)       → store.ts state → the screen
```

Five hops. Today: hop 1 is untested, hop 2 does not exist, hop 3 works but is
not started, hop 4 works at the service level, hop 5 does not exist.

## 2. The seam that makes it testable

A Tauri command cannot be called in a unit test without a `Webview`. The clean
answer is the pattern the repository already uses for the rules crate: **no
framework types in the body.**

```rust
// commands.rs — thin
#[tauri::command]
pub async fn start_items(app: State<'_, App>, ids: Vec<String>) -> Result<(), String> {
    commands::start(&app, &ids).await
}
```

```rust
// commands/api.rs — the real body, testable
pub async fn start(app: &App, ids: &[String]) -> Result<(), String> { … }
```

The integration test then constructs `App`, calls `commands::start(&app, ids)`,
and asserts on the disk and on what the emitter recorded. The only thing it
does not cover is Tauri's own dispatch — which `desktop-shell` covers by
compiling the real handler table.

## 3. The test file

`app/src-tauri/tests/app_path.rs`, one test per row of §4, plus a shared harness:

```rust
struct Harness { app: App, server: TestServer, dir: TempDir, events: EventLog }
```

| Piece | Why |
|---|---|
| `App::for_test(dir)` | a store rooted in a temp directory, an engine that is on |
| `TestServer` | must honour **both** ends of a range (§5) |
| `EventLog` | records what the poller emitted, in order |
| `TempDir` | removed on drop; asserts nothing is left behind |

## 4. The matrix

| # | Test | Asserts |
|---|---|---|
| 1 | `an_added_url_lands_in_pending_approval` | capture → PendingApproval, no bytes |
| 2 | `approve_then_start_writes_the_file` | approve → start → bytes equal → Completed |
| 3 | `an_unapproved_row_cannot_be_started` | `start` on a pending row → refusal naming the rule, **no file** |
| 4 | `a_rejected_row_never_reaches_the_engine` | reject → start refused, no file |
| 5 | `progress_events_arrive_in_order` | ≥3 `download_progress`, monotonic bytes, then one terminal |
| 6 | `pause_stops_the_bytes` | pause mid-download → size frozen for 500 ms → row `Paused` |
| 7 | `resume_continues_from_the_parts` | pause → resume → final bytes correct, **and** the range requests after resume start where they stopped |
| 8 | `cancel_stops_and_leaves_no_part_files` | cancel → no `.flowget-part*` |
| 9 | `retry_after_a_failure_downloads` | point at a 404, wait for Failed, fix the server, retry → file |
| 10 | `an_existing_file_is_not_overwritten` | already covered at service level, repeated through commands |
| 11 | `an_invalid_destination_is_refused` | a directory that cannot be created → refusal **before** the transition (M1) |
| 12 | `the_settings_survive_into_the_engine_request` | `maxConnections` from settings → the `EngineOptions` passed to spawn |
| 13 | `a_private_address_is_refused_for_a_capture` | `http://127.0.0.1` from a browser source → refused |
| 14 | `a_duplicate_capture_is_one_row` | same URL + source twice in a second → one row |
| 15 | `shutdown_joins_every_thread` | two downloads, shutdown → both threads gone, no part files |

## 5. The test server must be honest

B2's server ignores the end of a Range (§2 of the full audit). Before any test
in §4 is trusted, the server must:

1. parse `bytes=start-end` and return exactly `body[start..=end]`
2. set `Content-Range: bytes {start}-{end}/{total}`
3. answer `416` for a start past the end, with `Content-Range: bytes */{total}`
4. count requests by range, so a test can assert **>1** for a segmented download
5. support a "slow" mode (a `Range` response written in chunks with a delay) so
   pause/resume has something to pause

Item 4 is what turns "the file is correct" into "the file was fetched in
segments".

## 6. What must **not** be used as a substitute

| Not acceptable | Why |
|---|---|
| `DemoBackend` tests | they assert a simulation; H3 shows one hid a real failure |
| service-level tests alone | that is exactly B2's limit |
| "the UI test passed" | the UI tests run against the demo |

## 7. CI

The `desktop-shell` job already runs `tests/` and greps for the test names (the
negative control). This plan adds:

- the new test names to that grep list, so a silently skipped test is red
- a Windows and a Linux pass (the range handling is the same, the paths are not)
- a duration budget: the whole file under 90 s, or the slow server is broken

## 8. Exit criteria

The plan is done when:

1. every row of §4 has a passing test on Windows **and** Linux,
2. the test server refuses to over-deliver a range,
3. at least one test asserts a range count above 1,
4. `DemoBackend` is reachable only through an explicit setting,
5. a failing test fails the job (proved by deliberately breaking one).
