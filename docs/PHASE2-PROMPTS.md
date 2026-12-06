# PHASE 2 — The prompts, fixed

> **Chno had l-waraqa:** l-7 prompts li ghadin t3tihom l agent (wla chkoun ma ykon) bach ykml
> l-hedma dyal FlowGet × Prism. Nqad qbel **l-7 prompts li 3titi** w ma bqawch kifma kanou:
> kanu kay-khalqo architecture jdida, kay-bdlo 7ajat khdama, w kay-qissou 3la Prism kamla.
> Hadi l-version l-m9adda: **layout wa7ed**, **kol module fih l-bab dyalo** (tech + licence +
> dependency + security), w **khtwa b khtwa** b tariq rju3.
>
> **L-qra3a:** kol prompt fih: *(a)* chno l-agent kaydir, *(b)* chno **ma kaydirch**, *(c)* l-fichiers
> li kay-lmes, *(d)* kifash n3rfo belli njjah (l-verification), *(e)* checkpoint.
> L-prompts mktoubin b l-**English** 7it l-agent ghadi yxdem bihom; l-commentaire dyalek b Darija.

---

## 0. L-qarar li khass qbel ma tbda (tlata)

Bla had l-3 qararat, l-agent ma ymkench ybda: l-architecture kat-bd9 3lihom.

### 0.1 Frontend — `egui` wla `Tauri 2 + React`? **tbdel l-qarar b l-evidence**

> **Had l-qism tbdel f 2026-12-05 mn be3d l-audit (`docs/audit/PHASE1-AUDIT-2026.md` §5).**
> L-qarar l-qdim kan "egui", w kan mabni 3la fikra belli l-boundary khass tkteb mn l-lowl.
> L-audit byen: Prism 3ndha **111 `#[tauri::command]`** f `app/src-tauri/src/commands.rs`
> — l-application layer **déjà mktouba w mba9ya f Tauri**. Ila nakhdo Prism Backend w nkhelliw
> egui, ghadi n3awdo nktebbo 111 command f transport jdid: hiya nafs l-khedma li l-qarar l-qdim
> kan kay-akhrha.

| | Egui m-naddem | React + Tauri 2 |
|---|---|---|
| L-application layer déjà mktouba | la — `app.rs` kay3ayet 3la `engine::` dirokt | **yeh — 111 command** |
| L-khedma 7ta l-awwal screen | 15 791 satr + portage | 20 031 satr dyal TS (l-Rust déjà kayn) |
| L-'exe' / RAM | ~11 MB, bla WebView | + WebView2 |
| L-bidaya | fouq l-fouq | WebView cold start |
| L-Windows integration | déjà: tray, installer, sounds | Prism 3ndha: `tray.rs`, `windows.rs` |
| Accessibility / RTL | d3if | browser-grade |
| L-testing | draw-code | component tests + 111 command kay-testaw wa7dhom |
| Rollback | — | Prism's app kaybqa copy 7ta l-UI dyalna t3di nafs sh-screens |

**L-wasf (mgheller): React + Tauri 2**, 3la l-'application layer' dyal Prism, m3a `PendingApproval`
dyal FlowGet, l-API token, l-CLI flags, l-extension generator w l-installer. L-'evidence' hiya
`commands.rs` machi l-dhawq. **Ma3na**: l-POC f phase 5 kaybni **5 screens l-mohimmin**
(Downloads, Pending Approval, Details, Settings, Logs) w kay-qess startup, idle RAM, w
time-to-first-progress 3la `flowget.exe` l-qdim. Ila l-3adad ktar mn 2× — l-qarar kaynqleb w
kaytketteb `flowget-api` wrapper. L-table dyal l-qiyas hiya l-deliverable.

### 0.2 Backend — hybrid, Prism-heavy, wla FlowGet + afkar?

| | Hybrid (Prism's transport + FlowGet's product) | Prism-heavy | FlowGet + afkar |
|---|---|---|---|
| L-engine | na9es 3la FlowGet: HTTP/2, If-Range, dynamic split, FTP | ye5od Prism kamla (tokio/reqwest) | kima howa (HTTP/1.1, ureq) |
| L-khatar | **m9assem**: kol 7aja b test | kbir: 3awd tkteb 5 778 satr | walou jdid |
| L-perspectif | l-akbar | l-akbar | sghira |
| L-wa9t | m3qoul | kbir | 9lil |
| L-licence | MIT + attribution (ila khdit kode) | MIT + attribution | walou |

