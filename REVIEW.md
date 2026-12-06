# FlowGet — L-moraj3a l-kamla (Review) w l-methode dyal IDM

> **Kifash dert had l-moraj3a:** 9rit l-kode kolha statically (bla ma n-runni `cargo`, 7it ma kaynch Rust toolchain f had l-environnement). L-extension dert liha `node --test` → **8/8 pass**, w syntax check dyal les 4 scripts → mzyan. Kol chi 3andi hna mktoub b `file:line` bach tqder t7eqqeq. L-mochakil li khasshom test m3a server 7aqiqi 3ayyant 3lihom b "(khass test)".

---

## 0. Rass l-kalam (Verdict f 6 satr)

L-projet 3ndo **asas 9wi bezzaf**: engine m9add (segmentation, resume b ETag, HLS b AES-128, mirrors, watchdog, retry), native messaging m7km, IPC/API m9addin, w 115 test. Had l-asas 7san mn 90% dyal les projets dyal download managers li kaynin f GitHub.

L-mochakil l-kbar machi f l-asas, **f l-fassad** (drift) bin l-ashya: UI kat3ed switches li l-engine ma kayqrahach, extension kat3ed permissions w fields li ma kaykhdemch bihom, scripts dyal release kat3ed versions li ma katwsselch, w docs kat3ed features li ma kayninch. Zid 3liha **12,185 satr f `app.rs` wa7ed** (noss l-kode) — hada howa l-bit li kaykhbi fih l-bug.

W f l-mqarna m3a l-hedaf dyal IDM: FlowGet 9reb mn IDM f **l-queue/scheduler/speed/categories**, walakin b3id f **l-protocols (DASH/YouTube)**, f **l-dynamic segmentation**, f **l-cookies dyal l-browser**, w f **l-in-place writing**. Had l-ashya homa li kayfrr9o bin "download manager sghir mzyan" w "IDM".

---

## 1. KhariTa dyal l-awlawiyyat (Priority map)

| # | L-mochkila | L-nawi3 | L-khtar |
|---|---|---|---|
| P0-1 | Extension **3ammer ma katsift cookies** → protected links katfchel | extension | 🔴 l-wa3d l-asasi dyal l-projet |
| P0-2 | Extension kat-cancel download dyal browser bla fallback → files kaydii3o | extension | 🔴 data loss |
| P0-3 | `remove_row` kattla9 l-thread bla join → race 3la `.part` dyal jdid | code | 🔴 race mumkin |
| P1-15 | `run_single` sra7 b **Complete** bla ma ychecki `downloaded == total` | code | 🟠 hardening/consistency |
| P2-7 | Local API: far3 "fail-open" dead code + bla `Host` check | amn | 🟡 latent |
| P1-1 | ~13 setting f UI ma kayqrahom 7ta wa7ed | code/UX | 🟠 l-UI katkdeb |
| P1-2 | `--minimized` machi m9add + "hide to tray" = minimize | UX | 🟠 kayt7al f kol login |
| P1-3 | HLS: pause → kaybda mn 0; live playlist → "Complete" ghalt | engine | 🟠 |
| P1-4 | DASH mrefus, YouTube pair ma kaywsselch, ffmpeg ma kaykhdemch auto | engine | 🟠 l-fra9 l-kbir m3a IDM |
| P1-5 | Segmentation fixed (bla dynamic split), bla per-host cap, agent jdid kol retry | engine | 🟠 sra3a |
| P1-6 | Merge dyal parts = copy kamla (2× disk, 2× I/O) | engine | 🟠 |
| P1-7 | i18n: ~110 string hardcoded English + 3arabia ma m9addach (no shaping) + RTL fake | UX | 🟠 l-user l-maghribi |
| P1-8 | Installer kaygoul "Version 0.1.0", test-count 81 vs 115, bla signing, CI kaybni Setup farigh | build | 🟠 |
| P1-9 | GitHub PAT mktoub plaintext f `update-token.txt` | amn | 🟠 |
| P1-10 | Release script kaynaqqes version dyal extension (2.0.0 → 0.4.x) | build | 🟠 |
| P1-11 | Docs kaydwiw 3la `ANALYSIS.md`/`MECHANICS.md` li ma kayninch + features ma kayninch | docs | 🟠 |
| P1-12 | IPC `:1003` bla auth, w houwa l-bab l-a9wa | amn | 🟠 |
| P1-13 | `push_status` w `browser_history` kaykhdmo ghir b `--ws` (off) → dead | code | 🟡 |
| P1-14 | Content script f **kol iframe**, interval 4s, button 3la kol video, katakhod alt+click 7ta ila app msdouda | extension | 🟡 perf/UX |
| P2-1 | `cmd /C start` b path fih `&` → command injection | amn | 🟡 hardening |
| P2-2 | Zip bomb possible f auto-extract | amn | 🟡 |
| P2-3 | Tray menu ghir Show/Quit; "Clear failed" ma kaynch; completion dialog kol mra | UX | 🟡 |
| P2-4 | Bla LICENSE; comments kaydwiw 3la addresses `FUN_0058fd60@0x58fd60` bla dokument | legal | 🟡 |
| P2-5 | Flows li mktoubin f `chrome/`+`firefox/` committed bla drift check | build | 🟡 |
| P2-6 | Smiyya "FlowGet" f comments 3la 7ssab projet akhor (leftover rename) | code | ⚪ |

---

## 2. A — L-KODE w l-ARCHITECTURE

### P0-3 — `remove_row` kattla9 l-thread bla join (race 3la l-`.part`)

- **L-mochkila:** mnin kat7iyed download mn l-lista, l-kode kaydir `request_cancel()` w mn be3d `drop(handle)` direct — bla `reap` w bla join. L-thread kaybqa khaddam 7ta ychouf l-`cancel` flag. B nesba l 7alat dyal corruption: l-workers dyal l-segment kaycheckiw `cancel` f l-loop dyalhom (`download_segment` kayrjje3 `Ok(())` mnin cancel/d pause), w `run_segmented` kaydir `cleanup_parts` ila l-cancel t3rf — so **l-file ma kaybqach kaytkteb ba3d cancel**. L-khatar l-7aqiqi howa **ZAMANE**: kat7iyed row, l-UI kat3awd tbni row b nafs l-mess & nafs l-folder, w l-thread l-9dim mazal kaykhdem f window sghira 9bel ma ychouf flag → possible collision f `.part` dyal l-jdid. Zid: `drop(handle)` bla join = resource leak + l-`cleanup_parts` kay3ayed `remove_file` 3la files li ymken l-download l-jdid ykoun 3awd 7lhom. Hada **race mumkin**, machi "mu'akkad kaydi3 data", walakin kay-khelli l-invariant `part files = dyal had download` bla d7dad.
- **3lach:** l-design dyal cancel = "flag + nsit" (fire-and-forget). Kayn `reap` mechanism l downloads li kamlo, walakin `remove_row` ma kaydkhkhlich l-handle fih — 3ndo code path mokhtalef w ma kaynch 7ta 7etta m3ah. Zid: `while self.reap.len() > MAX_REAP { eprintln!("dropping a worker handle without joining it") }` — ya3ni l-mochkila ma3rfa biha w mktouba f l-log, walakin machi m7elloula.
- **Fin:** `src/app.rs:2139-2157` (remove_row), `src/app.rs:2500-2505` (reap overflow).
- **L-7al:** 7ett l-handle f `self.reap` mn be3d cancel (kifach kaydir `remove_finished`), w ila bghit t7iyed file 3la 3ajala, dir "tombstone" (state = Removing) w khelli l-poll y-kmel l-khedma (cleanup + join). La tdir 7ta `.part` cleanup mn l-UI thread. Hadi ~15 satr w kat7iyed race kamla.

### P1-1 — L-settings li kayninch (dead settings) — 13 item

Hadi **l-kbira**. Kul wa7ed menhom = switch f UI katgoul l-user "bddel had l-khedma" w l-khedma ma kayninch (wla fel-maydan ma kaywslach l-extension).

