# FlowGet — Master Implementation Roadmap

> Written after the full audit at `aa961e3` (`docs/audit/FLOWGET-FULL-AUDIT.md`)
> and the independent review of PR #29 (`docs/review/PR-29-REVIEW.md`).
> **No production code was modified to produce this roadmap.**
>
> This document maps the brief's 15 prompts onto a dependency order that the
> code can actually support. It says what is blocked, what blocks it, and what
> "done" means at each step.

---

## 0. The one rule

> **A phase starts only when the phase before it has an exit test that fails on
> the parent commit and passes on its own.**

Everything below is ordered by that, not by ambition.

---

## 1. Where the project actually is

| Level | State |
|---|---|
| L1 — code compiles | **green** (7 CI jobs) |
| L2 — integration tests pass | **green for the command layer** (12/12) |
| L3 — the desktop app works | **no** — no ticker, no events, no Add URL |

The engine is ready. The rules are ready. **The join is missing.** That is the
whole of P0.

---

## 2. The phases, in order

```
P0 ─┬─ A. ticker                     (Prompt 01, part 1)
    ├─ B. events                     (Prompt 01, part 2 + Prompt 04's data)
    ├─ C. AuthorizedToken            (Prompt 01, part 3 + Prompt 09 §1)
    ├─ D. settings + Add URL         (Prompt 02 §3 + H3)
    └─ E. IPC harness                (Prompt 02 §5)

P1 ─┬─ F. pause / resume / cancel e2e (Prompt 01 §8)
    ├─ G. URL policy + SSRF          (Prompt 09 §2)
    ├─ H. extraction limits          (Prompt 09 §4)
    ├─ I. single instance            (Prompt 12 platform)
    └─ J. extension permissions      (Prompt 05 §8 + D2)

P2 ─┬─ K. SQLite + recovery          (Prompt 11)
    ├─ L. queue + scheduler          (Prompt 06)
    └─ M. real statistics            (Prompt 11 §stats)

P3 ─┬─ N. Browser Center + native host (Prompt 05)
    ├─ O. engine advanced features     (Prompt 03)
    └─ P. premium UI shell             (Prompt 04)

P4 ─┬─ Q. video center (yt-dlp/ffmpeg) (Prompt 07)
    └─ R. torrent center                (Prompt 08)

P5 ─┬─ S. CLI + MCP + AI               (Prompt 10)
    └─ T. plugins                       (Prompt 12)

P6 ─── U. release QA + signing          (Prompt 13)
```

---

## 3. P0 — the join (this is the next work)

### A. Ticker — `a_download_completes_without_the_test_calling_reconcile`

**What exists:** `App::reconcile_once()` (`lib.rs:108`), zero callers;
`CloseRequested` → `shutdown` (`lib.rs:176`).

**What is missing:** a Tauri async task started in `setup()` that calls
`reconcile_once` every 250 ms, holds its own handle, and stops on shutdown; a
guard so two tickers cannot exist; `reconcile_once` made cheap (one snapshot,
no per-row clone of the whole list).

**Exit test:** start a download, **never** call `reconcile_once` from the test,
wait for `Completed`, assert the file exists. This test cannot pass today —
`lib.rs:108` has no caller. That is the proof.

**Files:** `lib.rs` (setup, task spawn, stop flag), `store.rs` (a
`statuses_since` or a snapshot call), `tests/app_path.rs` (one new test).

**Risk:** a busy loop if the ticker returns immediately on an empty store —
sleep only when nothing changed, and never `thread::sleep` on the UI thread.

### B. Events — `the_window_hears_a_download_finish`

**What exists:** the TS type `CoreEvent` (4 variants), `api.ts onCoreEvent`
listening on channel `core`, **nothing emitting**.

**What is missing:** an `events.rs` with one emitter; `AppHandle::emit("core",
…)` from the ticker (row-level `updated`, `stats`, `toast`); the UI store
merging by id.

**Exit test:** a `mock_builder` app with a listener on `core` sees `updated`
with `completed` for the id. (Needs E first — see the order note below.)

**Note on order:** B needs the IPC harness to be testable at L3-partial. If E is
cheap, do E first; if not, B's test can live at L2 by asserting the emitter is
called with the right payload, and the L3 assertion arrives with E.

### C. AuthorizedToken — `the_service_cannot_be_started_without_a_token`

**What exists:** `authorize` fed a literal (`commands_api.rs:59,91`);
`service.start` unchecked (`service.rs:176`).

**What is missing:** `rules/src/token.rs`; `Store::issue_token` /
`Store::consume`; `start(token)`.

**Exit test:** cannot be written today — the function signature allows an
unchecked call. Write it first; it fails to compile, which is the strongest
possible red.

### D. Settings + Add URL

**Settings:** `api.ts:52` sends `Partial<Settings>`; the command takes full
`Settings`. Make the command take a patch and merge. Exit test:
`a_partial_patch_keeps_the_other_fields`.

**Also in D, and it is security, not cosmetics (S20):** `require_approval` and
`auto_start` are declared, defaulted, rendered — and never consulted.
`Source::initial_status` hard-codes the policy (`rules/model.rs:96-104`). A user
who turns the switch on gets no change; one who turns it off still gets
captures parked. `initial_status(source, &settings)` becomes the one policy
function, with the table in `FLOWGET-SECURITY-AUDIT.md` §S20. **Browser sources
never auto-queue at any setting.** Exit tests: `require_approval_on_parks_a_manual_url`,
`require_approval_off_still_parks_a_capture`.

