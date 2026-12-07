# Prompt 05 — Independent planning review

**Status: PENDING HUMAN REVIEW.** Planning only; implementation, push and PR #30 merge are NO-GO. This document is a proposed architecture and review, not evidence that browser integration works or that A2, S19, authorization or real Tauri IPC passed. Baseline: branch `arena/fe3056df-flowget`, local commit `337534e86ae63a722b36f56f6e084a69d59423e1`. The original Prompt 05 is the user's Master Prompt Pack in this conversation. This is a scoped source review, not an exhaustive security audit or a browser compatibility certification.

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

`Browser user action → connector capture → native host → authenticated/validated local bridge → desktop capture service → PendingApproval → user review → centralized backend authorization → Rust engine → verified result`.

This is a target, not the current verified call path. Registration restricts extension identities but does not itself prove that a local message, browser profile or application process is trustworthy. Define identity binding and local IPC access controls per OS; verify actual supported browser launch/identity mechanisms rather than relying on a self-reported browser name. Enforce limits and schema at every boundary. A correlation ID deduplicates only within a specified scope and retention period; never treat it as authorization. Avoid logging full URLs, credentials, query strings, cookies or tokens.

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

## 7. Human gate

**Prompt 05 planning: PENDING REVIEW.** User approval is required before Prompt 06 planning and separately before any implementation. Implementation, push and merge are not authorized by this document. A2, S19, authorization and real IPC remain NO-GO until independently resolved and validated.
