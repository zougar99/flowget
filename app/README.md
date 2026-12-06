# FlowGet — the desktop app

React + TypeScript in `src/`, a Tauri 2 shell in `src-tauri/`, and one contract
between them (`src/lib/api.ts` ⇄ `src-tauri/src/commands.rs`).

## Two backends, one set of rules

| where | what answers | what it proves |
|---|---|---|
| `npm run dev` (a browser) | `src/lib/demo.ts`, in memory | every screen can be looked at before the shell exists |
| the Tauri window | `src-tauri/src/store.rs` | the same rules, in Rust |

The state machine is written twice **on purpose**, and the tests are the contract
between the copies: `Status::can_move_to` in `model.rs` and the `switch` in
`demo.ts` must accept the same transitions. `pendingApproval` leaves only through
approve (→ queued) or reject (→ cancelled) in both.

## Run it

```bash
npm install
npm run dev        # http://localhost:5173 — the UI with the demo backend
npm test           # 13 tests: the state machine + the window
npm run typecheck
npm run build
```

The window (needs Rust and the platform's webview; on Linux: `libwebkit2gtk-4.1-dev`,
`librsvg2-dev`):

```bash
npm run tauri dev
npm run tauri build     # installers in src-tauri/target/release/bundle/
```

## Where things are

```
src/design/tokens.css     colour, type, spacing, motion — semantic tokens only
src/design/app.css        the shell: sidebar, rows, cards, status bar
src/lib/types.ts          the contract's types (camelCase, serde-compatible)
src/lib/api.ts            invoke() inside Tauri, the demo in a browser
src/lib/demo.ts           the in-memory backend, with a tick
src/lib/store.ts          the screen's state + the view filters
src/views/                Dashboard, Pending, Settings, Sidebar
src/components/           DownloadRow, Sparkline, Icons, Brand, Toasts
src-tauri/src/model.rs    Status, Source, Settings + the transition table
src-tauri/src/store.rs    rows, the guard, the seed
src-tauri/src/commands.rs the 12 commands the front end calls
```

## The rule

A capture from a browser, a watch folder, the scheduler, the CLI or the API is
born `pendingApproval` and stays there. `start` on a pending item is refused by
name; only `approve` moves it, and approve queues it — it does not start it.
That is the behaviour the product exists for, so it is a test on both sides.
