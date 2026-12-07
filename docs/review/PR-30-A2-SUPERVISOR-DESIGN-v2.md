# PR #30 — A2 Supervisor Design v2

**Status: design for review only. NO-GO for implementation or merge.**

Baseline: `8ed4188043d39336639e3ae3eb33723aa9c33560`. Scope is the A2 reliability gate. S19, authorization, Prism, frontend changes and data migration are outside this design. This revision supersedes the proposal to transfer worker handles to the supervisor during `App::drop`.

## 1. Objectives and non-guarantees

- A process-owned Supervisor State is the sole long-lived owner of ticker and download worker `JoinHandle`s. `App` retains worker IDs/generations and cancellation capabilities, not final handle ownership.
- `App` shutdown and last external `App` drop close admission and request cancellation. They do not join workers or perform a late handle handoff.
- A single shutdown deadline bounds the requested waiting policy. Expiry is reported; it does **not** stop a thread or prove a download completed.
- Supervisor State has a lifetime independent of the `App` and of the Reaper thread. A failed Reaper must not itself destroy the records or handles held by that State.
- Process termination is the limit of in-process tracking. Process abort, OS termination, unrecoverable allocation failure and power loss cannot be represented as graceful worker completion. This design does not guarantee a worker finishes or that data survives those events.
- Wall-clock scheduling, allocator behavior and OS calls cannot be absolutely bounded by Rust code. The implementation must specify which operations are nonblocking or deadline-bounded, and return incomplete status instead of claiming an absolute system-wide bound.

## 2. Components and ownership

### Process runtime and Supervisor State

A process-owned root maintains Supervisor State independently of `App` clones and independently of the Reaper's stack or thread lifetime. Its concrete initialization, failure handling and process-exit policy are design decisions still to be resolved before implementation. It holds worker records keyed by a non-reused `WorkerId` plus generation. A record includes:

- worker kind and owning application lifecycle ID;
- cancellation signal and admission/start-gate state;
- registration status and the single owned `JoinHandle`, when created;
- execution and cleanup outcomes, kept distinct from a download's domain status;
- panic or supervisor/reaper error information and whether cleanup remains outstanding.

No registry entry or `App` clone becomes an alternate owner of the same handle. A ticker worker must not retain the process owner's handle to itself or accidentally extend the last external `App` lifetime. Define an explicit last-external-owner lifecycle; worker-only references must not count as external owners.

### Reaper

The Reaper monitors Supervisor State and joins finished workers. It does not own the State exclusively and must not wait on a stuck worker before inspecting others. A Reaper failure changes supervisor health to `Degraded` / `SupervisorUnavailable`; the State remains reachable, and recovery attempts or an explicit operator/application policy determine whether a Reaper is restarted. While tracking cannot be guaranteed, new starts are rejected.

On restart, the Reaper scans all records, including workers that completed while it was unavailable. Worker panic must be recorded separately from completion; it must never be reported as download success. A reaper panic and an individual worker panic are separate events.

### JoinHandle Consumption and Reaper Panic Boundary

**Ownership and successful joining are different facts.** Before a join begins, Supervisor State owns the handle and the record identifies it. Once the handle moves into a Reaper's joining operation, State no longer owns that handle: the record must explicitly say `Joining`, identify the joining owner, and must not claim the handle is still present in State or that `join` completed. `JoinHandle::join(self)` consumes the handle; only a returned result that has been recorded in the process-owned State permits a `Joined` outcome. This is in-process recording, not a claim of persistent storage. A worker's panic (`join` returning `Err`) must be distinguished from a panic of the Reaper itself.

A Reaper panic **after taking the handle but before calling `join`** can drop the handle during unwinding, detaching the thread if it is still running. A panic **after `join` consumes the handle but before its result is recorded** can leave the result unknown and cannot be repaired by looking for the handle in State. `is_finished()` is not evidence that `join` returned or that its result was recorded. A Reaper restart can inspect surviving State records and State-owned handles, but cannot automatically restore a handle already moved away or consumed.

Place `catch_unwind` around the appropriate Reaper operations as defense in depth, subject to the configured panic strategy and other Rust limitations. It can report an unwind caught at that boundary; it is **not** a guarantee that a handle already dropped or consumed can be recovered, and it does not handle aborts or process termination. The implementation must specify what data and ownership remain available at each unwind point, including lock poisoning and failures while recording a result.

