# FlowGet — Proposed Architecture

> Read-only design document. No production code was changed.
> Every "exists" claim refers to commit `aa961e3`; every "proposed" item is
> labelled as such.

---

## 1. Principles

1. **The engine is a library, not a process.** `flowget-engine` downloads; it
   knows nothing about users, windows or approvals. It stays.
2. **The rules crate is the policy layer.** No Tauri, no clock, no I/O beyond
   what a test injects. Queue policy, approval policy and security policy live
   here, where `cargo test -p flowget-rules` can prove them.
3. **The shell is thin.** `app/src-tauri` translates IPC into rules calls. If a
   function in `src-tauri` contains a policy decision, it is in the wrong crate.
4. **The UI is a client.** It holds a typed mirror of the backend state and
   never invents a value.
5. **One vocabulary for status.** Nine states, defined once in `rules`, mirrored
   in `types.ts` (generated later, see §6).

---

## 2. Crate and module map

### 2.1 What exists

```
flowget-engine         engine.rs hls.rs torrent.rs media_merge.rs tools.rs transfer.rs
   ▲                        ▲
   │                        │ (legacy only)
flowget-domain         model.rs i18n.rs                         src/ (legacy egui app)
   ▲                        ▲                                   api, cli, ipc, inbox,
   │                        │                                   native_host, tray, setup…
flowget-rules          model.rs store.rs
   ▲
flowget-desktop        commands.rs commands_api.rs service.rs lib.rs tray.rs
   ▲
React app/src          types.ts api.ts store.ts views/ components/
```

### 2.2 Proposed (target)

```
flowget-engine      (unchanged; gains nothing)
flowget-domain      (unchanged; `Status` deprecated in favour of rules::Status)
flowget-rules       + queue.rs + policy.rs + token.rs + security.rs
flowget-desktop     commands_api (bodies) · service (adapter) · ticker · events
                    native_host (new, replaces the legacy one for the new app)
React               + contracts generated from Rust
```

New files, each with a single responsibility:

| File | Responsibility | Phase |
|---|---|---|
| `rules/src/token.rs` | `AuthorizedToken`, issuance, expiry, single-use | P0 (Prompt 01) |
| `rules/src/queue.rs` | queue definitions, ordering, concurrency slots | P2 (Prompt 06) |
| `rules/src/policy.rs` | URL policy: scheme, host, private IP, redirect rules | P1 (Prompt 09) |
| `src-tauri/src/ticker.rs` | the 250 ms reconciler task | P0 |
| `src-tauri/src/events.rs` | the one typed emitter | P0 |
| `src-tauri/src/native_host.rs` | native messaging host for the Tauri app | P3 (Prompt 05) |

**No file above exists today.** That is deliberate: this document does not
describe code that is not there.

---

## 3. Download lifecycle

### 3.1 The state machine (implemented — `rules/src/model.rs:27`)

```
                 ┌─────────────── Cancelled ◀── reject
                 │                    ▲
PendingApproval ─┴─ approve ─▶ Queued ─┴─ cancel
                                 │
                                 ▼
                              Starting ──▶ Downloading ──▶ Verifying ──▶ Completed
                                 │              │              │
                                 ▼              ▼              ▼
                               Failed ◀────────┴──────────────┘
                                 │
                          retry: Queued
              Paused ◀──────────┴───▶ Queued / Starting
```

Properties the table in `can_move_to` guarantees, verified by reading:

- `PendingApproval` has **no** outgoing edge except approve/reject.
- `Downloading → Completed` is impossible; `Verifying` is mandatory.
- `Failed → Queued|Starting` only (a failure is retryable, a cancel is not).
- Nothing moves out of `Completed` or `Cancelled`.

**Gaps in this phase:**

| Gap | Why it matters | Fix |
|---|---|---|
| `Paused → Verifying` allowed but never produced | a pause at the join point could skip a hash | document as “not emitted by the engine” or remove |
| No `Retrying` state | a retry with backoff shows `Queued` while the engine backs off | add later, when backoff is exposed |
| `Queued → Paused` allowed | a row that never started can be “paused”: harmless but odd | keep, document |
| Transition table has no test that **every** pair is covered | a new variant would silently default to refused | property test over the 9×9 matrix |

