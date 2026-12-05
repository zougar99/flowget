# FlowGet × Prism — l-afkar l-mzyanin mn `prism-download-manager`

> **Kifash nqra had l-waraqa:** hada **plan 3amali** (machi review). Kol fikra fih mktouba b had chkel:
> **mnin kayna f Prism** (file:line) → **3lach kayna** → **kifash tdkhol f FlowGet** (file:line) → **l-kode**.
> L-kode li kayn daba mktoub f `src/design.rs` (module jdid) w mrabet f `src/app.rs`. L-baqi mktoub
> hna bach t-copy-paste mn be3d — kol patch 9rib 3la 20–80 satr.
>
> **L-masdar:** `github.com/FortoGraphy/prism-download-manager` (MIT, Rust + Tauri 2 + React, ~17k satr
> UI + ~2.5k CSS). **Ma t-copyiwch kode:** l-licence MIT kat-smah b charT l-attribution. Had l-waraqa
> kat-khod **l-afkar** w kat3awdhom b l-egui dyalna.
>
> **Chno t7at daba (déjà fait):** `src/design.rs` (tokens dyal l-haraka + spectrum + painters) w 3
> rbta f l-app: shimmer dyal l-progress, map dyal l-connections b spectrum, burst dyal l-completion.
> Chno baqi: kolchi li m-3llem b ⏳ f l-lista ta7t.

---

## 0. L-khlasa: 10 afkar li khass y-wsslo l FlowGet

| # | L-fikra | Mn Prism | Ch7al dyal l-khidma | L-impact |
|---|---|---|---|---|
| 1 | **Spectrum dyal l-connections** (kol connection = loun) | `Visuals.tsx` FileMap | ✅ mktoub | 👁️ l-7arf l-bas `IDM` |
| 2 | **Shimmer + pulse + speed graph m9addin** (haraka, machi ra9s) | `base.css` keyframes + `SpeedChart` | ✅ mktoub | 👁️ l-app katb9a 7ayya |
| 3 | **Density + reduce motion + accent** f Preferences | `SettingsSheet.tsx` | ✅ mktoub | 🎛️ l-user kaykhtar |
| 4 | **Sounds** (11 l-completion + failed + queue) | `sound.rs` (Rust!) | ⏳ 4h | 🔊 l-7ass l-yam |
| 5 | **Mini window** (always-on-top, 360×220) | `MiniWindow.tsx` | ✅ mktoub | 🪟 l-khedma bla ma t7al |
| 6 | **Hover actions + click-select** f l-lista | `DownloadTable.tsx` | ✅ mktoub | 🖱️ s3a dyal l-yedd |
| 7 | **FileMap b width** = byte range, machi blocks | `Visuals.tsx` | ✅ mktoub | 📊 l-'engineering' look |
| 8 | **Post-action** (shutdown/sleep w countdown) | `PostActionBanner.tsx` | ✅ mktoub | 🛌 l-yam l-khdam |
| 9 | **Tray menu 7aqiqi** (6 entrées) | `tray.rs` | ✅ mktoub | 🧲 l-7ayt |
| 10 | **Onboarding 4 khatwat + empty state** | `Onboarding.tsx` | ✅ mktoub | 🎓 l-user jdid |

**L-marhala B–E dyal §7 t-kemmlet** f had l-branch (chouf §12). Li baqi: l-aṣwāt (4),
l-afkar dyal l-engine (5.1/5.2), w l-widgets l-sghar dyal §4.

W 7aja mn l-**engine** (machi UI) 3ndha l-a9wa impact 3la l-perspectif dyal IDM — chouf qism 7:
**dynamic segmentation** (connection kat-3awd tqsem l-akbar piece f n-noss) + **per-host connection cap**.

---

## 1. ✅ Li t7at daba: `src/design.rs`

### 1.1 Chno houwa

Module jdid (~480 satr, 99 % painters) kay-jm3 l-nombres li kayn f `tokens.css` dyal Prism w
kay-hdiha l egui:

| Qism | Chno fih | Mn Prism |
|---|---|---|
| `DUR_INSTANT…DUR_SLOWER` | 80/140/200/320/480 ms + `SHIMMER` 1.8 s + `PULSE` 2.4 s | `tokens.css` §motion |
| `Ease` | Standard / Out / Spring (overshoot) / InOut | `--ease-*` |
| `ease()`, `looped()`, `animated()` | l-value dyal l-haraka f wa9t `t` (bla state) | `MotionConfig` dyal React |
| `SPECTRUM_DARK`, `spectrum()` | 8 lwan dyal l-connections (loop mn be3d 8) | `--spectrum-1…8` |
| `paint_sparkline()`, `nice_max()` | graph dyal l-speed b Catmull-Rom (6 points / span) | `SpeedChart`, `smoothPath` |
| `paint_glass_rim()` | l-rim dyal l-glass (hairline + key light) | `.glass::before` |
| `paint_burst()` | halo dyal 8 arcs kaytnffes (completion) | `.burst` |
| `shimmer_rect()`, `pulse_amount()` | l-shimmer m9add + l-pulse | `prism-shimmer`, `prism-pulse` |
| `segment_block()`, `head_height()`, `ROW_*` | l-9yass dyal l-lista | `tokens.css` §layout |

### 1.2 Kifash t7at f l-app

**A. `paint_progress`** (`src/app.rs:10702`) — l-band l-sghir li kay-douz 3la l-progress bar daba kayakhod
l-`shimmer_rect` (1.8 s, eased, kayb9a da5el l-part l-m3ammra ghir). W l-bar dyal download li mazal ma
wsslat 7ta byte kat-tnffes b `pulse_amount()` (2.4 s).

**B. `paint_segment_map`** (`src/app.rs:10755`) — **hadi l-fikra l-kbira dyal Prism, w daba katkhdem f FlowGet:**
- kol piece ma b9atch same width: **l-width = 7essatha mn l-file** (`segment.len / total`), b 7ad adna 2 px.
- kol piece 3ndha **loun mn l-spectrum** (`design::spectrum(index, dark)`), machi ACCENT/VERDE wa7ed.
- piece li k-emmlat kat-bqa b loun dyalha walakin kay-khmd (`mix(colour, track, 0.55)`) — "done is not news".
- 3la l-piece li kat-kteb daba kayn **write head**: khatt 1 px abyad fa9 l-height dyal l-fill.

**C. `draw_complete_dialog`** (`src/app.rs:6538`) — `design::paint_burst` 9bel l-file tile: 8 arcs dyal
l-spectrum kaydorou b `time * 0.35` w kaytnffso b 2.4 s. W `update()` kay-tleb repaint melli l-dialog
7ell (`self.complete_dialog.is_some()`), bach l-haraka tkoun kemmla.

**D. `draw_speed_card`** (`src/app.rs:10889`) — l-graph dyal l-'network speed' kay-khdem daba
`design::paint_sparkline`: Catmull-Rom kay-douz 3la l-samples w l-'area' kat-trsem b `Mesh` (triangle
3la kol span) — **mochkil 7aqiqi li t-sel7**: l-kode l-9dim kay-rsem l-area b `Shape::convex_polygon`,
w had chi **ghalat 3la graph kay-tla3 w kay-hbet** (l-'valleys' kay-trsmo 3la 7sab l-hull, machi 3la 7sab
l-curve). Daba l-area kat-tab3 l-khatt b d7e9.

### 1.3 Chno t7at b dbt (l-lista dyal l-fichiers)

| L-fichier | Chno tzad / t-bddel |
|---|---|
| `src/design.rs` | **jdid** (487 satr): tokens dyal l-motion, easings, spectrum, `paint_sparkline` (b `Mesh`), `paint_glass_rim`, `paint_burst`, `shimmer_rect`, `pulse_amount`, + 7 tests |
| `src/lib.rs` | `pub mod design;` |
| `src/app.rs` | `use crate::design;` · `paint_progress` kayakhod `design::shimmer_rect` + `design::pulse_amount` · `paint_segment_map` m-3awd m-ktoub (widths = byte share, spectrum, write head) · `draw_complete_dialog` zid l-burst · `draw_speed_card` kayakhod `design::paint_sparkline` (w t7iyed l-`convex_polygon` l-ghalat + `fill_alpha`) · `update()` kay-tleb repaint melli l-complete dialog 7ell |
| `docs/PRISM-IDEAS.md` | **jdid**, had l-waraqa |

