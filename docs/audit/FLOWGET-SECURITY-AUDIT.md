# FlowGet — Security Audit

> Read-only audit at `aa961e3`. No code changed.
> Class: **CONFIRMED-BY-CODE** (read at the line) · **RISK** (plausible, not yet
> exercised) · **BY-DESIGN** (accepted, documented).
> Nothing here is an untested assumption presented as a bug: every RISK is
> labelled.

---

## 0. Threat model, one paragraph

FlowGet pulls arbitrary bytes from arbitrary hosts at the user's request, writes
them to the user's disk, and can be driven by a browser extension, a CLI, a
scheduler and (planned) an AI. The **asset** is the user's filesystem and the
trust that a download started only because they said so. The **adversary** is
(a) a malicious page that wants to make FlowGet fetch from the user's own
network, (b) a malicious archive, (c) a compromised extension, (d) a bug that
starts something without approval. The **primary control** is the approval gate;
everything else is defence in depth.

---

## 1. Approval and authorization

### S1 — The gate cannot refuse — CONFIRMED-BY-CODE — **Critical**

```rust
// app/src-tauri/src/commands_api.rs:59 and :91
DownloadService::authorize(flowget_domain::model::Status::Queued)?;
```

`authorize` is passed a **constant**. It compiles, it runs, it never refuses.
The real refusal is `store.transition(ids, Starting)`, which is real and tested.

**Reproduce:** none needed — the call site is a literal.

**Impact:** the *only* thing standing between a caller and the engine is that
the caller happens to call `store.transition` first. `DownloadService::start`
(`service.rs:176`) has no check of its own.

**Fix:** `AuthorizedToken` (see ARCHITECTURE §4.1); `start` takes it by
reference. **Regression test:** `the_service_cannot_be_started_without_a_token`.

### S2 — `service.start` is a public door — CONFIRMED-BY-CODE — High

`pub fn start(...)` is reachable by any module in the crate. Two callers exist
and both check first; the type system does not require it.

**Fix:** same as S1. Until then, **rename it** `start_authorized` and keep the
unchecked variant `pub(crate)` — a five-minute change that makes the mistake
harder to write.

### S3 — The two `Status` enums make the check blurry — CONFIRMED-BY-CODE — Medium

`domain::Status::Queued` and `rules::Status::Queued` are different types that
mean different things. A future refactor that maps one to the other by `match`
can silently accept `PendingApproval`. (Today the literal sidesteps it, which is
worse: it hides the question.)

**Fix:** map once, in `service.rs`, with an exhaustive match and a test per
variant.

### S4 — Extension can drive the browser's downloads — BY-DESIGN, needs review — Medium

`extension-v2/chrome/background.js:185, 275, 322` call
`chrome.downloads.pause/cancel/resume`. The code documents the intent (hold the
copy, resume it on reject — never steal a file) and that intent is good. Under
the stated architecture, though, the extension is a **connector**; this is
download management.

**Recommendation:** keep the pause-hold (it is what makes a reject harmless),
but move the *decision* to the app: the extension pauses and asks, the app
answers `take`/`leave`, and only `take` leads to a cancel. That is a protocol
change, not a behaviour change — the user-visible result is identical.

---

## 2. Network

### S5 — No SSRF protection — CONFIRMED-BY-CODE — High

```
$ grep -rn "is_loopback\|is_private\|127\.0\.0\.1\|localhost" engine/src/*.rs
  (only test fixtures and a media-URL resolver)
```

Nothing refuses `http://127.0.0.1:8080/admin/delete`, `http://[::1]/`,
`http://169.254.169.254/` (cloud metadata), `http://10.0.0.5/`, or a public
hostname that resolves to a private address.

**Attack:** a page the user browses contains a link; the extension captures it;
the user approves a `.zip` — and FlowGet fetches a private endpoint, possibly
with credentials the browser would never send. Or a link to
`http://router.local/reboot`.

**Fix (P1, before any release):**
1. resolve the host **once**, check every address against a deny list
   (loopback, link-local, private v4, ULA/link-local v6, `0.0.0.0`, multicast);
