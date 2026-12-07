# FlowGet — where to start reading the audit

The documents in this folder were written against `main` @ `aa961e3` (PR #29
merged); the review is in `docs/review/PR-29-REVIEW.md`. Every claim carries a
file and a line, so each one can be re-checked against the checkout.

## The nine documents

| File | Written at | State |
|---|---|---|
| `FLOWGET-FULL-AUDIT.md` | `aa961e3` | **current** |
| `FLOWGET-ARCHITECTURE.md` | `aa961e3` | **current** |
| `FLOWGET-FEATURE-MATRIX.md` | `aa961e3` | **current** |
| `FLOWGET-SECURITY-AUDIT.md` | `aa961e3` | **current** |
| `FLOWGET-TEST-STRATEGY.md` | `aa961e3` | **current** |
| `BACKEND-INTEGRATION-GAP.md` | `1e725d6` | superseded |
| `FRONTEND-INTEGRATION-GAP.md` | `1e725d6` | superseded |
| `IMPLEMENTATION-PLAN.md` | `1e725d6` | superseded by `MASTER-IMPLEMENTATION-ROADMAP.md` |
| `MIGRATION-PLAN.md` | `1e725d6` | superseded (ADR-007) |
| `PHASE1-AUDIT-2026.md` | `1e725d6` | historical |
| `REPOSITORY-IMPLEMENTATION-MATRIX.md` | `1e725d6` | superseded |
| `SECURITY-GAP.md` | `1e725d6` | superseded |
| `TESTING-GAP.md` | `1e725d6` | superseded |

## Read these first

| Order | File | What it answers |
|---|---|---|
| 1 | `docs/audit/FLOWGET-FULL-AUDIT.md` | what the repo is, measured; Top 21 findings; GO/NO-GO |
| 2 | `docs/review/PR-29-REVIEW.md` | the independent review of the merged PR |
| 3 | `docs/audit/FLOWGET-FEATURE-MATRIX.md` | every capability, one row, with evidence |
| 4 | `docs/audit/FLOWGET-ARCHITECTURE.md` | proposed architecture: IPC, lifecycle, token, DB, browser |
| 5 | `docs/audit/FLOWGET-SECURITY-AUDIT.md` | SSRF, ZIP, gate, extension permissions, residual risk |
| 6 | `docs/audit/FLOWGET-TEST-STRATEGY.md` | L1/L2/L3, what is proven, what is not |
| 7 | `docs/MASTER-IMPLEMENTATION-ROADMAP.md` | the phased plan, ordered by dependency |
| 8 | `docs/IMPLEMENTATION-STATUS.md` | the scoreboard (updated each phase) |
| 9 | `docs/ARCHITECTURE-DECISIONS.md` | ADR-001…008 |

## Verify a claim yourself

Every claim carries `file:line`. Three examples:

```bash
# 1. The reconciler has no production caller
grep -rn "reconcile_once" app/src-tauri/src/
#    → only lib.rs:108 (the definition)

# 2. The UI never calls add_download
grep -rn "add_download" app/src/
#    → nothing (the Add URL button toasts)

# 3. Resume detaches the writer
sed -n '81,98p' app/src-tauri/src/commands_api.rs
#    → app.forget(id) with no join before a second service.start
```

## Reproduce the test suite

```bash
cargo test                                             # engine + domain + legacy app
cd app/rules && cargo test                             # the rules crate
cd app/src-tauri && cargo test --test app_path --test download_e2e -- --nocapture
cd app && npm ci && npm run typecheck && npm test && npm run build
```

CI: `.github/workflows/ci.yml` (7 jobs). Last green run of the merged code:
https://github.com/zougar99/flowget/actions/runs/47731252139

## State of the product, one paragraph

The engine downloads, the rules enforce a nine-state machine, and the command
layer reaches the disk (12/12 tests). The window still cannot start a download,
hear a progress event, or remember anything after a restart, and the reconciler
has no caller outside the tests. That gap — not a missing feature — is the next
work, and `docs/MASTER-IMPLEMENTATION-ROADMAP.md` §3 is the exact plan.