| Setting | Fin katbdel | 3lach ma kaykhdemch |
|---|---|---|
| `merge_dash` | `model.rs:747`, checkbox `app.rs:8354` | ma kayn 7ta `grep merge_dash` f `engine.rs`. W `pair` (video+audio) li katsift extension f `background.js:224` ma kayqrahch `app.rs` 7ta mra (`grep "pair"` → ghir dial merge manuel). |
| `notifications` (BrowserSettings) | `app.rs:6325-6326` | extension kay creati notification **bla shart** (`background.js:89` w `:156`); ghir `notifyComplete` li mstaghel. |
| `menu_sniff` | `app.rs:6392`, synced `app.rs:3470-3471` | `buildMenus()` `background.js:181-192` ma kaydirch 7ta item `fg-sniff`. Checkbox = 0 effect. |
| `menu_open` | `app.rs:6393` | extension dima kaycreati "Open FlowGet" bla ma yqra `menuOpen`. |
| `alt_click` | `app.rs:6407` | `content.js:29` kayakhod alt+click **bla shart** w bla ma y3ref wach app khdama. |
| `video_button` | `app.rs:6335-6336` | `content.js:70` kay-attachi button 3la kol `<video>` bla shart. |
| `panel`, `panel_max_links` | `app.rs:6409-6414`, `app.rs:3484-3492` | **ma kayn 7ta panel f extension**. `grep panel content.js` → ghir comment. |
| `min_image_kb`, `image_exts` | `app.rs:6449-6462` | "Download all images" feature **ma kayna la f app la f extension**. |
| `capture_delay_ms` | `app.rs:6421-6430` | kayn f `normalizeSettings` (`core.js:160`) walakin ma kayqra-hch 7ta wa7ed. |
| `send_referrer` | `app.rs:6431-6432` | nafs l-7aja: field kayn, behavior ma kaynch. Referrer dima kaytsift. |
| `prefer_websocket` | `app.rs:6439-6440`, `model.rs:601` | extension v2 **ma 3ndha 7ta WebSocket** (`grep ws://` → walou). Setting dyal version 9dima. |
| `_minimized_to_tray` | `app.rs:1026` | field mktoub fih `false` w ma kayqra-hch 7ta wa7ed. |
| `--minimized` | `install.ps1:217`, `installer/src/main.rs:157` | `main.rs` arg loop: `_ => {}` — l-flag kaytsift w kaytghebbar. |

> **`ask_before_download` machi f had l-lista:** kaykhdem (`app.rs:3716`) — walakin `start_while_asking: true` (default) kaybda l-download 9bel ma l-user ychouf l-dialog (chof P0-2).

- **3lach (root cause):** UI tbnat 9bel l-engine. Kul feature tzadet b "switch + field + checkbox" w mn be3d l-wiring 3la l-extension/engine tnsa. W 7it ma kaynch **schema wa7da** dyal l-settings, l-drift ma kaytbanch 7ta l-user.
- **L-7al:** tlata dyal l-khiyarat: (1) ne7iyed l-switches li ma khdmouch (asra3, w asra7), wla (2) t9adhom — had l-khedma kayt7taj wiring f l-extension (chof section D), wla (3) 7ett `#[deprecated]` 3la kul field + test li kayqaren l-UI m3a l-usage. Ana kanNs7 b (1) + ticket l kol wa7ed bach l-UI tkoun sadiqa. Zid test `every_browser_setting_is_used` (grep-based CI check).

### P1-7 — i18n: l-lougha mayssal7ach

- **L-mochkila:** f `app.rs`, kayn **28** `self.tr(...)` moqabel **64** `ui.label("...")` + **47** `ui.button("...")` hardcoded b l-anglisi. `draw_empty_state` kamla hardcoded (`app.rs:11900-12022`). Errors dyal l-engine kolhom English (`engine.rs` strings). `Locale::ALL` kayn ghir f l-settings. Ya3ni mnin l-user kaykhtar Darija wla Français, **~110 string kaybqaw English**.
- **L-3arabia ma m9addach:** `install_system_font` (`app.rs:10021`) kay-loader ghir `segoeui.ttf`. Egui 0.31 **ma 3ndoch shaping/bidi** (letters dyal l-3arabia kayjiw mfessla, machi mota-sella), w `draw` ma kaydirch RTL. `Locale::Darija.rtl() == true` walakin Darija mktouba b Latin (khata2 mn l-asl), w `display()` kayzid RLM ghir l `Ar`.
- **L-RTL fake:** kayn ghir label wa7ed `app.rs:7993` kaygoul "Right-to-left layout is active" — walakin ma kayn 7ta mirroring. L-22 `with_layout(right_to_left)` homa usage 3adi dyal alignment, machi RTL.
- **3lach:** i18n tzadet b "key → string" 3la UI mktouba b literals. Ma kaynch key constants, ma kaynch CI check, ma kaynch font 3arabi (w egui ma kaydirch shaping anyway — khass tsww9 l-freetype/raqm b3d wa7ed, wla tqbel l-9youd w t3melha b pre-shaped text).
- **Fin:** `src/i18n.rs:28-33` (rtl), `src/i18n.rs:44-52` (Ar only RLM), `src/app.rs:10021-10050`, strings f `engine.rs` kaml.
- **L-7al:** (a) bddel l-ui b `tr(Key::AddUrl)` enums w 7ett CI check: 7ta `ui.label("` ma ybqach b anglais; (b) ila bghit l-3arabia 7aqi9iyya: `egui_extras` + font 3arabi (`Noto Naskh`) ma kaykfich b w7da (shaping khass), so l-choice: wla tzid `cosmic-text`/raqm, wla tst3mel Dakar (Latin) ka default w 3arabia b "best effort" m3a warning sari7; (c) `rtl()` ghir `Ar`, w Darija tse77.
- **3lach mhimma 3ndak:** nta katkhtab b Darija. L-app li kaygoul "Darija" w kaybqa 80% English = l-user kayfqed l-thiqa f l-product kaml.

### P1-13 — Features li kaynin ghir 3la l-wara9 (dead runtime paths)

- `push_status_to_extension` (`app.rs:6251`) kaybda b `let Some(hub) = self.ws_hub else { return }` — w `ws_hub` kaybqa `None` ila ma t3aytet-ch `--ws` (`main.rs:210-216`). Ya3ni f l-config default **3ammer ma kaynch** status/completed push l extension.
- `ask_browser_for_history` (`app.rs:9666-9676`) nafs l-7aja: b `--ws` ghir. Zid: **7ta wa7ed f extension ma kaydir send dyal `browser_history`** (`grep browser_history shared/*.js` → walou), so 7ta b `--ws`, feature msetta.
- `grab_page` handler (`app.rs:3346`) — 7ta sender ma kayn f extension.
- `open_browser_settings` (`app.rs:3369`) — nafs l-7aja.
- `scan_links`/grabber (`engine.rs:2824`) — kayn w kaykhdem mn UI, walakin kaydir fetch b agent dyalou: **bla cookies, bla UA dyal l-page, bla referrer** — protected pages kayrefusiwh.
- **3lach:** kayn **tlett transports** (IPC/native, WS, API) w features tketbo 3la wa7ed menhom, mn be3d tbadal l-default (WS t-tffa) w ma t3awedch l-wiring.
- **L-7al:** awla 7aja: 7ett `push_status` 3la IPC (broadcast l native host? ma kaynch channel; walakin tqder tst3mel `inbox`/state file w yqra-ha l-host f `status`), wla khelli l-extension kat-poll `status` kol 5s f popup. Ne7iyed `ask_browser_for_history` w `grab_page` wla t9adhom.

### P2-6 — "FlowGet" f comments dyal projet akhor (rename leftover)

- Comments: `engine.rs:15`, `engine.rs:18-24`, `engine.rs:663` ("the way FlowGet does it"), `model.rs:105` ("the original download manager"), `app.rs:4271` ("the toolbar of IDM"). W `engine.rs:1608`: `// FlowGet FUN_0058fd60@0x58fd60 retries...`.
- **3lach:** had l-projet bda ka re-implementation dyal binary akhor, w smiyya `FlowGet` mazal f comments 7it kanet f l-original. L-khatar: **khalat** bin l-ism dyal l-app w l-ism dyal l-original → l-qari kayakhbat 3la sh-con kaytkalem.
- **L-7al:** replace `FlowGet` → "IDM" f comments li kaydwiw 3la l-original (w khass ykoun `IDM` explicit), w 7ett `docs/MECHANICS.md` (chof P1-11).

### B3id 3la had l-kbar: design smells