2. connect to the **validated address** (not the hostname again) to avoid DNS
   rebinding, or re-resolve and re-check after redirects;
3. re-check on **every redirect hop**, and cap the hop count (today the follower
   accepts `Location` without a policy — see S6);
4. a documented opt-out per user for `localhost` (some people do download from
   a dev server — that must be an explicit setting, not a default).

**Tests:** `a_loopback_url_is_refused`, `a_private_ipv6_is_refused`,
`a_redirect_to_metadata_is_refused`, `a_dns_rebinding_is_refused` (needs a
controllable resolver — the test server in `app_path.rs` is the right fixture).

### S6 — Redirects are followed without per-hop policy — CONFIRMED-BY-CODE — High

`engine.rs:643 resolve_url(...)` computes the next location; the connector
follows it. There is no scheme check on the hop (an `https` link may redirect
to `http`), no host check, no hop cap visible at the call site.

**Fix:** a `RedirectPolicy` in `domain` (or `rules/policy.rs`), applied by the
engine at the single place a redirect is resolved. One function, one policy,
tested with the fixture.

### S7 — Redirect from an https origin to http — RISK — Medium

If allowed, a passive attacker on the network reads the file. Not yet
exercised end to end (no test). **Fix:** refuse downgrade by default; allow
`http` only when the original URL was `http`.

### S8 — URL policy is duplicated and inconsistent — CONFIRMED-BY-CODE — Medium

`commands_api.rs:170` accepts `http|https`; `service.rs:193` accepts
`http|https|ftp`. A URL accepted by the command can be refused by the service.
One policy, one function (this is review finding N1).

---

## 3. Filesystem

### S9 — ZIP bomb — CONFIRMED-BY-CODE — High

`engine.rs:2429 extract_archive` loops every entry and copies it, with:
- no total extracted-size cap,
- no entry-count cap,
- no per-entry size cap,
- no compression-ratio cap,
- no nesting-depth policy,
- no time cap,
- **no cancellation** (a 40 GB expansion cannot be stopped from the UI).

`enclosed_name()` **is** used, so `../` traversal is handled — that part is
correct and was verified.

**Fix (P1):** a `ExtractionLimits { max_total: u64, max_entries: usize,
max_entry: u64, max_ratio: u32, max_depth: u8, deadline: Duration }`, checked
**before** each write, with the running total tracked; a `cancel: Arc<AtomicBool>`
checked per chunk; refuses with a specific error naming the limit that fired.
**Tests:** the five named in the prompt (`zip_bomb_*`), each with a generated
fixture (a few KiB file that expands past the cap — do not commit a 1 GB
fixture; generate it in the test).

### S10 — Filename from the URL keeps the query — CONFIRMED-BY-CODE — Medium

`commands_api.rs:174` `url.rsplit('/').next()` → `file.zip?token=…`.
`safe_name` cleans separators, not `?`. Also `download` for any URL ending `/`.

**Fix:** strip `?`/`#`, prefer `Content-Disposition` from probe, fall back to the
path, then to `download`. **Test:** `a_signed_url_names_the_file_without_the_query`.

### S11 — No free-space pre-flight — CONFIRMED-BY-CODE — Medium

`store.rs:218 free_disk: 118 * 1024 * MB` is a constant. A 200 GB file on a
100 GB disk starts and fails halfway.

**Fix:** `sysinfo`/`fs4` (license check) at approval time, and the same check
before `Starting`. **Test:** `a_file_larger_than_free_space_is_refused_before_it_starts`.

### S12 — Symlinks — RISK — Low

Extraction creates files; a destination directory containing a symlink could
redirect a write. `File::create` follows symlinks. Not exercised. **Fix when
extraction limits land:** open with `O_NOFOLLOW` on Unix, `FILE_FLAG_OPEN_REPARSE_POINT`
on Windows, and skip the entry if it is a symlink.

---


