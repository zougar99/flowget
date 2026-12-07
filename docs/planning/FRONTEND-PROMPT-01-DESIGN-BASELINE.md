# Frontend Prompt 01 — Premium desktop design baseline

**Status: provisional GO for planning; final human review pending.** This frontend prompt is distinct from Master Pack Prompt 01. No production implementation, push, PR update, merge, or automatic transition to Frontend Prompts 02–05 or Master Prompt 06 is authorized. A2, S19, Authorization and Real Tauri IPC remain separate STOP gates. Source evidence baseline: `05c5da51ca47562d11ed5ee043ea304642f2af87`; this identifies the examined source snapshot, not the current document commit. Proposed controls, metrics, snapshots and capabilities below are not claims of current functionality or completed tests.

## 1. Existing frontend and backend boundaries

React + TypeScript screens use `app/src/lib/store.ts` and `api.ts` to call registered Tauri wrappers, which delegate to `commands_api`, rules and the Rust engine. `app/src-tauri/src/lib.rs:433-447` registers commands; `app/src/lib/api.ts:17-40,46-58` contains invoke and `core` listener paths. Source existence is not proof of real registered dispatch, event delivery or backend security.

- `app/src/App.tsx:122-132`: Add URL currently shows a toast, not a verified end-to-end workflow. The existing backend may create a Queued manual row (`app/rules/src/model.rs:62-70`); Queued is not authorization.
- `app/src-tauri/src/service.rs:177-184` starts an engine task without receiving an authorized capability. This is a service-level observation, not proof of external IPC reachability. The central policy and all execution entry points need separately approved verification.
- `app/src-tauri/src/commands_api.rs:81-107` uses `forget` in resume/cancel; S19 writer ownership remains unproven.
- `app/src/views/Sidebar.tsx:45-54` displays literal browser connection labels. `app/rules/src/store.rs:71-79,212-223` supplies fixed engine/free-disk fields. They are not verified telemetry.
- `app/src/views/Dashboard.tsx:10-21,29-36` can substitute zero for missing statistics. Unknown must not be represented as a measured zero.
- `api.ts:56` accepts a TypeScript `Partial<Settings>`, whereas `commands.rs:67-69` accepts Rust `Settings`; serialization and save behavior require real IPC verification. Tauri `App::new` uses an empty store (`app/src-tauri/src/lib.rs:72-86`); durable restart state is unproven.

## 2. Proposed design and screen map

Retain FlowGet / DeveloApp identity, React + TypeScript + Tauri 2 and the existing Rust engine. Proposed dark palette: near-black `#0B1018`, graphite `#151C27`, border `#283343`, electric blue `#3184F7` and restrained cyan `#36C5D7`. Green denotes verified healthy/completed only; red denotes error/destructive actions. Contrast, typography, RTL, zoom, keyboard and screen-reader behavior need testing; these color values are not accessibility evidence. Avoid pixel-copying the references, excessive neon and decorative controls.

Desktop shell: sidebar, titlebar/search, content workspace and optional details drawer. Destinations include Overview, All, Smart Inbox, Active, Queued, Completed, Failed, Paused, Categories, Browser Center, Settings and Security. Future modules are hidden or clearly unavailable, pending review. No new Browser Center, queue, security or other backend workflow is authorized by this design.

Concept-only mockups previously generated: `design/flowget-frontend-concept.png`, `design/flowget-library-concept.png`, `design/flowget-smart-inbox-concept.png`. They are not running application screenshots or evidence that any displayed capability works. Compare the five-screen POC and legacy `flowget.exe` before any parity claim; that comparison is still owed.

### Components

Proposed `AppShell`, `Sidebar`, `Topbar`, `BackendStatus`, `Overview`, `DownloadTable`, `DownloadDetailsDrawer`, `SmartInbox`, `RequestReview`, `StatusBadge`, `DataFreshness`, `ProgressIndicator`, `LoadingState`, `EmptyState`, `ErrorState` and `ConfirmationDialog`. Audit and reuse existing `Brand.tsx`, `Icons.tsx`, `DownloadRow.tsx`, `Toasts.tsx` and design tokens where appropriate. Screens use typed view models and intents; backend remains authoritative. Unknown/stale capabilities disable risky actions, but neither button state nor a cached capability is authorization.

## 3. Overview metrics: source, timestamp and stale semantics

