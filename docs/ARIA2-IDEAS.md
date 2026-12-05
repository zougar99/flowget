# FlowGet × aria2 — chno khda mn aria2, w fin t9addem 3lih

**Document dyal l-khdma:** FlowGet vs aria2 1.37.0 (l-mashro3 l-3alami dyal les
downloaders f l-terminal, MIT, 197 option) — kifach FlowGet yakhod ma3louma
mn l-meilleur l-3alam f download engine, w f nafs l-wa9t ykoun 7san mnh f
chi 7ajat. Ila bghit l-moqarana m3a Prism (l-UI), rah f `docs/PRISM-IDEAS.md`.

L-branch: `arena/fe3056df-flowget`. Koulchi li mktoub hna kayn f l-code.

---

## 0. L-khlasa (status)

| # | Chi 7aja men aria2 | Chno 3nd aria2 | Chno 3nd FlowGet daba | Status |
|---|---|---|---|---|
| 1 | `--checksum=TYPE=DIGEST` | Option opt-in; kay9ra l-file **mrra tanya** bech y7seb l-hash | L-hash kayt7seb **f nafs saf7a** dyal l-joining (bla ma t9ra l-file tani), w kay-t7fad dima | ✅ |
| 2 | Checksum bla flag | Khass user y3yet l-option b l-yed, f koul mrra | Koul file li kay-salé 3ndo SHA-256, l-user ma kaydir walou | ✅ |
| 3 | `Digest: sha-256=…` (RFC 3230) | Kay-t-ignoré (aria2 ma kayverifi-hch mn l-header) | Kay-t9ra w kay-tqaren m3a l-hash dyal l-file | ✅ |
| 4 | `--remote-time` | Kay7ett l-date dyal server 3la l-file | Kif kif, + option l-koul download w f koul file b wa7do | ✅ |
| 5 | Checksum li kay-dkhel mn l-browser/API | Ma kaynch (CLI) | `checksum` fi payload dyal l-capture w API, w `remote_time` | ✅ |
| 6 | Split model (`-s`, `-k`) | Split statique: 5 connections, min 20M, koul range ≥2×20M | Plan dyal FlowGet: 2 MiB par part, cap 4× connections, max 64 part | ⚠️ far9 f l-strategy (chouf §4) |
| 7 | Mirror failover | `-s` kay-tqssem 3la mirroirs m3a `--max-connection-per-server` | Mirroirs kaynين, walakin kay-tjerreb wa7ed mn be3d l-akher (machi parallelism) | ⏳ §5 |
| 8 | `--netrc-path` | Kay9ra login mn `~/.netrc` | Login par-file kayn (`auth`), netrc la | ⏳ §5 |
| 9 | `--save-session` | Session JSON kay-t7fad w kay-t3awed | State dyal app kayn, walakin machi format aria2 | ⏳ §5 |
| 10 | `--enable-rpc` | JSON-RPC 3la TCP | API locale HTTP + WebSocket | ✅ (different shape) |

**L-fikra l-kbira:** aria2 3ndo l-options, FlowGet 3ndo l-defaults. L-user dyal
aria2 khass y3ref 197 option bech ykhdem mzyan; l-user dyal FlowGet kay-t3awed
y-dir download w l-checksum kayn. Hada howa l-far9 li bninah f had l-khdma.

---

## 1. L-3amoud l-f9ari: l-hash bla ma t9ra l-file tani

### 1.1 Chno kaydir aria2

`aria2c --checksum=sha-256=… file.iso`:

1. Kay-téléchargi l-file kaml (f l-RAM/disk, m3a l-parts).
2. Mn be3d ma ysali, kay-fta7 l-file **w kay9raha kamla** bech y7seb l-hash.
3. Ila ma ja-ch match, kay3awed l-download mn l-loula (wla kay-khrej b error).