**L-wasf: hybrid, w bl-**qanon**: l-transport (HTTP/2, resume, split, FTP, DASH) yji mn Prism —
walakin **machi portage kamel**: kol qit3a kat-dkhol **ghir mn be3d review** (l-prompt 1), w
hiya kat-dkhol **7da** l-ureq l-qdim, machi f blasetu, 7ta l-test dyalha ykhder. FlowGet 9ddam
3la Prism f l-product: CLI, API token, installer, tray, sounds, i18n, dashboard — had chi ma
kaytbeddelch. W l-persistence: JSON → SQLite khass ykoun **migration b test**, machi replacement.

### 0.3 Tari9a dyal l-khedma — approval kol marhala, wla autonomie b checkpoints?

**L-wasf: autonomie b checkpoints, machi 7ukm wa7ed-wa7ed.** L-agent kayxdem **marhala b
marhala**, w **9bel kol marhala** kay3tik: chno ghadi ydir, chno **ma ghadi ydirch**, w kifash
nrju3 (rollback). L-marhala ma kat-bdach 7ta tqoul "yeh". L-farq 3la l-approval dyal kol fichier:
l-agent ma kay-snatch 3la Promise dyalek f 300 fichier sghira; kay-jm3 l-khedma f **checkpoint
wa7ed kbir** li kayn f branch w kay-tqra f 5 daqayq. Ila 7aja ma mzyanach: `git revert` dyal
checkpoint, w ma bqach walou. Had l-tari9a kifma l-audit bgha: *"each step ends green and
shippable"*.

---

## 1. L-layout l-wa7ed (7al wa7ed, ma kaynch l-akhor)

Daba l-repo fih 5 blayes li kaytafqu 3la l-wahed machi: `src/bin/` (l-tools), `domain/`, `engine/`,
`installer/`, l-`apps/desktop/frontend` f l-prompts l-qdam. Hada howa l-**layout l-mo3tamed**, w
kaytqra mn l-'build' l-7aqiqi (cargo + CI), machi mn chi plan mktoub.

```
flowget/
  Cargo.toml                 [workspace] members = ["domain", "engine", "crates/*", "apps/*"]
  crates/
    flowget-domain/          Download, Status (+PendingApproval), Prefs, i18n, errors. Walou I/O.
    flowget-engine/          l-transport: ureq l-qdim, + l-jdid mn be3d review. Bla window.
    flowget-application/     commands: Start/Pause/Resume/Cancel/Retry/Approve/Reject, queues,
                             scheduler, lifecycle (kol transition m3a test).
    flowget-infrastructure/  SQLite (kayxdem l-`state.json` li kayn), filesystem, logging, config,
                             update, backup/restore.
    flowget-security/        token/CORS/IPC auth, URL validation, redirect policy, redaction,
                             filename sanitization.
    flowget-integrations/    extension bridge (WS + native host), yt-dlp, ffmpeg, torrent.
    flowget-api/             l-'contract': commands + events (serde). Had l-crate **hiya l-wa7ida**
                             li l-UI kat-import.
  apps/
    desktop/                 l-shell: egui (wla Tauri mn be3d). Kay-importi `flowget-api` ghir.
    cli/                     l-CLI
    native-host/             `flowget-host` (l-install/uninstall/update)
  frontend/                  **ghir ila Tauri**: pages/, components/, layouts/, services/, state/,
                             themes/, assets/, tests/. Ma kaynch daba.
  extensions/
    chrome/  firefox/        m-bniyin mn `shared/` — kaybqaw kifma houma
    shared/                  core.js, background.js, content.js, popup.*
  resources/, installer/, scripts/, docs/
```

**L-qanon li kayxdem b l-build, machi b l-'3a9l':** f `apps/desktop/Cargo.toml` ma kaynch
ghir `flowget-api`. CI kat-dir `cargo tree -p flowget-desktop --depth 1` w kat-fchel ila
`flowget-engine` ban. Hadi hiya l-boundary.

**Chno ma kaytbddelch:** `extension-v2/` (kaybqa), `installer/` (kaybqa), `assets/`, CI l-khder.
**Chno kayn daba w kaybqa 7ta l-marhala 2:** `src/bin/*` — ghir mn be3d ma l-crates ykounou
moujoudin, kaytnaqlou b test.

---

## 2. L-7 prompts

### Prompt 1 — READ-ONLY audit (walou ktaba)

