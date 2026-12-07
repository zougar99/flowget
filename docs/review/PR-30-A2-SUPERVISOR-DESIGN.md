# PR #30: A2 worker ownership design (proposal, not implemented)

Baseline reviewed: `8ed4188043d39336639e3ae3eb33723aa9c33560`. PR #30 remains **NO-GO**. This document is a design for review, not a claim that the current implementation satisfies it. No Prism, S19, authorization, frontend, or migration changes are included.

## Problem and constraints

Rust cannot forcibly stop a stuck thread safely, and `JoinHandle` has no timed `join`. A deadline bounds the caller's wait; it does not prove that the worker stopped. Dropping a handle detaches its thread. The current ticker `Drop` joins without a deadline, while download handles retained in the registry can be detached when the last registry owner is dropped. A path metadata operation currently holds the global task-registry lock.

## Proposed ownership model

1. Introduce a **process-lifetime supervisor**, shared across the application's external clones, independent of the `App` and ticker worker's ownership graph. Before starting any worker, the application must know that a supervisor able to accept its handle is available; startup failure must be explicit.
2. Give each worker an immutable identity/generation, its cancellation signal and exactly one owner of its `JoinHandle`. Define ownership transitions explicitly: `starting -> registered -> stop requested -> completed -> joined`, and `registered -> stop requested -> transferred to supervisor -> completed -> joined`. Transfer of ownership must be atomic: on a failed handoff the sender still owns the handle. Avoid a state in which concurrent shutdown, completion, registry replacement or Drop can consume or overwrite the same handle twice.
3. `shutdown(deadline)` closes admission and signals cancellation without needing the ticker-manager lock. It requests worker cancellation, waits only within one shared budget, and reports explicitly whether anything remains. Timed-out handles must remain owned by the supervisor; timeout does **not** mean termination. A repeated shutdown/reap is safe.
4. `Drop` requests cancellation and hands outstanding handles to the already-running supervisor; it does not wait for their completion. Do not start a potentially blocking cleanup thread from `Drop`, silently discard a failed handoff, or call an unbounded join there. Design the handoff and synchronization so neither a full queue nor a contended lock can make `Drop` unbounded. If this cannot be guaranteed with the selected primitives, keep the gate NO-GO and document the failure mode instead of silently detaching.
5. The supervisor tracks timed-out workers independently of `App` and reaps them after completion. It must not wait for one stuck worker before inspecting other workers. Handle panics and supervisor failure observably; do not interpret `is_finished` or a timeout as proof of successful download. Specify how supervisor creation failure, channel disconnection, allocation/resource failure and process exit are handled before implementation. Process termination ends all in-process tracking; it cannot guarantee completion or safe persistence of a stuck thread.

The exact mechanism (e.g. an already-started process-owned service and nonblocking ownership transfer) needs a concrete failure-safe implementation. A global mutex with an unconditional lock or an unbounded channel with an ignored send error is not sufficient by itself. A supervisor thread also needs explicit lifetime ownership; do not merely replace one detached worker with an untracked reaper.

## Admission and shutdown linearization

Replace the current independent stopping flag/checks with one coordinator whose synchronized state defines the admission linearization point. Closing admission and acquiring a permit must be ordered atomically. After closure, neither ticker nor manual callers can acquire a new permit. Already-admitted reconciliation must be tracked and its completion, timeout and ownership reported; shutdown must not falsely assert it stopped. Test the race with barriers at the actual admission boundary. This design does not solve the separate S19 resume/cancel writer race.

## Registry identity and file I/O

Do not hold the global registry lock across `path.is_file()` or other potentially blocking filesystem operations. Capture the task identity and the relevant row/path, release the lock, perform file I/O, then commit only if both the registered generation and the relevant row/path still match. The generation check and state/metadata update must share an atomic synchronization boundary with registry replacement; a check followed by an unlocked update merely recreates the race. State transitions remain validated, and a stale verdict must neither change metadata nor remove a newer registration.

Review and document the lock order across coordinator, supervisor, registry, store and worker runtime. No `join`, I/O, callback or wait for a thread should occur while holding a global registry/store lock. The existing public command paths and their transition/store lock lifetimes must be included in that review.

## Deterministic evidence required

- Hold a worker on a barrier; make shutdown hit its deadline; assert the worker and its exact handle remain tracked, release it, and assert it is eventually joined.
- Hold the ticker manager lock and prove the worker sees cancellation; then exercise startup/shutdown races.
- Drop the last `App` while a worker is held; prove Drop returns, the supervisor still tracks the same handle, and completion is reaped after release. Inject handoff/supervisor failure and verify it is reported without silently dropping ownership.
- Hold one manual pass after admission, close admission, and force both a second manual call and ticker attempt at the barrier. Assert neither enters, and report the admitted pass if it outlives the deadline.
- Stall the actual verification seam on a barrier and demonstrate an unrelated registry operation proceeds; replace the same ID and assert the old verdict cannot update state/metadata or remove the replacement.
- Preserve clone single-ticker, automatic completion, pause, existing lifecycle and negative-control tests. Execute the complete root suite, shell unit/integration tests and CI on the exact final SHA. Report local Rust unavailability if applicable.

## Open decisions / blockers

- Concrete supervisor handoff failure strategy and process-exit policy are not yet implemented or proven.
- Registry replacement, task retirement and existing resume/cancel behavior need careful separation from S19. Do not silently broaden this PR to resolve the writer race.
- A strict wall-clock bound for all OS scheduling, allocator and filesystem behavior cannot be assumed. Define the bounded-wait contract and measure it with controlled tests; expose incomplete shutdown to the caller.
- Existing `shutdown()` returns `()` and Tauri window-close handling needs an explicit policy for incomplete shutdown. Do not hide this outcome.
- No merge until all acceptance criteria are met, final-SHA CI is green, the diff is reviewed, and the user explicitly approves.
