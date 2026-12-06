# PHASE 1 — AUDIT: FlowGet vs Prism, and the road to a split Backend/Frontend

> **Status: PHASE 1 ONLY when written. `src/` is now being changed.** The user lifted the
> no-source rule and asked for the defects fixed directly; §5 is implemented on
> `arena/fe3056df-flowget` (PR #9) and the paragraphs below say which part is history.
> Written on 2026-12-05 from the actual sources: FlowGet `main` (`932e474`, 31 654 lines of
> Rust) and a fresh clone of Prism `1.3.1` (`crates/` + `app/`, MIT). Every number below was
> counted, not estimated; every claim about FlowGet behaviour points at `file:line`.
> **Awaiting your approval before PHASE 2 (architecture) and PHASE 3 (migration).**

---

## 0. The one-line answer

FlowGet is a **good monolith**: one 31 k-line crate in which the window (17 476 lines, 58 %)
and the engine (5 778) share a crate, a `Cargo.toml` and a mental model. Prism is a **good
modular system**: 6 crates + a Tauri app, an async engine, a SQLite core, a native host, and a
test server. The hybrid is not a rewrite: **FlowGet already contains every hard part of the
engine** (see §4); the work is to *separate* it (crates), *complete* it (HTTP/2, IF‑Range,
FTP, dynamic split), and *replace the frontend boundary* (egui calling `engine::` directly →
a command/event contract that nothing crosses).

**The one thing that must be fixed regardless of architecture:** FlowGet starts downloads
without asking. It is a *default*, not a bug in the engine — §5 gives the exact three flags.

---

## 1. FlowGet as it is (measured)

### 1.1 Size by responsibility

| Layer | Files | Lines | Share |
|---|---|---|---|
| **UI** (egui window, design system, i18n) | `app.rs` + `app/theme.rs`, `design.rs`, `i18n.rs` | **17 476** | **58 %** |
| **Engine** | `engine.rs`, `hls.rs`, `transfer.rs` | 5 778 | 19 % |
| **Infrastructure** | `model.rs`, `cli.rs`, `update.rs`, `inbox.rs`, `power.rs`, `sound.rs`, `toast.rs`, `thumbs.rs`, `logo.rs` | 3 847 | 13 % |
| **Integration** | `api.rs`, `ipc.rs`, `native_host.rs`, `tools.rs`, `torrent.rs`, `media_merge.rs` | 2 350 | 8 % |
| Binary entry points | `main.rs`, `bin/make-icons.rs`, `installer/` | ~1 600 | 4 % |

The single fact that decides everything: **`app.rs` is 15 458 lines and it calls the engine
directly** (`engine::spawn`, `engine::scan_links`, `engine::Probe` … 66 `engine::` references).
There is no boundary. That is why every UI change risks the download path, and why the engine
cannot be tested without the window's types.

### 1.2 What is already modular (and must be *kept*)

| Module | Lines | Why it is good |
|---|---|---|
| `engine.rs` | 5 182 | 35 tests on real `TcpListener` servers: resume, ETag/Last‑Modified, 416, redirects + cookies, stall detect, work stealing, `sync_all` now, short‑file detection |
| `hls.rs` | 298 | HLS with AES‑128, tests |
| `media_merge.rs` | 189 | DASH pair → ffmpeg, 5 tests |
| `native_host.rs` | 425 | stdio native messaging, 8 MiB cap, 1 test |
| `api.rs` | 446 | token + CORS‑scoped HTTP API, 6 tests |
| `ipc.rs` | 553 | loopback, single‑instance, 8 tests |
| `design.rs` | 1 150 | design tokens, 14 tests |
| `i18n.rs` | 674 | 4 locales, 3 tests + coverage test |

None of this needs replacing. It needs **moving into crates** with the same code.

### 1.3 The dependency graph today (one crate)

```
main.rs ─┬─> app.rs ──> engine.rs ──> model.rs
         │      │  └──> hls.rs, media_merge.rs, tools.rs, torrent.rs
         │      └──> design.rs, i18n.rs, api.rs, ipc.rs, native_host.rs
         └─> cli.rs ──> api.rs, model.rs
```

`app.rs` is a hub: 66 `engine::`, 12 `ws::`/`api::`/`ipc::` touches, and `model::*` everywhere.
`engine.rs` depends on `model.rs` for `Download`, `LiveStatus`, `Prefs`. **The domain type lives
in the infrastructure file**, which is why the engine cannot be published or tested alone.

---

## 2. Prism as it is (measured)

| Crate | Lines | Tests | Responsibility |
|---|---|---|---|
| `prism-engine` | 12 950 (42 files) | **84** | async engine: segmented + dynamic split, resume with If‑Range, HLS/DASH (with remux), **FTP/FTPS**, checksums, host limits, rate limiter, max request size |
| `prism-core` | 19 151 (31 files) | 89 | manager, SQLite (WAL), queues, scheduler, categories, grabber, video (yt‑dlp/ffmpeg), torrent (librqbit), IPC (axum) |
| `prism-video` | 15 908 | — | yt‑dlp orchestration, format selection, remux |
| `prism-native-host` | 4 999 | — | stdio ↔ loopback bearer token |
| `prism-torrent` | 1 066 | — | librqbit wrapper |
| `prism-testserver` | 2 232 | — | **configurable** test server: throttle, drops, no‑range, redirects, auth, connection limits |
| `app/src-tauri` + React | — | — | Tauri 2.12, React 19, zustand, CSS tokens |

**License:** MIT (`LICENSE`, "Copyright (c) 2026 Jan Sechovec and Prism contributors"), third
party audited in `THIRD_PARTY.md` (reqwest/rustls/suppaftp/librqbit all permissive). Prism's
completion sounds are **already in FlowGet** (`assets/sounds/CREDITS.md` carries the MIT text).

**The engine's public contract is clean enough to adopt as-is:**
`Engine::new(config)`, `probe(&DownloadRequest) -> ProbeInfo`, `start(DownloadRequest) -> DownloadHandle`,
`start_media(MediaRequest)`, and a `DownloadRequest` struct of 20 typed fields
(`crates/prism-engine/src/request.rs:143`). That is the shape FlowGet's frontend needs.

---

## 3. The decisive technical difference

| | FlowGet | Prism |
|---|---|---|
| Runtime | **blocking** `ureq 2.12` on `std::thread` (4 `thread::spawn` in engine) | **async** tokio + reqwest 0.13 |
| HTTP version | **HTTP/1.1 only** | HTTP/2 (and optional HTTP/3 feature) |
| Segmentation | fixed plan computed once (`plan_ranges`) | **dynamic split at runtime** (`segmented/table.rs`, in‑flight aware) |
| Resume | ETag/Last‑Modified compared before resuming, 416 handled | same + **`If-Range`** on every reopened connection (`http/download.rs:525`) |
| FTP | **absent** | `ftp.rs` (663 lines, FTPS) |
| HLS/DASH | HLS+AES in‑house; DASH refused, paired via ffmpeg | both, with remux |
| Persistence | JSON state file (atomic rename) | SQLite WAL |
| Frontend | egui in the same crate | Tauri + React (separate process, typed commands) |
| Tests | 162 (engine 36) | 84 (engine alone) + a real test server |
| Licence | none (now MIT) + Prism sounds | MIT |

**This table is why the recommendation is "hybrid", not "port":** FlowGet is *behind* on the
transport (HTTP/1.1) and *ahead* on product surface (CLI, API token, WS gate, installer, tray,
sounds, i18n, dashboard). Prism is ahead on the engine and on the *boundary*, behind on the
Windows product.

---

## 4. Feature comparison matrix

Legend: ✅ present and tested · ⚠️ present, weak/partial · ❌ absent · 🅿️ present in Prism only

| Feature | FlowGet | Prism | Verdict for the hybrid |
|---|---|---|---|
| Multi‑connection segmented download | ✅ 35 tests | ✅ 84 tests | **KEEP FlowGet**, borrow Prism's dynamic split |
| Dynamic segmentation | ❌ plan computed once | ✅ `segmented/table.rs` | **ADOPT** Prism algorithm (MIT) |
| HTTP/2 | ❌ (`ureq 2.12`) | ✅ reqwest http2 | **ADOPT** (transport rewrite) |
| Resume + ETag/Last‑Modified | ✅ probe‑then‑compare (`engine.rs:1416-1430`) | ✅ compare **+ `If-Range` on every reopened connection** | MERGE: keep FlowGet's tests, add the header (closes the probe→resume race) |
| `If-Range` header | ❌ (0 occurrences) | ✅ `download.rs:525` | **ADOPT** (the file can change between FlowGet's probe and its resume) |
| Range/Content‑Range validation | ✅ | ✅ | KEEP both; merge tests |
| Retry + backoff | ✅ | ✅ | KEEP FlowGet (`backoff` tests) |
| Connection pooling | ❌ (thread‑per‑job) | ✅ tokio | ADOPT with the runtime |
| Speed limiting | ✅ global | ✅ global + per‑host | MERGE (Prism has per‑host) |
| Host connection limits | ✅ (`hostlimits`) | ✅ | MERGE |
| File writing + `sync_all` | ✅ (fixed 2026‑12‑05) | ✅ | KEEP FlowGet |
| HLS + AES‑128 | ✅ in‑house | ✅ | KEEP FlowGet (fewer deps) |
| DASH | ⚠️ refused; pair‑via‑ffmpeg | ✅ native | **ADOPT** Prism's `media/dash.rs` |
| FTP/FTPS | ❌ | ✅ | **CREATE** by adopting `ftp.rs` |
| Digest/checksum | ✅ (`Digest` header) | ✅ sha256/sha1/md5 | MERGE |
| `.part` cleanup / atomic state | ✅ | ✅ SQLite | KEEP FlowGet for files; consider SQLite later |
| Torrent | ⚠️ hands to an external client | ✅ embedded librqbit | KEEP FlowGet (simpler), Prism optional |
| Browser capture (MV3+MV2) | ✅ shared source | ✅ TS shared | KEEP FlowGet |
| Native messaging | ✅ 8 MiB cap | ✅ token | KEEP FlowGet, adopt Prism's **bearer token on loopback** |
| Local HTTP API | ✅ token + CORS | ✅ axum + bearer | KEEP FlowGet |
| WebSocket | removed (it was opt-in and nothing used it) | ❌ (HTTP only) | — |
| Installer (Windows, silent, uninstall) | ✅ 1 020 lines | packaging scripts | KEEP FlowGet |
| Tray, sounds, toasts, i18n | ✅ 4 locales | ✅ (React) | KEEP FlowGet |
| CLI | ✅ | ❌ | KEEP FlowGet |
| Test server (throttle/drop/no‑range) | ⚠️ per‑test inline | ✅ `prism-testserver` | **ADOPT** (it makes §7 possible) |
| Approval before download | ❌ **default starts** (`auto_start=true`, `start_while_asking=true`) | ⚠️ `auto_start: true` too (`settings.rs:266`), **but a capture dialog gates it** (`show_capture_dialog`, `capture.rs:1564`) | **FIX NOW** — §5: adopt the *dialog gate*, not a new idea |
| Audit log of captures | ⚠️ `browser.log` | ✅ | MERGE |

---

## 4.1 A correction to make before we plan on it

Prism does **not** solve the approval problem for us: its default is `auto_start: true` too
(`crates/prism-core/src/settings.rs:266`). What it has and FlowGet lacks is a **capture dialog
that gates the start** (`show_capture_dialog` → `capture_probed` in
`crates/prism-core/src/manager/capture.rs:1564`), plus `StartMode::Now | Later` as a first‑class
choice on the row. That is the idea worth adopting. The *specific* FlowGet bug remains FlowGet's:
`start_while_asking = true` starts the bytes **while the dialog is asking** (`app.rs:4812`),
which no dialog gate can survive.

This matters for the plan: §5 below is **not** "port Prism's approval flow". It is a small,
FlowGet‑owned change, and Prism only supplies the shape of the row state (`Later` = queued, not
running).

---

## 5. Your complaint, traced to the line

> "FlowGet كيبدا تحميلات بلا علمك" — FlowGet starts downloads without telling you.

It is not random and it is not the engine. It is **three defaults that compose**:

1. **`Prefs::auto_start = true`** — `src/model.rs:1032`. A new row starts immediately.
2. **`Prefs::start_while_asking = true`** — `src/model.rs:1037`, exposed in Preferences as
   *"Start downloading while the File Info window is open"* (`src/app.rs:10330`). The File
   Info dialog is shown **and the bytes are already being fetched**. This is labelled in the
   code as "the IDM way" (`src/app.rs:10327`).
3. **`BrowserSettings::ask_before_download = true` does not save you**, because the extension
   capture path computes
   `start_now = auto_start && (!ask || start_while_asking)` → `true && (false || true) = true`
   (`src/app.rs:4812`).

And the extension side takes the browser's download over **immediately and silently**:
`onDownloadCreated` pauses and cancels the browser's copy, then enqueues the capture
(`extension-v2/shared/background.js:162-197`) — with `autoCapture: true` by default
(`core.js:152`). No prompt on either side.

**Status: fixed on `arena/fe3056df-flowget`** (PR #9). The three defaults are replaced by one
explicit switch, `Prefs::auto_start_captures`, which is **off** by default; `Status::PendingApproval`
exists and is the only state the engine refuses; the extension holds the browser's copy instead
of cancelling it and gives it back when the answer is no. What follows is the audit as it was
written, kept so the reasoning stays in the record.

**There *was* no `PendingApproval` state in the model.** The states were
`Queued/Downloading/Paused/Complete/Error` (`model.rs` `Status`), so "approval" could not even be
represented except as a `Paused` row — which is what an unapproved download used to look like.

**Minimal, behaviour‑only remediation (does not need PHASE 2) — implemented:**

- `auto_start: false` and `start_while_asking: false` for *captured* rows (a new `source`
  field: `manual | chrome | firefox | watch | scheduler | cli | api`), while manual adds keep
  the current behaviour.
- A `PendingApproval` status + a **Pending Approval** screen (it is already one of your 20
  requested screens).
- The extension sends the capture **without** taking over the browser's download until the
  app answers `approved` (or the user has a trusted rule for that host) — the protocol already
  has a `"rejected"` field (`app.rs:4770`), so the contract has half the shape.
- An audit line per capture in `browser.log` with origin, host, size, and the decision.

I recommend doing §5 **before** any crate split: it is the only item on this list that
changes what the program does to your machine, and it is small.

---

## 6. Proposed target architecture (for PHASE 2 — to be approved, not built)

```
flowget/
  crates/
    flowget-domain/        Download, Status (with PendingApproval), Source, Priority,
                           Category, errors, queue rules, validation. No I/O.
    flowget-engine/        the transport: HTTP/2 (reqwest), segmented+dynamic, resume+If-Range,
                           HLS/DASH, FTP, checksums, limits. Depends on domain only.
    flowget-application/   StartDownload / Pause / Resume / Cancel / Retry / Approve / Reject,
                           queues, scheduler, categories, lifecycle, authorization.
    flowget-infrastructure/ SQLite or JSON state, filesystem, logging, config, update.
    flowget-security/      token/CORS/IPC auth, URL validation, redirect policy,
                           redaction, temp files, filename sanitization.
    flowget-integrations/  extension bridge (WS + native host), yt-dlp, ffmpeg, torrent.
    flowget-api/           the command/event contract (serde) — the ONLY thing the UI imports.
  app/                     egui shell (or Tauri+React, §7) — imports flowget-api only.
  extension/               chrome + firefox from shared/ (unchanged)
  installer/               unchanged
```

**The rule that makes it real:** `app/Cargo.toml` may depend on `flowget-api` and nothing else
from `crates/`. A CI job (`cargo tree -p flowget-app --depth 1`) fails if `flowget-engine`
appears. That is the boundary, enforced by the build, not by discipline.

---

## 7. Frontend framework: the honest comparison you asked for

| Criterion | Keep egui (modularized) | Tauri 2 + React (Prism's stack) |
|---|---|---|
| Rewrite cost | **Low**: `app.rs` split into modules, no new runtime | **Very high**: 15 458 lines of UI rewritten, plus a language |
| Binary size / memory | **~11 MB exe, no WebView** | + WebView2 dependency, ~2–6 MB shell |
| Startup | **instant** | WebView cold start |
| Native integration | already done (tray, icons, Power, sounds, single instance) | same, via plugins |
| i18n + RTL | already 4 locales (with the Arabic caveat) | better shaping via the browser |
| Accessibility | egui is weak | **Web is better** |
| Design ceiling | good but hand‑painted | **much higher** (CSS, motion, virtual list) |
| Testability of the UI | poor (no DOM, draw‑code) | **good** (component tests) |
| Risk to the engine | none | none |
| Team/iteration | one Rust language | Rust + TS |

**Recommendation: keep egui for this migration, and put the boundary in place first.** Reasons,
in order: (1) the boundary (`flowget-api` + command/events) is what makes a later Tauri port
possible at all — it is *the same work* whether or not you switch frameworks; (2) rewriting the
UI now would double a migration that already touches the engine; (3) FlowGet's installer, tray,
sounds and i18n are Windows‑native features a WebView rewrite would have to re‑earn.
**Re‑visit Tauri after the split, with the UI already behind `flowget-api`: it becomes a
2–3 week swap instead of a project.** This is a recommendation, not a decision — PHASE 2 waits
for your call.

---

## 8. Migration table (PHASE 3 preview — one line per current file)

| File | Lines | Decision | Destination |
|---|---|---|---|
| `model.rs` | 2 091 | **SPLIT** | `domain/` (Download, Status+`PendingApproval`, Category, Prefs) + `infrastructure/state` |
| `engine.rs` | 5 182 | **KEEP, port** | `flowget-engine` (ureq → reqwest/tokio; +dynamic split, If‑Range) |
| `hls.rs` | 298 | **KEEP** | `flowget-engine/media` |
| `transfer.rs` | 298 | **KEEP** | `flowget-engine` |
| `app.rs` | 15 458 | **SPLIT** | `app/ui/*` (rows, dialogs, prefs pages, dashboard) + `flowget-application` (handle_command) |
| `design.rs` | 1 150 | **MOVE** | `app-ui-design` (no logic) |
| `i18n.rs` | 674 | **KEEP** | `app/i18n` |
| `api.rs` | 446 | **KEEP** | `flowget-api` (server) + `flowget-api` (contract) |
| ~~`ws.rs`~~ | ~~449~~ | **removed** (opt-in, no user) | — |
| `ipc.rs` | 553 | **REFACTOR** | `flowget-integrations/bridge` (one transport) |
| `native_host.rs` | 425 | **KEEP** | `flowget-integrations/host` |
| `tools.rs` | 616 | **KEEP** | `flowget-integrations/tools` |
| `torrent.rs` | 122 | **KEEP** | `flowget-integrations/torrent` |
| `media_merge.rs` | 189 | **KEEP** | `flowget-engine/media` or integrations |
| `cli.rs` | 435 | **KEEP** | `flowget-api/cli` |
| `update.rs` | 301 | **KEEP** | `flowget-infrastructure/update` |
| `inbox.rs`, `toast.rs`, `thumbs.rs`, `logo.rs`, `power.rs`, `sound.rs`, `whats_new.rs` | 1 105 | **KEEP** | `app/` (UI-side) |
| `main.rs` | 1 031 | **REFACTOR** | thin shell: wires api + app |
| `installer/` | 1 290 | **KEEP** | unchanged |
| `extension-v2/` | — | **KEEP** | + the §5 approval flow |

No **REMOVE** without your approval, and nothing is deleted in this phase.

---

## 9. Security audit (what matters for the new boundary)

| Finding | Where | Severity | Plan |
|---|---|---|---|
| **Downloads start without approval** | §5 | **High (your complaint)** | `PendingApproval` + `auto_start=false` for captures |
| ~~WS has no auth~~ | the WebSocket is gone: nothing listens on 1002 | ok | — (verified) |
| HTTP API token constant‑time? | `api.rs:300` compares `==` | low | crypto compare in `flowget-security` |
| Token file permissions | `bridge.token` written with default ACL | medium | user‑only ACL on Windows |
| Redirects may carry `Authorization` cross‑origin | `engine.rs` strips Cookie on redirect, not Auth | **medium** | policy in `flowget-security` (same‑host only) |
| `gh auth token` copy | **removed** 2026‑12‑05 | — | done |
| Logs can carry URLs with tokens | `browser.log`, engine messages | medium | redaction in `flowget-security` |
| Extension `<all_urls>` + `cookies` | `chrome/manifest.json` | medium (store rejection risk) | `optional_host_permissions` |
| ZIP path traversal | tested (`model.rs:1983`) | ok | keep the test |
| Unsafe | 9 blocks, all Win32 | ok | keep |

---

## 10. Testing strategy (what the split buys)

Today: 162 unit tests, all in one crate, engine tests spin their own `TcpListener` inline.
After the split, add what Prism has and FlowGet lacks:

1. **`flowget-testserver`** (adopted from Prism, MIT): throttle, drop mid‑stream, no‑Range,
   redirect, auth, connection limit — **one server, one test per scenario** from your list.
2. **Domain tests** without I/O (statuses, `PendingApproval` transitions, queue rules).
3. **Application tests**: `Approve`/`Reject`, scheduler not starting pending rows, restart not
   resuming pending ones. (§5 test cases 1–8 become *possible*.)
4. **Engine contract tests** against the test server: HTTP/2, If‑Range reopen, dynamic split.
5. **Security tests**: cross‑origin redirect headers, token compare, redaction.
6. **A boundary test**: `cargo tree -p flowget-app` must not contain `flowget-engine` (§6).

---

## 11. Roadmap (each step ends green and shippable)

| Step | Work | Ends when |
|---|---|---|
| 0 | ✅ **§5 approval flow** (status + screen + extension handshake + audit) | done: a click never starts a download; tests 1–8 pass |
| 1 | ✅ `flowget-domain` extracted from `model.rs` (pure types, no I/O) | done: 0 files import `app::`; 34 domain tests |
| 2 | ✅ `flowget-engine` crate: `engine.rs`+`hls.rs`+`transfer.rs`+`tools.rs`+`media_merge.rs`+`torrent.rs` | done: the engine's 121 tests run in the new crate; `backend` job builds it on Linux with no window in `cargo tree` |
| 3 | `flowget-application`: `handle_command` + queue/scheduler out of `app.rs` | app.rs < 10 k lines |
| 4 | `flowget-api`: command/event enum, app talks only through it | `cargo tree` boundary test |
| 5 | Transport upgrade: ureq → reqwest/tokio, HTTP/2, dynamic split, If‑Range, FTP | the §3 table flips |
| 6 | UI split (`app/ui/dialogs.rs`, `rows.rs`, `prefs/*.rs`) | no function > 300 lines |
| 7 | (decision) Tauri/React, with the boundary already in place | — |

---

## 12. What I need from you to start PHASE 2

1. **Approve this audit** (or correct it).
2. **The §5 fix: now, or as step 0 of the migration?** (I recommend now — it is small and it is
   the behaviour you complained about.)
3. **Frontend:** keep egui for the migration (my recommendation) or plan Tauri (§7)?
4. **Database:** keep the JSON state file (works, atomic) or move to SQLite like Prism (§2)?
   *Recommendation: keep JSON until the engine is a crate; revisit at step 5.*

No source file is touched until you answer these. After approval, PHASE 2 delivers the
architecture diagram, the crate APIs (`pub use` surfaces), the command/event schema, and the
file‑by‑file migration plan — again without code.
