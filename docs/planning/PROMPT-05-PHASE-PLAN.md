# Prompt 05 — Proposed phase plan

**No phase below is approved for implementation.** Each implementation phase requires a separate bounded plan, human approval, dependency evidence, tests, exact-final-SHA CI and its own scoped PR/review. Do not auto-advance; STOP on security bypass, unsupported capability, failed tests, ambiguous architecture or unapproved migration. Preserve old build and state; no push or merge under this planning approval.

| Phase | Scope / proposed output | Entry / exit gate |
| --- | --- | --- |
| 05.0 | Architecture and dependency audit; reconcile legacy host vs Tauri; findings and decisions. | This planning review is partial evidence only. Exit: user reviews evidence, scope and unresolved dependencies. |
| 05.1 | Protocol specification: schema, size/rate bounds, identity, idempotency, ACK/failure semantics, retention. | No production code. Exit: threat model and protocol reviewed; transport identity remains platform-validated. |
| 05.2 | Native host design and security tests in a separately approved scope. | Exact peer/access-control design and applicable gates approved. Exit: malformed, limit, identity and local-hop tests; no engine execution. |
| 05.3 | First browser connector, Chrome/Chromium candidate, explicit link capture POC. | Decide browser/OS/version; host and privacy gates; POC must not become a production mock or start downloads. Exit: real installation/capture evidence and permission audit. |
| 05.4 | Firefox compatibility candidate. | Firefox-specific manifest/identity and API validation; no extrapolation from Chrome. Exit: same evidenced scenarios on chosen version/OS. |
| 05.5 | Smart Inbox backend capture lifecycle. | Central policy, real IPC, persistence and security prerequisites appropriate to the intended operation. Exit: restart/dedupe/expiry and no-start-without-approval tests. |
| 05.6 | Browser Center UI and real IPC integration. | Verified backend contracts; expose only proven capabilities, unknown otherwise. Exit: accessibility, status freshness and real dispatch tests. |
| 05.7 | Optional automatic interception experiment, excluded MVP. | User opt-in plus separate approval, platform-specific safe fallback proof and all relevant gates. Exit: browser race/fallback matrix; disable platforms that fail. |
| 05.8 | Independent security and compatibility QA. | Prior approved phase evidence; per-browser/per-OS matrix and exact-SHA CI. Exit: residual risk, rollback, explicit GO/NO-GO. |

The ordering is a review proposal, not a promise that 05.3/05.4 can ship before 05.5. Use isolated, non-production capture-only POCs if an approved phase permits them; production end-to-end work depends on a real inbox and central authorization. Edge, Brave and other Chromium variants require their own compatibility evidence, not implicit approval. Implementation PRs must document objective, scope, files, security, tests/results, exact SHA, limits and rollback.