### 3.2 Who drives the machine

| Transition | Driver | Today |
|---|---|---|
| capture → `PendingApproval` | `add_download` / `add_capture` | implemented, UI does not call it |
| `PendingApproval → Queued` | `approve` | implemented, tested |
| `Queued → Starting` | `start` | implemented, tested |
| `Starting → Downloading` | **the ticker** | **missing** |
| `Downloading → Verifying` | the ticker | **missing** |
| `Verifying → Completed|Failed` | the ticker + disk check | **missing** |
| cancel/pause | `cancel`/`pause` commands | implemented, half tested |

**The ticker is the keystone.** Without it, five of seven rows never happen in
the shipped build.

---

## 4. Approval lifecycle (proposed target)

The brief's invariant: *no download may start without explicit user
authorization, from any source.*

```
 source            who issues              token?            result
 ─────────────────────────────────────────────────────────────────────
 manual URL        approve() (the button)  YES                Queued → start
 browser capture   approve() only          YES                Queued → start
 CLI               a user-granted policy   YES (bound to src) Queued
 MCP/AI            request only            NEVER              PendingApproval
 scheduler         policy + explicit opt-in YES (policy id)   Queued
 API               same as CLI             YES                Queued
 watch folder      capture only            NO                 PendingApproval
```

### 4.1 The token (not implemented)

```rust
// rules/src/token.rs — proposed
pub struct AuthorizedToken {
    id: DownloadId,          // bound to the row
    source: Source,          // bound to the origin
    issued_at: Instant,      // expiry
    nonce: u64,              // single use
}
impl Store {
    pub fn issue_token(&self, id: &DownloadId, source: Source) -> Option<AuthorizedToken>;
    // refuses if the row is not Queued, or the source is not permitted to start
    pub fn consume(&self, token: AuthorizedToken) -> Result<(), AuthError>;
    // refuses replay (nonce remembered), expiry (TTL), wrong id
}
```

`DownloadService::start` takes `&AuthorizedToken` and **cannot be called
without one**. That is the difference between a convention and an invariant.

**Test that must fail before the token lands:**
`the_service_cannot_be_started_without_a_token` — it cannot be written today,
which is the proof the token is missing.

### 4.2 Where the gate is checked

In the target, **four places, each for a different reason**:

1. `Store::transition` — the row may not *be* `Starting` from
   `PendingApproval`. (exists)
2. `Store::issue_token` — only an approved row yields a token. (new)
3. `DownloadService::start(token)` — the engine door. (new)
4. `Store::reconcile` — a row may not *leave* `PendingApproval` by the ticker.
   (exists)

Today only 1 and 4 exist. 1 is bypassable by calling `service.start` directly;
4 is not a gate because the ticker does not create rows.

---

## 5. IPC contract

### 5.1 Command table (exists — `commands.rs`, 13 commands)

| Command | Args | Returns | Backed by `commands_api` |
|---|---|---|---|
| `bootstrap` | — | `Bootstrap` | yes |
| `get_downloads` | — | `Download[]` | yes |
| `start_items` | `ids` | `()` | yes |
| `pause_items` | `ids` | `()` | yes |
| `resume_items` | `ids` | `()` | yes |
| `cancel_items` | `ids` | `()` | yes |
| `retry_items` | `ids` | `()` | yes |
| `approve_items` | `ids` | `()` | yes |
| `reject_items` | `ids` | `()` | yes |
| `delete_items` | `ids, deleteFile?` | `()` | yes |
| `update_settings` | `patch` | `Settings` | yes — **wrong type (H3)** |
| `reveal_path` | `path` | `()` | **no** (no-op) |
| `add_download` | `url, source, name?` | `Download` | yes — **UI never calls it** |

Missing for the roadmap: `get_download_details`, `get_statistics` (stats ride
in `bootstrap`), `get_application_status`, `add_capture` (separate from
`add_download`).

### 5.2 Error mapping

Today every command returns `Result<T, String>`. That is workable but it means
the UI cannot distinguish "validation refused" from "engine failed" from
"internal". Proposed: a tagged error —