- `FlowGetApp` 3ndha **134 field** w `app.rs` fiha **211 function**, `draw_options_dialog` wa7edha **903 satr**, `draw_file_info_dialog` 606, `handle_command` 319. Hada god object classic: UI + state + orchestration + IPC server + API server + transfer + i18n f nefs l-struct. **3lach:** eframe kayfred `update(&mut self)` wa7da, w bnesba l-dev ashal yzid field mn yzid module.
- 18 `thread::spawn` + 18 `thread::sleep` f `src/*.rs`. L-app katkhdem b **polling** (tick 250 ms, inbox 2/s, segments 200 ms, state 2 s). Hada ma kaydirch mushkil f desktop, walakin kayzid CPU idle w kaydir races (chof P1-13 w P0-3).
- Error model = `Result<_, String>` f **31** blasa. Ma kaynch typed errors (`thiserror`) → `capture_refused_for_good` (`app.rs:218`) kayqaren **substring dyal message english**: `message.contains("Enter a full web address")`. Ila bddelt l-string (wla t-traduitih), l-behavior kaytbeddel b so9t. Hada **coupling bin l-lougha w l-logic**.
- 6× `unwrap_or_else(|e| e.into_inner())` (Mutex poisoning kaytghadda b sohula — acceptable l desktop app). Kol `.unwrap()`/`panic!` li l9it (`app.rs:12057`, `engine.rs:3021+`) **dakhlin f `mod tests`** ✅. L-panic l-7aqiqi l-wa7ed li kayn barra tests howa `expect("the address of the API is always valid")` f `api.rs:is_running_consumer` — d7ik, ma kaybqach (l-address dima `127.0.0.1:u16` sahiha) walakin yqder ykoun `if let`.
- **L-7al l-3am:** 9sem `app.rs` 3la 5 modules: `ui/` (draw*), `state.rs` (FlowGetApp + persist), `ipc_actions.rs` (handle_command/handle_api), `jobs.rs` (poll_*), `forms.rs`. Hada **ma kaykhasrch** w kay7iyed 70% mn l-waj3. Dirha b3d ma t9ad P0s.

---

## 3. B — L-ENGINE (l-moteur): l-fra9 l-7aqiqi m3a IDM

Hna l-asas 9wi, walakin kayn fra9 mohim.

### P1-15 — `run_single`: sra7 b `Complete` bla ma yqaren `downloaded` m3a `total` 🟠

- **L-mochkila:** f `run_single` (`engine.rs:2005-2095`), mnin l-loop dyal l-qra katkhelles (`read == 0`), l-kode kaydir `if total == 0 { total = downloaded; }` w mn be3d `LiveStatus::Complete` **bla ma yqaren `downloaded` m3a `total`**. `merge_parts` dyal segmented kaydir had l-check (`built != expected` → error), walakin single ma kaydirouch.
- **B sara7a:** `ureq 2.12` ghaliban kayrjje3 `Err` ila `Content-Length` ma t7eqqatch (premature EOF), so f l-aghlab **ma kaynch bug kay-ban**. Walakin: (a) l-invariant `downloaded == total` ma m7miyach f had l-path, (b) `total > 0 && downloaded < total` ila bqa kaydir Complete f 7alat edge (chunked/keep-alive quirks, proxy li kaybeddel framing), (c) ma kaynch test dyal truncated response. Hadi **defense-in-depth + tawafuq**: kayn check f path w ma kaynch f l-akhor.
- **3lach:** l-check tketb f l-path dyal segmented ghir (`merge_parts`), w l-path dyal single tnsa 7it "l-read loop ka suffit" (estimation ghalt).
- **L-7al:** zid block wa7ed 9bel Complete:
  ```rust
  if total > 0 && downloaded < total {
      error("The server closed the connection early (downloaded of total).");
      return;
  }
  ```
  + test b server li kaygoul `Content-Length` kbir w kaysedd.

### P1-3 — HLS: resume mn 0, live playlist = ghalat

- Pause f HLS: l-segments li t7emmlo kaybqaw f `part` files (`download_hls_segment` kaydir `File::create(part)` — truncate), walakin mnin t3awed t-start, `run_hls` kayqra l-playlist mn l-lewwel w l-workers kaybdiw mn `index 0` bla ma yqaren `part_len` (`engine.rs:1136-1160`). Ya3ni **kol pause = re-download dyal l-segments kolhom** (7ta l-part files li kano, kayn-truncatiw). Ma kaynch 7ta sidecar dyal "index li kmel".
- Live (bla `#EXT-X-ENDLIST`): l-parser (`hls.rs`) kayqra l-window li kayna w l-engine kaygoul **Complete** mn be3d ma kayjme3 dak l-window ghir. Video dyal 3 swaya3 kayji 30 seconde w "kamel".
- 3ndo 7ta `#EXT-X-MEDIA` (audio séparé, `GROUP-ID=AUDIO`) → ma kayqrahch → video bla soute.
- **3lach:** HLS ktab b nafs l-fikr dyal file (`parts + merge`), w l-fikr dyal "playlist = live" ma tkhammem fih.
- **L-7al:** (a) check `part_len` 9bel l-download dyal kol segment; (b) ila ma kaynch ENDLIST → `LiveStatus::Running` b "live stream" w khelli l-user y-wqef (wla implement refresh loop); (c) `EXT-X-MEDIA` b `TYPE=AUDIO` + `DEFAULT=YES` → 7ett l-audio rendition m3a l-video f merge (wla `ffmpeg` b `-map`).

### P1-4 — DASH/YouTube: l-fra9 l-kbir m3a IDM

- `.mpd` kaysref 3la l-3amda b message (`engine.rs:892-902`) — "by design", mktoub f README. Hada **i3tiraf**, machi bug. Walakin:
- L-extension kat3mel `resolveYouTube` (`background.js:286-316`) li kayjib **ghir** formats li fihom `url` direct. YouTube dyal 2024+ kaybqa `signatureCipher` f l-aghlab → l-result = "no video found" wla **video b soute ma-kaynin**, w `pair` (`videoUrl`,`audioUrl`) **ma kayqra-hch 7ta 7etta `app.rs`** → l-merge `merge_dash`/`ffmpeg` ma kaykhdemch auto. Ya3ni "YouTube MP4/audio flow" dyal README = 90% ma kaykhdemch.
- `DashPair`/`media_merge` kayn ghir f dialog manual (Preferences → Streams) — `app.rs:8386`.
- **3lach:** YouTube khass 3ih:
  1. decipher `signatureCipher` / `nsig` mn player JS (wla tst3mel `yt-dlp` externe),
  2. DASH download (video stream + audio stream, `m4s`/`webm`),
  3. merge b ffmpeg **automatique**.
  FlowGet dar 2 w 3 (ffmpeg kayn, `media_merge.rs`), walakin 1 ma kaynch w l-wiring dyal 2→3 ma kaynch.
- **L-7al l-3amali:** 7sen 7al = **integrer `yt-dlp` ka sidecar** (kifach kaydiru bzaf dyal les managers). `yt-dlp --newline -f bv+ba` → progress parse → file. Ykoun khass ikhtar "yt-dlp exists" w ila la kaydir fallback 3la l-implementation dyalek. Had l-khedma wa7edha katchouf "YouTube" w kayt7ell 80% mn l-shiwayat dyal l-user. Bde: command + merge auto, machi parser dyal JS.

### P1-5 — Segmentation: fixed plan, machi dynamic; w kol retry = agent jdid

- `plan_ranges` (`engine.rs:669-688`): kayqta3 l-file l chunks dyal ≥2 MiB, ≤64 parts, w kol worker kayakhod l-part li jaya mn queue. Had l-fikr mzyan (aslan houwa l-fikr dyal IDM), walakin:
  - **ma kaynch dynamic split:** ila part wa7ed s3ib (server kaykhesser sra3a dyal wa7ed segment), l-worker kaybqa 3lih 7ta ykhelles, w ma kaynch "n9sem had l-part". IDM kayn9sem l-part l-a3wal dynamically.
  - **ma kaynch per-host cap:** 16 connection × N downloads 3la nefs l-host; IDM 3ndo "max connections per server". Hada kaydir ban w kayqder y-wqef l-server (w yjib 429).
  - **`build_agent_manual` kayt3ayet dakhil l-retry loop dyal kol segment** (`engine.rs:1625`): kol attempt = agent jdid = connection pool jdid = TCP+TLS handshake jdid. Blaaaa ma tzid: `ureq 2` **ma kaydirch HTTP/2** (feature `tls` ghir), so kol chi HTTP/1.1.
