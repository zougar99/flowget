# FlowGet — Deep Audit, 12 Areas

> **Read-only.** No production file was changed. Base `d74ffb2` (main).
> Date 2026-12-06.
>
> Every finding carries: **file:line**, what the code does, severity, the fix,
> the test that would prove the fix, and an evidence class:
> `CODE` (read from the source) · `TEST` (a test proves it) ·
> `RUNTIME` (observed on a run) · `RISK` (needs a run before it is a bug).
>
> Where a number is counted, the command that counted it is given, so it can be
> re-run.

---

## 0. The measured baseline

| Area | Lines | Tests | Note |
|---|---|---|---|
| `engine/` | 6 882 | 65 | the download machinery |
| `domain/` | 3 042 | 34 | model, i18n, settings |
| `src/` (legacy egui app) | 22 841 | 86 | the application that ships in v0.7.2 |
| `app/rules/` | 553 | 12 | states + transitions |
| `app/src-tauri/` | 938 | 6 | the shell |
| `app/src/` (React) | ~1 900 | 15 | the UI |
| `extension-v2/` | 5 133 | — | Chrome + Firefox |
| **total** | **~41 300** | **218** | 7/7 CI jobs green |

`grep -c '#\[test\]'` per file, summed. The counts are reproducible.

**The number that matters is not 218.** It is that **zero** of them cross the
command layer (`docs/INTEGRATION-TEST-PLAN.md` §1).

---

## 1. Architecture & Code Structure

**Verdict: two applications in one repository, joined once, at one point.**

```
legacy app  src/ (22 841) ──► engine::spawn ──► files        ← REAL, ships v0.7.2
new app     app/src (1 900) ──► commands ──► store (in-memory)  ← DEMO
                                  └─► service ──► engine ──► files   ← added by B2, untested through commands
```

| # | Finding | File:line | Sev | Class |
|---|---|---|---|---|
| A1 | Two domain models for "download": `domain::Download` (35 fields) and `rules::Download` | `domain/src/model.rs`, `app/rules/src/model.rs` | Med | CODE |
| A2 | The two models are bridged by hand in `service.rs` `engine_task()`; a field added to one is silently missing from the other | `service.rs` | Med | CODE |
| A3 | Three separate Cargo workspaces (`/`, `app/rules`, `app/src-tauri` via `app/`), so a root `cargo test` tests neither the shell nor the rules | `Cargo.toml`, `app/rules/Cargo.toml` | Low | CODE |
| A4 | The legacy app can still be built and released; two "current" products exist | `src/main.rs`, `.github/workflows/release.yml` | Med | CODE |
| A5 | No crate owns "the application layer": the shell holds business logic (`start_items` decides policy) | `commands.rs:36-71` | **High** | CODE |

**Fix (A5):** a `flowget-app` crate (no Tauri) holding `start`, `pause`,
`resume`, `cancel`, `add_capture`, the task registry and the event sink. The
shell becomes a thin translator. This is also what makes the path testable
without a webview — the seam proposed in the integration plan.

---

## 2. Rust Backend & Download Engine

**Verdict: the strongest part of the project, with two real gaps.**

| # | Finding | File:line | Sev | Class |
|---|---|---|---|---|
| E1 | **Archive extraction has no size or count limit** — `extract_archive` calls `io::copy` per entry with no total cap and no entry cap. A 10 MB zip can expand to 100 GB. | `engine.rs` `extract_archive` | **High** | CODE |
| E2 | **No SSRF policy.** `127.0.0.1` appears 6 times in `engine.rs`, all in tests; nothing refuses a private address. A captured URL may target the user's router admin page. | `engine.rs`, `service.rs` `prepare` | **High** | CODE |
| E3 | Redirect following is manual with `.redirects(0)` on one agent and `.redirects(8)` on another; the two paths have different policies | `engine.rs:515`, `:541` | Med | CODE |
| E4 | Every error is a `String` (`Result<_, String>` appears 12× in `engine.rs`); no error enum, so a caller cannot distinguish a 404 from a disk-full | `engine.rs` throughout | Med | CODE |
| E5 | `MAX_PARTS = 64`, connections clamped to `base*4` and 64 — **bounded, and documented**. Good. | `engine.rs:802`, `:789` | — | CODE |

