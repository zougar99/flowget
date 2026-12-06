# Security Gap

> Read-only. Commit `1e725d6`. This document separates **what is proven** from
> **what is claimed**, because the user's hard requirement is that nothing
> downloads without explicit permission.

---

## 1. The authorization gate — what is real

`app/rules/src/model.rs` defines nine statuses including `PendingApproval` and
`Rejected`; `Source::initial_status` maps each of the eight capture sources to its
starting state. `Store::transition` (`store.rs:64-90`) enforces:

1. An unknown id is refused by name.
2. `PendingApproval → …` is refused unless the target is `Queued` or `Cancelled`,
   with the message *"needs approval first"*.
3. `Status::can_move_to` decides everything else.
4. **Validation happens for the whole batch before any row mutates**, so a batch
   with one illegal id changes nothing (`store.rs:70-79`).

Tests in `store.rs` that prove it: `start_on_a_pending_item_is_refused_by_name`,
`a_batch_with_one_illegal_id_changes_nothing`, `completing_skips_verification_is_refused`,
`a_capture_from_a_browser_waits`, `a_manual_add_is_queued`.

**This is good code and it is the product's core promise.** It stays.

## 2. Where the gate is weaker than it looks

| # | Finding | Severity | Evidence |
|---|---|---|---|
| S1 | The gate lives in an **in-memory store**. A restart loses every `PendingApproval` row, so "approval survives restart" cannot be tested and is not true. | **high** | `store.rs:18` `Mutex::new(Inner{…})` |
| S2 | There is **no audit log**. The requirement "an audit event per start" is unmet; nothing records who approved what and when. | **high** | no table, no file |
| S3 | `add_capture` assigns `id = format!("c{}", len + 1)`. Delete a row, add a capture, and **you get an id that already exists**. | **high** | `store.rs:100` |
| S4 | `add_capture` sets `save_dir` to a hard-coded `C:\Users\you\Downloads` on every platform, and `category: "docs"` is a constant. | medium | `store.rs:104` |
| S5 | `Store::new()` seeds six rows with `Status::Downloading` and `Source::Chrome`. A first run shows downloads that never happened. | **high** (it is the user's exact complaint, in the demo) | `store.rs:184` |
| S6 | No URL validation anywhere in the shell: no scheme allow-list, no SSRF check, no private-network policy. | **high** | `commands.rs` has no URL parsing |
| S7 | No credential handling. The engine has `RequestProfile` with headers; the shell never sets one, so cookies/auth cannot arrive — which is currently safe but also means authenticated downloads are impossible once wiring lands. | medium | `engine.rs:159` |
| S8 | `reveal_path(path)` takes an arbitrary absolute path from the frontend and hands it to the opener. A compromised webview can open any folder. | medium | `commands.rs:73` |
| S9 | `update_settings` replaces the whole struct. The comment claims a partial patch fails at serde. True — but there is **no validation**: `max_connections: 100_000` is accepted. | medium | `commands.rs:68` |
| S10 | The extension's behaviour must be re-verified against §4 of the master spec. | — | see §4 below |

## 3. What the old app does better (and must be carried over)

| Control | Where | State in new app |
|---|---|---|
| URL scheme allow-list | `src/cli.rs`, `src/api.rs` parse and validate | MISSING |
| Token for the local HTTP API | `src/api.rs` | MISSING (no API) |
| Safe filename handling | `engine.rs` `sanitize`/name paths | MISSING |
| Path traversal guard on archive extraction | `engine.rs:2429 extract_archive` | MISSING (not exposed) |
| Policy on redirects | `engine` transfer paths | MISSING |
| Single-writer persistence | `src/inbox.rs` doc comment | MISSING |

The new app inherited the **best** idea of the project (the approval gate) and
none of the **hardening** the old app accumulated over 21 000 lines. That asymmetry
is the security gap.

## 4. Browser integration — what to verify, not assume

`extension-v2/shared/background.js` hands a captured item to the app through
native messaging and keeps the browser's own download when the app declines
(the comment at `core.js:264` says *"a download the user asked for must never be
lost"*). That is the correct design. **It has not been tested end-to-end against
the new shell, because the new shell has no native-messaging listener**:

```
grep -rn "native" app/src-tauri/src/   → no results
```

So today the extension talks to `flowget-host` (the old binary), which feeds
`state.json`, which the new app never reads. The browser path is real and goes to
an application the new build does not contain.

## 5. The security requirements and where they stand

| Requirement (master §Authorization) | Status |
|---|---|
| Captures enter PendingApproval | **proven** |
| Start only by explicit action or a visible approved rule | **proven for the store, unreachable for the engine** |
| Audit event per start | **missing** |
| No secrets in events | n/a (no events) |
| Typed, versioned errors | **missing** |
| Approval survives restart | **missing** |
| URL/scheme/SSRF policy | **missing** |

## 6. Verdict

The gate is real, small, tested, and worth protecting with a regression test the
day the engine is wired in. Everything *around* it is missing: persistence, audit,
id policy, URL policy, and the native-messaging listener that would let the
browser reach this application at all. None of these is hard; all of them are
load-bearing for the product's central promise.