- **3lach:** l-engine bna 3la "chunk + worker + retry" dyal l-classic, w l-tuning dyal IDM (dynamic split, per-host, keep-alive) ma tzadch.
- **L-7al:** (a) rje3 l-agent l-barra mn l-loop dyal `download_segment` (wa7ed per worker, mst3mel l kol attempt) → sra3a f l-retries; (b) zid `max_per_host` f Prefs w semaphore; (c) dynamic split: ila segment sar 3ndo sra3a < 30% dyal l-average f 5s w l-len > 4 MiB → 9ssmo l joj w 7ett l-jouj f l-queue; hadi blasa 9alila dyal l-khedma walakin kate3mel fra9 kbir.

### P1-6 — Merge = copy kamla: 2× disk, 2× I/O

- `merge_parts` (`engine.rs` `fn merge_parts`): kaydir `File::create(temp)` + `io::copy` dyal kol part → mn be3d `rename`. L-file kaytkteb **joj mrat**, w l-disk khass ykoun fih **2×** l-mssa7a f l-akhir. IDM kaykteb kol segment **f blasto** f file kbir preallocated.
- **3lach:** `part_path()` design kayftered "kol segment file" (sahl l resume), w l-merge tdar b ashal tariqa.
- **L-7al:** ila bghit l-level dyal IDM: (a) preallocate l-file b `SetFileLength` (f Windows), (b) kol segment kaykteb b `seek(start)`, (c) l-resume = check `downloaded` ranges mn l-file nefso (wla sidecar dyal offsets). Hada kay7iyed l-merge w l-2×. Walakin hadi refonte dyal `run_segmented` (~3-4 yyam khedma + tests). Qbel ma tbeddel: had l-7al "naqi" walakin l-hali kaykhdem — 7ett-ha f roadmap, machi P0.

### Asya2 okhra f l-engine (mzyanin, khass n3rfohom)

- ✅ `fetch_following` (redirect manuel ≤10) kay3awd ydir `Referer`/`Cookie`/`Range` — hada mzyan w kayfhem fih bzaf ma kayfhemouch.
- ✅ `download_segment` kaychecki `Content-Range` start → ila proxy bddel l-range, kayrefus bdl ma ykherrej file corrupt. Had l-check **mohim** w mzyan.
- ✅ `merge_parts` kaychecki size dyal kol part 9bel l-merge.
- ✅ `same_file_version` (ETag + Last-Modified) b "compare ghir ila bjooj mawjoudin" — 3a9lani (server li kayna9es ETag ma kaykhasrch parts), walakin l-doc kaygoul "ETag-validated" w l-7aqiqa "ETag ila kayn". Zid `If-Range` f l-request bach l-check ykoun atomique.
- ⚠️ `Throttle.account` kayn3es b 50 ms chunks dakhil l-network thread, w global throttle m4chrka → m3a 8 workers, convoy effect mumkin. Mochkila machi kbira (speed limit ghir f l-khedma), walakin design smell.
- ⚠️ Retry counter `row.d.retries` ma kaytresetach 3la success → ila download fchel 2 marrat, nje7, w fchel 3awtani, `retries` kaybqa 2. Khass reset f Complete.
- ⚠️ `remove_finished` (`app.rs:2256`) kay7iyed ghir Complete — errored rows kaybqaw. IDM 3ndo "remove failed".
- ⚠️ `MAX_CONNECTIONS = 16` mktoub f comment "estimated" — ma kaynch source. Machi mochkila, walakin l-claim "verified from decompilation" khass ykoun daqiq (chof P2-4).

---

## 4. C — L-AMN (Security)

### P2-7 — Local API: far3 "fail-open" dead code + bla `Host` check 🟡

- **L-mochkila (sara7a):** `authorized()` (`api.rs:291-300`) fih `if expected.is_empty() { return true; }` b comment "No token file could be written: the API stays usable". **Walakin** `bridge_token()` (`model.rs:1073-1092`) **dima kayrjje3 token** (kaykteb tmp+rename, w kayrjje3 l-valeur 7ta ila l-write fchel; 7ta l-far3 "twice-process race" kayrjje3 token). So `expected.is_empty()` **3ammer ma kayji** → dak l-far3 **dead code**. Ana 9bel ma nsemmi-h fail-open, 7aqqaqt f l-kode w l9itou latent, machi exploitable f l-hala l-3adiyya.
- **3lach khass n3adlo b7al:** ila shi nhar tbeddel `bridge_token()` (wla t3awd tketbo b `Option`), l-far3 ghadi y-wlli fail-open b so9t. L-intention mktouba, so l-khatar baqi.
- **Zid:** ma kaynch check dyal l-`Host` header → DNS rebinding kayqder ywssel request `POST /add` mn page `evil.com` li kat-resolvi l `127.0.0.1`. L-token kayn f l-header, w l-page ma kay3refhach → kaybloki. **Walakin** ay 7aja kat3ref l-token (script, malware) katqder.
- **Fin:** `src/api.rs:291-306` (authorized), `src/main.rs:203-208`, `src/model.rs:1073-1092`.
- **L-7al:** (a) 7iyed l-far3 wla bddlo b `false` + log wa7ed + l-API t-tffa (fail-closed); (b) zid check `Host` ∈ {`127.0.0.1:port`, `localhost:port`}; (c) CORS: `Access-Control-Allow-Origin` ghir l `chrome-extension://<FlowGet-ID>` m3arfa (machi ay `*-extension://`) — l-token houwa l-defense l-7aqiqi, walakin l-CORS yqder ywlli 9as.

### P1-12 — IPC `:1003` bla auth, w houwa l-bab l-a9wa

- **L-mochkila:** `handle_connection` (`ipc.rs`) kayqra JSON line w kaydir l-command bla 7ta token w bla 7ta check. Ay program 3la l-machine (sghir, script, malware) kayqder: yzid download, y-wqef, y7iyed, ybeddel **settings** (`set_settings`), y7ell window (`show`), ydir `sniff_media`. Bla ma ykon 3ndo 7ta permission.
- **L-3illa:** l-design ghaliban wakhed mn "local = trusted". L-API (`:1004`) 3ndha token 7it "a web page can reach it"; l-IPC ma 3ndhach 7it "ghir l-host dyal l-extension kaykhdem biha". Walakin f l-7aqiqa **ay local process** kayqder yconnecti l `127.0.0.1:1003` (TCP normal). L-trust model mktoub f README (`:180` "The native-messaging port (1003) is local and does not need...") walakin l-3aqiba = ay malware local kayqder yst3mel FlowGet ka downloader.
- **L-7al:** (a) token f l-host manifest (l-browser kay3tih `path`, ma kaynch args? Native messaging kayqder y-passi `--parent-window` ghir; walakin l-host kayqder yqra `bridge.token` w yzido f kol message; l-app tchecki). (b) wla `ipc.port` file b permission dyal l-user + token fih: ay process dyal nefs l-user kayqder yqrah, so ma kaynch fra9 kbir 7aqi9i, walakin kayrf3 l-bar. (c) l-a9wa: Windows `GetNamedPipeClientProcessId` + allowlist dyal l-process (`flowget-host.exe`) — hadi **7el 7aqiqi**, walakin khass khedma.
- **Priory:** machi P0 7it l-bab dakhli, walakin khass ykoun f l-roadmap.

### P1-9 — GitHub PAT plaintext

- `install.ps1:227-232`: `gh auth token` → kaykteb `%APPDATA%\FlowGet\update-token.txt` (`-Encoding utf8`, bla ACL). Hada PAT b scope `repo` (kayqra **kol** repos dyal l-user) mktoub f roaming profile: kaytsync f domain, kayd-khl f backups, ay process/user 3la l-machine kayqrah. W `update.rs:110-135` kayqrah w kaysifto f `Authorization: Bearer` l `api.github.com`.
- **L-3illa:** "private repo → updates just work" shortcut. L-badil sahel: **public releases** (l-repo wa7dou, `update.rs` ma y7tajch token), wla fine-grained token (read-only, repo wa7ed, expiry) w f Windows Credential Manager machi file.
- **L-7al:** ila l-repo ghadi ybqa private: `cmdkey`/DPAPI (l-token ykoun encrypted b l-user) wla `gh` call ghir f install, machi file 3adi. Ila l-repo yqder ykoun public: ne7iyed l-token kaml (asra3 w aslam).

