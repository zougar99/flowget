# Backend Integration Gap

> Read-only. Commit `1e725d6`. Every claim has a file and a line.

---

## 1. What the shell has, and what it does

`app/src-tauri/src/lib.rs:20-33` registers **12 commands**. Each one is a method on
`flowget_rules::store::Store`, which is a `Mutex<Inner>` holding `Vec<Download>`,
one `Settings`, and `Vec<Category>` (`store.rs:7-13`).

| Command | File:line | What it really does |
|---|---|---|
| `bootstrap` | `commands.rs:12` | clones the seeded Vec |
| `get_downloads` | `commands.rs:17` | clones the seeded Vec |
| `start_items` | `commands.rs:22` | sets `status = Starting`. **No engine call.** |
| `pause_items` | `commands.rs:27` | sets `status = Paused` |
| `resume_items` | `commands.rs:32` | sets `status = Starting` |
| `cancel_items` | `commands.rs:37` | sets `status = Cancelled` |
| `retry_items` | `commands.rs:42` | sets `status = Queued` |
| `approve_items` | `commands.rs:47` | sets `status = Queued` |
| `reject_items` | `commands.rs:52` | sets `status = Cancelled` |
| `delete_items` | `commands.rs:57` | removes the row; refuses `delete_file` |
| `update_settings` | `commands.rs:68` | replaces the struct in memory |
| `reveal_path` | `commands.rs:73` | opens the platform file manager |

Four of these are honest (the transitions, the refusal, the settings). The six
that sound like download operations are **state edits that no thread observes**.

`Bootstrap.engine` (`store.rs:34`) is a literal:

```rust
engine: Engine { running: true, connections: 8, host: "flowget-engine".into() }
```

The window will say the engine is running with eight connections whether or not a
single byte has ever been requested. A UI that shows an engine status line from
this value is showing a constant.

---

## 2. What exists that should have been used

`engine/src/engine.rs` exports a real, working API:

```rust
pub fn spawn(task: Download, options: EngineOptions)
    -> (Arc<TaskRuntime>, thread::JoinHandle<()>);        // :646

impl TaskRuntime {
    pub fn snapshot(&self) -> LiveProgress;               // :410
    pub fn request_pause(&self);                          // :414
    pub fn request_cancel(&self);                         // :418
    pub fn set_limit_kbps(&self, kbps: u32);              // :353
    pub fn segment_states(&self) -> Vec<SegmentState>;    // :377
}

pub fn probe(url, referrer, profile) -> Result<Probe, String>;  // :1297
pub fn host_limit(url) -> Option<usize>;                        // :51
pub fn set_global_limit(kbps: u32);                             // :307
```

`LiveProgress` (`engine.rs:115`) carries what the UI needs: downloaded bytes,
total, speed, per-segment state, live status. This is exactly the data the 17
events in the master contract are supposed to carry.

**The gap is a translation layer, not a missing engine.** That is the single most
important sentence in this audit, because it decides the size of the work: the
download machinery exists, is tested, and shipped in v0.7.2. What does not exist
is the adapter that turns `LiveProgress` into Tauri events and
`start_items` into `engine::spawn`.

---

## 3. Two `Download` shapes

| Field | `domain/src/model.rs` (engine's) | `app/rules/src/model.rs` (shell's) |
|---|---|---|
| identity | `id: u64`? | `id: String` (`"d1"`, `"c3"`) |
| url | `url: String` | `url: String` |
| destination | `save_path` | `save_dir` |
| byte counters | `downloaded`, `total_size` | `downloaded`, `size` |
| status | `Status` (old enum) | `Status` (9 states incl. `PendingApproval`) |
| source | none | `Source` (8 variants) |
| error | `error: Option<String>` | `error: Option<String>` |

These are **two different domain models for the same noun**. Any adapter has to
choose one, and the correct choice is the one that has `PendingApproval` and
`Source` — the shell's — because the authorization requirement lives there. The
engine's model is then a *transport* struct built at spawn time.

**Decision recorded:** the shell's `Download` is the domain object; the engine's
is constructed from it by the adapter, never the other way round.

---

## 4. Events

`app/src-tauri/src/lib.rs` contains no `emit` call.
`app/src/lib/api.ts:34` listens on channel `"core"`.
`store.rs` has no `AppHandle`.

So in the desktop build: **zero events reach the UI**. The UI's `boot()` awaits
`onCoreEvent`, gets a listener that will never fire, and then renders whatever
`bootstrap()` returned once. Any status change the commands make is invisible
until the window is reopened.

`grep -rn "emit" app/src-tauri/src/` → no results.

---

## 5. Lifecycle

| Requirement | State |
|---|---|
| Engine initialization at startup | **MISSING** — `App` holds only the store |
| Engine shutdown on window close | **MISSING** — no `on_window_event`, no `RunEvent::Exit` handler |
| In-flight task registry | **MISSING** — nothing maps `Download.id` → `Arc<TaskRuntime>` |
| Progress poller | **MISSING** |
| Recovery on restart | **MISSING** — and the store reseeds demo rows on every start |

`app/src-tauri/src/lib.rs:28` installs the tray in `setup` and returns. The window
has no close handler, so closing the window while (hypothetically) a transfer is
running would neither stop it nor save it.

---

## 6. Error propagation

Commands return `Result<(), String>` (`commands.rs` `type R`). The message is
formatted with `{:?}` on the status enum, so the user reads:

```
Ubuntu 24.04.1 Desktop amd64.iso: PendingApproval -> Starting is not a transition
```

for the commonest case. The dedicated branch above it produces `"... needs
approval first"`, which is better, but the batch path reports the first failure
and the caller cannot tell a rule refusal from an I/O error. The master contract
asks for **versioned typed errors**; there are none.

---

## 7. What the backend gap *is*, in one table

| Layer | Exists | Missing |
|---|---|---|
| Engine | everything | — |
| Domain (with authorization) | everything | — |
| Adapter (domain ↔ engine) | — | **the whole thing** |
| Task registry (`id → TaskRuntime`) | — | **the whole thing** |
| Event bridge (`LiveProgress → events`) | — | **the whole thing** |
| Persistence | — | **the whole thing** |
| Lifecycle (init, shutdown, recover) | — | **the whole thing** |
| Typed errors | — | **the whole thing** |

Everything in the right column is new code that has a **place to plug into** on
one side (`engine::spawn`) and **a consumer waiting** on the other (`api.ts`). No
existing real functionality has to be removed to make room for it — which is why
this work is a wiring job and not a rewrite.
