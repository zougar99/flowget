# PR #29 — Independent Review

> **No production code was modified to produce this document.**
> Reviewed commit: `aa961e3` (merge of PR #29). Base: `303cd03`.
> Method: read the diff, traced every call site with `grep`. No `cargo` in this
> sandbox, so nothing here claims to have re-run a test.
>
> **Decision at the end. Short version: NO-GO for Step 2 as written; GO with two
> corrections.**

---

## 1. The complete diff

```
 .github/workflows/ci.yml          | 131 +++++++++++--
 app/rules/src/model.rs            |  17 +-
 app/rules/src/store.rs            |  79 +++++++-
 app/src-tauri/src/commands.rs     | 148 +++++---------
 app/src-tauri/src/commands_api.rs | 222 ++++++++++++++++++++++
 app/src-tauri/src/lib.rs          | 163 +++++++++++++++-
 app/src-tauri/src/service.rs      |   9 +-
 app/src-tauri/tests/app_path.rs   | 391 ++++++++++++++++++++++++++++++
 8 files, 1020 insertions, 140 deletions
```

| File | Purpose | In scope? |
|---|---|---|
| `commands_api.rs` (new) | the seam: command bodies taking `&App` | **yes** (Step 0) |
| `commands.rs` | 13 wrappers (`grep -c "pub fn\|pub async fn"` = 13; the 14th `#[tauri::command]` grep hit is in the module doc comment) | **yes** (Step 0) |
| `app_path.rs` (new) | 8 tests | **yes** (Step 1) |
| `lib.rs` | `Task{runtime,handle}`, `for_test`, `shutdown`, `reconcile_once`, `CloseRequested` | **partly** — §2 |
| `service.rs` | wait loop reads its own condition | **yes** (warning fix) |
| `store.rs` | `reconcile()`, `with_save_dir()`, platform category paths, float→u64 | **partly** — §2 |
| `model.rs` | the `HOME` test | **yes** (test fix) |
| `ci.yml` | diagnostics, artifact, `--all-targets` | **yes**, and it is why the PR took ten pushes |

**Nothing was deleted.** No file removed, no public API removed.

### Scope creep, named

The plan said Step 0 is "three lines". The PR also adds:

| Addition | Belongs to | Why it is here |
|---|---|---|
| `Task.handle: JoinHandle` + `App::shutdown` | **Step 2** | needed by `shutdown_leaves_no_live_task` |
| `reconcile_once()` | **Step 4** | needed to prove bytes → `Completed` |
| `CloseRequested` handler | **Step 2** | calls the shutdown above |
| `Store::reconcile()` | **Step 4** | the writer `reconcile_once` uses |
| `add_download` command | **Step 7** | needed by `an_added_url_lands_in_pending_approval` |

**This is the contradiction the review named, and it is real.** The accurate
description is: *"Step 0 + the minimum of Steps 2, 4 and 7 needed to make Step 1
provable"*. The commit message said something close; the PR title did not.

It is defensible — a test cannot be written against code that does not exist —
but it means **Steps 2, 4 and 7 are now partly done and must be completed, not
started**. That changes the shape of the next PR.

---

## 2. What the tests actually call

**Confirmed: `commands_api` directly. Not Tauri IPC. Not React.**

```
$ grep -n "invoke\|tauri::test\|mock_builder\|WebviewWindow" app/src-tauri/tests/app_path.rs
  (no output)

$ grep -n "commands_api::" app/src-tauri/tests/app_path.rs
  278: commands_api::start(&app, &[row.id.clone()]).expect("start");
  301: let refusal = commands_api::start(&app, &[row.id.clone()]).unwrap_err();
  316: commands_api::reject(&app, &[row.id.clone()]).expect("reject");
  337: commands_api::approve(&app, &[row.id.clone()]).expect("approve");
  ...
```

| Level | Tested? | By what |
|---|---|---|
| `commands_api` functions | **yes** | the 8 tests |
| `#[tauri::command]` wrappers | **compiled only** | `cargo check --all-targets` |
| Tauri IPC dispatch (`invoke`) | **no** | nothing |
| React → `api.ts` → `invoke` | **no** | nothing |
| A real window | **no** | nothing |

The PR title's "12/12 on the real path" is accurate **for the command layer** and
not for the desktop application. The missing level is the one the review named:
*React UI → Tauri → …*.

**To close it**, one of two things must exist, and neither is in this PR:

1. a `tauri::test::mock_builder()` harness registering the real handler table and
   calling `invoke` — small, CI-friendly, and what the next PR should add;
2. a webdriver session (`tauri-driver` + WebDriver) driving the built app.

---

## 3. Lifecycle and shutdown

### 3.1 `reconcile_once` has **zero production callers** — Critical

```
$ grep -rn "reconcile_once" app/src-tauri/src/
  app/src-tauri/src/lib.rs:108:    pub fn reconcile_once(&self) -> Vec<String> {
```

Defined and never called by the application. **In the shipped build a download
starts, writes its file, and the row stays `Starting` forever.** The test drives
the reconciler by hand in `wait_for_status`.

The doc comment says *"Step 4 wraps it in a 250 ms timer"* — true, and it means
the 8 tests prove the **arithmetic** of the reconciler, not that the app
reconciles.

### 3.2 The handle is held, but `forget()` drops it unjoined — Medium

`Task { runtime, handle: Some(handle) }` is real (`lib.rs:35`). But
`App::forget()` (`lib.rs:87`) removes the entry, which drops the `JoinHandle`,
which **detaches** the thread. `reconcile_once` calls `forget` on every terminal
state (`lib.rs:156`, `:166`).

Today the thread has already returned when the status is terminal, so nothing
leaks. But the invariant is not expressed: a future edit that `forget`s a
*running* task leaves a detached writer with no warning.

### 3.3 `shutdown` is correct — verified by reading

`lib.rs:176-197` drains the map, calls `request_cancel` on every runtime, then
waits to a deadline and joins. No lock is held across the wait. **Good.**

A **paused** task's thread has already returned — the engine turns pause into
`Err` (`engine.rs:1804`) — so the join is immediate. Correct, and it means
`Paused` rows are not resumed on restart, which is Step 11's business.

### 3.4 "Tasks that outlive the application" — not tested

`CloseRequested` triggers shutdown and shutdown joins: verified by reading, not
by test. `shutdown_leaves_no_live_task` starts **one** download and calls
`shutdown` directly. **Missing:** `three_downloads_close_and_join`.

---

## 4. The approval gate — traced, not assumed

Every call site, from `grep`:

| Call | File:line | Note |
|---|---|---|
| `service.start()` | `commands_api.rs:61` (`start`) | preceded by `authorize` |
| `service.start()` | `commands_api.rs:93` (`resume`) | preceded by `authorize` |
| `authorize()` | `commands_api.rs:59`, `:91` | **called with the literal `Status::Queued`** |
| `authorize()` | `service.rs:167` | `download_blocking_unapproved` (test seam, no production caller) |
| `engine::spawn` | `service.rs:183`, `:206` | **neither checks anything** |

### G1 — the gate is decorative (still)

```rust
// commands_api.rs:59
DownloadService::authorize(flowget_domain::model::Status::Queued)?;
```

Handed a constant. It cannot refuse. The real check is
`store.transition(ids, Starting)` above it, which **is** real and tested — but
the second gate the audit asked for is still not a gate.

### G2 — the service enforces nothing

```rust
pub fn start(&self, url, dir, name) -> Result<(Arc<TaskRuntime>, JoinHandle), String> {
    let task = self.prepare(url, dir, name)?;
    Ok(spawn(task, EngineOptions::default()))
}
```

Any future caller — the tray, the scheduler, the native host when Step 12 lands,
a function somebody adds — reaches the engine with no check. Today two callers
exist and both check first. **That is a convention, not an invariant.**

### G3 — what *is* enforced, and it is good

`Store::transition` refuses `PendingApproval → Starting` by name, and
`Store::reconcile` refuses to move a row **out of** `PendingApproval`. Both
tested. The four-layer claim in the PR body is accurate for the store and
**inaccurate for the service layer**.

**Verdict:** the promise holds today because the store holds it. Step 5
(`Authorized`) is not optional — it is what makes it an invariant.

---

## 5. The 12/12 claim, verified

| Claim | Evidence |
|---|---|
| 12 tests | **CI run `47731252139`**, job `desktop-shell`, step *The download reaches the disk (B2)* |
| names | 8 in `app_path.rs`, 4 in `download_e2e.rs`; every `test … ok` line was posted to PR #29 by the workflow itself |
| jobs | 7/7: `app`, `backend`, `clippy`, `desktop`, `desktop-shell`, `extension`, `style` |

I cannot re-run them here (`cargo` is not installed) and will not claim I did.
The posted lines are the workflow's own output, which is the only evidence I can
verify without a compiler.

### What the 12 do **not** prove

| Not proven | Why |
|---|---|
| Tauri IPC dispatch | the tests call `commands_api`, not `invoke` |
| The React UI sends the right names/args | no UI test against Rust |
| `reconcile_once` runs in the app | **zero production callers** |
| The window shows progress | no emit, no listener |
| Settings work in the desktop build | **H3 still open** (§6) |
| A restart keeps anything | in-memory store |
| Pause stops a real transfer | no pause test in `app_path.rs` |
| Resume continues | same |
| Cancel leaves no part files | same |
| A browser capture arrives | no native listener |

**A pass in this PR means the command layer reaches the disk. That is a real and
previously missing proof. It is not the whole application.**

---

## 6. Open defects, re-checked at this commit

| # | Finding | File:line | State |
|---|---|---|---|
| H3 | Settings: UI sends `Partial<Settings>`, command takes `Settings` | `api.ts:52` → `commands_api.rs:144` | **open** — `grep SettingsPatch` → nothing |
| H4 | `retry` only sets `Queued` | `commands_api.rs:112` | **open** |
| H6 | `reveal_path` returns `Ok(())`, opens nothing | `commands_api.rs:149` | **open** |
| H7b | `add_download` exists in Rust; **the UI does not call it** | `App.tsx:119` still toasts | **open** |
| M2 | `free_disk` constant | `store.rs:218` | **open** |
| M3 | `engine.running` literal `true` | `store.rs:79` | **open** |
| M4 | `EngineOptions::default()` ignores settings | `service.rs:183` | **open** |
| M7 | URL policy is scheme-only | `service.rs` `prepare` | **open** |
| E1 | zip bomb: no extraction limits | `engine.rs` `extract_archive` | **open** |
| H8 | `require_approval` never read | `rules` | **open** |
| H9 | in-memory store | `store.rs:18` | **open** |

**Nothing regressed, and none of these was in Step 0/1 scope** — but a reader of
"12/12" could reasonably think some were closed, which is why this table exists.

---

## 7. New findings introduced by this PR

### N1 — `add_download` parses URLs a second time — Medium

`commands_api.rs:170-190` duplicates the scheme check `service.rs::prepare`
already does, with a different message and a different set (`http|https` here,
`http|https|ftp` there). A URL accepted by the command can be refused by the
service and the reverse.

**Fix:** one `check_url(url, source)` in the domain crate, called by both.

### N2 — the filename comes from the URL path, not the response — Medium

`url.rsplit('/').next()` yields `file.zip?token=…` with the query attached, and
`download` for any URL ending in `/`. `safe_name` cleans separators, not the
query.

**Fix:** strip the query, and ask the engine (`probe`) for the real name before
creating the row.

### N3 — the test server accepts a malformed `Range` — Low

`parse_range` (`app_path.rs:167`) returns `None` and `serve` then answers
**200 with the whole body**. It should be `416`, and a test server should be
strict because it is the fixture later tests will trust.

### N4 — the CI diagnostic took four iterations — Low, process

Sixty of the 131 workflow lines are four attempts at making a failing build
readable. The final one works and the lessons are in its comments. Worth keeping,
worth not repeating.

---

## 8. Missing tests, in the order they matter

| # | Test | Blocks |
|---|---|---|
| 1 | `tauri_ipc_start_writes_a_file` — `mock_builder`, real handlers, `invoke` | proves dispatch |
| 2 | `a_download_completes_without_the_test_calling_reconcile` | proves the app, not the harness |
| 3 | `pause_stops_the_bytes` / `resume_continues_from_the_parts` / `cancel_leaves_no_part_files` | pause/resume/cancel |
| 4 | `three_downloads_close_and_join` | lifecycle under load |
| 5 | `a_partial_patch_keeps_the_other_fields` | H3 |
| 6 | `the_service_cannot_be_started_without_a_token` | Step 5 |
| 7 | `a_capture_from_the_extension_lands_pending` | Step 12 |
| 8 | `statuses_survive_a_restart` | Step 9 |

---

## 9. GO / NO-GO for Step 2

**NO-GO as written. GO with two corrections.**

The plan's Step 2 is "registry with handles". **That is already done** — `Task`,
`track`, `shutdown`, `CloseRequested` exist and were exercised. Starting Step 2
as if it were new would build a second registry beside the first.

### Correction 1 — Step 2 becomes the ticker

```
Step 2 (revised): the reconciler runs in the application
  - a Tauri task calling reconcile_once every 250 ms
  - started in setup(), stopped on shutdown
  - readiness asserted by a test, not by the test loop
```

Exit test: `a_download_completes_without_the_test_calling_reconcile`.
It fails today. It is the smallest possible proof that the **app** moves a row.

### Correction 2 — the IPC test comes before any new feature

`tauri::test::mock_builder()` registers `generate_handler!`, and `invoke` can be
called against it. That closes the gap between "the command body works" and "the
command is wired".

Exit test: `tauri_ipc_start_writes_a_file`.

### Then, in this order

1. Step 5 (`Authorized` token) — small, and it closes G1/G2 for good
2. Step 6 (settings patch) — H3 is the first defect a user hits
3. Step 7 (Add URL wired to the command) — the app has no way in
4. Steps 3, 4, 8 (events, retry/reveal, honest test server)
5. Steps 9–11 (SQLite, migration, recovery)
6. Security: SSRF + zip-bomb with their tests, **before** any release

---

## 10. Process: what changes in future reports

The review asked why reports are hard to verify independently. Two changes,
adopted here and afterwards:

1. **Every claim carries its `grep` or its run id.** This document does; PR #29's
   body did it for the tests and not for the diff.
2. **A step is done when its exit test would fail before it** — not when the code
   exists. Step 0+1's exit test passed, which is why this review can say what it
   says without guessing.

---

## 11. Confirmation pass — every line number re-read after writing

The file references above were written from the diff and then checked one by one
against the tree. Corrections that were applied: `lib.rs:33→35` (`Task.handle`),
`lib.rs:86→87` (`forget`), `lib.rs:172-199→176-197` (`shutdown`),
`lib.rs:155→156` (`forget` in `reconcile_once`), `store.rs:159→218`
(`free_disk`), `store.rs:62→79` (`engine.running`), `app_path.rs:150→167`
(`parse_range`), `commands_api.rs:120→112` (`retry`).

Checked and left as written:

| Reference | Verified |
|---|---|
| `commands_api.rs:38` `pub fn start` | yes |
| `commands_api.rs:59,91` `authorize(...Queued)` | yes |
| `commands_api.rs:61,93` `service.start` | yes |
| `commands_api.rs:112` `retry` (two lines) | yes |
| `commands_api.rs:122` `approve` → `Queued` then `start` | yes |
| `commands_api.rs:144` `update_settings(Settings)` | yes |
| `commands_api.rs:149` `reveal_path` → `Ok(())` | yes |
| `commands_api.rs:161-180` `add_download` own scheme check | yes |
| `service.rs:176-184` `start` with no check | yes |
| `service.rs:193-195` scheme `http|https|ftp` | yes |
| `service.rs:161-174` `download_blocking_unapproved` (only caller of `authorize` in the service) | yes |
| `lib.rs:108` `reconcile_once` — **the only occurrence in `src/`** | yes |
| `lib.rs:35` `handle: Option<JoinHandle<()>>` | yes |
| `lib.rs:87` `forget` removes without joining | yes |
| `lib.rs:156,166` `forget` on terminal | yes |
| `lib.rs:176-197` `shutdown` drains, cancels, deadline-joins | yes |
| `store.rs:218` `free_disk: 118 * 1024 * MB` | yes |
| `store.rs:79` `running: true` | yes |
| `engine.rs:1804` pause → `Err` | yes |
| `app_path.rs:24` `use flowget_desktop::commands_api::{self, add_download}` | yes |
| `app_path.rs:278,301,316,320,337,356,372,386` the eight call sites | yes |
| `app_path.rs:167` `parse_range` | yes |
| `App.tsx:119` Add URL → toast | yes |
| `api.ts:52` `Partial<Settings>` | yes |

**Same method the review was asked for: no claim without its line.**
