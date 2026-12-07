# FlowGet — Test Strategy

> Read-only audit at `aa961e3`. This document is the honest inventory of what is
> proven, what is compiled but unproven, and what must exist before each phase
> can be called done.

---

## 1. The three levels, stated once

The brief's own distinction, applied to this repo:

| Level | Meaning | Where it stands |
|---|---|---|
| **L1 — compiles** | `cargo check`, `tsc --noEmit` | green in CI, 7 jobs |
| **L2 — integration tests pass** | a test drives real code against a real server and a real disk | **green for the command layer** (12/12) |
| **L3 — the desktop application works** | a window, a click, a file | **not proven** |

PR #29 moved L2 from "no test" to "12 green". Nothing in the repository moves
L3, and no test claims to.

**Rule adopted from this audit on:** a test is named for the level it proves.
`app_path` tests are L2 and say so. An `ipc_*` test is L3-partial. A webdriver
test is L3.

---

## 2. What exists, counted

| Suite | Files | Tests | Level | Runs in CI |
|---|---|---|---|---|
| engine | `engine/` | ~65 | L2 | `backend` job |
| domain | `domain/` + `tests/no_ui.rs` | ~30 | L2 | `backend` |
| legacy app | `src/` | ~75 | L2 | `app` job (root `cargo test`) |
| rules | `app/rules` | ~25 | L2 | `app` job |
| shell integration | `app/src-tauri/tests/` | 12 | L2 | `desktop-shell` |
| shell unit | `commands_api.rs` | 4 | L1/L2 | `app` job |
| React | `app/src/**/*.test.tsx` | 3 files | L1 (demo backend) | `app` job |
| extension | `extension-v2/tests/core.test.mjs` | 1 file | L1/L2 | `extension` job |

`.reference/prism` has 333 `#[test]` — **excluded from every count above**; it is
gitignored, not built, and must never be cited as coverage of FlowGet.

**The legacy app's 75 tests do run**, in the `app` job: its step runs the root
`cargo test`, and the root package *is* the legacy app (`src/`). The `backend`
job is narrower — `cargo test -p flowget-domain -p flowget-engine` (`ci.yml:153`).
Verified after an earlier draft got this backwards.

---

## 3. What the current tests prove, and do not

### Proven (by `app_path.rs`, 8 tests)

| Test | Proves |
|---|---|
| `an_added_url_lands_in_pending_approval` | `add_download` → store row in the right state |
| `an_unapproved_capture_cannot_be_started` | `start` refuses a `PendingApproval` row |
| `a_rejected_capture_never_reaches_the_engine` | `reject` → no thread, no file |
| `a_download_is_segmented_into_more_than_one_range` | the engine asked for >1 Range against a real server |
| `approve_then_the_file_is_on_disk` | approve → bytes on disk |
| `approving_starts_and_writes` | same, alternate path |
| `shutdown_leaves_no_live_task` | `shutdown` joins one task |
| `a_failed_download_sets_failed_and_leaves_nothing` | failure → no file |

### Proven (by `download_e2e.rs`, 4 tests)

`start_download_writes_a_file`, `an_unapproved_download_writes_nothing`,
`an_existing_file_is_not_overwritten`, `a_failed_download_reports_an_error`.

### NOT proven, and this is the list to close

| Hole | Level | Test that closes it |
|---|---|---|
| IPC dispatch (`invoke` → handler → body) | L3-partial | `tauri_ipc_start_writes_a_file` |
| The ticker runs without the test loop | L3-partial | `a_download_completes_without_the_test_calling_reconcile` |
| Progress reaches the window | L3 | `the_window_hears_a_download_finish` |
| Pause stops bytes; resume continues | L2 | `pause_stops_the_bytes`, `resume_continues_from_the_parts` |
| Cancel leaves no part files | L2 | `cancel_leaves_no_part_files` |
| Paused rows survive a restart | L2 | `statuses_survive_a_restart` |
| Settings partial patch | L2 | `a_partial_patch_keeps_the_other_fields` |
| Service refuses without a token | L2 | `the_service_cannot_be_started_without_a_token` |
| Two instances refused | L2 | `a_second_instance_refuses_to_start` |
| SSRF: loopback, IPv6, metadata, rebinding | L2 | 4 tests (§8 of the security audit) |
| ZIP bomb: total, count, ratio, depth, cancel | L2 | 5 tests |
| Free-space pre-flight | L2 | `a_file_larger_than_free_space_is_refused` |
| Signed URL filename | L2 | `a_signed_url_names_the_file_without_the_query` |
| The window itself, end to end | L3 | webdriver (`tauri-driver`) — future |
| A real browser extension → the Tauri app | L3 | manual + a scripted host test |

