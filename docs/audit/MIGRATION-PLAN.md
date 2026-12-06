# Migration Plan

> Read-only. Commit `1e725d6`. This is the plan the audit recommends, not one that
> has been executed.

---

## 1. What must not break

From `docs/audit/PHASE1-AUDIT-2026.md` §4.4, re-verified against the tree:

| User data | Path (Windows) | Format | Rule |
|---|---|---|---|
| Downloads, prefs, history | `%APPDATA%\FlowGet\state.json` | JSON | must survive |
| Browser settings | `%APPDATA%\FlowGet\browser-settings.json` | JSON | must survive |
| Inbox | `%APPDATA%\FlowGet\inbox\<id>.json` | JSON | must survive |
| **Extension id** | manifests + registry key | — | **must not change** |
| **Native host name** | `app.flowget` / `flowget` | — | **must not change** |

The last two are not data, they are **identities**. If the host name or the
extension id changes, every installed extension stops working on upgrade. Both
are currently written by `src/native_host.rs` / `src/setup.rs` and by
`extension-v2/*/manifest.json`. The unified app must register the **same** names.

---

## 2. Persistence decision

| Option | Verdict |
|---|---|
| Keep `state.json` | **No** — no transactions, no indexes, no concurrent writer, the whole file is rewritten per change |
| SQLite via `rusqlite` (bundled) | **Yes** — matches Prism, matches what the old app's `inbox.rs` was already working around, and a single file |
| Prism's schema as-is | **No** — it has no `PendingApproval`, no `Source`, no audit table. Adopt its *style* (versioned migrations, WAL) not its columns |

The schema is the shell's: downloads, statuses (9), sources (8), categories,
settings, queues, scheduler, history, **approvals (audit)**, captures,
notifications. Versioned with a `schema_version` table and `PRAGMA user_version`.

## 3. The migration is a reader

```
on startup:
  if db exists                     → open, run pending migrations
  else if state.json exists        → parse, validate, INSERT inside one transaction,
                                     write state.json.migrated, keep the original
  else                             → new empty db
```

Rules:
1. **Never delete or modify `state.json`.** Rename the marker, not the data.
2. One transaction. A parse failure rolls back and the app starts on the old file
   (read-only) with a visible banner.
3. Validate every record: unknown status → map to `Failed` with the reason kept,
   never dropped silently.
4. Row count and status histogram asserted against the source file.
5. `browser-settings.json` and `inbox/` are read but not migrated; they belong to
   the native host, which keeps using them.

## 4. Rollback

The old app (v0.7.2) keeps reading `state.json`. Because the migration never
touches it, **downgrading is removing the new app** — and that property is
worth the copy it costs.

## 5. What is removed, and when

| Removed | Replaced by | When |
|---|---|---|
| `src/app.rs` (egui window, 15 791) | `app/` React UI | after the new UI passes the same screens |
| `src/design.rs`, `src/logo.rs`, `src/whats_new.rs` | React + tokens | same |
| `app/rules` in-memory store | SQLite-backed store | phase after persistence |
| `DemoBackend` | real commands | kept behind an explicit demo mode |

Nothing is deleted before its replacement has the end-to-end test.

## 6. Order of work

See `docs/audit/IMPLEMENTATION-PLAN.md`. The dependency that governs everything:

```
end-to-end test  →  adapter  →  task registry  →  event bridge
                                        ↓
                              persistence (SQLite)
                                        ↓
                          authorization (audit + policy)
                                        ↓
                              screens that need it
```

The adapter comes before persistence because a persisted status that no thread
can move is still a demo, while an adapter without persistence is a working
download manager that forgets. Working-and-forgetful is strictly better than
remembering-nothing-happened.