```
You are auditing the FlowGet repository. This phase is READ-ONLY: you do not
create, edit, delete or move a single file. Your output is one document.

Read every source file and produce `docs/AUDIT-2026.md` in your report (not in
the repository) with these sections:

1. Module inventory. One row per file: path, lines, what it does, who calls it,
   and its I/O (network? disk? window? none). Count lines, do not estimate.
2. The boundary today. Where does the UI call the engine? Every call site
   (file:line). Where does the engine call the UI back?
3. Every Prism module, reviewed on four axes before it may be included:
   - tech: does it solve a problem FlowGet has today? (cite the FlowGet line)
   - licensing: MIT header present? attribution needed? (Prism is MIT,
     Copyright (c) 2026 Jan Sechovec and Prism contributors)
   - dependencies: what new crates does it pull in, and are they maintained?
   - security: what does it touch (network, filesystem, secrets, subprocess)?
   A module tagged REPLACE must name the FlowGet code it replaces, file:line.
4. The drift between the proposed layout (docs/PHASE2-PROMPTS.md §1) and the
   real tree: every file that has no home, and every home with no file.
5. KEEP / REFACTOR / REPLACE / DROP for every current file, one line each,
   with the reason in five words.

Rules: no recommendations without a file:line. No "probably". If you cannot
read a file, say so; do not guess. The document is a report, not a plan.
```

**Ma kaydirch:** ma kaydir review dyal Prism bla ma ybiyen l-file:line. Ma kayqoulch "design mzyan" — kayqoul ash fih.

### Prompt 2 — Architecture approval (ktaba dyal waraqa, walou kode)

```
You have the audit from Prompt 1. Write `docs/ARCH-APPROVAL.md`: the target
architecture, one page, plus a table of every module with KEEP / REFACTOR /
REPLACE and a one-line justification.

This document must answer four questions with numbers:
- How many files move, and how many lines change in each crate?
- What is the first pull request, and what does it touch? It must be one PR,
  not fifteen.
- What is the rollback for each phase? (git revert of what range)
- What can break in the user's machine (state.json, settings, extension id,
  unfinished downloads) and how is it protected?

Rules: no new file in this phase. If a KEEP is a guess, mark it "? — needs
Prompt 1 line" and stop. Wait for approval before Prompt 3.
```

**Ma kaydirch:** ma kayb9ach ybdel `Cargo.toml` "bach yban". L-approval ghir 3la l-waraqa.

### Prompt 3 — Foundation (l-crates l-khawiyn, walou kode mnaqol)

```
Create the crate skeleton from ARCH-APPROVAL.md, with Cargo.toml and an empty
lib.rs each, and no logic. Add the boundary check to CI:

  cargo tree -p flowget-desktop --depth 1 | grep flowget-engine  -> must be empty

Every crate must build, every crate must be tested (`cargo test -p <crate>`
with zero tests is a failure), and CI must stay green on Windows and Linux.

Rules: the existing `src/` does not change in this PR except for the entry
points that start using the skeleton. No behaviour moves yet. One PR.
```

### Prompt 4 — Backend migration (wa7ed wa7ed, m3a l-test)

```
Move the backend into the crates, one module per pull request, in this order:
domain (model.rs, settings.rs, i18n.rs) -> engine (engine.rs, hls.rs,
transfer.rs, media_merge.rs) -> application -> infrastructure -> security ->
integrations -> api.

For each module:
- the old file is deleted in the same PR that adds the new one (a move, not a
  copy; two copies is the bug the audit found)
- the tests move with it, and the count is asserted: 170 today, one for one
- the engine's dependency tree must still contain no window crate
  (cargo tree -p flowget-engine)
- CI: app, backend, clippy, style, extension green before the next module

Rules: no feature work in this phase. No ureq -> reqwest swap yet. If a module
cannot move without changing behaviour, stop and report it, do not force it.
```

### Prompt 5 — Frontend separation (l-boundary, machi l-'design')

```
The UI may import `flowget-api` and nothing else. Do it file by file:
- app.rs (15 791 lines) is split first along the contract: every `egui::`
  call stays, every `engine::` and `domain::` call becomes a command or an
  event from flowget-api.
- the UI never blocks on I/O; every command returns a handle and every result
  arrives as an event, as the audit's command/event table says.
- design.rs, i18n.rs, whats_new.rs, sound.rs move to apps/desktop.
- the visual result does not change: every screen has a screenshot test
  (egui's `Context::run` + `Image`), taken before and after.

Rules: no visual redesign in this phase. A screen whose pixels differ without
a stated reason is a failure of the PR. One screen per PR.
```

### Prompt 6 — Browser & security (l-bridge, l-approval, l-manifests)