All entries in this table are **target contracts**, not current verified telemetry. Snapshots and events must identify source and observation/measurement timestamp; the UI shows last verified update, not client animation time. Choose a freshness threshold per metric in an independently reviewed backend/event contract; no arbitrary TTL is established by this plan. On missing/invalid timestamp, unknown source, disconnect, incompatible version or exceeded threshold, show `—` / `Unavailable` or a clearly labelled last-known stale value and time; do not render stale data as live, zero or healthy. Refresh on startup, reconnect and event gaps from an authoritative backend snapshot. An event is a notification, not independent proof of current state.

| Metric / view | Proposed authoritative source | Time and interpretation / current gate |
| --- | --- | --- |
| Active downloads | Engine-confirmed running tasks joined to backend snapshot by task identity. | **Active means engine-confirmed executing**, not Queued, PendingApproval or merely Starting. Display count only with fresh confirmed task state; source and event delivery currently unverified. |
| Pending approvals | Backend snapshot of actual pending requests. | Count is snapshot-scoped, not proof of durable inbox; show last verified snapshot time. |
| Completed / failed | Backend lifecycle records; Completed requires validated output. | Snapshot scope and retention must be disclosed; current Tauri completion checks existence (`app/src-tauri/src/lib.rs:226-242`), not proven size/hash integrity. |
| Current total speed | Aggregate actual engine measurements for confirmed active tasks. | Measurement window and timestamp required; do not sum stale or absent readings as zero. |
| Recent activity / chart | Backend events or persisted history with ordering, scope and timestamps. | No fabricated activity points; unavailable until event delivery, completeness and persistence are proven. |
| Storage available | Measured free space for the actual relevant destination. | Source/path and measurement time required; fixed `free_disk` is not valid telemetry. |
| Engine / browser health | Verified backend/process/connector health observation. | Installation or static label is not connection or health; unknown/stale is neutral. |

## 4. Actions, bulk behavior and approval

The table describes **proposed UI treatment**, not permission to enable existing controls. Until relevant backend authorization, A2/S19 and real IPC gates are independently met, all risky actions remain unavailable. `app/src-tauri/src/commands_api.rs:38-65,69-131` shows array-based commands, but array inputs are not evidence of atomicity or per-item outcomes.

| Action | Proposed selection and result contract | Current gate |
| --- | --- | --- |
| Review / inspect | Single request or row; read-only details from a fresh snapshot. | Missing fields show unavailable; actual IPC unverified. |
| Approve | Single request by default. Request an explicit user decision bound to its exact request version; backend returns an explicit result. | Existing `approve` calls `start` under D1 (`commands_api.rs:116-127`), so **a separate Approve-only action is not currently supported by this path**. Do not wire or label it as separate until a separately approved backend contract exists. |
| Start / Approve & Start | Single request by default; a combined **Approve & Start** control may be designed under D1, but must disclose that approval requests a start. Approved, Authorized and Started are distinct backend outcomes. | Existing command is not proof of central authorization. Disable until approved request binding, service-level enforcement and actual execution outcome are verified. |
| Reject | Single request by default with clear consequence and explicit backend result. | Current reject maps to Cancelled (`commands_api.rs:130-131`); no separate persisted Rejected claim. |
| Pause / resume / cancel / retry | Single row first; selection and state checked per row. Confirm cancel where consequential. | S19/A2/authorization and real dispatch remain STOP. Retry currently changes state to Queued; do not claim a completed retry. |
| Remove | Single record only by default; clear that file deletion is separate. | `commands_api.rs:134-141` rejects `delete_file=true`; no fake file deletion. |
| Bulk actions | Future, only where a verified backend contract returns an explicit outcome **for each item**, with confirmation for consequential actions and per-item policy validation. | Existing array commands have no demonstrated per-item result contract. If partial failure or timeout is ambiguous, report successes/failures/unknown only as confirmed, refresh authoritative state, never claim all succeeded or blindly retry side effects. Disable bulk until proven. |

Capture, queueing, a row status, button visibility, previous approval or cached capability never authorize execution. Before approval show the exact request and security-relevant options. Any security-relevant mutation invalidates the prior approval and requires new explicit approval. Backend atomically validates the current request/version, policy, capability and lifecycle at execution for every source. **Approved is not Authorized; Authorized is not Started.** On unavailable/stale/rejected authorization show the backend failure without success. Secure persistence of capture metadata before approval is permitted and required; no download output file or engine transfer before explicit approval and valid backend authorization.

