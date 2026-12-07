# Prompt 04 v2 — Professional UI: planning and review gate

**Status: planning only; implementation NO-GO.** This document is a proposed UI architecture and specification, not a claim that any new screen, command, security guarantee, integration, or download feature works. Stop for explicit review before Prompt 05. The user supplied the complete original Prompt 04 after the first draft; section 10 now maps its requirements explicitly. The linked reference images have not been reviewed here, so no claim of reference-image fidelity or licensing clearance is made.

**Planning baseline:** branch `arena/fe3056df-flowget`, commit `f492629bcdd727a11b0315db527c35fdf24afe2d`, with PR #30 open. Paths and line references describe this baseline. `docs/MASTER-IMPLEMENTATION-ROADMAP.md` and `docs/IMPLEMENTATION-STATUS.md` are earlier audit snapshots: their statements that a ticker has no caller do not describe the current PR branch. Ticker setup is present in `app/src-tauri/src/lib.rs:415-426`, but A2 reliability is **not approved**. This plan does not restart Prompt 01, supersede PR #30, approve its supervisor proposal, or authorize a merge.

## 1. Current-state evidence and boundaries

| Observation | Evidence | Readiness / consequence |
| --- | --- | --- |
| React shell has Dashboard, Pending, Settings, and filtered download lists. | `app/src/App.tsx:175-199`; `app/src/views/Sidebar.tsx`; `app/src/lib/store.ts` (`rowsFor`). | Existing UI, not proof of full real-app integration. |
| Tauri command wrappers and a TS bridge exist. | `app/src-tauri/src/commands.rs`; `app/src/lib/api.ts`. | Commands/direct integration tests are not equivalent to a real registered IPC + frontend test. |
| Frontend subscribes to `core` events. | `app/src/lib/api.ts` (`onCoreEvent`); `app/src/lib/store.ts` (`boot`). | Event emission and reliable frontend updates are not demonstrated by this plan; avoid calling the UI live-integrated. |
| Add URL is a toast rather than an input workflow. | `app/src/App.tsx:122-132`. | Design only; no backend/UI capability should be represented as ready. |
| Statistics include a fixed free-disk value; bootstrap describes engine state with constants. | `app/rules/src/store.rs:79,212-223`. | Never display these as verified telemetry. Missing/unknown is not zero. |
| Browser status labels are literal UI text. | `app/src/views/Sidebar.tsx` (`connected`, `waiting`). | Not evidence that either browser is connected. |
| Development/test browser mode uses a demo backend; production outside Tauri fails closed. | `app/src/lib/api.ts` (`import.meta.env.PROD`); `app/src/lib/demo.ts`. | Prototype data is not production data or proof of backend behavior. |
| Approval settings exist; earlier audit reports the switches are inert. | `app/src/lib/types.ts` (`Settings`); `docs/MASTER-IMPLEMENTATION-ROADMAP.md:125-135`. | Treat S20 as unresolved. Do not promise that a switch enforces policy. |
| Registry reconciliation checks file existence while holding task lock; ticker `Drop` joins. | `app/src-tauri/src/lib.rs:178-242`; `app/src-tauri/src/ticker.rs:160-174`. | A2 lifecycle/shutdown gate remains open; CI green alone is not closure. |
| Existing backend starts empty; legacy egui application is a separate rollback baseline. | `app/src-tauri/src/lib.rs` (`App::new`); `docs/review/PR-29-REVIEW.md`. | Do not overwrite `state.json`, delete legacy, or claim state migration. |

**Evidence levels:** L1 = builds/static checks; L2 = real engine/command-body integration; L3 = real Tauri registered IPC and frontend behavior with a real backend. Passing one is not evidence of the next. Existing CI/test results must be verified against the implementation SHA when work is proposed; none were run as part of this planning document.

**R1 — Add URL state:** The current Add URL frontend action is a toast/demo interaction, not a verified end-to-end workflow. Existing backend command behavior that may create a Queued row must not be treated as authorization or as proof of a working frontend flow. The target workflow is: Manual URL submission → PendingApproval → explicit approval → centralized backend authorization → start. Any required backend state or policy change must be separately reviewed and approved.

## 2. Product and security invariants