If a Reaper panic crosses the `Joining` boundary without a recorded result, preserve the record as an explicit **join outcome / ownership unknown** failure, mark supervisor health degraded or unavailable, expose that cleanup is incomplete, and reject new starts whenever reliable ownership cannot be guaranteed. Do not mark the worker joined or the download successful, retry `join` on a consumed handle, silently erase the record, or claim automatic recovery. Existing State-owned handles remain tracked; the affected handle must not be represented as State-owned once moved. Recovery may resume scanning other records only under a documented safe policy.

For a stronger ownership guarantee, a design would need to define the Reaper as a separately reliable owner throughout `Joining`, with an explicit failure policy and testable transfer/consumption boundaries. That guarantee is **not established** by this document. If the selected primitives cannot provide it, disclose the limitation and keep the reliability gate **NO-GO**; a process abort or unrecoverable resource failure remains outside in-process guarantees.

## 3. Spawn and registration protocol

Ownership is designed in from worker creation, not transferred at App Drop. The following is a target protocol; its implementation and failure paths require review:

1. Check supervisor health and admission. Reserve a unique worker ID and a registration slot in process-owned State **before** attempting spawn. Capacity reservation and all fallible setup (including `try_reserve` where appropriate) must fail closed and report the error. A poisoned lock must not be silently ignored or cause a new worker to start without tracking.
2. Create a closed start gate. The worker wrapper may start executing, but the download/ticker body must not run until registration commits and the gate opens. If the gate is cancelled or its creator fails, the wrapper exits without performing work.
3. Attempt `thread::Builder::spawn`. If spawn fails, cancel the reservation and return the error; no worker exists. If spawn succeeds, the returned handle must immediately be placed under a failure-safe owner associated with the reserved slot, before the gate opens. There is necessarily a short handoff from Rust's `spawn` return value to that owner: the implementation must protect this window against ordinary errors and unwinding, and explicitly explain what is and is not guaranteed under process abort/OOM. It must not assert that the returned handle physically appears in State before `spawn` returns.
4. Commit the handle, worker identity, cancel signal and gate state atomically with respect to supervisor health and concurrent shutdown. Only after commit may the gate open. If registration, health validation or shutdown wins before commit/open, keep ownership, cancel the gate, and reap the wrapper; do not run its body or drop its handle.
5. Return the worker identity and cancellation capability to `App`. Reject stale identities and avoid reusing generations. Registration, start-gate opening, replacement and shutdown need defined linearization points.

A channel send is not a registration guarantee unless failure returns ownership and the failure path is safe. Pre-reserving a map slot does not by itself make mutex acquisition, poisoning, shutdown or panic harmless. Allocation failures that abort the process cannot be recovered by an in-process protocol.

## 4. Shutdown, Drop and admission

Use one shared coordinator for manual and ticker reconciliation. Permit acquisition and admission closure have one synchronized linearization point: either a pass is admitted before closure or is refused after it. The coordinator tracks already-admitted passes until they exit; a timeout is reported, not treated as completion. Check how worker spawn admission interacts with lifecycle closure as well.

Proposed API (names and exact types are illustrative):

```rust
shutdown(deadline: Instant) -> ShutdownReport

struct ShutdownReport {
    admission_closed: bool,
    cancellation_requested: usize,
    workers_completed: usize,
    workers_joined: usize,
    workers_still_running: Vec<WorkerId>,
    worker_panics: Vec<WorkerId>,
    supervisor_status: SupervisorStatus,
    deadline_exceeded: bool,
}
```

The report must distinguish unknown, in-flight and successfully joined states; it must not equate worker completion with validated download completion. `shutdown` signals cancellation independently of the ticker-manager lock and waits using the remaining portion of **one** deadline. Repeated calls are safe and can observe later joins. An admitted reconciliation or non-cooperative worker may remain active and owned after timeout.

The last external `App` drop requests closure/cancellation without `join` or late handle transfer. The design must define a nonblocking or otherwise bounded signal path, including manager/coordinator contention and poisoning; it must not claim bounded Drop while relying on an unbounded mutex or filesystem operation. Internal worker views must not inadvertently invoke last-external-owner cleanup.