**Good and must be stated:** production paths in `engine.rs` contain **zero**
`unwrap()`/`expect()`/`panic!` before `#[cfg(test)]`
(`awk '/#\[cfg\(test\)\]/{exit} ...'` → `0`). That is rare and worth protecting
with a lint.

**Tests per engine file** (measured): `transfer.rs` 4 · `hls.rs` 7 ·
`torrent.rs` 4 · `media_merge.rs` 5 · `tools.rs` 6 · `engine.rs` 39.

---

## 3. React Frontend & UI

**Verdict: clean seams, no leak, thin a11y, and it runs on a simulation.**

| # | Finding | File:line | Sev | Class |
|---|---|---|---|---|
| F1 | `DemoBackend` fabricates speed with `Math.random()` and completes downloads on a coin flip; reached whenever `__TAURI_INTERNALS__` is absent | `lib/demo.ts:106-132` | **High** | CODE |
| F2 | All 15 UI tests run against the demo, so they cannot catch a command that the desktop build rejects (proved by H3) | `lib/demo.test.ts` | **High** | CODE |
| F3 | `state.error` is set on a failed boot and never rendered | `lib/store.ts:74`, `App.tsx` | Med | CODE |
| F4 | One global `keydown` listener, cleaned up correctly (`return () => window.removeEventListener`) | `App.tsx:58` | — | CODE |
| F5 | The subscription in `boot()` is disposed (`App.tsx:231`) — **no leak found** in the subscription path | `App.tsx:231` | — | CODE |
| F6 | a11y: 34 `aria-`/`role=` attributes across 11 files; `DownloadRow` alone has 12. Session/`Esc` handling exists. **No focus trap, no roving tabindex on the list** | `components/`, `views/` | Med | CODE |
| F7 | Keyboard: only `Esc` and the global search are handled; no `Space` on a row, no arrow navigation | `App.tsx:55` | Low | CODE |

---

## 4. Tauri Commands & Events

**Verdict: 12 commands, zero events, one fake success.**

| # | Finding | File:line | Sev | Class |
|---|---|---|---|---|
| T1 | `grep -rn "emit(" app/src-tauri/src/` → **0**. The UI listens on `"core"` and never hears it. | `lib.rs`, `api.ts:34` | **Critical** | CODE |
| T2 | `reveal_path` = `let _ = path; Ok(())` — a button that reports success and does nothing | `commands.rs:154` | **High** | CODE |
| T3 | The gate receives the literal `Status::Queued`, so it cannot refuse | `commands.rs:59`, `:100` | **High** | CODE |
| T4 | `JoinHandle` discarded | `commands.rs:62`, `:103` | **Critical** | CODE |
| T5 | `retry` / `approve` only change a status | `commands.rs:123`, `:128` | **High** | CODE |
| T6 | No `add_download`; the primary input does not exist | `commands.rs` | **High** | CODE |
| T7 | `update_settings` takes a whole `Settings` while the UI sends a partial → the desktop build rejects every change | `commands.rs:149` | **High** | CODE |
| T8 | No `on_window_event` / `RunEvent::Exit`: no shutdown, no join | `lib.rs` | **High** | CODE |

---

## 5. Approval Gate & Download Permissions  ← the user's central concern

**Verdict: the model is right; the enforcement is one call site away from real.**

| Layer | State | Evidence |
|---|---|---|
| Nine states incl. `PendingApproval`, `Rejected` | real | `rules/src/model.rs` |
| `transition()` validate-then-mutate, named refusals | real, 12 tests | `store.rs:64-90` |
| A batch with one illegal id changes nothing | real, tested | `store.rs:70-79` |
| The gate at the engine door | **fed a constant** | `commands.rs:59` |
| `DownloadService::start()` enforces nothing itself | **open** | `service.rs` |
| `require_approval` is read | **never** | `grep` → field + default only |
| Approval recorded for audit | **no table, no log** | — |
| Approval survives restart | **no** (in-memory store) | `store.rs:18` |

**The four fixes, in dependency order:**