**Ma tqassach**: l-Rust toolchain ma kaynch hna, so `cargo build`/`cargo test` **ma-t-darouch**.
L-API dyal egui 0.31 t-verifiyat **mn l-source dyalha** (`crates/egui/src/lib.rs`: `Mesh` m-exporté;
`Mesh::colored_vertex` / `add_triangle` / `Shape::mesh` kaynin; `Painter::rect_stroke` + `StrokeKind::Inside`;
`Shape::line` kayakhod `impl Into<PathStroke>` w `From<Stroke>` kayn). L-baqi (types, lifetimes) s7a7
b l-3in w b script dyal l-balance dyal l-accolades.

### 1.4 Chno khassek t7e99 (verification)

Ma kaynch Rust toolchain f had l-environnement, so **`cargo build` / `cargo test` ma-darouch**. Chno
khass t-dir 3la l-PC dyalek (l-awwal amr):

```powershell
cargo test          # design.rs fih 7 tests jdad
cargo build --release
```

L-7ajat li khass tchouf b 3inik f l-app:
1. 7ell download b 8 connections → l-map dyal l-connections y-koun **m-lewwen b 8 lwan** (machi violet wa7ed).
2. Wa9t l-download kaykhdem → l-shimmer kay-douz b **easing** (kay-bda bati, kay-sra3 f n-noss, kay-bqa bati).
3. Download mazal ma bda (0 byte) → l-bar kat-tnffes khfif.
4. Wa9t file kay-kmml → dialog dyal "Download complete" fih **halo kaydor w kaytnffes** 7d l-icon.
5. Dashboard → l-graph dyal l-speed **m3awwj b n3oma** (machi khatt m-ksser), w l-'area' kat-tab3 l-curve
   7ta f l-habta (9bel: l-'valleys' kanou 3la l-hull).
6. `cargo test design::` → 7/7.

⚠️ **Ila ban chi mochkil f `draw_speed_card`**: l-paramètre l-5 dyal `design::paint_sparkline` howa
`max` (l-'y scale'), machi l-loun. L-ordre: `(painter, rect, &samples, max, color, line_width)`.

---

## 2. L-design system dyal Prism — chno kayn fih (référence)

Hadi l-'inventaire' kamla, bach mnin bghit tzid 7aja t3ref mnin jat. Kolchi mktoub f
`app/src/design/tokens.css` (w `docs/design-system.md` kay-chra7 3lach).

### 2.1 L-m9yassat (layout)

| Token | Qiymat | Fin kaykhdem |
|---|---|---|
| `--titlebar-h` | 40 px | l-title bar (custom, bla OS chrome) |
| `--toolbar-h` | 52 px | toolbar |
| `--sidebar-w` / collapsed | 236 / 60 px | sidebar |
| `--statusbar-h` | 30 px | status bar (glass, kay-douz 3la l-lista) |
| `--control-h` | 30 px (`sm` 26, `lg` 36) | boutons |
| `--row-h` | 44 px (`compact` 30) | l-seter dyal l-lista |
| `--space-*` | 4 px grid (1…12 = 4…48) | kolchi |
| `--radius-*` | 4 / 6 / 8 / 12 / 16 / 22 / full | cards, rows, modals |

FlowGet daba: toolbar 56, row 58, status 28, sidebar 216 — **9rib mn Prism**, ma kaynch d3ff.
L-far9 l-wa7ed: **density** (Prism 3ndha 2 modes, FlowGet wa7ed).

### 2.2 L-haraka (motion) — hada l-'sir' dyal l-'feel'

| Token | Qiymat | Fin |
|---|---|---|
| `--dur-instant` | 80 ms | press |
| `--dur-fast` | 140 ms | hover, focus |
| `--dur-base` | 200 ms | menu, tooltip, state |
| `--dur-slow` | 320 ms | dialog, row-in |
| `--dur-slower` | 480 ms | completion celebration |
| `--dur-progress` | 250 ms | l-fill dyal l-bar |
| `--dur-shimmer` | 1.8 s loop | l-band dyal l-progress |
| `--dur-pulse` | 2.4 s loop | nafas dyal l-dot |
| `--ease-standard` | cubic-bezier(0.2, 0, 0, 1) | kolchi |
| `--ease-out` | cubic-bezier(0.16, 1, 0.3, 1) | entrées |
| `--ease-spring` | cubic-bezier(0.34, 1.36, 0.64, 1) | burst, toast |

**3lach kayn mzyan f Prism:** egui 3ndo `ctx.animate_value_with_time` (l-`Visuals` dyal React l-fo9),
walakin l-'3a9liya' hiya li m-himma: **wa7ed l-jadwal, 8 valeurs, machi "kol wa7ed ykhtar l-duration dyalou"**.
FlowGet 3ndo 5 `animate_value_with_time` ghir f l-dashboard (app.rs:4615-4635) w baqi dyal l-haraka
`sin(time)` mkhttat f l-blassa (`app.rs:10710`, `10730`). Daba t-w7edou f `design.rs`.

### 2.3 L-lwan

- **6 accents** × dark/light, kol wa7ed 3ndo `--accent` (text) + `--accent-rgb` (tints) + `--accent-solid`
  (fills) + `--accent-contrast` (text 3la solid) + `--accent-glow`. L-accent kay-bddel 7ta l-'ambient
  light' dyal l-window. **Status colors ma kay-tbddlouch m3a l-accent** (l-'red' dima red).
- **8 spectrum colors** ghir l-connections (chouf §1.2). Exception: l-logo w l-burst.
- **File-type tints**: video violet, audio rose, image teal, archive amber, document blue.
- **Contrast m9yyes** (WCAG 2.2) f `docs/design-system.md` §1.5 — jadwal kamel dyal l-contrast 3la
  koll surface (base/raised/glass/glass@ambient). Had chi **ma kaynch f FlowGet**: l-lwan mktoubin
  hardcoded f `app.rs:392-397` bla ma 7ta wa7ed y-verifi l-contrast 3la l-dark w l-light.

### 2.4 L-'materials' (glass)

5 tabaqat: backdrop blur + saturate(170 %), tint, sheen, rim 1 px b mask, inset highlight + shadow.
`.no-blur` fallback w `prefers-reduced-transparency`. **egui ma 3ndouch backdrop blur** (khass
`egui_wgpu` custom shader wla l-'Mica' dyal Windows) — so l-fikra li t-khdem hiya **l-rim dyal
`paint_glass_rim()`** + tint + shadow. Hadchi li kayn f `design.rs` w li khass y-t7et f l-cards
(`draw_stat_card` f app.rs:10838, `draw_speed_card` f app.rs:10889).

---

## 3. L-afkar dyal l-UI, wa7d b wa7d

Kol fikra: **mnin** → **3lach** → **kifash f FlowGet** → **l-kode**.

### Fikra 1 ✅ — Spectrum dyal l-connections (t7at)

Chouf §1.2-B. Ma b9ach chi 7aja.

---

### Fikra 2 ✅ — Shimmer/pulse m9addin (t7at)

Chouf §1.2-A w §1.2-D. **Kolchi m-rabet.** Baqi 3ndek ghir: l-'y-labels' dyal l-graph (Prism kat-ktb
25/50/75/100 % 3la l-y axis, chouf `SpeedChart` f `Visuals.tsx`) — `design::graph_y()` mktoub liha,
ghir khass l-loop dyal `painter.text` f `draw_speed_card`.

---

### Fikra 3 ⏳ — Density + Reduce motion + Accent (l-akhbar l-kbira dyal l-UI)

**Mnin:** `SettingsSheet.tsx:836-900` (`Materials & motion`, `Row density`, `Ui scale`, `Compact view`),
`tokens.css` `[data-density="compact"]`.