```
Finish the approval flow end to end and harden the bridge:
- every capture from the extension arrives as PendingApproval, never as a
  started download (the domain has the status, app.rs has the gate; the test
  is the proof)
- the native host is the only process the browser can start; it validates the
  origin, the URL scheme, the redirect chain and the filename
- the two manifests are generated, never edited by hand; `make-extension
  --check` runs on every PR
- the token, the CORS list and the IPC gate have a test each

Rules: no new permission in the manifest without the Chrome enterprise
justification (webRequestBlocking is policy-only), and no `host_permissions`
wider than today's unless the audit asked for it.
```

### Prompt 7 — Feature integration, testing, release

```
Integrate the approved Prism modules (from ARCH-APPROVAL.md REPLACE rows only),
each with its licence attribution, each behind the same contract, each with
the test that Prism had plus the test FlowGet needs.

Then the release gate, written as a checklist the CI enforces:
- 170+ Rust tests, extension tests, node --check
- make-extension --check says nothing to update
- cargo tree has no window in engine, six CI jobs green
- bump --check, whats_new sheet present, tag matches Cargo.toml
- installer builds, portable zip contains flowget.exe + flowget-host.exe
- the old state.json migrates to SQLite and back (the migration is tested on
  a copy of a real 0.7.2 state file, not a synthetic one)

Rules: no release without the state migration test. No release that drops a
feature the audit marked KEEP. The tag is the last commit, not a fix commit.
```

---

## 3. L-modules li naqsin — w fin kayt-dkhlou

Had l-lista hiya **l-'checklist'** dyal l-architecture: kol wa7ed kayn f chi crate, m3a test.
L-prompts 1–7 ma kaymchiw 7ta had l-lista kat-chfa.

| L-module | Fin | Chno fih | L-test li kayqess |
|---|---|---|---|
| **DB & Storage** | infrastructure | SQLite (WAL), schema + migrations, backup/restore, version dyal l-schema, migration dyal `state.json` | migration mn 0.7.2 real state → SQLite → rju3 |
| **Download lifecycle** | domain + application | PendingApproval→Queued→Starting→Downloading→Paused→Verifying→Completed/Failed/Cancelled. **Ma kaynch transition 3achwa2iya** | kol transition m3a test; transition ghalta = error mktoub |
| **Event System** | api | events: progress, state, error, log, queue — serde, versioned | kol event kay-tqra b version l-qdima |
| **Configuration** | infrastructure | 3 tabaqat: settings dyal l-app / profiles dyal l-download / prefs dyal l-user. Validation + secrets (token) machi f l-JSON 3ari | kol champ fih default + validation test |
| **Resource Manager** | engine | connections, memory, disk (free space qbel ma ybda), concurrent (semaphore), HLS segments, retry, external processes (ffmpeg/yt-dlp) | cap kay-t7taram; disk ma kay-3merch |
| **Error Handling & Recovery** | domain + infrastructure | error taxonomy (network/disk/auth/cancel), retry policy b backoff, resume mn ba3d crash, 7ifd dyal l-partial files | kill -9 f n-noss → resume kaykmel |
| **Logging & Diagnostics** | infrastructure | 3 niveaux: user / support / dev. Redaction dyal token w paths f support. Bundle dyal diagnostics | token ma kay-banch f l-log |
| **Update System** | infrastructure | `update.rs` kayn (301 satr) — ytnaqel bla regression, + signature dyal l-exe | update m-falsifié = refusé |
| **Plugin System** | integrations | **quarantine**: ma kaynch plan b l-plugin daba — kay-tqra ghir mn be3d l-hybrid | — |
| **Localization** | domain + desktop | En/Fr/Darija/Ar kaynin (4). L-na9es: **shaping dyal l-3arabiya** (P1-7), machi 13 lugha | kol key fih 4 lughat, walou `en` fallback 3achwa2i |
| **Build & Packaging** | workflows + installer | Win/Linux. Linux CI mazal ma kayb9ach l-app (GTK) — hada 3laj mktoub f l-audit | kol target kaybni |
| **Data Migration** | infrastructure | `state.json` / `browser-settings.json` / l-inbox → SQLite. l-qdim kaybqa kay-tqra 3amayn | l-file l-qdim kay-tqra |
| **Compatibility** | — | settings l-qdima, downloads li ma kmmlou, extension li déjà 3nd l-user (id w l-host name ma kaytbddlouch), l-install dyal l-qdim | install qdim → jdid bla user action |

