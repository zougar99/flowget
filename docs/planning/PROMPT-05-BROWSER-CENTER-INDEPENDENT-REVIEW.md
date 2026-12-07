# Prompt 05 — Independent planning review

**Status: PENDING HUMAN REVIEW.** Planning only; implementation, push and PR #30 merge are NO-GO. This document is a proposed architecture and review, not evidence that browser integration works or that A2, S19, authorization or real Tauri IPC passed. Source-code evidence baseline: `337534e86ae63a722b36f56f6e084a69d59423e1`; the later architecture review used the same source tree at `0f2f9336f612a2b23700c8c87a93c0ef93c595d7`. Prior planning-document baseline: `337534e86ae63a722b36f56f6e084a69d59423e1`; latest correction input: `2a6d3ba4dc6bd065eec565bc5d9100454dcc21af`. The current documentation commit is the commit containing this correction (use Git history; it cannot self-reference its own hash). Branch: `arena/fe3056df-flowget`. The original Prompt 05 is the user's Master Prompt Pack in this conversation. This is a scoped source review, not an exhaustive security audit or a browser compatibility certification.

## 1. Decision and product boundary

- **GO for this independent planning review to be considered by the user; not an approval of the specification.** Stop for human review before Prompt 06. No automatic transition to implementation.
- **NO-GO for production integration or release:** the central authorization, A2, S19 and real Tauri IPC gates remain open; browser-specific transport, interception and fallback are not validated.
- FlowGet Desktop owns download execution via the Rust engine. An extension is a capture/communication connector, never an independent downloader or an approval authority. Browser-native fallback is a separate user-visible browser operation, not an extension downloading a file.
- Capture ≠ approval; queued capture ≠ approval. Every source uses the same enforced backend authorization. No silent start, fake status, silent overwrite or hidden download.

## 2. Current evidence and risks

| Finding | Severity | Source evidence and consequence | Required verification |
| --- | --- | --- | --- |
| Connector and desktop paths are not proven joined | High | `src/main.rs:3,115` and `src/lib.rs:26-29` place native host/IPC/inbox in the root application; `app/src-tauri/src/commands_api.rs:156-175` has a separate Tauri add path. Source existence does not prove the host delivers to Tauri Smart Inbox. | Trace actual host → chosen desktop process → registered IPC → inbox with real browsers; document legacy versus Tauri ownership. |
| Existing permission/privacy design conflicts with D2 | High | `extension-v2/chrome/manifest.json:15-28` and `extension-v2/firefox/manifest.json:11-22` request cookies and all URLs; `extension-v2/shared/core.js:285-300` includes cookies/referrer/page URL; `src/native_host.rs:89-102,141-149` writes the whole command to inbox. Scope and exposure are risks, not proof of actual leakage. | Audit collection, storage permissions, lifetime and log redaction; design least privilege and no global cookie access by default. No session copying without separate explicit approval. |
| Interception/fallback safety is unproven | High | `extension-v2/shared/background.js:185,275,322,703` contains pause, cancel, resume and download event handling. Browser-dependent timing and failure outcomes are unverified; `extension-v2/README.md` contains stronger claims than this review can establish. | Deterministic real-browser tests for pending, reject, timeout, disconnect and restart; avoid lost or duplicate browser downloads. |
| Status labels can mislead | Medium | `app/src/views/Sidebar.tsx:45-54` displays literal Chrome connected and Firefox waiting. | Replace claims only in an approved phase with measured, fresh connection evidence; distinguish installed, registered, connected and healthy. |
| Framing is partial evidence, not trust | High | `src/native_host.rs:10,19-55` implements length-prefixed JSON and an 8 MiB input limit; `:124-149` retains supplied capture ID and writes a command. This does not prove schema validation, peer identity or end-to-end policy. | Test truncated/oversized input, output limits, strict schema, identity binding, ID validation, local IPC access and replay. Native messaging alone is not authentication. |
| Row state is not authorization | Critical | `app/src-tauri/src/commands_api.rs:156-175` creates rows based on source; `app/src-tauri/src/service.rs:113-120,177` exposes status-based authorization and a start method. This does not establish a non-bypassable capability boundary. | Independent central policy and direct service bypass tests, including capture, retries and stale/revoked authorizations. |

These are source-based risks; runtime exploitation, browser compatibility and regression outcomes are **not tested**. Existing documentation or comments do not establish guarantees.

## 3. Original Prompt 05 coverage and proposed scope