**3lach:** l-user li 3ndo 300 download kaybghi 45 % ster ktar; l-user li 3ndo laptop sghir kaybghi
l-3aks. W `reduce motion` machi "feature" — hiya **accessibility** (epilepsy, motion sickness).

**Kifash f FlowGet:**
1. `Prefs` (model.rs:673): zid `density: Density` (`Comfortable`/`Compact`) w `reduce_motion: bool` w
   `ui_scale: u16` (100/110/125). `#[serde(default)]` 3la `Prefs` kayn daba → l-state l-9dim kay-loadi bla mochkil.
2. `draw_download_row` (app.rs:11295): `let height = 58.0` → `let height = match prefs.density { Comfortable => 58.0, Compact => 40.0 };`
   w f compact: l-sub-line (domain/description) t-khtafi, l-font 13.5 → 12.5, l-icon 30 → 22.
3. `design::ROW_HEIGHT` kay-wlli `prefs.row_height()`.
4. `reduce_motion`: f `design::looped`/`paint_burst`/shimmer: `if REDUCE_MOTION.load() { return 0.0/early }`.
   ʿEqel: **l-ma3loma ma kat-tkhebba`ch** — l-progress bar kat-tb9a kat-tbddel, ghir l-'decor' kay-wqef
   (`base.css` kaydir nafs chi: `animation-duration: 1ms`, machi `display:none`).
5. Accent: `ACCENT` (app.rs:392) kay-wlli `fn accent()` li kayqra `prefs.accent`. 6 presets dyal Prism
   mktoubin f `tokens.css` §1.2, m7ouwlin l `[Color32; 6]`. **Ma t-bddelch** `GREEN/AMBER/RED` (status).

**L-kode dyal l-part l-s3iba (compact row):**

```rust
// model.rs
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

impl Density {
    pub fn row_height(self) -> f32 {
        match self {
            Density::Comfortable => 58.0,
            Density::Compact => 40.0,
        }
    }
}

// app.rs, f draw_download_row
let height = design::ROW_HEIGHT; // wla: prefs.density.row_height()
let compact = height <= 44.0;
let name_size = if compact { 12.0 } else { 13.5 };
let icon = if compact { 20.0 } else { 30.0 };
// l-sub-line ghir melli !compact:
if !compact {
    painter.text(... domain_of(&d.url) ...);
}
```

---

### Fikra 4 ⏳ — Sounds (11 + failed + queue)

**Mnin:** `app/public/sounds/` (13 `.wav`, 1.5 MB) w `app/src-tauri/src/sound.rs` — **Rust 7aqiqi, machi JS**,
so l-kode kayn w kay-tqra b l-3in.

**3lach:** `beep_done()` dyal FlowGet (app.rs:10322) hiya `MessageBeep(0x40)` — "ding" dyal Windows.
Prism 3ndha 11 l-'completion' + 1 failed + 1 queue, kol wa7ed `< 200 KB`, w l-user kaykhtar mn
Settings b **preview** (kay-sma3 9bel ma ykhtar). Hadi 7aja li kay-7ess biha l-user **kol download**.

**Kifash f FlowGet:** l-far9 l-kbir: FlowGet ma 3ndouch audio decoder. `rodio` = ~15 crates jdad.
L-bddil l-rkhis**:** `#[cfg(windows)] PlaySoundW` mn `winmm` (daba kay-sta3mel `winmm` dyal `MessageBeep`!):

```rust
#[cfg(target_os = "windows")]
fn play_sound(kind: Sound) {
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(data: *const u16, module: isize, flags: u32) -> i32;
    }
    const SND_MEMORY: u32 = 0x0004;
    const SND_NODEFAULT: u32 = 0x0002;
    let bytes: &[u8] = match kind {
        Sound::Complete(CompleteSound::Pop) => include_bytes!("../assets/sounds/complete-pop.wav"),
        // ...
    };
    // PlaySoundW kay-bghi UTF-16 wla path; b SND_MEMORY kay-tqra l-'RIFF' direct.
    // NB: kay-bghi l-'WAVE' f memory b-alignment; l-.wav khass y-koun PCM 16-bit mono
    // (l-files dyal Prism PCM ne, so y-khdemou bla ma t-bddelhom).
}
```

⚠️ **Licence:** l-aṣwāt dyal Prism MIT, walakin **ma t-copyihomch f l-repo** bla attribution —
zid `assets/sounds/LICENSE.Prism` wla sṭen 3la chi 7aja b `freesound.org` (CC0). Wla zid
`assets/sounds/` ghir m3a l-binaries f `package.ps1`.

L-`Prefs`: `complete_sound: CompleteSound` (enum 11 valeurs, `#[default] Classic`) w
`custom_sound: String` (path dyal .wav dyal l-user). F `draw_options_dialog` → page jdida "Sounds"
b liste + bouton "Preview" (kay-sta3mel nafs `play_sound`).

---

### Fikra 5 ⏳ — Mini window (360×220 always-on-top)

**Mnin:** `app/src/windows/MiniWindow.tsx` (140 satr) + `app/src-tauri/src/windows.rs:62` (`"mini" => s(360.0, 220.0, true, false, "Prism Mini")`),
`tray.rs` "Mini window" item.

**3lach:** l-user kay-khdem f Excel/Word w kaybghi ychouf l-download bla ma y-bddel window. IDM 3ndha
"drop target box" — Prism 3ndha mini window 7san.

**Kifash f FlowGet:** eframe kay-san3 **viewport jdid** (`egui::ViewportBuilder`):

```rust
// app.rs, f FlowGetApp
fn toggle_mini(&mut self, ctx: &egui::Context) {
    if self.mini_open {
        ctx.send_viewport_cmd_to(egui::ViewportId::from_hash_of("flowget-mini"),
            egui::ViewportCommand::Close);
        self.mini_open = false;
        return;
    }
    self.mini_open = true;
    let builder = egui::ViewportBuilder::default()
        .with_title("FlowGet Mini")
        .with_inner_size([360.0, 220.0])
        .with_min_inner_size([360.0, 120.0])
        .with_always_on_top()
        .with_decorations(false)
        .with_resizable(false)
        .with_window_level(egui::WindowLevel::AlwaysOnTop);
    ctx.show_viewport_deferred(
        egui::ViewportId::from_hash_of("flowget-mini"),
        builder,
        move |ctx, _class| {
            // hna: nafs self, walakin ghir l-downloads l-7ayyin
            self.draw_mini(ctx);
            if ctx.input(|i| i.viewport().close_requested()) {
                // l-user sedd l-mini: ghir n-3lemha msdouda
            }
        },
    );
}

fn draw_mini(&mut self, ctx: &egui::Context) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(card_fill(self.prefs.theme)).inner_margin(Margin::same(10)))
        .show(ctx, |ui| {
            let active: Vec<&Row> = self.rows.iter()
                .filter(|r| r.d.status == Status::Downloading || r.d.status == Status::Queued)
                .collect();
            let total: f64 = active.iter().map(|r| r.d.speed).sum();
            ui.horizontal(|ui| {
                ui.label(RichText::new("↓").size(11.0).color(ACCENT));
                ui.label(RichText::new(format_speed(total)).size(13.0).strong());
                ui.label(RichText::new(format!("· {} in progress", active.len())).size(10.5).color(muted_color()));
            });
            ui.add_space(4.0);
            for row in active.iter().take(6) {
                // nafs paint_progress, walakin 4 px
                ui.label(RichText::new(ellipsize(&row.d.filename, 30)).size(10.5));
                let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                paint_progress(ui.painter(), bar, row.d.fraction(), row.d.status, 4.0,
                    self.prefs.theme, ui.input(|i| i.time) as f32);
            }
        });
}
```

⚠️ **Mochkil m3rouf:** egui `show_viewport_deferred` kay-khelli `self` m-9assem (`&mut self` f callback +
f l-main). L-7al l-m7km: l-mini **ma y-b9ach** kay-qra `self` — bla, kay-qra `Arc<Mutex<MiniState>>`
li kay-t3emmer mn l-main loop (status, filename, fraction dyal 6 rows). Had chi ~60 satr. Melli y-koun
`--minimized`, l-main window kat-khtafi w l-mini kat-bqa (`ViewportCommand::Visible(false)`).