1. Capture and queueing are not authorization; no silent start from browser, scheduler, API, CLI, plugin or UI.
2. A single backend policy enforces authorization for **all** entry points, including direct service paths. UI button visibility is never the security boundary. Approval starts under decision D1 only once the authorization and lifecycle gates are implemented and tested; approving cannot be simulated as a successful start.
3. Never show fake progress, counts, speed, file completion, browser connectivity, storage capacity or health. For unavailable, stale or unverified data use `—` / “Unavailable” / “Last updated …”, with an explanation—not invented zeros or green indicators.
4. Completion is shown only after the backend has validated the actual written file. Errors and partial states remain visible. Never silently overwrite or delete user files.
5. Capabilities must be backend-derived, versioned and scoped to context/row/policy. A stale capability or disabled button is not authorization; backend revalidates at invocation.
6. Preserve existing data and FlowGet behavior pending evidence and written migration/removal plan. No frontend design silently changes `state.json`, browser ID, engine, or the egui rollback build.

**R2 — Approval contract:** The UI must never infer authorization from a row status, button visibility, cached capability, or previous approval. Approval is a backend decision with an explicit result. The UI may request approval, but the backend must atomically validate the current request, policy, capability/version and lifecycle before starting. If authorization is unavailable, stale or rejected, the UI must show the exact failure and must not report success. This is a proposed contract, not evidence that authorization exists or is approved.

## 3. UI architecture (proposed)

```text
Tauri window
  └─ App shell: titlebar, navigation, content, status, notification region
      └─ route/screen -> feature hooks -> typed application API
           ├─ availability/readiness selector (backend capabilities + policy + freshness)
           ├─ query cache / normalized backend snapshot + event refresh
           └─ typed IPC adapter -> registered Tauri commands -> backend policy
```

- Screens receive view models and intents, not engine internals. Backend rows are the source of truth; UI state (selection, search, dialogs, unsaved form drafts) stays separate.
- Establish a typed contract and centralized error mapper for only commands that exist; contract generation/runtime validation is a **future decision**, not an assertion that TypeScript types validate Rust serialization.
- Bootstrap: `loading -> ready`, `unavailable`, `error`, and `reconnecting`; retry must not implicitly start a download. Commands surface per-item error context. Refresh state from the backend after mutations; no optimistic lifecycle transitions or invented progress.
- Event contract is not assumed. Define ordering, IDs, snapshot/replay, disconnect, stale status, and refresh/reconciliation behavior before implementation. Polling, if chosen, must be justified and tested; never infer progress from elapsed time.
- Availability must default to **unknown/unavailable** on missing capabilities, disconnected backend or incompatible version. Backend is authoritative even when a capability was previously enabled.

**R3 — Events and progress:** Events are notifications of state changes, not independent proof of current state. On startup, reconnect, sequence gaps or stale events, the frontend must obtain an authoritative backend snapshot. Polling may reconcile state but must never synthesize progress, speed or ETA. Progress must originate from actual engine measurements; speed and ETA must use real measurements and valid inputs, otherwise they remain unavailable.

### Availability vocabulary

| State | UI representation | Action |
| --- | --- | --- |
| Available | normal control; source and last update where relevant | allowed only after backend authorization and current validation |
| Limited | explicit limitation and affected scope | expose only independently proven operations |
| Not ready | labelled “Not available yet”; explain dependency | disabled, never fake-success |
| Unknown / stale | neutral indicator and retry / last-known time | disable risky actions; backend revalidates everything |
| Error / unavailable | accessible error with diagnostic detail and retry | preserve drafts, never automatically start |

A capability cannot become Available from a local mock, a green compile, a label, or the existence of a command. Feature availability is a **proposed contract**, not an implemented endpoint.

## 4. Information architecture and navigation

```text
Dashboard
├─ Library: All / Active / Queued / Paused / Failed / Completed / History
│  └─ Download Details (overview | connections | file / integrity | activity)
├─ Smart Inbox: pending -> review -> approve & start / reject
├─ Add URL -> request review -> Smart Inbox -> explicit approval
├─ Settings: General | Downloads | Integrations | Appearance | Privacy / Security
└─ Application Status / Help (backend health and diagnostics only when supported)
```

Sidebar gives stable navigation, titlebar offers search and Add URL, toolbar contains context-sensitive operations, and main region contains the selected view. Breadcrumb/back returns to prior filtered list without losing selection or scroll. Opening a dialog traps focus, supports Escape where safe, and returns focus to its trigger. Narrow desktop widths collapse navigation into an accessible menu; content must not depend on hover. Future Browser Center, Queues, Scheduler, Video, Torrent, Security, AI/MCP and Plugins belong to later planning prompts and must not appear as functioning features here. If shown as roadmap destinations, label them “Not available yet” and avoid executable controls.

**R4 — Design versus implementation scope:** Prompt 04 may define the visual navigation and design language for all 15 destinations, but implementation scope is limited to the approved existing application shell and supported screens. Future modules must remain hidden or clearly labelled as unavailable roadmap destinations. No future module backend, connector, downloader or functional workflow is authorized by Prompt 04, including Browser Center, Queues, Video, Torrent, AI, MCP or Plugins. Implementation still requires separate explicit approval.