L-mochkil: file dyal 40 GB kay-t9ra **juj mrat** — mrra f l-download, mrra f
l-verification. F disk HDD, hadi 3-5 daqi9a zyada. W ila ma3titich
`--checksum`, ma kayn ta hash: l-user ma 3ndoch tari9a y3ref wach l-file li
3ndo howa li kan f l-server.

### 1.2 Chno kaydir FlowGet

L-engine dyal FlowGet kay-jme3 l-parts f file wa7ed f `merge_parts_hashed`
(`src/engine.rs:2036`). L-joining deja kay9ra koul byte dyal koul part bech
ykteb l-file l-nahawi — donc l-hasher kay-dkhol f nafs l-boucle:

```rust
loop {
    let read = input.read(&mut buffer)?;
    if read == 0 { break; }
    hasher.update(&buffer[..read]);        // l-hash 3la tari9 l-kitba
    output.write_all(&buffer[..read])?;
    built += read as u64;
}
```

L-natija: `(built, sha256)` kay-rje3و b jouj. `built` kay-tqaren m3a
`expected` (l-parts kamlin) w m3a `on_disk` (l-metadata dyal l-file li
kay-tsala) — jouj checks f nafs l-pass. L-hat l-hash kay-wsel l-UI f
`LiveProgress.sha256` (`src/engine.rs:53`) w kay-t7ett f `Download.checksum`
(`src/model.rs:361`).

L-far9 f l-wa9t: **0 saf7a zyada**. L-verification dyal file 40 GB = 0 seconde
zyada 3la l-joining li kan ghadi ykoun dima.

### 1.3 W l-download dyal connection wa7da?

`run_single` (`src/engine.rs:2111`) ma kay-jme3ch parts: kaykteb direct f
l-file. Tma l-hasher kay-dkhol f boucle dyal l-kitba nafsha (`hasher.update`
9bel `write_all`) w `finalize` kay-t7seb f l-akhir (`src/engine.rs:2378`).

Ila l-file kan **resumed** (`offset > 0`), l-bytes l-9dam ma dazouch 3la
l-hasher f had l-run (`hashing = offset == 0 && !resumed`,
`src/engine.rs:2265`). FlowGet ma kay-s3ach y3ti hash na9ess: kay-skit 3la
l-hash f had l-7ala w l-app kay-7sebha mn be3d f thread (`start_post_jobs`).
Hadi hiya l-7aja l-wa7da li mazal kayn fihа 9ra tanya, w hiya l-7ala
l-estithna'iya (file m9tou3 mn 9bel).

---

## 2. `Digest: sha-256=…` — l-header li 7ta wa7ed ma kay9rah

RFC 3230 kay7ett f l-response header bhal:

```
Digest: sha-256=LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=
```

L-server kaygoul: "hada howa SHA-256 dyal l-bytes li 3titk". Ta 7ed ma
kay-t7e99e9-h: aria2 ma kay-verifi-ch, l-browsers ma kay-3tobrouch, l-CDN
kay-x'ett-h. 3lach? 7it l-verification kay-tele9 l-server y9ra l-file kaml
bech y7seb l-hash — walakin l-servers l-kbar (releases, mirrors) deja
3ndhom l-hash w kay-7ett-ouh b la kost.

FlowGet kay9ra-h f `parse_digest_sha256` (`src/engine.rs:790`) w kay-7ettou f
`LiveProgress.expected_sha256` (`src/engine.rs:57`) men `probe_ranges`
(`src/engine.rs:1537`) — l-probe li deja kaydirha bech y3ref l-total w
l-ETag. Mn be3d, f wa9t l-completion, `expected_sha256` kay-tqaren m3a
l-hash li t7seb (`src/app.rs:2624`).

L-khasara ila ma matchawch: l-file kay-b9a m3a `error` mktoub w notice f
l-activity centre — b7al ila l-mirror 3tak file akhor. Hadi 7aja li **7ta
aria2 ma kaydir-hach**.