---

## 4. The strategy, phase by phase

### 4.1 Pyramid, not a slogan

```
             ┌──────────────────┐
   L3 (few)  │ webdriver smoke  │  1–3 tests: open, add, approve, file exists
             ├──────────────────┤
  L3-partial │ IPC via mock     │  every command once; the handler table is real
             ├──────────────────┤
   L2 (most) │ app_path, engine │  the bulk; real socket, real disk, temp dirs
             ├──────────────────┤
   L1 (lots) │ unit, rules      │  transitions, parsing, formatting
             └──────────────────┘
```

**The ratio that matters is not counts, it is that every layer exists.**
Today the top layer is missing entirely.

### 4.2 Fixtures

`TestServer` in `app_path.rs` is the right idea and needs three additions:

1. **strict Range** — a malformed header gets `416`, not `200` (review N3);
2. **behaviours** — `Chunked`, `Slow`, `Drop`, `Redirect(n)`, `NoRange`, `ETag(v)`;
3. **a redirect chain** and a **loopback alias** (`127.0.0.1` vs `localhost`) for
   the SSRF tests.

Keep it in one file, one struct, options by field — not a trait forest.

### 4.3 Isolation rules (standing)

- every test writes into `std::env::temp_dir()/flowget-{pid}-{line}`, never $HOME;
- port `0` only (OS-assigned), never a fixed port;
- no test reads the wall clock for an assertion (except a bounded timeout);
- a failed test leaves its temp dir **only when `FLOWGET_KEEP=1`**, so CI cleans
  itself and a developer can inspect.

### 4.4 Concurrency and flakiness

- `reconcile_once` driven tests are deterministic (the loop drives it);
  ticker tests are **not** — give them `wait_for(condition, 10s)` helpers and
  never `sleep`-and-assert;
- the engine's own tests use slow servers to force interleavings; keep that
  pattern;
- a test that is flaky twice in a week is deleted or fixed, never retried in CI.

### 4.5 What to do about the React tests

Today they prove the **demo** backend behaves. That is worth keeping for design
work and must be **labelled** `demo`:

- rename to `*.demo.test.tsx` or tag them;
- add one test per view against a **mocked `invoke`** that answers with real
  Rust-shaped JSON fixtures (captured once from the backend, committed as
  `fixtures/*.json`, with a note of the commit that produced them);
- that test proves the view reads the contract, still not that Rust produced it
  — the IPC test does that.

### 4.6 Fault injection (later phases)

Once SQLite lands: a migration that fails mid-way; a DB file that is truncated;
a row whose file was deleted by the user; a disk that fills during a write.
Each is a test with a fixture, not a manual QA note.

---

## 5. CI changes this strategy requires

| # | Change | Why |
|---|---|---|
| 1 | `desktop-shell` runs `--test app_path --test download_e2e` | exists |
| 2 | add an `ipc` test target, same job | the L3-partial tier |
| 3 | `app` job runs `npm test` and asserts **no demo string** in `dist/` | the demo-in-production rule |
| 4 | nightly: `--all-targets` + engine tests with a 30 min timeout | slow tests run somewhere |
| 5 | a `coverage` job (tarpaulin/llvm-cov) — informational, no gate | measurement, not a stick |
| 6 | macOS job (`macos-latest`, build only) | the "cross-platform" claim |

None of these is in this phase; they are the price of the phases after it.

---

## 6. Acceptance template for every future phase

A phase is done when all six hold:

1. **The exit test fails on the parent commit.** (Demonstrated, not asserted.)
2. It passes on the phase commit, in CI, with the run id in the report.
3. The test is at the **highest level available** for that code (IPC before
   direct-call where the code is a command).
4. No production behaviour changed outside the phase's stated scope.
5. The report lists files, lines, the exact command, and the run URL.
6. Known limitations are written down, not omitted.

**If (1) cannot be shown, the phase is not done, even if (2) is green.**
That single rule is what would have caught the current `reconcile_once` state
before PR #29 merged.
