# Prompt 05 — Acceptance criteria and validation

**Proposed, not executed.** Each phase uses applicable checks below and has a separate human gate. CI green on the exact final SHA is necessary but not sufficient. No current browser, IPC, security or production-readiness claim follows from this plan.

| Phase | Required evidence / acceptance |
| --- | --- |
| 05.0 | Inventory source paths and current vs proposed flow; identify legacy/root host vs Tauri bridge, open A2/S19/authorization/IPC/persistence risks; provide file:line and reproducible findings, and obtain review. |
| 05.1 | Versioned schemas specify required/optional fields, size and rate budgets, identity trust, correlation/idempotency scope, ACK meanings, retry/expiry, payload conflict, compatibility and privacy; reviewer can trace capture through approval without assuming ACK authorizes. |
| 05.2 | Host tests malformed/partial/oversized input and output, invalid versions/IDs, spoofed peers, rate exhaustion, local IPC permissions, replay, redaction and failure recovery. Test actual registration and removal on each target OS; no host action starts engine. |
| 05.3–05.4 | For each named browser/version/OS/profile: install/verify/update/uninstall, least privilege and user-granted access, explicit context-menu and link capture, invalid metadata and disconnect. No global cookie/history extraction, no silent FlowGet download. Evidence includes real browser results, not only unit mocks. |
| 05.5 | Capture → validation → PendingApproval; malformed, duplicate, expired and rejected requests cannot start. Atomic backend policy denies direct-service bypass, stale/revoked/replayed authorization; restart and storage failure preserve truthful state with no unauthorized restart. No test assumes a status is authorization. |
| 05.6 | Real registered Tauri IPC and backend snapshot reach UI; unknown/stale status disables risky actions, no simulated connected state or success. Test keyboard/focus, errors, redaction, profile availability and accessible states. |
| 05.7 | Demonstrate per-browser safe fallback for unsupported URL, rejection, timeout, closed app, disconnect, browser completion, duplicate, restart and race. Never infer pre-transfer prevention from `onCreated`; no cancel before receipt and proven safe fallback. Any unproven case disables takeover on that platform. Browser fallback itself is visible and user-controlled. |
| 05.8 | Execute functional, adversarial, privacy and compatibility matrix across all claimed browser/OS/version combinations. Provide failures, residual risks, rollback, commands, final SHA and CI. Unsupported cases are explicitly unavailable. |

**End-to-end only after prerequisite approval:** a real browser capture must not start or write a file before explicit user approval. After authorization, exercise actual registered dispatch and existing engine against a controlled server, record output path, byte size and SHA-256, compare expected bytes, and verify no overwrite; test failure, cancellation and restart separately. A direct command-body test, mock or compilation is not proof of real Tauri or browser integration.

Use deterministic barriers/channels and controlled fixtures where relevant, not random sleeps. Test connection-time IPv4/IPv6 SSRF, redirects, DNS rebinding and proxy policy, unsafe filename/path and overwrite races. Measure actual results; do not describe unrun tests as passed. A2 ownership/join, S19, authorization and real IPC remain independent STOP gates; no successful browser UI test closes them.