L-fa'ida l-kbira: l-probe kay-dir `bytes=0-0` (1 byte), donc l-header kay-wsel
b 1 byte dyal traffic, w l-verification dyal file kaml kay-jat men 3nd
l-server bla ma y3awed y9ra l-file 3la l-user.

### 2.1 `normalize_checksum` — l-user kay-lsse9 w kay-khrej

`normalize_checksum` (`src/engine.rs:829`) kay-qbel tleata dyal l-achkal:

| Chno kaykteb l-user | Chno kay-welli |
|---|---|
| `2cf24dba…` (64 hex) | kif howa, lowercase |
| `sha-256=LPJNul…=` (Digest line) | hex |
| `LPJNul+wow4m…=` (base64 44 chars) | hex |

W ila 3ta chi 7aja ma kay-fhemhach: kay-b9a kif ma kan, comparison kay-fchel
w l-user kay-chouf `The checksum of the file does not match` — ma kay-mchich
l-check b la ma3louma.

---

## 3. `--remote-time`: l-date dyal l-site 3la l-file

Ari2 `--remote-time` kay7ett `Last-Modified` dyal l-response 3la l-file li
tsala. 3lach kay-hemm: backup tools (rsync, robocopy) kay-qarno l-dates bech
y3arfou wach khass y-copy; ila l-date dima "daba", kay-copy koul mrra.

FlowGet kaydir nafs l-7aja b tleata dyal l-ajza':

1. **L-9ra** — `parse_http_date` (`src/engine.rs:752`) kay-fta7 `Wed, 21 Oct
   2015 07:28:00 GMT` bla locale (l-header dima English w GMT). Kay-tsta3mel
   chrono b `default-features = false, features = ["clock"]` — 7ta 7aja zyada
   f l-binary.
2. **L-tre7il** — l-timestamp kay-dkhol f `LiveProgress.remote_modified`
   (`src/engine.rs:49`) men joj blayes: l-probe (`announce_headers`,
   `src/engine.rs:1050`) w l-response dyal `run_single` (`src/engine.rs:2204`).
3. **L-kitba** — `set_file_modified` (`src/app.rs:10539`) kay7ett l-date 3la
   l-file mn be3d ma tsala, b `File::set_modified` (std, bla crate zyada).
   Ila l-filesystem rfed (FAT b date kharej men range), ma kaynch error:
   download msali mashi download fachl.

L-CLI w l-API b-jouj:

```
flowget add https://site.test/f.iso --checksum sha-256=LPJNul+…= --remote-time
curl -X POST http://127.0.0.1:1004/add -H "X-FlowGet-Token: $T" \
  -d '{"url":"https://site.test/f.iso","checksum":"LPJNul+…=","remote_time":true}'
```

L-option kayn f tleata dyal l-mstawayat:
- `Prefs.remote_time` (`src/model.rs:713`) — l-koul l-downloads jdad.
- `Download.remote_time` (`src/model.rs:374`) — l-file b wa7do.
- Checkbox f "Download file info" > Options (`src/app.rs:7461`) w f
  Preferences > Downloads (`src/app.rs:8519`).

---

## 4. Split: 3lach FlowGet ma kay-copy-ch aria2

| | aria2 | FlowGet |
|---|---|---|
| L-plan | `-s 5` connections, `-k 20M` min split (range < 2×20M ma kay-tqessemch) | `plan_ranges`: (total / 2 MiB).clamp(connections, connections×4).min(64) |
| L-3adad dyal parts | ≤ connections (`-x` kay-limiti par-host) | ≤ 64 part, walakin ≤ 4× connections |
| Part sghira | 20 MiB (min) | 2 MiB |
| L-fa'ida | Moins dyal overhead, connections l-kbar | Parts sghar = resume a7san + l-map dyal UI kay-t3emmer b tafsil |