### S19 — Resume and cancel detach the writer — CONFIRMED-BY-CODE — High

```rust
// commands_api.rs:81-98 (resume) and :101-110 (cancel)
app.forget(id);                       // lib.rs:87 — removes the Task
```

`forget` drops the `JoinHandle`, which **detaches** the thread. Nothing joins,
nothing waits, and nothing checks `is_finished()` first.

On `resume`, the sequence is:

1. `store.transition(Starting)` → the row now claims a fresh start;
2. `forget(id)` → the old thread loses its only owner;
3. `service.start(...)` → a **second** thread opens the same file and the same
   `.flowget.json` sidecar.

If the old thread is mid-chunk, it is still writing at the offset it computed
*before* the sidecar was re-read. The new thread seeds from the sidecar. The
two writes can interleave. The engine's own safety (unique part names, an
atomic join) does not cover two processes' worth of state inside one process.

**This is not theoretical:** click pause then resume quickly, or cancel during
an active write, and the window is open. The current app hides it because no
ticker runs — the row never reaches `Downloading` on its own — so it is a **latent
corruption bug that the P0 ticker would make reachable**.

**Fix (P0, with the ticker):**

```rust
pub fn forget(&self, id: &str) -> bool {   // true = joined and gone
    let task = self.tasks.lock().ok()?.remove(id)?;
    if let Some(handle) = task.handle {
        if handle.is_finished() { let _ = handle.join(); return true; }
        // still running: put it back, refuse
        self.tasks.lock().ok()?.insert(id.to_string(), Task { runtime: task.runtime, handle: Some(handle) });
        return false;
    }
    true
}
```

and `resume`/`cancel` must **fail with "the task is still stopping"** rather
than detach. **Tests:** `resume_twice_leaves_one_writer`,
`cancel_during_write_joins_before_returning`.

---

### S20 — `require_approval` and `auto_start` are inert — CONFIRMED-BY-CODE — High

`Settings::require_approval` defaults to `true` (`rules/src/model.rs:138`) and
the UI renders a switch for it (`Settings.tsx:106`). **Nothing consults it.**

`Source::initial_status` (`model.rs:96-104`) hard-codes the policy:

```rust
Source::Manual | Source::Cli => Status::Queued,
Source::Chrome | Source::Firefox | Source::WatchFolder
    | Source::Scheduler | Source::Api | Source::Recovery => Status::PendingApproval,
```

So a user who turns `require_approval` **on** still gets `Manual → Queued`,
which `start` will begin without a second question; and a user who turns it
**off** still gets browser captures parked in `PendingApproval`.

`Settings::auto_start` defaults to `true` and is equally unread.

**Two settings that look like security controls and control nothing** is worse
than their absence: the user believes a protection is on.

**Fix (phase D, alongside the settings merge):** `initial_status(source, &settings)` becomes
the single policy function —

| `require_approval` | manual | browser | scheduler/CLI/API |
|---|---|---|---|
| `true` (default) | `PendingApproval` | `PendingApproval` | `PendingApproval` |
| `false` (explicit) | `Queued` | `PendingApproval` (never silent) | `PendingApproval` unless the source has its own opt-in |

Browser sources **never** auto-queue, at any setting — that is D1 and the
brief's invariant 4.

**Tests:** `require_approval_on_parks_a_manual_url`,
`require_approval_off_still_parks_a_capture`, `the_switch_changes_the_policy`.

---

## 4. IPC and process

### S13 — IPC inputs are barely validated — PARTIAL — Medium

`add_download` validates the scheme. `delete_items` validates `delete_file`.
Nothing validates `ids` (length, well-formedness) or `path` in `reveal_path`
(any path is accepted; in the wrapper it opens with the OS — a malicious page
cannot reach it, but a bug can).

**Fix:** a `validate_args` per command in `commands.rs`; caps on `ids` length
(1 000), a path must be under the settings' save dir for `reveal`.

### S14 — No single-instance guard — CONFIRMED-BY-CODE — Medium