**Add URL:** `App.tsx:119` toasts. Wire a dialog to `api.add_download` →
`PendingApproval` (a typed URL is the user's own act, but under D1 approval is
still explicit — decide once, in the UI copy). Exit test:
`add_url_creates_a_pending_row` (L2) and the click in the IPC harness.

### E. IPC harness — `tauri_ipc_start_writes_a_file`

**What is missing:** `tauri::test::mock_builder()` with the real
`generate_handler!` table; `invoke("add_download", …)`; assert the row and the
file.

**Caveat to verify at implementation time:** whether the installed Tauri 2
version's test module supports `invoke` against a `mock_builder` without a
webview. If it does not, the fallback is a webdriver smoke (P6) plus a
documented limitation — **not** a direct-call test renamed "IPC".

---

## 4. P1 — reliability and the first security wall

| Step | Exit test | Notes |
|---|---|---|
| F. pause/resume/cancel | 3 tests | **confirmed defect to fix in F's first commit:** `resume` (`commands_api.rs:87`) and `cancel` (`:107`) `forget()` the old task **without joining it** — a resume can have two writers on one file. The pause *status* path is correct (`engine.rs:1719`, `service.rs:247`) |
| G. URL policy | 4 SSRF tests | one function, called by probe + every redirect |
| H. extraction limits | 5 zip tests | generate fixtures in the test |
| I. single instance | `a_second_instance_refuses_to_start` | before the ticker ships to users |
| J. extension permissions | manifest assertion | D2 |

**F's real defect, confirmed by re-reading:** `resume`
(`commands_api.rs:87`) and `cancel` (`:107`) call `app.forget(id)` without
joining. `forget` (`lib.rs:87`) drops the `JoinHandle`, detaching the thread; a
resume then starts a second writer from the sidecar offset while the first may
still be in an in-flight chunk. **Fix before the ticker ships:** `forget` joins
with a bounded wait, or refuses while the handle is still running.

---

## 5. P2 — persistence and policy

- **K. SQLite** — schema in `FLOWGET-ARCHITECTURE.md` §7; **never touch
  `state.json`**; migration failure refuses to start.
  Exit: `statuses_survive_a_restart`, `a_failed_migration_leaves_the_old_schema`.
- **L. queues + scheduler** — `rules/src/queue.rs`; a scheduled start needs a
  token under the schedule's policy; default manual.
  Exit: `a_queue_starts_in_order`, `a_schedule_does_not_bypass_approval`,
  `a_restart_restores_the_queue`.
- **M. statistics** — from the DB, never counters in memory.
  Exit: `stats_match_the_rows`.

---

## 6. P3 — browser and engine depth

- **N. Browser Center** — native host in the Tauri shell (id `com.flowget.host`
  preserved), framed protocol (ARCHITECTURE §8.3), the extension reduced to a
  connector. Exit: `a_capture_lands_pending_from_the_native_host`, plus a
  manual scripted round trip with a real browser.
- **O. engine advanced** — adaptive connections, mirror support, health checks.
  Only after `EngineOptions` is actually fed from settings (M4).
- **P. premium UI** — the 15-section shell, **only sections whose backend
  exists are enabled**; a disabled section says why. This is the brief's own
  rule and it is the right one.

---

## 7. P4–P6

Unchanged from the brief, with two conditions:

- **Video (Q)** ships yt-dlp/ffmpeg as **external processes** with validated
  paths and no shell string building; the installer must state which FFmpeg
  build (LGPL vs GPL) it bundles.
- **Torrent (R)** is a separate crate; no protocol code in `engine.rs`.
- **Release (U)** cannot begin until: signing exists, the extension permissions
  are fixed, SSRF and ZIP limits are tested, and a webdriver smoke passes on a
  clean Windows VM.

---

## 8. What is deliberately not in this roadmap

| Not planned | Why |
|---|---|
| Replacing the engine | it works and is the strongest asset |
| Rewriting `src/` (legacy) | it is the rollback; removing it needs a written report and a STOP gate |
| A plugin system before P2 | architecture theatre without a stable core |
| "Cross-platform" claims | macOS has never been built; the word is banned from release notes until it has |
| Fake benchmarks | the brief is right that they are worse than none |

---

## 9. The status board (this file is updated each phase)

| Phase | State | Exit test | Run |
|---|---|---|---|
| Audit (Prompt 00) | **done** | this document set | — |
| A. ticker | next | `a_download_completes_without_the_test_calling_reconcile` | — |
| B. events | blocked on A | `the_window_hears_a_download_finish` | — |
| C. token | blocked on A | `the_service_cannot_be_started_without_a_token` | — |
| D. settings + add url | parallel | `a_partial_patch_keeps_the_other_fields` | — |
| E. IPC harness | parallel | `tauri_ipc_start_writes_a_file` | — |
| F. pause/resume/cancel | blocked on A | 3 tests | — |

---

## 10. The immediate next action

**Phase A, one PR, one exit test.** Nothing else in parallel except D (which
touches different files).

Concretely:

1. `git switch -c` from the audit branch tip;
2. add `ticker.rs` + the stop flag; wire `setup()`;
3. make `reconcile_once` cheap;
4. add `a_download_completes_without_the_test_calling_reconcile`;
5. demonstrate it fails on the parent (stash the ticker), passes after;
6. run `desktop-shell` + `app` + `clippy`; post the run id;
7. report: files, lines, command, run URL, known limitations.

That is the first PR that moves L3 and cannot be mistaken for L2.
