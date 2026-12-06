# Testing Gap

> Read-only. Commit `1e725d6`. Counts were run, not estimated.

---

## 1. What passes today

| Suite | Tests | Command | Job |
|---|---|---|---|
| `engine/` unit | 65 | `cargo test -p flowget-engine` | `backend` |
| `domain/` | 34 | `cargo test -p flowget-domain` | `backend` |
| root `src/` (old app) | 86 | `cargo test` | `backend` |
| `app/rules` | 12 | `cargo test` in `app/rules` | `desktop` |
| UI | 15 | `npm test` | `app` |
| contrast gate | 50 pairs | `npm run check:contrast` | `app` |
| extension | build check | `desktop`/`extension` jobs | 2 |
| **total** | **212 + 50 pairs** | | **7/7 green** |

All of it is genuine. None of it is the test that decides whether the product works.

---

## 2. The missing test, in one line

> **No test asserts that a byte reached a file.**

Every download test in the repository tests the engine in isolation
(`engine/tests/no_ui.rs`) or the store's statuses (`app/rules/src/store.rs`). There
is no test that goes:

```
command → adapter → engine::spawn → HTTP server → file on disk → event emitted
```

because the adapter does not exist and no command reaches the engine. The
`app` job builds the frontend against `DemoBackend`, so the UI's 15 tests pass on
fabricated data.

---

## 3. Coverage by requirement

| Requirement (master spec) | Has a test? |
|---|---|
| PendingApproval cannot start | **yes** (12 rules tests) |
| A batch validates before mutating | **yes** |
| Segmented transfer correctness | **yes** (engine) |
| Resume after interrupt | engine unit tests only, no end-to-end |
| HTTP 416 | engine unit test |
| Checksum mismatch | engine unit test |
| **Approval survives restart** | **no** — nothing persists |
| **Capture arrives from the browser** | **no** — no native-messaging listener in the new shell |
| **Duplicate capture is deduped** | **no** |
| **Audit log records the start** | **no** |
| **SSRF / private-network refusal** | **no** |
| **Disk full** | **no** |
| **File already exists** | engine only |
| **Migration from `state.json`** | **no** |
| **UI shows the backend's real error** | **no** — `attempt()` toasts a string |
| **Frontend reconnects after a backend restart** | **no** |

---

## 4. Testability problems in the current design

| # | Problem | Consequence |
|---|---|---|
| T1 | `Store` hard-codes `seed_downloads()` in `new()` | A test cannot start from an empty database; every test asserts against demo rows |
| T2 | `App` is constructed inside `builder()` | A test cannot inject a store or an engine |
| T3 | `commands.rs` takes `State<'_, App>` and does I/O inline | No seam to substitute the engine |
| T4 | `DemoBackend` is 228 lines of simulation with **no test of its own** except the store contract | The demo can drift from the Rust shapes and nothing fails |
| T5 | The UI test file `demo.test.ts` asserts demo behaviour, so it will have to be **rewritten**, not deleted, when the real backend arrives | keep, repurpose |
| T6 | No test server for the shell | The old app's HTTP tests are in `engine/`; the shell needs the same |

Item T1 is the one to fix first: `Store::new()` cannot be honest until there is an
`open(path)` that returns an empty database when there is no file.

---

## 5. What the CI does not do

| Gate | Status |
|---|---|
| `cargo clippy -- -D warnings` | **yes** |
| `cargo fmt --check` | **yes** |
| `tsc --noEmit` | **yes** |
| `vite build` | **yes** |
| `npm run check:contrast` | **yes** |
| `tauri build` (packaging) | **yes**, on tag only |
| integration test with a real HTTP server | **no** |
| migration test with a real `state.json` | **no** |
| installer smoke test | **no** |

---

## 6. Verdict

212 passing tests and not one of them would notice if every download in the
product did nothing. That is not a criticism of the existing suites — they test
what they were written to test — it is the shape of the gap. The first new test
must be the end-to-end one, and it should be written **before** the adapter, so
the adapter is written against it.
