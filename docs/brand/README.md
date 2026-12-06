# FlowGet × DeveloApp — the brand

## The marks

| | FlowGet | DeveloApp |
|---|---|---|
| File | `assets/brand/flowget.svg` | `assets/brand/develoapp.svg` |
| Idea | an **F** whose stem becomes the download arrow | a **D** with a play notch, drawn as a bracket |
| Field | squircle, `#7C5CFF → #4F7CFF → #22D3EE` | near-black, accent stroke `#22D3EE → #7C5CFF` |
| Use | the product: window, tray, installer, extension | the studio: site header, footer, social |

The squircle is a superellipse (exponent 4.2), which is why the corners read
softer than a rounded rectangle at large sizes and stay legible at 16 px. The
svg files are the source; every PNG and the ICO are rendered from them.

## Files

```
assets/brand/flowget.svg            the drawing (edit this)
assets/brand/flowget-{16..1024}.png rendered, one per size Windows asks for
assets/brand/flowget.ico            the Windows icon, 7 sizes in one file
assets/brand/develoapp.svg          the studio mark
assets/brand/develoapp-{32..512}.png
assets/brand/social-card.png        1280×640, the release and the site
app/src-tauri/icons/                what Tauri bundles
app/public/icon.png                 the favicon
site/assets/                        what the DeveloApp site serves
```

## Palette

| token | value | where |
|---|---|---|
| `--accent` | `#4F7CFF` | default accent, buttons, selection |
| flow violet | `#7C5CFF` | gradient start |
| flow cyan | `#22D3EE` | gradient end, the DeveloApp stroke |
| ink | `#EEF1F8` on `#0B0E15` | the dark theme |
| warn | `#FBBF24` | **pending approval** — the one state that should catch an eye |

Six accents ship in Settings (`flow`, `violet`, `cyan`, `emerald`, `amber`,
`rose`); the marks keep the flow gradient so the identity does not change with
a preference.

## Redraw

```bash
# the SVG is the source; a raster is a build output
npx sharp-cli -i assets/brand/flowget.svg -o assets/brand/flowget-512.png resize 512 512
```

No text is baked into the mark. The wordmark is set in the UI (Inter), so a
translation or a wider layout never needs a new image.