### P2-1 — `cmd /C start` injection

- `open_file` (`engine.rs:2978`): `Command::new("cmd").args(["/C","start","",path])`. `sanitize_filename` ma kaymne3ch `&`, `|`, `^`, `%`. Ila l-path bla spaces (e.g. `C:\dl\a&calc.exe`), `std` ma kayquotesh, w `cmd` kayqra `&` → kayrunni `calc.exe`. Nafs l-class f `torrent::open_externally` (`magnet:...&...`) w `update::open_url`.
- **L-7al:** machi b `cmd`: `ShellExecuteW`/`open` crate, wla `Command::new(path)` direct m3a `spawn` (Windows kay3ref l association). Zid sanitize li kaymne3 `&|^<>%` (wla ghir refus).

### P2-2 — Zip bomb + image decode

- `extract_archive` kaydir `enclosed_name` (zip-slip safe ✅) walakin **ma kaynch cap 3la l-total size** → archive dyal 10 KB kayqder y7ell 100 GB w y3emmer l-disk (auto_extract default false, good, walakin l-user kay-activih).
- `thumbs.rs` kayd-code images b `image` crate (≤4 MiB) b **automatique** (`show_thumbnails` default true). Image decoders homa attack surface classic (RCE f past). Acceptable walakin khass: (a) `image` 0.25 m7dell, (b) dir decode ghir mn be3d l-click machi auto, wla 7ett cap zyada (thumbnail ghir 48px, khass resize 9bel decode? ma kaynch). Zid l-disk cap f extract.

### Ay 7aja mzyana f l-amn (bach tkoun 3aref)

- ✅ `bridge.token`: 40 hex mn SHA-256(clock, pid, 2× RandomState), atomic write (`tmp` + rename) — mzyan.
- ✅ `safe_download_folder` (app.rs:229): kayrefus `\\server`, `..`, `\windows\system32`, `startup` — mzyan (ma kayrefusch `SysWOW64` walakin hada acceptable).
- ✅ `extract_archive` kayrefus l-paths li kaykhrjo mn l-folder.
- ✅ L-WebSocket tne77a (`ws.rs`) — ma kan 7ta wa7ed kayst3mlo, w daba ma kaynch 7ta port m7lol.
- ⚠️ `-ExecutionPolicy Bypass` f 3-4 blayes (folder picker, toast, install). Ma kaynch executable payload, walakin ila shi wa7ed 3ndo write 3la had l-scripts... normal f PowerShell ecosystem; note ghir.

---

## 5. D — L-EXTENSION (browser companion)

### P0-1 — Cookies 3ammer ma kaytsifto 🔴

- **L-mochkila:** `buildCapture` kaydir `cookies: String(f.cookies || "")` (`core.js:215`). **7ta wa7ed ma kaydir set dyal `cookies`** (`grep cookies shared/*.js` → ghir had l-line). Manifest Chrome/Firefox **ma fihch `"cookies"` permission**. W 7ta ma kaynch `document.cookie` (l-content script ma kayqder yqra httpOnly cookies).
- **Natiija:** `app.rs:3765-3772` kayqra `cookies` w kaydirhom f `RequestProfile`, w engine kaydir `Cookie` header (`engine.rs` get_with_profile) — **kolchi m9add w kaykhdem, walakin l-input dima farigh**. Ay file wra login (Google Drive, media sites, forums b session, hotlink-protected) kayji 403 wla 401.
- **L-3illa:** l-extension README kaygoul "with the session the browser had (cookies, referrer, user agent, content type)" — hadi **l-wa3d l-markazi** dyal IDM. L-kode kayn 3la l-jiha dyal l-app, walakin l-jiha dyal l-browser ma tketbatch. Ghaliban permission `cookies` tnsat mn l-manifest w mn l-plan.
- **L-7al (sghir, impact kbir):**
  ```json
  "permissions": [..., "cookies"]
  ```
  ```js
  async function cookiesFor(url) {
    try {
      return (await chrome.cookies.getAll({ url }))
        .map(c => c.name + "=" + c.value).join("; ");
    } catch (_) { return ""; }
  }
  ```
  w f `onDownloadCreated` / `captureUrl`: `cookies: await cookiesFor(url)`. Khass t7ett wara `sendReferrer` wla setting `sendCookies` (privacy). Note: cookies dyal https/http kaynin, sameSite ma kaymkench ykoun l-mochkila hna (app kaydir direct request).
- **Test:** `node --test` ma kayqderch y-testi `chrome.cookies` bhal daba (mock kayn f `core.test.mjs`? kayn mock dyal storage; khass mock dyal cookies).

### P0-2 — Takeover bla fallback: files kaydii3o 🔴

- `onDownloadCreated` (`background.js:121-155`): `shouldCapture` → **direct** `chrome.downloads.cancel` + `erase`, mn be3d `enqueue`. Ila l-app msdouda w ma bghatch t7ell (wla l-host ma msejjlch, wla l-user 7iyed l-extension), l-enqueue kaydir flush → 8 attempts (`MAX_ATTEMPTS`) m3a backoff, mn be3d **kay7iyed l-entry** (`core.js:352-357`) w l-user ma 3ndo la file f l-browser la f l-app. 
- IDM kaydir l-3aks: kay3rez (asks) w kaydir fallback: ila l-manager ma jawebch kaykhelli l-browser ykhelles.
- Zid: `askBeforeDownload` **kaykhdem** (`app.rs:3716` → `add_link(ask=true)` → kayfta7 file-info), walakin `start_while_asking: true` (default) kay3ni l-download kaybda **9bel** ma tchoof l-dialog → l-user ma kay3tihch wa9t y-refusa. So l-prompt "kayn walakin ma kaywqefch".
- **L-7al:** (a) 9bel cancel, check `connected` wla `appStatus()` b timeout 1.5s; ila ma kaynch → khelli l-browser dyalek (return bla cancel). (b) Ilà `askBeforeDownload` true → `chrome.notifications` b bouton wla ghir ma tdirch takeover. (c) Ila ba3d cancel l-flush fchel → re-downlod b `chrome.downloads.download({url})` ka fallback.
- Note: hadi kat3ni l-user kaykhser downloads **bla ma y3ref** (ma kaynch 7ta error), so P0.

### P1-14 — Content script: agressif w kayakhod l-click

- `all_frames: true` (`manifest` chrome+firefox) → kaykhdem f **kol iframe** (ads, players, trackers). Zid `setInterval(watchPerformance, 4000)` kaybqa kaydir resource scan 3la kol frame kol 4s 7ta l-akhir dyal l-page lifecycle.
- Button "Download this video" kaytzad 3la **kol** `<video>`: `attachButton` (`content.js:70`) b `z-index: 2147483647` w appended l `document.documentElement` → kayban f sites li 3ndhom player custom / fullscreen (YouTube, Netflix, Twitter) w kaydir overlay 3la l-controls. W `videoButton` setting ma kayqrahch.
- Alt+click (`content.js:28-43`) kayakhod **kol** alt+click 3la link (7ta ila l-app msdouda) → `preventDefault` + `stopPropagation` + `sendMessage` li kayfchel b so9t → **l-user ma kaywsslo walou**.
- **3lach:** l-content script ktab ka "proof of concept" (demo), ma t-tuningach 3la sites 7aqi9iyyin.
- **L-7al:** (a) bddel `all_frames` l `false` (wla khelli ghir frames b video b `match_about_blank: false`); (b) ila `videoButton` false → ma tdirch button; (c) 9bel alt+click, dir `ping` l l-background b timeout 300ms; ila ma jawebch khelli l-click y3ddi; (d) `MutationObserver` kayn (mzyan) — `setInterval` tzid ghir 3la l-main frame; (e) `shadow DOM` mzyan bach site CSS ma ykhesro — hadi mzyana ✅.

### P1-10 — Menus/settings stale + version

- `buildMenus()` kayt3ayet ghir f `start()`/onInstalled/onStartup + mn popup (`setSettings`). L-settings kaytbeddlo f **l-app** (Browser dialog), w l-extension katqrahom ghir mn be3d `refreshSettings()` f l-startup dyal l-worker. → ila bddelt `menuDownload` f l-app, l-menus ma kaytbeddloch 7ta t-restart l-browser.
- **L-7al:** `chrome.alarms` (kayn deja `fg-flush` kol 1 min) → dir `fg-settings` kol 2 min t3ayet `refreshSettings()` + `buildMenus()` ila tbdel chi 7aja. Wla (7sen) l-app tdir `set_settings` push ila l-extension 3ndha channel — ma kaynch (`nativeMessaging` one-shot). So alarm houwa l-7al l-basi7.