L-part dyal 2 MiB kat3ni: file dyal 100 MB → 50 part, walakin capped 3la 4×
connections (32 b l-default 8) → parts dyal ~3 MB. Hadi ma kay-hemmch l-aria2
7it howa terminal-oriented: l-user ma kaychofch l-progress map.

**Ma bghinach n-copy structure dyal aria2** 7it l-goal mokhtalef: aria2
kay-optimisi throughput f l-terminal, FlowGet kay-optimisi resume + visibility
f l-UI. L-plan li 3ndna kayn f `plan_ranges` (`src/engine.rs:693`) w kayn
test `segments_cover_the_whole_file`.

---

## 5. Li mazal (l-roadmap: chno nakhdo mn aria2 men be3d)

Hado ma-dirnach f had l-khdma, walakin homa l-9adimin ila bghina n-sb9o aria2
f koulchi:

1. **Mirror failover b parallelism** (aria2 `-s` 3la 3iddat mirroirs):
   daba l-mirroirs kay-tjerreb wa7ed mn be3d l-akher (`address_list`,
   `src/engine.rs:1030`). Na9s: ta 3la 9ad ma kay-tqassem l-parts 3la
   mirroirs mokhtalifin ba9i ma kaynch. Na9s l-code f `run_segmented`:
   koul worker y3ref mn-in mirror yakhod l-range dyalo.
2. **Per-host connection cap** (aria2 `--max-connection-per-server`): FlowGet
   `MAX_CONNECTIONS = 16` global. Ila l-mirrors men nafs l-host, kay-welli
   16 connection 3la server wa7ed.
3. **`--netrc`**: login automatique mn `~/.netrc` ila `Download.auth` khawi.
   Hadi 7aja sghira f l-code (parse dyal 6 stour), fa'ida kbira l-servers
   dyal l-entreprise.
4. **`--save-session` / `--input-file`**: export/import dyal l-lista f format
   text. FlowGet 3ndo state JSON dyalou (`state.json`), walakin ma kaynch
   tari9a y-exporti l-lista b format li kay-fhemha chi 7aja okhra (wla aria2
   b rasou).
5. **`--stream-piece-selector=first`**: file li kay-t7tajj l-loula (streaming)
   kay-jib l-part l-loula 9bel koulchi. FlowGet kay-bda koul l-parts b
   nafs l-wa9t — streaming mn FlowGet ba3d ma tsala ghir.

---

## 6. Chno ma-khdinach mn aria2 (w 3lach)

- **197 option**: FlowGet 3ndo UI. Koul option li kat-khass tzid f l-code,
  khass tzid f l-UI wla f l-default. L-fikra dyal aria2 (l-options) mashi
  l-fikra dyal FlowGet (l-defaults l-mzyanin).
- **BitTorrent / Metalink**: kharij men scope; FlowGet kay7ett links dyal
  torrent l-client khareji (`torrent::open_externally`).
- **`--enable-rpc` b JSON-RPC**: FlowGet 3ndo HTTP API + WebSocket
  (`src/api.rs`, `src/ws.rs`) — l-format mokhtalef, walakin l-fikra (control
  mn bra) mawjouda.
- **Split statique 5**: 3lach la — chouf §4.

---

## 7. L-message l-akhir

Ari2 howa l-reference: 15 3am dyal l-optimisation f download engine, w koul
chi 3ndo sabab. FlowGet ma kay-xebhch l-aria2 f l-3adad dyal l-features —
kay-xebh f l-jouda dyal l-defaults: l-user ma kay-Khass y3ref `--checksum`,
`--remote-time` wla `Digest`. Kay-t3awed y-dir download, w l-cheksum
kay-hemmou.

L-far9 l-kbir: **l-hash li kayn dima, bla ma t9ra l-file tani**, w **l-header
`Digest` li ta wa7ed ma kay-verifi-h** — jouj 7ajat li aria2 ma kaydirhomch
f had l-version, w homa mabniyin f FlowGet daba.