Zid f `tray` item "Mini window" (nafs l-logique dyal Prism `app/src-tauri/src/tray.rs:180`).

---

### Fikra 6 ⏳ — Hover actions + click-select f l-lista

**Mnin:** `DownloadTable.tsx:150-240` — **drag-select** (kay-tsellectioni b l-'drag' dyal l-mouse), 
`clickSelect` (Ctrl/Shift), **checkbox f kol row** li kat-khtafi 7ta l-hover, **select-all** f header,
w `Home/End/PageUp/PageDown` + `Ctrl+C` (copy links).

**3lach:** FlowGet daba `selected: Option<u64>` (`app.rs:917`) — **wa7ed ghir**. Had chi kay-mne3:
- pause/remove dyal 10 files b klik wa7ed;
- copy dyal 10 links;
- drag-select.
Hada **l-far9 l-akbar** f l-'productivity' bin FlowGet w Prism/IDM.

**Kifash f FlowGet:** 
1. `selected: Option<u64>` → `selection: Vec<u64>` + `anchor: Option<u64>`.
2. `draw_download_row` kay-zid `ctrl`, `shift` mn `response.interact_pointer_pos()` w
   `ui.input(|i| i.modifiers)`.
3. `select_all` f header (checkbox) + `Ctrl+A` + `Delete` 3la l-selection.
4. `toolbar` kay-khdem 3la `selection` kamla (l-kode dyal `toggle_row`/`confirm_remove` kayn daba
   ghir wa7ed — khass loop).
5. L-paint dyal l-selected: `for id in &self.selection { ... }`.

**L-kode l-m9ad (selection logic):**

```rust
/// The new selection after a click on `id`, the way a file list behaves:
/// plain click selects one, Ctrl toggles, Shift takes the range from the anchor.
fn select_click(
    visible: &[usize],
    rows: &[Row],
    current: &[u64],
    anchor: Option<u64>,
    id: u64,
    ctrl: bool,
    shift: bool,
) -> (Vec<u64>, Option<u64>) {
    let position = |target: u64| visible.iter().position(|index| rows[*index].d.id == target);
    if shift {
        if let (Some(start), Some(end)) = (anchor.and_then(position), position(id)) {
            let (low, high) = if start <= end { (start, end) } else { (end, start) };
            let range: Vec<u64> = visible[low..=high].iter().map(|i| rows[*i].d.id).collect();
            return (range, anchor);
        }
    }
    if ctrl {
        let mut next = current.to_vec();
        if let Some(at) = next.iter().position(|x| *x == id) {
            next.remove(at);
        } else {
            next.push(id);
        }
        return (next, Some(id));
    }
    (vec![id], Some(id))
}
```

Had l-fonction **pure** → t-testiha b `cargo test` bla UI (nafs `mod tests` dyal app.rs, 115 test kaynin).
Zid `drag-select`: `response.drag_started()` + `drag_delta()` + `smooth_scroll` — 40 satr.

---

### Fikra 7 ✅ — FileMap b width = byte range (t7at)

Chouf §1.2-B: `widths.push((usable * share).max(2.0))`. NB: f Prism l-width kay-t7seb mn
`(s.end - s.start) / size`, w lna mn `segment.len / total` — nafs l-7aja b smiyat mokhtalfa.

Baqi 3ndek: **lane dyal kol connection** (`ConnectionLanes` f `Visuals.tsx:150`) — lista dyal N
connection b: `01 ███████░░░ 0–12.5 MB 3.2 MB/s`. Kayn f TransferWindow dyal FlowGet (`app.rs:5998`) ghir
table. Bddelha b lanes (chouf §5 f l-'code appendix').

---

### Fikra 8 ⏳ — Post-action: shutdown / sleep / hibernate + countdown

**Mnin:** `app/src/views/PostActionBanner.tsx` (60 satr) + `postAction` f l-queues dyal Prism.

**3lach:** FlowGet kat-kmmel 40 GB f l-lil w l-PC kay-bqa 7al 7ta l-sba7. Prism kat-3ti: `Exit`,
`Sleep`, `Hibernate`, `Shutdown`, `Lock`, `Sound`, `Command` — m3a **banner 3ndo countdown 15 s**
(bach l-user yl9a wa9t y-cancel ila kan ghadi y-khdem).

**Kifash f FlowGet:** 
1. `Prefs`: `post_action: PostAction` (`None`/`Exit`/`Sleep`/`Shutdown`/`Lock`/`Command(String)`),
   `post_action_delay_secs: u32` (`default 60`), `post_action_when: PostWhen` (`AllFinished`/`QueueEmpty`).
2. F `poll_tasks` (app.rs:2513), melli `active_count() == 0 && queued == 0 && post_pending.is_none()`:
   `self.post_pending = Some(Instant::now() + delay)`.
3. `draw_post_banner(ctx)` — `TopBottomPanel::top` 52 px, `ACCENT.gamma_multiply(0.16)`, countdown
   b `design::animated`, bouton "Cancel" kay-zero l-`post_pending`.
4. Melli l-wa9t y-wssel: `#[cfg(windows)]` `SetSuspendState(false, false, false)` (sleep), 
   `ExitWindowsEx(EWX_SHUTDOWN | EWX_FORCEIFHUNG, 0)` (shutdown), `LockWorkStation()` (lock).
   `Exit` = `ctx.send_viewport_cmd(ViewportCommand::Close)`.

**L-kode (banner):**

```rust
fn draw_post_banner(&mut self, ctx: &egui::Context) {
    let Some(deadline) = self.post_pending else { return; };
    let left = deadline.saturating_duration_since(Instant::now()).as_secs_f32();
    let shown = design::animated(ctx, "post-countdown", left, design::DUR_BASE);
    egui::TopBottomPanel::top("post_action")
        .frame(egui::Frame::NONE.fill(ACCENT.gamma_multiply(0.16)).inner_margin(Margin::symmetric(14, 8)))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.prefs.post_action.label(shown.ceil() as u32)).size(12.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Cancel").clicked() { self.post_pending = None; }
                });
            });
        });
}
```

---

### Fikra 9 ⏳ — Tray menu 7aqiqi

**Mnin:** `app/src-tauri/src/tray.rs` — 8 entrées: `Open Prism`, `Add URL…`, `Pause all`, `Resume all`,
`Speed limiter` (checkmark), `Mini window`, `Drop zone`, `Hide tray icon`, `Quit`.

**3lach:** FlowGet 3ndha **Show + Quit** ghir (`app.rs:1433-1447`). Kifash t-sedd l-PC w l-app f tray
bla ma t7al l-window? Ma kaynch.

**Kifash f FlowGet:** `init_tray` (app.rs:1433) → zid entrées, w `handle_tray_events` (app.rs:1471) →
zid `match`:

```rust
let pause = MenuItem::with_id("flowget-pause-all", "Pause all", true, None);
let resume = MenuItem::with_id("flowget-resume-all", "Resume all", true, None);
// Speed limiter: CheckMenuItem, kay-tbddel m3a prefs
let limiter = CheckMenuItem::with_id("flowget-limiter", "Speed limiter", true,
    self.prefs.speed_limit_total_kbps > 0, None);
let add = MenuItem::with_id("flowget-add", "Add URL…", true, None);
let mini = MenuItem::with_id("flowget-mini", "Mini window", true, None);
// ... append f l-ordre dyal Prism

// handle_tray_events:
} else if self.tray_pause_id.as_ref() == Some(&id) {
    self.pause_all();
} else if self.tray_resume_id.as_ref() == Some(&id) {
    self.resume_all();
} else if self.tray_limiter_id.as_ref() == Some(&id) {
    self.prefs.speed_limit_total_kbps = if self.prefs.speed_limit_total_kbps == 0 { 1024 } else { 0 };
    self.dirty = true;
} else if self.tray_add_id.as_ref() == Some(&id) {
    self.bring_to_front(ctx);
    self.show_add = true;
} else if self.tray_mini_id.as_ref() == Some(&id) {
    self.toggle_mini(ctx);
}
```

