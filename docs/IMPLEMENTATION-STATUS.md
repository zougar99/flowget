# FlowGet — Implementation Status

> One screen. Updated after every phase. The source of truth is
> `docs/MASTER-IMPLEMENTATION-ROADMAP.md`; this file is the scoreboard.
> Last update: after the full audit at `aa961e3` and PR #29 review.

## Levels

| Level | State | Evidence |
|---|---|---|
| L1 compiles | **green** | CI `47731252139`, 7/7 jobs |
| L2 integration (command layer) | **green** | 12/12: 8 `app_path` + 4 `download_e2e` |
| L3 desktop app works | **RED** | no ticker, no events, no Add URL, no persistence |

## Phase board

| Phase | State | Exit test | PR / run |
|---|---|---|---|
| Prompt 00 — audit | **done** | this document set | branch `arena/fe3056df-flowget` |
| A — ticker | **next** | `a_download_completes_without_the_test_calling_reconcile` | — |
| B — events | blocked on A | `the_window_hears_a_download_finish` | — |
| C — AuthorizedToken | blocked on A | `the_service_cannot_be_started_without_a_token` | — |
| D — settings + Add URL | parallel to A | `a_partial_patch_keeps_the_other_fields` | — |
| E — IPC harness | parallel | `tauri_ipc_start_writes_a_file` | — |
| F — pause/resume/cancel | blocked on A | 3 tests + `resume_twice_leaves_one_writer` | — |
| G — SSRF/redirect policy | after A | 4 SSRF tests | — |
| H — extraction limits | after G | 5 zip tests | — |
| I — single instance | before ticker ships publicly | `a_second_instance_refuses_to_start` | — |
| J — extension permissions | after D2 review | manifest assertion | — |
| K — SQLite + recovery | after F | `statuses_survive_a_restart` | — |
| L — queues + scheduler | after K | 3 tests | — |
| M — statistics | after K | `stats_match_the_rows` | — |
| N — Browser Center | after E | `a_capture_lands_pending_from_the_native_host` | — |
| O — engine advanced | after D | benchmarks | — |
| P — premium UI | after B | per-section | — |
| Q — video | after O | format tests | — |
| R — torrent | after O | isolation tests | — |
| S — CLI/MCP/AI | after C | unauthorized-action tests | — |
| T — plugins | after P | capability tests | — |
| U — release QA | after all gates | webdriver smoke | — |

## Open blocking defects (must close before their phase)

| # | Defect | File:line | Closed by |
|---|---|---|---|
| 1 | ticker has no caller | `lib.rs:108` | A |
| 2 | no events | `grep emit` → 0 | B |
| 3 | gate fed a literal | `commands_api.rs:59,91` | C |
| 4 | service unguarded | `service.rs:176` | C |
| 5 | settings type mismatch | `api.ts:52` vs `commands_api.rs:144` | D |
| 6 | Add URL toasts | `App.tsx:119` | D |
| 7 | resume/cancel detach the writer | `commands_api.rs:87,107` | F |
| 8 | no persistence | `store.rs:6` | K |
| 9 | SSRF | `engine.rs` probe/redirect | G |
| 10 | zip bomb | `engine.rs:2429` | H |
| 11 | extension permissions | `manifest.json` | J |
| 12 | demo backend in bundle | `api.ts:26` | D (build guard) |
| 13 | `require_approval`/`auto_start` inert | `rules/model.rs:96-104,138`; `Settings.tsx:106` | D |

## Standing rules (from the brief)

- no download starts without a token;
- no demo data in production paths;
- no fake progress or statistics;
- never touch `state.json`;
- keep the extension id;
- one phase per PR, with an exit test that fails on the parent commit.