## 5. Screen specifications

| Screen | Primary content and flow | Empty / loading / error | Backend readiness and safety gate |
| --- | --- | --- | --- |
| Dashboard | verified active count/speed, pending count, recent tasks and actionable errors; link to Inbox and Library | skeleton during fetch; no activity empty state; explicit backend error/retry | only verified backend values; free disk and engine health unknown until measured; no mock cards |
| Library / filtered views | searchable, sortable list with filename, source, status, actual bytes, speed and destination; details entry | distinguish no downloads, no filter matches, stale data and unavailable backend | row actions gated by current capabilities, backend state and authorization; multi-select reports per-row outcomes |
| Smart Inbox | incoming request metadata, source, destination, warnings and explicit review | no requests; refresh/error; unknown capture transport | capture ≠ approval; approve-and-start under D1 only through central policy; reject-return-to-browser only when verified, otherwise explain limitation |
| Add URL / review | URL, requested filename, destination, metadata and validation; submit for review | preserve draft on error; inline validation + accessible error summary | **proposed**; manual adds currently become Queued, so pending-approval UX needs backend policy change before shipping; never treat form submit as permission to start |
| Download Details | overview/status; file size/hash only if provided; connections/segments only with real data; activity/errors with timestamps | unknown fields shown as unavailable; stale/disconnected status | read-only where data/commands absent; completion requires validated file; no invented segment metrics |
| Settings | general, downloads, integration, appearance and privacy sections; save/reset with confirmation where consequential | loading/error and unsaved changes; validation on fields | full `Settings` Rust contract, not an assumed partial patch; approval/auto-start switches disabled until policy and tests exist |
| Application status | backend connectivity and versions, real health/degraded messages, supportable diagnostics | unavailable when no trustworthy status source | never label engine/browser connected from literals; no secrets/tokens exposed |
| Confirmation / error surfaces | cancel/remove/reject and destructive file operations include exact scope, consequence and explicit confirm; errors explain recovery | progress and retry only if safe and authorized | default remove is record-only; deleting file requires separately authorized backend behavior and tests; no automatic retry on ambiguous completion |

## 6. Component map and design system

**Existing candidates to audit and reuse:** `components/Brand.tsx`, `Icons.tsx`, `DownloadRow.tsx`, `Toasts.tsx`, `design/tokens.css`, `design/app.css`, and `docs/design/DESIGN-SYSTEM.md`. Reuse is conditional on accessibility and real-data audit; current components do not establish production readiness.

**Proposed components (not implemented):** `AppShell`, `Navigation`, `BackendStatus`, `AvailabilityBadge`, `DataFreshness`, `DownloadTable`, `DownloadStatus`, `ProgressDisplay`, `DownloadDetails`, `RequestReview`, `AddUrlDialog`, `SettingsForm`, `ConfirmDialog`, `ErrorSummary`, `EmptyState`, `LoadingState`, and `NotificationRegion`. Components accept typed view models, never start engine work directly. Dialogs use focus trap/restore and keyboard support; statuses use text/icons as well as color.

- Keep DeveloApp / FlowGet identity and existing token layers, dark/light themes and six accents as a starting point. Review logo and assets before changing them.
- Semantic tokens for text, surfaces, action, focus, status, spacing and type; body contrast at least 4.5:1 and large text/UI boundaries at least 3:1. Validate both modes and accents, not merely a palette screenshot.
- Keyboard navigation, visible focus, screen-reader labels/announcements, reduced motion, zoom and RTL layout (Arabic/Darija), plus English and French localization. Time, bytes and numeric formatting must use locale-aware presentation without inventing data.
- Desktop-first layouts: wide navigation + table; compact widths preserve all actions in overflow with accessible labels. Define actual breakpoints during review, not from unsupported device assumptions.

## 7. Dependencies and conflicts across prompts

