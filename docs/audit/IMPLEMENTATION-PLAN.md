# Ordered Implementation Plan

> Derived from the audit at `1e725d6`. Each step lists its dependency, the
> evidence that proves it done, and the test that fails before it and passes after.

---

## The governing insight

`engine::spawn` exists and is tested. `api.ts` exists and has a clean seam. The
authorization guard exists and is tested. **What is missing is the middle**: an
adapter, a registry, a bridge, and a database. That is four modules, not a rewrite.

## Steps

| # | Step | Depends on | Proven by | Test that must exist |
|---|---|---|---|---|
| **B1** | `Store::open(path)` + `Store::empty()`, seed behind an explicit flag | — | no seed in a fresh db | `a_fresh_store_is_empty` |
| **B2** | End-to-end test harness: a local HTTP server in `app/src-tauri` tests | — | a byte on disk | `start_download_writes_a_file` (fails now) |
| **B3** | `flowget-adapter`: `Download` → engine `Task`; `LiveProgress` → `Progress` | B1 | compile + unit | `adapter_maps_the_status` |
| **B4** | `TaskRegistry`: `id → Arc<TaskRuntime>`, spawn/pause/cancel/resume | B2,B3 | B2 turns green | `pause_stops_the_bytes` |
| **B5** | Event bridge: poller → `download_progress`, `download_completed`, `download_failed` | B4 | UI updates live | `progress_event_arrives` |
| **B6** | Real `engine_status` + `shutdown` + close handler | B4 | window close stops tasks | `shutdown_cancels_a_task` |
| **B7** | SQLite schema v1 + migrations + repository layer | B1 | restart keeps rows | `statuses_survive_a_restart` |
| **B8** | Migration reader for `state.json` with backup + validate + rollback | B7 | fixture migration | `a_real_state_json_migrates` |
| **B9** | Approval audit table; every transition to `Starting` writes a row | B7 | audit exists | `approval_is_recorded` |
| **B10** | Id policy: UUIDv7, dedupe on `(url, source, 60s)` | B7 | no duplicate ids | `delete_then_capture_is_unique` |
| **B11** | URL policy: scheme allow-list, private-network refusal, filename sanitize | B3 | refusal | `a_private_ip_is_refused` |
| **B12** | Native-messaging listener in the shell (same host name) | B4,B7 | extension → app | `a_capture_arrives_as_pending` |
| **B13** | Widen `CoreEvent` to the contract; remove the silent demo fallback | B5 | tsc + tests | `unknown_command_throws` |
| **B14** | Render boot errors, loading, offline | B13 | UI test | `a_failed_boot_shows_a_message` |
| **B15** | Download details screen (segments, headers, checksum) | B5 | screenshot + test | `details_show_segments` |
| **B16** | Queue, Scheduler, Categories screens | B7 | tests | one per screen |
| **B17** | Security center + Logs & diagnostics screens | B9 | tests | one per screen |
| **B18** | Delete `src/app.rs` and the egui dependencies | B15–B17 | build smaller | — |

## Why B2 before B3

The plan writes the failing test first. `start_download_writes_a_file` is the
acceptance criterion of the entire project in one function: it opens a local HTTP
server, issues `start_items`, and asserts the bytes and the file. Every step after
B2 either makes it pass or would have broken it.

## Checkpoints

Each row is a PR. A PR merges only when:
- the new test passes,
- the 212 existing tests still pass,
- `clippy -D warnings`, `tsc`, `check:contrast`, `vite build` are green,
- no production path falls back to a demo without a visible setting.

## What is explicitly **not** in this plan

- Prism. See §"Prism" below.
- Rewriting the React UI.
- Removing any FlowGet feature.

## Prism

The master brief names Prism as the backend foundation. The audit found that
FlowGet's own engine is **6851 lines of working, tested code** that already ships,
while adopting Prism would mean porting 58 572 lines and a schema with no
`PendingApproval`. The recommendation in `docs/audit/PHASE1-AUDIT-2026.md` §0
stands: **keep FlowGet's engine behind the new adapter**, and revisit Prism only
where it is measurably better (its `prism-testserver` for the end-to-end test,
and its migration style). This is a decision the user must confirm — it is the one
place where this plan departs from the letter of the brief, and it departs
because deleting working code to adopt untested code is the thing the brief
forbids.