1. `Store::begin_download(id) -> Result<Authorized, String>` — one lock, reads
   the **real** status, moves to `Starting`, returns a token.
2. `DownloadService::start(Authorized)` — the token is the only parameter that
   can start a download; a caller without one cannot compile.
3. `find_captures`/`add_capture` consult `settings.require_approval` **and** the
   source policy; turning it off is an explicit, recorded action.
4. An `approvals` table: `(download_id, decision, at, source)`.

**Tests:** `a_pending_row_cannot_reach_the_engine_even_with_a_direct_call`,
`the_service_cannot_be_started_without_a_token`,
`turning_approval_off_is_honoured_and_recorded`,
`approval_is_recorded_in_the_audit_table`.

---

## 6. Security & Privacy

| # | Finding | File:line | Sev | Class |
|---|---|---|---|---|
| S1 | **Extension asks for `cookies` + `<all_urls>` + `webRequest`.** It can read every session cookie on every site. The need is real (some downloads require a session) but the scope is not narrowed. | `extension-v2/*/manifest.json` | **High** | CODE |
| S2 | No SSRF/private-address policy (E2) | `service.rs`, `engine.rs` | **High** | CODE |
| S3 | Zip-bomb: no extraction limits (E1) | `engine.rs` | **High** | CODE |
| S4 | `reveal_path` opens any absolute path the webview asks for | `commands.rs:154` | Med | CODE |
| S5 | Windows reserved filenames (`CON`, `NUL`, `COM1`) are not refused | `service.rs` `safe_name` | Low | CODE |
| S6 | `free_name` TOCTOU window | `service.rs` | Low | **RISK** |
| S7 | No secrets in logs — **checked**: the engine's error strings never include headers or cookies | `engine.rs` | — | CODE |
| S8 | Native host is well-built: 8 MiB cap, little-endian u32 framing, 20 dispatched commands | `src/native_host.rs:10,29,77` | — | CODE |
| S9 | The extension id is pinned with a `key` in the manifest — **must not change** | `extension-v2/chrome/manifest.json` | — | CODE |

**S1 deserves a decision, not a patch:** the extension cannot both read every
cookie and claim least privilege. Narrowing it to a user-granted per-site
permission is the only honest fix, and it is a product decision.

---

## 7. Chrome / Firefox Extensions

| # | Finding | Sev | Class |
|---|---|---|---|
| X1 | Manifest V3 service worker (Chrome) and a background page (Firefox): **real, both** | — | CODE |
| X2 | The capture path preserves the browser's own download when the app declines — the correct design | — | CODE |
| X3 | **The new shell has no native-messaging listener.** The extension talks to the old binary. So "captures cannot start by themselves" is true only because the extension cannot reach this app at all. | **High** | CODE |
| X4 | Duplicate-capture suppression is time-based; needs a replay test | Med | **RISK** |
| X5 | No test of either extension in CI (`extension` job builds, does not exercise) | Med | CODE |

---

## 8. SQLite & Data Persistence

| # | Finding | Sev | Class |
|---|---|---|---|
| D1 | **No SQLite anywhere**: `grep -rn "rusqlite\|sqlx\|sqlite" --include=Cargo.toml` → 0 | **High** | CODE |
| D2 | The shell's store is `Mutex<Inner{ Vec<Download>, … }>` | **High** | CODE |
| D3 | The legacy app writes `%APPDATA%\FlowGet\state.json`, single-writer, with `inbox/` for captures | — | CODE |
| D4 | No migration reader; no schema; no rollback | **High** | CODE |
| D5 | `Store::empty()` now exists, so a first run is honest — a real improvement from B2 | — | CODE |

---

## 9. Performance & Memory

| # | Finding | Sev | Class |
|---|---|---|---|
| P1 | `Store::downloads()` clones the whole vector on every call; a 500 ms poller for the UI plus a per-row lookup makes that **N+1 clones per tick** | Med | CODE |
| P2 | `TaskRuntime::snapshot()` clones a `LiveProgress` (cheap, ~120 bytes) — fine | — | CODE |
| P3 | Engine reads in 64 KiB chunks into one buffer per connection; with 64 connections that is 4 MiB per task | Low | CODE |
| P4 | No memory measurement has ever been taken. The 5-screen POC (`startup`, `RAM`, time-to-first-progress) is **still owed** from phase 5 | Med | CODE |
| P5 | `stats_of()` walks every download on every `bootstrap` — O(n), acceptable | — | CODE |