| Dependency / conflict | Consequence and resolution gate |
| --- | --- |
| PR #30 A2 lifecycle, S19 | No implementation/release relying on automatic lifecycle until A2 is accepted and the relevant S19 gate is separately resolved and proven; don't rewrite existing ticker as a Prompt 04 task. |
| Authorization / S20 and Add URL | Central policy is security-by-design now, not deferred to Prompt 09. Review-vs-start behavior must match D1 and browser approval; settings remain unavailable until enforced. |
| Prompt 05 browser integration | Need real transport/health, capture persistence, rejection behavior and permission review; current literal status is not a connection signal. |
| Prompts 06–08 queues, video and torrent | Their screens require supported backend contracts; no fake-ready buttons or UI-only implementation promises. |
| Prompt 09 security | SSRF, DNS rebinding, destination validation and archive protections are implementation prerequisites where applicable, not optional future cosmetics. |
| Prompt 10 CLI / MCP | Same backend policy and audit for non-UI sources; UI does not create a parallel authorization system. |
| Prompt 11 database / recovery | Persistence, history, statistics and migration must be verified before UI promises restart durability; no mutation of legacy data without a plan and rollback. |
| Prompts 12–14 | Plugins need separate capability boundaries; QA must cover real IPC; controller enforces human STOP gates and exact-SHA evidence. |

## 8. Future implementation validation (not executed)

- UI: render loading/empty/error/stale and unavailable states; keyboard/focus, reduced motion, theme/contrast, RTL and localization; no simulated production progress or connections.
- Contract: supported command names and serialization; missing capability and incompatible version fail closed; invalid input and backend error mapping; no unauthorized path enabled by the frontend.
- Real integration: registered Tauri dispatch + backend authorization + real engine/disk, file size and SHA-256; prove backend state reaches UI for completed/failed/paused/cancelled. A direct `commands_api` call is not an IPC test.
- Security: captured/manual requests remain unstarted until permitted; validation at execution time; rejection and destination behavior; no silent overwrite/delete; capability spoofing never bypasses backend checks.
- Reliability/regression: A2 admission/shutdown/handle tests, separate S19 tests, existing root suite and relevant frontend/shell suites, plus CI on the final exact SHA. Establish before/after negative controls when applicable.
- Release/rollback: test old build and supported new build against a copy of legacy data only; migrations require independent approval and backup/restore proof. Document real limitations and never claim real-app integration from compile alone.

## 9. Review gate and Prompt 04 v2 controller

**Planning deliverable:** this document only. No production/UI code changes, automatic implementation, architecture migration, demo-to-production data, or new feature is authorized by this prompt.

**Review questions:**
1. Confirm visual direction against the existing five-screen POC and the rollback `flowget.exe`; no visual equivalence is claimed without side-by-side review.
2. Confirm whether future unavailable modules are hidden or displayed as explicitly disabled roadmap entries.
3. Resolve how a manual URL enters `PendingApproval` and how D1 approval starts it without bypassing policy.
4. Agree event freshness / reconnect semantics, details data sources and the capability contract after backend gates.
5. Confirm Settings grouping and which actions require destructive confirmations.

**Decision:** GO for the Prompt 04 planning specification only, with R1–R4 incorporated. This approval does not authorize implementation, release, Prompt 05 or PR #30 merge. **NO-GO for implementation or release** while A2, authorization, S19 and real IPC remain unproven. This review is not approval or proof of those dependencies. Stop here. Prompt 05 planning remains WAIT until separate explicit user approval; never automatically advance from planning to implementation or merge PR #30.

## 10. Original Prompt 04 — requirement traceability (planning update)

The original Prompt 04 was supplied after the first draft. This table records its requested scope without changing the STOP gate or calling any feature implemented. Availability classifications below are **planning dispositions**, not claims that a complete feature or backend integration was tested.

### Visual direction

Premium desktop, high information density without clutter, deep navy/charcoal dark surfaces, professional blue accent, clear type, consistent spacing, refined icons and restrained animation. Preserve React + TypeScript + Tauri 2, dark/light themes, existing brand and token system where suitable; support reduced motion. References are inspiration only: **do not copy another product pixel-for-pixel**. The supplied reference images and rights have not been audited in this planning pass. Compare the approved five-screen POC with the legacy `flowget.exe` before making any parity claim.

### All 15 requested navigation destinations

| Original destination | Planning disposition / dependency |
| --- | --- |
| 1. Dashboard | Existing view; redesign is proposed and all cards require verified metrics. |
| 2. All Downloads | Existing filtered list; real IPC freshness and complete action support remain unproven. |
| 3. Active Downloads | Existing filter; do not infer liveness or speed from UI state. |
| 4. Smart Inbox | Existing Pending view; real connector + centralized authorization are separate gates. |
| 5. Queues | Future Prompt 06; unavailable until a real queue contract and authorization are proven. |
| 6. Browser Center | Future Prompt 05; never present fixed browser labels as connection status. |
| 7. Video Downloads | Future Prompt 07; unavailable until isolated backend and security gates. |
| 8. Torrent Center | Future Prompt 08; unavailable until real torrent lifecycle and visible upload policy. |
| 9. Categories | Proposed navigation/list filtering; category CRUD and persistence must be separately verified. |
| 10. History | Existing filtered view is not proof of persisted history; Prompt 11 recovery gate applies. |
| 11. Statistics | Proposed; real telemetry and persistence required before charts/counters. |
| 12. Security Center | Future Prompt 09; security enforcement starts before the dashboard exists. |
| 13. AI Assistant | Future Prompt 10; read-only and permission boundaries need independent review. |
| 14. Plugins | Future Prompt 12; unavailable until trust model and sandbox evidence. |
| 15. Settings | Existing view; only proven settings should be actionable, with S20 disabled/unavailable. |