**Fikra sghira mn nafs l-blassa:** `app/src-tauri/src/tray.rs:73` dyal Prism 3ndha **tray icon kay-tbddel** (idle ↔
downloading). FlowGet 3ndha `create_tray_icon()` (app.rs:1440) — zid `logo_rgba` m3a n-qta (wla
overlay sghir) wa9t l-download. `TrayIcon::set_icon` kayn f `tray-icon 0.12`.

Zid 3la hada (mn `app/src-tauri/src/tray.rs:120`): **tooltip** dyal tray daba 3nd FlowGet = `"FlowGet Download Manager"`
(static). Prism kay-bddel: `"Prism · 3.4 MB/s · 2 downloading"`. Chof `update_tray_tooltip` (app.rs:1610)
— kayn déjà, ghir khass y-koun m-connecté m3a l-icon.

---

### Fikra 10 ⏳ — Onboarding 4 khatwat + empty state m-lewwen

**Mnin:** `Onboarding.tsx` (189 satr, 4 steps: Welcome → Browser → Preferences → Done), 
`EmptyState.tsx` (66 satr: kol view 3ndha r-sala dyalha + CTA).

**3lach:** FlowGet daba: melli t7al l-marra l-owla, l-lista khawya w l-user ma kay-3refch wach l-extension
connectée, fin kay-tsjjl l-download, wla kifash y-zid link. `draw_empty_state` (app.rs:11961) kat-goul
"nothing_downloading" + bouton wa7ed.

**Kifash f FlowGet:** 
1. `Prefs`: `onboarding_done: bool` (`default false`).
2. `draw_onboarding(ctx)` — `egui::Window` 720×520 b 4 safahat (`self.onboard_step: u8`):
   - **Welcome**: logo 84 px + gradient text (l-kode ta7t) + "One beam. Many rays." b darija.
   - **Browser**: nafs `draw_browser_dialog` mokhtasar (bouton "Install the extension" +
     "Check connection" b status dot live: `extension_connected()` — kayn f app.rs).
   - **Preferences**: folder + theme + language (3 widgets).
   - **Done**: bouton "Start using FlowGet".
3. `draw_empty_state` — zid 7ala: ila `search` mkhtalfa 3la view → "No matches for 'x'" + bouton
   "Clear search" (nafs `EmptyState.tsx`).

**Gradient text (Prism `.prism-text`) f egui:** egui ma 3ndouch clipping dyal text b gradient, walakin
3ndek `LayoutJob` b `TextFormat` mokhtalef 3la kol glyph — wla l-7al l-m7km: `painter.text` b loun
y-bda violet w y-salé rose 3la **kol 7arf** (`for (i, ch) in "Many rays.".chars().enumerate() {
let t = i / len; let colour = design::mix(violet, rose, t); ...}`). Kayn 9rib f `demo`, w kay-khdem mzyan
b font kbir (24 px).

---

## 4. L-afkar dyal l-'widgets' (sghar, walakin kay-bddlo l-'feel')

| # | Chno | Mnin f Prism | F FlowGet | Ch7al |
|---|---|---|---|---|
| 11 | **Toast stack** b action (Undo, Open) | `ToastHost.tsx` | `link_prompt` (app.rs:6193) + `set_note` (app.rs:1490) | 3h |
| 12 | **Tooltip m-wa7ed** b kbd hint | `TooltipHost.tsx` | `on_hover_text` (13 blassa) — ma kaynch kbd | 2h |
| 13 | **Segmented filter b counts** | `TitleRow.tsx` (All/Active/Queued/Done/Missing) | `category_row` f sidebar | 4h |
| 14 | **Chips / badges** (status + type) | `components.css` `.badge--*` | `soft_tint` (app.rs:10627) kayn, ghir bla `.badge` | 2h |
| 15 | **Slider b gradient track** | `components.css` `.slider` | `egui::Slider` default | 1h |
| 16 | **Speed limit menu b presets** | `StatusBar.tsx` `openLimitMenu` | baqi ghir f Preferences | 1h |
| 17 | **Stepper** (grabber w scheduler) | `GrabberSheet.tsx` `.steps` | `draw_grabber_dialog` tabla 3adya | 3h |
| 18 | **Empty states 3la 7sab l-view** | `EmptyState.tsx` | 1 7ala (chouf fikra 10) | 2h |
| 19 | **Save f status bar**: free space + speed limit + proxy | `StatusBar.tsx` | status bar 3ndha note + limit ghir | 2h |
| 20 | **Zoom UI** `Ctrl +/-/0` | `App.tsx:62` `useZoomKeys` | `ctx.set_zoom_factor` — 10 satr! | 30 min |
| 21 | **Whats-new** ba3d update | `WhatsNewSheet.tsx` | `draw_update_banner` kayn, bla liste | 3h |
| 22 | **Tooltip f chart columns** (`data-tip-now`) | `TooltipHost.tsx` | `draw_speed_card` bla hover | 2h |
| 23 | **Search b Ctrl+K** + clear | `Toolbar.tsx` | `focus_search` kayn (app.rs) | 1h |

---

### 5. L-afkar dyal l-'engine' — mnin l-'perspective dyal IDM' kay-tqad

Hadi machi UI. Hadi li kay-frreq bin "manager sghir mzyan" w "IDM" (w hiya P1-5 f `REVIEW.md`).
Prism 3ndha 2 fikrat li **FlowGet ma 3ndhach**, w l-kode dyalhom mktoub f `ARCHITECTURE.md` §4.2:

### 5.1 ⏳ Dynamic segmentation (work stealing)

**Prism** (`ARCHITECTURE.md:90`): melli connection kat-salé 7ettatha, kat-akhod l-piece l-akbar li mazal
w **kat-qsemha f n-noss** — l-piece l-9dima kat-tqassar (`AtomicU64` dyal `end`), l-jdida kat-bda mn
n-noss. Natija: **kol connection kat-bqa khdama 7ta l-'akhir'**. 

**FlowGet daba** (`engine.rs:669` `plan_ranges`): tqsim **fixe** mn l-bdaya (N pieces, kol wa7ed
khasso y-ykmmel l-piece dyalou). Ila piece wa7da kat-bta (server 3ndo shaping), l-connection dyalha
b9at bttala w l-file kay-tkmmel b sra3a dyal a-bta piece.

**L-kode (~50 satr):** bddel l-plan mn `Vec<SegRange>` l `Arc<Vec<AtomicU64>>` dyal `(start, end_dyn)`:

```rust
// engine.rs — plan_ranges kay-wlli:
pub struct Plan {
    /// (start, end) — `end` m-bddel: worker kayqder y-qassar-h
    ranges: Vec<(u64, Arc<AtomicU64>)>,
    /// l-piece li mazal ma khdat: min_heap b l-7ajm
    free: Mutex<BinaryHeap<(u64, usize)>>, // (len, index)
}

impl Plan {
    /// Worker jdid kay-tleb piece: l-akbar, m-qssma f n-noss.
    pub fn steal(&self) -> Option<(usize, u64, u64)> {
        let mut free = self.free.lock().ok()?;
        let (len, index) = free.pop()?;
        let (start, end) = (self.ranges[index].0, self.ranges[index].1.load(Ordering::SeqCst));
        let remaining = end.saturating_sub(start);
        if remaining < 2 * MIN_SPLIT {  // 512 KiB, nafs Prism
            return Some((index, start, end));
        }
        let mid = start + remaining / 2;
        self.ranges[index].1.store(mid, Ordering::SeqCst); // victim kay-choufha f chunk
        free.push((end - mid, index));                      // l-noss l-2eme bqa free
        Some((index, mid, end))
    }
}
```

W f `download_segment` (engine.rs:1630): `let end = plan.ranges[index].1.load()` f kol loop (machi mrra
wa7da), w `if have >= end { break; }` — l-victim kat-wqef 3la l-7add l-jdid. **L-mochkil:** l-`.part`
file dyal kol piece — ila l-piece t-qssmat, l-`.part` dyalha kat-kteb mn l-bdaya. L-7al: l-index dyal
l-`.part` kay-bqa dyal l-piece l-owla, w l-'splits' kay-ktebo f `.flowget-part<i>-<k>` (suffix). Wla
7al akthar n-dafa: **write-in-place** (chouf 5.2).

