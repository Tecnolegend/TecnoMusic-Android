# TecnoMusic brand

![TecnoMusic](export/readme-banner.png)

## The mark

The production logo is the one supplied by the owner (`source/tecnomusic-logo-original.png`):
a red play shape whose cut-out forms a music note, the note's flag and stem reading as a **T**
for Tecno, next to the **TecnoMusic** wordmark ("Tecno" white, "Music" red).

The raster original is vectorised by `tools/trace-logo.py` into `src/glyph-tecno.svg`,
`src/wordmark.svg` and `src/lockup.svg`. **Every** file under `branding/` and
`docs/design/logo-options.png` is generated from those sources by:

```sh
python3 tools/trace-logo.py   # only when the source logo changes (needs Pillow + potrace)
cargo xtask brand             # regenerate every SVG/PNG/ICO/BMP/XML
```

Never edit exported files by hand. To replace the logo, drop a new PNG into `source/`
(red mark + white/red wordmark on black, as now) and run both commands.

## Colours

| Token | Hex | Use |
|---|---|---|
| Logo red | `#F2011F` | The mark, "Music" in the wordmark. Logo use only. |
| Logo black | `#000000` | App-icon and logo background. |
| UI red 500 | `#E5171F` | Fills, buttons, active states in the app. |
| UI red 400 | `#FF3B45` | Red text and icons on dark (5.8:1 on `#050506`). |
| UI red 600 | `#C20F18` | Gradient depth, pressed states. |
| Surface 0 | `#050506` | App background. |
| White | `#FFFFFF` | "Tecno", the mark on red or in mono. |

## Files

| File | What |
|---|---|
| `logo-symbol.svg` / `-512.png` | App icon: red mark on a black squircle |
| `logo-mark-red.svg` | Mark alone in logo red, transparent |
| `logo-mono-white.svg`, `logo-mono-black.svg` | One-colour mark |
| `logo-wordmark*.svg` | Wordmark: dark-bg, light-bg, mono white, mono black |
| `logo-lockup*.svg`, `logo-lockup.png` | Mark + wordmark in the original layout |
| `export/android/res/` | Adaptive icon (foreground/background/monochrome), legacy + round mipmaps, notification icon `ic_stat_tecnomusic`, animated splash `splash_animated.xml`, colours |
| `export/android/playstore-512.png` | Google Play icon (full bleed; Play applies the mask) |
| `export/windows/` | `tecnomusic.ico` (16–256), `tray.ico`, mono tray icons, NSIS/Inno installer BMPs |
| `export/web/` | favicons, PWA icons, `apple-touch-icon.png`, `og-image.png` |
| `export/app/splash.svg` | In-app launch animation: the mark sweeps in, then pulses once |
| `export/app/island-loader.svg` | Dynamic Island loader |
| `export/readme-banner.png` | README header |
| `alternatives/` | White-on-red icon variant and the three exploration concepts (T-Wave, T-Pulse, T-Orbit) |

## Clear space and minimum size

- **Clear space:** keep free space around the logo at least the height of the note head
  (about a quarter of the mark's height) on every side. Nothing else enters it.
- **Minimum size:** mark 16 px on screen (the icon pipeline enlarges the mark at ≤ 32 px
  so it survives the pixel grid); full lockup 120 px wide on screen, 30 mm in print.
- **Android adaptive icon:** the mark stays inside the 66 dp safe circle (checked by
  `cargo xtask brand`, which fails the build if it leaks out).

## Do

- Use the red mark on black, or the white mark when it sits on red or on photos.
- Use the mono versions for one-colour contexts (notifications, themed icons, embossing).
- Keep the wordmark's two colours: "Tecno" white (or near-black on light), "Music" red.

## Don't

- Don't recolour the mark (no gradients, no other hues), stretch it, rotate it or outline it.
- Don't put the red mark on red or busy imagery; switch to the white mark.
- Don't add effects beyond the soft red glow used in the icon.
- Don't redraw the wordmark in another font or change its spacing.
- Don't place the mark on a plain circle with a play triangle or sound arcs (keeps it clear
  of other music services' marks).