Whether future destinations are hidden or visibly disabled remains a user review decision. Neither approach permits decorative clickable controls that do nothing or misleading green readiness indicators.

### Dashboard and download details: fields and provenance

- **Dashboard:** active, queued, pending approvals, completed and failed counts; total downloaded; current speed; network activity; storage usage; recent activity. Each requires a real backend measurement with scope and freshness. A row-derived count is different from confirmed engine liveness; an unavailable metric is `—`, not zero. Existing fixed free disk and engine bootstrap values are not evidence.
- **Details:** filename; URL/domain (redact credentials and sensitive query parameters in display/logging); size; downloaded bytes; progress; speed; ETA; connections; destination; status; hash-verification outcome; error; event history. Define units, source, freshness and unknown semantics per field before enabling it. ETA is only a calculated estimate when valid inputs are available; `Completed` requires verified output, and a computed hash is not by itself proof against an expected hash.

### Original interaction and UX requirements

- **Search, filters and sorting:** explicit field semantics, stable ordering and empty/no-match states; decide client vs backend scope only after data-volume and IPC contracts are known.
- **Categories:** show only real categories; editing/assignment stays unavailable until commands and persistence are proven.
- **Multi-selection and bulk actions:** confirmation for consequential actions, per-row authorization and per-item outcomes; no success toast for failed rows. Never issue a side effect solely because a row was selected.
- **Per-download controls and context menus:** keyboard-accessible and capability-aware; backend validates every transition and authorization, even if UI reports enabled. Unknown/stale state fails closed.
- **Drag-and-drop URL capture:** proposed request capture only, with validation, privacy-safe metadata and explicit review/approval before start. File drops or unsupported input require an explicit, safe error; no invisible transfer.
- **Skeletons, empty/error states, confirmations and keyboard shortcuts:** define focus return, screen-reader announcements, discoverability, collision handling and safe defaults; respect reduced motion.
- **System tray and native notifications:** proposed platform integration; verify actual Tauri capability and opt-in/notification privacy per OS. Tray must not hide ongoing downloads or pretend shutdown occurred. A tray icon or notification is not evidence of running service health.
- **Light/dark themes, accent colors and compact mode:** existing tokens and settings are starting points; verify actual persistence, contrast, focus and RTL at all densities before claiming readiness.

## 11. Standalone Prompt 04 v2 for a later approved implementation

> **FLOWGET — PROFESSIONAL DESKTOP UI, READINESS-FIRST**
>
> First inspect the current branch, PR #30 and its actual code and tests; do not restart already-open A2 work. Review this plan, original Prompt 04, design tokens and the five-screen POC. Do not modify production code until the user approves a bounded implementation phase and its dependencies.
>
> Preserve React, TypeScript, Tauri 2, FlowGet/DeveloApp branding and the existing engine. Design all 15 original destinations and all dashboard, details, interaction and UX requirements in section 10. Use the premium navy/charcoal and blue direction without pixel-copying any reference. Prove the source, availability and freshness of each displayed value; missing data must remain unavailable, never simulated.
>
> Inventory actual command and policy support; expose only verified operations. Use a typed IPC boundary, separate view state from backend state, and enforce centralized authorization in the backend for every source. Capture, form submission and queueing are not approval. Under D1, approve-and-start must use the proven central policy. Do not present S20, browser connectivity, persistent history or a not-yet-supported module as working.
>
> Before implementation, submit the screen/component/navigation design, a requirement-to-evidence matrix, security and accessibility review, affected files, dependencies, rollback, and tests. Stop for explicit approval. In a later approved phase, implement incrementally in a dedicated scoped PR; test real Tauri dispatch, authorization, engine-to-disk file size/SHA-256, backend-to-UI state, errors and restart behavior. Report commands and exact-SHA CI; compilation and mock previews are not real integration. Do not start Prompt 05, another implementation phase or a merge automatically.

**Current gate unchanged:** the above is a future execution prompt, not permission to implement. PR #30 remains NO-GO pending reliability review and explicit approval.