**Fix (P1):** a `downloads_since(snapshot_id)` or per-id read; the poller should
read the eight rows it is showing, not the table.

---

## 10. Tests & Error Handling

| # | Finding | Sev | Class |
|---|---|---|---|
| Q1 | 218 tests; **0** cross the command layer | **Critical** | CODE |
| Q2 | Every error is a `String`; the UI prints it verbatim, so a rule refusal and a disk failure look identical | Med | CODE |
| Q3 | **The B2 test server ignores the end of a Range** (`download_e2e.rs` `serve`), so segmentation is untested | **High** | CODE |
| Q4 | CI's e2e step had two bugs of the same class (swallowed exit code, missing permission) — both fixed, but the class is worth a lint: **a diagnostic step must not use `\|\| true`** | Med | CODE |
| Q5 | `domain/src/settings.rs` has **0 tests** | Low | CODE |
| Q6 | The negative control (grep for the four test names) is the pattern to copy for every new suite | — | CODE |

---

## 11. Windows / Linux Compatibility

| # | Finding | File:line | Sev | Class |
|---|---|---|---|---|
| C1 | Category folders are built with a literal `\\\\`: on Linux/macOS `Downloads\Video` is **one file name**, not a folder | `store.rs:166-170` | Med | CODE |
| C2 | The legacy setup writes the registry with `reg add` — Windows only, and it is the only installer that registers the native host | `src/setup.rs:347` | Med | CODE |
| C3 | `default_save_dir()` resolves `HOME`/`USERPROFILE` — correct on both | `model.rs` | — | CODE |
| C4 | Linux packaging exists (`.deb`, AppImage) and was built in CI | `.github/workflows/desktop-release.yml` | — | CODE |
| C5 | No Linux runtime test of the shell has ever run: CI compiles the shell on Windows only, Linux only builds the bundle | `.github/workflows/ci.yml` | Med | CODE |

---

## 12. Build, Release & Updates

| # | Finding | Sev | Class |
|---|---|---|---|
| B1 | v0.8.0 installers built and published from a tag, with `SHA256SUMS` | — | CODE |
| B2x | **Unsigned**: SmartScreen warns; no code-signing decision has been made | Med | CODE |
| B3 | No updater; the legacy app had a version check against the release page | Med | CODE |
| B4 | Two release workflows (legacy `legacy-v*`, desktop `v*`) — clean now, but the legacy one still builds a product | Low | CODE |
| B5 | 5 main-branch runs, 5 successes | — | CODE |

---

## 13. Ranked summary

| Rank | Finding | Area | Sev | Fix cost |
|---|---|---|---|---|
| 1 | No events reach the UI | Tauri | Critical | M |
| 2 | Zero tests cross the command layer | Tests | Critical | M |
| 3 | `JoinHandle` discarded; no shutdown | Tauri | Critical | S |
| 4 | The gate is fed a constant; `start()` enforces nothing | Security | High | S |
| 5 | `require_approval` inert + no audit table | Security | High | M |
| 6 | No add/capture command; no native listener | Tauri | High | M |
| 7 | Settings partial vs whole | Tauri | High | S |
| 8 | Zip bomb (no extraction limits) | Security | High | S |
| 9 | No SSRF policy | Security | High | S |
| 10 | Extension `cookies` + `<all_urls>` | Security | High | **decision** |
| 11 | Test server ignores range end | Tests | High | S |
| 12 | No persistence | Data | High | L |
| 13 | `retry`/`approve`/`reveal` do less than they say | Tauri | High | S |
| 14 | Demo backend on the production-path condition | Frontend | High | S |
| 15 | Linux never runs the shell | Compat | Med | M |

Full detail and the dependency graph: `docs/IMPLEMENTATION-PLAN-P0.md`.
Readiness verdict: `docs/PRODUCTION-READINESS.md`.
