# Prompt 05 — Security threat model

**Proposed model, not a security certification.** Planning only. Versioned browser/OS support and all mitigations remain unverified; implementation and release NO-GO.

## Assets and boundaries

Assets: explicit user approval, request integrity, local files, credentials, browser privacy, execution authority and truthful audit. Actors: user, extension, browser, native host, local processes, desktop bridge, approval service, engine and remote server. Treat websites, browser-supplied metadata, incoming JSON, local peers and network responses as untrusted. Browser registration narrows eligible extension identities but is not a complete trust boundary.

| Threat | Proposed control / verification gate | Priority |
| --- | --- | --- |
| Fake origin/host or local process impersonation | Browser-specific `allowed_origins` / `allowed_extensions` verification where applicable; authenticate or OS-scope local bridge, protect files and bind transport identity; reject self-reported identity alone. Verify host launch/identity on every claimed OS/browser. | Critical |
| Malformed, oversized or flooding messages | Length and strict versioned schemas, field limits, bounded queues, rate/resource limits per verifiable peer; bound output as well as input; reject truncated data without side effects. | High |
| Replay or conflicting duplicate | Scoped idempotency key (validated connector identity + verifiable profile scope if available + request ID), bounded retention and payload-conflict handling; separate authorization replay protection. Never use ID as credential. | High |
| Authorization bypass / TOCTOU | Backend validates current request, policy, capability and lifecycle atomically at execution boundary; direct-service paths also protected. UI, host, Queued status and previous ACK do not authorize. Fail closed on stale/rejected state. | Critical |
| SSRF, DNS rebinding, redirects, proxy | Scheme allowlist; default block loopback/private/link-local IPv4/IPv6, normalize hosts, validate resolved/connected destination and every redirect; explicitly design proxy behavior and reject unverifiable routes. Exceptions need separate approval and tests. | Critical |
| Unsafe path / overwrite | Treat name and destination as hostile hints, prevent traversal and unsafe symlink behavior, validate directory, atomic no-overwrite creation and size/disk limits; ensure checks survive races. | High |
| Secrets and metadata exposure | Minimize collection; no global cookies/history or session copying by default; redact URL credentials/query and sensitive identifiers in logs; bound retention and access to offline queue; do not falsely promise encryption. | High |
| Lost browser transfer or duplicate execution | Explicit link capture MVP; interception off/experimental. No browser cancellation until receipt and independently demonstrated safe fallback; failures, browser completion races, restart, timeout and rejection tested per platform. When safety is unknowable, disable takeover. | High |
| Forged status / audit | Distinguish measured connection and snapshot freshness; acknowledgement is not start or completion. Validate state transitions and protect audit integrity without inventing entries. | High |
| Malicious capture fields | Sanitize rendering, avoid injection and unsafe shell use; filename, MIME, size and referrer are hints, independently verify before use. | High |

Limits, identity mechanism, retention, threat assumptions and policy exceptions need explicit review before implementation. Archive/ZIP-bomb controls are separately required where extraction is enabled, not silently added to this phase. Required adversarial tests and actual evidence are listed in `PROMPT-05-ACCEPTANCE-CRITERIA.md`.