⚠️ **Had l-khedma kat-bddel `PartMeta`** (resume) — l-state dyal `engine.rs:637` khass y-tbddel. Test:
`the_resume_of_a_split_segment_writes_the_same_file` (nafs `mod tests` dyal engine, 30+ test kaynin).

### 5.2 ⏳ Per-host connection cap (m7fouda)

**Prism** (`ARCHITECTURE.md:90`, "Server connection limits"): ila connection t-refusat (`429`, `503`,
`403` mn be3d probe najah), l-engine kat-nqes l-3adad l-connections dyal dak l-download l l-3adad
li kayn daba, w **kat-3qel had l-7add f jadwal per-host** — download jdid mn nafs l-host kay-bda
7t l-7add.

**FlowGet:** `MAX_CONNECTIONS = 16` (engine.rs:13) w l-connections dyal `Prefs` global. Ila site kay-refusi
>4, FlowGet kat-b9a kat-3awd b 16 (retry loop).

**L-kode (~40 satr):** `static HOST_LIMITS: OnceLock<Mutex<HashMap<String, usize>>>`.
F l-blassa li kayn fiha `Err` dyal connection (engine.rs ~1700):

```rust
if matches!(status, 429 | 503 | 403) {
    let host = url::Url::parse(&task.url).ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();
    let mut limits = HOST_LIMITS.get_or_init(Default::default).lock().unwrap();
    let entry = limits.entry(host).or_insert(task.connections);
    *entry = (*entry).min(active_now).max(1);
    let capped = *entry;
    drop(limits);
    rt.target_connections.store(capped, Ordering::SeqCst);
}
```

W `connections_for(url)` f `insert_download` kay-khdem `task.connections.min(host_limit)`. Test:
`a_refused_connection_lowers_the_limit_for_the_next_download`.

### 5.3 Fikrat okhra mn l-engine (nafs l-masdar)

