# Prompt 05 — Browser Integration Architecture

**Status: proposed; pending independent human review.** Planning only. No implementation, push, merge or Prompt 06 is authorized. Source-code evidence baseline: `337534e86ae63a722b36f56f6e084a69d59423e1` (the source tree inspected for the independent review); the later architecture review used the same source tree at `0f2f9336f612a2b23700c8c87a93c0ef93c595d7`. Prior planning-document baseline: `0f2f9336f612a2b23700c8c87a93c0ef93c595d7`; latest correction input: `2a6d3ba4dc6bd065eec565bc5d9100454dcc21af`. The current documentation commit is the commit containing this correction (use Git history; it cannot self-reference its own hash). Branch: `arena/fe3056df-flowget`. This specification corrects and complements `PROMPT-05-BROWSER-CENTER-INDEPENDENT-REVIEW.md`; neither proves current functionality. A2, S19, authorization and real IPC remain separate STOP gates.

## Product boundary and paths

FlowGet Desktop is the main application; the existing Rust engine is the only FlowGet download executor. Extension and native host capture/transport requests, never approve or execute them. Browser-native fallback is distinct, visible browser behavior, not a FlowGet transfer. Capturing, storing or queueing is never authorization. All sources use the same backend gate; row status, a message acknowledgement, and a UI button are not authorization.

1. **Context menu:** explicit user choice sends a link for review; it is not download approval.
2. **Link capture:** connector submits a URL and minimal optional metadata without starting FlowGet or taking over a browser download.
3. **Automatic interception:** separately gated experimental candidate, excluded from MVP. `downloads.onCreated` is not proof a browser transfer has not begun, and filename determination is not an approval gate. The user review's browser API observations need validation against current vendor documentation and real versioned browser tests; no vendor source was independently checked in this planning pass. Never claim takeover is safe because the host acknowledged a request. Do not stop or cancel a browser download unless receipt and a safe, tested fallback are established for that exact platform and the user-visible behavior is approved. If safety cannot be demonstrated, disable takeover; explicit link capture remains possible only after its own gates.

Target only: `browser action → connector → native messaging host → validated local bridge → capture API → validation → PendingApproval → explicit approval → central authorization → existing Rust engine → verified output`. This is not a claim that the existing root host reaches Tauri. Use approved backend state and lifecycle; `Authorized` below is a conceptual authorization decision/capability, not an assertion that a persisted status exists.

## Capture lifecycle and data

Received (host receives request) → Validated (initial checks) → Stored (successful persistence) → PendingApproval (visible in Smart Inbox) → Approved (explicit user decision) → Authorized (backend validates execution permission) → Started (Rust engine actually begins) → Completed / Failed (actual result). Successful storage is required before entry into Smart Inbox. Rejected, Expired, StorageFailed and Invalid are distinct outcomes at applicable stages; cancelled, stale or unavailable requests must not start. These are conceptual events, not a prescribed internal storage representation or a claim that each label is currently a stored backend state. Decision D1 is approve-and-start only once policy and execution gates are implemented. Define atomic policy/request/version/lifecycle validation, failure results and audit before implementation; no token lifecycle is implemented by this plan. Browser and supplied metadata (filename, MIME, size, referrer, source/profile) are untrusted hints. Revalidate network destination, redirects and path at the appropriate boundary; never promote metadata to verified file facts.

Use a versioned request ID and an idempotency key scoped to a **validated connector identity**, profile scope where actually verifiable, and request ID. Define bounded retention, collision/payload mismatch rejection, retry outcomes, persistence and restart semantics before shipping. A validated connector identity is limited to whatever evidence the platform actually supports: it is not by itself proof of authentication or authorization. A payload's browser ID is not authentication. IDs are not authorization; duplicates must not create new approvals or unintended downloads. Do not claim exactly-once delivery.

## Host, profiles and Browser Center

Native Messaging is transport, not a security boundary by itself. Design strict schema, input/output size limits, bounded rate and resource limits, peer identity based on platform-verifiable information, local IPC access controls and replay protections. Chrome/Edge `allowed_origins` and Firefox `allowed_extensions` are proposed browser-specific registration distinctions supplied in review, to verify in current primary vendor documentation and OS installations; not proof of end-to-end authentication. Neither self-reported origin nor an extension ID secures all local hops. Authentication may only be claimed after a platform-verifiable identity and local IPC authentication mechanism have been independently designed and validated. Use the strongest independently verifiable peer identity available for rate limits; where per-connector identity cannot be established, enforce at minimum host-process, OS-user and global limits as applicable and feasible, without treating those limits as authentication.

Profile discovery is read-only and opt-in where supported, without extracting cookies or browsing history; do not claim a reliable unique profile identity without verification. Never change the existing extension ID without an approved compatibility/migration plan. Registration, verification, update, uninstall and scoped cleanup need reversible platform-specific designs that preserve user and legacy data.

UI designs all requested Browser Center sections: browser detection, registration/connection health with last-verified time, setup, permissions, capture rules, captured links, redacted connection logs, diagnostics, profiles and enable/disable. Unknown ≠ disconnected or connected; no fixed labels or decorative working controls. Smart Inbox shows sanitized URL/domain, source, suggested name, type, optional size, capture time, validation/warnings and destination proposal; unknown remains unknown. No unsupported control is enabled.

## Capability matrix — claims require separate evidence

| Browser | Context/link capture | Automatic interception | Native registration / profiles | Status |
| --- | --- | --- | --- | --- |
| Chrome | Proposed | Experimental, excluded MVP | `allowed_origins` proposed; OS/profile behavior unverified | NOT VERIFIED |
| Edge | Proposed | Experimental, excluded MVP | `allowed_origins` proposed; policies and OS/profile behavior unverified | NOT VERIFIED |
| Brave | Proposed | Experimental, excluded MVP | Chromium-based; registration/policies/profile behavior unverified | NOT VERIFIED |
| Firefox | Proposed | Experimental, excluded MVP | `allowed_extensions` proposed; manifest/OS/profile behavior unverified | NOT VERIFIED |
| Other Chromium | Candidate only | Not supported pending evidence | Version and platform dependent | NOT VERIFIED |

No browser feature is labelled supported until its own vendor documentation, installation and real integration evidence are reviewed. Define OS and version for every test result; shared Chromium ancestry is not proof.

## Failure and privacy

Differentiate received, validated, durably stored, delivered, pending, rejected, authorized and started; do not claim durability without proof. Use bounded retry/backoff, expiry, deduplication and visible errors; expiration is not authorization revocation unless the independently approved policy defines it. Offline storage and crash recovery require separate privacy, retention, local-access and persistence decisions. No unnecessary history or global cookie access; no session/cookie transfer without a separate explicit, security-reviewed user decision. Redact credentials, query parameters and sensitive URLs in logs; keep diagnostics useful without secrets. Never mutate legacy `state.json` or remove existing features without an approved migration and rollback plan.
