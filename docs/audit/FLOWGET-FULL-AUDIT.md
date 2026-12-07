# FlowGet — Full Repository Audit

> **Read-only audit. No production code was modified.**
> Commit audited: `aa961e3` (main, PR #29 merged) + this session's branch tip.
> Method: every fact below was read from the tree with `grep`/`sed`, at the line
> given. Where a claim depends on something this sandbox cannot run (`cargo`,
> a webview, a browser), it says so rather than guessing.
> Previous audits (`docs/audit/*.md`, base `1e725d6`) were **not** used as
> evidence; where they agree, that is noted.

---

## 0. What this document is

The prompt asked for an evidence-based blueprint, not another summary. So:

- **§1** is what the repository *is*, measured.
- **§2** is every feature, classified.
- **§3** is the architecture that exists, and the one proposed.
- **§4** is the audit of security, performance, integration, tests, debt,
  licenses, platforms.
- **§5** is the Top 20 findings.
- **§6** is the GO/NO-GO and the exact next step.

The companion documents are:

| File | Contents |
|---|---|
| `FLOWGET-ARCHITECTURE.md` | module map, IPC contract, lifecycle, approval, events, plugins |
| `FLOWGET-FEATURE-MATRIX.md` | every feature, one row, with evidence |
| `FLOWGET-SECURITY-AUDIT.md` | threat model and per-area findings |
| `FLOWGET-TEST-STRATEGY.md` | what is tested, what is not, what must be |
| `../MASTER-IMPLEMENTATION-ROADMAP.md` | the phased plan, dependencies, gates |

---

## 1. What the repository is, measured

### 1.1 Two applications, one repository

```
/home/user/flowget
├── engine/          6 882 lines · 8 files · http+hls+dash+torrent+media+archive
├── domain/          3 042 lines · 5 files · model, i18n, settings, no-UI tests
├── src/            22 841 lines · 24 files · the LEGACY egui app (v0.7.2)
├── app/            the NEW app (v0.8.0), its own cargo workspace
│   ├── rules/         625 lines · model + store (no Tauri, no window)
│   ├── src-tauri/   1 639 lines · commands, commands_api, service, lib, tray
│   └── src/         1 804 lines · React 18 + TS + Vite + vitest
├── extension-v2/   30 files · MV3 chrome + firefox, shared core
├── installer/       1 066 lines · the setup wizard
├── site/            static
└── docs/            audits, plans, design, release notes
```

**The single most important structural fact:** FlowGet has **two front ends**.

| | `src/` (egui) | `app/` (Tauri) |
|---|---|---|
| Version | 0.7.2 | 0.8.0 |
| Renderer | egui/eframe, immediate mode | React 18, webview |
| Wired to the engine | **yes** (via domain) | **yes, since PR #29** (`service.rs`) |
| Browser integration | **yes** (`ipc.rs` loopback + `native_host.rs`) | **no** |
| Persistence | **yes** (`state.json`, `inbox.rs`) | **no** |
| Approval gate | via `inbox`/`ipc` | store-level, token absent |
| Shipped? | v0.7.2 is the current exe | v0.8.0 installers exist |

They do not share a process, a data file, or an IPC protocol. **This is the
central architectural risk in the repository**, and it is why several "feature
missing" entries below are really "feature exists on the other side of the
repo".

**Decision required (not taken here):** the legacy app is the rollback and the
integration reference, but the new app must not depend on it. Any feature ported
(e.g. native messaging) must be re-implemented against the Tauri shell, not
linked from `src/`.

### 1.2 The engine, measured

`engine/src/engine.rs` is 4 900+ lines and does, verified by symbol:

| Capability | Symbol | Line |
|---|---|---|
| probe (size, ranges, etag, last-modified, content-disposition) | `probe` | 1297 |
| segmented download | `spawn` | 646 |
| range planning, 512 KiB floor | `plan_ranges` (called by `run_once`) | — |
| HLS (m3u8, AES-128 key, IV) | `hls.rs` | 4 fns |
| DASH manifest detection | `is_dash_manifest` | 560 |
| torrent file parsing | `torrent.rs` | 3 fns |
| media merge | `media_merge.rs` | 7 fns |
| archive extraction | `extract_archive` | 2429 |
| sha256 of file | `sha256_file` | 2404 |
| checksum normalisation, digest parsing | `parse_digest_sha256` etc. | 1143–1182 |
| host connection limits | `host_limit`, `lower_host_limit` | 51–99 |
| global + per-task throttle | `set_global_limit`, `Throttle` | 216–312 |
| media/stream scanning | `scan_media_streams`, `scan_links` | 3033, 3687 |
| open in explorer / file | `open_in_explorer`, `open_file` | 3824, 3844 |

**The engine is real and is the strongest asset in the repository.** It is not
to be replaced. It is also **not fully reachable from the new app**:
`EngineOptions::default()` is the only configuration used (`service.rs:183`,
`:206`), so connections, throttle and profile are hard-wired.

### 1.3 Production paths, traced

```
React (app/src)
  └─ api.ts  ── invoke ──▶  commands.rs (#[tauri::command] wrappers, 13)
                                └─▶ commands_api.rs (bodies, testable)
                                      ├─ Store (app/rules)   ← transition guard
                                      └─ DownloadService (service.rs)
                                            └─ engine::spawn (flowget-engine)
                                                  └─ fs
```

**Verified breaks in this chain, each with a line:**

| Break | Evidence | Effect |
|---|---|---|
| The UI does not call `add_download` | `App.tsx:119` — the button pushes a toast | a fresh install has no way in |
| No progress event is emitted | `grep "emit\|Emitter" app/src-tauri/src` → 0 hits | the row never leaves `Starting` |
| `reconcile_once` has no caller | `lib.rs:108`, no other reference in `src/` | the reconciler never runs in the app |
| The store is in memory | `store.rs:6` — `Mutex<Inner>`, no file, no DB | restart forgets everything |
| Settings are typed wrongly across the IPC boundary | `api.ts:52` `Partial<Settings>` vs `commands_api.rs:144` `Settings` | settings fail at runtime (H3) |
| The tray's "Pause all" is empty | `tray.rs` `"pause" => {}` | a dead control |

---

## 2. Feature implementation matrix

The full table is `FLOWGET-FEATURE-MATRIX.md`, ~70 rows. The summary:

| Class | Count | Examples |
|---|---|---|
| **REAL** — implemented and on the live call chain | 21 | engine probe/segmentation/resume/HLS; store transitions; approve/reject/start/pause/cancel commands; app-path tests |
| **REAL but unreachable from the new app** | 11 | native messaging, inbox, `state.json`, CLI, loopback API, sounds, toasts, tray (legacy), updater, whats-new, thumbnails |
| **PARTIAL** — implemented, missing a piece that matters | 17 | lifecycle (no ticker), settings (type mismatch), stats (computed, not streamed), pause (no resume test), retry (status only), reveal (not wired), engine options (ignored), event model (typed, never sent) |
| **UI-ONLY** — a control with no backend | 12 | Add URL, tray pause, Filters/Sort, about half of Settings, Queue view, Categories editing, History, Drag-and-drop, Bulk actions, Keyboard shortcuts, Notifications, Theme beyond tokens |
| **BACKEND-ONLY** — code with no UI | 9 | add_download, `Source` policy, `recoverable`, `stop_at_bytes`, `GrabFilter`, `scan_links`, `scan_media_streams`, checksum verify, `extract_archive` |
| **DEMO** — simulated | 4 | `DemoBackend` (228 lines, browser fallback), `Store::seeded()`, `Store::new()`, the `Foundations` page (design browser, intentional) |
| **MISSING** | 14 | SQLite, migrations, restart recovery, events, queues, scheduler, browser center, security center, plugin system, signed installer, updater in the new app, i18n in the new app, macOS build, FTP in the new app |
| **BROKEN** | 7 | settings (H3), retry (H4), reveal (H6), add URL entry point (H7), `require_approval`/`auto_start` inert (H8, S20), tray pause, resume/cancel detach the writer (S19) |

Totals: 95 distinct capabilities. **The repository is not short of code. It is
short of joins.**

---

## 3. Architecture

Full detail in `FLOWGET-ARCHITECTURE.md`. The three decisions that constrain
everything else:

### 3.1 The rules crate is the seam, and it is the right one

`app/rules` has no Tauri types, no clock, no window; its tests run with
`cargo test -p flowget-rules`. That is what makes the state machine provable.
**Keep it.** Every future rule (queues, scheduler, security policy) belongs
there, not in `src-tauri`.

### 3.2 The domain crate and the rules crate disagree about `Status`

| | `domain::model::Status` | `rules::model::Status` |
|---|---|---|
| Variants | 6: `Queued PendingApproval Downloading Paused Complete Error` | 9: `PendingApproval Queued Starting Downloading Paused Verifying Completed Failed Cancelled` |
| Used by | engine, legacy app | new app, store |
| Has `can_move_to` | **no** | **yes** |

Two enums, two vocabularies, one process. The only bridge is
`commands_api.rs:59,91`, which passes `domain::Status::Queued` — a **literal** —
to `authorize`. That is Finding G1 again, and its root cause is this
duplication.

**Proposal:** `domain::Status` stays the engine's vocabulary and gains a
`#[deprecated]` note; the app-layer `Status` is the only one that crosses IPC.
A single `fn to_engine_status(rules::Status) -> domain::Status` lives in
`service.rs`. No engine rewrite required.

### 3.3 The extension is currently a second download manager

`extension-v2/chrome/manifest.json` requests
`downloads, cookies, webRequest, tabs, <all_urls>` and
`background.js` calls `chrome.downloads.pause/cancel/resume`.
The architecture in the brief (D2, and §1 of the Browser Center prompt) says an
extension is a **connector** and must never manage downloads.

To be fair to the code: the pause is deliberate and documented
(`background.js:150-175`) — the browser's copy is held, not stolen, and is
resumed on reject. That is **good behaviour**. It is still the extension
driving `chrome.downloads`, and under the stated architecture it must either be
justified in writing or reduced to a pure capture connector.

**Also:** no native messaging exists in the Tauri shell
(`grep native app/src-tauri/src` → 0). The extension talks to
`com.flowget.host`, which is the **legacy** binary. In the new app, browser
integration is at zero.

---

## 4. The eight audits

### 4.1 Security

Summary of `FLOWGET-SECURITY-AUDIT.md`:

| Area | State | Severity |
|---|---|---|
| Approval gate | store-enforced, **token absent**, service unguarded | **Critical** |
| SSRF / private IP / DNS rebinding | **nothing** (`grep is_loopback\|is_private` → 0) | **High** |
| Redirect validation | follower accepts any location, no per-hop check | **High** |
| ZIP bomb | no size/count/ratio/depth limits (`extract_archive` 2429) | **High** |
| Extension permissions | `cookies` + `<all_urls>` + `webRequest` | **High** (D2) |
| Overwrite | guarded (tested) | ok |
| Path traversal on extract | `enclosed_name()` used | ok |
| Filename sanitising | `safe_name` exists, query string leaks (N2) | medium |
| Secrets in logs | no logger in the new app; unknown | risk |

### 4.2 Performance and resources

Not measured — no toolchain, and the brief forbids fake benchmarks. What can be
stated from code:

- `reconcile_once` clones the whole download list per tick and **re-reads the
  file from disk** on `Verifying` (`lib.rs:145-155`). At 250 ms with 50 rows
  that is 200 clones/s and 4 stat calls/s per finished file: acceptable today,
  wrong at scale. Fix: snapshot once, diff, and hash **once** on completion.
- `store.downloads()` returns `Vec<Download>` by value on every call
  (`store.rs`), including inside loops (`commands_api.rs:55`). Same fix.
- The engine buffers a whole HLS segment in memory, capped at 64 MiB
  (`engine.rs:1814`). Correct, and it is the memory ceiling per task.
- No connection pool is shared across tasks; each task spawns its own agent.

**Required later:** a reproducible benchmark (10 MB, 1 GB, 100 × 1 KB, 8
concurrent) as `benches/` with a documented command. Not in this phase.

### 4.3 Frontend/backend integration

| Contract | Rust | TypeScript | Agree? |
|---|---|---|---|
| `Status` | 9 variants camelCase | 9 string literals | **yes** |
| `Download` | 17 fields | 17 fields | **yes** |
| `Settings` update | `Settings` (full) | `Partial<Settings>` | **NO — H3** |
| `CoreEvent` | — | declared, never emitted | **one-sided** |
| Command names | `start_items`, … | `start_items`, … | yes, by hand |
| `delete_items` arg | `delete_file: Option<bool>` | `deleteFile: boolean` | Tauri converts `delete_file`←`deleteFile`? **verify** — this is the one place snake/camel matters |

**Gap:** there is no generated contract. `types.ts` is maintained by hand, and
nothing fails the build if Rust adds a field. Recommend `ts-rs` or `specta`
(license check: both MIT/Apache-2.0) to generate `types.ts` from Rust — this is
a P1 item, not P0.

### 4.4 Tests

553 `#[test]` in the repository — but **333 of them are in `.reference/prism`**,
which is gitignored and not built. **220 in-tree:**

| Area | Tests | Notes |
|---|---|---|
| engine | ~65 | the strongest suite |
| domain | ~30 | plus `tests/no_ui.rs` |
| legacy `src/` | ~75 | **runs** — the root `cargo test` in the `app` job builds the root package |
| `app/rules` | ~25 | state machine, store |
| `app/src-tauri` | 12 + 4 inline | app_path (8), download_e2e (4), commands_api unit (4) |
| React | 3 files | `demo.test.ts`, `App.test.tsx`, `Foundations.test.tsx` — all against the **demo** backend |
| extension | 1 file, 232 lines | `core.test.mjs` |

**The React tests do not touch Rust.** Every UI test runs against
`DemoBackend`. That is honest for a design review and worthless as integration
evidence.

Missing tests, ranked: see `FLOWGET-TEST-STRATEGY.md` §4. The top four are IPC
dispatch, ticker-without-test-loop, pause/resume/cancel end-to-end, and
authorization denial.

### 4.5 Technical debt and risks

| Risk | Evidence | Impact |
|---|---|---|
| Two applications in one repo | §1.1 | every feature is built twice or drifts |
| Two `Status` enums | §3.2 | the gate is fed a literal |
| `DemoBackend` ships in the bundle | `api.ts` dynamic import, not tree-shaken by default | a release build contains a simulated backend reachable if `__TAURI_INTERNALS__` is absent |
| Hand-maintained TS contract | `types.ts` | silent drift |
| `version = "0.7.2"` root vs `0.8.0` app | `Cargo.toml`, `app/src-tauri/Cargo.toml` | version confusion in installers |
| `docs/` ahead of code | `PRODUCTION-READINESS.md` describes fixes that landed after it | readers take the doc for the code |

On `DemoBackend`: this is exactly the "no demo in production" rule. Two safe
fixes, either is acceptable: **(a)** build the demo branch behind
`import.meta.env.DEV` so Vite removes it from a production bundle; **(b)** make
`call()` throw when not in Tauri. (a) preserves the design-review workflow.

### 4.6 Dependencies and licenses

| Crate / package | Version | License (from crate metadata) |
|---|---|---|
| tauri | 2 | MIT/Apache-2.0 |
| tauri-plugin-dialog / opener | 2 | MIT/Apache-2.0 |
| serde / serde_json | 1 | MIT/Apache-2.0 |
| sha2 | 0.11 | MIT/Apache-2.0 |
| ureq | 2.12 | MIT/Apache-2.0 |
| tiny_http (dev) | 0.12 | MIT/Apache-2.0 |
| zip | 9 | MIT |
| eframe/egui | 0.31 | MIT/Apache-2.0 (legacy app only) |
| image | 0.25 | MIT/Apache-2.0 |
| react / react-dom | 18.3 | MIT |
| vite, vitest, TS | recent | MIT |

**No GPL/AGPL in the tree.** `zip` is MIT (note: `zip` was historically
MIT-only; verify at the version pinned in `Cargo.lock` before distribution —
this audit did not resolve the lockfile offline).

**Recommended future dependencies require their own license review before
adoption:** `rusqlite` (MIT), `ts-rs` (MIT), `tauri-plugin-sql` (MIT/Apache),
yt-dlp (**Unlicense** — but it is a separate binary; note the Unlicense has no
patent grant), FFmpeg (**LGPL/GPL depending on build** — this is the one that
can contaminate a closed-source distribution; FlowGet is MIT so GPL-FFmpeg is
compatible, but the installer must say which build it ships), a torrent crate
(candidates are mostly MIT/Apache; evaluate memory and the safety of the
announce parser).

### 4.7 Cross-platform

| | Windows | Linux | macOS |
|---|---|---|---|
| CI job | 4 (app, desktop-shell, clippy, extension) | 3 (backend, desktop, style) | **none** |
| Installers built | NSIS + MSI | deb + AppImage | **none** |
| Engine | portable Rust | portable Rust | **unverified** — `open_in_explorer`, tray icon, paths |
| WebView | WebView2 | WebKitGTK | WKWebView (untested) |

**The project is Windows-first, Linux-second, macOS-untested.** The brief calls
it "cross-platform"; that label is not earned yet and must not be used in
release notes.

### 4.8 The pause path — corrected after re-reading

An earlier draft of this audit claimed a pause would show as `Failed` because
the engine returns `Err("The download was paused.")`. **That claim was wrong.**
`engine.rs:1719` and `:2083` set `LiveStatus::Paused` before unwinding, and
`service.rs:247` maps `LiveStatus::Paused` to `Outcome::Cancelled`, not an
error. `reconcile_once` then maps `LiveStatus::Paused → Status::Paused`.

**The real defect is different and worse:** `resume` (`commands_api.rs:87`) and
`cancel` (`:107`) call `app.forget(id)` **without joining the old handle**.
`forget` drops the `JoinHandle`, which detaches the thread. A resume can
therefore have **two writers** on the same file: the old thread finishing its
in-flight chunk and the new one starting from the sidecar's offset.

**Severity: High.** Fix: `forget` joins with a bounded wait (or refuses while
`!is_finished()`); the resume path re-joins before spawning.

### 4.9 What the previous audits got right and wrong

They were accurate at `1e725d6` and several findings have since been fixed
(C2, H1 partially, H7 backend side, H10). They are **stale in the optimistic
direction** in one place: `PRODUCTION-READINESS.md` §4 lists exit tests as
"required" that the review showed are not yet written. The lesson: a doc that
names a test is not a doc that has the test.

---

## 5. Top 21 findings

Severity: **S1** blocks any user, **S2** blocks release, **S3** debt.

| # | Finding | Evidence | Sev |
|---|---|---|---|
| 1 | `reconcile_once` never runs in the app | `lib.rs:108`, no caller | S1 |
| 2 | No events reach the UI | `grep emit` → 0 | S1 |
| 3 | Add URL has no entry point | `App.tsx:119` toast | S1 |
| 4 | Settings break at the IPC boundary | `api.ts:52` vs `commands_api.rs:144` | S1 |
| 5 | Approval gate token absent; service unguarded | `service.rs:176`, `commands_api.rs:59` | S1 |
| 6 | Resume/cancel detach the writer: two threads on one file | `commands_api.rs:87`, `:107`, `lib.rs:87` | S1 |
| 7 | No persistence | `store.rs:6` | S1 |
| 8 | Two `Status` enums | `domain/src/model.rs:9`, `rules/src/model.rs:11` | S2 |
| 9 | `DemoBackend` in the production bundle | `api.ts:26` | S2 |
| 10 | SSRF/DNS/redirect unvalidated | `engine.rs` 643, probe | S2 |
| 11 | ZIP bomb unmitigated | `engine.rs:2429` | S2 |
| 12 | Extension has `cookies` + `<all_urls>` + drives `downloads` | `manifest.json` | S2 |
| 13 | No native messaging in the Tauri shell | `grep native` → 0 | S2 |
| 14 | `EngineOptions::default()` ignores settings | `service.rs:183` | S2 |
| 15 | Retry is status-only | `commands_api.rs:112` | S2 |
| 16 | Tray "Pause all" is a no-op | `tray.rs` | S2 |
| 17 | `require_approval` and `auto_start` are inert settings — declared, defaulted, rendered, never consulted | `rules/model.rs:96-104,117,138,234`; `Settings.tsx:106` | S1 |
| 18 | Hand-maintained TS contract | `types.ts` | S3 |
| 19 | Two apps, one repo, no shared protocol | §1.1 | S3 |
| 20 | No macOS job; "cross-platform" unearned | `.github/workflows` | S3 |
| 21 | React tests only cover the demo | `app/src/**/*.test.tsx` | S3 |

---

## 6. GO / NO-GO

**NO-GO to build any feature on top of this tree**, and **GO to the reliability
phase** (Prompt 01), with these three corrections to its content:

1. **Step 2 is the ticker, not the registry** — the registry exists; the caller
   does not. (This matches `docs/review/PR-29-REVIEW.md` §9.)
2. **The authorization token is P0, not P1** — until it exists, the service is
   one `pub fn` away from an unguarded path, and the extension is one message
   away from being the second download manager.
3. **The IPC test precedes every feature** — a feature the window cannot invoke
   is not a feature.

**Exact next implementation step:** the revised Prompt 01, in this order:

```
PR A  app: the reconciler runs on a 250 ms task, started in setup(),
      stopped on shutdown; exit test a_download_completes_without_the_test_calling_reconcile
PR B  app: events (progress/stats/status) emitted on one typed channel;
      exit test the_window_hears_a_download_finish
PR C  app: AuthorizedToken, issued only by approve(), consumed by service.start;
      exit test the_service_cannot_be_started_without_a_token
PR D  app: settings patch merge + Add URL wired to add_download;
      exit tests a_partial_patch_keeps_the_other_fields, add_url_creates_a_pending_row
PR E  app: tauri::test IPC harness; exit test tauri_ipc_start_writes_a_file
```

Each is one PR, one exit test, a report — the workflow the brief asks for.

**What this audit deliberately did not do:** measure performance, declare
licenses final without the lockfile, or call anything "cross-platform" that has
never built on macOS. Those are stated as gaps, not guessed.