```ts
type CoreError =
  | { kind: "validation"; field: string; message: string }
  | { kind: "unauthorized"; message: string }
  | { kind: "engine"; message: string }
  | { kind: "io"; path: string; message: string };
```

with a single `From<AppError> for CoreError` in `src-tauri`. **P1**, once the
ticker exists — changing the error type before the IPC test exists means
negotiating the contract twice.

### 5.3 Events (proposed, absent today)

One channel, `core`, typed as `CoreEvent` (the TS type already exists in
`types.ts` and is **never emitted**):

| Event | When | Payload |
|---|---|---|
| `updated` | any row changed | the row, not the list (avoid 1 MB payloads) |
| `stats` | every tick, if changed | `Stats` |
| `settings` | settings saved | `Settings` |
| `toast` | a failure the user must see | level + message |

`updated` carrying a **row** rather than the list is a deliberate change from
the current TS shape; the store merges by id. This keeps a 1 000-row history
from crossing the IPC boundary 4×/s.

---

## 6. The typed contract, generated

Today `types.ts` is hand-written (17 fields, matches — for now). Proposed:

- `ts-rs` derive on `rules` types → `app/src/lib/generated.ts`;
- `npm run typecheck` fails when Rust and TS disagree;
- CI gains a check that regenerating produces no diff.

Alternative: `specta` + `tauri-specta` (generates the command table too).
Both MIT. **Blocked on the IPC test**, which is what proves the generated
contract is the one dispatch uses.

---

## 7. Database schema (proposed — no DB exists)

SQLite via `rusqlite` (MIT) or `tauri-plugin-sql` (MIT/Apache). Schema sketch,
every table justified by a prompt requirement:

```sql
CREATE TABLE downloads (
  id TEXT PRIMARY KEY, name TEXT, url TEXT, save_dir TEXT,
  size INTEGER, downloaded INTEGER, status TEXT NOT NULL,
  source TEXT NOT NULL, category TEXT, queue_id TEXT,
  added_at INTEGER, finished_at INTEGER, error TEXT,
  sha256_expected TEXT, sha256_actual TEXT,
  etag TEXT, last_modified TEXT,           -- resume validation
  selection TEXT                            -- torrent file selection, nullable
);
CREATE TABLE queues   (id TEXT PRIMARY KEY, name TEXT, priority INTEGER,
                       max_active INTEGER, speed_limit INTEGER);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE captures (id TEXT PRIMARY KEY, url TEXT, source TEXT,
                       page_url TEXT, referrer TEXT, mime TEXT,
                       size INTEGER, captured_at INTEGER, state TEXT);
CREATE TABLE audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL,
  kind TEXT NOT NULL,               -- approval|start|pause|cancel|settings|security
  download_id TEXT, source TEXT, detail TEXT
);
CREATE TABLE schedules(id TEXT PRIMARY KEY, queue_id TEXT, cron TEXT,
                       from_at INTEGER, to_at INTEGER, enabled INTEGER);
CREATE TABLE parts    (download_id TEXT, index INTEGER, bytes INTEGER,
                       path TEXT, PRIMARY KEY(download_id, index));
```

Rules:

1. **Never touch the legacy `state.json`.** The new DB is
   `<app_config>/flowget.db`; the legacy file stays where it is, and the legacy
   app keeps working (rollback).
2. **Migrations are numbered and forward-only**; a failed migration rolls back
   the transaction and the app refuses to start rather than run on a half schema.
3. **`audit` is append-only.** Deleting a row is a bug, not a feature.

Recovery on start:

1. read rows; any row in `Starting|Downloading|Verifying` → `Paused` with
   `error = "interrupted by a shutdown"`;
2. validate the destination file exists and the size matches the parts;
3. **never** auto-start; a recovered `Queued` row waits for a tick, and the
   policy decides whether the tick may start it (default: needs a token).

---

## 8. Browser integration architecture (proposed)

The brief fixes the shape; the current code does something else.

### 8.1 Target