| Requirement | Planning disposition |
| --- | --- |
| Desktop engine and connector-only extension | Mandatory boundary above. Interception never grants authorization. |
| Chrome, Firefox, Edge, Brave, other Chromium | Candidate support only; version/OS, manifest, installation and API behavior must be verified individually. No cross-browser support claim yet. |
| Browser Center | Design installed detection, registered/connected/healthy with freshness, setup, permissions, rules, links, logs, diagnostics, profiles and enable/disable. Unknown stays unknown; redact logs. |
| Capture | Design right-click, link capture, supported HTTP(S) interception and browser event detection, context menu, filename/MIME/referrer/domain/size and duplicate handling. Fields may be absent; avoid extra collection. |
| Smart Inbox | Show source, sanitized URL/domain, suggested name, type, optional size, time, validation/warnings and destination proposal; explicit approval is backend mediated. No fabricated metadata. |
| Optional interception and fallback | Off by default pending review. User controls and sees behavior; test closed app, disconnection, unsupported URLs and duplication. If safe hold, resume or fallback cannot be proven on a browser, disable interception there and retain explicit link capture only. |
| Native communication | Design registration, framing and bounds, strict versioned schema, trusted browser/extension identity, correlation, health, reconnection, compatibility and secret-safe logs. Identity in a payload alone is untrusted. |
| Privacy | Least privilege, per-site/user grants where viable; no unnecessary browsing history or global cookies; no session transfer without a separately reviewed user-authorized design. Review existing behavior before any migration. |
| Deliverables | Browser Center UI, backend bridge, protocol, host, browser packages, install/removal, diagnostics, security docs and integration tests are future deliverables, not current work or authorization to build. |

## 4. Proposed flow and trust boundaries

`Browser user action → connector capture → native host → validated local bridge → desktop capture service → PendingApproval → user review → centralized backend authorization → Rust engine → verified result`.

This is a target, not the current verified call path. Authentication may only be claimed after a platform-verifiable identity and local IPC authentication mechanism have been independently designed and validated. Registration restricts extension identities but does not itself prove that a local message, browser profile or application process is trustworthy. Define identity binding and local IPC access controls per OS; verify actual supported browser launch/identity mechanisms rather than relying on a self-reported browser name. Enforce limits and schema at every boundary. A correlation ID deduplicates only within a specified scope and retention period; never treat it as authorization. A validated connector identity provides only the evidence actually supported by its platform and is not by itself authentication or authorization. Avoid logging full URLs, credentials, query strings, cookies or tokens.

**Acknowledgements:** distinguish received, durably stored, delivered to the desktop, pending review, rejected, authorized and started. An acknowledgement is not approval or a promise that a download completed. Specify crash ordering, duplicate/retry handling and storage failures; no exactly-once or durable-delivery guarantee without evidence. Proposed offline storage requires a separate privacy, retention, encryption/OS permissions and persistence decision; do not touch legacy `state.json`.

**Fallback:** capture must not silently discard a browser download. Browser operations and FlowGet approval are separate: before any browser cancellation or resumption define ownership and show the user what will happen. Test races between browser completion, FlowGet acceptance, rejection and disconnection. Do not promise resume after a browser cancellation, or automatic fallback if the API cannot safely perform it. Unsupported or ambiguous states remain visible and disable takeover.

## 5. Dependencies and unresolved decisions

1. **A2 and S19:** lifecycle, worker ownership and cancellation remain separate unresolved gates; do not redo or claim closure of PR #30 work.
2. **Authorization and S20:** centralized backend enforcement and service bypass prevention precede any browser start path; explicit approval under D1 starts only after validation. IPC exposure alone must fail closed.
3. **Real IPC/events:** registered Tauri dispatch, authoritative snapshot, freshness and reconnect need actual integration evidence. No fixed connection indicators.
4. **Persistence:** capture storage/recovery and duplicate handling need independently approved data model and rollback; do not assume SQLite or migrate existing data.
5. **Browser compatibility:** verify real native host registration, manifest requirements, host/API limitations, profile behavior and removal for each OS/browser/version, using authoritative current browser documentation and real installations before asserting support. No such external compatibility verification was performed here.
6. **Security:** connection-time SSRF/redirect checks, destination safety/no-overwrite, URL redaction, untrusted metadata and no secret transfer must be designed before exposing network execution. ZIP-bomb controls apply wherever extraction is enabled; not a claim that Prompt 05 implements extraction.
7. **Open review decisions:** hidden vs disabled Browser Center; supported first browser/OS; explicit link-only MVP vs optional takeover; offline capture retention; fallback UX; connection health semantics; session transfer excluded unless separately approved.