Tauri window close and process exit need an explicit policy for `ShutdownReport` with outstanding workers: report the incomplete state, decide whether the user can retry/wait/exit, and never silently call it a clean shutdown. User-facing policy is a design decision, not a reason to implement unrelated UI in A2.

## 5. Registry identity and I/O

1. Under the appropriate synchronization boundary, capture task generation, runtime identity and row/path/version needed for verification.
2. Release the global registry lock before `path.is_file()` and other blocking I/O.
3. Re-enter the synchronization boundary and verify current generation/runtime and row/path/version still match the captured values.
4. Validate the state transition and apply state **and metadata** atomically with that identity verification; only remove the matching task after a successful applicable transition. An identity check followed by an unlocked store mutation is not sufficient.

The implementation must specify which lock/transaction protects both registry replacement and conditional Store update. It must give a global lock order across admission, supervisor, registry, store and runtime and audit every relevant caller for inversions. No filesystem I/O, worker `join`, callback or wait for a thread while holding a global registry/store lock. This protects identity; it does not, by itself, solve S19's old-writer resume/cancel race.

## 6. Deterministic acceptance tests

Use barriers/channels to control the relevant boundaries; timeouts are safety limits, not a substitute for establishing order.

| Scenario | Required evidence |
| --- | --- |
| Slot reservation / supervisor unavailable | Start is refused; no worker body executes and no handle is lost. Inject capacity, poison and health failures. |
| Spawn / registration failure | Reservation is rolled back; if a wrapper exists it cannot run the body and its handle stays owned until joined. Test failures before and after `spawn` returns and before gate opening. |
| Very fast worker | Force scheduling immediately after spawn; prove its body cannot run before the handle is committed and gate opened. |
| Reaper panic | Supervisor State and State-owned handles remain tracked. Inject failures before handoff, after handoff and after `join` consumes the handle; if ownership or outcome cannot be recovered, record it as unknown and degrade rather than assert it remains State-owned. Do not claim the case passes unless the actual join window is covered. |
| Reaper restart | Mark degraded, restart when safe, scan pre-existing records, and reap a worker that finished during the outage. If restart is impossible, reject starts and expose degraded status. |
| Worker panic | Join outcome records worker panic separately from a successful download; cleanup remains observable. |
| Last `App` Drop | Block a worker, drop every external owner, prove Drop returns without waiting, and inspect the independent State to prove the exact handle remains owned; release and prove eventual reap. |
| Shutdown timeout | Hold a non-cooperative worker; report deadline exceeded and the still-running worker, prove it remains tracked, then release and join it on a later pass. Include ticker-manager lock held while verifying the stop signal. |
| Shutdown / admission | Hold one admitted manual pass; close admission; force second manual and ticker attempts and prove neither enters. Report the original pass if it remains active at the deadline. |
| Slow verification / replacement | Block the actual file verification seam, prove an unrelated registry operation progresses, replace the same ID, then prove the stale verdict neither mutates replacement state/metadata nor removes it. |
| Clone lifecycle | Concurrent starts through multiple external clones create only one logical ticker; repeated stop/shutdown is safe. |
| Process exit | Document the in-process tracking boundary; no claim that process exit gracefully completed stuck workers. |

Retain automatic completion, paused-state preservation, existing lifecycle tests and a valid pre-PR negative control. Execute the complete root suite, shell unit/integration tests and full CI against the exact final SHA. Clearly separate local results from CI; no unrun test is a pass.

## 7. Decisions required before implementation

- Concrete process-owned State, allocation/registration reservation, synchronization and startup failure policy.
- Safe handle ownership across Reaper failure, especially the consuming `join` window; what can be guaranteed under panic versus process abort.
- Reaper health detection, restart ownership, recovery and degraded-mode policy.
- Atomic coordination of generation validation with Store mutation, plus audited lock ordering.
- Admission and shutdown linearization points, bounded-wait contract, report semantics, and Tauri incomplete-shutdown policy.
- Deterministic injection seams for each failure without weakening the production path.
- Boundaries that keep the existing S19 race outside this PR without masking it.

**Approval gate:** review this v2 and resolve these decisions before production implementation. PR #30 remains **NO-GO**; no merge without explicit user approval.