| Fikra | Prism | FlowGet | Ch7al |
|---|---|---|---|
| **Write-in-place** (`.part` wa7ed, sparse/prealloc, `seek_write`) | `ARCHITECTURE.md` §4.2 Disk I/O | 1 `.part` / piece + merge copy | 1–2 jours (l-kbira) |
| **Checkpoint ba3d fsync** (state ma kay-goulch bytes li machi f disk) | `ARCHITECTURE.md:90` | `save_meta` ba3d l-flush (engine.rs:642) | 30 min (t7e99) |
| **Probe bla round-trip** (`GET Range: bytes=0-` = worker #0) | `ARCHITECTURE.md:92` | probe + mn be3d connection jdida | 20 min |
| **MCP + CLI** l l-AI agents | `prism-mcp` | CLI kayn (cli.rs), MCP la | 1 jour |
| **SHA-256 ba3d download** (model downloads) | `ModelWindow.tsx` | `verify_checksum` kayn, walakin l-hash dyal l-user | 2h |
| **Jam3 l-mirrors** (round-robin 3la l-ranges) | `ARCHITECTURE.md` | mirrors kay-tjarrbo wa7ed b wa7ed (engine.rs:870) | 4h |
| **Save l-'screenshot' dyal l-file** (thumbnail mp4) | `FileTile` `media.thumbnail` | `thumbs.rs` kayn ghir l-images | 3h |

---

## 5. L-afkar dyal l-'engine' — mnin l-'perspective dyal IDM' kay-tqad

Hadi machi UI. Hadi li kay-frreq bin "manager sghir mzyan" w "IDM" (w hiya P1-5 f `REVIEW.md`).
Prism 3ndha 2 fikrat li **FlowGet ma 3ndhach**, w l-kode dyalhom mktoub f `ARCHITECTURE.md` §4.2
dyalha:

### 5.1 ⏳ Dynamic segmentation (work stealing)

**Prism** (`ARCHITECTURE.md:90`): melli connection kat-salé 7ettatha, kat-akhod l-piece l-akbar li mazal
w **kat-qsemha f n-noss** — l-piece l-9dima kat-tqassar (`AtomicU64` dyal `end`), l-jdida kat-bda mn
n-noss. Natija: **kol connection kat-bqa khdama 7ta l-'akhir'**.

**FlowGet daba** (`engine.rs:669` `plan_ranges`): tqsim **fixe** mn l-bdaya (N pieces, kol wa7ed khasso
y-ykmmel l-piece dyalou). Ila piece wa7da kat-bta (server 3ndo shaping), l-connection dyalha b9at
bttala w l-file kay-tkmmel b sra3a dyal a-bta piece.

**L-kode (~50 satr):** bddel l-plan mn `Vec<SegRange>` l jadwal dyal `(start, Arc<AtomicU64>)`:

```rust
// engine.rs — l-plan l-jdid
pub struct Plan {
    /// (start, end) — `end` m-bddel: worker kayqder y-qassar-h
    ranges: Vec<(u64, Arc<AtomicU64>)>,
    /// l-pieces li mazal ma khdat: heap b l-7ajm
    free: Mutex<std::collections::BinaryHeap<(u64, usize)>>, // (len, index)
}

impl Plan {
    /// Worker jdid kay-tleb piece: l-akbar, m-qssma f n-noss.
    pub fn steal(&self) -> Option<(usize, u64, u64)> {
        let mut free = self.free.lock().ok()?;
        let (len, index) = free.pop()?;
        let start = self.ranges[index].0;
        let end = self.ranges[index].1.load(Ordering::SeqCst);
        let remaining = end.saturating_sub(start);
        if remaining < 2 * MIN_SPLIT {
            // 512 KiB, nafs Prism: piece sghira ma t-tqssemch
            return Some((index, start, end));
        }
        let mid = start + remaining / 2;
        self.ranges[index].1.store(mid, Ordering::SeqCst); // victim kay-choufha f chunk
        free.push((end - mid, index));                     // l-noss l-2eme bqa free
        Some((index, mid, end))
    }
}
```

W f `download_segment` (engine.rs:1630): khelli `end` y-t-qra **f kol loop** (machi mrra wa7da):

```rust
let mut end = plan.ranges[index].1.load(Ordering::SeqCst);
// f l-loop, 9bel ma t-kteb:
end = plan.ranges[index].1.load(Ordering::SeqCst);
if have >= end { break; }   // l-victim kat-wqef 3la l-7add l-jdid
```

**L-mochkil:** l-`.part` file dyal kol piece (`part_path`, engine.rs:633) — ila l-piece t-qssmat, l-noss
l-jdid khasso blassa dyalou. L-7al l-bsiT: l-splits kay-ktebo f `.flowget-part<i>-<k>` (suffix dyal
l-split), w `PartMeta` (engine.rs:637) kay-zid `splits: Vec<(u64, u64)>`. L-7al l-m7km (akthar khedma):
write-in-place (chouf 5.3). Test jdid: `a_split_segment_resumes_from_the_parts_on_disk`.

⚠️ Had l-khedma kat-bddel **`PartMeta`** (resume) w `cleanup_parts` — l-30+ test dyal engine khass
y-bqaw khudmar. Ma t-bdach biha 9bel ma y-wssel l-UI (l-marhala F f l-khouta).

### 5.2 ⏳ Per-host connection cap (m7fouda)

**Prism** (`ARCHITECTURE.md:90`, "Server connection limits"): ila connection t-refusat (`429`, `503`,
`403` mn be3d probe najah), l-engine kat-nqes l-3adad l-connections dyal dak l-download l l-3adad
li kayn daba, w **kat-3qel had l-7add f jadwal per-host** — download jdid mn nafs l-host kay-bda
7t l-7add.

**FlowGet:** `MAX_CONNECTIONS = 16` (engine.rs:13) w l-connections global f `Prefs`. Ila site kay-refusi
>4, FlowGet kat-b9a kat-3awd b 16 (retry loop, `MAX_RECONNECT_RETRIES`).

**L-kode (~40 satr):**

```rust
// engine.rs
static HOST_LIMITS: OnceLock<Mutex<std::collections::HashMap<String, usize>>> = OnceLock::new();

fn host_limit(url: &str) -> Option<usize> {
    let host = url.split("://").nth(1)?.split('/').next()?.split(':').next()?;
    let limits = HOST_LIMITS.get_or_init(Default::default).lock().ok()?;
    limits.get(host).copied()
}

fn lower_host_limit(url: &str, active_now: usize) {
    let Some(host) = url.split("://").nth(1).and_then(|r| r.split('/').next()) else { return; };
    let host = host.split(':').next().unwrap_or(host).to_string();
    let Ok(mut limits) = HOST_LIMITS.get_or_init(Default::default).lock() else { return; };
    let entry = limits.entry(host).or_insert(active_now);
    *entry = (*entry).min(active_now).max(1);
}
```

W f blassa dyal `Err` (status 429/503/403 f engine.rs ~1650):

```rust
if matches!(status, 429 | 503 | 403) {
    lower_host_limit(&task.url, active_now);
}
```

W `insert_download` (app.rs ~1700): `let connections = task.connections.min(host_limit(&url).unwrap_or(usize::MAX));`.
Test: `a_refused_connection_lowers_the_limit_for_the_next_download`.

### 5.3 Fikrat okhra mn l-engine (nafs l-masdar)

| Fikra | Prism | FlowGet | Ch7al |
|---|---|---|---|
| **Write-in-place** (`.part` wa7ed, sparse/prealloc, `seek_write`) | `ARCHITECTURE.md` §4.2 Disk I/O | 1 `.part` / piece + merge copy | 1–2 jours (l-kbira) |
| **Checkpoint ba3d fsync** (state ma kay-goulch bytes li machi f disk) | `ARCHITECTURE.md:90` | `save_meta` ba3d l-flush (engine.rs:642) — kayn, khass y-t7e99 | 30 min |
| **Probe bla round-trip** (`GET Range: bytes=0-` houwa worker #0) | `ARCHITECTURE.md:92` | probe + mn be3d connection jdida | 20 min |
| **MCP + CLI** l l-AI agents | `prism-mcp` | CLI kayn (cli.rs), MCP la | 1 jour |
| **SHA-256 ba3d download** (model downloads) | `ModelWindow.tsx` | `verify_checksum` kayn (hash dyal l-user) | 2h |
| **Jam3 l-mirrors** (round-robin 3la l-ranges) | `ARCHITECTURE.md` | mirrors kay-tjarrbo wa7ed b wa7ed (engine.rs:870) | 4h |
| **Thumbnail dyal l-video** (mp4) | `FileTile` `media.thumbnail` | `thumbs.rs` kayn ghir l-images | 3h |

---

## 6. L-far9 l-'sir' — 7ajat kaynin f Prism w **ma khassch** t-dkhol l FlowGet

Bach ma t-khsserch l-wa9t (nafs l-manhaj dyal `REVIEW.md` — l-'cookies' machi l-UI):

1. **Backdrop blur / glass 7aqiqi** — egui ma 3ndouch; l-7al l-mumkin `egui_wgpu` + custom shader
   (2 semaines w kay-khsser f l-old GPUs). `paint_glass_rim` (design.rs) kat-3ti 80 % mn l-'feel' b 0 risk.
2. **MCP server** — kayn ghir 3la l-wara9 f Prism (mktoub f README, machi f l-app dyal kol wa7ed).
   Ma t-bdach biha.
3. **yt-dlp / 1800+ sites** — FlowGet 3ndha HLS; l-'yt-dlp' = dependency jdida 7mila (Python). L-a9wa
   awla: **DASH** (P1-4 f REVIEW.md) — hiya l-'blocker' l-7aqiqi l YouTube.
4. **BitTorrent 7aqiqi** — Prism 3ndha lib (però l-licence dyalha MIT, walakin l-kode kbir). FlowGet
   kat-handli l magnet l client kharji (mzyan 3la 7sab l-amn). Ma t-bddelch.
5. **13 lughat** — FlowGet 3ndha 4 (En/Fr/Darija/Ar). L-awla hiya **shaping dyal l-3arabiya** (P1-7),
   machi l-3adad.

---

## 7. L-khouta f l-wa9t (l-ordre li n-nsse7 bih)

| Marhala | Chno | Ch7al | 3lach daba |
|---|---|---|---|
| **A (daba)** | ✅ design.rs + 3 rbta | **fait** | l-'wow' l-fouri b 0 dependency jdida |
| **B (semaine 1)** | Density + Reduce motion + Accent + Zoom (fikra 3 + 20) | 1–2 jours | l-'settings' li Prism 3ndha w FlowGet la |
| **C (semaine 1)** | Hover actions + selection (fikra 6) | 1 jour | l-akbar far9 f l-'productivity' |
| **D (semaine 2)** | Tray menu + Mini window (5 + 9) | 2 jours | l-app kat-b9a m3a l-user |
| **E (semaine 2)** | Sounds (4) + Post-action (8) | 1 jour | l-'yam' dyal l-user |
| **F (semaine 3)** | Dynamic segmentation + per-host cap (5.1 + 5.2) | 3–5 jours | l-'IDM level' |
| **G** | Onboarding + empty states + toasts (10 + 11) | 1 jour | l-user jdid |

**Rule wa7da:** kol chay li kay-tzad khass y-koun **b l-egui dyalna** (painters f `design.rs`), machi
dependency jdida. Had l-module hiya l-'maison' dyal kol chi jdid — mnin bghit 7aja, zidha fih b test,
mn be3d r-betha f `app.rs`.

---

## 8. Chno khass men l-masdar (l-licence)

Prism MIT (Copyright (c) 2026 Jan Sechovec and Prism contributors). Ila khdit **l-kode** (machi l-fikra):

1. Zid f `README.md` (wla `THIRD-PARTY.md`) l-nass l-mou3jz w l-licence MIT kamla.
2. Ila khdit l-aṣwāt (`assets/sounds/*.wav`) → zid `assets/sounds/LICENSE.Prism`.
3. Ila khdit l-'tokens' (l-nombres) → ma khassch attribution (l-nombres machi copyrightable), walakin
   zid l-link 3la l-masdar f `design.rs` (daba mktoub f l-header).

L-license dyal FlowGet daba **ma kaynach** (P2-4 f REVIEW.md) — had l-mochkil l-aqdam mn had l-khedma,
w kay-zid y-kber m3a kol fikra mn Prism.

---

## 9. L-appendice: l-kode dyal l-juz' li mazal

### 9.1 `src/design.rs` — ma kaynch? (na9es mn l-v1)

L-`paint_sparkline` **m-rabt f `draw_speed_card`** (chouf §1.2-D). Ma b9a 3ndek ghir l-y-labels:

```rust
// app.rs, f draw_speed_card, 9bel paint_sparkline:
let last = samples.last().copied().unwrap_or(0.0);
for tick in [0.25_f32, 0.5, 0.75, 1.0] {
    let y = design::graph_y(graph, max * tick, max);
    painter.text(
        egui::pos2(graph.left() + 3.0, y - 1.0),
        Align2::LEFT_BOTTOM,
        format_speed((max * tick) as f64),
        FontId::proportional(8.0),
        max_label,
    );
}
// W l-'dot' dyal l-akhir (Prism `chart__dot`): da2ira 3la l-point l-akhir
let dot = egui::pos2(graph.right(), design::graph_y(graph, last, max));
painter.circle_filled(dot, 2.6, ACCENT);
painter.circle_filled(dot, 5.0, ACCENT.gamma_multiply(0.25));
```

W `paint_glass_rim` f `draw_stat_card` (app.rs:10838) w `draw_speed_card` (app.rs:10889):

```rust
design::paint_glass_rim(painter, rect, 8.0, dark_mode());
```

### 9.2 L-lista dyal l-connections (lanes)

```rust
// draw_transfer_window (app.rs ~5998), 3iwed l-Grid:
for (index, segment) in segments.iter().enumerate() {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
    let painter = ui.painter();
    let colour = design::spectrum(index, dark_mode());
    painter.text(egui::pos2(row.left(), row.center().y), Align2::LEFT_CENTER,
        format!("{:02}", index + 1), FontId::monospace(10.0), muted_color());
    let track = Rect::from_min_max(
        egui::pos2(row.left() + 26.0, row.center().y - 3.0),
        egui::pos2(row.right() - 150.0, row.center().y + 3.0));
    painter.rect_filled(track, 3.0, track_fill());
    let fraction = if segment.len == 0 { 0.0 } else { (segment.done as f32 / segment.len as f32).clamp(0.0, 1.0) };
    painter.rect_filled(Rect::from_min_max(track.min,
        egui::pos2(track.left() + track.width() * fraction, track.bottom())), 3.0, colour);
    painter.text(egui::pos2(row.right() - 146.0, row.center().y), Align2::LEFT_CENTER,
        format!("{}–{}", format_bytes(segment.start), format_bytes(segment.start + segment.len)),
        FontId::monospace(9.5), muted_color());
}
```

### 9.3 Sound: l-enum w l-blassa dyal `Prefs`

```rust
// model.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CompleteSound {
    #[default] Classic, Prism, Pop, Kalimba, Snap, Cascade,
    Glide, Harp, Droplet, MusicBox, Sparkle,
}

impl CompleteSound {
    pub fn all() -> [CompleteSound; 11] { /* ... */ }
    pub fn file(self) -> &'static str {
        match self {
            CompleteSound::Classic => "assets/sounds/complete.wav",
            CompleteSound::MusicBox => "assets/sounds/complete-music-box.wav",
            // ...
        }
    }
    pub fn label(self) -> &'static str { /* ... */ }
}

// Prefs:
pub complete_sound: CompleteSound,
pub sound_custom: String, // path dyal .wav dyal l-user
```

### 9.4 Mini window: l-`Arc<Mutex<>>` l-m7km

```rust
#[derive(Clone, Default)]
struct MiniState {
    speed: f64,
    rows: Vec<MiniRow>,
}

struct MiniRow { name: String, fraction: f32, status: Status }

// f FlowGetApp::new:
let mini = Arc::new(Mutex::new(MiniState::default()));

// f sample_speed (app.rs:1587), ba3d l-loop:
if let Ok(mut state) = self.mini_state.lock() {
    state.speed = sample as f64;
    state.rows = self.rows.iter()
        .filter(|r| matches!(r.d.status, Status::Downloading | Status::Queued))
        .take(6)
        .map(|r| MiniRow { name: r.d.filename.clone(), fraction: r.d.fraction(), status: r.d.status })
        .collect();
}

// f toggle_mini: ctx.show_viewport_deferred(..., move |ctx, _| {
//     egui::CentralPanel::default().show(ctx, |ui| { /* kayqra l-Arc */ });
// });
```

---

## 10. L-khlasa (3 satr)

Prism 3ndha **design system m7km** (nombres, machi ashrat dyal dependencies) — w hadchi li kay-3ti l
'app' l-'feel' li kay-khelli l-user y-bqa. FlowGet 3ndha l-engine l-a9wa (chouf `REVIEW.md`), so
l-khedma l-mzyana hiya: **nqadso had l-m9yassat f `design.rs`** (bda, kayn), w mn be3d nzido b
trteeb: density/motion/accent → selection → mini/tray → sounds/post-action → dynamic segmentation.

L-3ada l-wa7ida: **fikra bla code = 0**. Kolchi f had l-waraqa 3ndo blassa m7dda f l-kode w test.

---

## 11. L-akher: l-moqarana m3a aria2

Had l-waraqa hiya l-jiha l-**UI** dyal l-moqarana. L-jiha l-**engine** (checksum bla flag,
`Digest` dyal RFC 3230, `--remote-time`, l-roadmap dyal l-mirroirs w `--netrc`) mktouba f
`docs/ARIA2-IDEAS.md` — 3ndha nafs l-format: file:line + chno kayn + chno mazal.


---

## 12. ✅ Li t-zad men be3d (l-marhala B → E)

Had l-qism kay-jma3 chno t7at mn §0 w §3–§4 f nafs l-branch, b l-file:line.

### 12.1 L-akhbar l-kbira (fikra 3)

| Chno | Fin | Kifach |
|---|---|---|
| **Accent** (6 presets dyal Prism) | `design.rs` §0 `ACCENTS`, `accent()`, `set_accent()`; `app.rs` `accent()`, `sync_design()` | l-painters kaml kayqraw `design::accent()` (kan `const ACCENT`), donc l-loun kaytbddel bla ma t3awd t7ell |
| **Density** (58 / 40 px) | `model.rs` `Density`, `app.rs` `row_height()` + `set_row_height()`, `draw_download_row` | compact: satr wa7ed, icon 20 px, bla map dyal l-pieces |
| **Motion** (Full/Reduced/Off) | `model.rs` `MotionPref`, `design.rs` `set_motion()`/`motion_loops()`/`motion_transitions()` | Reduced: shimmer/pulse/burst kayw9fo, l-ma3loma kat-b9a (progress kat-tbddel) |
| **Zoom** Ctrl +/−/0 | `app.rs` `zoom_step`, `ctx.set_zoom_factor` | 80 % … 200 % |
| **Page "Appearance"** | `app.rs` `PrefTab::Appearance` (7 tabs daba) | l-accent, density, motion, zoom, mini, always-on-top, post-action |

### 12.2 L-windows

| Chno | Fin | Kifach |
|---|---|---|
| **Post-action + countdown** | `power.rs`, `app.rs` `tick_post_action()`, `draw_post_banner()` | Shutdown / Sleep / Lock / Close; banner 3ndo `Cancel`; 0 s = direct |
| **Toasts** (stack dyal 3) | `app.rs` `Toast`, `draw_toasts()`, `run_toast_action()` | `egui::Area` f `Order::Foreground` (machi painter: khass click); pop in 0.2 s |
| **Mini window** 360×220 | `app.rs` `draw_mini()`, `draw_mini_body()`, `MiniSnapshot` | `show_viewport_deferred` + `Arc<Mutex<..>>` (l-closure khass `Send + Sync`) |
| **Onboarding 4 khatwat** | `app.rs` `draw_onboarding()`, `finish_onboarding()` | marra wa7da (`onboarding_done`), w t3awd mn Help |

### 12.3 L-lista (fikra 6)

- `selection: Vec<u64>` + `select_anchor` bdel `selected: Option<u64>`; `select_click()` (pure, m-testiya).
- Ctrl klik = zid/7iyyed, Shift klik = range, drag 3la l-rows = selection.
- Checkbox f kol row (katb9a melli t-hover wla melli m-khtara), `Ctrl+A`, `Ctrl+C` (links), `Esc`.
- Toolbar: Start/Pause/Remove kay-khdmo 3la **kol** l-selection; `RemoveSelected` b >1 kay7ell `draw_remove_many_dialog`.

### 12.4 L-tray (fikra 9)

`init_tray()` daba fih: Show, Add URL…, Pause all, Resume all, Speed limiter (CheckMenuItem), Mini window (CheckMenuItem), Quit.
L-icon kaytbddel (band dyal l-spectrum melli kayn download: `logo_rgba_busy`), w l-tooltip kan déjà kaytbddel.

### 12.5 Widgets (§4)

`Ctrl+K` l-search, tooltip 3ndo l-kbd (`shortcut_of`), status bar 3ndha l-free space (`free_space`),
y-labels + dot dyal l-akhir f l-speed card (`design::paint_glass_rim` 3la l-cards), empty state 3ndo "Clear the search".

### 12.6 Li baqi (b tartib l-impact)

1. **Sounds** (fikra 4) — `PlaySoundW` + `assets/sounds/` (khass l-licence, chouf §8). ~4h.
2. **Dynamic segmentation + per-host cap** (§5.1, §5.2) — hadi engine, machi UI, w hiya l-'IDM level'. 3–5 jours.
3. **L-lanes dyal l-connections** f `draw_transfer_window` (l-kode f §9.2) — 2h.
4. L-widgets l-baqyin: slider b gradient (15), speed menu f l-status bar (16), whats-new (21), chart tooltip (22).
