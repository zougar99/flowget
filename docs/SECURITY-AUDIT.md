# Security Audit

> Base `299c547`. Read-only. The product's central promise is that **nothing
> downloads without explicit permission**; this document asks how close the code
> is to that promise, and where it is not.

---

## 1. The promise, and the two gates that carry it

| Gate | Where | Strength |
|---|---|---|
| The store's transition guard | `app/rules/src/store.rs` `transition()` | **Real.** Validate-then-mutate, named refusals, a batch with one illegal id changes nothing, 12 tests. |
| The service's `authorize()` | `app/src-tauri/src/service.rs` | **Weak.** It is called with the literal `Status::Queued` (`commands.rs:59`, `:100`), so it cannot refuse. |

The second gate was added in B2 to be defence in depth. It is currently
decoration.

**Confirmed:** H1 in `docs/CONFIRMED-BUGS.md`.

## 2. Can anything reach the engine without approval?

Today, three ways:

| Path | Status |
|---|---|
| `commands::start_items` | Correct: the store refuses `PendingApproval` before the spawn |
| `DownloadService::start()` called from anywhere else | **Open.** The service checks nothing; only its callers do |
| `flowget_engine::spawn` directly | **Open.** It is a public API; any future module can call it |

The fix is structural, not a check in three places: make the gate produce a
**token** that `spawn` requires.

```rust
pub struct Authorized(Download);          // only Store can build one
impl Store {
    pub fn begin_download(&self, id: &str) -> Result<Authorized, String> { … }
}
impl DownloadService {
    pub fn start(&self, ok: Authorized) -> Result<…> { … }
}
```

A caller that has not passed the gate cannot call `start`, and the compiler
says so.

**Test:** `a_pending_row_cannot_reach_the_engine_even_with_a_direct_call`,
`the_service_cannot_be_started_without_a_token`.

## 3. `require_approval`

| | |
|---|---|
| Where | `app/rules/src/model.rs` (field + default `true`), `store.rs` `Source::initial_status()` |
| Behaviour | The setting is stored, shown in Settings, and **never read**. Capture policy is decided by source alone. |
| Severity | **High** — the user's most important control is a switch that does nothing |
| Fix | `add_capture` consults `settings.require_approval` **and** the source policy; turning it off is an explicit, visible, audited action; the default stays `true` |
| Test | `turning_approval_off_is_honoured_and_recorded` |

## 4. Sources and their starting state

| Source | `initial_status` today | Should be |
|---|---|---|
| Manual | `Queued` | `Queued` (the user typed it) |
| Chrome / Firefox | `PendingApproval` | `PendingApproval` |
| Watch folder | `PendingApproval` | `PendingApproval` |
| Scheduler | `PendingApproval` | `PendingApproval` unless the task was approved |
| CLI / API | `Queued`? | `PendingApproval` unless a trusted policy says otherwise |
| Recovery | — | the state it had; **never** auto-start an unapproved one |

**Confirmed by code:** the mapping exists and is per-source; it does not consult
the setting (H8), and the CLI/API row needs checking against the contract's
"pending unless explicitly trusted".

## 5. URL and network policy

`service.rs` `prepare()` checks one thing: `matches!(scheme, "http" | "https" | "ftp")`.

Missing, all **Medium**:

- no refusal of `127.0.0.0/8`, `169.254/16`, `10/8`, `172.16/12`, `192.168/16`
  for a **capture** (a typed address may be allowed, a captured one must not be)
- no redirect policy or limit
- no maximum size
- no `Content-Disposition` filename sanitisation (the engine names by URL)
- no archive-extraction limits exposed to the shell

The old app had some of this in `src/api.rs` and `src/cli.rs`. The new shell has
never had it.

## 6. Filesystem

| Control | State |
|---|---|
| Path traversal in a filename | **Refused**, `safe_name`, with tests |
| Windows reserved names (`CON`, `NUL`, `AUX`, `COM1`…) | **Not refused** (L3) |
| Overwrite an existing file | **Refused**, `free_name` — with a TOCTOU window (L2, RISK) |
| `reveal_path` on an arbitrary path | **Open** — any absolute path from the webview reaches the opener (H6) |
| Destination outside the save roots | **Not checked** |

## 7. Browser integration

- The extension id and host name **must not change**; nothing in B2 touched them
  (`git diff 299c547~1..299c547 -- extension-v2/` is empty).
- The new shell has **no native-messaging listener**; today the extension talks
  to the old binary. So "the browser cannot start a hidden download" is true
  because the browser cannot reach this app at all — not because of a check.
  That is a temporary and fragile kind of safety, and it must be replaced by a
  listener that funnels into `add_capture` → `PendingApproval`.

## 8. What to test before this can be called secure

1. Every source, through the real Tauri command surface, cannot start.
2. `PendingApproval` cannot transition automatically, including across a restart.
3. A capture pointing at a loopback address is refused.
4. Approval writes an audit row (does not exist yet).
5. A rejected download writes nothing and the browser keeps its file.
6. Duplicate captures produce one row.

## 9. Verdict

The **model** is right and tested; the **enforcement** is one call site away
from being real, and one of the two gates is fed a constant. The unsafe state is
not exploitable today because nothing external can reach the shell — which is
also why most download features are not reachable today. Both facts change with
the same piece of work, and that work is item 5 of the P0 list.