## 6. Acceptance criteria and validation plan — future work, not executed

- Demonstrate actual registered browser → host → intended desktop → Smart Inbox using supported versions; identify desktop process and installation artifacts. Separately test Tauri IPC; direct command calls do not prove dispatch.
- For each capture source: no engine request or file before explicit approval; direct-service, spoofed identity, stale capability and replay attempts fail. Approval, rejection and errors produce truthful UI; no fake connected state.
- With a controlled server and destination, demonstrate approved flow writes a real file and record path, byte count and SHA-256; independently verify no overwrite and real engine/disk output. A capture-only test is not this proof.
- Test malformed/truncated/oversized messages, invalid URLs, schema/version mismatch, expired metadata, repeated IDs, duplicate captures, host crash, app/browser disconnection, storage failure and restart. Use deterministic barriers/channels instead of sleeps for synchronization where applicable.
- For each browser/OS/version actually claimed: link capture, permissions, install/uninstall, safe fallback for rejection, unsupported URL, closed app, disconnect, race and duplicate; document unsupported interception as disabled. Validate secret redaction and permission revocation.
- Accessibility and UI: keyboard/focus, empty/error/stale states, truthful per-profile connection state, privacy-safe diagnostics and explicit fallback explanation.
- Record exact commands, outcomes and final SHA; run relevant frontend, Rust, integration and exact-SHA CI in a later approved implementation phase. No tests, browser runs or CI were executed for this review.

## 7. Review corrections R1–R4 and Smart Inbox lifecycle

**Review decision:** GO for this independent review artifact; final Prompt 05 planning remains pending human review of these corrections. Existing architecture, privacy and STOP gates remain in force. No production functionality is approved or asserted.

### R1 — Distinct identity and trust claims

| Concept | Evidence / trust level (proposed) | What it does not prove |
| --- | --- | --- |
| Extension identity | The browser's native-host registration allowlist can constrain eligible extension identifiers; verify browser/OS registration and launch behavior in current vendor docs and real installations. This is browser-enforced evidence only within the verified mechanism. | A particular browser profile, browser installation, user approval, or trust of subsequent local IPC. |
| Browser origin | Browser-provided launch-origin information, where actually available and verified, is a signal under the browser/OS-specific launch model; validate it, not a self-declared JSON field. Local processes may invoke hosts outside that model. | Authentic profile, executable installation, or end-to-end client authentication by itself. |
| Browser profile | Profile identity and discovery are unverified; treat claimed IDs as untrusted and unknown unless a platform-specific mechanism is validated. Read-only, user-consented discovery only. | Extension or installation identity; access to cookies/history is not justified. |
| Browser installation | Read-only detection may establish an installation candidate with path/version evidence, subject to platform verification. | Connector installed, registered, connected, healthy, or the installation launching a specific host process. |

Chrome/Edge `allowed_origins` and Firefox `allowed_extensions` are browser-specific registration concepts, not interchangeable identity guarantees; current vendor documentation and actual OS/browser behavior must be verified before use. No independent vendor check or browser test was performed here. Local bridge access controls and authorization remain separate requirements.

### R2 — Interception capability matrix

**Proposed feature policy (not current availability):** context menu, explicit link capture and minimal metadata capture are candidate MVP scope, subject to the relevant dependency and security gates. Download event detection is browser-dependent. Automatic interception and browser download cancellation are disabled by default, experimental and excluded from MVP; automatic fallback is unavailable until proven safe for the exact browser/OS/version. Metadata is untrusted. `downloads.onCreated` must not be treated as proof that the original transfer has not started; cancellation is a separate fallible operation. These API observations require independent current-vendor and real-browser verification.

| Candidate browser | Context menu / explicit link / minimal metadata | Download event detection | Interception / cancellation | Automatic fallback |
| --- | --- | --- | --- | --- |
| Chrome | MVP candidates; unverified | Unverified; browser-dependent | Disabled by default; experimental, unverified | Unavailable until proven safe |
| Edge | MVP candidates; unverified | Unverified; browser-dependent | Disabled by default; experimental, unverified | Unavailable until proven safe |
| Brave | MVP candidates; unverified | Unverified; browser-dependent | Disabled by default; experimental, unverified | Unavailable until proven safe |
| Firefox | MVP candidates; unverified | Unverified; browser-dependent | Disabled by default; experimental, unverified | Unavailable until proven safe |
| Other Chromium | Candidate only; unverified | Unverified | Disabled; no support claim | Unavailable until proven safe |