### P2-5 — Generated copies committed bla drift check

- `extension-v2/chrome/*.js` w `firefox/*.js` kayt-generatiw mn `shared/` b `build.ps1` w homa **committed**. L-yom homa identical (verifit b diff), walakin ila shi wa7ed 3ddel `chrome/core.js` direct, l-CI kaybni (kay3awd generation) walakin ma kayqarench m3a git → drift ma kaytbanch 7ta l-release.
- **L-7al:** f CI: `pwsh build.ps1 && git diff --exit-code extension-v2` → kayfchel ila drift.

### Zid 3la l-extension (mzyan/nqas)

- ✅ `capture_id` end-to-end (dedupe) w durable queue f `storage.session` + backoff + badge. Hadi **7sna mn bzaf**.
- ✅ `sw.js` classic worker + `importScripts` — valid MV3.
- ⚠️ MV2 Firefox (`persistent: true`) — kaykhdem daba, walakin Firefox ghadi y7iyed MV2 ghaliban f 2026. Roadmap: port l MV3 (`background.scripts`→`service_worker` + `browser_specific_settings`).
- ⚠️ `resolveYouTube` regex `/ytInitialPlayerResponse\s*=\s*\{.+?\}/s` — fragile (consent page, `var` wrappers, escaped strings). Ila fchel → "no video found".
- ⚠️ `captureMediaOfTab` kayakhod `media[0]` — mumkin ad video 9bel l-video l-7aqiqi. `getMedia` ma kayrtabch b size/duration.
- ⚠️ `popup.js` "Settings" → `chrome.runtime.openOptionsPage()` w `options_ui.page = popup.html` → **kay3awd yfta7 l-popup** f tab. L-settings l-7aqi9iyya f l-app. Da3f UX.
- ⚠️ `openApp` ila fchel → kayfta7 GitHub repo (`background.js:192`) — 3ajib: user kaybghi ydl download, kayji 3la GitHub.
- ✅ Notifications kayn permission, walakin `settings.notifications` ma kayqrahch (P1-1).
- ⚠️ `chrome.downloads.onDeterminingFilename` ma kayst3melch. **Note:** had l-API **MV2 only** (ma kaynach f MV3), so f Chrome ma kaynch badil sari7 dyal `suggest({filename})`. Had l-7aja katw9e3 takeover (cancel) ka l-7al l-wa7id f MV3 — d7ik, walakin 3ndo l-mochakil dyal P0-2 (fallback). F Firefox (MV2) tqder tst3mel `onDeterminingFilename` bach t-rename **9bel** ma l-browser ykteb, bla takeover. Hadi **roadmap** (Firefox only).

---

## 6. E — UI/UX

### P1-2 — `--minimized` w "hide to tray"

- Installer (`installer/src/main.rs:157`) w `install.ps1:217` kayketbo f Run key: `"flowget.exe" --minimized`. `main.rs` ma kayqrahch (`_ => {}`) → **l-app kat7al b window kbira f kol login**, w l-user 3ndo `close_to_tray: true` (default) li kaygoul l-app katbqa f background — so kaymken la ykhelliha. W had l-flag tnsa mn `_minimized_to_tray`.
- "Hide to tray" (`app.rs:9963-9970`): `ViewportCommand::Minimized(true)` f eframe kayb3et minimize l l-window manager; f Windows kayban f l-taskbar ka minimized, machi hidden (khass t-testi 3la l-machine). `hidden_to_tray = true` w mktoub w ma kayqra-hch 7ta wa7ed. `hidden_to_tray = true` w mktoub w ma kayqra-hch 7ta wa7ed (`grep hidden_to_tray` → 3 blayes: field, `false`, `true`). So ma kaynch hide 7aqiqi; l-window katbqa f taskbar.
- **L-7al:** (a) f `main.rs` zid `"--minimized" => minimized = true` w mn be3d `viewport.with_visible(!minimized)` (wla `Minimized(true)` f `update` awal frame); (b) bddel hide: `ViewportCommand::Visible(false)` (egui 0.31 kaydirha) w `bring_to_front` kay3awd `Visible(true)` (deja kaydirha ✅).
- Hadi kat3mel fra9 kbir f l-first impression: IDM kaybqa f tray, machi f taskbar.

### P2-3 — UX dyal l-queue/tray/dialog

- Tray menu: ghir `Show FlowGet` + `Quit` (`init_tray`). IDM 3ndo: Show, Pause all, Stop all, Speed mode (unlimited/limited), Exit. `tray_count` kayn ("FlowGet - N finished" f title) walakin l-menu fqir.
- "Clear finished" kay7iyed **ghir** Complete (`remove_finished`); Error rows kaybqaw 7ta l-akhir → l-user kaybqa y7iyedhom wa7ed wa7ed.
- `complete_dialog` default (ila `dont_show_complete` false) kayt7al 3la kol file; IDM kaydir balloon sghir. `windows_toast` w `Sound` kaynin, so 3ndek 3 notifications f nefs l-we9t (dialog + toast + sound). Zid: l-toast kaykhdem b **powershell.exe** jdid kol mra (~200-400 ms + AV scan) — machi efficiency.
- Clipboard monitor (`app.rs:9943`) kaydir "link prompt" f corner; ma kaynch setting "add directly" (IDM 3ndo "don't ask" mode).
- Dialog dyal Preferences = 903 satr f scroll wa7ed, b switch ma kaykhdmouch (P1-1) → l-user kayd-khel f confidence.
- Search box kaykhdem, filters kaynin, sidebar, dashboard, insights — hadi **7sna mn IDM** f l-modern UI. Mad7ha.

### Structure dyal l-UI (lakan t3mel refactor)

- `draw_options_dialog` (903), `draw_file_info_dialog` (606), `draw_add_dialog` (371), `handle_command` (319), `draw_main` (288) — hadu l-5 dial l-refactor l-awwal. Kifach: nqel `draw_*` l `src/ui/*.rs` b trait/impl extension (`impl FlowGetApp` f module akhor mumkin f Rust ila l-struct `pub`), w `handle_command` l match 3la enum `Command` (parse 9bel) → kaybqa enum dispatch. **Fayda:** `app.rs` tanqes l 3,000 satr w l-bugs kaybano.

---

## 7. F — BUILD / RELEASE / INSTALLER

### P1-8 — L-versions w l-CI ma kayt3awdch

> **Stato: m7soul f 0.5.0** — l-nqat li tdar: `installer/build.rs` kayqra
> `../Cargo.toml` w kay3ti `FLOWGET_VERSION` → l-wizard w ARP kaygoulou nafs
> l-version (0.5.0, machi 0.1.0); `release.ps1` ma kaybddelch l-ext manifests
> (2.0.0 3ndha cycle dyalha); `.github/workflows/release.yml` kaybni `release`
> mn tag w `workflow_dispatch` (release job kan naqes); `Cargo.lock` m3a
> l-bump; README badge m3a `release.ps1`. Li bqa: fmt/clippy f CI, drift dyal
> `build.ps1`, w signing/checksums.

