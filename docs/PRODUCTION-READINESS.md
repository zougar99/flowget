# Production Readiness

> Base `299c547`. This document answers one question honestly: **can this be
> given to a user who is not the author?**
>
> The answer is **no**, and the list below says exactly what stands between the
> current tree and that yes.

---

## 1. Scorecard

| Area | State | Why |
|---|---|---|
| Download engine | **Ready** | 6 851 lines, 65 tests, shipping since v0.5.0 |
| A download reaches disk | **Ready** (service level) | B2, proven on Windows CI |
| A download reaches disk **from the app** | **Not ready** | no test crosses the command layer |
| Progress in the UI | **Not ready** | no event bridge (C1) |
| Pause / Resume / Cancel | **Partial** | commands reach the runtime; no lifecycle owner, no resume test |
| Retry | **Broken** | H4 |
| Approval gate | **Model ready, enforcement weak** | H1, H2, H8 |
| Settings | **Broken in the desktop build** | H3 |
| Persistence | **Absent** | H9 |
| Restart recovery | **Absent** | needs H9 |
| Browser integration | **Absent from this shell** | extension talks to the old binary |
| Add URL | **Absent** | H7 |
| Shutdown | **Absent** | H10 |
| Packaging | **Ready** | v0.8.0 installers built and published |
| Docs | **Ahead of the code** | this file is an example |

## 2. The four things that block a usable build

1. **The UI never learns a download finished.** Without C1 a user starts a file
   and watches `Starting` forever. This alone makes the app unusable, whatever
   else is fixed.
2. **Add URL does not exist.** The only way to start a download is a row that
   came from the seed — which the shipped build no longer has. A fresh install
   has nothing to click.
3. **Settings fail in the desktop build.** Changing the accent is the first
   thing a user does (H3).
4. **Nothing persists.** A restart forgets the queue (H9).

Each is one item on the P0/P1 list. None requires the engine to change.

## 3. Release gates (from the master brief)

| Gate | State |
|---|---|
| No unauthorized starts | **Model yes, enforcement H1/H2 open** |
| No critical vulnerabilities | **Unknown** — no SSRF/redirect policy (M7) |
| No resume corruption | **Engine tested, app path untested** |
| No migration data-loss risk | **No migration yet** (nothing to lose, nothing to keep) |
| Core download tests pass | **Service: yes. App: no such test** |
| Build and packaging work | **Yes** — v0.8.0 |

**Four of six gates are not met.** A release tag today would ship an app whose
primary button does not finish.

## 4. What "ready" requires, in order

| Phase | Requirement | Exit test |
|---|---|---|
| P0 | the app's own path is tested and green | `app_path.rs` §4 rows 1–5 |
| P0 | lifecycle: registry, handles, poller, shutdown | `shutdown_joins_every_thread` |
| P0 | the gate is a token | `the_service_cannot_be_started_without_a_token` |
| P0 | settings merge | `a_partial_patch_keeps_the_other_fields` |
| P1 | add URL + capture + require_approval | rows 1, 13, 14 of the test plan |
| P1 | retry, reveal, engine options, real stats | their named tests |
| P2 | SQLite + migration + recovery | `statuses_survive_a_restart` |
| P3 | native messaging, feature parity | extension round trip |
| P4 | security audit, signing, updater | §3 gates |

## 5. The honest summary

The project has a **real engine**, a **real design system**, a **real approval
model**, and a **real installer pipeline**. It does not yet have a **real
application**: the pieces exist and are not joined. B2 joined one pair.

If a user installed v0.8.0 today they would get a window that shows nothing,
because the shipped store is empty and there is no way to add a link. That is
not a regression — the previous build was honest about being a shell — but it
must not be mistaken for progress toward "usable".

**The fastest route to a build worth showing you is P0, and P0 is five PRs.**

## 6. What is deliberately not in this document

- timelines: I do not have a reliable one, and a guess here would be the kind of
  claim this audit exists to avoid
- a "percentage complete": it would be a number invented to look like a
  measurement