No browser download may be cancelled or stopped for takeover merely on receipt of an ACK: safe handling and fallback must first be demonstrated for the exact browser/version/OS and explicitly approved. If cancellation, hold, resume or recovery fails or cannot be proven safe, disable takeover and surface the outcome; do not claim zero bytes, guaranteed recovery or no duplicates.

### R3 — Detection is not connection

`Not Detected`, `Detected`, `Connector Not Installed`, `Registered`, `Connected`, `Healthy`, `Stale` and `Disconnected` are proposed display states, not a guaranteed linear progression. Model installation detection, connector installation, host registration and connection/health as separate dimensions; evidence may be unavailable, stale or contradictory. A detected browser does not establish that its connector is installed; registration is not connection, and connection is not health. Each displayed assertion needs its own source, scope (browser/installation/profile only where verified) and last-verified timestamp. If evidence is missing, report **Unknown**, not Not Installed or Disconnected. Define staleness and reconnection semantics during later review; never use literal labels as proof.

### R4 — Proposed application-owned host limits

The existing 8 MiB input check is a code observation, not the proposed safe protocol budget. The following conservative **draft values are design proposals**, not implemented or vendor guarantees; review compatibility and choose stricter effective limits where browser/OS constraints require them:

| Limit | Proposed default / behavior |
| --- | --- |
| Framed message | Maximum 64 KiB UTF-8 payload in each direction, checked before allocation/writing; reject oversize or truncated frames. |
| URL | Maximum 8 KiB UTF-8; reject longer values and unsupported schemes; never truncate into a different URL. |
| Metadata | At most 16 allowed optional metadata fields, each at most 2 KiB UTF-8; explicit schema and total message cap also apply. |
| Rate / concurrency | Use the strongest independently verifiable peer identity available: proposed token bucket of 30 requests/minute with burst 10, plus a bounded queue of 32. If independent per-connector identity cannot be established, enforce at minimum host-process, OS-user and global limits as applicable and feasible; define and test aggregate budgets before implementation. Reject or backpressure visibly on exhaustion. Claimed IDs are not quota identity, and quotas do not authenticate. |
| Timeout | 5 seconds for individual host/bridge request handling, excluding user approval; expiry returns an explicit failure/unknown outcome and does not prove the other side stopped. |
| Schema / actions | Versioned allowlist; reject unknown version, action, fields, invalid types and malformed JSON without side effects; explicitly version future extensions. |
| Request IDs | Validate syntax/length (maximum 128 UTF-8 bytes); scope to verified connector and, only when reliably established, profile. Same ID with different payload is a conflict; bounded dedupe retention is an open reviewed decision. IDs are not credentials; separate authorization replay protection applies. |

Browser direction-specific size limits vary; do not inherit them as application security guarantees. Determine enforceable identity, global ceiling, retention and timeout/cancellation semantics before implementation. Test exact boundary, one-over, concurrent peers and failed/partial reads and writes; rate limits alone do not authenticate.

### Smart Inbox — conceptual lifecycle

`Received` (host receives request) → `Validated` (initial checks) → `Stored` (successful persistence) → `PendingApproval` (visible in Smart Inbox) → `Approved` (explicit user decision) → `Authorized` (backend validates execution permission) → `Started` (Rust engine actually begins) → `Completed / Failed` (actual result). Successful storage is required before entry into Smart Inbox. `Rejected`, `Expired`, `StorageFailed` and `Invalid` are distinct outcomes at applicable stages; backend policy defines valid transitions. Explicit user approval precedes backend authorization; **Approved**, **Authorized** and **Started** are conceptual events, not a prescribed internal storage representation or claims of existing persisted statuses. Backend validates and audits each legal transition and its current request/version/policy; neither extension nor frontend performs transitions authoritatively. Received is not stored; stored is not approved; authorization is not start; started is not completion. Persistence/ack crash ordering, rejection, expiry, duplicate requests and restart behavior require separate design and deterministic tests. Completion requires actual verified output. Missing or ambiguous results remain unknown, never success.

## 8. Human gate

**Prompt 05 planning: PENDING REVIEW.** User approval is required before Prompt 06 planning and separately before any implementation. Implementation, push and merge are not authorized by this document. A2, S19, authorization and real IPC remain NO-GO until independently resolved and validated.