- `Cargo.toml:3` = `0.4.1`; `installer/Cargo.toml:3` = `0.1.0`. L-wizard kay-affichi `format!("Version {VERSION}")` (`installer/src/main.rs:405`) b `VERSION = env!("CARGO_PKG_VERSION")` = **0.1.0** 7ta mnin kay-installi 0.4.1. ARP (`DisplayVersion`) kayqra `version.txt` (mzyan) → so l-UI katgoul 0.1.0 w Add/Remove Programs kaygoul 0.4.1.
- `release.ps1:33-49` kaybddel `Cargo.toml`, `package.ps1`, w **l-ext manifests**, walakin **machi `installer/Cargo.toml`** → l-wizard kaybqa 0.1.0 l l-abad.
- `RELEASE-CHECKLIST.md:3` kaygoul `cargo test` **81 passed**; l-waqi3 **115** (`grep -c "#\[test\]"` = 115). W l-header kaygoul `app\target\release` w l-repo houwa l-app (path ghalt f checklist).
- CI (`ci.yml`): windows job kaybni debug + test + installer; **bla clippy, bla fmt, bla `--release` test**, bla release job. L-commit message kaygoul "115 tests + clippy clean" walakin clippy ma kay-runniwch f CI → claim bla evidence.
- `installer/build.rs`: ila `payload.zip` ma kaynch → kaykteb **empty zip** w l-build kaynje7 → Setup.exe li kay-installi **walou**. CI kaybni had l-Setup l-fari8 3la kol push. `.gitignore` kat-excludi `payload.zip` → ay clone + `cargo build -p installer` = Setup farigh bla warning.
- `release.ps1:36-49` kaybddel version dyal extension b regex `"version": "\d+\.\d+\.\d+"` → kayst3mel `$Version` dyal l-app: 2.0.0 → **0.4.2** f l-release l-jaya (semantically **downgrade**, machi upgrade). Chrome kayrefus "downgrade" f l-updates (w update URLs dyal Web Store). L-extension khass ykoun 3ndha cycle dyalha (2.0.0 → 2.0.1), wla semver wa7ed l kol chi (l-app tzid l 2.0.0).
- `update.ps1` kaycopi **ghir** `flowget.exe` + `flowget-host.exe`, mn be3d `install.ps1 -SkipBuild`: `install.ps1` **ma kaycopi-ch l-extension** l `$TargetDir` (kaygoul l-user "Folder: $ExtensionDir\chrome" li kayn f **l-repo**). So: l-update ma kayjeddidch l-extension, w ila l-user 7iyed l-repo, ma ybqach 3ndo extension.
- **L-3illa l-3amma:** kayn **joj installers** (`install.ps1` dev-oriented li kayt7emmel repo, + `FlowGet-Setup.exe` self-contained) w joj release paths (`release.ps1` + `update.ps1`), kol wa7ed 3ndo l-versions dyalou. Ma kaynch single source of truth.
- **L-7al (b trteeb):**
  1. `installer/Cargo.toml` version = app version (`release.ps1` ybddlo).
  2. CI: zid `cargo fmt --check`, `cargo clippy -- -D warnings`, w `cargo build -p installer` ghir ila payload kayn (`if (Test-Path payload.zip)`), sinon `echo "no payload"`.
  3. zid f CI `pwsh build.ps1 && git diff --exit-code extension-v2` (drift).
  4. release job (tag → build → sign → `gh release`) b `signtool` (wla f l-a9al: Authenticode + SHA256 checksums f l-release notes).
  5. update.ps1: ycopi l-payload kaml (extension + README) wla ma ybqach kayst3mel `install.ps1` — 7ett `installer.exe /S` silent.
  6. `RELEASE-CHECKLIST` ywlli generated mn test count (wla ma yktebch 3adad).

### P2-4 — Bla LICENSE w "decompiled evidence"

- `git ls-files | grep -i licen` → walou; `Cargo.toml` bla `license`. Repo bdoun license = **ma kaynch 7tta 7aqq l-user yst3mel, y-modifier, y-wezze3**. 7ta ila private, hadi machkla f l-future ila bghit tshar.
- Comments kaydwiw 3la `FUN_0058fd60 @ 0x58fd60` w "read out of the original download manager" (`engine.rs:15-27`, `model.rs:105`) — hada **reverse engineering dyal binary dyal shi wa7ed akhor** mktoub f l-kode. Ila l-projet kwsser l-qadiya, hadi evidence d7d l-projet. Ma kaynch `MECHANICS.md` li kaygoul README kayn → l-claims bla dokument.
- **L-7al:** (a) 7ett LICENSE (MIT/Apache-2.0 ila bghit tshar); (b) bddel l-comments: "verified by black-box testing" ila ymken, wla 7iyed l-addresses; (c) `docs/MECHANICS.md` b l-9youd w l-experiments (had docs katchouf l-"methode dyal IDM" b evidence, machi b addresses).

### P2 — Versioning/runtime okhra

- `install.ps1` kaydir `$extensionId` hardcoded + l-manifest key pinned: ila tbeddel l-key f manifest, khass tbeddel f 3 blayes (`native_host.rs:17`, `install.ps1:83`, `installer/src/main.rs:21`) → source of truth = manifest key → generate `EXTENSION_ID` wla derive mn l-key. 
- `install.ps1:167/178` kaykteb l-manifests b `Out-File -Encoding utf8`. F Windows PowerShell 5.1 hada kayzid **BOM**; Chrome native messaging manifest b BOM 3ndo reports dyal fchel (l-parser dyal Chrome strict f ba3d l-versions). Ma 9dertch n-testiha hna (ma kaynch Windows/Chrome), so **khass t-testi-ha**: ila l-host ma kayt3refch, bddel l `[IO.File]::WriteAllText` (kifach kaydir `release.ps1`) wla `-Encoding utf8NoBOM` f PS7.
- `build-setup.ps1` kayst3mel `Compress-Archive` — ma kay3mel **deterministic** zip (timestamps) w kayfqed empty dirs; machi mochkila kubra.
- `release.ps1` `git push origin main` — ila runni mn branch akhor, kaypushi l main b so9t. Khass check `git branch --show-current` == main.

---

## 8. G — DOCS

### P1-11 — README kaydwi 3la features ma kayninch

`README.md` (verifit kol wa7ed b grep):
- `ANALYSIS.md`, `MECHANICS.md` — **ma kayninch** (`git ls-files`).
- "page panel including **Download all images** and **Import Browser Downloads**" — panel ma kaynch f extension; "Download all images" ma kayn f 7ta blasa; "Import Browser Downloads" = `ask_browser_for_history` → WS only → dead f default.
- "Supports Alt+click takeover, YouTube MP4/audio flow" — Alt+click kayakhod clicks 7ta ila app msdouda (P1-14); YouTube flow ma kaykhdemch (P1-4).
- "with the session the browser had (cookies...)" — cookies ma kaytsifto (P0-1).
- `extension-v2/README.md` "Install it the way IDM does" — Firefox auto ✅, Chrome manual ✅ (mktoub w s7i7), walakin "it works the way IDM does" houwa claim li l-kode ma kaywsselch (cookies + fallback).
- `RELEASE-CHECKLIST` path ghalt + 81 vs 115.
- **3lach:** README kaytkteb b l-hedaf ("ghadi ykoun"), w l-kode kaytsna. Ma kaynch CI check li kayqaren claims.
- **L-7al:** README ykoun "what works today" + table "limitations" s7i7a (kayn déjà section, zidha b cookies/DASH/panel). 7iyed les refs l docs ma kayninch wla zidhom. Dir `docs/STATUS.md` m7addath.

---

## 9. L-METHODE dyal IDM — kifash IDM kaykhdem, w kifash tqelleb FlowGet 3liha

Hadi l-jawab 3la l-talab l-akhar: "l-methoud dyal IDM". IDM machi "file downloader sghir b segmentation". IDM = **10 7ajat mrebbtin**. Kul wa7da kayna f FlowGet b 3 states: ✅ kayna, 🟡 naqsa, ❌ ma kaynach.

### L-10 7ajat dyal IDM

**1. Interception 9bel ma l-browser ykteb (BHO / extension)**
IDM kayd-khel bin l-click w l-save: kayakhod URL, headers, **cookies**, referrer, UA, w 7ta POST body. Kay-cancel l-copy dyal l-browser w kaybda howa l-transfer. Ila l-manager ma jawebch → **fallback** l l-browser.
→ FlowGet: 🟡 (native messaging ✅, cancel ✅, **cookies ❌**, POST body ❌, fallback ❌).
Wazifa #1: cookies + fallback. Hadi kat9elleb "integration 3adia" l "IDM".

**2. Probe dyal l-capabilities**
`Range: bytes=0-0` → status 206?, total size, ETag, Last-Modified, Accept-Ranges, Content-Disposition.
→ FlowGet: ✅ `probe_ranges` kaydir 9bel, kayqra ETag/LM/total/resumable. Mzyan.

**3. Dynamic segmentation**
Ybda b N segment (size ~2 MiB+), w **yqis sra3a dyal kol segment**: ila wa7ed bta, y9smo l joj, y7ett l-jdid f queue, yjme3 l-fragments mnin kaykmlo. Kayqder y-wssel l 32 connection 3la file kbir bla ma ybda bihom.
→ FlowGet: 🟡 `plan_ranges` + work queue (fikr s7i7 ✅), walakin **bla dynamic split** (part s3iba katkhalli worker 3la dyalha) w **bla per-host cap**.

