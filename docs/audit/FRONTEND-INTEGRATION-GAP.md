# Frontend Integration Gap

> Read-only. Commit `1e725d6`.

---

## 1. The frontend is better than its data

`app/src` is 1 804 lines, 15 tests, strict TypeScript, a design system with tokens
and a measured contrast gate. It has **one** architectural virtue that matters
here: **every backend call goes through `lib/api.ts`** and every screen reads
state from `lib/store.ts`.

```
App.tsx ─┐
views/* ─┼─→ store.ts ─→ api.ts ─→ invoke | DemoBackend
components ┘
```

Verified by grep: no file under `app/src/views/` or `app/src/components/` imports
`api.ts` except `Pending.tsx` and `Settings.tsx`, and those two import the object,
not `invoke`. Nothing imports `@tauri-apps/api` directly. **The seam is clean.**

That means swapping the demo for the real backend is a change at one file — `api.ts`
— plus adding the shapes the new commands need. It does **not** mean the screens
are done: see §3.

---

## 2. The demo backend, exactly

`app/src/lib/demo.ts` (228 lines):

| Line | What it does |
|---|---|
| `106` | `setInterval(() => this.tick(), 500)` — the only thing that ever moves a download |
| `115` | `const target = (6 + Math.random() * 5) * MB` — a fabricated speed |
| `116` | `d.speed = d.speed * 0.7 + target * 0.3` — smoothing so the fake looks real |
| `117` | `d.downloaded = Math.min(d.size, d.downloaded + d.speed / 2)` — invented bytes |
| `129` | `if (Math.random() < 0.35)` — a download sometimes completes |
| `132` | emits `toast "completed"` for work that never happened |
| `148` | `stats()` sums the fabricated speeds |
| `221` | `"Would open ${path} in Explorer (desktop build only)"` |

It is reached **only when `__TAURI_INTERNALS__` is absent** (`api.ts:20-27`), i.e.
in the browser preview and in vitest. In the desktop build the same commands go to
Rust, whose `start_items` sets a status and stops.

**Therefore the desktop build is worse than the preview**: the preview at least
animates. Neither downloads. A user who installs v0.8.0, starts a download, and
watches a progress bar that never moves is seeing the honest behaviour of a shell
with no engine behind it.

---

## 3. Screens: what is real and what is absent

| Screen (master spec) | File | Real? |
|---|---|---|
| Dashboard | `views/Dashboard.tsx` | layout yes, numbers from demo |
| All / Active / Queued / Completed / Failed / Paused | `App.tsx` `rowsFor` | yes, filter only |
| Pending approval | `views/Pending.tsx` | **yes** — the approval flow is correct and refuses |
| Settings | `views/Settings.tsx` | yes, in memory only |
| Download details | — | **absent** |
| Scheduler | — | **absent** |
| Categories | — | **absent** (model has them) |
| Browser integration | — | **absent** |
| Video downloads | — | **absent** |
| Torrent | — | **absent** |
| History | `rowsFor` "history" | reuses the completed filter |
| Connection statistics | — | **absent** |
| Notifications | `components/Toasts.tsx` | toasts only |
| Security center | — | **absent** |
| Logs & diagnostics | — | **absent** |

The `View` union (`types.ts:72`) has 10 members. Eight screens have no route at all.

---

## 4. Specific defects found by reading

| # | File:line | Defect | Severity |
|---|---|---|---|
| F1 | `api.ts:26` | `demo.invoke.bind(demo)` — a bound copy of a *demo* is stored in `invokeImpl`; if `inTauri` is ever false in a packaged build (it is not today), every command silently goes to the demo | low (documented) |
| F2 | `store.ts:74` | `error` is set on a failed `bootstrap` and **never rendered** — `App.tsx` does not read `state.error`. A failed boot shows an empty window | **medium** |
| F3 | `api.ts:35` | listens on channel `"core"`; nothing in Rust emits it. Dead listener in the desktop build | **high** |
| F4 | `demo.ts:221` | user-facing string says "desktop build only"; in the desktop build `reveal_path` works, so the message is only ever seen in the preview — acceptable, but it is demo copy in production source | low |
| F5 | `Dashboard.tsx` | renders `stats.freeDisk` from `118 GB`, a constant in `store.rs` | medium |
| F6 | every view | no loading state, no error state, no offline state; `state.ready` is read but a failed boot and a slow boot look the same | medium |
| F7 | `types.ts:97` | `CoreEvent` has 4 variants; the contract has 17. Progress, approval, failure, and engine status cannot be expressed | **high** |
| F8 | `App.tsx` | no keyboard focus management between views; `Esc` clears selection globally | low |

---

## 5. What the frontend needs from the backend, precisely

To make the existing screens real, the backend must supply:

1. `bootstrap` returning **persisted** downloads, categories, settings, stats, and
   a real `engine` status.
2. `get_download_details(id)` — the details screen needs segments, headers, checksum.
3. A `download_progress` event carrying `{ id, downloaded, size, speed, eta, status }`.
4. `download_pending_approval`, `download_started`, `download_completed`,
   `download_failed`, `download_cancelled` as **discrete** events — the current
   `updated` event (the whole list, every 500 ms) is a demo shortcut that will not
   survive a real queue.
5. `engine_status_changed` so the status bar stops lying.

Item 4 is the important design note: re-sending the entire download list on every
tick is fine for nine rows and will not be fine for nine hundred. The event
contract in the master spec already says this; the demo does not.

---

## 6. Verdict

The frontend is **not** the problem. It has a clean seam, a tested design system,
and one screen (Pending approval) that already implements the hardest product rule
correctly. Five things must change: `api.ts` must stop falling back silently, the
event types must widen to the contract, the boot error must be rendered, the
details screen must exist, and four more screens must be added. Everything else in
`app/src` can stay.