**L-modules li **ma** kayd5louch** (mktoubin f `docs/PRISM-IDEAS.md` §6): glass 7aqiqi (egui ma
3ndouch, `paint_glass_rim` kay3ti 80% b 0 risk), MCP server, yt-dlp b Python (DASH hiya l-awla),
BitTorrent da5li (kayb9a client kharji — 7sab l-amn), 13 lugha.

---

## 4. Kifash kayt-dkhl Prism (l-qanon dyal l-module)

Ma kaymkench "njeD koul Prism". Kol module ghadi **y3di mn l-bab** — hada l-"gât" dyal l-inclusion:

```
Prism module  -->  (1) tech:   ash kayhll f FlowGet? file:line
                   (2) licence: MIT header? attribution? (Prism = MIT, Jan Sechovec)
                   (3) deps:   shmn crates jdad? maintained? (stars/date/CVE)
                   (4) secu:   ash kaylmes? (network/disk/secrets/subprocess)
                        |
                        +--> KEEP (fih test jdid) / REFACTOR (fih test jdid) /
                             REPLACE (kayt-dkhl f blast l-kode l-qdim, m3a blast dyalha) /
                             DROP (mktoub 3lach)
```

**L-qanon l-mohim:** REPLACE ma kaynch 7ta l-test dyal l-qdim + l-test dyal l-jdid ykhder
m3an. Ma kaynch "kaybqa ghadi ymchi".

---

## 5. L-git workflow (bach ma yb9ach l-khatar)

| L-7aja | L-qanon |
|---|---|
| Branch | branch wa7ed l kol marhala: `arena/<phase>-<slug>`. Ma kaynch commit 3la `main` |
| Commit | wa7ed commit = wa7ed 7aja. `type: chno w 3lach` (b l-English f l-code) |
| Merge | ghir b PR, ghir mn be3d **6 CI jobs khder** + review dyalek |
| Checkpoint | mnin katkml marhala: tag `phase-N-done` + `git revert <range>` mktoub f l-PR |
| Rollback | l-PR kat-qoul: ila dert revert, ash kayn (l-crates kaybqaw khawiyn, `src/` kayrje3) |
| Ma kaynch | ma kaynch `push --force` 3la `main`, ma kaynch "untested merge", ma kaynch branch li kayt-ghelk bla test |

---

## 6. Tartib dyal l-marhala (8 phases, kima l-audit)

| # | Marhala | L-prompt | L-khrouj | L-checkpoint |
|---|---|---|---|---|
| 1 | Read-only audit | 1 | `AUDIT-2026.md` | walou ktaba |
| 2 | Architecture approval | 2 | `ARCH-APPROVAL.md` + **"yeh" dyalek** | walou kode |
| 3 | Foundation | 3 | crates khawiyn + boundary CI | `phase-3-done` |
| 4 | Backend migration | 4 | domain→engine→...→api | `phase-4-done` |
| 5 | Frontend separation | 5 | l-UI ghir 3la `flowget-api` | `phase-5-done` |
| 6 | Browser & security | 6 | approval + hosted + manifests | `phase-6-done` |
| 7 | Feature integration | 7 | Prism modules l-mqaddin | `phase-7-done` |
| 8 | Testing & release | 7 | release + state migration m-tested | `v0.8.0` |

**L-farq l-kbir 3la l-7 prompts l-qdam:** hadi **ma kat-bdach** 7ta l-marhala 2 tkoun
m9add. L-audit kaybqa **read-only** (kima kan), l-architecture ghir 3la l-waraqa, w l-kode
kaytnaqel **b test** machi b copy.

---

## 7. Chno khassek dir daba (3 khiyarat)

| Khiyar | Chno kaydir | L-wa9t |
|---|---|---|
| **A (l-m9adder)** | tqoul "yeh" 3la §0.1/0.2/0.3, mn be3d l-agent kaybda l-Prompt 1 | 1-2 nhar l-audit |
| **B (b l-tafsil)** | kol 3 qarar, w ana njawb 3lih kifach kayqsi 3la l-code | +1 nhar |
| **C (ghir l-1)** | l-frontend: bghit moqarana m9addma? l-agent kaydir POC dyal 3 screens f Tauri | +3-4 nhar |

**L-wasf dyal:** l-qararat t-akhdo (2026-12-05): backend **Prism**, frontend **React + Tauri 2**
(b l-POC dyal §0.1), execution **autonomie b checkpoints**. §1–§6 kaybqaw s7a7 3la l-layout —
ghir b l-m3na: l-crates dyal FlowGet kayd5lo **f nafs workspace dyal Prism**, machi f tree jdid.