## 5. Per-screen loading, empty, error, stale and unavailable states

Empty means a successful, fresh query confirms zero matching records; no response is not an empty list.

| Screen | Loading | Empty | Error | Stale | Unavailable |
| --- | --- | --- | --- | --- | --- |
| Overview | Neutral skeleton; no fabricated numbers. | Fresh verified zero activity only. | Explain snapshot failure and offer safe refresh. | Last-known values labelled with timestamp; no live indicators. | Metrics `—` with source/dependency explanation. |
| All / Active / Queued / Completed / Failed / Paused | Table skeleton, preserve safe UI filters. | Distinguish no rows from no search/filter matches. | Accessible error and retry; retain query. | Label snapshot/time; disable risky actions. | List or individual unsupported fields clearly unavailable. |
| Smart Inbox / review | Request skeleton; do not enable approval. | Fresh confirmed zero pending requests. | Preserve draft/selection and explain backend refusal. | Label last update; disable approve/reject until refreshed. | Capture/approval capability not ready; explain separately, no fake connection. |
| Details drawer | Skeleton for selected record. | Fresh response confirms no available detail/history. | Show real error, preserve navigation. | Mark each affected field and timestamp; risky actions disabled. | Missing ETA, connections, hash or history shown `—`. |
| Settings | Loading form, no default values presented as saved. | Fresh contract confirms no settings in a section. | Inline error; retain unsaved changes, no success toast. | Label loaded version and disable unsafe saves until refreshed. | Unsupported controls disabled with reason; no fake persistence. |
| Categories | Loading list. | Fresh verified no categories. | Error and safe refresh. | Timestamp stale data; assignment disabled if uncertain. | CRUD/persistence labelled unavailable if unproven. |
| Browser Center / Security / Queues future destinations | No spinner implying a service exists. | Not interpreted as zero connections or threats. | Real diagnostic error only if supported. | Last verified observation only, explicitly stale. | Hidden or clearly labelled unavailable; no functional workflow implied. |

## 6. Motion plan — proposal only

Use shared motion tokens: hover/press roughly 100–160 ms; navigation/drawer/modal roughly 160–220 ms; prefer transform/opacity. Retain visible focus and screen-reader announcements. Respect `prefers-reduced-motion`, disabling non-essential movement. Progress/speed may transition only between real verified measurements; stop live animation on stale/disconnected state. Do not animate a start/completion from an ACK or invent intermediate values. These are proposals, not performance measurements. Frontend Motion Prompt 02 remains a separate review gate.

## 7. Integration, validation and next gates

Proposed chain: screen → typed `api.ts` → existing registered Tauri command → `commands_api`/policy → service/engine → authoritative snapshot/event → UI. Do not invent a command or connect an unsupported action. `add_download` exists as a Tauri command but is not exposed in the current frontend `api` object; current `reveal_path` body returns success without opening a file (`commands_api.rs:148-153`). Neither is a verified user-facing workflow.

Later, only with separate implementation approval: test loading/empty/error/stale/unavailable for every screen; fresh vs stale metric timestamps and engine-confirmed Active; single and bulk partial failures; approval version mutation/bypass; reduced motion, keyboard/focus and contrast; actual registered Tauri dispatch, backend authorization, real engine-to-disk file size/SHA-256 and backend-to-UI updates. A direct command-body test or mock is not IPC/E2E evidence. Run exact-final-SHA CI and review separately; no test is asserted passed by this document.

Implementation phases remain separately approved: (1) compare approved POC and legacy build, (2) resolve A2/S19/authorization/IPC in independent scopes, (3) agree event/capability/data contracts, (4) build only supported UI, (5) validate real integration and rollback. Possible frontend files: `app/src/App.tsx`, `views/`, `components/`, `lib/{api,store,types}.ts` and `design/{tokens,app}.css`; actual scope requires a fresh audit and approval. Backend changes, migrations and engine replacement are not authorized here.

**Human review gate:** Frontend Prompt 01 planning is provisional GO pending review of the four clarifications. Production implementation, push and merge NO-GO; Frontend Prompts 02–05 require separate decisions, Master Prompt 06 WAIT. A2, S19, Authorization and Real IPC remain STOP.
