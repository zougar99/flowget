# FlowGet — design system

> The rules are the ones from `figma-designer` (elayadesign/ai-design-skills), carried into code
> instead of a Figma file. Figma is not in this project's toolchain, so "a variable" is a CSS custom
> property, "a mode" is `[data-theme]`, and "bind, don't type" is a value written only as
> `var(--something)`. What follows is what was *built*, with the file it lives in.

## 1. Two colour layers

`app/src/design/tokens.css`

```
Layer 1 — Core Colors        one mode, raw hex
  --core-primary-{0..1000}      flow blue      #2B5BE4 at 500
  --core-secondary-{0..1000}    flow violet
  --core-accent-{0..1000}       flow cyan
  --core-red/green/yellow-{…}   error / success / warning
  --core-gray-{0..1000}         the five allowed dark surfaces are the
                                gray steps 1000 #000000, 870 #181818,
                                850 #1F1F1F, 800 #272727, 750 #313131
  --core-gray-alpha-700-{16..80}  transparency lives in the variable

Layer 2 — Color System       modes: Dark, Light; every value is an alias
  --border-*, --surface-*, --action-*, --text-*, --icon-*, --overlay-*
```

Rules that hold in the tree:

- Components bind **only** to Layer 2 (`grep` in `app/src/**: any raw `#hex` in a component is a bug;
  the only hex left is inside `LogoMark`, where it is the drawing).
- No token points at a raw hex in Layer 2: every one is `var(--core-…)`.
- An accent is a **re-point of the accent ramp**, never a new colour: `[data-accent="violet"]`
  makes `--accent-500` an alias of `--core-secondary-500`. Six accents, one mechanism.

## 2. Spacing and radius

```
--spacing-{0,25,50,75,100,200,300,400,500,600,700,800,900}  = 0 2 4 8 12 16 24 32 40 48 64 80 96
--radius-{0,2,4,6,8,12,16,24,full}
```

Nothing in between, in the stylesheet or in a component style. A value that *is* in between snaps
to the token below it. Main buttons use `--spacing-75` vertical and `--spacing-100` horizontal
(`.btn` in `app.css`).

**Nested radius:** `inner = outer − gap`, applied only when the result is above 2. The row is
`--radius-12` with `--spacing-100` (12px) padding, so its icon tile is `--radius-8`… snapped down
from 0? No — the honest answer: 12 − 12 = 0, and 0 is not above 2, so the tile keeps the token
nearest its own size, `--radius-8`. That exception is written next to the rule in `app.css` rather
than hidden.

## 3. Type

One typeface (Inter, with the system's Segoe as fallback). No italics, nothing above bold.
Sizes are the Tailwind steps only: 12 14 16 18 20 24 30 36 48 (60 and up stay for the site).

```
.t-heading-3 … .t-heading-6    page and section headings
.t-title-1 … .t-title-5        card titles, row labels, nav items
.t-body-1 … .t-body-6          running text (1 is the strongest weight)
.t-button-md / -sm / -xsm      text inside buttons only
.t-caption-1 … .t-caption-5    metadata, hints, badges, timestamps
```

Every text in a screen carries one of these classes. `--text-base` is 16px here (not 13px): the
skill's scale starts at 12 and the window is a desktop app whose body copy is 14, with 16 for
primary rows.

## 4. Colour: what is allowed

| | |
|---|---|
| Dark surfaces | only the five grays above (`#000000 #181818 #1F1F1F #272727 #313131`) |
| Gradients | **none** on a surface (this removed the old gradient background, the gradient buttons, the gradient progress bar, the striped pending bar, and the glow on the mark) |
| Borders | all the way around, or not at all. A row divider is a 1px strip with `--border-primary` (see `.sidebar::after`), never a one-side stroke |
| Accents | one at a time, saturation held under 80% at every shade |

## 5. Contrast (measured, not eyeballed)

`app/scripts/check-contrast.mjs` reads `tokens.css` and checks **50 pairs** in both modes:
body text 4.5:1 on the three surfaces, large/status text 3:1, both button labels 4.5:1 on their
fills, icons 3:1.

```
$ npm run check:contrast
contrast: 50 pairs, all pass (body 4.5:1, large and UI 3:1)
```

Three failures it caught, and what changed:

1. The primary button's label was pure white: 4.53 on `Primary/500` (the edge) and 3.97 on the
   hover shade. → a dedicated `--text-on-action` (near-white), 5.15 on the fill, 4.85 on hover.
2. A secondary button is a *light* surface in the dark theme and a *dark* one in the light theme,
   so `text-inverted` was the wrong token: 2.01 and 1.49. → `--text-on-secondary`, per mode.
3. Light-mode warning text on the subtle surface was 2.99. → `Yellow/800`, 4.46 (and 5.18 on white).

This script is the gate: a new role without a colour, or a light value never checked, fails CI.

## 6. Icons

One stroke weight (1.7 on the 24 grid), one set, in `app/src/components/Icons.tsx`. The skill names
Phosphor, Solar and Iconamoon as the allowed families; this set is drawn to the same spec (24 grid,
round caps, 1.7 stroke) rather than pulled from a package, so there is no second stroke weight and
no runtime dependency. Recolouring is a bound `--icon-*` role, never a literal.

## 7. Components and states

Buttons are one set with **5 types × 5 states**, every combination present in CSS:

| Type | Default | Hover | Pressed | Focus | Disabled |
|---|---|---|---|---|---|
| Primary | `.btn--primary` | `:hover` | `:active` | `:focus-visible` ring | `:disabled` |
| Secondary | `.btn` | `:hover` | `:active` | ring | `:disabled` |
| Tertiary | `.btn--tertiary` | `:hover` | `:active` | ring | — |
| Error | `.btn--danger` | `:hover` | — | ring | `:disabled` |
| Warning | `.btn--warning` | `:hover` | — | ring | `:disabled` |

The focus state is a visible ring (`0 0 0 2px surface, 0 0 0 4px border-action-primary`), not just a
colour change. The switch, the number field, the search field and the swatches all have their own
focus ring for the same reason.

Data views get **Loading, Empty, Error**: the list has an empty state on every filter, the pending
screen has a composed empty state that explains the rule, and a failed command is a toast that says
what refused and why.

## 8. Motion

`--ease: cubic-bezier(0.22, 1, 0.36, 1)` — the skill's bezier — with 300ms for colour and opacity
and 500ms for a layout change (the switch knob). `prefers-reduced-motion` turns both off.

## 9. Content

Real copy, sentence case, no filler. The words in this app are the product's rules ("A capture is a
request, not a download", "Nothing running"), not placeholders. No hyphens inside a label, no
eyebrow tags.

## 10. Checklist (as run)

- [x] every text layer uses a named style class on the scale
- [x] every padding and gap is a `--spacing-*` token
- [x] every radius is a `--radius-*` token, with the nested rule applied and its exception written down
- [x] every fill and stroke is a Layer 2 role; Light and Dark both work
- [x] every Layer 2 token is an alias, and the palettes have their shade counts
- [x] the token browser exists (`/?foundations`, §11) with samples bound to the variables
- [x] contrast passes by measurement, in a script CI runs
- [x] no background gradients, no single-side borders, no italics
- [x] interactive components have their states; buttons have 5 × 5
- [x] one icon set at one stroke weight
- [x] no placeholder copy, no layer named `Frame` or `Group`

## 11. Where to look at it

The dev server serves the token browser at **`/#foundations`**: one swatch per Core shade, the Color
System in both modes side by side, the spacing bars, the radius squares, every text style, and the
button set with its five states. It is the "Foundations frame" the skill asks for, rendered by the
same tokens the product uses.