**4. State crash-proof**
Sidecar b offsets dyal kol segment kaytkteb b sur3a (w fsync), bach ila PC t-tffa / power cut, resume ykoun byte-exact. Validation b ETag/Last-Modified **w If-Range**.
→ FlowGet: ✅ sidecar `.flowget.json` + parts + validators; 🟡 bla `If-Range`, w l-meta ma kaytsyncch (fsync) → f power cut l-meta yqder t3awd 9dima w parts jdad → `merge_parts` kaychecki size so kay-mne3 corruption (mzyan ✅), walakin khass `sync_all`.

**5. Write in place + preallocate**
IDM kaykteb kol segment f blasto f l-file (seek + write), b file preallocated. Ma kaynch merge f l-akhir, ma kaynch 2× disk.
→ FlowGet: ❌ `merge_parts` copy. Hadi **l-fra9 l-akbar f l-efficiency** (2× I/O + 2× space).

**6. Connection reuse + HTTP/2 + keep-alive**
IDM kaybqa yst3mel nafs l-connections (keep-alive), kaydir HTTP/2 ila kayn, w kaydir retry b no-progress watchdog (30s) w reconnect counter (3).
→ FlowGet: 🟡 watchdog ✅ (30s, 3 retries — mktoub f `engine.rs:15-27`), walakin **HTTP/1.1 ghir**, w agent jdid kol retry → handshake jdid. `build_agent_manual` khass ybqa barra mn l-loop.

**7. Session fidelity (l-7aja li katkhelli IDM ykhelles files li l-browser kaykhser)**
Cookies + UA + Referer + Authorization + proxy + **POST body** (forms) + 3arban.
→ FlowGet: 🟡 UA/Referer/auth/proxy ✅ (RequestProfile kbir), cookies ❌, POST ❌.

**8. Protocols**
HTTP/HTTPS/FTP, FLV media, HLS, DASH, YouTube (decipher). IDM 3ndo "browser integration" li kayakhod l-streams mn l-browser ila ma khdachch.
→ FlowGet: ✅ HTTP(S) b redirects manuel, ✅ HLS (AES-128, EXT-X-MAP, variant best, pause/resume naqes), ❌ DASH (mrefus b design), ❌ YouTube (pair ma kaywsselch), ❌ FTP, ❌ POST.
L-7al l-amali: `yt-dlp` ka sidecar + `ffmpeg` merge auto; DASH parser (MPD + Representation + SegmentTemplate) b `ffmpeg` merge. Hadi l-khedma li kat3ti 70% dyal l-value.

**9. Queue / scheduler / speed modes / site grabber**
IDM: queues, scheduler (start/stop at time), speed limiter (global w per download, w "turbo" mode), site grabber (download kol l-links mn site b filters), categories, clipboard.
→ FlowGet: ✅ queues b priorities w per-queue max ✅, scheduler ✅, speed limit global + per download + schedule ✅, grabber ✅ (walakin bla cookies/referrer → protected pages ❌), categories + auto-organize ✅, clipboard ✅. **Had l-jiha 9reba bezzaf mn IDM, w f chi 7ajat 7sen (dashboard, insights).**

**10. UX dyal l-manager**
Tray icon b menu (pause all/stop all/speed/exit), balloon 3la kol file, "download later", browser takeover prompt, refresh expired link, resume after reboot, batch/add all.
→ FlowGet: 🟡 tray fqir (Show/Quit), complete dialog kol mra, `remove_finished` ghir Complete, refresh link ✅ (re-probe), resume after reboot 🟡 (ya3ni l-status kayrje3 Paused w l-user kaybda), batch ✅ (`Grabber`).

### L-khlasa f jadwal wa7ed

| # | IDM | FlowGet | Fra9 |
|---|---|---|---|
| 1 | interception + cookies + fallback | 🟡 | **cookies ❌, fallback ❌** |
| 2 | probe | ✅ | — |
| 3 | dynamic segmentation | 🟡 | split dynamique, per-host cap |
| 4 | anti-crash state | ✅ (naqes fsync) | If-Range, sync |
| 5 | write in place | ❌ | **merge copy** |
| 6 | reuse + h2 | 🟡 | h2, agent reuse |
| 7 | session fidelity | 🟡 | cookies, POST |
| 8 | protocols | 🟡 | **DASH, YouTube, FTP** |
| 9 | queue/scheduler/grabber | ✅ | grabber bla session |
| 10 | manager UX | 🟡 | tray, dialog, cleanup |

### L-roadmap (b trteeb l-awlawiyyat w impact/effort)

**Marhala 1 — "Sadiq l-wa3d" (1-2 semaines)** — blaha ma kayn7ta 7ta feature jdid, kaythbet l-ashya:
1. P1-15: l-check dyal `downloaded == total` f `run_single` + test dyal truncated response. (sghir, hardening)
2. P0-3: `remove_row` + reap. (sghir)
3. P2-7: API fail-closed (7iyed l-far3) + Host check. (sghir)
4. P0-1: cookies permission + `chrome.cookies.getAll` + setting. (motawasset, **impact = l-wa3d dyal l-projet**)
5. P0-2: fallback ila app msdouda + check `askBeforeDownload`. (motawasset)
6. Ne7iyed wla n9ad l-13 dead settings (P1-1). (sghir, **thiqa**)
7. `--minimized` + hide-to-tray (P1-2). (sghir)
8. HLS resume check + live guard (P1-3). (sghir/motawasset)

**Marhala 2 — "Sra3a" (2-4 semaines):**
9. agent barra mn l-loop dyal segment (P1-5a) → sra3a f l-retries.
10. per-host semaphore (P1-5b).
11. dynamic split dyal l-segment l-bti2 (P1-5c).
12. `sync_all` 3la l-meta + `If-Range` f l-probe (P1-4/6).
13. i18n: ~110 string → `tr()` + CI check + Arabic policy (P1-7).
14. build: versions, clippy/fmt, payload guard, license, drift check (P1-8/P2-4/P2-5).

**Marhala 3 — "IDM-level" (1-2 chhour/asa2i3):**
15. `yt-dlp` sidecar (+ fallback) w ffmpeg merge **auto** (P1-4) — hadi l-khedma l-kbira.
16. DASH (MPD) parser minimal: `SegmentTemplate` + `Representation` video/audio + merge ffmpeg.
17. write-in-place + preallocate (P1-6) — refonte dyal `run_segmented`.
18. `onDeterminingFilename` f l-extension (rename 9bel l-save).
19. IPC auth (named pipe + client PID) (P1-12).
20. Signing + release CI + checksums (P1-8).

---

## 10. 5 7ajat bdaw bihom daba (khlasa 3amaliyya)

1. **L-check dyal l-size f `run_single`** — 10 satr, kate7mi mn file naqes li kayban kamel f 7alat edge. (P1-15)
2. **Cookies f l-extension** — 5 satr f manifest + 8 f background: hadi kat-beddel l-projet mn "downloader" l "downloader li kaywssel l protected links". (P0-1)
3. **Fallback ila l-app msdouda** — kat-mne3 l-user ykhser downloads b so9t. (P0-2)
4. **Ne7iyed wla n9ad l-13 setting li ma kaykhdmouch** — l-thiqa dyal l-UI katbda hna. (P1-1)
5. **`remove_row` + reap** — 15 satr, kat7iyed race li kayqder t-akhlet `.part` dyal download jdid. (P0-3)

W mn be3d hadu, l-khedma l-kbira l-wa7da li katchouf l-user = **l-3arabia/Darija** (P1-7) — 7it l-user l-maghribi kayfrr9 bin app "English b Darija f l-settings" w app kayt7emmel lougha dyalou.

> **L-hiba l-mohimma:** had l-projet machi "khayeb". L-engine, l-inbox dyal l-browser (write-ahead + dedupe), l-resume b validators, l-HLS b AES, l-queue/scheduler, l-115 test — had l-ashya **kayn bzaf dyal les managers li kaykhllso**. L-mochkila ghir f l-tafasil li kayfrr9o bin "mzyan" w "IDM": cookies, fallback, DASH/YouTube, write-in-place, w sidaq dyal l-UI. Had l-5 huma li kaykhabbiw 90% dyal l-valeur.