Two instances → two tickers (once the ticker exists) → two writers to the same
file. **Fix:** a lock file with the pid, or `tauri-plugin-single-instance`
(MIT). **P0**, before the ticker ships.

### S15 — Demo backend reachable in a production bundle — RISK — Medium

`api.ts` falls back to `DemoBackend` when `__TAURI_INTERNALS__` is absent. In a
Tauri window it is always present, so the fallback should never fire — but a
build mistake (wrong origin, a future multi-window setup) would show simulated
downloads to a real user, which violates the "no demo data in production" rule.

**Fix:** `if (import.meta.env.DEV)` around the demo branch; a production build
throws `"not running inside FlowGet"` instead.

---

## 5. Extension

### S16 — Permissions exceed the need — CONFIRMED-BY-CODE — High (D2)

`manifest.json` requests: `downloads, contextMenus, nativeMessaging, storage,
tabs, notifications, alarms, activeTab, webRequest, cookies` and
`host_permissions: <all_urls>` plus a content script on `<all_urls>` at
`document_start` in `all_frames`.

**Why each is questionable:**

| Permission | Needed? | Minimal alternative |
|---|---|---|
| `cookies` | **no documented feature uses it** | remove |
| `webRequest` | only for interception | `chrome.downloads.onCreated` suffices; interception behind an opt-in |
| `tabs` | for the current tab's URL | `activeTab` |
| `<all_urls>` content script | for link scanning | context menu + `activeTab`, or per-site grants |
| `all_frames` | for embedded players | keep only if media capture needs it, documented |

**This contradicts decision D2.** It must be fixed before the extension is
offered anywhere, not after.

### S17 — Native host id must not change — BY-DESIGN — note

`com.flowget.host` is baked into `core.js:14` and in every installed browser.
When the Tauri app gains a native host, it must keep the **id** and change only
the manifest's `path`. Changing the id orphans every install. (Standing rule:
do not change the extension ID.)

---

## 6. Logging and secrets

### S18 — No logging in the new app — RISK — Low/unknown

`grep "log::\|tracing\|eprintln" app/src-tauri/src` → only the shutdown
`eprintln`. Nothing is recorded, so nothing leaks **today**; it also means an
incident cannot be reconstructed.

**Fix (with the audit log, P2):** `tracing` with a redaction layer; URLs are
logged with the query stripped (signed URLs are credentials).

---

## 7. Residual risk, stated

- The engine parses HTML (link/media scanning) and playlists. It uses string
  operations, not a DOM. Malformed input is a robustness risk, not yet fuzzed.
- `safe_name` handles the Windows reserved names (`CON`, `NUL`, …)? **Not
  verified in this audit** — it should be tested.
- Timezone/clock: token expiry will depend on the wall clock; a user who
  changes it can extend a token. Acceptable for a desktop app; document it.
- No antivirus, no reputation check. The brief permits "optional antivirus
  integration"; **do not advertise security scanning until one exists.**

---

## 8. Security task list, ordered

| # | Task | Phase | Test |
|---|---|---|---|
| 1 | `AuthorizedToken`, `start` takes it | P0 | `the_service_cannot_be_started_without_a_token` |
| 2 | `start` → `start_authorized` + `pub(crate)` | P0 | compile-time |
| 3 | single-instance guard | P0 | `a_second_instance_refuses_to_start` |
| 4 | URL policy: one function, redirect per hop, private IP, DNS | P1 | the four SSRF tests |
| 5 | extraction limits + cancellation | P1 | the five zip tests |
| 6 | free-space pre-flight | P1 | `a_large_file_is_refused_before_it_starts` |
| 7 | extension permissions reduced | P1 | manifest assertion in the extension test |
| 8 | demo backend dev-only | P1 | a production build has no `DemoBackend` string |
| 9 | typed errors + input validation | P2 | per-command refusal tests |
| 10 | audit log + redaction | P2 | `a_signed_url_is_not_written_to_the_log` |

**Definition of done for the security phase:** every row above has a test that
would fail before its fix. A UI indicator is not a fix.
