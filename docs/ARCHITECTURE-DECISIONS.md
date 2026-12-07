# FlowGet — Architecture Decision Records

> Append-only. A decision that is reversed is marked **superseded**, not deleted.
> Each record: context, decision, consequences, status.

---

## ADR-001 — The engine is a library and is not replaced

**Context.** `flowget-engine` is ~6 900 lines with 65 tests, in production since
v0.5.0. The brief forbids a blind replacement.

**Decision.** Keep it. It gains exactly one thing: a hook at connect time for
the URL/IP policy (ADR-006). No rewrite, no fork.

**Consequences.** The app inherits an engine whose options are not all
reachable; `EngineOptions::default()` must be fed from settings (P1). The
engine's `Status` vocabulary stays, and is mapped once (ADR-004).

**Status.** Accepted.

---

## ADR-002 — `app/rules` is the policy layer

**Context.** Policy decisions were spread across `src-tauri` and the legacy app.

**Decision.** Every rule that can be tested without a window lives in
`app/rules` (no Tauri types, no clock, no I/O beyond injected paths).
Queues, schedules, tokens and URL policy go there.

**Consequences.** A behaviour in `src-tauri` that refuses something must call
`rules`; if it does the check itself, it is a bug to move later. The crate's
`cargo test` runs without a webview, which is what makes the state machine
provable.

**Status.** Accepted.

---

## ADR-003 — One status enum crosses IPC: the nine-state one

**Context.** `domain::Status` (6 variants) and `rules::Status` (9) coexist. The
gate is fed `domain::Status::Queued` as a literal (`commands_api.rs:59`).

**Decision.** `rules::Status` is the app vocabulary and the only one in
`types.ts` and IPC payloads. `domain::Status` is the engine's, deprecated for
app use, and mapped in exactly one function in `service.rs` with an exhaustive
match and a test per variant.

**Consequences.** The literal disappears with the `AuthorizedToken` (ADR-005).
Until then, the mismatch is documented as Finding S3.

**Status.** Accepted, migration pending (phase C).

---

## ADR-004 — The token, not the transition, is the invariant

**Context.** `Store::transition` refuses `PendingApproval → Starting`, which is
real. But `DownloadService::start` is public and unchecked; the second gate
(`authorize`) is handed a constant.

**Decision.** A `AuthorizedToken` (bound to id + source, with expiry and a
single-use nonce) is issued only by the approval path and consumed by
`service.start`. The unchecked variant becomes `pub(crate)`.

**Consequences.** "No download without authorization" becomes a type-level
guarantee rather than a convention. Every source — manual, browser, CLI, MCP,
scheduler — goes through the same issuance.

**Status.** Accepted, not implemented (phase C). Cannot be called done without
`the_service_cannot_be_started_without_a_token`.

---

## ADR-005 — The extension is a connector; the app owns downloads

**Context.** `extension-v2` calls `chrome.downloads.pause/cancel/resume` and
requests `cookies` + `<all_urls>` (against D2).

**Decision.** The extension captures and asks; the app decides. It cancels a
browser download only after the app answers `take`, and resumes it on `leave`.
Permissions are reduced to `activeTab` + context menu + optional per-site
grants; `cookies` is removed unless a documented feature needs it.

**Consequences.** User-visible behaviour is unchanged (a reject never loses the
file). The host id `com.flowget.host` **does not change** — only the manifest
path, when the Tauri app grows a native host.

**Status.** Accepted, implementation in phases J and N.

---

## ADR-006 — The IP is validated at connect time

**Context.** A URL allowlist at parse time does not stop DNS rebinding or a
redirect to `169.254.169.254`.

**Decision.** Resolve, check every address against a deny list, connect to the
validated address (not the hostname again), and re-check on every redirect hop
with a hop cap. `localhost` is allowed only via an explicit user setting.

**Consequences.** The engine needs one hook and one `RedirectPolicy`; the probe
and the transfer must share it. Tests need a controllable resolver.

**Status.** Accepted, implementation in phase G.

---

## ADR-007 — SQLite, forward-only, never `state.json`

**Context.** The new app has no persistence; the legacy app owns `state.json`.

**Decision.** A new database at `<app_config>/flowget.db`, numbered
forward-only migrations in a transaction, refusal to start on a failed
migration. `state.json` is never read, written or migrated; the legacy app
keeps working as the rollback.

**Consequences.** No migration data-loss risk exists, because nothing is
migrated. Recovery on start pauses interrupted rows and never auto-starts.

**Status.** Accepted, implementation in phase K.

---

## ADR-008 — A phase is done when its exit test fails on the parent

**Context.** PR #29 shipped `reconcile_once` with no caller; the tests were
green because the test loop called it. That is how a green suite can describe
an app that does not work.

**Decision.** Every phase names one exit test; the report shows it failing on
the parent commit and passing on the phase commit, with the CI run id.

**Consequences.** Slow, and it is the only process that has caught the
L2-vs-L3 confusion to date.

**Status.** Accepted and in force.