```
Browser extension (connector)          FlowGet desktop app
┌──────────────────────┐               ┌──────────────────────────────┐
│ context menu, capture │  native msg  │ native host (flowget-desktop  │
│ no downloads.* writes │ ───────────▶ │  --native-host, stdio)        │
│ no cookies            │   framed JSON │        │                      │
│ <all_urls> → per-site │ ◀─────────── │        ▼                      │
└──────────────────────┘   decision     │ Store::add_capture            │
                                        │   → PendingApproval           │
                                        │   → user approves in the UI   │
                                        └──────────────────────────────┘
```

### 8.2 Migration from what exists

| Today | Target | Why |
|---|---|---|
| `chrome.downloads.pause/cancel/resume` | the extension asks the app; the app answers `take|leave`; the extension cancels only on `take`, resumes on `leave` | the extension must not manage downloads |
| `cookies` permission | removed unless a documented feature needs it | D2 |
| `<all_urls>` content script | `activeTab` + context menu + optional per-site user grants | D2 |
| `webRequest` interception | behind an explicit setting; using `chrome.downloads.onCreated` only (no request-body interception) | least privilege |
| host `com.flowget.host` → legacy exe | same host id, new manifest pointing at `flowget-desktop.exe --native-host` | do not change the extension ID (standing rule) |

**The host id must not change**, or every existing install breaks. The manifest
path changes; the id stays.

### 8.3 Protocol (proposed)

```json
// extension → app
{ "v": 1, "id": "c-8f2a", "kind": "capture",
  "url": "...", "referrer": "...", "pageUrl": "...",
  "mime": "...", "size": 1234, "filename": "...",
  "browser": "chrome", "ts": 1765000000 }
// app → extension
{ "v": 1, "id": "c-8f2a", "decision": "take" | "leave",
  "reason": "queued_for_approval" | "duplicate" | "unsupported" | "app_busy" }
```

Limits (all proposed, none exist): 1 MiB frame cap, 5 s decision timeout
→ `leave`, schema validation before any field is read, correlation id echoed.

---

## 9. Security architecture

Detailed in `FLOWGET-SECURITY-AUDIT.md`. The shape:

```
            ┌─ URL policy (scheme, host, port) ─┐
request ───▶│ resolves? private IP? redirect?   │──▶ allowed ──▶ engine
            └───────────────────────────────────┘        │
                                                         ▼
                                             destination policy (path,
                                             free space, overwrite)
                                                         │
                                                         ▼
                                             archive policy (limits)
                                                         │
                                                         ▼
                                             verification (sha256, size)
```

The one rule: **the IP is validated at connect time**, not at URL parse time.
In Rust with `ureq`, that means resolving, checking, then connecting to the
resolved address — or accepting the TOCTOU and documenting it. This audit
recommends the former and marks it **P1 security, before any release**.

---

## 10. Plugin architecture (proposed, P5)

Not designed in detail here, deliberately: a plugin system before a working
core is architecture theatre. The constraints that *are* fixed:

- plugins declare capabilities in a manifest (no ambient authority);
- no native code inside the process: external processes or WASM only;
- a plugin can **request** a download, never **authorize** one;
- the permission model is per-capability and user-visible, like the extension's.

---

## 11. What stays, what changes, what goes

| | Decision |
|---|---|
| `engine/` | **stays**, no rewrite; gains only the SSRF hook at connect time |
| `domain/` | stays; `Status` marked legacy, mapped once in `service.rs` |
| `src/` (legacy) | **stays as rollback**; no new features; not deleted without a written report |
| `app/` | the target; gains ticker, events, token, SQLite |
| `extension-v2/` | stays as the connector; permissions reduced, download-driving removed |
| `.reference/prism` | not tracked, not built; reference only |

---

## 12. Sequencing

The roadmap in `MASTER-IMPLEMENTATION-ROADMAP.md` orders the work by
**dependency**, not by ambition:

```
ticker → events → token → settings+addurl → IPC test
   → pause/resume/cancel → SQLite+recovery → queue+scheduler
   → browser center → security center → engine advanced
   → video → torrent → CLI/MCP/AI → plugins → release
```

Each arrow is a test that fails before the next step starts.
